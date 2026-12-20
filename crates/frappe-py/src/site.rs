//! Site-bound services of the lifecycle (ARC-01): the bound site and database, metadata lookup,
//! hooks, roles and permission decisions (M5).
//!
//! Caches are keyed by site and hold plain Rust data behind a `Mutex` that is released before any
//! Python call (ARC-04).

use crate::pyval::{dict_to_json, hook_to_py, json_to_py, to_hook};
use crate::{current_db, frappe_exception, Database};
use frappe_core::hooks::{self, HookValue};
use frappe_core::meta::DocMeta;
use frappe_core::perm;
use frappe_core::predicates::{Param, Query};
use frappe_core::value::bold;
use pyo3::exceptions::{PyNotImplementedError, PyTypeError};
use pyo3::prelude::*;
use pyo3::types::{PyDict, PyList, PyTuple};
use serde_json::{Map, Value};
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};

/// A DocType's metadata and the rows it was built from.
pub(crate) struct Loaded {
    pub meta: DocMeta,
    pub fields: Vec<Map<String, Value>>,
    pub perms: Vec<Map<String, Value>>,
}

type Hooks = Arc<Vec<(HookValue, HookValue)>>;

type MetaCache = HashMap<(String, String), Arc<Loaded>>;

static META: LazyLock<Mutex<MetaCache>> = LazyLock::new(Default::default);
/// The `metadata_version` each site's `META` entries were loaded under.
static META_VERSION: LazyLock<Mutex<HashMap<String, Option<String>>>> =
    LazyLock::new(Default::default);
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
        let frappe = py.import("frappe")?;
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
        self.py.import("frappe.exceptions")?.getattr(exc)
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

    /// Metadata lookup (ARC-01): `frappe.get_meta`, built from the stored rows and cached per
    /// site (frappe:frappe/model/meta.py:68-89).
    pub fn loaded(&self, doctype: &str) -> PyResult<Arc<Loaded>> {
        self.check_metadata_version()?;
        let key = (self.site.clone(), doctype.to_string());
        if let Some(hit) = lock(&META).get(&key).cloned() {
            return Ok(hit);
        }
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
            return Err(self.throw(&format!("DocType {doctype} not found"), "DoesNotExistError"));
        }
        let row = dict_to_json(row.cast::<PyDict>()?);
        let fields: Vec<_> = self
            .sql_dicts(
                "select * from `tabDocField` where `parent`=%s and `parenttype`='DocType' and `parentfield`='fields' order by `idx`",
                vec![self.s(doctype)],
            )?
            .iter()
            .map(dict_to_json)
            .collect();
        // Custom DocPerm replaces DocPerm when there is any (frappe:frappe/model/meta.py:638-650).
        let mut perms: Vec<_> = self
            .sql_dicts(
                "select * from `tabCustom DocPerm` where `parent`=%s order by `idx`",
                vec![self.s(doctype)],
            )?
            .iter()
            .map(dict_to_json)
            .collect();
        if perms.is_empty() {
            perms = self
                .sql_dicts(
                    "select * from `tabDocPerm` where `parent`=%s and `parenttype`='DocType' and `parentfield`='permissions' order by `idx`",
                    vec![self.s(doctype)],
                )?
                .iter()
                .map(dict_to_json)
                .collect();
        }
        // Custom Fields and Property Setters change the meta (meta.py:408-430): not built.
        if self
            .sql(
                "select `name` from `tabCustom Field` where `dt`=%s limit 1",
                vec![self.s(doctype)],
            )?
            .len()?
            > 0
        {
            return Err(self.not_built("Custom Field on a DocType's meta", doctype));
        }
        if self
            .sql(
                "select `name` from `tabProperty Setter` where `doc_type`=%s limit 1",
                vec![self.s(doctype)],
            )?
            .len()?
            > 0
        {
            return Err(self.not_built("Property Setter on a DocType's meta", doctype));
        }
        let meta = DocMeta::from_rows(&row, &fields, &perms);
        let loaded = Arc::new(Loaded {
            meta,
            fields,
            perms,
        });
        lock(&META).insert(key, loaded.clone());
        Ok(loaded)
    }

    /// Meta invalidation, once per request (`frappe.local`). Stock's per-process copy of
    /// `doctype_meta::{doctype}` is dropped by Redis client tracking when another process deletes
    /// the key (frappe:frappe/utils/redis_wrapper.py:483-502, 662-698); every path that does so,
    /// `clear_cache(doctype=...)` (Custom Field, Property Setter, DocType saves, migrate) and the
    /// site-wide `clear_cache()`, also sets a new `metadata_version`
    /// (frappe:frappe/cache_manager.py:297-319, 342-345). RFrappe never writes `doctype_meta::*`
    /// (decision 0005), so it reads `metadata_version` at a request's first meta lookup and drops
    /// the site's `META` entries when it changed. Coarser than stock (all doctypes of the site,
    /// not one), never staler than one request.
    fn check_metadata_version(&self) -> PyResult<()> {
        let local = self.frappe.getattr("local")?;
        if local
            .getattr_opt("rfrappe_metadata_version_checked")?
            .is_some_and(|v| v.is_truthy().unwrap_or(false))
        {
            return Ok(());
        }
        let current: Option<String> = match crate::cache::get_shared(self.py, "metadata_version")? {
            Some(v) if !v.is_none() => Some(v.str()?.to_string()),
            _ => None,
        };
        let stale = {
            let mut versions = lock(&META_VERSION);
            let seen = versions.insert(self.site.clone(), current.clone());
            matches!(seen, Some(old) if old != current)
        };
        if stale {
            self.note(|| "[meta] metadata_version changed: dropping this site's metas".to_string());
            let dropped: Vec<_> = {
                let mut meta = lock(&META);
                let keys: Vec<_> = meta.keys().filter(|k| k.0 == self.site).cloned().collect();
                keys.into_iter().filter_map(|k| meta.remove(&k)).collect()
            };
            drop(dropped);
        }
        local.setattr("rfrappe_metadata_version_checked", true)?;
        Ok(())
    }

    /// The meta if this process has already loaded it: the Rust side of stock's
    /// `client_cache.get_value(f"doctype_meta::{doctype}")` hit test (query.py:1979).
    pub fn meta_if_loaded(&self, doctype: &str) -> PyResult<Option<Arc<Loaded>>> {
        self.check_metadata_version()?;
        Ok(lock(&META)
            .get(&(self.site.clone(), doctype.to_string()))
            .cloned())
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

    /// `frappe.get_roles(user)` (frappe:frappe/permissions.py:548-575), read from the database
    /// each time: stock caches it in Redis, which RFrappe does not have.
    pub fn roles(&self, user: &str) -> PyResult<Vec<String>> {
        if user.is_empty() || user == perm::GUEST_ROLE {
            return Ok(vec![perm::GUEST_ROLE.into()]);
        }
        if user == "Administrator" {
            return self
                .sql("select `name` from `tabRole`", vec![])?
                .try_iter()?
                .map(|r| r?.get_item(0)?.extract())
                .collect();
        }
        let stored: Vec<String> = self
            .sql(
                "select `role` from `tabHas Role` where `parenttype`='User' and `parent`=%s",
                vec![self.s(user)],
            )?
            .try_iter()?
            .map(|r| r?.get_item(0)?.extract())
            .collect::<PyResult<_>>()?;
        let user_type = self.sql(
            "select `user_type` from `tabUser` where `name`=%s",
            vec![self.s(user)],
        )?;
        let system = user_type
            .try_iter()?
            .next()
            .transpose()?
            .and_then(|r| r.get_item(0).ok())
            .and_then(|v| v.extract::<String>().ok())
            .is_some_and(|t| t == "System User");
        Ok(perm::user_roles(&stored, system))
    }
}

