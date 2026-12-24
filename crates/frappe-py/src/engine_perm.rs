//! The query engine's permission conditions (frappe:frappe/database/query.py:1599-1886): user
//! permission conditions, the owner constraint, `permission_query_conditions` hooks, shared
//! documents, and `build_match_conditions`. They return real PyPika criteria, which callers
//! combine with `&` and `|` (decision 0006).

use crate::imports::Modules;
use crate::permissions::{self, get_shared, get_user_permissions};
use crate::site::Ctx;
use crate::utils::{frappe, kw, s};
use frappe_core::hooks::{is_frappe_handler, BUILT_PERMISSION_HANDLERS};
use pyo3::exceptions::{PyAttributeError, PyNotImplementedError};
use pyo3::prelude::*;
use pyo3::types::{PyDict, PyList, PyString};

type R<'py> = PyResult<Bound<'py, PyAny>>;

/// What the permission conditions read of an `Engine`: `self.user`, `self.ignore_user_permissions`,
/// `self.reference_doctype`, `self.doctype` and `self.query`.
pub(crate) struct Scope<'a, 'py> {
    pub ctx: &'a Ctx<'py>,
    pub user: &'a str,
    pub ignore_user_permissions: bool,
    pub reference_doctype: Option<&'a str>,
    pub doctype: &'a str,
    pub query: Option<&'a Bound<'py, PyAny>>,
}

/// One entry of `get_doctype_link_fields` (query.py:1648-1655).
struct LinkField {
    options: String,
    fieldname: String,
    ignore_user_permissions: bool,
}

