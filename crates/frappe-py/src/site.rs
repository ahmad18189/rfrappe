//! Site-bound services of the lifecycle (ARC-01): the bound site and database, metadata lookup,
//! hooks, roles and permission decisions (M5).
//!
//! Caches are keyed by site and hold plain Rust data behind a `Mutex` that is released before any
//! Python call (ARC-04).

use crate::imports::Modules;
use crate::pyval::{dict_to_json, hook_to_py, json_to_py, to_hook};
use crate::{current_db, frappe_exception, Database};
use frappe_core::hooks::{self, HookValue};
use frappe_core::meta::DocMeta;
use frappe_core::predicates::{Param, Query};
use pyo3::exceptions::{PyNotImplementedError, PyTypeError};
use pyo3::prelude::*;
use pyo3::types::{IntoPyDict, PyDict, PyList, PyString, PyTuple};
use pyo3::IntoPyObjectExt;
use serde_json::{Map, Value};
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};

type Row = Map<String, Value>;

/// A DocType's metadata and the rows it was built from, each row with the keys and in the order
/// stock's child Document has them.
pub(crate) struct Loaded {
    pub meta: DocMeta,
    pub fields: Vec<Row>,
    pub perms: Vec<Row>,
    pub actions: Vec<Row>,
    pub links: Vec<Row>,
    pub states: Vec<Row>,
    /// How many keys of `meta.row` are the DocType row's; the others a Property Setter added.
    pub row_columns: usize,
    /// `Meta.is_large_table`; a special DocType has none (frappe:frappe/model/meta.py:162-180).
    pub is_large_table: Option<bool>,
}

type Hooks = Arc<Vec<(HookValue, HookValue)>>;

/// A meta this process keeps, and the token it was loaded under (decision 0007, B1).
struct Kept {
    loaded: Arc<Loaded>,
    token: crate::meta_cache::Token,
}

type MetaCache = HashMap<(String, String), Kept>;

/// What one transaction of a connection knows about metadata (decision 0007, B1).
#[derive(Default)]
pub(crate) struct MetaTxn {
    /// The tokens of the kept metas have been compared in this transaction.
    checked: bool,
    /// Metas that could not be kept (no token), used for this transaction only.
    unkept: HashMap<String, Arc<Loaded>>,
    /// DocTypes read with `cached=False`: their tokens are replaced again when it ends.
    pub(crate) uncached: std::collections::BTreeSet<String>,
}

/// A 0/1 column of a stored row, as an int or its text.
fn json_flag(row: &serde_json::Map<String, serde_json::Value>, key: &str) -> bool {
    row.get(key)
        .and_then(|v| {
            v.as_i64()
                .or_else(|| v.as_str().and_then(|s| s.parse().ok()))
        })
        .unwrap_or(0)
        != 0
}

static META: LazyLock<Mutex<MetaCache>> = LazyLock::new(Default::default);
static HOOKS: LazyLock<Mutex<HashMap<String, (Hooks, Hooks)>>> = LazyLock::new(Default::default);

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

/// What one lifecycle call is bound to: the context's site, and `frappe.local.db` read afresh
/// at each use, as stock's `frappe.db` proxy is (frappe:frappe/__init__.py:69), so a hook that
/// rebinds it is followed.
pub(crate) struct Ctx<'py> {
    pub py: Python<'py>,
    pub frappe: Bound<'py, PyModule>,
    pub site: String,
}

impl<'py> Ctx<'py> {
    /// Site binding (ARC-01): the site of the calling context, read from `frappe.local`, so a
    /// hook that re-enters sees the same one (ARC-04). An unset or empty site is refused: stock
    /// has no document lifecycle without a site's database (frappe:frappe/__init__.py:229-262).
    pub fn new(py: Python<'py>) -> PyResult<Self> {
        current_db(py)?;
        let frappe = py.module("frappe")?;
        let site: Option<String> = frappe.getattr("local")?.getattr("site")?.extract()?;
        let site = site.filter(|s| !s.is_empty()).ok_or_else(|| {
            pyo3::exceptions::PyRuntimeError::new_err(
                "frappe.local.site is not set; call frappe.init(site) first",
            )
        })?;
        Ok(Ctx { py, frappe, site })
    }

