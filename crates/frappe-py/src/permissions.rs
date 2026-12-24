//! `frappe.permissions`, `frappe.share.get_shared`, User Permissions and field permissions
//! (`frappe.model.get_permitted_fields`, `Meta.get_permlevel_access`, `Meta.get_masked_fields`,
//! `frappe.model.utils.mask`), rebuilt in Rust (BOT-03 batch 3; ARC-01 permission decisions).
//!
//! Rust decides; app hooks (`has_permission`, `permission_query_conditions`) are called in
//! Python as stock calls them, and Frappe's own handlers that are rebuilt run here
//! (`frappe_core::hooks::BUILT_PERMISSION_HANDLERS`); the others fail visibly. Reads go through
//! the same calls stock makes (`frappe.get_all`, `frappe.db.exists`, the query builder), so the
//! statements are stock's. Shared cache entries follow decision 0005: `roles` and
//! `user_permissions` are stock's plain-data Redis hashes; masked fields, which stock caches as
//! pickled DocField Documents, are computed per call and never shared.
//!
//! No lock is held across a Python call (ARC-04).

use crate::imports::Modules;
use crate::qb::RunQuery;
use crate::site::{Ctx, Loaded};
use crate::utils::{frappe, kw, s, tr_s};
use frappe_core::hooks::BUILT_PERMISSION_HANDLERS;
use frappe_core::meta::{DocField, DocPerm};
use frappe_core::perm::{self, RolePerms};
use frappe_core::value::bold;
use pyo3::exceptions::{PyNotImplementedError, PyTypeError};
use pyo3::prelude::*;
use pyo3::types::{PyBool, PyDict, PyList, PyString, PyTuple};
use std::sync::Arc;

type R<'py> = PyResult<Bound<'py, PyAny>>;

const CHECK_LOGS: &str = "has_permission_check_logs";

/// `frappe.model.CORE_DOCTYPES` (frappe:frappe/model/__init__.py:104-125), which query.py imports
/// as `PERMITTED_CORE_DOCTYPES` (frappe:frappe/database/query.py:23).
pub(crate) const MODEL_CORE_DOCTYPES: &[&str] = &[
    "DefaultValue",
    "DocType",
    "DocField",
    "DocPerm",
    "DocType Action",
    "DocType Link",
    "User",
    "Role",
    "Has Role",
    "Page",
    "Module Def",
    "Print Format",
    "Report",
    "Customize Form",
    "Customize Form Field",
    "Property Setter",
    "Custom Field",
    "Client Script",
];
/// `Meta.special_doctypes` (frappe:frappe/model/meta.py:129-139).
const SPECIAL_DOCTYPES: &[&str] = &[
    "DocField",
    "DocPerm",
    "DocType",
    "Module Def",
    "DocType Action",
    "DocType Link",
    "DocType State",
];
/// frappe:frappe/core/doctype/user/user.py `STANDARD_USERS`.
const STANDARD_USERS: &[&str] = &["Guest", "Administrator"];

fn not_built(what: &str, lines: &str) -> PyErr {
    PyNotImplementedError::new_err(format!(
        "{what} is not built in RFrappe yet (stock: {lines})"
    ))
}

/// `_(template).format(*args)`.
fn tf(py: Python<'_>, template: &str, args: &[&str]) -> PyResult<String> {
    let t = frappe(py)?.getattr("_")?.call1((template,))?;
    let args: Vec<Bound<'_, PyAny>> = args.iter().map(|a| s(py, a)).collect();
    t.call_method1("format", PyTuple::new(py, args)?)?.extract()
}

fn get<'py>(o: &Bound<'py, PyAny>, key: &str) -> R<'py> {
    o.call_method1("get", (key,))
}

fn get_str(o: &Bound<'_, PyAny>, key: &str) -> PyResult<Option<String>> {
    let v = get(o, key)?;
    if v.is_none() {
        return Ok(None);
    }
    Ok(Some(v.str()?.to_string()))
}

fn truthy_key(o: &Bound<'_, PyAny>, key: &str) -> PyResult<bool> {
    get(o, key)?.is_truthy()
}

fn session_user(ctx: &Ctx<'_>, user: Option<&str>) -> PyResult<String> {
    match user {
        Some(u) if !u.is_empty() => Ok(u.to_string()),
        _ => ctx.user(),
    }
}

fn frappe_dict<'py>(py: Python<'py>) -> R<'py> {
    py.module("frappe.types.frappedict")?
        .getattr("_dict")?
        .call0()
}

/// `frappe.get_all(doctype, **kwargs)`, as stock's code calls it.
fn get_all<'py>(py: Python<'py>, doctype: &str, kwargs: &[(&str, Bound<'py, PyAny>)]) -> R<'py> {
    frappe(py)?
        .getattr("get_all")?
        .call((doctype,), Some(&kw(py, kwargs)?))
}

/// A System Settings Check, by Python truth as stock tests it.
pub(crate) fn setting_on(py: Python<'_>, key: &str) -> PyResult<bool> {
    crate::utils::system_setting(py, key)?.is_truthy()
}

// ---- roles ---------------------------------------------------------------------------------------

/// `get_roles(user)` (frappe:frappe/permissions.py:548-582): through stock's `roles` hash
/// (`frappe.cache.hget("roles", user, get)`, decision 0005), computed with stock's query on a
/// miss.
pub(crate) fn get_roles(ctx: &Ctx<'_>, user: &str) -> PyResult<Vec<String>> {
    let py = ctx.py;
    if user.is_empty() || user == perm::GUEST_ROLE {
        return Ok(vec![perm::GUEST_ROLE.into()]);
    }
    if let Some(v) = crate::cache::hget(py, "roles", user)? {
        return v.extract();
    }
    let roles: Vec<String> = if user == "Administrator" {
        get_all(py, "Role", &[("pluck", s(py, "name"))])?.extract()?
    } else {
        let qb = frappe(py)?.getattr("qb")?;
        let table = qb.call_method1("DocType", ("Has Role",))?;
        let automatic = PyTuple::new(py, perm::AUTOMATIC_ROLES)?;
        let cond = table
            .getattr("parenttype")?
            .eq_obj("User")?
            .bitand(table.getattr("parent")?.eq_obj(user)?)?
            .bitand(table.getattr("role")?.call_method1("notin", (automatic,))?)?;
        let stored: Vec<String> = qb
            .call_method1("from_", (&table,))?
            .call_method1("where", (cond,))?
            .call_method1("select", (table.getattr("role")?,))?
            .run_query_with(Some(&kw(
                py,
                &[("pluck", true.into_pyobject(py)?.to_owned().into_any())],
            )?))?
            .extract()?;
        let mut roles = stored;
        roles.push(perm::ALL_USER_ROLE.into());
        roles.push(perm::GUEST_ROLE.into());
        if is_system_user(ctx, user)? {
            roles.push(perm::SYSTEM_USER_ROLE.into());
        }
        roles
    };
    crate::cache::hset(py, "roles", user, PyList::new(py, &roles)?.as_any())?;
    Ok(roles)
}

/// `is_system_user` (frappe:frappe/permissions.py:920-921): `get_cached_value("User", user,
/// "user_type")`, through RFrappe's per-request row cache (decision 0005, amendment).
pub(crate) fn is_system_user(ctx: &Ctx<'_>, user: &str) -> PyResult<bool> {
    let row = crate::utils::cached_row(ctx.py, "User", &s(ctx.py, user))?;
    Ok(match row {
        Some(r) => get_str(&r, "user_type")?.as_deref() == Some("System User"),
        None => false,
    })
}

trait EqObj<'py> {
    fn eq_obj(&self, v: &str) -> R<'py>;
}

impl<'py> EqObj<'py> for Bound<'py, PyAny> {
    fn eq_obj(&self, v: &str) -> R<'py> {
        self.rich_compare(v, pyo3::basic::CompareOp::Eq)
    }
}

// ---- rights and role permissions -----------------------------------------------------------------

/// `get_doctype_ptype_map().get(doctype, [])` (frappe:frappe/core/doctype/permission_type/
/// permission_type.py:153-163), through the Python `site_cache` wrapper so stock's per-process
/// cache and its `clear_cache` apply.
fn custom_rights(py: Python<'_>, doctype: &str) -> PyResult<Vec<String>> {
    let map = py
        .module("frappe.core.doctype.permission_type.permission_type")?
        .getattr("get_doctype_ptype_map")?
        .call0()?;
    map.call_method1("get", (doctype, PyList::empty(py)))?
        .extract()
}

/// `get_rights(doctype)` (frappe:frappe/permissions.py:784-788).
pub(crate) fn get_rights(py: Python<'_>, doctype: Option<&str>) -> PyResult<Vec<String>> {
    match doctype {
        None => Ok(perm::rights(&[])),
        Some(dt) => Ok(perm::rights(&custom_rights(py, dt)?)),
    }
}

/// `get_doctype_ptype_map` body (permission_type.py:154-163).
#[pyfunction]
fn doctype_ptype_map<'py>(py: Python<'py>) -> R<'py> {
    let rows = get_all(
        py,
        "Permission Type",
        &[
            (
                "fields",
                PyList::new(py, ["perm_type", "doc_type"])?.into_any(),
            ),
            ("order_by", s(py, "perm_type")),
            ("limit", 0i64.into_pyobject(py)?.into_any()),
        ],
    )?;
    let out = PyDict::new(py);
    for row in rows.try_iter()? {
        let row = row?;
        let dt = get(&row, "doc_type")?;
        let pt = get(&row, "perm_type")?;
        let list = match out.get_item(&dt)? {
            Some(l) => l,
            None => {
                let l = PyList::empty(py).into_any();
                out.set_item(&dt, &l)?;
                l
            }
        };
        if !list.contains(&pt)? {
            list.call_method1("append", (pt,))?;
        }
    }
    Ok(out.into_any())
}

/// The DocPerm rows of a meta with every column, custom rights included.
fn perm_rows(loaded: &Loaded) -> Vec<DocPerm> {
    loaded.perms.iter().map(DocPerm::from_row).collect()
}

/// `allow_everything(doctype)` (frappe:frappe/permissions.py:791-793) as stock's plain dict.
fn allow_everything_py<'py>(py: Python<'py>, doctype: &str) -> R<'py> {
    let d = PyDict::new(py);
    for r in get_rights(py, Some(doctype))? {
        d.set_item(r, 1)?;
    }
    Ok(d.into_any())
}

/// `get_role_permissions(meta, user, is_owner)` (frappe:frappe/permissions.py:284-344): the dict
/// stock returns, cached in `frappe.local.role_permissions` under stock's key.
pub(crate) fn role_permissions_py<'py>(
    ctx: &Ctx<'py>,
    doctype: &str,
    user: Option<&str>,
    is_owner: bool,
    debug: bool,
) -> R<'py> {
    let py = ctx.py;
    let loaded = ctx.meta(doctype)?;
    let name = loaded.meta.name.clone();
    let user = session_user(ctx, user)?;
    let key = PyTuple::new(
        py,
        [
            s(py, &name),
            s(py, &user),
            is_owner.into_pyobject(py)?.to_owned().into_any(),
        ],
    )?;
    if user == "Administrator" {
        return allow_everything_py(py, &name);
    }
    let cache = frappe(py)?.getattr("local")?.getattr("role_permissions")?;
    let hit = cache.call_method1("get", (&key,))?;
    if hit.is_truthy()? && !debug {
        return Ok(hit);
    }
    let roles = get_roles(ctx, &user)?;
    let rights = get_rights(py, Some(&name))?;
    let rp = perm::role_permissions_for(&perm_rows(&loaded), &roles, is_owner, &rights);
    let out = role_perms_to_py(py, &rp)?;
    cache.set_item(&key, &out)?;
    Ok(out)
}

fn role_perms_to_py<'py>(py: Python<'py>, rp: &RolePerms) -> R<'py> {
    let out = frappe_dict(py)?;
    let if_owner = PyDict::new(py);
    out.set_item("if_owner", &if_owner)?;
    out.set_item("has_if_owner_enabled", rp.has_if_owner_enabled)?;
    for ptype in &rp.order {
        out.set_item(ptype, rp.get(ptype) as i64)?;
        if let Some(v) = rp.if_owner.get(ptype) {
            if_owner.set_item(ptype, *v as i64)?;
        }
    }
    Ok(out)
}

/// `frappe.only_has_select_perm` (frappe:frappe/__init__.py:609-618).
pub(crate) fn only_has_select_perm(
    ctx: &Ctx<'_>,
    doctype: &str,
    user: Option<&str>,
) -> PyResult<bool> {
    let user = session_user(ctx, user)?;
    let rp = role_permissions_py(ctx, doctype, Some(&user), false, false)?;
    Ok(truthy_key(&rp, "select")? && !truthy_key(&rp, "read")?)
}

// ---- has_permission ------------------------------------------------------------------------------

fn flags<'py>(ctx: &Ctx<'py>) -> R<'py> {
    ctx.frappe.getattr("local")?.getattr("flags")
}