impl<'py> Scope<'_, 'py> {
    fn py(&self) -> Python<'py> {
        self.ctx.py
    }

    /// `get_doctype_link_fields` (query.py:1648-1655): the DocType itself as `name`, then its
    /// Link fields.
    fn doctype_link_fields(&self, doctype: &str) -> PyResult<Vec<LinkField>> {
        let meta = self.ctx.meta(doctype)?;
        let mut out = vec![LinkField {
            options: doctype.to_string(),
            fieldname: "name".into(),
            ignore_user_permissions: false,
        }];
        for df in meta.meta.link_fields() {
            out.push(LinkField {
                options: df.options.clone().unwrap_or_default(),
                fieldname: df.fieldname.clone(),
                ignore_user_permissions: df.ignore_user_permissions,
            });
        }
        Ok(out)
    }

    /// The documents a user permission list allows for one link field (query.py:1620-1633,
    /// 1866-1878).
    fn allowed_docs(
        &self,
        values: &Bound<'py, PyAny>,
        fieldname: &str,
        doctype: &str,
    ) -> PyResult<Vec<Bound<'py, PyAny>>> {
        let mut docs = Vec::new();
        for permission in values.try_iter()? {
            let permission = permission?;
            let applicable = permission.call_method1("get", ("applicable_for",))?;
            let doc = permission.call_method1("get", ("doc",))?;
            if !applicable.is_truthy()? {
                docs.push(doc);
            } else if fieldname == "name" && self.reference_doctype.is_some_and(|r| !r.is_empty()) {
                if applicable.eq(self.reference_doctype.unwrap_or_default())? {
                    docs.push(doc);
                }
            } else if applicable.eq(doctype)? {
                docs.push(doc);
            }
        }
        Ok(docs)
    }

    /// `get_user_permission_conditions(doctype, table)` (query.py:1599-1646).
    pub fn user_permission_conditions(
        &self,
        doctype: &str,
        table: &Bound<'py, PyAny>,
    ) -> PyResult<Vec<Bound<'py, PyAny>>> {
        let py = self.py();
        let mut conditions = Vec::new();
        if self.ignore_user_permissions {
            return Ok(conditions);
        }
        let user_permissions = get_user_permissions(py, Some(self.user))?;
        if !user_permissions.is_truthy()? {
            return Ok(conditions);
        }
        for df in self.doctype_link_fields(doctype)? {
            if df.ignore_user_permissions {
                continue;
            }
            let values = user_permissions.call_method1("get", (&df.options, PyDict::new(py)))?;
            if !values.is_truthy()? {
                continue;
            }
            let docs = self.allowed_docs(&values, &df.fieldname, doctype)?;
            if docs.is_empty() {
                continue;
            }
            let field = table.get_item(&df.fieldname)?;
            let docs = PyList::new(py, docs)?;
            if permissions::setting_on(py, "apply_strict_user_permissions")? {
                conditions.push(field.call_method1("isin", (docs,))?);
            } else {
                let ifnull = py
                    .module("frappe.query_builder.functions")?
                    .getattr("IfNull")?
                    .call1((&field, ""))?;
                let empty = ifnull.rich_compare("", pyo3::basic::CompareOp::Eq)?;
                let value = field.call_method1("isin", (docs,))?;
                conditions.push(empty.bitor(value)?);
            }
        }
        Ok(conditions)
    }

    /// `get_permission_conditions(doctype, table)` (query.py:1716-1756).
    pub fn permission_conditions(
        &self,
        doctype: &str,
        table: &Bound<'py, PyAny>,
    ) -> PyResult<Option<Bound<'py, PyAny>>> {
        let py = self.py();
        let rp =
            permissions::role_permissions_py(self.ctx, doctype, Some(self.user), false, false)?;
        let has_role_permission = rp.call_method1("get", ("read",))?.is_truthy()?
            || rp.call_method1("get", ("select",))?.is_truthy()?;
        if !has_role_permission {
            let shared = get_shared(self.ctx, doctype, Some(self.user), None, None, None)?;
            if !shared.is_truthy()? {
                return Err(raise_permission_error(py, doctype));
            }
            return Ok(Some(
                table.getattr("name")?.call_method1("isin", (shared,))?,
            ));
        }
        let mut conditions = Vec::new();
        if requires_owner_constraint(&rp)? {
            conditions.push(
                table
                    .getattr("owner")?
                    .rich_compare(self.user, pyo3::basic::CompareOp::Eq)?,
            );
        } else {
            conditions.extend(self.user_permission_conditions(doctype, table)?);
        }
        conditions.extend(self.permission_query_conditions(doctype, table)?);
        if conditions.is_empty() {
            return Ok(None);
        }
        let criterion = py.module("pypika.terms")?.getattr("Criterion")?;
        let mut where_condition = criterion.call_method1("all", (PyList::new(py, conditions)?,))?;
        let shared = get_shared(self.ctx, doctype, Some(self.user), None, None, None)?;
        if shared.is_truthy()? {
            where_condition =
                where_condition.bitor(table.getattr("name")?.call_method1("isin", (shared,))?)?;
        }
        Ok(Some(where_condition))
    }

    /// `get_queried_tables` (query.py:1758-1766): `list(set(...))` of the from and join tables.
    fn queried_tables(&self) -> PyResult<Bound<'py, PyAny>> {
        let py = self.py();
        let tables = PyList::empty(py);
        if let Some(q) = self.query {
            for t in q.getattr("_from")?.try_iter()? {
                tables.append(t?.call_method0("get_sql")?)?;
            }
            for j in q.getattr("_joins")?.try_iter()? {
                tables.append(j?.getattr("item")?.call_method0("get_sql")?)?;
            }
        }
        let set = py.module("builtins")?.getattr("set")?.call1((tables,))?;
        py.module("builtins")?.getattr("list")?.call1((set,))
    }

    /// `get_permission_query_conditions(doctype, table)` (query.py:1768-1803).
    pub fn permission_query_conditions(
        &self,
        doctype: &str,
        table: &Bound<'py, PyAny>,
    ) -> PyResult<Vec<Bound<'py, PyAny>>> {
        let py = self.py();
        let mut conditions = Vec::new();
        let hooks = self.ctx.hook("permission_query_conditions")?;
        let mut methods = Vec::new();
        if let Some(h) = &hooks {
            for key in [doctype, "*"] {
                if let Some(v) = h.get(key) {
                    methods.extend(v.strings());
                }
            }
        }
        let raw = py
            .module("frappe.database.query")?
            .getattr("RawCriterion")?;
        for method in &methods {
            self.ctx.note(|| {
                format!("[perm] rust:engine_perm::permission_query_conditions -> {method}")
            });
            let c = if BUILT_PERMISSION_HANDLERS.contains(&method.as_str()) {
                permissions::builtin_query_conditions(self.ctx, method, self.user)?
                    .unwrap_or_else(|| py.None().into_bound(py))
            } else if is_frappe_handler(method) {
                return Err(PyNotImplementedError::new_err(format!(
                    "Frappe's permission_query_conditions handler {method} is not built in RFrappe yet \
                     (stock: frappe:frappe/hooks.py:140-172)"
                )));
            } else {
                let fun = frappe(py)?.getattr("get_attr")?.call1((method,))?;
                frappe(py)?.getattr("call")?.call(
                    (fun, self.user),
                    Some(&kw(py, &[("doctype", s(py, doctype))])?),
                )?
            };
            if c.is_truthy()? {
                if c.is_instance_of::<PyString>() {
                    conditions.push(raw.call1((format!("({})", c.str()?),))?);
                } else {
                    conditions.push(c);
                }
            }
        }
        // active_child_tables (query.py:1784-1790) feed only a Permission Query Server Script,
        // which is not built (below).
        let _active = self.queried_tables()?;
        if let Some(script) = permission_query_script(self.ctx, doctype)? {
            return Err(PyNotImplementedError::new_err(format!(
                "a Permission Query Server Script ({script}) is not built in RFrappe yet \
                 (stock: frappe:frappe/database/query.py:1792-1797)"
            )));
        }
        if !conditions.is_empty()
            && table
                .getattr_opt("alias")?
                .is_some_and(|a| a.is_truthy().unwrap_or(false))
        {
            let base = frappe(py)?
                .getattr("qb")?
                .call_method1("DocType", (doctype,))?;
            let criterion = py.module("pypika.terms")?.getattr("Criterion")?;
            let permitted = frappe(py)?
                .getattr("qb")?
                .call_method1("from_", (&base,))?
                .call_method1("select", (base.getattr("name")?,))?
                .call_method1(
                    "where",
                    (criterion.call_method1("all", (PyList::new(py, conditions)?,))?,),
                )?;
            return Ok(vec![table
                .getattr("name")?
                .call_method1("isin", (permitted,))?]);
        }
        Ok(conditions)
    }

    /// `build_match_conditions(as_condition)` (query.py:1843-1886).
    pub fn build_match_conditions(&self, table: &Bound<'py, PyAny>, as_condition: bool) -> R<'py> {
        let py = self.py();
        if as_condition {
            return match self.permission_conditions(self.doctype, table)? {
                Some(c) => crate::qb::render_criterion(py, &c),
                None => Ok(s(py, "")),
            };
        }
        let match_filters = PyList::empty(py);
        if self.ignore_user_permissions {
            return Ok(match_filters.into_any());
        }
        let user_permissions = get_user_permissions(py, Some(self.user))?;
        if !user_permissions.is_truthy()? {
            return Ok(match_filters.into_any());
        }
        if self.doctype.is_empty() {
            // `doctype or self.permission_doctype` (query.py:1649) of a query without permissions.
            return Err(no_attr("permission_doctype"));
        }
        let permission_filters = PyDict::new(py);
        for df in self.doctype_link_fields(self.doctype)? {
            if df.ignore_user_permissions {
                continue;
            }
            let values = user_permissions.call_method1("get", (&df.options, PyDict::new(py)))?;
            if values.is_truthy()? {
                let docs = self.allowed_docs(&values, &df.fieldname, self.doctype)?;
                if !docs.is_empty() {
                    permission_filters.set_item(&df.options, PyList::new(py, docs)?)?;
                }
            }
        }
        if !permission_filters.is_empty() {
            match_filters.append(permission_filters)?;
        }
        Ok(match_filters.into_any())
    }
}