    /// `frappe.local.db` now.
    pub fn db(&self) -> PyResult<Bound<'py, Database>> {
        current_db(self.py)
    }

    pub fn note(&self, event: impl FnOnce() -> String) {
        crate::trace::note(event)
    }

    pub fn sql(&self, query: &str, params: Vec<Bound<'py, PyAny>>) -> PyResult<Bound<'py, PyAny>> {
        let params = PyTuple::new(self.py, params)?;
        Ok(self
            .db()?
            .get()
            .execute(self.py, query, Some(params.as_any()), false)?
            .into_bound(self.py))
    }

    /// A statement that stock's query builder sends and RFrappe writes as text. The check for statements
    /// of the builder is applied here (decision 0008).
    pub fn builder_sql(
        &self,
        query: &str,
        params: Vec<Bound<'py, PyAny>>,
    ) -> PyResult<Bound<'py, PyAny>> {
        crate::qb::check_builder_sql(self.py, &self.s(query), crate::qb::Caller::Framework)?;
        self.sql(query, params)
    }

    pub fn sql_dicts(
        &self,
        query: &str,
        params: Vec<Bound<'py, PyAny>>,
    ) -> PyResult<Vec<Bound<'py, PyDict>>> {
        let params = PyTuple::new(self.py, params)?;
        let rows = self
            .db()?
            .get()
            .execute(self.py, query, Some(params.as_any()), true)?
            .into_bound(self.py);
        let mut out = Vec::new();
        for row in rows.try_iter()? {
            out.push(row?.cast_into::<PyDict>()?);
        }
        Ok(out)
    }

    pub fn s(&self, text: &str) -> Bound<'py, PyAny> {
        pyo3::types::PyString::new(self.py, text).into_any()
    }

    /// `frappe.session.user`.
    pub fn user(&self) -> PyResult<String> {
        self.frappe
            .getattr("local")?
            .getattr("session")?
            .getattr("user")?
            .extract::<Option<String>>()
            .map(Option::unwrap_or_default)
    }

    /// `frappe.flags.<name>` (`frappe.local.flags`, a `_dict`).
    pub fn flag(&self, name: &str) -> PyResult<Bound<'py, PyAny>> {
        let flags = self.frappe.getattr("local")?.getattr("flags")?;
        Ok(flags
            .call_method1("get", (name,))
            .unwrap_or_else(|_| self.py.None().into_bound(self.py)))
    }

    pub fn flag_on(&self, name: &str) -> PyResult<bool> {
        self.flag(name)?.is_truthy()
    }

    pub fn in_test(&self) -> PyResult<bool> {
        self.frappe.getattr("in_test")?.is_truthy()
    }

    /// `frappe.throw(msg, exc)`: append to the message log and raise `exc(msg)` from
    /// `frappe.exceptions` (frappe:frappe/utils/messages.py:47-58).
    pub fn throw(&self, msg: &str, exc: &str) -> PyErr {
        let cls = match self.exc_class(exc) {
            Ok(cls) => cls,
            Err(err) => return err,
        };
        match self
            .frappe
            .getattr("throw")
            .and_then(|t| t.call1((msg, cls)))
        {
            Ok(_) => PyNotImplementedError::new_err("frappe.throw returned"),
            Err(err) => err,
        }
    }

    /// `frappe.throw(msg, exc, title=title)`.
    pub fn throw_titled(&self, msg: &str, exc: &str, title: &str) -> PyErr {
        let call = || -> PyResult<PyErr> {
            let kwargs = PyDict::new(self.py);
            kwargs.set_item("title", title)?;
            self.frappe
                .getattr("throw")?
                .call((msg, self.exc_class(exc)?), Some(&kwargs))?;
            Ok(PyNotImplementedError::new_err("frappe.throw returned"))
        };
        match call() {
            Ok(err) | Err(err) => err,
        }
    }

    pub fn exc_class(&self, exc: &str) -> PyResult<Bound<'py, PyAny>> {
        self.py.module("frappe.exceptions")?.getattr(exc)
    }

    pub fn msgprint(&self, msg: &str) -> PyResult<()> {
        self.frappe.getattr("msgprint")?.call1((msg,))?;
        Ok(())
    }

    pub fn exc<A: pyo3::call::PyCallArgs<'py>>(&self, name: &str, args: A) -> PyErr {
        frappe_exception(self.py, name, args)
    }

    /// Fail visibly: a part of stock's path RFrappe does not build, where stock would act.
    pub fn not_built(&self, what: &str, doctype: &str) -> PyErr {
        PyNotImplementedError::new_err(format!(
            "RFrappe does not build {what} yet; stock would act here for {doctype}"
        ))
    }

    pub fn table_exists(&self, table: &str) -> PyResult<bool> {
        let rows = self.sql(
            "select table_name from information_schema.tables where table_schema=database() and table_name=%s",
            vec![self.s(table)],
        )?;
        Ok(rows.len()? > 0)
    }

    /// Whether a predicate query returns any row.
    pub fn any_row(&self, q: &Query, doctype: &str, event: &str) -> PyResult<bool> {
        if let Some(table) = q.table {
            if !self.table_exists(table)? {
                return Ok(false);
            }
        }
        let params = q
            .params
            .iter()
            .map(|p| match p {
                Param::Doctype => self.s(doctype),
                Param::Event => self.s(event),
                Param::ScriptEvent => {
                    self.s(frappe_core::predicates::server_script_event(event).unwrap_or(""))
                }
            })
            .collect();
        Ok(self.sql(q.sql, params)?.len()? > 0)
    }

    /// Metadata lookup (ARC-01): `frappe.get_meta`, built from the stored rows and kept per site
    /// (frappe:frappe/model/meta.py:68-89) under the DocType's token (decision 0007, B1), which is
    /// asked for before the rows are read.
    pub fn loaded(&self, doctype: &str) -> PyResult<Arc<Loaded>> {
        if let Some(hit) = self.meta_if_loaded(doctype)? {
            return Ok(hit);
        }
        let (token, made) = crate::meta_cache::take(self.py, doctype)?;
        let loaded = match self.read_meta(doctype) {
            Ok(l) => Arc::new(l),
            Err(e) => {
                if made {
                    crate::meta_cache::discard(self.py, doctype)?;
                }
                return Err(e);
            }
        };
        if loaded.meta.name != doctype {
            // Another spelling the collation matches. Stock caches under the row's own name, so
            // it reads such a name on every call; here it lasts for the transaction.
            if made {
                crate::meta_cache::discard(self.py, doctype)?;
            }
            self.keep_meta(doctype, &loaded, None)?;
        } else {
            self.keep_meta(doctype, &loaded, token)?;
        }
        Ok(loaded)
    }

    /// `get_meta(doctype, cached=False)` (frappe:frappe/model/meta.py:85-89): the rows as they are
    /// now, for every worker. Stock overwrites its key; RFrappe gives the DocType a new token and
    /// deletes stock's key, which it never writes (decisions 0005, 0007), now and again when the
    /// transaction ends (`meta_cache::renew`).
    pub fn reload_meta(&self, doctype: &str) -> PyResult<Arc<Loaded>> {
        let token = crate::meta_cache::replace(self.py, doctype)?;
        let loaded = match self.read_meta(doctype) {
            Ok(l) => Arc::new(l),
            Err(e) => {
                crate::meta_cache::discard(self.py, doctype)?;
                return Err(e);
            }
        };
        let own = loaded.meta.name.as_str();
        if own != doctype {
            crate::meta_cache::discard(self.py, doctype)?;
            crate::meta_cache::replace(self.py, own)?;
            self.keep_meta(doctype, &loaded, None)?;
        } else {
            self.keep_meta(doctype, &loaded, token)?;
        }
        crate::meta_cache::delete_stock_meta(self.py, own)?;
        self.db()?
            .get()
            .meta_txn(|t| t.uncached.insert(own.to_string()));
        Ok(loaded)
    }

    /// Keep a meta under its token, or without one for this transaction only.
    fn keep_meta(
        &self,
        doctype: &str,
        loaded: &Arc<Loaded>,
        token: Option<crate::meta_cache::Token>,
    ) -> PyResult<()> {
        let key = (self.site.clone(), doctype.to_string());
        let db = self.db()?;
        let dropped = match token {
            Some(token) => {
                db.get().meta_txn(|t| t.unkept.remove(doctype));
                lock(&META).insert(
                    key,
                    Kept {
                        loaded: loaded.clone(),
                        token,
                    },
                )
            }
            None => {
                db.get()
                    .meta_txn(|t| t.unkept.insert(doctype.to_string(), loaded.clone()));
                lock(&META).remove(&key)
            }
        };
        drop(dropped);
        Ok(())
    }

    /// The rows of a DocType as stock's `Meta(doctype)` ends up with them.
    fn read_meta(&self, doctype: &str) -> PyResult<Loaded> {
        self.note(|| format!("[meta] rust:site::Ctx::loaded {doctype} from tabDocType, tabDocField and tabDocPerm; no Python callback"));
        // The DocType row as stock's document loader reads it: `frappe.db.get_value("DocType",
        // name, "*", as_dict=1)` through the query engine (frappe:frappe/model/document.py:
        // load_from_db, frappe:frappe/database/database.py:538).
        let mut v = crate::engine::Values::default_for(self.py);
        v.doctype = "DocType".into();
        v.filters = Some(self.s(doctype));
        v.fieldname = self.s("*");
        v.as_dict = true;
        let row = crate::engine::get_value(self.py, v)?;
        if row.is_none() {
            return Err(doctype_not_found(self.py, &self.s(doctype)));
        }
        let mut row = dict_to_json(row.cast::<PyDict>()?)?;
        let row_columns = row.len();
        // The DocType's own child tables, read as load_children_from_db reads them
        // (frappe:frappe/model/document.py:577-624). Each row becomes a child Document whose
        // init_valid_columns reads `get_table_columns` for a DocType-of-DocType child
        // (document.py:2726-2733), which fills `table_columns::tab{child}` in the shared cache.
        let db = self.frappe.getattr("db")?;
        let mut tables: [Vec<Row>; 5] = Default::default();
        let mut field_columns: Vec<String> = Vec::new();
        for (table, (child, parentfield)) in tables.iter_mut().zip(DOCTYPE_TABLES) {
            let standard = ["DocField", "DocPerm"].contains(&child);
            // A bare database (tools/proto-test) may lack these tables; a site always has them.
            if !standard && !db.call_method1("table_exists", (child,))?.is_truthy()? {
                continue;
            }
            // the statement the query engine renders for stock (`Document.load_children_from_db`)
            let rows = self.sql_dicts(
                &format!("SELECT * FROM `tab{child}` WHERE `parent`=%s AND `parenttype`='DocType' AND `parentfield`='{parentfield}' ORDER BY `idx` ASC"),
                vec![self.s(doctype)],
            )?;
            if !rows.is_empty() {
                let columns = db.call_method1("get_table_columns", (child,))?;
                if child == "DocField" {
                    field_columns = columns.extract()?;
                }
            }
            *table = rows
                .iter()
                .map(|d| Ok(with_doctype(child, dict_to_json(d)?)))
                .collect::<PyResult<_>>()?;
        }
        // Meta.process (frappe:frappe/model/meta.py:162-178): add_custom_fields (408-424), and for
        // the DocTypes that are not special, the rest.
        let special = frappe_core::meta::SPECIAL_DOCTYPES.contains(&doctype);
        if !special || doctype == "DocPerm" {
            self.custom_fields(doctype, &mut tables[0], &mut field_columns)?;
        }
        let mut table_order: Vec<String> = Vec::new();
        if doctype == "DocType" {
            // `_table_fields` (frappe:frappe/model/meta.py:519-523) is DOCTYPE_TABLE_FIELDS
            table_order = DOCTYPE_TABLES.iter().map(|(_, f)| f.to_string()).collect();
        }
        let mut is_large_table = None;
        if !special {
            self.property_setters(doctype, &mut row, &mut tables)?;
            // init_field_caches runs before sort_fields (meta.py:170-171), so the table fields
            // stay in this order (`_table_fields`, :519-530).
            table_order = frappe_core::meta::table_field_order(&tables[0]);
            let order = row
                .get("field_order")
                .and_then(|v| v.as_str())
                .map(String::from);
            tables[0] =
                frappe_core::meta::sort_fields(std::mem::take(&mut tables[0]), order.as_deref());
            if let Some(custom) = self.custom_permissions(doctype, &row)? {
                tables[1] = custom;
            }
            self.custom_links_and_actions(doctype, &row, &mut tables)?;
        }
        self.meta_cache_effects(doctype, special)?;
        if !special {
            is_large_table = Some(self.is_large_table(doctype, &row)?);
        }
        let mut meta = DocMeta::from_rows(&row, &tables[0], &tables[1]);
        meta.table_order = table_order;
        let [fields, perms, actions, links, states] = tables;
        Ok(Loaded {
            meta,
            fields,
            perms,
            actions,
            links,
            states,
            row_columns,
            is_large_table,
        })
    }

    /// `add_custom_fields` (frappe:frappe/model/meta.py:408-424): each Custom Field row becomes a
    /// child of `fields` (`Document.append`), which has every DocField column too. The rows come in
    /// the order of stock's `get_values`: Custom Field sorts by `idx`, descending.
    fn custom_fields(
        &self,
        doctype: &str,
        fields: &mut Vec<Row>,
        columns: &mut Vec<String>,
    ) -> PyResult<()> {
        let rows = self.sql_dicts(
            "SELECT * FROM `tabCustom Field` WHERE `dt`=%s ORDER BY `idx` DESC",
            vec![self.s(doctype)],
        )?;
        if rows.is_empty() {
            return Ok(());
        }
        if columns.is_empty() {
            *columns = self
                .frappe
                .getattr("db")?
                .call_method1("get_table_columns", ("DocField",))?
                .extract()?;
        }
        for d in rows {
            let mut row = dict_to_json(&d)?;
            row.insert("is_custom_field".into(), Value::from(1));
            let row = child_row("DocField", "fields", doctype, row, columns, fields.len());
            fields.push(row);
        }
        Ok(())
    }

    /// `apply_property_setters` (frappe:frappe/model/meta.py:426-466): each Property Setter's
    /// value, cast to its type, on the DocType or on the row it names.
    fn property_setters(
        &self,
        doctype: &str,
        row: &mut Row,
        tables: &mut [Vec<Row>; 5],
    ) -> PyResult<()> {
        let db = self.frappe.getattr("db")?;
        if !db
            .call_method1("table_exists", ("Property Setter",))?
            .is_truthy()?
        {
            return Ok(());
        }
        let filters = PyDict::new(self.py);
        filters.set_item("doc_type", doctype)?;
        let kwargs = PyDict::new(self.py);
        kwargs.set_item("filters", filters)?;
        kwargs.set_item("fieldname", "*")?;
        kwargs.set_item("as_dict", true)?;
        let found = db.call_method("get_values", ("Property Setter",), Some(&kwargs))?;
        if !found.is_truthy()? {
            return Ok(());
        }
        let cast = self.py.module("frappe.utils.data")?.getattr("cast")?;
        for ps in found.try_iter()? {
            let ps = ps?;
            let text = |key: &str| -> PyResult<Option<String>> {
                ps.get_item(key)?.extract::<Option<String>>()
            };
            let value = cast.call1((ps.get_item("property_type")?, ps.get_item("value")?))?;
            // The metadata this process keeps is JSON-like; stock's value of a Date, Datetime or
            // Time property would be a Python date or time.
            if value.hasattr("isoformat")? || value.hasattr("total_seconds")? {
                return Err(self.not_built("a Property Setter of a date or time type", doctype));
            }
            let value = crate::pyval::to_json(&value)?;
            let Some(property) = text("property")? else {
                continue;
            };
            let target = match text("doctype_or_field")?.as_deref() {
                Some("DocType") => Some(&mut *row),
                Some("DocField") => {
                    let name = text("field_name")?;
                    tables[0]
                        .iter_mut()
                        .find(|d| d.get("fieldname").and_then(|v| v.as_str()) == name.as_deref())
                }
                Some(child) => match DOCTYPE_TABLES[2..].iter().position(|(c, _)| *c == child) {
                    Some(at) => {
                        let name = text("row_name")?;
                        tables[at + 2]
                            .iter_mut()
                            .find(|d| d.get("name").and_then(|v| v.as_str()) == name.as_deref())
                    }
                    None => None,
                },
                None => None,
            };
            if let Some(target) = target {
                target.insert(property, value);
            }
        }
        Ok(())
    }

    /// `set_custom_permissions` (frappe:frappe/model/meta.py:638-651): Custom DocPerm replaces
    /// DocPerm when there is any, read with `frappe.get_all` (the engine), except in a patch or an
    /// install, for a child table, and for DocType, DocField, DocPerm and Custom DocPerm.
    fn custom_permissions(
        &self,
        doctype: &str,
        row: &serde_json::Map<String, serde_json::Value>,
    ) -> PyResult<Option<Vec<serde_json::Map<String, serde_json::Value>>>> {
        if self.flag_on("in_patch")? || self.flag_on("in_install")? {
            return Ok(None);
        }
        if json_flag(row, "istable")
            || ["DocType", "DocField", "DocPerm", "Custom DocPerm"].contains(&doctype)
        {
            return Ok(None);
        }
        // A bare database (tools/proto-test) has no Custom DocPerm; a site always has it.
        let db = self.frappe.getattr("db")?;
        if !db
            .call_method1("table_exists", ("Custom DocPerm",))?
            .is_truthy()?
        {
            return Ok(None);
        }
        let filters = PyDict::new(self.py);
        filters.set_item("parent", doctype)?;
        let update = PyDict::new(self.py);
        update.set_item("doctype", "Custom DocPerm")?;
        let kwargs = PyDict::new(self.py);
        kwargs.set_item("fields", "*")?;
        kwargs.set_item("filters", filters)?;
        kwargs.set_item("update", update)?;
        let rows = self
            .frappe
            .getattr("get_all")?
            .call(("Custom DocPerm",), Some(&kwargs))?;
        let mut out = Vec::new();
        for r in rows.try_iter()? {
            out.push(with_doctype(
                "Custom DocPerm",
                dict_to_json(r?.cast::<PyDict>()?)?,
            ));
        }
        Ok((!out.is_empty()).then_some(out))
    }

    /// `add_custom_links_and_actions` (frappe:frappe/model/meta.py:468-493): the custom rows of
    /// DocType Link, Action and State, read with `frappe.get_all(..., ignore_ddl=True)`, and the
    /// order `links_order`, `actions_order` or `states_order` gives.
    fn custom_links_and_actions(
        &self,
        doctype: &str,
        meta_row: &Row,
        tables: &mut [Vec<Row>; 5],
    ) -> PyResult<()> {
        let db = self.frappe.getattr("db")?;
        for (child, parentfield, at) in [
            ("DocType Link", "links", 3),
            ("DocType Action", "actions", 2),
            ("DocType State", "states", 4),
        ] {
            // As above: only a bare database lacks these tables.
            if !db.call_method1("table_exists", (child,))?.is_truthy()? {
                continue;
            }
            let filters = PyDict::new(self.py);
            filters.set_item("parent", doctype)?;
            filters.set_item("custom", 1)?;
            let kwargs = PyDict::new(self.py);
            kwargs.set_item("fields", "*")?;
            kwargs.set_item("filters", filters)?;
            kwargs.set_item("ignore_ddl", true)?;
            let rows = self
                .frappe
                .getattr("get_all")?
                .call((child,), Some(&kwargs))?;
            for d in rows.try_iter()? {
                let row = dict_to_json(d?.cast::<PyDict>()?)?;
                let row = child_row(child, parentfield, doctype, row, &[], tables[at].len());
                tables[at].push(row);
            }
            let order = meta_row
                .get(&format!("{parentfield}_order"))
                .and_then(|v| v.as_str())
                .filter(|v| !v.is_empty());
            if let Some(order) = order {
                let names: Vec<Value> = match serde_json::from_str(order) {
                    Ok(names) => names,
                    // Not JSON: `json.loads` raises what stock raises.
                    Err(_) => {
                        self.py.module("json")?.call_method1("loads", (order,))?;
                        Vec::new()
                    }
                };
                tables[at] = frappe_core::meta::order_rows(std::mem::take(&mut tables[at]), &names);
            }
        }
        Ok(())
    }

    /// What stock's `Meta.process` leaves in the shared caches, so the next reader on either side
    /// finds the same entries: `frappe.db.table_exists` fills `db_tables` (add_custom_fields,
    /// apply_property_setters, _valid_columns: frappe:frappe/model/meta.py:409, 427, 260). A
    /// special DocType reads only Custom Field's table, and only for DocPerm (meta.py:163-168).
    fn meta_cache_effects(&self, doctype: &str, special: bool) -> PyResult<()> {
        if !special || doctype == "DocPerm" {
            self.frappe
                .getattr("db")?
                .call_method1("table_exists", ("Custom Field",))?;
        }
        Ok(())
    }

    /// `check_if_large_table` (frappe:frappe/model/meta.py:495-512): more than
    /// LARGE_TABLE_SIZE_THRESHOLD (:64) estimated rows, and one made in the last
    /// LARGE_TABLE_RECENCY_THRESHOLD (:65) days. `estimate_count` fills
    /// `estimate_count::tab{doctype}` in the shared cache, as in stock.
    fn is_large_table(&self, doctype: &str, row: &Row) -> PyResult<bool> {
        let db = self.frappe.getattr("db")?;
        if json_flag(row, "istable") || !db.call_method1("table_exists", (doctype,))?.is_truthy()? {
            return Ok(false);
        }
        let count: i64 = db.call_method1("estimate_count", (doctype,))?.extract()?;
        if count <= 100_000 {
            return Ok(false);
        }
        let recent = self.sql(
            &format!("SELECT `creation` FROM `tab{doctype}` ORDER BY `creation` DESC LIMIT 1"),
            vec![],
        )?;
        if recent.len()? == 0 {
            return Ok(false);
        }
        let made = self
            .py
            .module("frappe.utils.data")?
            .getattr("get_datetime")?
            .call1((recent.get_item(0)?.get_item(0)?,))?;
        let datetime = self.py.module("datetime")?;
        let limit = datetime
            .getattr("datetime")?
            .call_method0("now")?
            .add(datetime.getattr("timedelta")?.call1((-30,))?)?;
        made.gt(limit)
    }

    /// Meta invalidation (decision 0007, B1), once per transaction. Stock's per-process copy of
    /// `doctype_meta::{doctype}` is dropped by Redis client tracking when another process deletes
    /// the key (frappe:frappe/utils/redis_wrapper.py:483-502, 662-698). RFrappe keeps each meta
    /// with the token it was loaded under (`crate::meta_cache`), which every such delete deletes
    /// too, and compares the tokens of the site's kept metas in one `MGET` at the first lookup of
    /// each transaction: of a request, and again after a commit, a full rollback and RFrappe's own
    /// `clear_cache`. A meta whose token is missing or different is dropped.
    ///
    /// So a change committed by any process is seen by the next transaction. Within one
    /// transaction the metas stay, as stock's asynchronous invalidation allows. One race remains,
    /// stock's own: a transaction whose snapshot is older than the change can load the old rows
    /// and keep them under a new token.
    fn check_meta_tokens(&self) -> PyResult<()> {
        let db = self.db()?;
        if db.get().meta_txn(|t| t.checked) {
            return Ok(());
        }
        let kept: Vec<(String, crate::meta_cache::Token)> = lock(&META)
            .iter()
            .filter(|(k, _)| k.0 == self.site)
            .map(|(k, m)| (k.1.clone(), m.token.clone()))
            .collect();
        if !kept.is_empty() {
            let names: Vec<String> = kept.iter().map(|(n, _)| n.clone()).collect();
            let now = crate::meta_cache::current(self.py, &names)?;
            let mut dropped = Vec::new();
            for ((name, token), now) in kept.into_iter().zip(now) {
                if now.as_ref() == Some(&token) {
                    continue;
                }
                let key = (self.site.clone(), name);
                let mut meta = lock(&META);
                // Another thread may have loaded it again meanwhile.
                if meta.get(&key).is_some_and(|m| m.token == token) {
                    dropped.push((key.clone(), meta.remove(&key)));
                }
            }
            for ((_, name), _) in &dropped {
                self.note(|| format!("[meta] the token of {name} changed: its meta is dropped"));
            }
        }
        db.get().meta_txn(|t| t.checked = true);
        Ok(())
    }

    /// The meta if this process has already loaded it: the Rust side of stock's
    /// `client_cache.get_value(f"doctype_meta::{doctype}")` hit test (query.py:1979).
    pub fn meta_if_loaded(&self, doctype: &str) -> PyResult<Option<Arc<Loaded>>> {
        self.check_meta_tokens()?;
        let kept = lock(&META)
            .get(&(self.site.clone(), doctype.to_string()))
            .map(|m| m.loaded.clone());
        match kept {
            Some(m) => Ok(Some(m)),
            None => Ok(self
                .db()?
                .get()
                .meta_txn(|t| t.unkept.get(doctype).cloned())),
        }
    }

    pub fn meta(&self, doctype: &str) -> PyResult<Arc<Loaded>> {
        self.loaded(doctype)
    }

    /// The flags of a link target (`frappe.get_meta(target)` reads only these on the link path):
    /// `(istable, issingle, is_virtual, is_submittable)` from its `tabDocType` row.
    pub fn target_flags(&self, doctype: &str) -> PyResult<Option<(bool, bool, bool, bool)>> {
        let rows = self.sql_dicts(
            "select `istable`, `issingle`, `is_virtual`, `is_submittable` from `tabDocType` where `name`=%s",
            vec![self.s(doctype)],
        )?;
        let Some(row) = rows.first() else {
            return Ok(None);
        };
        let get = |k: &str| -> bool {
            row.get_item(k)
                .ok()
                .flatten()
                .and_then(|v| v.extract::<i64>().ok())
                .unwrap_or(0)
                != 0
        };
        Ok(Some((
            get("istable"),
            get("issingle"),
            get("is_virtual"),
            get("is_submittable"),
        )))
    }

    /// The site's merged hooks and `doc_events` (decision 0003).
    fn hooks_pair(&self) -> PyResult<(Hooks, Hooks)> {
        if self.flag_on("in_install_db")? {
            return Ok((Arc::new(Vec::new()), Arc::new(Vec::new())));
        }
        if let Some(hit) = lock(&HOOKS).get(&self.site).cloned() {
            return Ok(hit);
        }
        let apps: Vec<String> = self
            .frappe
            .getattr("get_installed_apps")?
            .call(
                (),
                Some(&[("_ensure_on_bench", true)].into_py_dict(self.py)?),
            )?
            .extract()?;
        let mut members = Vec::new();
        for app in &apps {
            members.push((app.clone(), self.app_members(app)?));
        }
        let merged = hooks::merge(&members).map_err(|e| PyTypeError::new_err(e.to_string()))?;
        let docs = hooks::doc_hooks(&merged);
        let pair = (Arc::new(merged), Arc::new(docs));
        lock(&HOOKS).insert(self.site.clone(), pair.clone());
        Ok(pair)
    }

    /// One app's hooks members: Frappe's own as Rust data, the others evaluated in Python.
    fn app_members(&self, app: &str) -> PyResult<Vec<(String, HookValue)>> {
        if app == "frappe" {
            let version: String = self.frappe.getattr("__version__")?.extract()?;
            return Ok(hooks::frappe_hooks(&version));
        }
        let raw = self.frappe.getattr("_evaluate_app_hooks")?.call1((app,))?;
        let mut out = Vec::new();
        for item in raw.try_iter()? {
            let item = item?;
            let name: String = item.get_item(0)?.extract()?;
            let value = to_hook(&item.get_item(1)?, app, &name)?;
            out.push((name, value));
        }
        Ok(out)
    }

    /// `frappe.get_hooks(hook)` as Rust data; Frappe's hooks that are not rebuilt fail visibly.
    pub fn hook(&self, name: &str) -> PyResult<Option<HookValue>> {
        if hooks::NOT_BUILT.contains(&name) {
            return Err(PyNotImplementedError::new_err(format!(
                "Frappe's own hook {name:?} is not rebuilt in RFrappe yet"
            )));
        }
        // Decision 0003 point 4: a patched frappe.get_hooks is what Frappe's code sees.
        let current = self.frappe.getattr("get_hooks")?;
        let original = self.frappe.getattr("_original_get_hooks")?;
        if !current.is(&original) {
            let value = current.call1((name,))?;
            return Ok(Some(to_hook(&value, "(patched get_hooks)", name)?));
        }
        let (merged, _) = self.hooks_pair()?;
        Ok(merged
            .iter()
            .find(|(k, _)| k.as_str() == Some(name))
            .map(|(_, v)| v.clone()))
    }

    /// A hook as the apps define it, Frappe's own members included only where rebuilt; for the
    /// predicates over hooks Frappe defines but RFrappe has not rebuilt.
    pub fn merged_hook(&self, name: &str) -> PyResult<Option<HookValue>> {
        let (merged, _) = self.hooks_pair()?;
        Ok(merged
            .iter()
            .find(|(k, _)| k.as_str() == Some(name))
            .map(|(_, v)| v.clone()))
    }

    pub fn hook_strings(&self, name: &str) -> PyResult<Vec<String>> {
        Ok(self.hook(name)?.map(|v| v.strings()).unwrap_or_default())
    }

    /// Hook resolution (decision 0003): the `doc_events` handlers for `doctype` and `method`.
    pub fn doc_event_handlers(&self, doctype: &str, method: &str) -> PyResult<Vec<String>> {
        let current = self.frappe.getattr("get_hooks")?;
        let original = self.frappe.getattr("_original_get_hooks")?;
        if !current.is(&original) {
            let events = self
                .hook("doc_events")?
                .unwrap_or(HookValue::Dict(Vec::new()));
            let docs = hooks::doc_hooks(&[(HookValue::str("doc_events"), events)]);
            return Ok(hooks::doc_event_handlers(&docs, doctype, method));
        }
        let (_, docs) = self.hooks_pair()?;
        Ok(hooks::doc_event_handlers(&docs, doctype, method))
    }

    /// `frappe.get_roles(user)` (frappe:frappe/permissions.py:548-582), built in
    /// `crate::permissions` over stock's `roles` hash.
    pub fn roles(&self, user: &str) -> PyResult<Vec<String>> {
        crate::permissions::get_roles(self, user)
    }
}