/// `push_perm_check_log` (frappe:frappe/permissions.py:815-820).
fn push_perm_check_log(ctx: &Ctx<'_>, log: &str) -> PyResult<()> {
    let logs = flags(ctx)?.call_method1("get", (CHECK_LOGS,))?;
    if !logs.is_none() {
        logs.call_method1("append", (log,))?;
    }
    Ok(())
}

/// Arguments of `frappe.permissions.has_permission` (frappe:frappe/permissions.py:80-91).
pub(crate) struct Check<'a, 'py> {
    pub doctype: &'a str,
    pub ptype: &'a str,
    pub doc: Option<&'a Bound<'py, PyAny>>,
    pub user: Option<&'a str>,
    pub parent_doctype: Option<&'a str>,
    pub print_logs: bool,
    pub debug: bool,
    pub ignore_share_permissions: bool,
}

/// `has_permission` with its `print_has_permission_check_logs` wrapper (frappe:frappe/
/// permissions.py:43-65, 80-226): with `print_logs`, the reasons for a refusal are collected in
/// `frappe.flags.has_permission_check_logs` and shown with `msgprint` when the user checks their
/// own permission. Like stock, an exception leaves the flag in place.
pub(crate) fn has_permission(ctx: &Ctx<'_>, c: &Check<'_, '_>) -> PyResult<bool> {
    if c.debug {
        return Err(not_built(
            "has_permission(debug=True), the permission debug log",
            "frappe:frappe/permissions.py:67-77",
        ));
    }
    let flags = flags(ctx)?;
    let self_perm_check = match c.user {
        Some(u) if !u.is_empty() => u == ctx.user()?,
        _ => true,
    };
    if c.print_logs {
        flags.set_item(CHECK_LOGS, PyList::empty(ctx.py))?;
    }
    let result = decide(ctx, c)?;
    if !result && self_perm_check && c.print_logs {
        let logs = flags.call_method1("get", (CHECK_LOGS,))?;
        if logs.is_truthy()? {
            let parts: Vec<String> = logs
                .try_iter()?
                .map(|l| l?.str().map(|s| s.to_string()))
                .collect::<PyResult<_>>()?;
            ctx.msgprint(&parts.join("<br>"))?;
        }
    }
    if c.print_logs {
        flags.call_method1("pop", (CHECK_LOGS, ctx.py.None()))?;
    }
    Ok(result)
}

fn is_str_or_int(o: &Bound<'_, PyAny>) -> bool {
    o.is_instance_of::<PyString>() || o.is_instance_of::<pyo3::types::PyInt>()
}

/// `get_lazy_doc(doctype, name)` for a permission check (frappe:frappe/permissions.py:139-141):
/// the child rows are read when first used.
fn load_doc<'py>(ctx: &Ctx<'py>, doctype: &str, name: &Bound<'py, PyAny>) -> R<'py> {
    ctx.frappe.getattr("get_lazy_doc")?.call1((doctype, name))
}

/// The body of `has_permission` (frappe:frappe/permissions.py:104-226).
fn decide(ctx: &Ctx<'_>, c: &Check<'_, '_>) -> PyResult<bool> {
    let py = ctx.py;
    let user = session_user(ctx, c.user)?;
    let (doctype, ptype) = (c.doctype, c.ptype);
    if user == "Administrator" {
        ctx.note(|| {
            format!("[perm] rust:permissions::has_permission {ptype} {doctype}: Administrator")
        });
        return Ok(true);
    }
    if ptype == "share" && setting_on(py, "disable_document_sharing")? {
        return Ok(false);
    }
    if crate::engine::is_table(py, doctype)? {
        return has_child_permission(
            ctx,
            doctype,
            ptype,
            c.doc,
            &user,
            c.parent_doctype,
            c.print_logs,
            c.debug,
        );
    }
    let loaded = ctx.meta(doctype)?;
    let meta = &loaded.meta;
    let mut doc: Option<Bound<'_, PyAny>> = c.doc.cloned();
    if doc.is_none() && meta.issingle && !meta.is_virtual {
        doc = Some(s(py, &meta.name));
    }
    let mut perm = if let Some(d) = doc.clone() {
        let d = if is_str_or_int(&d) {
            load_doc(ctx, &meta.name, &d)?
        } else {
            d
        };
        doc = Some(d.clone());
        let perms = get_doc_permissions(ctx, &d, Some(&user), Some(ptype), c.debug)?;
        let perm = get(&perms, ptype)?.is_truthy()?;
        if !perm
            && !flags(ctx)?
                .call_method1("get", (CHECK_LOGS,))?
                .is_truthy()?
        {
            let mut msg = tf(
                py,
                "User {0} does not have access to this document",
                &[&bold(&user)],
            )?;
            let dt: String = d.getattr("doctype")?.extract()?;
            if meta.issingle {
                msg.push_str(&format!(": {}", tr_s(py, &dt)?));
            } else if has_permission(
                ctx,
                &Check {
                    doctype: &dt,
                    ptype: "read",
                    doc: None,
                    user: None,
                    parent_doctype: None,
                    print_logs: false,
                    debug: false,
                    ignore_share_permissions: false,
                },
            )? {
                msg.push_str(&format!(
                    ": {} - {}",
                    tr_s(py, &dt)?,
                    d.getattr("name")?.str()?
                ));
            }
            push_perm_check_log(ctx, &msg)?;
        }
        perm
    } else {
        if ptype == "submit" && !meta.is_submittable {
            push_perm_check_log(ctx, &tr_s(py, "Document Type is not submittable")?)?;
            return Ok(false);
        }
        if ptype == "import" && !meta.allow_import {
            push_perm_check_log(ctx, &tr_s(py, "Document Type is not importable")?)?;
            return Ok(false);
        }
        let rp = role_permissions_py(ctx, doctype, Some(&user), false, c.debug)?;
        let perm = get(&rp, ptype)?.is_truthy()?;
        if !perm {
            push_perm_check_log(
                ctx,
                &tf(
                    py,
                    "User {0} does not have doctype access via role permission for document {1}",
                    &[&bold(&user), &bold(&tr_s(py, doctype)?)],
                )?,
            )?;
        }
        perm
    };
    if !perm && !c.ignore_share_permissions {
        perm = false_if_not_shared(ctx, doctype, ptype, doc.as_ref(), &user)?;
    }
    if !perm && ptype == "select" {
        perm = has_permission(
            ctx,
            &Check {
                ptype: "read",
                doc: doc.as_ref(),
                user: Some(&user),
                ..*c
            },
        )?;
    }
    ctx.note(|| {
        format!("[perm] rust:permissions::has_permission {ptype} {doctype} {user}: {perm}")
    });
    Ok(perm)
}

/// `false_if_not_shared` (frappe:frappe/permissions.py:179-207).
fn false_if_not_shared(
    ctx: &Ctx<'_>,
    doctype: &str,
    ptype: &str,
    doc: Option<&Bound<'_, PyAny>>,
    user: &str,
) -> PyResult<bool> {
    let py = ctx.py;
    let custom = custom_rights(py, doctype)?;
    if !perm::SHARE_RIGHTS.contains(&ptype) && !custom.iter().any(|c| c == ptype) {
        return Ok(false);
    }
    let right = if matches!(ptype, "email" | "print") {
        "read"
    } else {
        ptype
    };
    let rights = vec![right.to_string()];
    match doc {
        Some(d) => {
            let name = doc_name(d)?;
            let filters = PyList::new(
                py,
                [PyList::new(
                    py,
                    [s(py, "share_name"), s(py, "="), s(py, &name)],
                )?],
            )?;
            let shared = get_shared(
                ctx,
                doctype,
                Some(user),
                Some(&rights),
                Some(filters.as_any()),
                Some(1),
            )?;
            Ok(shared.is_truthy()?)
        }
        None => {
            Ok(get_shared(ctx, doctype, Some(user), Some(&rights), None, Some(1))?.is_truthy()?)
        }
    }
}

/// `get_doc_name` (frappe:frappe/permissions.py:778-781).
fn doc_name(doc: &Bound<'_, PyAny>) -> PyResult<String> {
    if doc.is_instance_of::<PyString>() {
        return doc.extract();
    }
    Ok(doc.getattr("name")?.str()?.to_string())
}

/// `get_doc_permissions(doc, user, ptype)` (frappe:frappe/permissions.py:229-281).
pub(crate) fn get_doc_permissions<'py>(
    ctx: &Ctx<'py>,
    doc: &Bound<'py, PyAny>,
    user: Option<&str>,
    ptype: Option<&str>,
    debug: bool,
) -> R<'py> {
    let py = ctx.py;
    let user = session_user(ctx, user)?;
    let doctype: String = doc.getattr("doctype")?.extract()?;
    let loaded = ctx.meta(&doctype)?;
    let owner = get_str(doc, "owner")?.unwrap_or_default();
    let is_owner = owner.to_lowercase() == user.to_lowercase();
    if !has_controller_permissions(ctx, doc, ptype, &user, debug)? {
        push_perm_check_log(
            ctx,
            &tr_s(py, "Not allowed via controller permission check")?,
        )?;
        let d = PyDict::new(py);
        d.set_item(ptype, 0)?;
        return Ok(d.into_any());
    }
    let rp = role_permissions_py(ctx, &doctype, Some(&user), is_owner, debug)?;
    let mut permissions = py.module("copy")?.getattr("deepcopy")?.call1((rp,))?;
    if !loaded.meta.is_submittable {
        permissions.set_item("submit", 0)?;
    }
    if !loaded.meta.allow_import {
        permissions.set_item("import", 0)?;
    }
    if truthy_key(&permissions, "has_if_owner_enabled")? {
        let owner_perms = permissions.call_method1("get", ("if_owner", PyDict::new(py)))?;
        permissions.call_method1("update", (owner_perms,))?;
    }
    if !has_user_permission(ctx, doc, Some(&user), ptype)? {
        if is_owner {
            permissions = permissions.call_method1("get", ("if_owner", PyDict::new(py)))?;
            permissions.set_item("create", 0)?;
        } else {
            permissions = PyDict::new(py).into_any();
        }
    }
    Ok(permissions)
}

/// `has_controller_permissions` (frappe:frappe/permissions.py:483-500): the `has_permission`
/// hooks of the DocType and `*`, last first; a hook can only refuse.
fn has_controller_permissions(
    ctx: &Ctx<'_>,
    doc: &Bound<'_, PyAny>,
    ptype: Option<&str>,
    user: &str,
    debug: bool,
) -> PyResult<bool> {
    let py = ctx.py;
    let doctype: String = doc.getattr("doctype")?.extract()?;
    let hooks = ctx.hook("has_permission")?;
    let mut methods = Vec::new();
    if let Some(hooks) = &hooks {
        for key in [doctype.as_str(), "*"] {
            if let Some(v) = hooks.get(key) {
                methods.extend(v.strings());
            }
        }
    }
    for method in methods.iter().rev() {
        ctx.note(|| {
            format!("[perm] rust:permissions::has_controller_permissions -> py:{method}({ptype:?})")
        });
        let result = if BUILT_PERMISSION_HANDLERS.contains(&method.as_str()) {
            builtin_has_permission(ctx, method, doc, ptype, user, debug)?
        } else if frappe_core::hooks::is_frappe_handler(method) {
            return Err(not_built(
                &format!("Frappe's has_permission handler {method}"),
                "frappe:frappe/hooks.py:174-204",
            ));
        } else {
            let kwargs = PyDict::new(py);
            kwargs.set_item("doc", doc)?;
            kwargs.set_item("ptype", ptype)?;
            kwargs.set_item("user", user)?;
            kwargs.set_item("debug", debug)?;
            ctx.frappe
                .getattr("call")?
                .call((method,), Some(&kwargs))?
                .is_truthy()?
        };
        if !result {
            return Ok(false);
        }
    }
    Ok(true)
}

/// `get_doctype_roles(doctype, access_type)` (frappe:frappe/permissions.py:585-588).
pub(crate) fn doctype_roles(
    ctx: &Ctx<'_>,
    doctype: &str,
    access_type: &str,
) -> PyResult<Vec<String>> {
    let loaded = ctx.meta(doctype)?;
    Ok(perm_rows(&loaded)
        .into_iter()
        .filter(|p| p.has(access_type))
        .map(|p| p.role)
        .collect())
}

/// The ToDo rule (frappe:frappe/desk/doctype/todo/todo.py:153-156, 166-169): whether the user has
/// one of ToDo's non-automatic roles for `access_type`.
fn todo_role(ctx: &Ctx<'_>, user: &str, access_type: &str) -> PyResult<bool> {
    let todo_roles: Vec<String> = doctype_roles(ctx, "ToDo", access_type)?
        .into_iter()
        .filter(|r| !perm::AUTOMATIC_ROLES.contains(&r.as_str()))
        .collect();
    Ok(get_roles(ctx, user)?.iter().any(|r| todo_roles.contains(r)))
}