trait IntoPyDictExt<'py> {
    fn into_py_dict(self, py: Python<'py>) -> PyResult<Bound<'py, PyDict>>;
}

impl<'py> IntoPyDictExt<'py> for [(&str, bool); 1] {
    fn into_py_dict(self, py: Python<'py>) -> PyResult<Bound<'py, PyDict>> {
        let d = PyDict::new(py);
        for (k, v) in self {
            d.set_item(k, v)?;
        }
        Ok(d)
    }
}

/// Drop the cached metadata and hooks of every site (`frappe.clear_cache`).
pub(crate) fn clear_caches() {
    let dropped = (
        std::mem::take(&mut *lock(&META)),
        std::mem::take(&mut *lock(&HOOKS)),
    );
    drop(dropped);
}

/// `has_permission` (frappe:frappe/permissions.py:80-221). Rust decides; the controller hooks are
/// called in Python. User Permissions and shares fail visibly where they would decide.
#[allow(clippy::too_many_arguments)]
const CHECK_LOGS: &str = "has_permission_check_logs";

/// `frappe.permissions.has_permission` with its `print_has_permission_check_logs` wrapper
/// (frappe:frappe/permissions.py:43-65): with `print_logs`, the reasons for a refusal are
/// collected in `frappe.flags.has_permission_check_logs` and shown with `msgprint` when the user
/// checks their own permission. Like stock, an exception leaves the flag in place.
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
    let flags = ctx.frappe.getattr("local")?.getattr("flags")?;
    let self_perm_check = match user {
        Some(u) if !u.is_empty() => u == ctx.user()?,
        _ => true,
    };
    if print_logs {
        flags.set_item(CHECK_LOGS, PyList::empty(ctx.py))?;
    }
    let result = permission_decision(
        ctx,
        doctype,
        ptype,
        doc,
        user,
        debug,
        ignore_share_permissions,
        print_logs,
    )?;
    if !result && self_perm_check && print_logs {
        let logs = flags.call_method1("get", (CHECK_LOGS,))?;
        if logs.is_truthy()? {
            let parts: Vec<String> = logs
                .try_iter()?
                .map(|l| l?.str().map(|s| s.to_string()))
                .collect::<PyResult<_>>()?;
            ctx.msgprint(&parts.join("<br>"))?;
        }
    }
    if print_logs {
        flags.call_method1("pop", (CHECK_LOGS, ctx.py.None()))?;
    }
    Ok(result)
}