/// The DocType's child tables in stock's order (`DOCTYPE_TABLE_FIELDS`,
/// frappe:frappe/model/document.py:81-87).
pub(crate) const DOCTYPE_TABLES: [(&str, &str); 5] = [
    ("DocField", "fields"),
    ("DocPerm", "permissions"),
    ("DocType Action", "actions"),
    ("DocType Link", "links"),
    ("DocType State", "states"),
];

/// A row as a Document of `doctype` holds it: `doctype` first.
fn with_doctype(doctype: &str, row: Row) -> Row {
    let mut out = Row::new();
    out.insert("doctype".into(), Value::from(doctype));
    out.extend(row.into_iter().filter(|(k, _)| k != "doctype"));
    out
}

/// `Document.append(parentfield, row)` on a DocType (frappe:frappe/model/document.py:2468-2568):
/// the row's keys, then the child table's other columns as None, with its parent and `idx` set.
fn child_row(
    doctype: &str,
    parentfield: &str,
    parent: &str,
    row: Row,
    columns: &[String],
    siblings: usize,
) -> Row {
    let mut out = with_doctype(doctype, row);
    for column in columns {
        if !out.contains_key(column) {
            out.insert(column.clone(), Value::Null);
        }
    }
    out.insert("parent".into(), Value::from(parent));
    out.insert("parenttype".into(), Value::from("DocType"));
    out.insert("parentfield".into(), Value::from(parentfield));
    if out.get("idx").and_then(Value::as_i64).unwrap_or(0) == 0 {
        out.insert("idx".into(), Value::from(siblings as i64 + 1));
    }
    out
}