fn builtin_has_permission(
    ctx: &Ctx<'_>,
    method: &str,
    doc: &Bound<'_, PyAny>,
    ptype: Option<&str>,
    user: &str,
    debug: bool,
) -> PyResult<bool> {
    match method {
        // frappe:frappe/core/doctype/file/file.py:1129-1166 (`rust:files`).
        "frappe.core.doctype.file.file.has_permission" => ctx
            .py
            .module("frappe._core")?
            .getattr("file_has_permission")?
            .call1((doc, ptype, user, debug))?
            .is_truthy(),
        // frappe:frappe/core/doctype/user/user.py:1555-1559.
        "frappe.core.doctype.user.user.has_permission" => {
            let name = doc.getattr("name")?.str()?.to_string();
            Ok(!(user != "Administrator" && STANDARD_USERS.contains(&name.as_str())))
        }
        // frappe:frappe/desk/doctype/todo/todo.py:164-172.
        "frappe.desk.doctype.todo.todo.has_permission" => {
            // get_doc_permissions names no right (None); then no role has it.
            if todo_role(ctx, user, ptype.unwrap_or_default())? {
                return Ok(true);
            }
            let is = |f: &str| -> PyResult<bool> { Ok(get_str(doc, f)?.as_deref() == Some(user)) };
            Ok(is("allocated_to")? || is("assigned_by")? || is("owner")?)
        }
        // frappe:frappe/desk/doctype/event/event.py:298-308.
        "frappe.desk.doctype.event.event.has_permission" => {
            if get_str(doc, "event_type")?.as_deref() == Some("Public")
                || get_str(doc, "owner")?.as_deref() == Some(user)
            {
                return Ok(true);
            }
            let participants = doc.getattr("event_participants")?;
            for participant in participants.try_iter()? {
                if get_str(&participant?, "email")?.as_deref() == Some(user) {
                    return Ok(!matches!(ptype, Some("write" | "create" | "delete")));
                }
            }
            Ok(false)
        }
        // frappe:frappe/desk/doctype/notification_log/notification_log.py:115-118.
        "frappe.desk.doctype.notification_log.notification_log.has_permission" => {
            Ok(user == "Administrator" || get_str(doc, "for_user")?.as_deref() == Some(user))
        }
        // frappe:frappe/desk/doctype/notification_settings/notification_settings.py:175-187.
        "frappe.desk.doctype.notification_settings.notification_settings.has_permission" => {
            if user == "Administrator" {
                return Ok(true);
            }
            let name = doc.getattr("name")?;
            if get_roles(ctx, user)?.iter().any(|r| r == "System Manager") {
                return Ok(!name.eq("Administrator")?);
            }
            name.eq(user)
        }
        // frappe:frappe/desk/doctype/kanban_board/kanban_board.py:265-272.
        "frappe.desk.doctype.kanban_board.kanban_board.has_permission" => {
            Ok(doc.getattr("private")?.eq(0)?
                || user == "Administrator"
                || doc.getattr("owner")?.eq(user)?)
        }
        // frappe:frappe/core/doctype/comment/comment.py:133-162: a comment is as readable as the
        // document at the end of its chain of comments.
        "frappe.core.doctype.comment.comment.has_permission" => {
            if ptype != Some("read") {
                return Ok(true);
            }
            let py = ctx.py;
            let (mut dt, mut dn) = (
                doc.getattr("reference_doctype")?,
                doc.getattr("reference_name")?,
            );
            let seen = pyo3::types::PySet::new(py, [doc.getattr("name")?])?;
            let depth: usize = py
                .module("frappe.core.doctype.comment.comment")?
                .getattr("MAX_COMMENT_CHAIN_DEPTH")?
                .extract()?;
            for _ in 0..depth {
                if !dt.is_truthy()? || !dn.is_truthy()? {
                    return Ok(true);
                }
                if !dt.eq("Comment")? {
                    let kwargs = PyDict::new(py);
                    kwargs.set_item("ptype", "read")?;
                    kwargs.set_item("doc", dn)?;
                    kwargs.set_item("user", user)?;
                    return ctx
                        .frappe
                        .getattr("has_permission")?
                        .call((dt,), Some(&kwargs))?
                        .is_truthy();
                }
                if seen.contains(&dn)? {
                    break;
                }
                seen.add(&dn)?;
                let reference = ctx.frappe.getattr("db")?.call_method1(
                    "get_value",
                    (
                        "Comment",
                        &dn,
                        PyList::new(py, ["reference_doctype", "reference_name"])?,
                    ),
                )?;
                if reference.is_none() {
                    break;
                }
                (dt, dn) = (reference.get_item(0)?, reference.get_item(1)?);
            }
            Ok(false)
        }
        // frappe:frappe/email/doctype/document_follow/document_follow.py:18-24.
        "frappe.email.doctype.document_follow.document_follow.has_permission" => {
            if get_roles(ctx, user)?.iter().any(|r| r == "System Manager") {
                return Ok(true);
            }
            doc.getattr("user")?.eq(user)
        }
        // frappe:frappe/core/doctype/prepared_report/prepared_report.py:383-396.
        "frappe.core.doctype.prepared_report.prepared_report.has_permission" => {
            crate::prepared_report::has_permission(ctx.py, doc, user)
        }
        // frappe:frappe/contacts/address_and_contact.py (`rust:address`).
        "frappe.contacts.address_and_contact.has_permission" => {
            crate::address::has_permission(doc, ptype)
        }
        _ => Err(not_built(method, "frappe:frappe/hooks.py")),
    }
}

/// A built `has_permission` handler called by its hooks name, for the Python modules that keep
/// stock's function with its own default for `ptype`.
#[pyfunction]
#[pyo3(signature = (method, doc, ptype=None, user=None))]
fn perm_builtin_has_permission(
    py: Python<'_>,
    method: &str,
    doc: Bound<'_, PyAny>,
    ptype: Option<String>,
    user: Option<Bound<'_, PyAny>>,
) -> PyResult<bool> {
    let ctx = Ctx::new(py)?;
    let user = session_user(&ctx, opt_str(&user)?.as_deref())?;
    builtin_has_permission(&ctx, method, &doc, ptype.as_deref(), &user, false)
}

/// A built `permission_query_conditions` handler called by its hooks name.
#[pyfunction]
#[pyo3(signature = (method, user=None))]
fn perm_builtin_query_conditions<'py>(
    py: Python<'py>,
    method: &str,
    user: Option<Bound<'py, PyAny>>,
) -> R<'py> {
    let ctx = Ctx::new(py)?;
    let user = opt_str(&user)?.unwrap_or_default();
    Ok(builtin_query_conditions(&ctx, method, &user)?.unwrap_or_else(|| py.None().into_bound(py)))
}

/// `has_child_permission` (frappe:frappe/permissions.py:823-917).
#[allow(clippy::too_many_arguments)]
fn has_child_permission(
    ctx: &Ctx<'_>,
    child_doctype: &str,
    ptype: &str,
    child_doc: Option<&Bound<'_, PyAny>>,
    user: &str,
    parent_doctype: Option<&str>,
    print_logs: bool,
    debug: bool,
) -> PyResult<bool> {
    let py = ctx.py;
    let mut child = child_doc.cloned();
    if let Some(c) = &child {
        if c.is_instance_of::<PyString>() {
            let fields = PyTuple::new(py, ["parent", "parenttype", "parentfield"])?;
            child = Some(crate::current_db(py)?.call_method(
                "get_value",
                (child_doctype, c, fields),
                Some(&kw(
                    py,
                    &[("as_dict", true.into_pyobject(py)?.to_owned().into_any())],
                )?),
            )?);
        }
    }
    let child = child.filter(|c| !c.is_none() && c.is_truthy().unwrap_or(false));
    let parent_doctype: Option<String> = match &child {
        Some(c) => get_str(c, "parenttype")?,
        None => parent_doctype.map(String::from),
    };
    let Some(parent_doctype) = parent_doctype.filter(|p| !p.is_empty()) else {
        push_perm_check_log(
            ctx,
            &tf(
                py,
                "Please specify a valid parent DocType for {0}",
                &[&bold(child_doctype)],
            )?,
        )?;
        return Ok(false);
    };
    let parent = ctx.meta(&parent_doctype)?;
    let valid_parentfields: Vec<String> = parent
        .meta
        .table_fields(true)
        .into_iter()
        .filter(|df| df.options.as_deref() == Some(child_doctype))
        .map(|df| df.fieldname.clone())
        .collect();
    if parent.meta.istable || valid_parentfields.is_empty() {
        push_perm_check_log(
            ctx,
            &tf(
                py,
                "{0} is not a valid parent DocType for {1}",
                &[&bold(&parent_doctype), &bold(child_doctype)],
            )?,
        )?;
        return Ok(false);
    }
    let parent_doc = match &child {
        Some(c) => {
            let parentfield = get_str(c, "parentfield")?.unwrap_or_default();
            if parentfield.is_empty() {
                let name = get_str(c, "name")?.unwrap_or_else(|| "None".into());
                push_perm_check_log(
                    ctx,
                    &tf(
                        py,
                        "Parentfield not specified in {0}: {1}",
                        &[&bold(child_doctype), &bold(&name)],
                    )?,
                )?;
                return Ok(false);
            }
            if !valid_parentfields.contains(&parentfield) {
                push_perm_check_log(
                    ctx,
                    &tf(
                        py,
                        "{0} is not a valid parentfield for {1}",
                        &[&bold(&parentfield), &bold(child_doctype)],
                    )?,
                )?;
                return Ok(false);
            }
            let permlevel = parent
                .meta
                .field(&parentfield)
                .map(|f| f.permlevel)
                .unwrap_or(0);
            let access = permlevel_access(
                ctx,
                &parent,
                if ptype == "select" { "read" } else { ptype },
                None,
                Some(user),
            )?;
            if permlevel > 0 && !access.contains(&permlevel) {
                push_perm_check_log(
                    ctx,
                    &tf(
                        py,
                        "Insufficient Permission Level for {0}",
                        &[&bold(&parent_doctype)],
                    )?,
                )?;
                return Ok(false);
            }
            match c.getattr_opt("parent_doc")? {
                Some(p) if !p.is_none() => Some(p),
                _ => Some(get(c, "parent")?),
            }
        }
        None => None,
    };
    has_permission(
        ctx,
        &Check {
            doctype: &parent_doctype,
            ptype,
            doc: parent_doc.as_ref(),
            user: Some(user),
            parent_doctype: None,
            print_logs,
            debug,
            ignore_share_permissions: false,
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
    parent_doctype: Option<&str>,
    debug: bool,
    ignore_share_permissions: bool,
) -> PyResult<bool> {
    let py = ctx.py;
    let out = has_permission(
        ctx,
        &Check {
            doctype,
            ptype,
            doc,
            user,
            parent_doctype,
            print_logs: throw,
            debug,
            ignore_share_permissions,
        },
    )?;
    if throw && !out {
        if doc.is_some() {
            check_doctype_permission(ctx, doctype, ptype)?;
        }
        let label = match doc {
            Some(d) if d.is_instance_of::<PyString>() => {
                format!("{} {}", tr_s(py, doctype)?, d.str()?)
            }
            Some(d) => format!("{} {}", tr_s(py, doctype)?, d.getattr("name")?.str()?),
            None => tr_s(py, doctype)?,
        };
        flags(ctx)?.set_item("error_message", tf(py, "No permission for {0}", &[&label])?)?;
        return Err(ctx.exc("PermissionError", ()));
    }
    Ok(out)
}

/// `check_doctype_permission` (frappe:frappe/permissions.py:924-938).
pub(crate) fn check_doctype_permission(ctx: &Ctx<'_>, doctype: &str, ptype: &str) -> PyResult<()> {
    let local = ctx.frappe.getattr("local")?;
    let saved = local.getattr("message_log")?;
    local.setattr("message_log", PyList::empty(ctx.py))?;
    match frappe_has_permission(ctx, doctype, ptype, None, None, true, None, false, true) {
        Ok(_) => {
            local.setattr("message_log", saved)?;
            Ok(())
        }
        Err(err) => {
            local
                .getattr("flags")?
                .set_item("disable_traceback", true)?;
            Err(err)
        }
    }
}

// ---- User Permissions ---------------------------------------------------------------------------

/// `get_user_permissions(user)` (frappe:frappe/core/doctype/user_permission/user_permission.py:
/// 95-152): none for Administrator and Guest; else stock's `user_permissions` hash in Redis
/// (decision 0005, amendment), built with stock's reads on a miss.
pub(crate) fn get_user_permissions<'py>(py: Python<'py>, user: Option<&str>) -> R<'py> {
    let user = match user {
        Some(u) if !u.is_empty() => u.to_string(),
        _ => crate::utils::session_user(py)?.unwrap_or_default(),
    };
    if user.is_empty() || user == "Administrator" || user == "Guest" {
        return Ok(PyDict::new(py).into_any());
    }
    if let Some(v) = crate::cache::hget(py, "user_permissions", &user)? {
        return Ok(v);
    }
    let out = PyDict::new(py);
    let db = crate::current_db(py)?;
    let sql_error = db.getattr_opt("SQLError")?;
    let built = (|| -> PyResult<()> {
        let rows = get_all(
            py,
            "User Permission",
            &[
                (
                    "fields",
                    PyList::new(
                        py,
                        [
                            "allow",
                            "for_value",
                            "applicable_for",
                            "is_default",
                            "hide_descendants",
                        ],
                    )?
                    .into_any(),
                ),
                ("filters", {
                    let d = PyDict::new(py);
                    d.set_item("user", &user)?;
                    d.into_any()
                }),
            ],
        )?;
        let ctx = Ctx::new(py)?;
        for perm in rows.try_iter()? {
            let perm = perm?;
            add_doc_to_perm(
                py,
                &out,
                &perm,
                &get(&perm, "for_value")?,
                &get(&perm, "is_default")?,
                &get(&perm, "hide_descendants")?,
            )?;
            let allow = get(&perm, "allow")?;
            let exists = db.call_method(
                "exists",
                ("DocType", &allow),
                Some(&kw(
                    py,
                    &[("cache", true.into_pyobject(py)?.to_owned().into_any())],
                )?),
            )?;
            if !exists.is_truthy()? {
                continue;
            }
            let meta = ctx.meta(&allow.extract::<String>()?)?;
            if meta.meta.is_nested_set() && !truthy_key(&perm, "hide_descendants")? {
                let no = PyBool::new(py, false).to_owned().into_any();
                let under =
                    db.call_method1("get_descendants", (&allow, get(&perm, "for_value")?))?;
                for doc in under.try_iter()? {
                    add_doc_to_perm(py, &out, &perm, &doc?, &no, &no)?;
                }
            }
        }
        Ok(())
    })();
    match built {
        Ok(()) => {}
        Err(e) if sql_error.as_ref().is_some_and(|c| e.is_instance(py, c)) => {
            // Stock returns what it has so far, uncached (user_permission.py:147-150).
            return Ok(out.into_any());
        }
        Err(e) => return Err(e),
    }
    let out = py
        .module("frappe.types.frappedict")?
        .getattr("_dict")?
        .call1((out,))?;
    crate::cache::hset(py, "user_permissions", &user, &out)?;
    Ok(out)
}