/// `push_perm_check_log` (frappe:frappe/permissions.py:815-820).
fn push_perm_check_log(ctx: &Ctx<'_>, log: &str) -> PyResult<()> {
    let logs = ctx
        .frappe
        .getattr("local")?
        .getattr("flags")?
        .call_method1("get", (CHECK_LOGS,))?;
    if !logs.is_none() {
        logs.call_method1("append", (log,))?;
    }
    Ok(())
}

/// The body of `has_permission` (frappe:frappe/permissions.py:80-226).
#[allow(clippy::too_many_arguments)]
fn permission_decision<'py>(
    ctx: &Ctx<'py>,
    doctype: &str,
    ptype: &str,
    doc: Option<&Bound<'py, PyAny>>,
    user: Option<&str>,
    debug: bool,
    ignore_share_permissions: bool,
    print_logs: bool,
) -> PyResult<bool> {
    let user = match user {
        Some(u) if !u.is_empty() => u.to_string(),
        _ => ctx.user()?,
    };
    if user == "Administrator" {
        ctx.note(|| {
            format!(
                "[perm] rust:site::has_permission {ptype} {doctype}: Administrator, allowed; no \
                 Python callback (stock frappe:frappe/permissions.py:108-110)"
            )
        });
        return Ok(true);
    }
    if ptype == "share" {
        return Err(ctx.not_built("the disable_document_sharing check for share", doctype));
    }
    let loaded = ctx.meta(doctype)?;
    let meta = &loaded.meta;
    if meta.istable {
        return Err(ctx.not_built(
            "permission checks on a child DocType (has_child_permission)",
            doctype,
        ));
    }
    if doc.is_none() && meta.issingle {
        return Err(ctx.not_built("permissions of a single DocType", doctype));
    }
    let roles = ctx.roles(&user)?;
    let mut perm = match doc {
        Some(doc) => {
            let doc = if doc.is_instance_of::<pyo3::types::PyString>() {
                ctx.frappe.getattr("get_doc")?.call1((doctype, doc))?
            } else {
                doc.clone()
            };
            let perm = doc_permission(ctx, meta, &doc, ptype, &user, &roles, debug)?;
            if !perm {
                let logs = ctx
                    .frappe
                    .getattr("local")?
                    .getattr("flags")?
                    .call_method1("get", (CHECK_LOGS,))?;
                if !logs.is_truthy()? {
                    let mut msg =
                        format!("User {} does not have access to this document", bold(&user));
                    if meta.issingle {
                        msg.push_str(&format!(": {doctype}"));
                    } else if has_permission(ctx, doctype, "read", None, None, false, false, false)?
                    {
                        msg.push_str(&format!(": {doctype} - {}", doc.getattr("name")?.str()?));
                    }
                    push_perm_check_log(ctx, &msg)?;
                }
            }
            perm
        }
        None => {
            if ptype == "submit" && !meta.is_submittable {
                push_perm_check_log(ctx, "Document Type is not submittable")?;
                return Ok(false);
            }
            if ptype == "import" && !meta.allow_import {
                push_perm_check_log(ctx, "Document Type is not importable")?;
                return Ok(false);
            }
            let perm = perm::doctype_permission(meta, &roles, ptype);
            if !perm {
                push_perm_check_log(
                    ctx,
                    &format!(
                        "User {} does not have doctype access via role permission for document {}",
                        bold(&user),
                        bold(doctype)
                    ),
                )?;
            }
            perm
        }
    };
    if !perm && !ignore_share_permissions {
        perm = false_if_not_shared(ctx, doctype, ptype, doc, &user)?;
    }
    if !perm && ptype == "select" {
        perm = has_permission(
            ctx,
            doctype,
            "read",
            doc,
            Some(&user),
            debug,
            ignore_share_permissions,
            print_logs,
        )?;
    }
    ctx.note(|| format!("[perm] rust:site::has_permission {ptype} {doctype} {user}: {perm}"));
    Ok(perm)
}