/// Drop the cached metadata and hooks of every site (`frappe.clear_cache`).
pub(crate) fn clear_caches() {
    let dropped = (
        std::mem::take(&mut *lock(&META)),
        std::mem::take(&mut *lock(&HOOKS)),
    );
    drop(dropped);
}

/// The metadata part of `frappe.clear_cache`, for the connection it runs on too.
fn clear_caches_of(py: Python<'_>) -> PyResult<()> {
    clear_caches();
    if let Some(db) = crate::current_db_opt(py)? {
        db.get().forget_meta_txn();
    }
    Ok(())
}

/// The DocTypes of the site whose metadata this process keeps, for this transaction or longer.
pub(crate) fn kept_metas(py: Python<'_>) -> PyResult<Vec<String>> {
    let ctx = Ctx::new(py)?;
    let mut names: Vec<String> = lock(&META)
        .keys()
        .filter(|(site, _)| *site == ctx.site)
        .map(|(_, doctype)| doctype.clone())
        .collect();
    let unkept: Vec<String> = ctx
        .db()?
        .get()
        .meta_txn(|t| t.unkept.keys().cloned().collect());
    names.extend(unkept);
    Ok(names)
}

/// Drop the kept metadata of `doctypes`: the part of `frappe.clear_cache(doctype=...)` that stock's
/// deleted `doctype_meta` keys are, for this process.
pub(crate) fn forget_metas(py: Python<'_>, doctypes: &[String]) -> PyResult<()> {
    let ctx = Ctx::new(py)?;
    let db = ctx.db()?;
    for doctype in doctypes {
        let kept = lock(&META).remove(&(ctx.site.clone(), doctype.clone()));
        let unkept = db.get().meta_txn(|t| t.unkept.remove(doctype));
        drop((kept, unkept));
    }
    Ok(())
}