/// `add_doc_to_perm` (user_permission.py:110-126).
fn add_doc_to_perm<'py>(
    py: Python<'py>,
    out: &Bound<'py, PyDict>,
    perm: &Bound<'py, PyAny>,
    doc_name: &Bound<'py, PyAny>,
    is_default: &Bound<'py, PyAny>,
    hide_descendants: &Bound<'py, PyAny>,
) -> PyResult<()> {
    let allow = get(perm, "allow")?;
    let list = match out.get_item(&allow)? {
        Some(l) if l.is_truthy()? => l,
        _ => {
            let l = PyList::empty(py).into_any();
            out.set_item(&allow, &l)?;
            l
        }
    };
    let entry = frappe_dict(py)?;
    entry.set_item("doc", doc_name)?;
    entry.set_item("applicable_for", get(perm, "applicable_for")?)?;
    entry.set_item("is_default", is_default)?;
    entry.set_item("hide_descendants", hide_descendants)?;
    list.call_method1("append", (entry,))?;
    Ok(())
}

/// Whether a new tree node may go under `parent` (frappe:frappe/permissions.py:394-400, 960-965):
/// the parent or one of its ancestors is an allowed document whose permission covers descendants.
fn tree_parent_allowed(
    py: Python<'_>,
    doctype: &str,
    parent: &Bound<'_, PyAny>,
    doctype_up: &Bound<'_, PyAny>,
    allowed: &Bound<'_, PyAny>,
) -> PyResult<bool> {
    // The last entry of a document decides, as in stock's dict.
    let hides = PyDict::new(py);
    for d in doctype_up.try_iter()? {
        let d = d?;
        hides.set_item(get(&d, "doc")?, get(&d, "hide_descendants")?)?;
    }
    let covers = |doc: &Bound<'_, PyAny>| -> PyResult<bool> {
        Ok(allowed.contains(doc)? && !hides.as_any().get_item(doc)?.is_truthy()?)
    };
    if covers(parent)? {
        return Ok(true);
    }
    let above = py
        .module("frappe.utils.nestedset")?
        .call_method1("get_ancestors_of", (doctype, parent))?;
    for d in above.try_iter()? {
        if covers(&d?)? {
            return Ok(true);
        }
    }
    Ok(false)
}

/// `filter_allowed_docs_for_doctype` (frappe:frappe/permissions.py:801-812).
pub(crate) fn filter_allowed_docs<'py>(
    py: Python<'py>,
    user_permissions: &Bound<'py, PyAny>,
    doctype: &str,
    with_default_doc: bool,
) -> R<'py> {
    let allowed = PyList::empty(py);
    let mut default = py.None().into_bound(py);
    let n = user_permissions.len()?;
    for doc in user_permissions.try_iter()? {
        let doc = doc?;
        let applicable = get(&doc, "applicable_for")?;
        if !applicable.is_truthy()? || applicable.eq(doctype)? {
            allowed.append(get(&doc, "doc")?)?;
            if truthy_key(&doc, "is_default")? || (n == 1 && with_default_doc) {
                default = get(&doc, "doc")?;
            }
        }
    }
    if with_default_doc {
        return Ok(PyTuple::new(py, [allowed.into_any(), default])?.into_any());
    }
    Ok(allowed.into_any())
}

/// `has_user_permission(doc, user, ptype=)` (frappe:frappe/permissions.py:353-480).
pub(crate) fn has_user_permission(
    ctx: &Ctx<'_>,
    doc: &Bound<'_, PyAny>,
    user: Option<&str>,
    ptype: Option<&str>,
) -> PyResult<bool> {
    let py = ctx.py;
    let user_permissions = get_user_permissions(py, user)?;
    if !user_permissions.is_truthy()? {
        return Ok(true);
    }
    let doctype: String = get(doc, "doctype")?.extract()?;
    let docname = get(doc, "name")?;
    let meta = ctx.meta(&doctype)?;
    let mut strict = if meta.meta.issingle {
        false
    } else {
        setting_on(py, "apply_strict_user_permissions")?
    };
    if strict && get(doc, "__islocal")?.is_truthy()? && matches!(ptype, Some("read" | "write")) {
        let missing = !docname.is_truthy()? || {
            let exists = crate::current_db(py)?.call_method(
                "exists",
                (&doctype, &docname),
                Some(&kw(
                    py,
                    &[("cache", true.into_pyobject(py)?.to_owned().into_any())],
                )?),
            )?;
            !exists.is_truthy()?
        };
        if missing {
            strict = false;
        }
    }
    // STEP 1: user permissions on the document itself.
    if user_permissions.contains(&doctype)? {
        let doctype_up = user_permissions.call_method1("get", (&doctype, PyList::empty(py)))?;
        let allowed = filter_allowed_docs(py, &doctype_up, &doctype, false)?;
        if allowed.is_truthy()? {
            let not_permitted = if meta.meta.is_tree && ptype == Some("create") {
                let parent_field = doc.getattr("nsm_parent_field")?;
                let parent = doc.call_method1("get", (parent_field,))?;
                !(parent.is_truthy()?
                    && tree_parent_allowed(py, &doctype, &parent, &doctype_up, &allowed)?)
            } else {
                !docname.is_truthy()? || !allowed.contains(docname.str()?)?
            };
            if not_permitted {
                push_perm_check_log(
                    ctx,
                    &tf(
                        py,
                        "Not allowed for {0}: {1}",
                        &[&tr_s(py, &doctype)?, &docname.str()?.to_string()],
                    )?,
                )?;
                return Ok(false);
            }
        }
    }
    // STEP 2: user permissions on the link fields, of the document and its children.
    if !link_fields_permitted(ctx, doc, &doctype, &user_permissions, strict)? {
        return Ok(false);
    }
    let children = doc.call_method(
        "get_all_children",
        (),
        Some(&kw(
            py,
            &[(
                "include_computed",
                true.into_pyobject(py)?.to_owned().into_any(),
            )],
        )?),
    )?;
    for d in children.try_iter()? {
        if !link_fields_permitted(ctx, &d?, &doctype, &user_permissions, strict)? {
            return Ok(false);
        }
    }
    Ok(true)
}

/// `check_user_permission_on_link_fields` (frappe:frappe/permissions.py:418-471).
fn link_fields_permitted(
    ctx: &Ctx<'_>,
    d: &Bound<'_, PyAny>,
    doctype: &str,
    user_permissions: &Bound<'_, PyAny>,
    strict: bool,
) -> PyResult<bool> {
    let py = ctx.py;
    let d_doctype: String = d.getattr("doctype")?.extract()?;
    let meta = ctx.meta(&d_doctype)?;
    for field in meta.meta.link_fields() {
        if field.ignore_user_permissions {
            continue;
        }
        let value = get(d, &field.fieldname)?;
        if !value.is_truthy()? && !strict {
            continue;
        }
        let options = field.options.clone().unwrap_or_default();
        if !user_permissions.contains(&options)? {
            continue;
        }
        let ups = user_permissions.call_method1("get", (&options, PyList::empty(py)))?;
        let allowed = filter_allowed_docs(py, &ups, doctype, false)?;
        if allowed.is_truthy()? && !allowed.contains(value.str()?)? {
            let shown = if value.is_truthy()? {
                value.str()?.to_string()
            } else {
                tr_s(py, "empty")?
            };
            let label = match &field.label {
                Some(l) if !l.is_empty() => frappe(py)?
                    .getattr("_")?
                    .call((l,), Some(&kw(py, &[("context", s(py, &d_doctype))])?))?
                    .extract()?,
                _ => field.fieldname.clone(),
            };
            let msg = if get(d, "parentfield")?.is_truthy()? {
                let idx = get(d, "idx")?.str()?.to_string();
                tf(
                    py,
                    "You are not allowed to access this {0} record because it is linked to {1} '{2}' in row {3}, field {4}",
                    &[&tr_s(py, &meta.meta.name)?, &tr_s(py, &options)?, &shown, &idx, &label],
                )?
            } else {
                tf(
                    py,
                    "You are not allowed to access this {0} record because it is linked to {1} '{2}' in field {3}",
                    &[&tr_s(py, &meta.meta.name)?, &tr_s(py, &options)?, &shown, &label],
                )?
            };
            push_perm_check_log(ctx, &msg)?;
            return Ok(false);
        }
    }
    Ok(true)
}

// ---- shares --------------------------------------------------------------------------------------

/// `frappe.share.get_shared` (frappe:frappe/share.py:183-214).
pub(crate) fn get_shared<'py>(
    ctx: &Ctx<'py>,
    doctype: &str,
    user: Option<&str>,
    rights: Option<&[String]>,
    filters: Option<&Bound<'py, PyAny>>,
    limit: Option<i64>,
) -> R<'py> {
    let py = ctx.py;
    let user = session_user(ctx, user)?;
    let default = vec!["read".to_string()];
    let rights = match rights {
        Some(r) if !r.is_empty() => r,
        _ => &default,
    };
    let share_filters = PyList::empty(py);
    for right in rights {
        share_filters.append(PyList::new(
            py,
            [s(py, right), s(py, "="), 1i64.into_pyobject(py)?.into_any()],
        )?)?;
    }
    share_filters.append(PyList::new(
        py,
        [s(py, "share_doctype"), s(py, "="), s(py, doctype)],
    )?)?;
    if let Some(f) = filters {
        if f.is_truthy()? {
            share_filters.call_method1("__iadd__", (f,))?;
        }
    }
    let or_filters = PyList::new(
        py,
        [PyList::new(py, [s(py, "user"), s(py, "="), s(py, &user)])?],
    )?;
    if user != "Guest" {
        or_filters.append(PyList::new(
            py,
            [
                s(py, "everyone"),
                s(py, "="),
                1i64.into_pyobject(py)?.into_any(),
            ],
        )?)?;
    }
    let limit = match limit {
        Some(n) => n.into_pyobject(py)?.into_any(),
        None => py.None().into_bound(py),
    };
    let rows = get_all(
        py,
        "DocShare",
        &[
            ("fields", PyList::new(py, ["share_name"])?.into_any()),
            ("filters", share_filters.into_any()),
            ("or_filters", or_filters.into_any()),
            ("order_by", py.None().into_bound(py)),
            ("limit_page_length", limit),
        ],
    )?;
    let out = PyList::empty(py);
    for row in rows.try_iter()? {
        out.append(row?.getattr("share_name")?)?;
    }
    Ok(out.into_any())
}

// ---- valid perms ---------------------------------------------------------------------------------