/// `false_if_not_shared` (frappe:frappe/permissions.py:178-206) over `frappe.share.get_shared`
/// (frappe:frappe/share.py:183-214). Stock's `get_shared(..., limit=1)` passes
/// `limit_page_length`, so `DatabaseQuery.execute` emits its deprecation warning
/// (frappe:frappe/model/qb_query.py:162-165); RFrappe emits the same warning. A share that would
/// grant the permission is not built and fails visibly.
fn false_if_not_shared<'py>(
    ctx: &Ctx<'py>,
    doctype: &str,
    ptype: &str,
    doc: Option<&Bound<'py, PyAny>>,
    user: &str,
) -> PyResult<bool> {
    if !perm::SHARE_RIGHTS.contains(&ptype) {
        if ctx.table_exists("tabPermission Type")?
            && ctx
                .sql(
                    "select `name` from `tabPermission Type` where `doc_type`=%s and `perm_type`=%s limit 1",
                    vec![ctx.s(doctype), ctx.s(ptype)],
                )?
                .len()?
                > 0
        {
            return Err(ctx.not_built("custom permission types", doctype));
        }
        return Ok(false);
    }
    let right = if matches!(ptype, "email" | "print") {
        "read"
    } else {
        ptype
    };
    ctx.py
        .import("frappe.deprecation_dumpster")?
        .getattr("deprecation_warning")?
        .call1((
            "2024-01-01",
            "v17",
            "The 'limit_page_length' parameter is deprecated. Use 'limit' instead.",
        ))?;
    let mut sql = format!(
        "select `name` from `tabDocShare` where `{right}`=1 and `share_doctype`=%s and (`user`=%s{})",
        if user != "Guest" { " or `everyone`=1" } else { "" }
    );
    let mut params = vec![ctx.s(doctype), ctx.s(user)];
    if let Some(doc) = doc {
        sql.push_str(" and `share_name`=%s");
        let name = if doc.is_instance_of::<pyo3::types::PyString>() {
            doc.clone()
        } else {
            doc.getattr("name")?
        };
        params.push(name);
    }
    sql.push_str(" limit 1");
    if ctx.sql(&sql, params)?.len()? > 0 {
        return Err(ctx.not_built("permission through a DocShare", doctype));
    }
    Ok(false)
}