pub(crate) use crate::permissions::check_doctype_permission;

/// `frappe.permissions.has_permission` (frappe:frappe/permissions.py:80-226), built in
/// `crate::permissions`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn has_permission<'py>(
    ctx: &Ctx<'py>,
    doctype: &str,
    ptype: &str,
    doc: Option<&Bound<'py, PyAny>>,
    user: Option<&str>,
    debug: bool,
    ignore_share_permissions: bool,
    print_logs: bool,
) -> PyResult<bool> {
    crate::permissions::has_permission(
        ctx,
        &crate::permissions::Check {
            doctype,
            ptype,
            doc,
            user,
            parent_doctype: None,
            print_logs,
            debug,
            ignore_share_permissions,
        },
    )
}

/// `frappe.has_permission(..., throw=...)` (frappe:frappe/__init__.py:621-664).
#[allow(clippy::too_many_arguments)]
pub(crate) fn frappe_has_permission<'py>(
    ctx: &Ctx<'py>,
    doctype: &str,
    ptype: &str,
    doc: Option<&Bound<'py, PyAny>>,
    user: Option<&str>,
    throw: bool,
    debug: bool,
    ignore_share_permissions: bool,
) -> PyResult<bool> {
    crate::permissions::frappe_has_permission(
        ctx,
        doctype,
        ptype,
        doc,
        user,
        throw,
        None,
        debug,
        ignore_share_permissions,
    )
}