/// `get_perms_for(roles, perm_doctype, filters)` (frappe:frappe/permissions.py:591-598).
fn get_perms_for<'py>(
    py: Python<'py>,
    roles: &[String],
    perm_doctype: &str,
    filters: Option<&Bound<'py, PyAny>>,
) -> R<'py> {
    let q = PyDict::new(py);
    q.set_item("permlevel", 0)?;
    q.set_item("docstatus", 0)?;
    q.set_item(
        "role",
        PyList::new(
            py,
            [s(py, "in").into_any(), PyList::new(py, roles)?.into_any()],
        )?,
    )?;
    if let Some(f) = filters {
        q.call_method1("update", (f,))?;
    }
    get_all(
        py,
        perm_doctype,
        &[
            ("fields", PyList::new(py, ["*"])?.into_any()),
            ("filters", q.into_any()),
        ],
    )
}

/// `get_doctypes_with_custom_docperms` (frappe:frappe/permissions.py:601-605).
fn doctypes_with_custom_docperms(py: Python<'_>) -> PyResult<Vec<String>> {
    let rows = get_all(
        py,
        "Custom DocPerm",
        &[
            ("fields", PyList::new(py, ["parent"])?.into_any()),
            ("distinct", 1i64.into_pyobject(py)?.into_any()),
        ],
    )?;
    rows.try_iter()?
        .map(|r| r?.getattr("parent")?.extract())
        .collect()
}

/// `get_doctypes_with_read(user)` (frappe:frappe/permissions.py:503-504): the parents of the
/// valid perms with read, as stock's set (its order is the set's; callers test membership).
pub(crate) fn doctypes_with_read(ctx: &Ctx<'_>, user: Option<&str>) -> PyResult<Vec<String>> {
    let py = ctx.py;
    let mut out: Vec<String> = Vec::new();
    for p in get_valid_perms(ctx, None, user, None)?.try_iter()? {
        let p = p?;
        let parent = p.get_item("parent")?;
        if !parent.is_truthy()? || !p.get_item("read")?.is_truthy()? {
            continue;
        }
        let parent = py
            .module("frappe.utils.data")?
            .getattr("cstr")?
            .call1((parent,))?
            .extract::<String>()?;
        if !out.contains(&parent) {
            out.push(parent);
        }
    }
    Ok(out)
}

/// `get_valid_perms(doctype, user, roles)` (frappe:frappe/permissions.py:513-533).
fn get_valid_perms<'py>(
    ctx: &Ctx<'py>,
    doctype: Option<&str>,
    user: Option<&str>,
    roles: Option<Vec<String>>,
) -> R<'py> {
    let py = ctx.py;
    let roles = match roles.filter(|r| !r.is_empty()) {
        Some(r) => r,
        None => get_roles(ctx, &session_user(ctx, user)?)?,
    };
    let filters = PyDict::new(py);
    if let Some(dt) = doctype {
        filters.set_item("parent", dt)?;
    }
    let perms = get_perms_for(py, &roles, "DocPerm", Some(filters.as_any()))?;
    let custom = get_perms_for(py, &roles, "Custom DocPerm", Some(filters.as_any()))?;
    let with_custom = doctypes_with_custom_docperms(py)?;
    match doctype {
        Some(dt) if !with_custom.iter().any(|d| d == dt) => {
            custom.call_method1("extend", (perms,))?;
        }
        Some(_) => {}
        None => {
            for p in perms.try_iter()? {
                let p = p?;
                let parent: String = p.get_item("parent")?.extract()?;
                if !with_custom.contains(&parent) {
                    custom.call_method1("append", (p,))?;
                }
            }
        }
    }
    Ok(custom)
}

/// `get_all_perms(role)` (frappe:frappe/permissions.py:536-545).
fn get_all_perms<'py>(py: Python<'py>, role: &str) -> R<'py> {
    let f = || -> PyResult<Bound<'py, PyAny>> {
        let d = PyDict::new(py);
        d.set_item("role", role)?;
        Ok(d.into_any())
    };
    let perms = get_all(py, "DocPerm", &[("fields", s(py, "*")), ("filters", f()?)])?;
    let custom = get_all(
        py,
        "Custom DocPerm",
        &[("fields", s(py, "*")), ("filters", f()?)],
    )?;
    let with_custom: Vec<String> = get_all(
        py,
        "Custom DocPerm",
        &[
            ("pluck", s(py, "parent")),
            ("distinct", true.into_pyobject(py)?.to_owned().into_any()),
        ],
    )?
    .extract()?;
    for p in perms.try_iter()? {
        let p = p?;
        let parent: String = p.getattr("parent")?.extract()?;
        if !with_custom.contains(&parent) {
            custom.call_method1("append", (p,))?;
        }
    }
    Ok(custom)
}

// ---- field permissions ---------------------------------------------------------------------------

/// `Meta.get_permissions(parenttype)` (frappe:frappe/model/meta.py:756-763): a child table's
/// permissions are its parent's.
pub(crate) fn meta_permissions(
    ctx: &Ctx<'_>,
    loaded: &Loaded,
    parenttype: Option<&str>,
) -> PyResult<Vec<DocPerm>> {
    match parenttype.filter(|p| !p.is_empty()) {
        Some(p) if loaded.meta.istable => {
            let parent = ctx.meta(p)?;
            Ok(perm_rows(&parent))
        }
        _ => Ok(perm_rows(loaded)),
    }
}

/// `Meta.get_permlevel_access(permission_type, parenttype, user=)` (frappe:frappe/model/meta.py:
/// 746-753).
pub(crate) fn permlevel_access(
    ctx: &Ctx<'_>,
    loaded: &Loaded,
    permission_type: &str,
    parenttype: Option<&str>,
    user: Option<&str>,
) -> PyResult<Vec<i64>> {
    let roles = frappe_get_roles(ctx, user)?;
    Ok(perm::permlevel_access(
        &meta_permissions(ctx, loaded, parenttype)?,
        &roles,
        permission_type,
    ))
}

/// `frappe.get_roles(user)` (frappe:frappe/__init__.py:405-411).
fn frappe_get_roles(ctx: &Ctx<'_>, user: Option<&str>) -> PyResult<Vec<String>> {
    let session = ctx.frappe.getattr("local")?.getattr_opt("session")?;
    let session_user = match &session {
        Some(s) if !s.is_none() => s
            .getattr_opt("user")?
            .and_then(|u| u.extract::<Option<String>>().ok().flatten()),
        _ => None,
    };
    let Some(session_user) = session_user.filter(|u| !u.is_empty()) else {
        return Ok(vec![perm::GUEST_ROLE.into()]);
    };
    let user = user.filter(|u| !u.is_empty()).unwrap_or(&session_user);
    get_roles(ctx, user)
}

/// `Meta.get_permitted_fieldnames` (frappe:frappe/model/meta.py:688-730).
pub(crate) fn permitted_fieldnames(
    ctx: &Ctx<'_>,
    loaded: &Loaded,
    parenttype: Option<&str>,
    user: Option<&str>,
    permission_type: Option<&str>,
    with_virtual_fields: bool,
) -> PyResult<Vec<String>> {
    let meta = &loaded.meta;
    let parenttype = parenttype.filter(|p| !p.is_empty());
    if meta.istable && parenttype.is_none() {
        return Ok(Vec::new());
    }
    let permission_type = match permission_type.filter(|p| !p.is_empty()) {
        Some(p) => p.to_string(),
        None if only_has_select_perm(ctx, &meta.name, user)? => "select".into(),
        None => "read".into(),
    };
    if permission_type == "select" {
        return Ok(meta.select_fieldnames(with_virtual_fields));
    }
    if meta_permissions(ctx, loaded, parenttype)?.is_empty() {
        return Ok(meta
            .fields_with_value(false)
            .into_iter()
            .map(|f| f.fieldname.clone())
            .collect());
    }
    let mut access = permlevel_access(ctx, loaded, &permission_type, parenttype, user)?;
    if !access.contains(&0) && matches!(permission_type.as_str(), "read" | "select") {
        let check = match parenttype {
            Some(p) if meta.istable => p.to_string(),
            _ => meta.name.clone(),
        };
        let rights = vec!["read".to_string()];
        if get_shared(ctx, &check, user, Some(&rights), None, Some(1))?.is_truthy()? {
            access.push(0);
        }
    }
    Ok(meta
        .fields_with_value(with_virtual_fields)
        .into_iter()
        .filter(|df| access.contains(&df.permlevel))
        .map(|df| df.fieldname.clone())
        .collect())
}

/// `Meta.get_valid_columns()` (frappe:frappe/model/meta.py:255-272).
pub(crate) fn valid_columns(ctx: &Ctx<'_>, loaded: &Loaded) -> PyResult<Vec<String>> {
    let name = &loaded.meta.name;
    let db = crate::current_db(ctx.py)?;
    if SPECIAL_DOCTYPES.contains(&name.as_str())
        && db.call_method1("table_exists", (name,))?.is_truthy()?
    {
        let cols: Vec<String> = db.call_method1("get_table_columns", (name,))?.extract()?;
        return Ok(cols.into_iter().filter(|c| c != "_comments").collect());
    }
    Ok(loaded.meta.valid_columns())
}

/// `frappe.model.get_permitted_fields` (frappe:frappe/model/__init__.py:219-264).
pub(crate) fn get_permitted_fields(
    ctx: &Ctx<'_>,
    doctype: &str,
    parenttype: Option<&str>,
    user: Option<&str>,
    permission_type: Option<&str>,
    ignore_virtual: bool,
) -> PyResult<Vec<String>> {
    let loaded = ctx.meta(doctype)?;
    let valid = valid_columns(ctx, &loaded)?;
    if MODEL_CORE_DOCTYPES.contains(&doctype) && doctype != "User" {
        return Ok(valid);
    }
    if valid.iter().all(|c| {
        [
            "doctype",
            "name",
            "owner",
            "creation",
            "modified",
            "modified_by",
            "docstatus",
            "idx",
        ]
        .contains(&c.as_str())
    }) {
        return Ok(valid);
    }
    let permission_type = match permission_type.filter(|p| !p.is_empty()) {
        Some(p) => p.to_string(),
        None if only_has_select_perm(ctx, doctype, user)? => "select".into(),
        None => "read".into(),
    };
    let permitted = permitted_fieldnames(
        ctx,
        &loaded,
        parenttype,
        user,
        Some(&permission_type),
        !ignore_virtual,
    )?;
    Ok(perm::permitted_fields(
        &loaded.meta,
        false,
        &permission_type,
        &permitted,
    ))
}

// ---- masking -------------------------------------------------------------------------------------

/// `Meta.get_masked_fields(parenttype)` (frappe:frappe/model/meta.py:195-214), as the fields'
/// rows. Stock caches the DocField Documents in Redis; RFrappe computes them each time and never
/// shares them (decision 0005 item 2).
pub(crate) fn masked_fields(
    ctx: &Ctx<'_>,
    loaded: &Arc<Loaded>,
    parenttype: Option<&str>,
) -> PyResult<Vec<DocField>> {
    if ctx.user()? == "Administrator" {
        return Ok(Vec::new());
    }
    let access = permlevel_access(ctx, loaded, "mask", parenttype, None)?;
    Ok(perm::masked_fields(&loaded.meta, &access)
        .into_iter()
        .cloned()
        .collect())
}

/// `mask_field_value(field, val)` (frappe:frappe/model/utils/mask.py:6-42).
pub(crate) fn mask_value<'py>(
    py: Python<'py>,
    field: &DocField,
    val: &Bound<'py, PyAny>,
) -> R<'py> {
    if !val.is_truthy()? {
        return Ok(val.clone());
    }
    let kind = perm::mask_kind(&field.fieldtype, field.options.as_deref());
    match (kind, val.cast::<PyString>()) {
        (perm::Mask::Fixed(text), _) => Ok(s(py, text)),
        (_, Ok(text)) => Ok(s(py, &perm::mask_str(kind, text.to_str()?))),
        // A value that is not a string: Python's own operations, as stock applies them.
        (perm::Mask::Phone, Err(_)) => {
            if val.len()? > 3 {
                val.get_item(pyo3::types::PySlice::new(py, 0, 3, 1))?
                    .call_method1("__add__", ("XXXXXX",))
            } else {
                s(py, "X").call_method1("__mul__", (val.len()?,))
            }
        }
        (perm::Mask::Email, Err(_)) => {
            let parts = val.call_method1("split", ("@",))?;
            if parts.len()? > 1 {
                s(py, "XXXXXX@").call_method1("__add__", (parts.get_item(1)?,))
            } else {
                Ok(s(py, "XXXXXX"))
            }
        }
    }
}

/// `mask_dict_results` (frappe:frappe/model/utils/mask.py:90-104).
pub(crate) fn mask_dict_results<'py>(
    py: Python<'py>,
    result: &Bound<'py, PyAny>,
    masked: &[DocField],
) -> R<'py> {
    for row in result.try_iter()? {
        let row = row?;
        for f in masked {
            if row.contains(&f.fieldname)? {
                let v = row.get_item(&f.fieldname)?;
                row.set_item(&f.fieldname, mask_value(py, f, &v)?)?;
            }
        }
    }
    Ok(result.clone())
}

