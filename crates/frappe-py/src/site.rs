//! Site-bound services of the lifecycle (ARC-01): the bound site and database, metadata lookup,
//! hooks, roles and permission decisions (M5).
//!
//! Caches are keyed by site and hold plain Rust data behind a `Mutex` that is released before any
//! Python call (ARC-04).

use crate::pyval::{dict_to_json, hook_to_py, json_to_py, to_hook};
use crate::{current_db, frappe_exception, Database};
use frappe_core::hooks::{self, HookValue};
use frappe_core::meta::DocMeta;
use frappe_core::predicates::{Param, Query};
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
        let mut perms: Vec<_> = self
            .sql_dicts(
                "select * from `tabDocPerm` where `parent`=%s and `parenttype`='DocType' and `parentfield`='permissions' order by `idx`",
                vec![self.s(doctype)],
            )?
            .iter()
            .map(dict_to_json)
            .collect();
        // The DocType's own child tables, read as load_children_from_db reads them
        // (frappe:frappe/model/document.py:577-624). Each row becomes a child Document whose
        // init_valid_columns reads `get_table_columns` for a DocType-of-DocType child
        // (document.py:2726-2733), which fills `table_columns::tab{child}` in the shared cache.
        // RFrappe's meta keeps only fields and permissions; actions, links and states are read
        // for that effect only.
        let db = self.frappe.getattr("db")?;
        if !fields.is_empty() {
            db.call_method1("get_table_columns", ("DocField",))?;
        }
        if !perms.is_empty() {
            db.call_method1("get_table_columns", ("DocPerm",))?;
        }
        for (child, parentfield) in [
            ("DocType Action", "actions"),
            ("DocType Link", "links"),
            ("DocType State", "states"),
        ] {
            // A bare database (tools/proto-test) may lack these tables; a site always has them.
            if !db.call_method1("table_exists", (child,))?.is_truthy()? {
                continue;
            }
            let rows = self.sql(
                &format!(
                    "SELECT * FROM `tab{child}`\n\t\t\tWHERE `parent`= %s\n\t\t\t\tAND `parenttype`= %s\n\t\t\t\tAND `parentfield`= %s\n\t\t\tORDER BY `idx` ASC "
                ),
                vec![self.s(doctype), self.s("DocType"), self.s(parentfield)],
            )?;
            if rows.len()? > 0 {
                db.call_method1("get_table_columns", (child,))?;
            }
        }
        // Meta.process (frappe:frappe/model/meta.py:162-178): add_custom_fields (408-424), and for
        // the DocTypes that are not special, sort_fields (547-626). Property Setters are not built.
        let special = frappe_core::meta::SPECIAL_DOCTYPES.contains(&doctype);
        let mut fields = fields;
        if !special || doctype == "DocPerm" {
            let custom: Vec<_> = self
                .sql_dicts(
                    "select * from `tabCustom Field` where `dt`=%s order by `idx`",
                    vec![self.s(doctype)],
                )?
                .iter()
                .map(|d| {
                    let mut row = dict_to_json(d);
                    row.insert("is_custom_field".into(), serde_json::Value::from(1));
                    row
                })
                .collect();
            fields.extend(custom);
        }
        if !special {
            let order = row
                .get("field_order")
                .and_then(|v| v.as_str())
                .map(String::from);
            fields = frappe_core::meta::sort_fields(fields, order.as_deref());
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
        if !special {
            if let Some(custom) = self.custom_permissions(doctype, &row)? {
                perms = custom;
            }
            self.custom_links_and_actions(doctype)?;
        }
        self.meta_cache_effects(doctype, special, &row)?;
        let meta = DocMeta::from_rows(&row, &fields, &perms);
        let loaded = Arc::new(Loaded {
            meta,
            fields,
            perms,
        });
        lock(&META).insert(key, loaded.clone());
        Ok(loaded)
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
            out.push(dict_to_json(r?.cast::<PyDict>()?));
        }
        Ok((!out.is_empty()).then_some(out))
    }

    /// `add_custom_links_and_actions` (frappe:frappe/model/meta.py:468-493): the custom rows of
    /// DocType Link, Action and State, read with `frappe.get_all(..., ignore_ddl=True)`. RFrappe's
    /// meta does not carry them: when there is any, the load raises NotImplementedError.
    fn custom_links_and_actions(&self, doctype: &str) -> PyResult<()> {
        let db = self.frappe.getattr("db")?;
        for child in ["DocType Link", "DocType Action", "DocType State"] {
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
            if rows.is_truthy()? {
                return Err(self.not_built(
                    &format!("custom {child} rows on a DocType's meta (meta.py:468-493)"),
                    doctype,
                ));
            }
        }
        Ok(())
    }

    /// What stock's `Meta.process` leaves in the shared caches, so the next reader on either side
    /// finds the same entries: `frappe.db.table_exists` fills `db_tables` (add_custom_fields,
    /// apply_property_setters, _valid_columns: frappe:frappe/model/meta.py:409, 427, 260) and
    /// `check_if_large_table` fills `estimate_count::tab{doctype}` for a DocType that is not a
    /// child table and has a table (meta.py:495-504). A special DocType reads only Custom Field's
    /// table, and only for DocPerm (meta.py:163-168). Stock's further `is_large_table` test (a
    /// recent `creation` on more than LARGE_TABLE_SIZE_THRESHOLD estimated rows, meta.py:504-512)
    /// is not built: past the threshold the load raises NotImplementedError.
    fn meta_cache_effects(
        &self,
        doctype: &str,
        special: bool,
        row: &serde_json::Map<String, serde_json::Value>,
    ) -> PyResult<()> {
        let db = self.frappe.getattr("db")?;
        if special {
            if doctype == "DocPerm" {
                db.call_method1("table_exists", ("Custom Field",))?;
            }
            return Ok(());
        }
        db.call_method1("table_exists", ("Custom Field",))?;
        if !json_flag(row, "istable") && db.call_method1("table_exists", (doctype,))?.is_truthy()? {
            // LARGE_TABLE_SIZE_THRESHOLD (meta.py:64).
            let count: i64 = db.call_method1("estimate_count", (doctype,))?.extract()?;
            if count > 100_000 {
                return Err(self.not_built("Meta.is_large_table (meta.py:504-512)", doctype));
            }
        }
        Ok(())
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
    ///
    /// The marker is a key of `frappe.local.request_cache` (a fresh `defaultdict(dict)` per
    /// `frappe.init`, frappe:frappe/__init__.py:211), so no attribute is added to `frappe.local`;
    /// `frappe.clear_cache` empties it, which only repeats the check.
    fn check_metadata_version(&self) -> PyResult<()> {
        const MARKER: &str = "rfrappe_metadata_version_checked";
        let request_cache = self.frappe.getattr("local")?.getattr_opt("request_cache")?;
        if let Some(rc) = &request_cache {
            if rc.cast::<PyDict>()?.contains(MARKER)? {
                return Ok(());
            }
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
        if let Some(rc) = request_cache {
            rc.set_item(MARKER, true)?;
        }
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

    /// `frappe.get_roles(user)` (frappe:frappe/permissions.py:548-582), built in
    /// `crate::permissions` over stock's `roles` hash.
    pub fn roles(&self, user: &str) -> PyResult<Vec<String>> {
        crate::permissions::get_roles(self, user)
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

/// Drop this process's metadata of one DocType on the current site, so the next lookup reads
/// the database (`get_meta(doctype, cached=False)`, frappe:frappe/model/meta.py:68-90).
pub(crate) fn forget_meta(py: Python<'_>, doctype: &str) -> PyResult<()> {
    let ctx = Ctx::new(py)?;
    let removed = lock(&META).remove(&(ctx.site.clone(), doctype.to_string()));
    drop(removed);
    Ok(())
}

/// Drop the cached metadata and hooks of every site (`frappe.clear_cache`).
pub(crate) fn clear_caches() {
    let dropped = (
        std::mem::take(&mut *lock(&META)),
        std::mem::take(&mut *lock(&HOOKS)),
    );
    drop(dropped);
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
    module.add_function(wrap_pyfunction!(controller_spec, module)?)?;
    module.add_function(wrap_pyfunction!(clear_cache, module)?)?;
    module.add_function(wrap_pyfunction!(clean_html, module)?)?;
    Ok(())
}