#[pyfunction]
#[pyo3(signature = (user=None))]
fn get_roles(py: Python<'_>, user: Option<String>) -> PyResult<Vec<String>> {
    let ctx = Ctx::new(py)?;
    let user = match user {
        Some(u) => u,
        None => ctx.user()?,
    };
    ctx.roles(&user)
}

/// A row of a DocType's metadata for Python, put into the empty dict `out`: `creation` and `modified` are
/// datetimes, as the driver gives them to stock's Meta (frappe:frappe/model/meta.py:46, 1090).
fn meta_row_into<'py>(out: Bound<'py, PyAny>, row: &Row) -> PyResult<Bound<'py, PyAny>> {
    let py = out.py();
    for (key, value) in row {
        out.set_item(key, json_to_py(py, value)?)?;
    }
    for key in ["creation", "modified"] {
        if let Some(text) = row.get(key).and_then(|v| v.as_str()) {
            let when = py
                .module("datetime")?
                .getattr("datetime")?
                .call_method1("fromisoformat", (text,))?;
            out.set_item(key, when)?;
        }
    }
    Ok(out)
}

/// `frappe.get_meta(doctype, cached)` as a dict for the Python `Meta`: the attributes of stock's
/// Meta in its order (the DocType row, its child tables, what Property Setters added,
/// `is_large_table`), and what the Python class derives from. The rows of the tables are `MetaRow`s.
#[pyfunction]
#[pyo3(signature = (doctype, cached=true))]
fn get_meta<'py>(py: Python<'py>, doctype: &str, cached: bool) -> PyResult<Bound<'py, PyDict>> {
    let ctx = Ctx::new(py)?;
    let loaded = if cached {
        ctx.meta(doctype)?
    } else {
        ctx.reload_meta(doctype)?
    };
    let attributes = PyDict::new(py);
    attributes.set_item("doctype", "DocType")?;
    let row = meta_row_into(PyDict::new(py).into_any(), &loaded.meta.row)?;
    let meta_row = py.module("frappe.model.meta")?.getattr("MetaRow")?;
    let columns: Vec<&String> = loaded.meta.row.keys().collect();
    for key in &columns[..loaded.row_columns] {
        attributes.set_item(key.as_str(), row.get_item(key.as_str())?)?;
    }
    for (rows, (_, parentfield)) in [
        &loaded.fields,
        &loaded.perms,
        &loaded.actions,
        &loaded.links,
        &loaded.states,
    ]
    .into_iter()
    .zip(DOCTYPE_TABLES)
    {
        let table = PyList::empty(py);
        for r in rows {
            table.append(meta_row_into(meta_row.call0()?, r)?)?;
        }
        attributes.set_item(parentfield, table)?;
    }
    for key in &columns[loaded.row_columns..] {
        attributes.set_item(key.as_str(), row.get_item(key.as_str())?)?;
    }
    if let Some(large) = loaded.is_large_table {
        attributes.set_item("is_large_table", large)?;
    }
    let out = PyDict::new(py);
    out.set_item("attributes", attributes)?;
    out.set_item("valid_columns", loaded.meta.valid_columns())?;
    out.set_item("table_order", loaded.meta.table_order.clone())?;
    Ok(out)
}