/// `get_doc_permissions(doc, user, ptype).get(ptype)` (frappe:frappe/permissions.py:229-276).
fn doc_permission<'py>(
    ctx: &Ctx<'py>,
    meta: &DocMeta,
    doc: &Bound<'py, PyAny>,
    ptype: &str,
    user: &str,
    roles: &[String],
    debug: bool,
) -> PyResult<bool> {
    // has_controller_permissions (permissions.py:483-500): hooks[doctype] + hooks["*"], last first.
    let hooks = ctx.hook("has_permission")?;
    let mut methods = Vec::new();
    if let Some(hooks) = &hooks {
        for key in [meta.name.as_str(), "*"] {
            if let Some(v) = hooks.get(key) {
                methods.extend(v.strings());
            }
        }
    }
    for method in methods.iter().rev() {
        ctx.note(|| format!("[perm] rust:site::doc_permission -> py:{method}({ptype})"));
        let kwargs = PyDict::new(ctx.py);
        kwargs.set_item("doc", doc)?;
        kwargs.set_item("ptype", ptype)?;
        kwargs.set_item("user", user)?;
        kwargs.set_item("debug", debug)?;
        let result = ctx.frappe.getattr("call")?.call((method,), Some(&kwargs))?;
        if !result.is_truthy()? {
            push_perm_check_log(ctx, "Not allowed via controller permission check")?;
            return Ok(false);
        }
    }
    let owner: String = doc
        .getattr("__dict__")?
        .get_item("owner")
        .ok()
        .and_then(|v| v.extract::<Option<String>>().ok().flatten())
        .unwrap_or_default();
    let is_owner = owner.to_lowercase() == user.to_lowercase();
    // has_user_permission (permissions.py:342-420): RFrappe does not build User Permissions.
    if user != "Guest"
        && ctx
            .sql(
                "select `name` from `tabUser Permission` where `user`=%s limit 1",
                vec![ctx.s(user)],
            )?
            .len()?
            > 0
    {
        return Err(ctx.not_built("User Permissions in the permission decision", &meta.name));
    }
    Ok(perm::doc_permission(meta, roles, is_owner, ptype))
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
    let out = has_permission(
        ctx,
        doctype,
        ptype,
        doc,
        user,
        debug,
        ignore_share_permissions,
        throw,
    )?;
    if throw && !out {
        if doc.is_some() {
            check_doctype_permission(ctx, doctype, ptype)?;
        }
        let label = match doc {
            Some(d) if d.is_instance_of::<pyo3::types::PyString>() => {
                format!("{doctype} {}", d.str()?)
            }
            Some(d) => format!("{doctype} {}", d.getattr("name")?.str()?),
            None => doctype.to_string(),
        };
        let flags = ctx.frappe.getattr("local")?.getattr("flags")?;
        flags.set_item("error_message", format!("No permission for {label}"))?;
        return Err(ctx.exc("PermissionError", ()));
    }
    Ok(out)
}