/// `mask_list_results` (frappe:frappe/model/utils/mask.py:107-126).
pub(crate) fn mask_list_results<'py>(
    py: Python<'py>,
    result: &Bound<'py, PyAny>,
    masked: &[DocField],
    index: &[(String, usize)],
) -> R<'py> {
    let out = PyList::empty(py);
    for row in result.try_iter()? {
        let row = PyList::new(py, row?.try_iter()?.collect::<PyResult<Vec<_>>>()?)?;
        for f in masked {
            if let Some((_, idx)) = index.iter().rev().find(|(n, _)| *n == f.fieldname) {
                let v = row.get_item(*idx)?;
                row.set_item(*idx, mask_value(py, f, &v)?)?;
            }
        }
        out.append(row.to_tuple())?;
    }
    Ok(out.into_any())
}

/// `mask_pluck_results` (frappe:frappe/model/utils/mask.py:45-87).
pub(crate) fn mask_pluck_results<'py>(
    py: Python<'py>,
    result: &Bound<'py, PyAny>,
    masked: &[DocField],
    fields: &Bound<'py, PyAny>,
) -> R<'py> {
    if !fields.is_truthy()? {
        return Ok(result.clone());
    }
    let names: Vec<&str> = masked.iter().map(|f| f.fieldname.as_str()).collect();
    let first = fields.get_item(0)?;
    let hit: Option<String> = if first.hasattr("fields_")? {
        let mut hit = None;
        for f in first.call_method0("fields_")?.try_iter()? {
            let n: Option<String> = f?.getattr("name")?.extract().ok();
            if let Some(n) = n.filter(|n| names.contains(&n.as_str())) {
                hit = Some(n);
                break;
            }
        }
        hit
    } else {
        first
            .getattr_opt("name")?
            .and_then(|n| n.extract::<String>().ok())
            .filter(|n| names.contains(&n.as_str()))
    };
    let Some(hit) = hit else {
        return Ok(result.clone());
    };
    let field = masked
        .iter()
        .find(|f| f.fieldname == hit)
        .expect("hit is masked");
    let out = PyList::empty(py);
    for v in result.try_iter()? {
        out.append(mask_value(py, field, &v?)?)?;
    }
    Ok(out.into_any())
}

/// A DocField as the dict `get_masked_fields` hands to Python, with `mask_readonly` set.
fn field_row<'py>(py: Python<'py>, loaded: &Loaded, df: &DocField) -> R<'py> {
    let row = loaded
        .fields
        .iter()
        .find(|f| f.get("fieldname").and_then(|v| v.as_str()) == Some(df.fieldname.as_str()));
    let d = match row {
        Some(r) => crate::pyval::json_to_py(py, &serde_json::Value::Object(r.clone()))?,
        None => PyDict::new(py).into_any(),
    };
    let out = py
        .module("frappe.types.frappedict")?
        .getattr("_dict")?
        .call1((d,))?;
    out.set_item("mask_readonly", 1)?;
    Ok(out)
}

// ---- Frappe's own permission_query_conditions ----------------------------------------------------

/// The rebuilt Frappe `permission_query_conditions` handlers: `Some(condition)`.
pub(crate) fn builtin_query_conditions<'py>(
    ctx: &Ctx<'py>,
    method: &str,
    user: &str,
) -> PyResult<Option<Bound<'py, PyAny>>> {
    let py = ctx.py;
    let escape = |v: &str| -> PyResult<String> {
        crate::current_db(py)?
            .call_method1("escape", (v,))?
            .extract()
    };
    match method {
        // frappe:frappe/core/doctype/user/user.py:1546-1552.
        "frappe.core.doctype.user.user.get_permission_query_conditions" => {
            if user == "Administrator" {
                return Ok(Some(s(py, "")));
            }
            let users: Vec<String> = STANDARD_USERS
                .iter()
                .map(|u| escape(u))
                .collect::<PyResult<_>>()?;
            Ok(Some(s(
                py,
                &format!("(`tabUser`.name not in ({}))", users.join(", ")),
            )))
        }
        // frappe:frappe/desk/doctype/notification_log/notification_log.py:105-112.
        "frappe.desk.doctype.notification_log.notification_log.get_permission_query_conditions" => {
            let user = if user.is_empty() { ctx.user()? } else { user.to_string() };
            if user == "Administrator" {
                return Ok(Some(py.None().into_bound(py)));
            }
            Ok(Some(s(py, &format!("(`tabNotification Log`.for_user = {})", escape(&user)?))))
        }
        // frappe:frappe/desk/doctype/notification_settings/notification_settings.py:161-172.
        "frappe.desk.doctype.notification_settings.notification_settings.get_permission_query_conditions" => {
            let user = if user.is_empty() { ctx.user()? } else { user.to_string() };
            if user == "Administrator" {
                return Ok(Some(py.None().into_bound(py)));
            }
            if get_roles(ctx, &user)?.iter().any(|r| r == "System Manager") {
                return Ok(Some(s(py, "(`tabNotification Settings`.name != 'Administrator')")));
            }
            Ok(Some(s(py, &format!("(`tabNotification Settings`.name = {})", escape(&user)?))))
        }
        // frappe:frappe/email/doctype/document_follow/document_follow.py:8-15.
        "frappe.email.doctype.document_follow.document_follow.get_permission_query_conditions" => {
            let user = if user.is_empty() { ctx.user()? } else { user.to_string() };
            if get_roles(ctx, &user)?.iter().any(|r| r == "System Manager") {
                return Ok(Some(py.None().into_bound(py)));
            }
            Ok(Some(s(py, &format!("`tabDocument Follow`.`user` = {}", escape(&user)?))))
        }
        // frappe:frappe/core/doctype/prepared_report/prepared_report.py:362-380.
        "frappe.core.doctype.prepared_report.prepared_report.get_permission_query_condition" => {
            let user = if user.is_empty() { ctx.user()? } else { user.to_string() };
            crate::prepared_report::query_condition(py, &user).map(Some)
        }
        // frappe:frappe/desk/doctype/kanban_board/kanban_board.py:255-262.
        "frappe.desk.doctype.kanban_board.kanban_board.get_permission_query_conditions" => {
            let user = if user.is_empty() { ctx.user()? } else { user.to_string() };
            if user == "Administrator" {
                return Ok(Some(s(py, "")));
            }
            Ok(Some(s(
                py,
                &format!("(`tabKanban Board`.private=0 or `tabKanban Board`.owner={})", escape(&user)?),
            )))
        }
        // frappe:frappe/core/doctype/comment/comment.py:165-184: Python's repr of each name.
        "frappe.core.doctype.comment.comment.get_permission_query_conditions" => {
            let user = if user.is_empty() { ctx.user()? } else { user.to_string() };
            if user == "Administrator" {
                return Ok(Some(s(py, "")));
            }
            let unreferenced = "`tabComment`.`reference_doctype` IS NULL OR `tabComment`.`reference_doctype` = ''";
            let names: Vec<String> = doctypes_with_read(ctx, Some(&user))?
                .iter()
                .map(|dt| Ok(PyString::new(py, dt).repr()?.to_string()))
                .collect::<PyResult<_>>()?;
            if names.is_empty() {
                return Ok(Some(s(py, &format!("({unreferenced})"))));
            }
            Ok(Some(s(
                py,
                &format!(
                    "({unreferenced} OR `tabComment`.`reference_doctype` IN ({}))",
                    names.join(", ")
                ),
            )))
        }
        // frappe:frappe/desk/doctype/tag_link/tag_link.py:35-45: Python's repr of each name,
        // in get_doctypes_with_read's order.
        "frappe.desk.doctype.tag_link.tag_link.get_permission_query_conditions" => {
            let user = if user.is_empty() { ctx.user()? } else { user.to_string() };
            if user == "Administrator" {
                return Ok(Some(s(py, "")));
            }
            let names: Vec<String> = doctypes_with_read(ctx, Some(&user))?
                .iter()
                .map(|dt| Ok(PyString::new(py, dt).repr()?.to_string()))
                .collect::<PyResult<_>>()?;
            if names.is_empty() {
                return Ok(Some(s(py, " 1 = 0 ")));
            }
            Ok(Some(s(
                py,
                &format!(" `tabTag Link`.`document_type` in ({}) ", names.join(", ")),
            )))
        }
        // frappe:frappe/desk/doctype/todo/todo.py:149-161.
        "frappe.desk.doctype.todo.todo.get_permission_query_conditions" => {
            let user = if user.is_empty() {
                ctx.user()?
            } else {
                user.to_string()
            };
            if todo_role(ctx, &user, "read")? {
                return Ok(Some(py.None().into_bound(py)));
            }
            let u = escape(&user)?;
            Ok(Some(s(
                py,
                &format!("(`tabToDo`.allocated_to = {u} or `tabToDo`.assigned_by = {u} or `tabToDo`.owner = {u})"),
            )))
        }
        // frappe:frappe/contacts/address_and_contact.py:92-139 (the user argument is unused;
        // get_doctypes_with_read reads the session user's perms).
        "frappe.contacts.address_and_contact.get_permission_query_conditions_for_contact"
        | "frappe.contacts.address_and_contact.get_permission_query_conditions_for_address" => {
            let doctype = if method.ends_with("_for_contact") {
                "Contact"
            } else {
                "Address"
            };
            let meta = ctx.frappe.getattr("get_meta")?.call1((doctype,))?;
            let allowed = doctypes_with_read(ctx, None)?;
            let (mut permitted, mut not_permitted) = (Vec::new(), Vec::new());
            for df in meta.call_method0("get_link_fields")?.try_iter()? {
                let df = df?;
                let options = get_str(&df, "options")?.unwrap_or_default();
                if !["Customer", "Supplier", "Company", "Sales Partner"].contains(&options.as_str()) {
                    continue;
                }
                let fieldname = get_str(&df, "fieldname")?.unwrap_or_default();
                if allowed.contains(&options) {
                    permitted.push(fieldname);
                } else {
                    not_permitted.push(fieldname);
                }
            }
            if not_permitted.is_empty() {
                return Ok(Some(s(py, "")));
            }
            let cond = if permitted.is_empty() {
                let c: Vec<String> = not_permitted
                    .iter()
                    .map(|f| format!("ifnull(`tab{doctype}`.`{f}`, '')=''"))
                    .collect();
                format!("( {} )", c.join(" and "))
            } else {
                let c: Vec<String> = permitted
                    .iter()
                    .map(|f| format!("ifnull(`tab{doctype}`.`{f}`, '')!=''"))
                    .collect();
                format!("( {} )", c.join(" or "))
            };
            Ok(Some(s(py, &cond)))
        }
        // frappe:frappe/desk/doctype/event/event.py:286-295.
        "frappe.desk.doctype.event.event.get_permission_query_conditions" => {
            let user = if user.is_empty() {
                ctx.user()?
            } else {
                user.to_string()
            };
            let u = escape(&user)?;
            let mut query =
                format!("(`tabEvent`.`event_type`='Public' or `tabEvent`.`owner`={u})");
            let shared = get_shared(ctx, "Event", Some(&user), None, None, None)?;
            if shared.is_truthy()? {
                let names: Vec<String> = shared
                    .try_iter()?
                    .map(|e| escape(&e?.str()?.to_string()))
                    .collect::<PyResult<_>>()?;
                query.push_str(&format!(" or `tabEvent`.`name` in ({})", names.join(", ")));
            }
            query.push_str(&format!(" or exists (select 'x' from `tabEvent Participants` ep where ep.parent=`tabEvent`.name and ep.email={u})"));
            Ok(Some(s(py, &query)))
        }
        // frappe:frappe/core/doctype/communication/communication.py:539-560.
        "frappe.core.doctype.communication.communication.get_permission_query_conditions_for_communication" => {
            let user = if user.is_empty() {
                ctx.user()?
            } else {
                user.to_string()
            };
            let roles = get_roles(ctx, &user)?;
            if roles.iter().any(|r| r == "Super Email User" || r == "System Manager") {
                return Ok(Some(py.None().into_bound(py)));
            }
            // get_user_email_accounts (:559-560), through frappe.get_all as stock.
            let filters = PyDict::new(py);
            filters.set_item("parent", &user)?;
            let accounts = ctx.frappe.getattr("get_all")?.call(
                ("User Email",),
                Some(&kw(
                    py,
                    &[
                        ("filters", filters.into_any()),
                        ("pluck", s(py, "email_account")),
                        ("distinct", true.into_pyobject(py)?.to_owned().into_any()),
                    ],
                )?),
            )?;
            if !accounts.is_truthy()? {
                return Ok(Some(s(py, "`tabCommunication`.communication_medium!='Email'")));
            }
            let quoted: Vec<String> = accounts
                .try_iter()?
                .map(|a| Ok(format!("\"{}\"", a?.str()?)))
                .collect::<PyResult<_>>()?;
            Ok(Some(s(
                py,
                &format!("`tabCommunication`.email_account in ({})", quoted.join(",")),
            )))
        }
        // frappe:frappe/workflow/doctype/workflow_action/workflow_action.py:59-81: the subquery
        // through frappe.qb, as stock builds it.
        "frappe.workflow.doctype.workflow_action.workflow_action.get_permission_query_conditions" => {
            let user = if user.is_empty() {
                ctx.user()?
            } else {
                user.to_string()
            };
            if user == "Administrator" {
                return Ok(Some(s(py, "")));
            }
            let roles = PyList::new(py, get_roles(ctx, &user)?)?;
            let qb = ctx.frappe.getattr("qb")?;
            let doctype = py.module("frappe.query_builder")?.getattr("DocType")?;
            let wa = doctype.call1(("Workflow Action",))?;
            let wapr = doctype.call1(("Workflow Action Permitted Role",))?;
            let sql = qb
                .call_method1("from_", (&wa,))?
                .call_method1("join", (&wapr,))?
                .call_method1(
                    "on",
                    (wa.getattr("name")?.call_method1("__eq__", (wapr.getattr("parent")?,))?,),
                )?
                .call_method1("select", (wa.getattr("name")?,))?
                .call_method1("where", (wapr.getattr("role")?.call_method1("isin", (roles,))?,))?
                .call_method0("get_sql")?;
            Ok(Some(s(
                py,
                &format!(
                    " `tabWorkflow Action`.`name` in ({})\n\t\tand `tabWorkflow Action`.`status`='Open'\n\t",
                    sql.str()?
                ),
            )))
        }
        _ => Ok(None),
    }
}