/// `frappe.get_hooks(hook, default, app_name)` (frappe:frappe/__init__.py:1009-1036).
#[pyfunction]
#[pyo3(signature = (hook=None, default=None, app_name=None))]
fn get_hooks<'py>(
    py: Python<'py>,
    hook: Option<&str>,
    default: Option<Bound<'py, PyAny>>,
    app_name: Option<&str>,
) -> PyResult<Bound<'py, PyAny>> {
    let ctx = Ctx::new(py)?;
    let Some(hook) = hook else {
        return Err(PyNotImplementedError::new_err(
            "frappe.get_hooks() without a hook name: Frappe's own hooks are only partly rebuilt in RFrappe",
        ));
    };
    // Another app's hook of that name is its own, whatever Frappe's is.
    if hooks::NOT_BUILT.contains(&hook) && app_name.is_none_or(|app| app == "frappe") {
        return Err(PyNotImplementedError::new_err(format!(
            "Frappe's own hook {hook:?} is not rebuilt in RFrappe yet"
        )));
    }
    let value = match app_name {
        Some(app) => {
            let merged = hooks::merge(&[(app.to_string(), ctx.app_members(app)?)])
                .map_err(|e| PyTypeError::new_err(e.to_string()))?;
            merged
                .into_iter()
                .find(|(k, _)| k.as_str() == Some(hook))
                .map(|(_, v)| v)
        }
        None => {
            let (merged, _) = ctx.hooks_pair()?;
            merged
                .iter()
                .find(|(k, _)| k.as_str() == Some(hook))
                .map(|(_, v)| v.clone())
        }
    };
    match value {
        Some(v) => hook_to_py(py, &v),
        None => Ok(default.unwrap_or_else(|| PyList::empty(py).into_any())),
    }
}