/// `requires_owner_constraint` (query.py:1826-1841) on the dict `get_role_permissions` returned.
fn requires_owner_constraint(rp: &Bound<'_, PyAny>) -> PyResult<bool> {
    if !rp
        .call_method1("get", ("has_if_owner_enabled",))?
        .is_truthy()?
    {
        return Ok(false);
    }
    let if_owner = rp.call_method1("get", ("if_owner",))?;
    if !if_owner.is_truthy()? {
        return Ok(false);
    }
    for ptype in ["select", "read"] {
        if rp.call_method1("get", (ptype,))?.is_truthy()? && !if_owner.contains(ptype)? {
            return Ok(false);
        }
    }
    Ok(true)
}

/// `_raise_permission_error` (query.py:1505-1510).
pub(crate) fn raise_permission_error(py: Python<'_>, doctype: &str) -> PyErr {
    let msg = (|| -> PyResult<String> {
        let t = frappe(py)?
            .getattr("_")?
            .call1(("Insufficient Permission for {0}",))?;
        t.call_method1("format", (frappe_core::value::bold(doctype),))?
            .extract()
    })();
    let msg = match msg {
        Ok(m) => m,
        Err(e) => return e,
    };
    let title = match crate::utils::tr_s(py, "Permission Error") {
        Ok(t) => t,
        Err(e) => return e,
    };
    crate::utils::throw(py, &msg, Some("PermissionError"), Some(&title))
}