// ---- Python entry points -------------------------------------------------------------------------

fn opt_str(o: &Option<Bound<'_, PyAny>>) -> PyResult<Option<String>> {
    match o {
        Some(v) if !v.is_none() => Ok(Some(v.str()?.to_string())),
        _ => Ok(None),
    }
}

/// `frappe.permissions.has_permission` (frappe:frappe/permissions.py:80-226).
#[pyfunction]
#[pyo3(signature = (doctype, ptype="read", doc=None, user=None, *, parent_doctype=None, print_logs=true, debug=false, ignore_share_permissions=false, throw=false))]
#[allow(clippy::too_many_arguments)]
fn perm_has_permission<'py>(
    py: Python<'py>,
    doctype: Bound<'py, PyAny>,
    ptype: &str,
    doc: Option<Bound<'py, PyAny>>,
    user: Option<Bound<'py, PyAny>>,
    parent_doctype: Option<String>,
    print_logs: bool,
    debug: bool,
    ignore_share_permissions: bool,
    throw: bool,
) -> PyResult<bool> {
    let ctx = Ctx::new(py)?;
    let user = opt_str(&user)?;
    // `if doc:` (permissions.py:133): an empty name asks about the DocType.
    let doc = match doc {
        Some(d) if d.is_truthy()? => Some(d),
        _ => None,
    };
    // The first argument may be the document (permissions.py:116-119).
    let (doctype, doc) = match (
        &doc,
        doctype.hasattr("doctype")? && !doctype.is_instance_of::<PyString>(),
    ) {
        (None, true) => (
            doctype.getattr("doctype")?.extract::<String>()?,
            Some(doctype.clone()),
        ),
        _ => match doctype.extract::<Option<String>>()? {
            Some(dt) => (dt, doc),
            // `has_permission(None, doc="x")`: Administrator is asked before the metadata of None.
            None if !doc.as_ref().map_or(Ok(false), |d| d.hasattr("doctype"))? => {
                let asked = match &user {
                    Some(u) if !u.is_empty() => u.clone(),
                    _ => crate::utils::session_user(py)?.unwrap_or_default(),
                };
                if asked == "Administrator" {
                    return Ok(true);
                }
                return Err(crate::report::no_doctype(py)?);
            }
            None => (
                doc.as_ref()
                    .map(|d| d.getattr("doctype"))
                    .transpose()?
                    .map(|d| d.extract())
                    .transpose()?
                    .unwrap_or_default(),
                doc,
            ),
        },
    };
    if throw {
        return frappe_has_permission(
            &ctx,
            &doctype,
            ptype,
            doc.as_ref(),
            user.as_deref(),
            true,
            parent_doctype.as_deref(),
            debug,
            ignore_share_permissions,
        );
    }
    has_permission(
        &ctx,
        &Check {
            doctype: &doctype,
            ptype,
            doc: doc.as_ref(),
            user: user.as_deref(),
            parent_doctype: parent_doctype.as_deref(),
            print_logs,
            debug,
            ignore_share_permissions,
        },
    )
}

#[pyfunction]
#[pyo3(signature = (doctype_meta, user=None, is_owner=None, debug=false))]
fn perm_get_role_permissions<'py>(
    py: Python<'py>,
    doctype_meta: Bound<'py, PyAny>,
    user: Option<Bound<'py, PyAny>>,
    is_owner: Option<Bound<'py, PyAny>>,
    debug: bool,
) -> R<'py> {
    let ctx = Ctx::new(py)?;
    let name: String = if doctype_meta.is_instance_of::<PyString>() {
        doctype_meta.extract()?
    } else {
        doctype_meta.getattr("name")?.extract()?
    };
    let is_owner = match &is_owner {
        Some(o) => o.is_truthy()?,
        None => false,
    };
    role_permissions_py(&ctx, &name, opt_str(&user)?.as_deref(), is_owner, debug)
}

#[pyfunction]
#[pyo3(signature = (doc, user=None, ptype=None, debug=false))]
fn perm_get_doc_permissions<'py>(
    py: Python<'py>,
    doc: Bound<'py, PyAny>,
    user: Option<Bound<'py, PyAny>>,
    ptype: Option<String>,
    debug: bool,
) -> R<'py> {
    let ctx = Ctx::new(py)?;
    get_doc_permissions(
        &ctx,
        &doc,
        opt_str(&user)?.as_deref(),
        ptype.as_deref(),
        debug,
    )
}

#[pyfunction]
#[pyo3(signature = (doc, user=None, debug=false, *, ptype=None))]
fn perm_has_user_permission(
    py: Python<'_>,
    doc: Bound<'_, PyAny>,
    user: Option<Bound<'_, PyAny>>,
    debug: bool,
    ptype: Option<String>,
) -> PyResult<bool> {
    let _ = debug;
    let ctx = Ctx::new(py)?;
    has_user_permission(&ctx, &doc, opt_str(&user)?.as_deref(), ptype.as_deref())
}

#[pyfunction]
#[pyo3(signature = (doc, ptype, user=None, debug=false))]
fn perm_has_controller_permissions(
    py: Python<'_>,
    doc: Bound<'_, PyAny>,
    ptype: Option<String>,
    user: Option<Bound<'_, PyAny>>,
    debug: bool,
) -> PyResult<bool> {
    let ctx = Ctx::new(py)?;
    let user = session_user(&ctx, opt_str(&user)?.as_deref())?;
    has_controller_permissions(&ctx, &doc, ptype.as_deref(), &user, debug)
}

#[pyfunction]
#[pyo3(signature = (user=None))]
fn perm_get_user_permissions<'py>(py: Python<'py>, user: Option<Bound<'py, PyAny>>) -> R<'py> {
    get_user_permissions(py, opt_str(&user)?.as_deref())
}

#[pyfunction]
#[pyo3(signature = (user=None, with_standard=true))]
fn perm_get_roles(
    py: Python<'_>,
    user: Option<Bound<'_, PyAny>>,
    with_standard: bool,
) -> PyResult<Vec<String>> {
    let ctx = Ctx::new(py)?;
    let user = session_user(&ctx, opt_str(&user)?.as_deref())?;
    let roles = get_roles(&ctx, &user)?;
    if with_standard {
        return Ok(roles);
    }
    Ok(roles
        .into_iter()
        .filter(|r| !perm::AUTOMATIC_ROLES.contains(&r.as_str()))
        .collect())
}

#[pyfunction]
#[pyo3(signature = (user=None))]
fn perm_is_system_user(py: Python<'_>, user: Option<Bound<'_, PyAny>>) -> PyResult<bool> {
    let ctx = Ctx::new(py)?;
    let user = session_user(&ctx, opt_str(&user)?.as_deref())?;
    is_system_user(&ctx, &user)
}

#[pyfunction]
#[pyo3(signature = (doctype, access_type="read"))]
fn perm_get_doctype_roles(
    py: Python<'_>,
    doctype: &str,
    access_type: &str,
) -> PyResult<Vec<String>> {
    doctype_roles(&Ctx::new(py)?, doctype, access_type)
}

#[pyfunction]
#[pyo3(signature = (doctype=None))]
fn perm_get_rights(py: Python<'_>, doctype: Option<String>) -> PyResult<Vec<String>> {
    get_rights(py, doctype.as_deref())
}

#[pyfunction]
#[pyo3(signature = (doctype=None))]
fn perm_allow_everything<'py>(py: Python<'py>, doctype: Option<String>) -> R<'py> {
    let d = PyDict::new(py);
    for r in get_rights(py, doctype.as_deref())? {
        d.set_item(r, 1)?;
    }
    Ok(d.into_any())
}

#[pyfunction]
#[pyo3(signature = (user_permissions, doctype, with_default_doc=true))]
fn perm_filter_allowed_docs_for_doctype<'py>(
    py: Python<'py>,
    user_permissions: Bound<'py, PyAny>,
    doctype: &str,
    with_default_doc: bool,
) -> R<'py> {
    filter_allowed_docs(py, &user_permissions, doctype, with_default_doc)
}

#[pyfunction]
#[pyo3(signature = (user=None))]
fn perm_get_doctypes_with_read(
    py: Python<'_>,
    user: Option<Bound<'_, PyAny>>,
) -> PyResult<Vec<String>> {
    let ctx = Ctx::new(py)?;
    doctypes_with_read(&ctx, opt_str(&user)?.as_deref())
}

#[pyfunction]
#[pyo3(signature = (doctype=None, user=None, roles=None))]
fn perm_get_valid_perms<'py>(
    py: Python<'py>,
    doctype: Option<String>,
    user: Option<Bound<'py, PyAny>>,
    roles: Option<Vec<String>>,
) -> R<'py> {
    let ctx = Ctx::new(py)?;
    get_valid_perms(&ctx, doctype.as_deref(), opt_str(&user)?.as_deref(), roles)
}

#[pyfunction]
#[pyo3(signature = (roles, perm_doctype="DocPerm", filters=None))]
fn perm_get_perms_for<'py>(
    py: Python<'py>,
    roles: Vec<String>,
    perm_doctype: &str,
    filters: Option<Bound<'py, PyAny>>,
) -> R<'py> {
    get_perms_for(py, &roles, perm_doctype, filters.as_ref())
}

#[pyfunction]
fn perm_get_doctypes_with_custom_docperms(py: Python<'_>) -> PyResult<Vec<String>> {
    doctypes_with_custom_docperms(py)
}

#[pyfunction]
fn perm_get_all_perms<'py>(py: Python<'py>, role: &str) -> R<'py> {
    get_all_perms(py, role)
}

#[pyfunction]
#[pyo3(signature = (child_doctype, ptype="read", child_doc=None, user=None, parent_doctype=None, *, debug=false, print_logs=true))]
#[allow(clippy::too_many_arguments)]
fn perm_has_child_permission(
    py: Python<'_>,
    child_doctype: &str,
    ptype: &str,
    child_doc: Option<Bound<'_, PyAny>>,
    user: Option<Bound<'_, PyAny>>,
    parent_doctype: Option<String>,
    debug: bool,
    print_logs: bool,
) -> PyResult<bool> {
    let ctx = Ctx::new(py)?;
    let user = session_user(&ctx, opt_str(&user)?.as_deref())?;
    has_child_permission(
        &ctx,
        child_doctype,
        ptype,
        child_doc.as_ref(),
        &user,
        parent_doctype.as_deref(),
        print_logs,
        debug,
    )
}

#[pyfunction]
#[pyo3(signature = (doctype, ptype="read"))]
fn perm_check_doctype_permission(py: Python<'_>, doctype: &str, ptype: &str) -> PyResult<()> {
    check_doctype_permission(&Ctx::new(py)?, doctype, ptype)
}

/// `frappe.only_has_select_perm` (frappe:frappe/__init__.py:609-618), with Python's `and`:
/// the `select` value when it is falsy, else `not read`.
#[pyfunction]
#[pyo3(signature = (doctype, user=None, ignore_permissions=false))]
fn only_has_select_perm_py<'py>(
    py: Python<'py>,
    doctype: Bound<'py, PyAny>,
    user: Option<Bound<'py, PyAny>>,
    ignore_permissions: bool,
) -> R<'py> {
    if ignore_permissions {
        return Ok(false.into_pyobject(py)?.to_owned().into_any());
    }
    let ctx = Ctx::new(py)?;
    let name: String = if doctype.is_instance_of::<PyString>() {
        doctype.extract()?
    } else {
        doctype.getattr("name")?.extract()?
    };
    let user = session_user(&ctx, opt_str(&user)?.as_deref())?;
    let rp = role_permissions_py(&ctx, &name, Some(&user), false, false)?;
    let select = get(&rp, "select")?;
    if !select.is_truthy()? {
        return Ok(select);
    }
    Ok((!truthy_key(&rp, "read")?)
        .into_pyobject(py)?
        .to_owned()
        .into_any())
}