/// `load_from_db`'s error for a DocType row that is not there (frappe:frappe/model/document.py:
/// 533-537).
///
/// For `Translation` itself the error is raised without `frappe.throw` and its translations: they
/// read that same DocType, which on stock recurses to Python's limit before the lookup gives up
/// (frappe:frappe/translate.py:154-159 suppresses the error).
fn doctype_not_found(py: Python<'_>, name: &Bound<'_, PyAny>) -> PyErr {
    let raise = || -> PyResult<()> {
        let exc = py
            .module("frappe.exceptions")?
            .getattr("DoesNotExistError")?;
        let kw = [("doctype", "DocType")].into_py_dict(py)?;
        if name.eq("Translation")? {
            let text = format!("DocType {name} not found");
            return Err(PyErr::from_value(exc.call((text,), Some(&kw))?));
        }
        let text = PyString::new(py, &crate::utils::tr_s(py, "{0} {1} not found")?)
            .call_method1("format", (crate::utils::tr_s(py, "DocType")?, name))?;
        py.module("frappe")?
            .getattr("throw")?
            .call1((text, exc.call((), Some(&kw))?))
            .map(|_| ())
    };
    match raise() {
        Err(e) => e,
        Ok(()) => PyNotImplementedError::new_err("frappe.throw returned"),
    }
}

/// The DocType `get_meta` loads for an argument that is no `str`: stock looks its row up with it as
/// the filter (frappe:frappe/model/document.py:525-537), so None finds none.
#[pyfunction]
fn meta_doctype_of<'py>(
    py: Python<'py>,
    doctype: Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyAny>> {
    if doctype.is_instance(&py.module("frappe.model.document")?.getattr("Document")?)? {
        return Err(PyNotImplementedError::new_err(
            "get_meta of a DocType document is not implemented in RFrappe yet",
        ));
    }
    let args = [
        ("doctype", PyString::new(py, "DocType").into_any()),
        ("filters", doctype.clone()),
        ("fieldname", PyString::new(py, "*").into_any()),
        ("for_update", py.None().into_bound(py)),
        ("as_dict", true.into_bound_py_any(py)?),
    ];
    let row = py.module("frappe")?.getattr("db")?.call_method(
        "get_value",
        (),
        Some(&args.into_py_dict(py)?),
    )?;
    if !row.is_truthy()? {
        return Err(doctype_not_found(py, &doctype));
    }
    row.get_item("name")
}

/// `(module path, class name, whether the DocType exists, the override of the last app that has one, the
/// extensions of every app)`.
type ControllerSpec<'py> = (
    String,
    String,
    bool,
    Option<Bound<'py, PyAny>>,
    Option<Bound<'py, PyAny>>,
);

/// Where the controller of a DocType is (frappe:frappe/model/document.py:127-148, 219): `None` for a
/// custom DocType (the base class; NestedSet if it is a tree), else what `get_controller` puts together.
/// An unknown DocType is looked for in Core, as in stock.
#[pyfunction]
fn controller_spec<'py>(
    py: Python<'py>,
    doctype: &str,
    module_app: Bound<'py, PyAny>,
) -> PyResult<Option<ControllerSpec<'py>>> {
    let ctx = Ctx::new(py)?;
    let (mut module, mut exists) = ("Core".to_string(), true);
    let own = py
        .module("frappe.model.document")?
        .getattr("DOCTYPES_FOR_DOCTYPE")?;
    if !own.contains(doctype)? {
        let row = ctx.frappe.getattr("db")?.call_method(
            "get_value",
            ("DocType", doctype, ("module", "custom", "is_tree")),
            Some(&[("as_dict", true)].into_py_dict(py)?),
        )?;
        exists = row.is_truthy()?;
        if exists {
            if row.get_item("custom")?.is_truthy()? {
                if row.get_item("is_tree")?.is_truthy()? {
                    return Ok(Some((
                        "frappe.utils.nestedset".into(),
                        "NestedSet".into(),
                        true,
                        None,
                        None,
                    )));
                }
                return Ok(None);
            }
            module = row.get_item("module")?.str()?.to_string();
        }
    }
    let get_hooks = ctx.frappe.getattr("get_hooks")?;
    let classes = |by_doctype: Bound<'py, PyAny>| -> PyResult<Option<Bound<'py, PyAny>>> {
        let paths = by_doctype.call_method1("get", (doctype,))?;
        Ok(if paths.is_truthy()? {
            Some(paths)
        } else {
            None
        })
    };
    let overrides = get_hooks.call1(("override_doctype_class",))?;
    let own_class = if overrides.is_truthy()? {
        classes(overrides)?
            .map(|paths| paths.get_item(-1))
            .transpose()?
    } else {
        None
    };
    let extensions = classes(get_hooks.call1(("extend_doctype_class", PyDict::new(py)))?)?;
    let scrub = frappe_core::context::scrub;
    let folder = scrub(&module);
    let app: Option<String> = module_app
        .get_item(&folder)
        .ok()
        .and_then(|a| a.extract().ok());
    let Some(app) = app else {
        let text = crate::utils::tr_s(py, "Module {} not found")?.replacen("{}", &module, 1);
        return Err(ctx.throw(&text, "DoesNotExistError"));
    };
    let name = scrub(doctype);
    Ok(Some((
        format!("{app}.{folder}.doctype.{name}.{name}"),
        doctype.replace([' ', '-'], ""),
        exists,
        own_class,
        extensions,
    )))
}

/// `clean_html` (frappe:frappe/utils/html_utils.py:30-57) for the subset RFrappe builds; the
/// rest fails visibly (`frappe_core::html`).
#[pyfunction]
fn clean_html(html: &str) -> PyResult<String> {
    frappe_core::html::clean_html(html).map_err(|what| {
        PyNotImplementedError::new_err(format!(
            "RFrappe does not build HTML sanitising (clean_html) of {what} yet"
        ))
    })
}

#[pyfunction]
fn clear_cache(py: Python<'_>) -> PyResult<()> {
    clear_caches_of(py)
}

pub fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    LazyLock::force(&META);
    LazyLock::force(&HOOKS);
    module.add_function(wrap_pyfunction!(get_meta, module)?)?;
    module.add_function(wrap_pyfunction!(get_hooks, module)?)?;
    module.add_function(wrap_pyfunction!(get_roles, module)?)?;
    module.add_function(wrap_pyfunction!(controller_spec, module)?)?;
    module.add_function(wrap_pyfunction!(meta_doctype_of, module)?)?;
    module.add_function(wrap_pyfunction!(clear_cache, module)?)?;
    module.add_function(wrap_pyfunction!(clean_html, module)?)?;
    Ok(())
}