/// `check_doctype_permission` (frappe:frappe/permissions.py:924-938).
pub(crate) fn check_doctype_permission(ctx: &Ctx<'_>, doctype: &str, ptype: &str) -> PyResult<()> {
    let local = ctx.frappe.getattr("local")?;
    let saved = local.getattr("message_log")?;
    local.setattr("message_log", PyList::empty(ctx.py))?;
    match frappe_has_permission(ctx, doctype, ptype, None, None, true, false, true) {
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

#[pyfunction]
#[pyo3(signature = (doctype, ptype="read", doc=None, user=None, throw=false, debug=false, ignore_share_permissions=false))]
#[allow(clippy::too_many_arguments)]
fn has_permission_py<'py>(
    py: Python<'py>,
    doctype: Bound<'py, PyAny>,
    ptype: &str,
    doc: Option<Bound<'py, PyAny>>,
    user: Option<String>,
    throw: bool,
    debug: bool,
    ignore_share_permissions: bool,
) -> PyResult<bool> {
    let ctx = Ctx::new(py)?;
    let (doctype, doc) = match doctype.extract::<Option<String>>() {
        Ok(Some(dt)) => (dt, doc),
        // The first argument may be the document (permissions.py:115-118).
        _ => {
            let dt = doc
                .as_ref()
                .map(|d| d.getattr("doctype"))
                .transpose()?
                .or_else(|| doctype.getattr("doctype").ok())
                .map(|d| d.extract::<String>())
                .transpose()?
                .unwrap_or_default();
            let doc = doc.or_else(|| (!doctype.is_none()).then_some(doctype));
            (dt, doc)
        }
    };
    frappe_has_permission(
        &ctx,
        &doctype,
        ptype,
        doc.as_ref(),
        user.as_deref(),
        throw,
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

/// `frappe.get_meta(doctype)` as a dict for the Python `Meta`: the DocType row, the DocField and
/// permission rows, the valid columns.
#[pyfunction]
fn get_meta<'py>(py: Python<'py>, doctype: &str) -> PyResult<Bound<'py, PyDict>> {
    let ctx = Ctx::new(py)?;
    let loaded = ctx.meta(doctype)?;
    let out = PyDict::new(py);
    out.set_item(
        "row",
        json_to_py(py, &Value::Object(loaded.meta.row.clone()))?,
    )?;
    let fields = PyList::empty(py);
    for f in &loaded.fields {
        fields.append(json_to_py(py, &Value::Object(f.clone()))?)?;
    }
    out.set_item("fields", fields)?;
    let perms = PyList::empty(py);
    for p in &loaded.perms {
        perms.append(json_to_py(py, &Value::Object(p.clone()))?)?;
    }
    out.set_item("permissions", perms)?;
    out.set_item("valid_columns", loaded.meta.valid_fields())?;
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
    if hooks::NOT_BUILT.contains(&hook) {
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

/// The controller of a DocType (frappe:frappe/model/document.py:112-170): `None` for a custom
/// DocType (the base class), else `(module path, class name)`. Class overrides fail visibly.
#[pyfunction]
fn controller_spec(
    py: Python<'_>,
    doctype: &str,
    module_app: Bound<'_, PyAny>,
) -> PyResult<Option<(String, String)>> {
    let ctx = Ctx::new(py)?;
    let loaded = ctx.meta(doctype)?;
    let meta = &loaded.meta;
    if meta.custom {
        if meta.is_tree {
            return Err(ctx.not_built("NestedSet controllers of custom tree DocTypes", doctype));
        }
        return Ok(None);
    }
    for hook in ["override_doctype_class", "extend_doctype_class"] {
        if ctx
            .hook(hook)?
            .and_then(|h| h.get(doctype).cloned())
            .is_some()
        {
            return Err(ctx.not_built(hook, doctype));
        }
    }
    let scrub = frappe_core::context::scrub;
    let module = scrub(&meta.module);
    let app: Option<String> = module_app
        .get_item(&module)
        .ok()
        .and_then(|a| a.extract().ok());
    let Some(app) = app else {
        return Err(ctx.exc(
            "ImportError",
            (format!("Module {} not found", meta.module),),
        ));
    };
    let path = format!(
        "{app}.{module}.doctype.{}.{}",
        scrub(doctype),
        scrub(doctype)
    );
    Ok(Some((path, doctype.replace([' ', '-'], ""))))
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
fn clear_cache() {
    clear_caches();
}

pub fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    LazyLock::force(&META);
    LazyLock::force(&HOOKS);
    module.add_function(wrap_pyfunction!(get_meta, module)?)?;
    module.add_function(wrap_pyfunction!(get_hooks, module)?)?;
    module.add_function(wrap_pyfunction!(get_roles, module)?)?;
    module.add(
        "has_permission",
        wrap_pyfunction!(has_permission_py, module)?,
    )?;
    module.add_function(wrap_pyfunction!(controller_spec, module)?)?;
    module.add_function(wrap_pyfunction!(clear_cache, module)?)?;
    module.add_function(wrap_pyfunction!(clean_html, module)?)?;
    Ok(())
}