/// `get_permitted_documents(doctype)` (frappe:frappe/core/doctype/user_permission/
/// user_permission.py:191-198): `sorted(..., key=is_default, reverse=True)`, through Python's
/// `sorted` so the order of equal keys is stock's.
#[pyfunction]
fn perm_get_permitted_documents<'py>(py: Python<'py>, doctype: Bound<'py, PyAny>) -> R<'py> {
    let ups = get_user_permissions(py, None)?;
    let list = ups.call_method1("get", (doctype, PyList::empty(py)))?;
    let key = py
        .module("operator")?
        .getattr("methodcaller")?
        .call1(("get", "is_default"))?;
    let sorted = py.module("builtins")?.getattr("sorted")?.call(
        (list,),
        Some(&kw(
            py,
            &[
                ("key", key),
                ("reverse", true.into_pyobject(py)?.to_owned().into_any()),
            ],
        )?),
    )?;
    let out = PyList::empty(py);
    for d in sorted.try_iter()? {
        let doc = get(&d?, "doc")?;
        if doc.is_truthy()? {
            out.append(doc)?;
        }
    }
    Ok(out.into_any())
}

/// `frappe.share.get_shared` (frappe:frappe/share.py:183-214).
#[pyfunction]
#[pyo3(signature = (doctype, user=None, rights=None, *, filters=None, limit=None))]
fn share_get_shared<'py>(
    py: Python<'py>,
    doctype: &str,
    user: Option<Bound<'py, PyAny>>,
    rights: Option<Vec<String>>,
    filters: Option<Bound<'py, PyAny>>,
    limit: Option<i64>,
) -> R<'py> {
    let ctx = Ctx::new(py)?;
    get_shared(
        &ctx,
        doctype,
        opt_str(&user)?.as_deref(),
        rights.as_deref(),
        filters.as_ref(),
        limit,
    )
}

#[pyfunction]
#[pyo3(signature = (doctype, parenttype=None, user=None, permission_type=None, *, ignore_virtual=false))]
fn model_get_permitted_fields(
    py: Python<'_>,
    doctype: &str,
    parenttype: Option<String>,
    user: Option<Bound<'_, PyAny>>,
    permission_type: Option<String>,
    ignore_virtual: bool,
) -> PyResult<Vec<String>> {
    let ctx = Ctx::new(py)?;
    get_permitted_fields(
        &ctx,
        doctype,
        parenttype.as_deref(),
        opt_str(&user)?.as_deref(),
        permission_type.as_deref(),
        ignore_virtual,
    )
}

#[pyfunction]
#[pyo3(signature = (doctype, permission_type="read", parenttype=None, user=None))]
fn meta_get_permlevel_access(
    py: Python<'_>,
    doctype: &str,
    permission_type: &str,
    parenttype: Option<String>,
    user: Option<Bound<'_, PyAny>>,
) -> PyResult<Vec<i64>> {
    let ctx = Ctx::new(py)?;
    let loaded = ctx.meta(doctype)?;
    permlevel_access(
        &ctx,
        &loaded,
        permission_type,
        parenttype.as_deref(),
        opt_str(&user)?.as_deref(),
    )
}

#[pyfunction]
#[pyo3(signature = (doctype, parenttype=None, user=None, permission_type=Some(String::from("read")), with_virtual_fields=true))]
fn meta_get_permitted_fieldnames(
    py: Python<'_>,
    doctype: &str,
    parenttype: Option<String>,
    user: Option<Bound<'_, PyAny>>,
    permission_type: Option<String>,
    with_virtual_fields: bool,
) -> PyResult<Vec<String>> {
    let ctx = Ctx::new(py)?;
    let loaded = ctx.meta(doctype)?;
    permitted_fieldnames(
        &ctx,
        &loaded,
        parenttype.as_deref(),
        opt_str(&user)?.as_deref(),
        permission_type.as_deref(),
        with_virtual_fields,
    )
}

#[pyfunction]
#[pyo3(signature = (doctype, parenttype=None))]
fn meta_get_masked_fields<'py>(
    py: Python<'py>,
    doctype: &str,
    parenttype: Option<String>,
) -> R<'py> {
    let ctx = Ctx::new(py)?;
    let loaded = ctx.meta(doctype)?;
    let out = PyList::empty(py);
    for df in masked_fields(&ctx, &loaded, parenttype.as_deref())? {
        out.append(field_row(py, &loaded, &df)?)?;
    }
    Ok(out.into_any())
}

/// A DocField-like object (`fieldtype`, `options`, `fieldname`) as Rust data.
fn docfield_of(o: &Bound<'_, PyAny>) -> PyResult<DocField> {
    let attr = |k: &str| -> PyResult<Option<String>> {
        let v = match o.cast::<PyDict>() {
            Ok(d) => d.get_item(k)?,
            Err(_) => o.getattr_opt(k)?,
        };
        v.filter(|v| !v.is_none())
            .map(|v| v.str().map(|s| s.to_string()))
            .transpose()
    };
    Ok(DocField {
        fieldname: attr("fieldname")?.unwrap_or_default(),
        fieldtype: attr("fieldtype")?.unwrap_or_default(),
        options: attr("options")?,
        ..Default::default()
    })
}

fn docfields_of(list: &Bound<'_, PyAny>) -> PyResult<Vec<DocField>> {
    list.try_iter()?.map(|f| docfield_of(&f?)).collect()
}

#[pyfunction]
fn mask_field_value<'py>(
    py: Python<'py>,
    field: Bound<'py, PyAny>,
    val: Bound<'py, PyAny>,
) -> R<'py> {
    mask_value(py, &docfield_of(&field)?, &val)
}

#[pyfunction]
#[pyo3(name = "mask_dict_results")]
fn mask_dict_results_py<'py>(
    py: Python<'py>,
    result: Bound<'py, PyAny>,
    masked_fields: Bound<'py, PyAny>,
) -> R<'py> {
    mask_dict_results(py, &result, &docfields_of(&masked_fields)?)
}

#[pyfunction]
#[pyo3(name = "mask_list_results")]
fn mask_list_results_py<'py>(
    py: Python<'py>,
    result: Bound<'py, PyAny>,
    masked_fields: Bound<'py, PyAny>,
    field_index_map: Bound<'py, PyDict>,
) -> R<'py> {
    let index: Vec<(String, usize)> = field_index_map
        .iter()
        .map(|(k, v)| Ok((k.extract()?, v.extract()?)))
        .collect::<PyResult<_>>()?;
    mask_list_results(py, &result, &docfields_of(&masked_fields)?, &index)
}

#[pyfunction]
#[pyo3(name = "mask_pluck_results")]
fn mask_pluck_results_py<'py>(
    py: Python<'py>,
    result: Bound<'py, PyAny>,
    masked_fields: Bound<'py, PyAny>,
    fields: Bound<'py, PyAny>,
) -> R<'py> {
    mask_pluck_results(py, &result, &docfields_of(&masked_fields)?, &fields)
}

/// An `Engine` after `get_query(doctype, user=, db_query_compat=True)`, as reportview builds it.
fn match_engine<'py>(
    py: Python<'py>,
    doctype: &Bound<'py, PyAny>,
    user: Option<Bound<'py, PyAny>>,
) -> R<'py> {
    if !doctype.is_instance_of::<PyString>() {
        // TABLE_NAME_PATTERN.match (frappe:frappe/query_builder/builder.py:68-73).
        return Err(PyTypeError::new_err(format!(
            "expected string or bytes-like object, got '{}'",
            doctype.get_type().name()?
        )));
    }
    let engine = py
        .module("frappe.database.query")?
        .getattr("Engine")?
        .call0()?;
    let user = user.unwrap_or_else(|| py.None().into_bound(py));
    engine.call_method(
        "get_query",
        (doctype,),
        Some(&kw(
            py,
            &[
                ("user", user),
                (
                    "db_query_compat",
                    true.into_pyobject(py)?.to_owned().into_any(),
                ),
            ],
        )?),
    )?;
    Ok(engine)
}

/// `build_match_conditions(doctype, user, as_condition)` (frappe:frappe/desk/reportview.py:
/// 1023-1031).
#[pyfunction]
#[pyo3(signature = (doctype, user=None, as_condition=true))]
fn reportview_build_match_conditions<'py>(
    py: Python<'py>,
    doctype: Bound<'py, PyAny>,
    user: Option<Bound<'py, PyAny>>,
    as_condition: bool,
) -> R<'py> {
    let engine = match_engine(py, &doctype, user)?;
    let cond = engine.call_method1("build_match_conditions", (as_condition,))?;
    if as_condition {
        return cond.call_method1("replace", ("%", "%%"));
    }
    Ok(cond)
}

/// `get_match_cond(doctype, as_condition)` (frappe:frappe/desk/reportview.py:1012-1020).
#[pyfunction]
#[pyo3(signature = (doctype, as_condition=true))]
fn reportview_get_match_cond<'py>(
    py: Python<'py>,
    doctype: Bound<'py, PyAny>,
    as_condition: bool,
) -> R<'py> {
    let engine = match_engine(py, &doctype, None)?;
    let cond = engine.call_method1("build_match_conditions", (as_condition,))?;
    if !as_condition {
        return Ok(cond);
    }
    let text = if cond.is_truthy()? {
        format!(" and ({})", cond.str()?)
    } else {
        String::new()
    };
    Ok(s(py, &text.replace('%', "%%")))
}

pub(crate) fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_function(wrap_pyfunction!(perm_has_permission, module)?)?;
    module.add_function(wrap_pyfunction!(perm_get_role_permissions, module)?)?;
    module.add_function(wrap_pyfunction!(perm_get_doc_permissions, module)?)?;
    module.add_function(wrap_pyfunction!(perm_has_user_permission, module)?)?;
    module.add_function(wrap_pyfunction!(perm_has_controller_permissions, module)?)?;
    module.add_function(wrap_pyfunction!(perm_builtin_has_permission, module)?)?;
    module.add_function(wrap_pyfunction!(perm_builtin_query_conditions, module)?)?;
    module.add_function(wrap_pyfunction!(perm_get_user_permissions, module)?)?;
    module.add_function(wrap_pyfunction!(perm_get_roles, module)?)?;
    module.add_function(wrap_pyfunction!(perm_is_system_user, module)?)?;
    module.add_function(wrap_pyfunction!(perm_get_doctype_roles, module)?)?;
    module.add_function(wrap_pyfunction!(perm_get_rights, module)?)?;
    module.add_function(wrap_pyfunction!(perm_allow_everything, module)?)?;
    module.add_function(wrap_pyfunction!(
        perm_filter_allowed_docs_for_doctype,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(perm_get_valid_perms, module)?)?;
    module.add_function(wrap_pyfunction!(perm_get_perms_for, module)?)?;
    module.add_function(wrap_pyfunction!(
        perm_get_doctypes_with_custom_docperms,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(perm_get_all_perms, module)?)?;
    module.add_function(wrap_pyfunction!(perm_has_child_permission, module)?)?;
    module.add_function(wrap_pyfunction!(perm_check_doctype_permission, module)?)?;
    module.add_function(wrap_pyfunction!(only_has_select_perm_py, module)?)?;
    module.add_function(wrap_pyfunction!(perm_get_permitted_documents, module)?)?;
    module.add_function(wrap_pyfunction!(reportview_build_match_conditions, module)?)?;
    module.add_function(wrap_pyfunction!(reportview_get_match_cond, module)?)?;
    module.add_function(wrap_pyfunction!(share_get_shared, module)?)?;
    module.add_function(wrap_pyfunction!(perm_get_doctypes_with_read, module)?)?;
    module.add_function(wrap_pyfunction!(model_get_permitted_fields, module)?)?;
    module.add_function(wrap_pyfunction!(meta_get_permlevel_access, module)?)?;
    module.add_function(wrap_pyfunction!(meta_get_permitted_fieldnames, module)?)?;
    module.add_function(wrap_pyfunction!(meta_get_masked_fields, module)?)?;
    module.add_function(wrap_pyfunction!(mask_field_value, module)?)?;
    module.add_function(wrap_pyfunction!(mask_dict_results_py, module)?)?;
    module.add_function(wrap_pyfunction!(mask_list_results_py, module)?)?;
    module.add_function(wrap_pyfunction!(mask_pluck_results_py, module)?)?;
    module.add_function(wrap_pyfunction!(doctype_ptype_map, module)?)?;
    Ok(())
}