/// `get_server_script_map` (frappe:frappe/core/doctype/server_script/server_script_utils.py:52-88):
/// the names of the enabled Server Scripts by what starts them, in stock's shared key
/// `server_script_map` (decision 0005).
pub(crate) fn server_script_map<'py>(ctx: &Ctx<'py>) -> PyResult<Bound<'py, PyAny>> {
    let py = ctx.py;
    if ctx.flag_on("in_patch")? && !ctx.table_exists("tabServer Script")? {
        return Ok(PyDict::new(py).into_any());
    }
    Ok(match crate::cache::get_shared(py, "server_script_map")? {
        Some(m) if !m.is_none() => m,
        _ => {
            let map = PyDict::new(py);
            map.set_item("permission_query", PyDict::new(py))?;
            let filters = PyDict::new(py);
            filters.set_item("disabled", 0)?;
            let fields = pyo3::types::PyTuple::new(
                py,
                [
                    "name",
                    "reference_doctype",
                    "doctype_event",
                    "api_method",
                    "script_type",
                ],
            )?;
            let scripts = frappe(py)?.getattr("get_all")?.call(
                ("Server Script",),
                Some(&kw(
                    py,
                    &[
                        ("fields", fields.into_any()),
                        ("filters", filters.into_any()),
                    ],
                )?),
            )?;
            for script in scripts.try_iter()? {
                let script = script?;
                let get = |k: &str| script.call_method1("get", (k,));
                let kind = get("script_type")?;
                if kind.eq("DocType Event")? {
                    let by_dt = map
                        .call_method1("setdefault", (get("reference_doctype")?, PyDict::new(py)))?;
                    by_dt
                        .call_method1("setdefault", (get("doctype_event")?, PyList::empty(py)))?
                        .call_method1("append", (get("name")?,))?;
                } else if kind.eq("Permission Query")? {
                    map.get_item("permission_query")?
                        .expect("set above")
                        .set_item(get("reference_doctype")?, get("name")?)?;
                } else {
                    map.call_method1("setdefault", ("_api", PyDict::new(py)))?
                        .set_item(get("api_method")?, get("name")?)?;
                }
            }
            crate::cache::set_shared(py, "server_script_map", map.as_any())?;
            map.into_any()
        }
    })
}

/// The Permission Query Server Script of a DocType.
fn permission_query_script(ctx: &Ctx<'_>, doctype: &str) -> PyResult<Option<String>> {
    let py = ctx.py;
    let map = server_script_map(ctx)?;
    let pq = map.call_method1("get", ("permission_query", PyDict::new(py)))?;
    let script = pq.call_method1("get", (doctype,))?;
    if script.is_truthy()? {
        return Ok(Some(script.str()?.to_string()));
    }
    Ok(None)
}

/// `AttributeError` for an `Engine` attribute stock sets only with permissions applied.
pub(crate) fn no_attr(attr: &str) -> PyErr {
    PyAttributeError::new_err(format!("'Engine' object has no attribute '{attr}'"))
}
