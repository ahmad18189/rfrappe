//! The document lifecycle driven from Rust (decision 0002, M5; ARC-01, ARC-04, ARC-05).
//!
//! `run_action` walks `frappe_core::lifecycle::{INSERT, SAVE}` in stock's order. Every step stock
//! takes through `self` is looked up on the Python instance and called there, so a controller's
//! override runs; the Python `Document` keeps a method of each stock name whose default body is
//! `_core.kernel(name, self, ...)`, which lands in `kernel` below. Rust owns the order, the
//! docstatus state machine, naming, the permission decision, the validation kernels, hook
//! resolution, metadata and the SQL. No Rust lock is held while Python runs (ARC-04), and a hook's
//! exception passes through unchanged (ARC-05).
//!
//! Stock sources are cited per kernel, `frappe:frappe/model/document.py` unless named.

use crate::imports::Modules;
use crate::pyval::{json_to_py, to_val};
use crate::site::{self, Ctx};
use crate::{is_db_error, quote_identifier};
use frappe_core::hooks;
use frappe_core::lifecycle::{self, Action, Step, TransitionError};
use frappe_core::meta::{DocField, DocMeta, FLOAT_LIKE, OPTIONAL_FIELDS};
use frappe_core::naming::{self, NameError};
use frappe_core::predicates::{self, Check};
use frappe_core::validate::{self, Row};
use frappe_core::value::{bold, has_html_tags, Val};
use pyo3::exceptions::{PyAssertionError, PyAttributeError, PyException, PyNotImplementedError};
use pyo3::prelude::*;
use pyo3::types::{PyBool, PyDict, PyFloat, PyInt, PyList, PyString, PyTuple};
use serde_json::Value;
use std::collections::BTreeMap;

/// The Python `Document` as the kernels see it: its `__dict__` and its methods.
#[derive(Clone)]
pub(crate) struct Doc<'py>(pub Bound<'py, PyAny>);

pub(crate) fn none(py: Python<'_>) -> Bound<'_, PyAny> {
    py.None().into_bound(py)
}

pub(crate) fn pystr<'py>(py: Python<'py>, s: &str) -> Bound<'py, PyAny> {
    PyString::new(py, s).into_any()
}

pub(crate) fn pybool(py: Python<'_>, b: bool) -> Bound<'_, PyAny> {
    PyBool::new(py, b).to_owned().into_any()
}

pub(crate) fn pyint(py: Python<'_>, i: i64) -> Bound<'_, PyAny> {
    PyInt::new(py, i).into_any()
}

pub(crate) fn kwargs<'py>(
    py: Python<'py>,
    items: &[(&str, Bound<'py, PyAny>)],
) -> PyResult<Bound<'py, PyDict>> {
    let d = PyDict::new(py);
    for (k, v) in items {
        d.set_item(k, v)?;
    }
    Ok(d)
}

impl<'py> Doc<'py> {
    pub fn py(&self) -> Python<'py> {
        self.0.py()
    }

    pub fn dict(&self) -> PyResult<Bound<'py, PyDict>> {
        Ok(self.0.getattr("__dict__")?.cast_into::<PyDict>()?)
    }

    /// `self.get(key)`: the `__dict__` value or None. A lazy document's child table that has not
    /// been read yet is read first, as `LazyDocument.get` does (frappe:frappe/model/
    /// document.py:3902-3907).
    pub fn get(&self, key: &str) -> PyResult<Bound<'py, PyAny>> {
        if let Some(v) = self.dict()?.get_item(key)? {
            return Ok(v);
        }
        if crate::model::lazy_table(&self.0, key)? {
            return self.0.getattr(key);
        }
        Ok(none(self.py()))
    }

    pub fn val(&self, key: &str) -> PyResult<Val> {
        Ok(to_val(&self.get(key)?))
    }

    pub fn truthy(&self, key: &str) -> PyResult<bool> {
        self.get(key)?.is_truthy()
    }

    /// `self.<key> = value` for a plain attribute (it lands in `__dict__`).
    pub fn set(&self, key: &str, value: impl IntoPyObject<'py>) -> PyResult<()> {
        self.0.setattr(key, value)
    }

    /// `delattr(self, key)` when present.
    pub fn pop(&self, key: &str) -> PyResult<()> {
        let d = self.dict()?;
        if d.contains(key)? {
            d.del_item(key)?;
        }
        Ok(())
    }

    pub fn call0(&self, method: &str) -> PyResult<Bound<'py, PyAny>> {
        self.0.call_method0(method)
    }

    pub fn call1(
        &self,
        method: &str,
        args: impl pyo3::call::PyCallArgs<'py>,
    ) -> PyResult<Bound<'py, PyAny>> {
        self.0.call_method1(method, args)
    }

    pub fn call_kw(
        &self,
        method: &str,
        kw: &[(&str, Bound<'py, PyAny>)],
    ) -> PyResult<Bound<'py, PyAny>> {
        self.0
            .call_method(method, (), Some(&kwargs(self.py(), kw)?))
    }

    pub fn doctype(&self) -> PyResult<String> {
        self.0.getattr("doctype")?.extract()
    }

    pub fn name(&self) -> PyResult<Bound<'py, PyAny>> {
        self.get("name")
    }

    pub fn flags(&self) -> PyResult<Bound<'py, PyAny>> {
        self.0.getattr("flags")
    }

    pub fn flag(&self, name: &str) -> PyResult<bool> {
        self.flags()?.call_method1("get", (name,))?.is_truthy()
    }

    pub fn flag_value(&self, name: &str) -> PyResult<Bound<'py, PyAny>> {
        self.flags()?.call_method1("get", (name,))
    }

    pub fn set_flag(&self, name: &str, value: impl IntoPyObject<'py>) -> PyResult<()> {
        self.flags()?.set_item(name, value)
    }

    pub fn is_new(&self) -> PyResult<bool> {
        self.call0("is_new")?.is_truthy()
    }

    pub fn docstatus(&self) -> PyResult<i64> {
        self.0.getattr("docstatus")?.extract()
    }

    /// `self._action`, or None when not set yet.
    pub fn action(&self) -> PyResult<Option<String>> {
        match self.0.getattr_opt("_action")? {
            Some(a) if !a.is_none() => Ok(Some(a.extract()?)),
            _ => Ok(None),
        }
    }

    pub fn children(&self) -> PyResult<Vec<Doc<'py>>> {
        let mut out = Vec::new();
        for d in self.call0("get_all_children")?.try_iter()? {
            out.push(Doc(d?));
        }
        Ok(out)
    }

    pub fn rows(&self, fieldname: &str) -> PyResult<Vec<Doc<'py>>> {
        let value = self.get(fieldname)?;
        let mut out = Vec::new();
        if value.is_truthy()? {
            for d in value.try_iter()? {
                out.push(Doc(d?));
            }
        }
        Ok(out)
    }

    pub fn values(&self) -> PyResult<BTreeMap<String, Val>> {
        let mut out = BTreeMap::new();
        for (k, v) in self.dict()?.iter() {
            if let Ok(k) = k.extract::<String>() {
                out.insert(k, to_val(&v));
            }
        }
        Ok(out)
    }

    pub fn is_child_row(&self) -> PyResult<bool> {
        self.truthy("parentfield")
    }
}

/// Run `f` with the transaction-control depth raised (frappe:frappe/model/document.py:1970-1977),
/// lowering it again whatever `f` returns.
fn with_txn_control<'py, T>(ctx: &Ctx<'py>, f: impl FnOnce() -> PyResult<T>) -> PyResult<T> {
    ctx.db()?.get().raise_txn_control();
    let out = f();
    ctx.db()?.get().lower_txn_control();
    out
}

/// A step Rust takes through the instance (decision 0002): the method is looked up on the
/// document's class, so a controller's override runs.
fn note_step(ctx: &Ctx<'_>, op: &str, doc: &Doc<'_>, what: &str) {
    ctx.note(|| {
        let class = doc
            .0
            .get_type()
            .qualname()
            .map(|q| q.to_string())
            .unwrap_or_default();
        format!("[sequence] rust:doc::{op} -> py:{class}.{what}")
    });
}

fn doc_meta(ctx: &Ctx<'_>, doc: &Doc<'_>) -> PyResult<std::sync::Arc<site::Loaded>> {
    ctx.meta(&doc.doctype()?)
}

/// `frappe.utils.now()` through the Python layer (system time zone).
fn now<'py>(ctx: &Ctx<'py>) -> PyResult<Bound<'py, PyAny>> {
    ctx.py.module("frappe.utils")?.getattr("now")?.call0()
}

fn get_datetime<'py>(ctx: &Ctx<'py>, v: &Bound<'py, PyAny>) -> PyResult<Bound<'py, PyAny>> {
    ctx.py
        .module("frappe.utils")?
        .getattr("get_datetime")?
        .call1((v,))
}

/// The entry of every lifecycle operation: `insert`, `save` (`_save`).
#[pyfunction]
#[pyo3(signature = (action, doc, options=None))]
fn run_action<'py>(
    py: Python<'py>,
    action: &str,
    doc: Bound<'py, PyAny>,
    options: Option<Bound<'py, PyDict>>,
) -> PyResult<Bound<'py, PyAny>> {
    let ctx = Ctx::new(py)?;
    ctx.note(|| {
        format!(
            "[site] rust:site::Ctx::new site={} read from frappe.local; no Python callback \
             (stock binds the site in frappe.init, frappe:frappe/__init__.py:144-226, and has no \
             app hook for it)",
            ctx.site
        )
    });
    let doc = Doc(doc);
    let doctype = doc.doctype()?;
    ctx.note(|| {
        format!(
            "[meta] rust:site::Ctx::meta {doctype} from Rust's per-site cache; no Python callback \
             (stock: frappe.get_meta, frappe:frappe/model/meta.py:68-89, has no app hook)"
        )
    });
    let opt = |k: &str| -> PyResult<Option<Bound<'py, PyAny>>> {
        Ok(match &options {
            Some(o) => o.get_item(k)?.filter(|v| !v.is_none()),
            None => None,
        })
    };
    match action {
        "insert" => insert(&ctx, &doc, &opt),
        "save" => save(&ctx, &doc, &opt),
        other => Err(PyNotImplementedError::new_err(format!(
            "lifecycle action {other:?}"
        ))),
    }
}

type Opt<'a, 'py> = &'a dyn Fn(&str) -> PyResult<Option<Bound<'py, PyAny>>>;

/// `Document.insert` (frappe:frappe/model/document.py:677-766).
fn insert<'py>(ctx: &Ctx<'py>, doc: &Doc<'py>, opt: Opt<'_, 'py>) -> PyResult<Bound<'py, PyAny>> {
    let py = ctx.py;
    if doc.flag("in_print")? {
        return Ok(doc.0.clone());
    }
    doc.set_flag("notifications_executed", PyList::empty(py))?;
    for key in ["ignore_permissions", "ignore_links", "ignore_mandatory"] {
        if let Some(v) = opt(key)? {
            doc.set_flag(key, v)?;
        }
    }
    let ignore_if_duplicate = opt("ignore_if_duplicate")?.unwrap_or_else(|| pybool(py, false));
    let set_name = opt("set_name")?.unwrap_or_else(|| none(py));
    let set_child_names = opt("set_child_names")?.unwrap_or_else(|| pybool(py, true));
    let loaded = doc_meta(ctx, doc)?;
    let meta = &loaded.meta;
    let doctype = meta.name.clone();
    for step in lifecycle::INSERT {
        match *step {
            Step::Inline(what) => {
                ctx.note(|| format!("[sequence] rust:doc::insert {doctype}: {what} (in Rust)"));
                match what {
                    "set __islocal" => doc.dict()?.set_item("__islocal", true)?,
                    "children db_insert" => {
                        if !meta.is_virtual {
                            for d in doc.children()? {
                                d.call0("db_insert")?;
                            }
                        }
                    }
                    "amended_from" => {
                        if doc.truthy("amended_from")? {
                            validate_amended_from(ctx, doc, &doctype)?;
                            copy_attachments_from_amended_from(ctx, doc, &doctype)?;
                        }
                    }
                    "relink_mismatched_files" => relink_mismatched_files(ctx, doc, meta)?,
                    "clear __islocal and __unsaved" => {
                        doc.pop("__islocal")?;
                        doc.pop("__unsaved")?;
                    }
                    "follow_created_documents" => follow_created_documents(ctx, &doctype)?,
                    other => {
                        return Err(PyNotImplementedError::new_err(format!(
                            "insert step {other}"
                        )))
                    }
                }
            }
            Step::Flag(name, value) => doc.set_flag(name, value)?,
            Step::Event(event) => {
                note_step(ctx, "insert", doc, &format!("run_method({event})"));
                doc.call1("run_method", (event,))?;
            }
            Step::Method(method) => {
                note_step(ctx, "insert", doc, method);
                match method {
                    "check_permission" => doc.call1(method, ("create",))?,
                    "set_new_name" => doc.call_kw(
                        method,
                        &[
                            ("set_name", set_name.clone()),
                            ("set_child_names", set_child_names.clone()),
                        ],
                    )?,
                    // A Single's values go to tabSingles (:733-736).
                    "db_insert" if meta.issingle => {
                        let valid = doc.call0("get_valid_dict")?;
                        doc.call1("update_single", (valid,))?
                    }
                    "db_insert" => doc.call_kw(
                        method,
                        &[("ignore_if_duplicate", ignore_if_duplicate.clone())],
                    )?,
                    m => doc.call0(m)?,
                };
            }
        }
    }
    Ok(doc.0.clone())
}

/// `Document._save` (frappe:frappe/model/document.py:798-859).
fn save<'py>(ctx: &Ctx<'py>, doc: &Doc<'py>, opt: Opt<'_, 'py>) -> PyResult<Bound<'py, PyAny>> {
    let py = ctx.py;
    if doc.flag("in_print")? {
        return Ok(doc.0.clone());
    }
    doc.set_flag("notifications_executed", PyList::empty(py))?;
    if let Some(v) = opt("ignore_permissions")? {
        doc.set_flag("ignore_permissions", v)?;
    }
    let ignore_version = match opt("ignore_version")? {
        Some(v) => v,
        None => ctx.frappe.getattr("in_test")?,
    };
    doc.set_flag("ignore_version", ignore_version)?;
    if doc.truthy("__islocal")? || !doc.truthy("name")? {
        return doc.call0("insert");
    }
    let loaded = doc_meta(ctx, doc)?;
    let doctype = loaded.meta.name.clone();
    let issingle = loaded.meta.issingle;
    for step in lifecycle::SAVE {
        match *step {
            Step::Inline(what) => {
                ctx.note(|| format!("[sequence] rust:doc::save {doctype}: {what} (in Rust)"));
                // `_action` is read back from the instance after check_if_latest (decision 0002).
                let action = doc.action()?.unwrap_or_default();
                match what {
                    "validate unless cancel" => {
                        if action != "cancel" {
                            doc.call0("_validate")?;
                        } else {
                            doc.call0("set_workflow_state_on_cancel")?;
                        }
                    }
                    "validate_update_after_submit" => {
                        if action == "update_after_submit" {
                            doc.call0("validate_update_after_submit")?;
                        }
                    }
                    "clear __unsaved" => doc.pop("__unsaved")?,
                    other => {
                        return Err(PyNotImplementedError::new_err(format!("save step {other}")))
                    }
                }
            }
            Step::Flag(name, value) => doc.set_flag(name, value)?,
            Step::Event(event) => {
                doc.call1("run_method", (event,))?;
            }
            Step::Method(method) => {
                note_step(ctx, "save", doc, method);
                match method {
                    "check_permission" => doc.call1(method, ("write", "save"))?,
                    // A Single's values go to tabSingles (:846-849).
                    "db_update" if issingle => {
                        let valid = doc.call0("get_valid_dict")?;
                        doc.call1("update_single", (valid,))?
                    }
                    m => doc.call0(m)?,
                };
            }
        }
    }
    Ok(doc.0.clone())
}

fn relink_mismatched_files(ctx: &Ctx<'_>, doc: &Doc<'_>, meta: &DocMeta) -> PyResult<()> {
    // frappe:frappe/core/doctype/file/utils.py:443-475
    if !doc.truthy("__temporary_name")? {
        return Ok(());
    }
    for df in meta.attach_fields() {
        if doc.truthy(&df.fieldname)? {
            return Err(ctx.not_built("relinking files of Attach fields", &meta.name));
        }
    }
    for table in meta.table_fields(false) {
        let options = table.options.clone().unwrap_or_default();
        let child = ctx.meta(&options)?;
        if !child.meta.attach_fields().is_empty() && !doc.rows(&table.fieldname)?.is_empty() {
            return Err(ctx.not_built("relinking files of child Attach fields", &meta.name));
        }
    }
    Ok(())
}

fn follow_created_documents(ctx: &Ctx<'_>, doctype: &str) -> PyResult<()> {
    if ctx.flag_on("in_migrate")? || ctx.flag_on("in_install")? || ctx.flag_on("in_setup_wizard")? {
        return Ok(());
    }
    let user = ctx.user()?;
    let rows = ctx.sql(
        "select `follow_created_documents` from `tabUser` where `name`=%s",
        vec![ctx.s(&user)],
    )?;
    for row in rows.try_iter()? {
        if row?.get_item(0)?.is_truthy()? {
            return Err(ctx.not_built("follow_created_documents (Document Follow)", doctype));
        }
    }
    Ok(())
}

/// `Document.run_method` (frappe:frappe/model/document.py:1570-1592) with `Document.hook`
/// (:1945-1994): the controller method, then each `doc_events` handler with the
/// transaction-control depth raised, then notifications, webhooks, server scripts and
/// automations. Frappe's own handlers are rebuilt as checks (`frappe_core::predicates`).
#[pyfunction]
#[pyo3(signature = (doc, method, args, kw=None))]
fn run_method<'py>(
    py: Python<'py>,
    doc: Bound<'py, PyAny>,
    method: &str,
    args: Bound<'py, PyTuple>,
    kw: Option<Bound<'py, PyDict>>,
) -> PyResult<Bound<'py, PyAny>> {
    if method.starts_with('_') {
        return Err(PyException::new_err(
            "Run method is for hooks, avoid usage on internal methods",
        ));
    }
    let ctx = Ctx::new(py)?;
    let doc = Doc(doc);
    let doctype = doc.doctype()?;
    let kw = kw.unwrap_or_else(|| PyDict::new(py));

    // fn: the controller's method, when there is one.
    let method_object = doc.0.getattr_opt(method)?;
    let result = match &method_object {
        Some(m) if doc.dict()?.contains(method)? || m.is_callable() => {
            ctx.note(|| {
                format!("[sequence] rust:doc::run_method -> py:{doctype}.{method} (controller)")
            });
            m.call(&args, Some(&kw))?
        }
        _ => none(py),
    };
    add_to_return_value(&doc, &result)?;

    let accepts = py
        .module("frappe.model.document")?
        .getattr("_accepts_method_argument")?;
    for handler in ctx.doc_event_handlers(&doctype, method)? {
        if hooks::is_frappe_handler(&handler) {
            frappe_handler_check(&ctx, &doc, &doctype, method, &handler)?;
            ctx.note(|| {
                format!("[sequence] rust:doc::frappe_handler_check {handler} ({doctype}.{method}): its predicate does not hold, nothing to do")
            });
            continue;
        }
        ctx.note(|| {
            format!("[sequence] rust:doc::run_method -> py:{handler} ({doctype}.{method})")
        });
        let f = ctx.frappe.getattr("get_attr")?.call1((handler.as_str(),))?;
        let result = with_txn_control(&ctx, || {
            if args.is_empty() && !accepts.call1((&f,))?.is_truthy()? {
                f.call((&doc.0,), Some(&kw))
            } else {
                let mut all = vec![doc.0.clone(), pystr(py, method)];
                all.extend(args.iter());
                f.call(PyTuple::new(py, all)?, Some(&kw))
            }
        })?;
        add_to_return_value(&doc, &result)?;
    }
    let out = doc
        .dict()?
        .call_method1("pop", ("_return_value", none(py)))?;

    doc.call1("run_notifications", (method,))?;
    for (what, query) in predicates::run_method_extras(method) {
        if what.starts_with("Notification") {
            continue;
        }
        if ctx.any_row(&query, &doctype, method)? {
            return Err(ctx.not_built(what, &doctype));
        }
    }
    Ok(out)
}

/// `add_to_return_value` (frappe:frappe/model/document.py:1952-1962).
fn add_to_return_value(doc: &Doc<'_>, value: &Bound<'_, PyAny>) -> PyResult<()> {
    let d = doc.dict()?;
    if value.is_none() {
        let current = doc.get("_return_value")?;
        d.set_item("_return_value", current)?;
    } else if value.is_instance_of::<PyDict>() {
        if !doc.truthy("_return_value")? {
            d.set_item("_return_value", PyDict::new(doc.py()))?;
        }
        doc.get("_return_value")?.call_method1("update", (value,))?;
    } else {
        d.set_item("_return_value", value)?;
    }
    Ok(())
}

/// A Frappe `doc_events` handler, rebuilt as the check under which it does nothing.
fn frappe_handler_check(
    ctx: &Ctx<'_>,
    doc: &Doc<'_>,
    doctype: &str,
    method: &str,
    handler: &str,
) -> PyResult<()> {
    // clear_doctype_notifications (frappe:frappe/desk/notifications.py:165-176) over every
    // app's notification_config: rust:notifications.
    // process_workflow_actions (frappe:frappe/workflow/doctype/workflow_action/workflow_action.py:92-127):
    // rebuilt in batch 4b without the emails.
    if handler == "frappe.workflow.doctype.workflow_action.workflow_action.process_workflow_actions"
    {
        ctx.note(|| format!("[sequence] rust:doc::frappe_handler_check {handler} ({doctype}.{method}) -> rust:workflow::process_workflow_actions"));
        return crate::workflow::process_workflow_actions(ctx.py, &doc.0, method);
    }
    if handler == "frappe.desk.notifications.clear_doctype_notifications" {
        ctx.note(|| format!("[sequence] rust:doc::frappe_handler_check {handler} ({doctype}.{method}) -> rust:notifications::clear_doctype_notifications"));
        return crate::notifications::clear_doctype_notifications(ctx.py, doctype);
    }
    if handler == "frappe.core.doctype.permission_log.permission_log.make_perm_log" {
        ctx.note(|| format!("[sequence] rust:doc::frappe_handler_check {handler} ({doctype}.{method}) -> rust:permission_log::make_perm_log"));
        let event = crate::utils::s(ctx.py, method);
        return crate::permission_log::permission_log_make_perm_log(
            ctx.py,
            doc.0.clone(),
            Some(event),
        );
    }
    if handler == crate::attach::HANDLER {
        ctx.note(|| format!("[sequence] rust:doc::frappe_handler_check {handler} ({doctype}.{method}) -> rust:attach"));
        return crate::attach::attach_files_to_document(ctx, doc, doctype);
    }
    // The hooks of Contact, and ERPNext's for a new User (erpnext:erpnext/hooks.py:452).
    if crate::contact::event(&doc.0, handler)? {
        ctx.note(|| format!("[sequence] rust:doc::frappe_handler_check {handler} ({doctype}.{method}) -> rust:contact"));
        return Ok(());
    }
    // on_share_removed (frappe:frappe/flow/doctype/flow_session/flow_session.py:456-459) acts for a
    // chat's share alone; that part is not built and falls through to the refusal below.
    if handler == "frappe.flow.doctype.flow_session.flow_session.on_share_removed"
        && !doc.get("share_doctype")?.eq("Flow Session")?
    {
        return Ok(());
    }
    fn holds(
        ctx: &Ctx<'_>,
        doc: &Doc<'_>,
        doctype: &str,
        method: &str,
        check: &Check,
    ) -> PyResult<bool> {
        Ok(match check {
            Check::Rows(q) => ctx.any_row(q, doctype, method)?,
            // Built (rust:attach), run above before any check.
            Check::AttachFields => false,
            Check::ControllerAttr(attr) => doc.0.hasattr(*attr)?,
            // Built (rust:notifications), run above before any check.
            Check::NotificationConfig => false,
            Check::SqliteSearch => ctx.merged_hook("sqlite_search")?.is_some(),
            Check::UploadFirstWorkflow => ctx.meta(doctype)?.meta.enable_upload_first_workflow,
            Check::Events(events, inner) => {
                events.contains(&method) && holds(ctx, doc, doctype, method, inner)?
            }
            Check::NotBuilt => true,
        })
    }
    if holds(
        ctx,
        doc,
        doctype,
        method,
        &predicates::frappe_handler(handler),
    )? {
        return Err(ctx.not_built(
            &format!("Frappe's doc_events handler {handler} ({method})"),
            doctype,
        ));
    }
    Ok(())
}

fn arg<'py>(
    args: &Bound<'py, PyTuple>,
    kw: &Option<Bound<'py, PyDict>>,
    i: usize,
    key: &str,
) -> PyResult<Option<Bound<'py, PyAny>>> {
    if let Some(kw) = kw {
        if let Some(v) = kw.get_item(key)? {
            return Ok(Some(v));
        }
    }
    if i < args.len() {
        return Ok(Some(args.get_item(i)?));
    }
    Ok(None)
}

fn arg_true(
    args: &Bound<'_, PyTuple>,
    kw: &Option<Bound<'_, PyDict>>,
    i: usize,
    key: &str,
) -> PyResult<bool> {
    match arg(args, kw, i, key)? {
        Some(v) => v.is_truthy(),
        None => Ok(false),
    }
}

/// The default body of each stock-named `Document` method.
#[pyfunction]
#[pyo3(signature = (name, doc, *args, **kw))]
fn kernel<'py>(
    py: Python<'py>,
    name: &str,
    doc: Bound<'py, PyAny>,
    args: Bound<'py, PyTuple>,
    kw: Option<Bound<'py, PyDict>>,
) -> PyResult<Bound<'py, PyAny>> {
    let ctx = Ctx::new(py)?;
    let doc = Doc(doc);
    let a = |i: usize, key: &str| arg(&args, &kw, i, key);
    let unit = |r: PyResult<()>| r.map(|()| none(py));
    match name {
        "load_from_db" => unit(load_from_db(&ctx, &doc)),
        "load_children_from_db" => unit(load_children_from_db(&ctx, &doc)),
        "_load_child_table_from_db" => {
            let need = |i: usize, key: &str| -> PyResult<String> {
                a(i, key)?
                    .ok_or_else(|| {
                        pyo3::exceptions::PyTypeError::new_err(format!("missing argument {key}"))
                    })?
                    .extract()
            };
            let fieldname = need(0, "fieldname")?;
            let child = need(1, "child_doctype")?;
            crate::model::load_child_table(&ctx, &doc, &fieldname, &child)
        }
        "init_valid_columns" => unit(init_valid_columns(&ctx, &doc)),
        "get_valid_dict" => get_valid_dict(
            &ctx,
            &doc,
            a(0, "sanitize")?
                .map(|v| v.is_truthy())
                .transpose()?
                .unwrap_or(true),
            arg_true(&args, &kw, 1, "convert_dates_to_str")?,
            arg_true(&args, &kw, 2, "ignore_nulls")?,
            arg_true(&args, &kw, 3, "ignore_virtual")?,
        ),
        "as_dict" => as_dict(&ctx, &doc, &args, &kw),
        "_fix_numeric_types" => unit(fix_numeric_types(&ctx, &doc)),
        "check_permission" => {
            let ptype = a(0, "permtype")?.unwrap_or_else(|| pystr(py, "read"));
            if !doc.call1("has_permission", (&ptype,))?.is_truthy()? {
                doc.call1("_handle_permission_failure", (&ptype,))?;
            }
            Ok(none(py))
        }
        "has_permission" => {
            if doc.flag("ignore_permissions")? {
                return Ok(pybool(py, true));
            }
            let ptype: String = a(0, "permtype")?
                .map(|p| p.extract())
                .transpose()?
                .unwrap_or_else(|| "read".into());
            let user: Option<String> = a(99, "user")?.and_then(|u| u.extract().ok());
            let debug = arg_true(&args, &kw, 99, "debug")?;
            let doctype = doc.doctype()?;
            let ok = site::has_permission(
                &ctx,
                &doctype,
                &ptype,
                Some(&doc.0),
                user.as_deref(),
                debug,
                false,
                true,
            )?;
            Ok(pybool(py, ok))
        }
        "_handle_permission_failure" => {
            let ptype: String = a(0, "perm_type")?
                .map(|p| p.extract())
                .transpose()?
                .unwrap_or_default();
            let meta = doc_meta(&ctx, &doc)?;
            let doctype = if meta.meta.istable && doc.truthy("parenttype")? {
                doc.get("parenttype")?.extract()?
            } else {
                doc.doctype()?
            };
            site::check_doctype_permission(&ctx, &doctype, &ptype)?;
            doc.call1("raise_no_permission_to", (ptype,))?;
            Ok(none(py))
        }
        "raise_no_permission_to" => {
            let ptype: String = a(0, "perm_type")?
                .map(|p| p.extract())
                .transpose()?
                .unwrap_or_default();
            let meta = doc_meta(&ctx, &doc)?;
            let (doctype, name) = if meta.meta.istable && doc.truthy("parenttype")? {
                (
                    doc.get("parenttype")?.str()?.to_string(),
                    doc.get("parent")?,
                )
            } else {
                (doc.doctype()?, doc.name()?)
            };
            let name = if name.is_truthy()? {
                name.str()?.to_string()
            } else {
                String::new()
            };
            ctx.frappe.getattr("local")?.getattr("flags")?.set_item(
                "error_message",
                format!(
                    "You need the '{ptype}' permission on {} {name} to perform this action.",
                    bold(&doctype)
                ),
            )?;
            Err(ctx.exc("PermissionError", ()))
        }
        "_set_defaults" => unit(set_defaults(&ctx, &doc)),
        "set_user_and_timestamp" => unit(set_user_and_timestamp(&ctx, &doc)),
        "set_docstatus" => {
            let ds = doc.0.getattr("docstatus")?;
            for d in doc.children()? {
                d.call1("set", ("docstatus", &ds))?;
            }
            Ok(none(py))
        }
        "load_doc_before_save" => unit(load_doc_before_save(
            &ctx,
            &doc,
            arg_true(&args, &kw, 99, "raise_exception")?,
        )),
        "check_if_latest" => unit(check_if_latest(&ctx, &doc)),
        "check_docstatus_transition" => {
            let to: i64 = a(0, "to_docstatus")?
                .map(|v| v.extract())
                .transpose()?
                .unwrap_or(0);
            unit(check_docstatus_transition(&ctx, &doc, to))
        }
        "_check_transition_permission" => {
            let ptype: String = a(0, "permtype")?
                .map(|p| p.extract())
                .transpose()?
                .unwrap_or_default();
            doc.call1("check_permission", (ptype.as_str(),))?;
            let before = doc.call0("get_doc_before_save")?;
            if before.is_truthy()? && !doc.flag("ignore_permissions")? {
                let doctype = doc.doctype()?;
                site::frappe_has_permission(
                    &ctx,
                    &doctype,
                    &ptype,
                    Some(&before),
                    None,
                    true,
                    false,
                    false,
                )?;
            }
            Ok(none(py))
        }
        "set_parent_in_children" => {
            let name = doc.name()?;
            let doctype = doc.doctype()?;
            for d in doc.children()? {
                d.set("parent", &name)?;
                d.set("parenttype", doctype.as_str())?;
            }
            Ok(none(py))
        }
        "set_name_in_children" => {
            for d in doc.children()? {
                if !d.truthy("name")? {
                    set_new_name(&ctx, &d)?;
                }
            }
            Ok(none(py))
        }
        "set_new_name" => unit(set_new_name_method(
            &ctx,
            &doc,
            arg_true(&args, &kw, 0, "force")?,
            a(1, "set_name")?,
            a(2, "set_child_names")?,
        )),
        "validate_higher_perm_levels" => {
            unit(crate::fieldlevel::validate_higher_perm_levels(&doc.0))
        }
        "_validate_links" => unit(validate_links(&ctx, &doc)),
        "get_invalid_links" => {
            get_invalid_links(&ctx, &doc, arg_true(&args, &kw, 0, "is_submittable")?)
        }
        "run_before_save_methods" => unit(run_before_save_methods(&ctx, &doc)),
        "set_title_field" => unit(set_title_field(&ctx, &doc)),
        "reset_seen" => {
            let meta = doc_meta(&ctx, &doc)?;
            // frappe:frappe/model/document.py:1813-1822.
            if meta.meta.track_seen && !meta.meta.issingle && !doc.is_new()? {
                let seen = py
                    .module("json")?
                    .call_method1("dumps", (PyList::new(py, [ctx.user()?])?,))?;
                ctx.frappe.getattr("db")?.call_method(
                    "set_value",
                    (doc.doctype()?, doc.name()?, "_seen", seen),
                    Some(&crate::utils::kw(
                        py,
                        &[(
                            "update_modified",
                            PyBool::new(py, false).to_owned().into_any(),
                        )],
                    )?),
                )?;
            }
            Ok(none(py))
        }
        "_validate" => unit(validate(&ctx, &doc)),
        "_validate_mandatory" => unit(validate_mandatory(&ctx, &doc)),
        "_get_missing_mandatory_fields" => {
            let meta = doc_meta(&ctx, &doc)?;
            let values = doc.values()?;
            let idx = values.get("idx").cloned().unwrap_or(Val::Null);
            let row = Row {
                doctype: &meta.meta.name,
                is_child_row: doc.is_child_row()?,
                idx: &idx,
            };
            let say = Say::new(py);
            let missing =
                validate::missing_mandatory(&meta.meta, &values, row, &|t, c| say.text(t, c));
            say.done()?;
            let list = PyList::empty(py);
            for (f, m) in missing {
                list.append((f, m))?;
            }
            Ok(list.into_any())
        }
        "_validate_data_fields" => unit(validate_data_fields(&ctx, &doc)),
        "_validate_selects" => unit(validate_selects(&ctx, &doc)),
        "_validate_non_negative" => {
            let meta = doc_meta(&ctx, &doc)?;
            let values = doc.values()?;
            let idx = values.get("idx").cloned().unwrap_or(Val::Null);
            let row = Row {
                doctype: &meta.meta.name,
                is_child_row: doc.is_child_row()?,
                idx: &idx,
            };
            let say = Say::new(py);
            let message = validate::non_negative(&meta.meta, &values, row, &|t, c| say.text(t, c));
            say.done()?;
            match message {
                Some(msg) => Err(ctx.throw_titled(
                    &msg,
                    "NonNegativeError",
                    &fill(py, "Negative Value", &[])?,
                )),
                None => Ok(none(py)),
            }
        }
        "_fix_rating_value" => {
            let meta = doc_meta(&ctx, &doc)?;
            for df in meta.meta.fields_of_type("Rating") {
                let v = doc.val(&df.fieldname)?.flt();
                doc.call1(
                    "set",
                    (df.fieldname.as_str(), PyFloat::new(py, v.clamp(0.0, 1.0))),
                )?;
            }
            Ok(none(py))
        }
        "_validate_code_fields" => {
            let meta = doc_meta(&ctx, &doc)?;
            for df in meta.meta.fields_of_type("Code") {
                if matches!(df.options.as_deref(), Some("Python" | "PythonExpression"))
                    && doc.truthy(&df.fieldname)?
                {
                    return Err(ctx.not_built("validating Python code fields", &meta.meta.name));
                }
            }
            Ok(none(py))
        }
        "_sync_autoname_field" => unit(sync_autoname_field(&ctx, &doc)),
        "_extract_images_from_text_editor" => {
            let meta = doc_meta(&ctx, &doc)?;
            if meta.meta.name != "DocType" {
                for df in meta.meta.fields_of_type("Text Editor") {
                    if doc.val(&df.fieldname)?.cstr().contains("data:") {
                        return Err(ctx.not_built(
                            "extracting data-URL images from Text Editor fields",
                            &meta.meta.name,
                        ));
                    }
                }
            }
            Ok(none(py))
        }
        "_sanitize_content" => unit(sanitize_content(&ctx, &doc, a(0, "action")?)),
        "_save_passwords" => unit(save_passwords(&ctx, &doc)),
        "validate_workflow" | "set_workflow_state_on_cancel" => {
            if name == "validate_workflow" && ctx.flag("in_install")?.eq("frappe")? {
                return Ok(none(py));
            }
            // document.py:1137-1153, rebuilt in batch 4b (rust:workflow).
            if name == "validate_workflow" {
                crate::workflow::document_validate_workflow(py, &doc.0)?;
            } else {
                crate::workflow::document_set_workflow_state_on_cancel(py, &doc.0)?;
            }
            Ok(none(py))
        }
        "_validate_length" => unit(validate_length(&ctx, &doc)),
        "validate_set_only_once" => unit(validate_set_only_once(&ctx, &doc)),
        "validate_update_after_submit" => {
            if doc.flag("ignore_validate_update_after_submit")? {
                return Ok(none(py));
            }
            doc.call0("_validate_update_after_submit")?;
            let meta = doc_meta(&ctx, &doc)?;
            for d in doc.children()? {
                let parentfield: String = d.get("parentfield")?.extract().unwrap_or_default();
                let allow = meta
                    .meta
                    .field(&parentfield)
                    .is_some_and(|f| f.allow_on_submit);
                if d.is_new()? && allow {
                    continue;
                }
                d.call0("_validate_update_after_submit")?;
            }
            Ok(none(py))
        }
        "_validate_update_after_submit" => unit(validate_update_after_submit(&ctx, &doc)),
        "db_insert" => unit(db_insert(
            &ctx,
            &doc,
            arg_true(&args, &kw, 0, "ignore_if_duplicate")?,
        )),
        "db_update" => unit(db_update(&ctx, &doc)),
        "update_single" => {
            let d = a(0, "d")?.ok_or_else(|| {
                pyo3::exceptions::PyTypeError::new_err("update_single() missing argument d")
            })?;
            unit(update_single(&ctx, &doc, &d))
        }
        "update_children" => {
            let meta = doc_meta(&ctx, &doc)?;
            if meta.meta.is_virtual {
                return Ok(none(py));
            }
            for (i, df) in meta.meta.fields.iter().enumerate() {
                if df.is_table() && !df.is_virtual {
                    let row = json_to_py(py, &Value::Object(meta.fields[i].clone()))?;
                    doc.call1("update_child_table", (df.fieldname.as_str(), row))?;
                }
            }
            Ok(none(py))
        }
        "update_child_table" => {
            let fieldname: String = a(0, "fieldname")?
                .map(|f| f.extract())
                .transpose()?
                .unwrap_or_default();
            unit(update_child_table(&ctx, &doc, &fieldname))
        }
        "reset_computed_child_tables" => {
            let meta = doc_meta(&ctx, &doc)?;
            for df in meta.meta.table_fields(true) {
                if df.is_virtual {
                    doc.pop(&df.fieldname)?;
                }
            }
            Ok(none(py))
        }
        "run_post_save_methods" => unit(run_post_save_methods(&ctx, &doc)),
        "clear_cache" => {
            // Document.clear_cache (frappe:frappe/model/document.py:1810-1811) ->
            // clear_document_cache (:4062-4080): stock's document_cache key in the shared Redis,
            // now and after commit or rollback, so a stock worker on this site does not serve
            // the old document (decision 0005). RFrappe has no value cache to pop.
            let name: Option<String> = doc.get("name")?.extract()?;
            crate::cache::clear_document_cache(py, &doc.doctype()?, name)?;
            Ok(none(py))
        }
        "notify_update" => unit(notify_update(&ctx, &doc)),
        "save_version" => unit(save_version(&ctx, &doc)),
        "run_notifications" => {
            let method: String = a(0, "method")?
                .map(|m| m.extract())
                .transpose()?
                .unwrap_or_default();
            // document.py:1596-1625: the enabled Notifications of the DocType, from stock's
            // shared `notifications::{doctype}` key (decision 0005, amendment of batch 4b), read
            // with `frappe.get_all` on a miss. Evaluating one (evaluate_alert) is not built.
            let flags = ctx.frappe.getattr("flags")?;
            if method == "onload"
                || (flags.getattr("in_import")?.is_truthy()?
                    && flags.getattr("mute_emails")?.is_truthy()?)
                || flags.getattr("in_patch")?.is_truthy()?
                || flags.getattr("in_install")?.is_truthy()?
            {
                return Ok(none(py));
            }
            if doc.flag_value("notifications_executed")?.is_none() {
                doc.0
                    .getattr("flags")?
                    .setattr("notifications_executed", PyList::empty(py))?;
            }
            let doctype = doc.doctype()?;
            let key = frappe_core::model::notifications_key(&doctype);
            let notifications = match crate::cache::get_shared(py, &key)? {
                Some(v) => v,
                None => {
                    let filters = PyDict::new(py);
                    filters.set_item("enabled", 1)?;
                    filters.set_item("document_type", &doctype)?;
                    let kwargs = PyDict::new(py);
                    kwargs.set_item("fields", PyList::new(py, ["name", "event", "method"])?)?;
                    kwargs.set_item("filters", filters)?;
                    let v = ctx
                        .frappe
                        .getattr("get_all")?
                        .call(("Notification",), Some(&kwargs))?;
                    crate::cache::set_shared(py, &key, &v)?;
                    v
                }
            };
            if notifications.is_truthy()? {
                return Err(ctx.not_built("Notification (run_notifications)", &doctype));
            }
            Ok(none(py))
        }
        "check_no_back_links_exist" => {
            if !doc.flag("ignore_links")? {
                crate::links::check_if_doc_is_linked(&ctx, &doc, "Cancel")?;
                crate::links::check_if_doc_is_dynamically_linked(&ctx, &doc, "Cancel")?;
            }
            Ok(none(py))
        }
        "check_if_locked" => unit(check_if_locked(&ctx, &doc)),
        "_restore_masked_fields_from_db" => {
            unit(crate::fieldlevel::restore_masked_fields_from_db(&doc.0))
        }
        "_submit" | "_cancel" => {
            let ds = if name == "_submit" { 1 } else { 2 };
            let cls = py.module("frappe.model.docstatus")?.getattr("DocStatus")?;
            doc.set("docstatus", cls.call1((ds,))?)?;
            doc.call0("save")
        }
        other => Err(PyNotImplementedError::new_err(format!(
            "Document.{other} kernel"
        ))),
    }
}

/// `load_from_db` (:491-548).
fn load_from_db(ctx: &Ctx<'_>, doc: &Doc<'_>) -> PyResult<()> {
    let py = ctx.py;
    let doctype = doc.doctype()?;
    if doctype == "DocType" {
        return Err(ctx.not_built("DocType documents", &doctype));
    }
    doc.set_flag("ignore_children", true)?;
    let meta = doc_meta(ctx, doc)?;
    if meta.meta.issingle {
        // frappe.db.get_singles_dict, or a new document's defaults (:499-507).
        let db = crate::current_db(py)?.into_any();
        let mut single = db.call_method(
            "get_singles_dict",
            (doctype.as_str(),),
            Some(&kwargs(
                py,
                &[("for_update", pybool(py, doc.flag("for_update")?))],
            )?),
        )?;
        if !single.is_truthy()? {
            single = ctx.frappe.getattr("new_doc")?.call(
                (doctype.as_str(),),
                Some(&kwargs(py, &[("as_dict", pybool(py, true))])?),
            )?;
            single.set_item("name", doctype.as_str())?;
            single.del_item("__islocal")?;
        }
        doc.call1("init_from_dict", (single,))?;
        doc.call0("init_valid_columns")?;
        doc.call0("_fix_numeric_types")?;
    } else {
        let name = doc.name()?;
        let row = if name.is_instance_of::<PyString>() || name.is_instance_of::<PyInt>() {
            let for_update = if doc.flag("for_update")? {
                "FOR UPDATE"
            } else {
                ""
            };
            let table = quote_identifier(&format!("tab{doctype}"))?;
            ctx.sql_dicts(
                &format!("SELECT * FROM {table} WHERE `name` = %s {for_update}"),
                vec![name.clone()],
            )?
            .into_iter()
            .next()
            .map(|r| r.into_any())
        } else {
            // Filters: frappe.db.get_value through the query engine (:519-526).
            let db = crate::current_db(py)?.into_any();
            let v = db.call_method(
                "get_value",
                (),
                Some(&kwargs(
                    py,
                    &[
                        ("doctype", pystr(py, &doctype)),
                        ("filters", name.clone()),
                        ("fieldname", pystr(py, "*")),
                        ("for_update", pybool(py, doc.flag("for_update")?)),
                        ("as_dict", pybool(py, true)),
                    ],
                )?),
            )?;
            v.is_truthy()?.then_some(v)
        };
        let Some(row) = row else {
            let exc = ctx.exc_class("DoesNotExistError")?.call(
                (),
                Some(&kwargs(ctx.py, &[("doctype", pystr(ctx.py, &doctype))])?),
            )?;
            let t = |m: &str| crate::utils::tr_s(py, m);
            let msg = pystr(py, &t("{0} {1} not found")?)
                .call_method1("format", (t(&doctype)?, &name))?;
            return Err(match ctx.frappe.getattr("throw")?.call1((msg, exc)) {
                Ok(_) => PyAssertionError::new_err("unreachable"),
                Err(e) => e,
            });
        };
        doc.call1("init_from_dict", (row,))?;
    }
    doc.flags()?
        .call_method1("pop", ("ignore_children", none(ctx.py)))?;
    doc.call0("load_children_from_db")?;
    if doc.0.hasattr("__setup__")? {
        doc.call0("__setup__")?;
    }
    Ok(())
}

/// `load_children_from_db` (:577-602); each table through the instance's
/// `_load_child_table_from_db`, as stock calls it.
fn load_children_from_db(ctx: &Ctx<'_>, doc: &Doc<'_>) -> PyResult<()> {
    let meta = doc_meta(ctx, doc)?;
    for df in meta.meta.table_fields(true) {
        let child = df.options.clone().unwrap_or_default();
        // is_virtual_doctype (frappe:frappe/model/utils/__init__.py:141-149): the meta, except
        // while installing or migrating.
        let virtual_child = if ctx.flag_on("in_install")? || ctx.flag_on("in_migrate")? {
            ctx.target_flags(&child)?.is_some_and(|f| f.2)
        } else {
            ctx.meta(&child)?.meta.is_virtual
        };
        if virtual_child {
            doc.pop(&df.fieldname)?;
            continue;
        }
        let mut children = doc.call1(
            "_load_child_table_from_db",
            (df.fieldname.as_str(), child.as_str()),
        )?;
        if children.is_none() {
            children = PyList::empty(ctx.py).into_any();
        }
        doc.call1("set", (df.fieldname.as_str(), children))?;
    }
    Ok(())
}

/// `init_valid_columns` (:2713-2724).
fn init_valid_columns(ctx: &Ctx<'_>, doc: &Doc<'_>) -> PyResult<()> {
    let d = doc.dict()?;
    if d.get_item("docstatus")?.is_none_or(|v| v.is_none()) {
        let cls = ctx
            .py
            .module("frappe.model.docstatus")?
            .getattr("DocStatus")?;
        d.set_item("docstatus", cls.call1((0,))?)?;
    }
    if d.get_item("idx")?.is_none_or(|v| v.is_none()) {
        d.set_item("idx", 0)?;
    }
    let meta = doc_meta(ctx, doc)?;
    // without the virtual fields, whose cached property a value here would hide
    for key in meta.meta.valid_columns() {
        if !d.contains(&key)? {
            d.set_item(&key, none(ctx.py))?;
        }
    }
    Ok(())
}

/// The value of a virtual field in `get_valid_dict` (:2638-2647): the controller's property of that name,
/// else the expression in the field's options, else what the document holds.
fn virtual_value<'py>(
    ctx: &Ctx<'py>,
    doc: &Doc<'py>,
    fieldname: &str,
    options: Option<&str>,
    held: Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyAny>> {
    let py = ctx.py;
    // is_a_property (frappe:frappe/utils/__init__.py:59, 810-812)
    let property = PyTuple::new(
        py,
        [
            py.module("builtins")?.getattr("property")?,
            py.module("functools")?.getattr("cached_property")?,
        ],
    )?;
    if let Some(on_class) = doc.0.get_type().getattr_opt(fieldname)? {
        if on_class.is_truthy()? && on_class.is_instance(&property)? {
            return doc.0.getattr(fieldname);
        }
    }
    let Some(options) = options.filter(|o| !o.is_empty()) else {
        return Ok(held);
    };
    doc.call1("_evaluate_virtual_field_options", (options,))
}

/// `get_valid_dict` (:2611-2696).
fn get_valid_dict<'py>(
    ctx: &Ctx<'py>,
    doc: &Doc<'py>,
    sanitize: bool,
    convert_dates_to_str: bool,
    ignore_nulls: bool,
    ignore_virtual: bool,
) -> PyResult<Bound<'py, PyAny>> {
    let py = ctx.py;
    let out = ctx.frappe.getattr("_dict")?.call0()?;
    let fields = doc.dict()?;
    let meta = doc_meta(ctx, doc)?;
    let masked = doc.flag_value("masked_fieldnames")?;
    let datetime = py.module("datetime")?;
    let dt_types = PyTuple::new(
        py,
        [
            datetime.getattr("datetime")?,
            datetime.getattr("date")?,
            datetime.getattr("time")?,
            datetime.getattr("timedelta")?,
        ],
    )?;
    for fieldname in meta.meta.valid_fields() {
        let mut value = fields.get_item(&fieldname)?.unwrap_or_else(|| none(py));
        if value.is_truthy()? && masked.is_truthy()? && masked.contains(&fieldname)? {
            out.set_item(&fieldname, value)?;
            continue;
        }
        if !sanitize && value.is_none() {
            out.set_item(&fieldname, none(py))?;
            continue;
        }
        let df = meta.meta.field(&fieldname);
        let is_virtual = df.is_some_and(|d| d.is_virtual);
        if let Some(df) = df {
            if df.is_virtual {
                if ignore_virtual
                    || !doc
                        .0
                        .getattr("permitted_fieldnames")?
                        .contains(&fieldname)?
                {
                    continue;
                }
                value = virtual_value(ctx, doc, &fieldname, df.options.as_deref(), value)?;
            }
            let ft = df.fieldtype.as_str();
            if value.is_instance_of::<PyList>() && !df.is_table() {
                return Err(ctx.throw(
                    &fill(
                        py,
                        "Value for {0} cannot be a list",
                        &[&label_in(py, df.label(), &meta.meta.name)?],
                    )?,
                    "ValidationError",
                ));
            }
            if ft == "Check" {
                value = pyint(py, (to_val(&value).cint() != 0) as i64);
            } else if ft == "Int" && !value.is_instance_of::<PyInt>() {
                value = pyint(py, to_val(&value).cint());
            } else if ft == "JSON" && value.is_instance_of::<PyDict>() {
                let kw = kwargs(
                    py,
                    &[("separators", PyTuple::new(py, [",", ":"])?.into_any())],
                )?;
                value = py
                    .module("json")?
                    .getattr("dumps")?
                    .call((&value,), Some(&kw))?;
            } else if FLOAT_LIKE.contains(&ft) && !value.is_instance_of::<PyFloat>() {
                value = PyFloat::new(py, to_val(&value).flt()).into_any();
            } else if ft == "Read Only" && !value.is_none() && !value.is_instance_of::<PyString>() {
                value = pystr(py, &to_val(&value).cstr());
            } else if (matches!(ft, "Datetime" | "Date" | "Time") && value.eq("")?)
                || (df.unique && to_val(&value).cstr().trim().is_empty())
            {
                value = none(py);
            }
        }
        if convert_dates_to_str && value.is_instance(&dt_types)? {
            value = value.str()?.into_any();
        }
        if ignore_nulls && !is_virtual && value.is_none() {
            continue;
        }
        if value.is_none() && df.is_some_and(|d| d.not_nullable) {
            let df = df.unwrap_or_else(|| unreachable!());
            match &df.default {
                Some(default) => value = pystr(py, default),
                None => {
                    return Err(ctx.not_built(
                        "not-null defaults of fields without a default",
                        &meta.meta.name,
                    ))
                }
            }
        }
        out.set_item(&fieldname, value)?;
    }
    Ok(out)
}

/// `as_dict` (:2761-2812).
fn as_dict<'py>(
    ctx: &Ctx<'py>,
    doc: &Doc<'py>,
    args: &Bound<'py, PyTuple>,
    kw: &Option<Bound<'py, PyDict>>,
) -> PyResult<Bound<'py, PyAny>> {
    let py = ctx.py;
    let no_nulls = arg_true(args, kw, 0, "no_nulls")?;
    let no_default_fields = arg_true(args, kw, 1, "no_default_fields")?;
    let convert_dates_to_str = arg_true(args, kw, 2, "convert_dates_to_str")?;
    let no_child_table_fields = arg_true(args, kw, 3, "no_child_table_fields")?;
    let no_private_properties = arg_true(args, kw, 4, "no_private_properties")?;
    let ignore_computed = arg_true(args, kw, 99, "ignore_computed_child_tables")?;
    let out = doc.call_kw(
        "get_valid_dict",
        &[
            ("convert_dates_to_str", pybool(py, convert_dates_to_str)),
            ("ignore_nulls", pybool(py, no_nulls)),
        ],
    )?;
    out.set_item("doctype", doc.doctype()?)?;
    let tables = doc.0.getattr(if ignore_computed {
        "_non_computed_table_fieldnames"
    } else {
        "_table_fieldnames"
    })?;
    for fieldname in tables.try_iter()? {
        let fieldname = fieldname?;
        let children = doc
            .0
            .getattr_opt(fieldname.str()?.to_str()?)?
            .filter(|c| c.is_truthy().unwrap_or(false));
        let list = PyList::empty(py);
        if let Some(children) = children {
            for d in children.try_iter()? {
                let d = d?;
                list.append(d.call_method(
                    "as_dict",
                    (),
                    Some(&kwargs(
                        py,
                        &[
                            ("convert_dates_to_str", pybool(py, convert_dates_to_str)),
                            ("no_nulls", pybool(py, no_nulls)),
                            ("no_default_fields", pybool(py, no_default_fields)),
                            ("no_child_table_fields", pybool(py, no_child_table_fields)),
                            ("no_private_properties", pybool(py, no_private_properties)),
                        ],
                    )?),
                )?)?;
            }
        }
        out.set_item(fieldname, list)?;
    }
    let remove = |keys: &[&str]| -> PyResult<()> {
        for key in keys {
            if out.contains(*key)? {
                out.del_item(*key)?;
            }
        }
        Ok(())
    };
    if no_default_fields {
        remove(&[
            "doctype",
            "name",
            "owner",
            "creation",
            "modified",
            "modified_by",
            "docstatus",
            "idx",
        ])?;
    }
    if no_child_table_fields {
        remove(&["parent", "parentfield", "parenttype"])?;
    }
    if !no_private_properties {
        for key in [
            "_user_tags",
            "__islocal",
            "__onload",
            "_liked_by",
            "__run_link_triggers",
            "__unsaved",
        ] {
            if let Some(v) = doc.0.getattr_opt(key)? {
                if v.is_truthy()? {
                    out.set_item(key, v)?;
                }
            }
        }
    }
    Ok(out)
}

/// `_fix_numeric_types` (:3048-3061).
fn fix_numeric_types(ctx: &Ctx<'_>, doc: &Doc<'_>) -> PyResult<()> {
    let py = ctx.py;
    let meta = doc_meta(ctx, doc)?;
    for df in &meta.meta.fields {
        let ft = df.fieldtype.as_str();
        if !matches!(
            ft,
            "Currency" | "Int" | "Long Int" | "Float" | "Percent" | "Check"
        ) {
            continue;
        }
        let v = doc.get(&df.fieldname)?;
        if ft == "Check" {
            doc.call1("set", (df.fieldname.as_str(), pyint(py, to_val(&v).cint())))?;
        } else if !v.is_none() {
            if ft == "Int" {
                doc.call1("set", (df.fieldname.as_str(), pyint(py, to_val(&v).cint())))?;
            } else if FLOAT_LIKE.contains(&ft) {
                doc.call1(
                    "set",
                    (df.fieldname.as_str(), PyFloat::new(py, to_val(&v).flt())),
                )?;
            }
        }
    }
    doc.0.getattr("docstatus")?;
    Ok(())
}

/// `frappe.new_doc(doctype, parent_doc=, parentfield=, as_dict=True)`
/// (frappe:frappe/model/create_new.py:18-46,139-158).
#[pyfunction]
#[pyo3(signature = (doctype, parent_doc=None, parentfield=None))]
pub(crate) fn new_doc_template<'py>(
    py: Python<'py>,
    doctype: &str,
    parent_doc: Option<Bound<'py, PyAny>>,
    parentfield: Option<&str>,
) -> PyResult<Bound<'py, PyAny>> {
    let ctx = Ctx::new(py)?;
    let templates = ctx.frappe.getattr("local")?.getattr("new_doc_templates")?;
    if !templates.contains(doctype)? {
        let template = make_new_doc(&ctx, doctype)?;
        templates.set_item(doctype, template)?;
    }
    let doc = py
        .module("copy")?
        .getattr("deepcopy")?
        .call1((templates.get_item(doctype)?,))?;
    let meta = ctx.meta(doctype)?;
    let utils = py.module("frappe.utils")?;
    for df in &meta.meta.fields {
        let Some(default) = &df.default else { continue };
        if default.starts_with(':') {
            return Err(ctx.not_built("defaults based on another document (':' defaults)", doctype));
        } else if df.fieldtype == "Datetime" && default.to_lowercase() == "now" {
            doc.set_item(&df.fieldname, utils.getattr("now_datetime")?.call0()?)?;
        } else if df.fieldtype == "Time" && default.to_lowercase() == "now" {
            doc.set_item(&df.fieldname, utils.getattr("nowtime")?.call0()?)?;
        }
    }
    if let Some(parent) = parent_doc.filter(|p| !p.is_none()) {
        doc.set_item("parent", parent.getattr("name")?)?;
        doc.set_item("parenttype", parent.getattr("doctype")?)?;
    }
    if let Some(field) = parentfield {
        doc.set_item("parentfield", field)?;
    }
    Ok(doc)
}

/// `make_new_doc` and `set_user_and_static_default_values` (create_new.py:33-75,94-111).
fn make_new_doc<'py>(ctx: &Ctx<'py>, doctype: &str) -> PyResult<Bound<'py, PyAny>> {
    let py = ctx.py;
    let user = ctx.user()?;
    let data = kwargs(
        py,
        &[
            ("doctype", pystr(py, doctype)),
            ("__islocal", pyint(py, 1)),
            ("owner", pystr(py, &user)),
            ("docstatus", pyint(py, 0)),
        ],
    )?;
    let doc = Doc(ctx.frappe.getattr("get_doc")?.call1((data,))?);
    // set_user_and_static_default_values (create_new.py:50-75): the session user's User
    // Permissions (shared user_permissions hash, decision 0005) and `frappe.defaults.get_defaults()`
    // (frappe:frappe/defaults.py:109-122): the global defaults and the user's, each through the
    // shared defaults cache, plus `user` and `owner`.
    let user_permissions = crate::permissions::get_user_permissions(py, None)?;
    let mut default_keys: Vec<String> = Vec::new();
    for parent in ["__default", user.as_str()] {
        for key in crate::utils::defaults_for(py, parent)?.try_iter()? {
            let key: String = key?.extract()?;
            if !default_keys.contains(&key) {
                default_keys.push(key);
            }
        }
    }
    default_keys.extend(["user".to_string(), "owner".to_string()]);
    let meta = ctx.meta(doctype)?;
    for df in &meta.meta.fields {
        if !df.is_data() {
            continue;
        }
        let options = match &df.options {
            Some(o) => pystr(py, o),
            None => py.None().into_bound(py),
        };
        let doctype_ups = user_permissions.call_method1("get", (options, PyList::empty(py)))?;
        let pair = crate::permissions::filter_allowed_docs(py, &doctype_ups, doctype, true)?;
        let (allowed, default_doc) = (pair.get_item(0)?, pair.get_item(1)?);
        let is_link = df.fieldtype == "Link";
        let up_exist = is_link && !df.ignore_user_permissions && doctype_ups.is_truthy()?;
        // get_user_default_value (create_new.py:78-95).
        let mut user_default = None;
        if is_link && df.options.as_deref() != Some("User") {
            if !df.ignore_user_permissions && default_doc.is_truthy()? {
                user_default = Some(default_doc.clone());
            } else if default_keys.contains(&df.fieldname) {
                return Err(ctx.not_built("user defaults for Link fields", doctype));
            }
        }
        if let Some(v) = user_default {
            let exists = !is_link
                || crate::current_db(py)?
                    .call_method(
                        "exists",
                        (df.options.as_deref().unwrap_or_default(), &v),
                        Some(&crate::utils::kw(py, &[("cache", pybool(py, true))])?),
                    )?
                    .is_truthy()?;
            if exists {
                doc.call1("set", (df.fieldname.as_str(), v))?;
            }
            continue;
        }
        if meta.meta.title_field.as_deref() == Some(df.fieldname.as_str()) {
            continue;
        }
        // get_static_default_value and validate_value_via_user_permissions (create_new.py:98-130).
        let value = match &df.default {
            Some(d) if d == "__user" => Some(pystr(py, &user)),
            Some(d) if d == "Today" => {
                Some(py.module("frappe.utils")?.getattr("nowdate")?.call0()?)
            }
            Some(d) if d.starts_with(':') => None,
            Some(d) => {
                let allowed_default = !(up_exist && allowed.is_truthy()?) || allowed.contains(d)?;
                (!is_link || df.options.as_deref() == Some("User") || allowed_default)
                    .then(|| pystr(py, d))
            }
            None => match (&df.fieldtype[..], &df.options) {
                ("Select", Some(o)) if o != "[Select]" && o != "Loading..." => {
                    Some(pystr(py, o.split('\n').next().unwrap_or("")))
                }
                _ => None,
            },
        };
        if let Some(v) = value {
            doc.call1("set", (df.fieldname.as_str(), v))?;
        }
    }
    doc.call0("_fix_numeric_types")?;
    let out = doc.call_kw("get_valid_dict", &[("sanitize", pybool(py, false))])?;
    out.set_item("doctype", doctype)?;
    out.set_item("__islocal", 1)?;
    // `if not getattr(doc.meta, "issingle", False)` (create_new.py:43-44): `doc` is the valid
    // dict by then, a `frappe._dict` whose `meta` is None, so stock marks every new document,
    // a Single's too.
    out.set_item("__unsaved", 1)?;
    Ok(out)
}

/// `_set_defaults` (:1352-1367).
fn set_defaults(ctx: &Ctx<'_>, doc: &Doc<'_>) -> PyResult<()> {
    let py = ctx.py;
    if ctx.flag_on("in_import")? {
        return Ok(());
    }
    let doctype = doc.doctype()?;
    if doc.is_new()? {
        let t = new_doc_template(py, &doctype, None, None)?;
        doc.call1("update_if_missing", (t,))?;
    }
    let meta = doc_meta(ctx, doc)?;
    for df in meta.meta.table_fields(false) {
        let options = df.options.clone().unwrap_or_default();
        let t = new_doc_template(py, &options, Some(doc.0.clone()), Some(&df.fieldname))?;
        let value = doc.get(&df.fieldname)?;
        if value.is_instance_of::<PyList>() {
            for d in value.try_iter()? {
                let d = Doc(d?);
                if d.is_new()? {
                    d.call1("update_if_missing", (&t,))?;
                }
            }
        }
    }
    Ok(())
}

/// `set_user_and_timestamp` (:1039-1065).
fn set_user_and_timestamp(ctx: &Ctx<'_>, doc: &Doc<'_>) -> PyResult<()> {
    doc.set("_original_modified", doc.get("modified")?)?;
    let keep = doc.flag("keep_user_and_timestamp")?;
    if !(keep && doc.truthy("modified")?) {
        doc.set("modified", now(ctx)?)?;
        doc.set("modified_by", ctx.user()?)?;
    }
    if doc.is_new()?
        && !(ctx.flag_on("in_install")?
            || ctx.flag_on("in_patch")?
            || ctx.flag_on("in_migrate")?
            || (keep && doc.truthy("creation")?))
    {
        doc.set("creation", doc.get("modified")?)?;
        doc.set("owner", doc.get("modified_by")?)?;
    }
    for d in doc.children()? {
        d.set("modified", doc.get("modified")?)?;
        d.set("modified_by", doc.get("modified_by")?)?;
        if !d.truthy("owner")? {
            d.set("owner", doc.get("owner")?)?;
        }
        if !d.truthy("creation")? {
            d.set("creation", doc.get("creation")?)?;
        }
    }
    let saving = ctx.flag("currently_saving")?;
    saving.call_method1("append", ((doc.doctype()?, doc.name()?),))?;
    Ok(())
}

/// `load_doc_before_save` (:1752-1772).
fn load_doc_before_save(ctx: &Ctx<'_>, doc: &Doc<'_>, raise_exception: bool) -> PyResult<()> {
    let py = ctx.py;
    doc.set("_doc_before_save", none(py))?;
    if doc.is_new()? {
        return Ok(());
    }
    let get_doc = ctx.frappe.getattr("get_doc")?;
    let kw = kwargs(py, &[("for_update", pybool(py, true))])?;
    let before = match get_doc.call((doc.doctype()?, doc.name()?), Some(&kw)) {
        Ok(b) => b,
        Err(e) if e.is_instance(py, &ctx.exc_class("DoesNotExistError")?) => {
            if raise_exception {
                return Err(e);
            }
            ctx.frappe.getattr("clear_last_message")?.call0()?;
            return Ok(());
        }
        Err(e) => return Err(e),
    };
    doc.set("_doc_before_save", &before)?;
    let before = Doc(before);
    for fieldname in doc
        .0
        .getattr("_non_computed_table_fieldnames")?
        .try_iter()?
    {
        let fieldname: String = fieldname?.extract()?;
        let old = before.rows(&fieldname)?;
        for row in doc.rows(&fieldname)? {
            let name = row.name()?;
            let mut found = none(py);
            for d in &old {
                if d.name()?.eq(&name)? {
                    found = d.0.clone();
                    break;
                }
            }
            row.set("_doc_before_save", found)?;
        }
    }
    Ok(())
}

/// `check_if_latest` (:1369-1400).
fn check_if_latest(ctx: &Ctx<'_>, doc: &Doc<'_>) -> PyResult<()> {
    let py = ctx.py;
    doc.call_kw(
        "load_doc_before_save",
        &[("raise_exception", pybool(py, true))],
    )?;
    if doc.0.getattr_opt("_action")?.is_none() {
        doc.set("_action", "save")?;
    }
    let action = doc.action()?.unwrap_or_default();
    let previous = doc.get("_doc_before_save")?;
    if previous.is_none() && action != "discard" {
        doc.call1("check_docstatus_transition", (0,))?;
        return Ok(());
    }
    let previous = Doc(previous);
    let pm = previous.get("modified")?;
    let om = doc
        .0
        .getattr_opt("_original_modified")?
        .unwrap_or_else(|| none(py));
    let pm = if pm.is_truthy()? {
        get_datetime(ctx, &pm)?
    } else {
        none(py)
    };
    let om = if om.is_truthy()? {
        get_datetime(ctx, &om)?
    } else {
        none(py)
    };
    if pm.ne(&om)? {
        let msg = format!(
            "Error: {} ({}) has been modified after you have opened it. Please refresh to get the latest document.",
            doc.name()?.str()?,
            doc.doctype()?
        );
        let kw = kwargs(
            py,
            &[("raise_exception", ctx.exc_class("TimestampMismatchError")?)],
        )?;
        ctx.frappe.getattr("msgprint")?.call((msg,), Some(&kw))?;
    }
    let meta = doc_meta(ctx, doc)?;
    if !meta.meta.issingle && action != "discard" {
        doc.call1("check_docstatus_transition", (previous.docstatus()?,))?;
    }
    Ok(())
}

/// `check_docstatus_transition` (:1402-1440).
fn check_docstatus_transition(ctx: &Ctx<'_>, doc: &Doc<'_>, to: i64) -> PyResult<()> {
    let current = doc.docstatus()?;
    ctx.note(|| {
        format!(
            "[sequence] rust:frappe_core::lifecycle::check_docstatus_transition {to} -> {current}"
        )
    });
    match lifecycle::check_docstatus_transition(to, current) {
        Ok(t) => {
            doc.set("_action", t.action.as_str())?;
            if let Some(ptype) = t.permission {
                doc.call1("_check_transition_permission", (ptype,))?;
            }
            Ok(())
        }
        // `ValidationError("Invalid docstatus", docstatus)` carries the value (document.py:1438).
        Err(e @ TransitionError::Validation("Invalid docstatus")) => Err(ctx.exc(
            e.exception_class(),
            (e.message(), doc.0.getattr("docstatus")?),
        )),
        Err(e) => Err(ctx.exc(e.exception_class(), (e.message(),))),
    }
}

/// `Document.set_new_name` (:972-996).
fn set_new_name_method<'py>(
    ctx: &Ctx<'py>,
    doc: &Doc<'py>,
    force: bool,
    set_name: Option<Bound<'py, PyAny>>,
    set_child_names: Option<Bound<'py, PyAny>>,
) -> PyResult<()> {
    if doc.flag("name_set")? && !force {
        return Ok(());
    }
    let meta = doc_meta(ctx, doc)?;
    let autoname = meta.meta.autoname.to_lowercase();
    if doc.truthy("__newname")? && autoname == "prompt" {
        let name = validate_name(ctx, &meta.meta, &doc.get("__newname")?)?;
        doc.set("name", name)?;
        doc.set_flag("name_set", true)?;
        return Ok(());
    }
    match set_name.filter(|s| s.is_truthy().unwrap_or(false)) {
        Some(name) => {
            let name = validate_name(ctx, &meta.meta, &name)?;
            doc.set("name", name)?;
        }
        None => set_new_name(ctx, doc)?,
    }
    if set_child_names
        .map(|s| s.is_truthy())
        .transpose()?
        .unwrap_or(true)
    {
        for d in doc.children()? {
            set_new_name(ctx, &d)?;
        }
    }
    doc.set_flag("name_set", true)?;
    Ok(())
}

fn validate_name(ctx: &Ctx<'_>, meta: &DocMeta, name: &Bound<'_, PyAny>) -> PyResult<String> {
    if name.is_instance_of::<PyInt>() {
        return Err(ctx.not_built("integer names (autoincrement)", &meta.name));
    }
    let text: String = if name.is_truthy()? {
        name.extract()?
    } else {
        String::new()
    };
    match naming::validate_name(&meta.name, &text, meta.issingle) {
        Ok(n) => Ok(n),
        Err(NameError::Missing(m, args)) => {
            Err(ctx.throw(&fill(ctx.py, m, &strs(&args))?, "ValidationError"))
        }
        Err(NameError::Invalid(m, args)) => {
            Err(ctx.throw(&fill(ctx.py, m, &strs(&args))?, "NameError"))
        }
    }
}

/// `log_types` and the DocTypes of DocType, skipped by Document Naming Rules
/// (frappe:frappe/model/naming.py:233-243).
const NAMING_RULE_IGNORED: &[&str] = &[
    "DocType",
    "DocField",
    "DocPerm",
    "DocType Action",
    "DocType Link",
    "DocType State",
    "DefaultValue",
    "Patch Log",
];

/// `frappe.model.naming.set_new_name` (frappe:frappe/model/naming.py:140-197).
pub(crate) fn set_new_name(ctx: &Ctx<'_>, doc: &Doc<'_>) -> PyResult<()> {
    let py = ctx.py;
    doc.call1("run_method", ("before_naming",))?;
    let meta = doc_meta(ctx, doc)?;
    let meta = &meta.meta;
    let autoname = meta.autoname.clone();
    if !matches!(autoname.to_lowercase().as_str(), "prompt" | "uuid")
        && !ctx.flag_on("in_import")?
    {
        doc.set("name", none(py))?;
    }
    if !meta.issingle && autoname == "autoincrement" {
        return Err(ctx.not_built("autoincrement naming", &meta.name));
    }
    if autoname == "UUID" {
        return Err(ctx.not_built("UUID naming", &meta.name));
    }
    if doc
        .0
        .getattr_opt("amended_from")?
        .is_some_and(|v| v.is_truthy().unwrap_or(false))
    {
        set_amended_name(ctx, doc)?;
        if doc.truthy("name")? {
            return Ok(());
        }
    } else if meta.issingle {
        doc.set("name", meta.name.as_str())?;
    }
    if !doc.truthy("name")?
        && !predicates::LOG_TYPES.contains(&meta.name.as_str())
        && !NAMING_RULE_IGNORED.contains(&meta.name.as_str())
        && ctx.any_row(&predicates::NAMING_RULE, &meta.name, "")?
    {
        return Err(ctx.not_built("Document Naming Rules", &meta.name));
    }
    if !doc.truthy("name")? {
        doc.call1("run_method", ("autoname",))?;
    }
    if !doc.truthy("name")? && !autoname.is_empty() {
        // set_name_from_naming_options (frappe:frappe/model/naming.py:210-233).
        crate::naming::set_name_from_naming_options(py, autoname.clone(), doc.0.clone())?;
    }
    if !doc.truthy("name")? {
        doc.set("name", crate::naming::hash_name(py)?)?;
    }
    let name = validate_name(ctx, meta, &doc.name()?)?;
    doc.set("name", name)?;
    ctx.note(|| format!("[sequence] rust:doc::set_new_name {}", meta.name));
    Ok(())
}

/// `_validate_links` (:1496-1515). Stock prefetches link values used by two or more rows; that
/// only changes how many reads are made, so RFrappe reads each link.
fn validate_links(ctx: &Ctx<'_>, doc: &Doc<'_>) -> PyResult<()> {
    let py = ctx.py;
    if doc.flag("ignore_links")? || doc.action()?.as_deref() == Some("cancel") {
        return Ok(());
    }
    let children = doc.children()?;
    let meta = doc_meta(ctx, doc)?;
    let first = doc.call_kw("get_invalid_links", &[("prefetched", none(py))])?;
    let invalid = first.get_item(0)?;
    let cancelled = first.get_item(1)?;
    for d in children {
        let r = d.call_kw(
            "get_invalid_links",
            &[
                ("is_submittable", pybool(py, meta.meta.is_submittable)),
                ("prefetched", none(py)),
            ],
        )?;
        invalid.call_method1("extend", (r.get_item(0)?,))?;
        cancelled.call_method1("extend", (r.get_item(1)?,))?;
    }
    let join = |list: &Bound<'_, PyAny>| -> PyResult<String> {
        let mut parts = Vec::new();
        for item in list.try_iter()? {
            parts.push(item?.get_item(2)?.str()?.to_string());
        }
        Ok(parts.join(", "))
    };
    if invalid.is_truthy()? {
        return Err(ctx.throw(
            &said(py, "Could not find {0}", &join(&invalid)?)?,
            "LinkValidationError",
        ));
    }
    if cancelled.is_truthy()? {
        return Err(ctx.throw(
            &said(
                py,
                "Cannot link cancelled document: {0}",
                &join(&cancelled)?,
            )?,
            "CancelledLinkError",
        ));
    }
    Ok(())
}

/// `get_invalid_links` (:3109-3158).
fn get_invalid_links<'py>(
    ctx: &Ctx<'py>,
    doc: &Doc<'py>,
    is_submittable: bool,
) -> PyResult<Bound<'py, PyAny>> {
    let py = ctx.py;
    let meta = doc_meta(ctx, doc)?;
    let meta = &meta.meta;
    let is_submittable = is_submittable || meta.is_submittable;
    let invalid = PyList::empty(py);
    let cancelled = PyList::empty(py);
    let idx = doc.val("idx")?;
    let row = Row {
        doctype: &meta.name,
        is_child_row: doc.is_child_row()?,
        idx: &idx,
    };
    for df in meta.link_fields_to_validate() {
        let docname = doc.get(&df.fieldname)?;
        if !docname.is_truthy()? {
            continue;
        }
        if !(docname.is_instance_of::<PyString>() || docname.is_instance_of::<PyInt>()) {
            return Err(PyAssertionError::new_err(format!(
                "Unexpected value for field {}: {}",
                df.fieldname,
                docname.str()?
            )));
        }
        let target = if df.fieldtype == "Link" {
            match &df.options {
                Some(o) => o.clone(),
                None => {
                    return Err(ctx.throw(
                        &fill(py, "Options not set for link field {0}", &[&df.fieldname])?,
                        "ValidationError",
                    ))
                }
            }
        } else {
            let options = df.options.clone().unwrap_or_default();
            let dt = doc.get(&options)?;
            if !dt.is_truthy()? {
                return Err(ctx.throw(
                    &fill(
                        py,
                        "{0} must be set first",
                        &[&fill(py, &meta.label(&options), &[])?],
                    )?,
                    "ValidationError",
                ));
            }
            let dt: String = dt.extract()?;
            // `invalidate_distinct_link_doctypes(df.parent, df.options, doctype)`
            // (frappe:frappe/model/document.py:3170); df.parent is this DocType (:2557).
            crate::model::invalidate_distinct_link_doctypes(py, &meta.name, &options, &dt)?;
            dt
        };
        let Some((_, issingle, is_virtual, target_submittable)) = ctx.target_flags(&target)? else {
            return Err(ctx.throw(&format!("DocType {target} not found"), "DoesNotExistError"));
        };
        // `_get_link_values_to_fetch` (:3176-3189): the fields whose fetch_from names this link
        // (frappe:frappe/model/meta.py:338-358, 1069-1074), unless fetch_if_empty and set.
        let mut fields_to_fetch = Vec::new();
        for f in meta.fetch_from_fields() {
            let Some(from) = f.fetch_from.as_deref() else {
                continue;
            };
            if frappe_core::meta::NO_VALUE_FIELDS.contains(&f.fieldtype.as_str())
                || !from.contains('.')
            {
                continue;
            }
            if from.split('.').next() != Some(df.fieldname.as_str()) {
                continue;
            }
            if f.fetch_if_empty && doc.truthy(&f.fieldname)? {
                continue;
            }
            fields_to_fetch.push(f);
        }
        if is_virtual {
            return Err(ctx.not_built("links to virtual DocTypes", &meta.name));
        }
        if issingle && !fields_to_fetch.is_empty() {
            return Err(ctx.not_built("fetch_from a Single DocType", &meta.name));
        }
        let with_status = is_submittable && target_submittable;
        let mut cols = vec!["`name`".to_string()];
        for f in &fields_to_fetch {
            let src = f
                .fetch_from
                .as_deref()
                .unwrap_or_default()
                .rsplit('.')
                .next()
                .unwrap_or_default();
            cols.push(quote_identifier(src)?);
        }
        if with_status {
            cols.push("`docstatus`".into());
        }
        let columns = cols.join(", ");
        let fetched = PyDict::new(py);
        let table = quote_identifier(&format!("tab{target}"))?;
        let found = if issingle {
            Some((pystr(py, &target), none(py)))
        } else {
            let rows = ctx.sql(
                &format!("select {columns} from {table} where `name`=%s"),
                vec![docname.clone()],
            )?;
            match rows.try_iter()?.next() {
                Some(r) => {
                    let r = r?;
                    for (i, f) in fields_to_fetch.iter().enumerate() {
                        fetched.set_item(f.fieldname.as_str(), r.get_item(i + 1)?)?;
                    }
                    let status = if with_status {
                        r.get_item(fields_to_fetch.len() + 1)?
                    } else {
                        none(py)
                    };
                    Some((r.get_item(0)?, status))
                }
                None => None,
            }
        };
        let found_name = found
            .as_ref()
            .map(|f| f.0.clone())
            .unwrap_or_else(|| none(py));
        if !df.is_virtual {
            doc.set(&df.fieldname, &found_name)?;
        }
        // `set_fetch_from_value` (:3209-3230), for a new or unsubmitted document.
        for f in &fields_to_fetch {
            if !(doc.is_new()? || doc.docstatus()? != 1 || f.allow_on_submit) {
                continue;
            }
            let src = f
                .fetch_from
                .as_deref()
                .unwrap_or_default()
                .rsplit('.')
                .next()
                .unwrap_or_default();
            let mut value = fetched
                .get_item(f.fieldname.as_str())?
                .unwrap_or_else(|| none(py));
            if ["Small Text", "Text", "Data"].contains(&f.fieldtype.as_str()) {
                let default_df = frappe_core::meta::default_df_fieldtype(src);
                let target_meta = ctx.meta(&target)?;
                let source_type = match default_df {
                    Some(t) => Some(t.to_string()),
                    None => target_meta.meta.field(src).map(|d| d.fieldtype.clone()),
                };
                let Some(source_type) = source_type else {
                    return Err(ctx.throw_titled(
                        &fill(
                            py,
                            "Please check the value of \"Fetch From\" set for field {0}",
                            &[&bold(f.label())],
                        )?,
                        "ValidationError",
                        &fill(py, "Wrong Fetch From value", &[])?,
                    ));
                };
                if source_type == "Text Editor" && value.is_truthy()? {
                    let utils = py.module("frappe.utils")?;
                    value = utils
                        .getattr("unescape_html")?
                        .call1((utils.getattr("strip_html")?.call1((&value,))?,))?;
                }
            }
            doc.set(&f.fieldname, &value)?;
        }
        let message = || -> PyResult<String> {
            let say = Say::new(py);
            let docname = docname.str()?.to_string();
            let text = validate::link_message(meta, df, &docname, row, &|t, c| say.text(t, c));
            say.done()?;
            Ok(text)
        };
        match found {
            None => invalid.append((df.fieldname.as_str(), &docname, message()?))?,
            Some((_, status)) => {
                if df.fieldname != "amended_from" && with_status && to_val(&status).cint() == 2 {
                    cancelled.append((df.fieldname.as_str(), &docname, message()?))?;
                }
            }
        }
    }
    Ok(PyTuple::new(py, [invalid.into_any(), cancelled.into_any()])?.into_any())
}

/// `run_before_save_methods` (:1720-1750).
fn run_before_save_methods(ctx: &Ctx<'_>, doc: &Doc<'_>) -> PyResult<()> {
    doc.call0("reset_seen")?;
    let action = parse_action(ctx, doc)?;
    let (before_validate, events) = lifecycle::before_save_methods(action);
    if before_validate {
        doc.call1("run_method", ("before_validate",))?;
    }
    if doc.flag("ignore_validate")? {
        return Ok(());
    }
    for event in events {
        doc.call1("run_method", (*event,))?;
    }
    doc.call0("set_title_field")?;
    Ok(())
}

fn parse_action(ctx: &Ctx<'_>, doc: &Doc<'_>) -> PyResult<Action> {
    let action = doc.action()?.unwrap_or_default();
    Action::parse(&action).ok_or_else(|| {
        ctx.not_built(
            &format!("the {action:?} action"),
            &doc.doctype().unwrap_or_default(),
        )
    })
}

/// `set_title_field` (:1002-1020).
fn set_title_field(ctx: &Ctx<'_>, doc: &Doc<'_>) -> PyResult<()> {
    let meta = doc_meta(ctx, doc)?;
    if meta.meta.title_field.as_deref() != Some("title") {
        return Ok(());
    }
    let Some(df) = meta.meta.field("title") else {
        return Err(PyAttributeError::new_err(
            "'NoneType' object has no attribute 'options'",
        ));
    };
    if df.options.is_some() || (doc.is_new()? && !doc.truthy("title")? && df.default.is_some()) {
        return Err(ctx.not_built("title templates (set_title_field)", &meta.meta.name));
    }
    Ok(())
}

/// `_validate` (:1074-1104).
fn validate(ctx: &Ctx<'_>, doc: &Doc<'_>) -> PyResult<()> {
    let py = ctx.py;
    for method in lifecycle::VALIDATE_PARENT {
        doc.call0(method)?;
    }
    let action = doc.0.getattr_opt("_action")?.unwrap_or_else(|| none(py));
    for d in doc.children()? {
        for method in lifecycle::VALIDATE_CHILD {
            if *method == "_sanitize_content" {
                d.call1(method, (&action,))?;
            } else {
                d.call0(method)?;
            }
        }
    }
    if doc.is_new()? {
        for fieldname in OPTIONAL_FIELDS {
            doc.call1("set", (*fieldname, none(py)))?;
        }
    } else {
        doc.call0("validate_set_only_once")?;
    }
    Ok(())
}

/// `_validate_mandatory` (:1473-1494).
fn validate_mandatory(ctx: &Ctx<'_>, doc: &Doc<'_>) -> PyResult<()> {
    if doc.flag("ignore_mandatory")? {
        return Ok(());
    }
    let missing = doc.call0("_get_missing_mandatory_fields")?;
    for d in doc.children()? {
        missing.call_method1("extend", (d.call0("_get_missing_mandatory_fields")?,))?;
    }
    if !missing.is_truthy()? {
        return Ok(());
    }
    let mut fields = Vec::new();
    for item in missing.try_iter()? {
        let item = item?;
        ctx.frappe
            .getattr("msgprint")?
            .call1((item.get_item(1)?,))?;
        fields.push((item.get_item(0)?.str()?.to_string(), String::new()));
    }
    let msg = validate::mandatory_error(&doc.doctype()?, &doc.val("name")?, &fields);
    Err(ctx.exc("MandatoryError", (msg,)))
}

/// `_validate_data_fields` (:3262-3306). The checks are `frappe.utils`' own; one that is not built
/// there yet fails visibly.
fn validate_data_fields(ctx: &Ctx<'_>, doc: &Doc<'_>) -> PyResult<()> {
    let py = ctx.py;
    let meta = doc_meta(ctx, doc)?;
    let utils = py.module("frappe.utils")?;
    for df in meta.meta.fields_of_type("Phone") {
        if doc.truthy(&df.fieldname)? {
            return Err(ctx.not_built("Phone field validation", &meta.meta.name));
        }
    }
    let throw = PyDict::new(py);
    throw.set_item("throw", true)?;
    for df in meta.meta.fields_of_type("Data") {
        let data = doc.get(&df.fieldname)?;
        if !data.is_truthy()? {
            continue;
        }
        if df
            .oldfieldtype
            .as_deref()
            .is_some_and(|t| !t.is_empty() && t != "Data")
        {
            continue;
        }
        match df.options.as_deref() {
            Some("Email") => {
                let standard = ctx.frappe.getattr("STANDARD_USERS")?;
                if standard.contains(doc.get("owner")?)? && standard.contains(&data)? {
                    continue;
                }
                for address in utils.getattr("split_emails")?.call1((data,))?.try_iter()? {
                    utils
                        .getattr("validate_email_address")?
                        .call((address?,), Some(&throw))?;
                }
            }
            Some("Phone") => {
                utils
                    .getattr("validate_phone_number")?
                    .call((data,), Some(&throw))?;
            }
            Some(opt @ ("Name" | "URL" | "IBAN")) => {
                let Some(check) =
                    utils.getattr_opt(format!("validate_{}", opt.to_lowercase()).as_str())?
                else {
                    return Err(ctx.not_built(
                        &format!("validation of Data fields with options {opt}"),
                        &meta.meta.name,
                    ));
                };
                check.call((data,), Some(&throw))?;
            }
            _ => {}
        }
    }
    Ok(())
}

/// `_validate_selects` (:3232-3260).
fn validate_selects(ctx: &Ctx<'_>, doc: &Doc<'_>) -> PyResult<()> {
    if ctx.flag_on("in_import")? {
        return Ok(());
    }
    let meta = doc_meta(ctx, doc)?;
    let in_test = ctx.in_test()?;
    let idx = doc.val("idx")?;
    let row = Row {
        doctype: &meta.meta.name,
        is_child_row: doc.is_child_row()?,
        idx: &idx,
    };
    for df in meta.meta.fields_of_type("Select") {
        let value = doc.val(&df.fieldname)?;
        let say = Say::new(ctx.py);
        let checked =
            validate::select_value(&meta.meta, df, &value, row, in_test, &|t, c| say.text(t, c));
        say.done()?;
        match checked {
            None => {}
            Some(result) => {
                doc.call1("set", (df.fieldname.as_str(), value.cstr().trim()))?;
                if let Err(msg) = result {
                    return Err(ctx.throw(&msg, "ValidationError"));
                }
            }
        }
    }
    Ok(())
}

/// `_sync_autoname_field` (:3378-3387).
fn sync_autoname_field(ctx: &Ctx<'_>, doc: &Doc<'_>) -> PyResult<()> {
    let meta = doc_meta(ctx, doc)?;
    let Some((_, fieldname)) = meta.meta.autoname.split_once("field:") else {
        return Ok(());
    };
    if fieldname.is_empty() || !doc.truthy("name")? {
        return Ok(());
    }
    let name = doc.name()?;
    let name = match meta.meta.field(fieldname) {
        Some(df) => doc.call1("cast", (&name, field_dict(ctx, &meta, df)?))?,
        None => name,
    };
    if name.ne(doc.get(fieldname)?)? {
        doc.call1("set", (fieldname, name))?;
    }
    Ok(())
}

fn field_dict<'py>(
    ctx: &Ctx<'py>,
    loaded: &site::Loaded,
    df: &DocField,
) -> PyResult<Bound<'py, PyAny>> {
    let i = loaded
        .meta
        .fields
        .iter()
        .position(|f| f.fieldname == df.fieldname)
        .unwrap_or(0);
    json_to_py(ctx.py, &Value::Object(loaded.fields[i].clone()))
}

/// `_sanitize_content` (:3441-3484): stock's `sanitize_html` (frappe.utils.html_utils) and
/// `escape_unfinished_tags`, called on the same fields and in the same order as stock.
fn sanitize_content(
    ctx: &Ctx<'_>,
    doc: &Doc<'_>,
    action: Option<Bound<'_, PyAny>>,
) -> PyResult<()> {
    let py = ctx.py;
    if ctx.flag_on("in_install")? {
        return Ok(());
    }
    let action: String = match action.filter(|a| a.is_truthy().unwrap_or(false)) {
        Some(a) => a.extract()?,
        None => doc.action()?.unwrap_or_default(),
    };
    let meta = doc_meta(ctx, doc)?;
    let valid = doc.call_kw("get_valid_dict", &[("ignore_virtual", pybool(py, true))])?;
    let cancelled = doc.docstatus()? == 2;
    for item in valid.call_method0("items")?.try_iter()? {
        let item = item?;
        let fieldname: String = item.get_item(0)?.extract()?;
        let value = item.get_item(1)?;
        if !value.is_truthy()? || !value.is_instance_of::<PyString>() {
            continue;
        }
        let value: String = value.extract()?;
        if !value.contains('<') && !value.contains('>') {
            continue;
        }
        if value.contains("<!-- markdown -->") && !has_html_tags(&value) {
            continue;
        }
        let df = meta.meta.field(&fieldname);
        if let Some(df) = df {
            let ft = df.fieldtype.as_str();
            if df.ignore_xss_filter
                || (matches!(ft, "Data" | "Small Text" | "Text")
                    && df.options.as_deref() == Some("Email"))
                || matches!(ft, "Attach" | "Attach Image" | "Barcode" | "Code" | "JSON")
                || cancelled
                || (action == "update_after_submit" && !df.allow_on_submit && !doc.is_new()?)
            {
                continue;
            }
        }
        let editor = df.is_some_and(|d| {
            matches!(
                d.fieldtype.as_str(),
                "Text Editor" | "HTML Editor" | "Markdown Editor"
            )
        });
        // document.py:3478-3484.
        if has_html_tags(&value) {
            let linkify = df.map(|d| d.fieldtype == "Text Editor");
            let sanitized = py
                .module("frappe.utils.html_utils")?
                .getattr("sanitize_html")?
                .call(
                    (value.as_str(),),
                    Some(&crate::utils::kw(
                        py,
                        &[(
                            "linkify",
                            match linkify {
                                Some(l) => pybool(py, l),
                                None => none(py),
                            },
                        )],
                    )?),
                )?;
            doc.call1("set", (fieldname.as_str(), sanitized))?;
            continue;
        }
        if editor {
            doc.call1(
                "set",
                (
                    fieldname.as_str(),
                    frappe_core::value::escape_unfinished_tags(&value),
                ),
            )?;
            continue;
        }
        doc.call1("set", (fieldname.as_str(), value))?;
    }
    Ok(())
}

/// `update_single(d)` (:1022-1037): the Single's values in `tabSingles`, with stock's text.
fn update_single(ctx: &Ctx<'_>, doc: &Doc<'_>, d: &Bound<'_, PyAny>) -> PyResult<()> {
    let py = ctx.py;
    let meta = doc_meta(ctx, doc)?;
    if meta.meta.is_virtual {
        return Ok(());
    }
    let doctype = doc.doctype()?;
    let db = crate::current_db(py)?.into_any();
    let filters = PyDict::new(py);
    filters.set_item("doctype", doctype.as_str())?;
    db.call_method1("delete", ("Singles", filters))?;
    for item in d.call_method0("items")?.try_iter()? {
        let item = item?;
        let field = item.get_item(0)?;
        if field.eq("doctype")? {
            continue;
        }
        db.call_method1(
            "sql",
            (
                "insert into `tabSingles` (doctype, field, value)\n\t\t\t\t\tvalues (%s, %s, %s)",
                PyTuple::new(py, [pystr(py, &doctype), field, item.get_item(1)?])?,
            ),
        )?;
    }
    let value_cache = db.getattr("value_cache")?;
    if value_cache.contains(doctype.as_str())? {
        value_cache.call_method1("pop", (doctype.as_str(), none(py)))?;
    }
    Ok(())
}

/// `_save_passwords` (document.py:3486-3506): a Password field's value goes to `__Auth`, the row keeps
/// asterisks; an empty one takes its entry away (BOT-03 batch 5e).
fn save_passwords(ctx: &Ctx<'_>, doc: &Doc<'_>) -> PyResult<()> {
    const PASSWORD: &str = "frappe.utils.password";
    let py = ctx.py;
    let ignored = doc.flag_value("ignore_save_passwords")?;
    if ignored.is(pybool(py, true)) {
        return Ok(());
    }
    let some_ignored = ignored.is_truthy()?;
    let meta = doc_meta(ctx, doc)?;
    for df in meta.meta.fields_of_type("Password") {
        let fieldname = df.fieldname.as_str();
        if some_ignored && ignored.contains(fieldname)? {
            continue;
        }
        let password = doc.get(fieldname)?;
        let of = (doc.0.getattr("doctype")?, doc.0.getattr("name")?);
        if !password.is_truthy()? {
            crate::desk_assign::mattr(py, PASSWORD, "remove_encrypted_password")?
                .call1((of.0, of.1, fieldname))?;
        } else if !doc.call1("is_dummy_password", (&password,))?.is_truthy()? {
            crate::desk_assign::mattr(py, PASSWORD, "set_encrypted_password")?
                .call1((of.0, of.1, &password, fieldname))?;
            doc.call1("set", (fieldname, "*".repeat(password.len()?)))?;
        }
    }
    Ok(())
}

/// `_validate_length` (:3332-3365).
fn validate_length(ctx: &Ctx<'_>, doc: &Doc<'_>) -> PyResult<()> {
    let py = ctx.py;
    if ctx.flag_on("in_install")? {
        return Ok(());
    }
    let meta = doc_meta(ctx, doc)?;
    if meta.meta.issingle {
        return Ok(());
    }
    let valid = doc.call_kw("get_valid_dict", &[("ignore_virtual", pybool(py, true))])?;
    let mut items: Vec<(String, Val, String)> = Vec::new();
    for item in valid.call_method0("items")?.try_iter()? {
        let item = item?;
        let v = item.get_item(1)?;
        items.push((
            item.get_item(0)?.extract()?,
            to_val(&v),
            v.str()?.to_string(),
        ));
    }
    if let Some((fieldname, max)) =
        validate::too_long(&meta.meta, items.iter().map(|(k, v, _)| (k.as_str(), v)))
    {
        let text = items
            .iter()
            .find(|(k, ..)| *k == fieldname)
            .map(|i| i.2.clone())
            .unwrap_or_default();
        let idx = doc.val("idx")?;
        let row = Row {
            doctype: &meta.meta.name,
            is_child_row: doc.is_child_row()?,
            idx: &idx,
        };
        let say = Say::new(py);
        let msg = validate::too_long_message(
            &meta.meta,
            row,
            &doc.val("name")?,
            &fieldname,
            max,
            &text,
            &|t, c| say.text(t, c),
        );
        say.done()?;
        return Err(ctx.throw_titled(
            &msg,
            "CharacterLengthExceededError",
            &fill(py, "Value too big", &[])?,
        ));
    }
    Ok(())
}

/// `validate_set_only_once` (:1155-1183).
fn validate_set_only_once(ctx: &Ctx<'_>, doc: &Doc<'_>) -> PyResult<()> {
    let meta = doc_meta(ctx, doc)?;
    let fields = meta.meta.set_only_once_fields();
    let before = doc
        .0
        .getattr_opt("_doc_before_save")?
        .filter(|b| !b.is_none());
    let Some(before) = before else { return Ok(()) };
    let before = Doc(before);
    for field in fields {
        let value = doc.get(&field.fieldname)?;
        let original = before.get(&field.fieldname)?;
        let fail = if field.is_table() {
            return Err(ctx.not_built("set_only_once child tables", &meta.meta.name));
        } else if field.fieldtype == "Datetime" && value.is_truthy()? && original.is_truthy()? {
            get_datetime(ctx, &value)?.ne(get_datetime(ctx, &original)?)?
        } else if matches!(field.fieldtype.as_str(), "Date" | "Datetime" | "Time") {
            value.str()?.to_string() != original.str()?.to_string()
        } else {
            value.ne(&original)?
        };
        if fail {
            return Err(ctx.throw(
                &fill(
                    ctx.py,
                    "Value cannot be changed for {0}",
                    &[&bold(&fill(
                        ctx.py,
                        &meta.meta.label(&field.fieldname),
                        &[],
                    )?)],
                )?,
                "CannotChangeConstantError",
            ));
        }
    }
    Ok(())
}

/// `_validate_update_after_submit` (:3404-3439).
fn validate_update_after_submit(ctx: &Ctx<'_>, doc: &Doc<'_>) -> PyResult<()> {
    let py = ctx.py;
    let meta = doc_meta(ctx, doc)?;
    let db_doc = ctx
        .frappe
        .getattr("get_doc")?
        .call1((doc.doctype()?, doc.name()?))?;
    let db_values = db_doc.call_method0("as_dict")?;
    for key in doc.call0("as_dict")?.try_iter()? {
        let key: String = key?.extract()?;
        let Some(df) = meta.meta.field(&key) else {
            continue;
        };
        let mut db_value = db_values.call_method1("get", (key.as_str(),))?;
        if df.allow_on_submit || df.is_virtual || !(doc.truthy(&key)? || db_value.is_truthy()?) {
            continue;
        }
        let self_value = if df.is_table() {
            db_value = pyint(py, db_value.len()? as i64);
            pyint(py, doc.get(&key)?.len()? as i64)
        } else {
            doc.call1("get_value", (key.as_str(),))?
        };
        if self_value.ne(&db_value)? {
            let prefix = if doc.truthy("parent")? {
                format!("Row #{}:", doc.val("idx")?.cstr_py())
            } else {
                String::new()
            };
            let msg = fill(
                py,
                "{0} Not allowed to change {1} after submission from {2} to {3}",
                &[
                    &prefix,
                    &bold(&label_in(py, df.label(), &meta.meta.name)?),
                    &bold(&db_value.str()?.to_string()),
                    &bold(&self_value.str()?.to_string()),
                ],
            )?;
            return Err(ctx.throw_titled(
                &msg,
                "UpdateAfterSubmitError",
                &fill(py, "Cannot Update After Submit", &[])?,
            ));
        }
    }
    Ok(())
}

/// `db_insert` (:2838-2926).
fn db_insert(ctx: &Ctx<'_>, doc: &Doc<'_>, ignore_if_duplicate: bool) -> PyResult<()> {
    let py = ctx.py;
    if !doc.truthy("name")? {
        set_new_name(ctx, doc)?;
    }
    let meta = doc_meta(ctx, doc)?;
    if matches!(
        meta.meta.name.as_str(),
        "DocType" | "DocField" | "DocPerm" | "DocType Action" | "DocType Link" | "DocType State"
    ) {
        return Err(ctx.not_built("inserting DocType records", &meta.meta.name));
    }
    if !doc.truthy("creation")? {
        let t = now(ctx)?;
        doc.set("creation", &t)?;
        doc.set("modified", &t)?;
        let user = ctx.user()?;
        doc.set("owner", user.as_str())?;
        doc.set("modified_by", user.as_str())?;
    }
    let d = doc.call_kw(
        "get_valid_dict",
        &[
            ("convert_dates_to_str", pybool(py, true)),
            ("ignore_nulls", pybool(py, false)),
            ("ignore_virtual", pybool(py, true)),
        ],
    )?;
    let mut columns = Vec::new();
    let mut values = Vec::new();
    for item in d.call_method0("items")?.try_iter()? {
        let item = item?;
        columns.push(format!("`{}`", item.get_item(0)?.str()?));
        values.push(item.get_item(1)?);
    }
    let query = format!(
        "INSERT INTO `tab{}` ({})\n\t\t\t\t\tVALUES ({})  ",
        meta.meta.name,
        columns.join(", "),
        vec!["%s"; columns.len()].join(", ")
    );
    ctx.note(|| format!("[sequence] rust:doc::db_insert {}", meta.meta.name));
    match ctx.sql(&query, values) {
        Ok(_) => {}
        Err(e) => {
            let msg = e
                .value(py)
                .getattr("args")
                .and_then(|a| a.get_item(1))
                .map(|m| m.to_string())
                .unwrap_or_default();
            let duplicate = is_db_error(py, ctx.db()?.get(), &e, "IntegrityError", 1062);
            if duplicate && msg.contains("PRIMARY") {
                if meta.meta.autoname == "hash" {
                    let retries = to_val(&doc.flag_value("retry_count")?).cint() + 1;
                    doc.set_flag("retry_count", retries)?;
                    if retries >= 5 {
                        return Err(e);
                    }
                    doc.set("name", none(py))?;
                    doc.call0("db_insert")?;
                    return Ok(());
                }
                if !ignore_if_duplicate {
                    let kw = kwargs(
                        py,
                        &[
                            ("title", crate::desk_assign::tr(py, "Duplicate Name")?),
                            ("indicator", pystr(py, "red")),
                        ],
                    )?;
                    let text = fill(
                        py,
                        "{0} {1} already exists",
                        &[
                            &fill(py, &meta.meta.name, &[])?,
                            &bold(&doc.name()?.str()?.to_string()),
                        ],
                    )?;
                    ctx.frappe.getattr("msgprint")?.call((text,), Some(&kw))?;
                    let args = (meta.meta.name.as_str(), doc.name()?, e.value(py));
                    return Err(raised_while(py, ctx.exc("DuplicateEntryError", args), &e)?);
                }
            } else if duplicate && msg.contains("Duplicate") {
                return Err(unique_validation_error(ctx, doc, &meta.meta, e));
            } else {
                return Err(e);
            }
        }
    }
    doc.dict()?.set_item("__islocal", false)?;
    Ok(())
}

/// `_(msg).format(value)`.
fn said(py: Python<'_>, msg: &str, value: &str) -> PyResult<String> {
    fill(py, msg, &[value])
}

fn strs(args: &[String]) -> Vec<&str> {
    args.iter().map(String::as_str).collect()
}

/// `_(msg).format(*args)`; without `args` only `_(msg)`.
fn fill(py: Python<'_>, msg: &str, args: &[&str]) -> PyResult<String> {
    let text = crate::desk_assign::tr(py, msg)?;
    if args.is_empty() {
        return Ok(text.str()?.to_string());
    }
    let text = text.call_method1("format", PyTuple::new(py, args)?)?;
    Ok(text.str()?.to_string())
}

/// `_(df.label, context=df.parent)`.
fn label_in(py: Python<'_>, label: &str, doctype: &str) -> PyResult<String> {
    let say = Say::new(py);
    let text = say.text(label, Some(doctype));
    say.done()?;
    Ok(text)
}

/// `frappe._` for the message kernels of `frappe_core::validate`; what it raises comes from `done`.
struct Say<'py> {
    py: Python<'py>,
    err: std::cell::RefCell<Option<PyErr>>,
}

impl<'py> Say<'py> {
    fn new(py: Python<'py>) -> Self {
        Say {
            py,
            err: Default::default(),
        }
    }

    fn text(&self, msg: &str, context: Option<&str>) -> String {
        let call = || -> PyResult<String> {
            let Some(context) = context else {
                return Ok(crate::desk_assign::tr(self.py, msg)?.str()?.to_string());
            };
            let msg = crate::utils::s(self.py, msg);
            let text = crate::utils::tr_ctx(self.py, &msg, context)?;
            Ok(text.str()?.to_string())
        };
        call().unwrap_or_else(|e| {
            self.err.borrow_mut().get_or_insert(e);
            msg.to_string()
        })
    }

    fn done(self) -> PyResult<()> {
        self.err.into_inner().map_or(Ok(()), Err)
    }
}

/// `new` as raised in the `except` block of `old`, which a traceback shows before it.
fn raised_while(py: Python<'_>, new: PyErr, old: &PyErr) -> PyResult<PyErr> {
    new.value(py).setattr("__context__", old.value(py))?;
    Ok(new)
}

/// `show_unique_validation_message` (:2981-2997).
fn unique_validation_error(ctx: &Ctx<'_>, doc: &Doc<'_>, meta: &DocMeta, e: PyErr) -> PyErr {
    let py = ctx.py;
    let build = || -> PyResult<PyErr> {
        let text = e.value(py).str()?.to_string();
        let parts: Vec<&str> = text.split('\'').collect();
        let mut fieldname = parts
            .get(parts.len().wrapping_sub(2))
            .copied()
            .unwrap_or("")
            .to_string();
        let rows = ctx.sql_dicts(
            &format!(
                "SHOW INDEX FROM `tab{}` WHERE key_name=%s AND Non_unique=0",
                meta.name
            ),
            vec![ctx.s(&fieldname)],
        )?;
        if let Some(row) = rows.first() {
            if let Some(c) = row.get_item("Column_name")? {
                fieldname = c.extract()?;
            }
        }
        let label = meta
            .field(&fieldname)
            .and_then(|f| f.label.clone())
            .unwrap_or(fieldname);
        ctx.msgprint(&said(py, "{0} must be unique", &label)?)?;
        let args = (meta.name.as_str(), doc.name()?, e.value(py));
        raised_while(py, ctx.exc("UniqueValidationError", args), &e)
    };
    match build() {
        Ok(err) => err,
        Err(err) => err,
    }
}

/// `db_update` (:2928-2971).
fn db_update(ctx: &Ctx<'_>, doc: &Doc<'_>) -> PyResult<()> {
    let py = ctx.py;
    if doc.truthy("__islocal")? || !doc.truthy("name")? {
        doc.call0("db_insert")?;
        return Ok(());
    }
    let meta = doc_meta(ctx, doc)?;
    let d = doc.call_kw(
        "get_valid_dict",
        &[
            ("convert_dates_to_str", pybool(py, true)),
            ("ignore_nulls", pybool(py, false)),
            ("ignore_virtual", pybool(py, true)),
        ],
    )?;
    let name = to_val(&d.get_item("name")?).cstr();
    d.del_item("name")?;
    let mut sets = Vec::new();
    let mut values = Vec::new();
    for item in d.call_method0("items")?.try_iter()? {
        let item = item?;
        sets.push(format!("`{}`=%s", item.get_item(0)?.str()?));
        values.push(item.get_item(1)?);
    }
    values.push(pystr(py, &name));
    let query = format!(
        "UPDATE `tab{}`\n\t\t\t\tSET {} WHERE `name`=%s",
        meta.meta.name,
        sets.join(", ")
    );
    ctx.note(|| format!("[sequence] rust:doc::db_update {}", meta.meta.name));
    if let Err(e) = ctx.sql(&query, values) {
        if is_db_error(py, ctx.db()?.get(), &e, "DataError", 1406)
            || is_db_error(py, ctx.db()?.get(), &e, "OperationalError", 1406)
        {
            let msg = e.value(py).getattr("args")?.get_item(1)?.str()?.to_string();
            if let Some(column) = msg
                .split("column '")
                .nth(1)
                .and_then(|s| s.split('\'').next())
            {
                let label = meta
                    .meta
                    .field(column)
                    .and_then(|f| f.label.clone())
                    .unwrap_or_else(|| "None".into());
                return Err(ctx.throw_titled(
                    &fill(
                        py,
                        "The value of the field {0} is too long in the {1} document. To resolve this issue, please reduce the value length or change the {0} field Type to Long Text using customize form, and then try again.",
                        &[&bold(&label), &bold(&meta.meta.name)],
                    )?,
                    "ValidationError",
                    &fill(py, "Value Too Long", &[])?,
                ));
            }
        }
        let text = e
            .value(py)
            .getattr("args")
            .and_then(|a| a.get_item(1))
            .map(|m| m.to_string())
            .unwrap_or_default();
        if is_db_error(py, ctx.db()?.get(), &e, "IntegrityError", 1062)
            && text.contains("Duplicate")
        {
            return Err(unique_validation_error(ctx, doc, &meta.meta, e));
        }
        return Err(e);
    }
    Ok(())
}

/// `update_child_table` (:898-930).
fn update_child_table(ctx: &Ctx<'_>, doc: &Doc<'_>, fieldname: &str) -> PyResult<()> {
    let meta = doc_meta(ctx, doc)?;
    let Some(df) = meta.meta.field(fieldname) else {
        return Err(PyAttributeError::new_err(format!(
            "no table field {fieldname}"
        )));
    };
    if df.is_virtual {
        return Ok(());
    }
    let options = df.options.clone().unwrap_or_default();
    let rows = doc.rows(fieldname)?;
    let ignored = doc.flag_value("ignore_children_type")?;
    let ignored = ignored.is_truthy()? && ignored.contains(options.as_str())?;
    let child_virtual = ctx.target_flags(&options)?.is_some_and(|f| f.2);
    if !(ignored || child_virtual) {
        let mut existing = Vec::new();
        for row in &rows {
            if row.truthy("name")? && !row.is_new()? {
                existing.push(row.name()?);
            }
        }
        let mut query = format!(
            "DELETE FROM `tab{options}` WHERE `parent`=%s AND `parenttype`=%s AND `parentfield`=%s"
        );
        let mut params = vec![
            ctx.s(&doc.name()?.str()?.to_string()),
            ctx.s(&meta.meta.name),
            ctx.s(fieldname),
        ];
        if !existing.is_empty() {
            query.push_str(&format!(
                " AND `name` NOT IN ({})",
                vec!["%s"; existing.len()].join(",")
            ));
            params.extend(existing);
        }
        ctx.builder_sql(&query, params)?;
    }
    for d in rows {
        d.call0("db_update")?;
    }
    Ok(())
}

/// `run_post_save_methods` (:1774-1808).
fn run_post_save_methods(ctx: &Ctx<'_>, doc: &Doc<'_>) -> PyResult<()> {
    let action = parse_action(ctx, doc)?;
    let (events, back_links) = lifecycle::post_save_methods(action);
    for event in events {
        doc.call1("run_method", (*event,))?;
    }
    if back_links {
        doc.call0("check_no_back_links_exist")?;
    }
    if !(ctx.flag_on("in_import")? && doc.is_new()?) {
        doc.call0("clear_cache")?;
    }
    let notify = doc.flags()?.call_method1("get", ("notify_update", true))?;
    if notify.is_truthy()? {
        doc.call0("notify_update")?;
    }
    update_global_search(ctx, doc)?;
    doc.call0("save_version")?;
    doc.call1("run_method", ("on_change",))?;
    let saving = ctx.flag("currently_saving")?;
    let key = PyTuple::new(ctx.py, [pystr(ctx.py, &doc.doctype()?), doc.name()?])?;
    if saving.contains(&key)? {
        saving.call_method1("remove", (key,))?;
    }
    Ok(())
}

/// `update_global_search` (frappe:frappe/utils/global_search.py:244-289): the document's indexed
/// values pushed to the shared `global_search_queue`, which stock's scheduler drains
/// (sync_global_search, :373-441).
fn update_global_search(ctx: &Ctx<'_>, doc: &Doc<'_>) -> PyResult<()> {
    let conf = ctx.frappe.getattr("local")?.getattr("conf")?;
    if conf
        .call_method1("get", ("disable_global_search",))?
        .is_truthy()?
    {
        return Ok(());
    }
    let meta = doc_meta(ctx, doc)?;
    let m = &meta.meta;
    if doc.docstatus()? > 1
        || (m.field("enabled").is_some() && !doc.truthy("enabled")?)
        || doc.truthy("disabled")?
    {
        return Ok(());
    }
    let py = ctx.py;
    let re = py.module("re")?;
    // `get_formatted_value(value, field)` (global_search.py:358-370).
    let formatted =
        |value: &Bound<'_, PyAny>, fieldtype: &str, label: &Bound<'_, PyAny>| -> PyResult<String> {
            let mut value = value.clone();
            if fieldtype == "Text" || fieldtype == "Text Editor" {
                let decoded = ctx.frappe.getattr("safe_decode")?.call1((&value,))?;
                let unescaped = py.module("html")?.call_method1("unescape", (decoded,))?;
                let stripped = re
                    .call_method1(
                        "subn",
                        (r"(?s)<[\s]*(script|style).*?</\1>", "", unescaped.str()?),
                    )?
                    .get_item(0)?;
                value = crate::utils::s(py, " ")
                    .call_method1("join", (stripped.call_method0("split")?,))?;
            }
            let tags = re.call_method1("sub", (r"\<[^>]*\>", "", value.str()?))?;
            label.add(" : ")?.add(tags)?.extract()
        };
    // `get_global_search_fields` (frappe:frappe/model/meta.py:247-253), with their values.
    let collect =
        |m: &DocMeta, d: &Doc<'_>, out: &mut Vec<String>, skip_tables: bool| -> PyResult<()> {
            let mut fields: Vec<(String, String, Bound<'_, PyAny>)> = Vec::new();
            for f in &m.fields {
                if f.in_global_search
                    && !frappe_core::meta::NO_VALUE_FIELDS.contains(&f.fieldtype.as_str())
                {
                    let label = match &f.label {
                        Some(l) => crate::utils::s(py, l),
                        None => none(py),
                    };
                    fields.push((f.fieldname.clone(), f.fieldtype.clone(), label));
                }
            }
            if m.show_name_in_global_search {
                fields.push(("name".into(), "Data".into(), crate::utils::s(py, "Name")));
            }
            for (fieldname, fieldtype, label) in fields {
                if skip_tables && ["Table", "Table MultiSelect"].contains(&fieldtype.as_str()) {
                    continue;
                }
                let value = d.get(&fieldname)?;
                if value.is_truthy()? {
                    out.push(formatted(&value, &fieldtype, &label)?);
                }
            }
            Ok(())
        };
    let mut content = Vec::new();
    collect(m, doc, &mut content, true)?;
    for t in m.table_fields(false) {
        let child = ctx.meta(t.options.as_deref().unwrap_or(""))?;
        for d in doc.rows(&t.fieldname)? {
            if d.get("parent")?.eq(doc.name()?)? {
                collect(&child.meta, &d, &mut content, false)?;
            }
        }
    }
    if !content.is_empty() {
        let pymeta = ctx.frappe.getattr("get_meta")?.call1((m.name.as_str(),))?;
        if doc.0.hasattr("is_website_published")?
            && pymeta.getattr("allow_guest_to_view")?.is_truthy()?
        {
            return Err(ctx.not_built("global search of a website-published document", &m.name));
        }
        let title = ctx
            .frappe
            .getattr("utils")?
            .getattr("cstr")?
            .call1((doc.call0("get_title")?,))?;
        let title: String = title.extract()?;
        let varchar_len: usize = ctx
            .frappe
            .getattr("db")?
            .getattr("VARCHAR_LEN")?
            .call_method0("__int__")?
            .extract()?;
        let title: String = title.chars().take(varchar_len).collect();
        let value = PyDict::new(py);
        value.set_item("doctype", doc.doctype()?)?;
        value.set_item("name", doc.name()?)?;
        value.set_item("content", content.join(" ||| "))?;
        value.set_item("published", 0)?;
        value.set_item("title", title)?;
        value.set_item("route", doc.get("route")?)?;
        let dumped = py.module("json")?.call_method1("dumps", (value,))?;
        // `sync_value_in_queue` (:444-451): the shared `global_search_queue` list (decision
        // 0005, batch 5b amendment).
        crate::cache::lpush(py, "global_search_queue", &dumped).map_err(|e| {
            if e.is_instance_of::<pyo3::exceptions::PyConnectionError>(py) {
                ctx.not_built("global search without Redis (sync_value)", &m.name)
            } else {
                e
            }
        })?;
    }
    Ok(())
}

/// `save_version` (:1919-1943).
fn save_version(ctx: &Ctx<'_>, doc: &Doc<'_>) -> PyResult<()> {
    let meta = doc_meta(ctx, doc)?;
    let before = doc
        .0
        .getattr_opt("_doc_before_save")?
        .filter(|b| !b.is_none());
    if !meta.meta.track_changes
        || meta.meta.name == "Version"
        || doc.flag("ignore_version")?
        || ctx.flag_on("in_install")?
        || (before.is_none() && ctx.flag_on("in_patch")?)
    {
        return Ok(());
    }
    crate::version::save_version_tail(ctx.py, &doc.0, before)
}

/// `check_if_locked` (:768-792) with `is_locked` (:481-489) and `get_signature` (:2152-2154).
fn check_if_locked(ctx: &Ctx<'_>, doc: &Doc<'_>) -> PyResult<()> {
    if !doc.truthy("creation")? {
        return Ok(());
    }
    let signature = format!("{}:{}", doc.doctype()?, doc.name()?.str()?);
    let digest: String = ctx
        .py
        .module("hashlib")?
        .getattr("sha224")?
        .call1((signature.into_bytes(),))?
        .call_method0("hexdigest")?
        .extract()?;
    let site_path: String = ctx
        .frappe
        .getattr("local")?
        .getattr("site_path")?
        .extract()?;
    let path = std::path::Path::new(&site_path)
        .join("locks")
        .join(format!("{}.lock", digest.to_lowercase()));
    if path.exists() && doc.0.getattr("is_locked")?.is_truthy()? {
        return Err(crate::bulk_update::locked_error(ctx.py, &doc.0)?);
    }
    Ok(())
}

/// `Document.has_value_changed` (frappe:frappe/model/document.py:941-960): the field's value now
/// against the document read before the save, a date or time compared as one; True without that
/// document (an insert).
#[pyfunction]
fn doc_has_value_changed(doc: &Bound<'_, PyAny>, fieldname: &Bound<'_, PyAny>) -> PyResult<bool> {
    let py = doc.py();
    let before = doc.call_method0("get_doc_before_save")?;
    if !before.is_truthy()? {
        return Ok(true);
    }
    let old = before.call_method1("get", (fieldname,))?;
    let mut now = doc.call_method1("get", (fieldname,))?;
    let datetime = py.module("datetime")?;
    for (class, cast) in [
        ("datetime", "get_datetime"),
        ("date", "getdate"),
        ("timedelta", "get_timedelta"),
    ] {
        if old.is_instance(&datetime.getattr(class)?)? {
            now = py.module("frappe.utils")?.getattr(cast)?.call1((now,))?;
            break;
        }
    }
    old.ne(now)
}

/// `Document.get_value_before_save` (frappe:frappe/model/document.py:962-972).
#[pyfunction]
fn doc_get_value_before_save<'py>(
    doc: &Bound<'py, PyAny>,
    fieldname: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyAny>> {
    let before = doc.call_method0("get_doc_before_save")?;
    if !before.is_truthy()? {
        return Ok(doc.py().None().into_bound(doc.py()));
    }
    before.call_method1("get", (fieldname,))
}

pub fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_function(wrap_pyfunction!(doc_has_value_changed, module)?)?;
    module.add_function(wrap_pyfunction!(doc_get_value_before_save, module)?)?;
    module.add_function(wrap_pyfunction!(run_action, module)?)?;
    module.add_function(wrap_pyfunction!(run_method, module)?)?;
    module.add_function(wrap_pyfunction!(kernel, module)?)?;
    module.add_function(wrap_pyfunction!(new_doc_template, module)?)?;
    Ok(())
}

/// `Document.notify_update` (frappe:frappe/model/document.py:1824-1844): realtime `doc_update`
/// to the document's room and `list_update` to the DocType's, both after commit, through
/// `frappe.publish_realtime` (built in batch 4b; it was skipped before).
fn notify_update(ctx: &Ctx<'_>, doc: &Doc<'_>) -> PyResult<()> {
    let py = ctx.py;
    for flag in ["in_import", "in_patch", "in_migrate", "in_install"] {
        if ctx.flag_on(flag)? {
            return Ok(());
        }
    }
    let publish = ctx.frappe.getattr("publish_realtime")?;
    let data = PyDict::new(py);
    data.set_item("modified", doc.get("modified")?)?;
    data.set_item("doctype", doc.get("doctype")?)?;
    data.set_item("name", doc.get("name")?)?;
    publish.call(
        ("doc_update", data),
        Some(&kwargs(
            py,
            &[
                ("doctype", doc.get("doctype")?),
                ("docname", doc.get("name")?),
                ("after_commit", PyBool::new(py, true).to_owned().into_any()),
            ],
        )?),
    )?;
    let meta = doc.0.getattr("meta")?;
    let flag = |k: &str| -> PyResult<bool> { meta.call_method1("get", (k,))?.is_truthy() };
    if !flag("read_only")? && !flag("issingle")? && !flag("istable")? {
        let data = PyDict::new(py);
        data.set_item("doctype", doc.get("doctype")?)?;
        data.set_item("name", doc.get("name")?)?;
        data.set_item("user", ctx.frappe.getattr("session")?.getattr("user")?)?;
        publish.call(
            ("list_update", data),
            Some(&kwargs(
                py,
                &[("after_commit", PyBool::new(py, true).to_owned().into_any())],
            )?),
        )?;
    }
    Ok(())
}

/// `_set_amended_name` (frappe:frappe/model/naming.py:560-578): the Amended Document Naming
/// Settings rule of the DocType, else Document Naming Settings' default; "Default Naming" leaves
/// the name to the DocType's own rule, otherwise `{amended_from}-1`, or the next number when the
/// amended document was itself an amendment.
fn set_amended_name(ctx: &Ctx<'_>, doc: &Doc<'_>) -> PyResult<()> {
    let py = ctx.py;
    let db = ctx.frappe.getattr("db")?;
    let filters = PyDict::new(py);
    filters.set_item("document_type", doc.get("doctype")?)?;
    let mut rule = db.call_method(
        "get_value",
        ("Amended Document Naming Settings", filters, "action"),
        Some(&kwargs(py, &[("cache", pybool(py, true))])?),
    )?;
    if !rule.is_truthy()? {
        rule = ctx.frappe.call_method1(
            "get_single_value",
            ("Document Naming Settings", "default_amend_naming"),
        )?;
    }
    if rule.extract::<String>().ok().as_deref() == Some("Default Naming") {
        return Ok(());
    }
    let amended_from: String = doc.get("amended_from")?.str()?.to_string();
    let mut am_id: i64 = 1;
    let mut am_prefix = amended_from.clone();
    if db
        .call_method1(
            "get_value",
            (doc.get("doctype")?, &amended_from, "amended_from"),
        )?
        .is_truthy()?
    {
        let (prefix, last) = frappe_core::model::amended_name_parts(&amended_from);
        am_id = py
            .module("frappe.utils")?
            .call_method1("cint", (last,))?
            .extract::<i64>()?
            + 1;
        am_prefix = prefix.to_string();
    }
    doc.set("name", format!("{am_prefix}-{am_id}"))?;
    Ok(())
}

/// `Document.validate_amended_from` (frappe:frappe/model/document.py:861-866): the amended
/// document must be cancelled.
fn validate_amended_from(ctx: &Ctx<'_>, doc: &Doc<'_>, doctype: &str) -> PyResult<()> {
    let py = ctx.py;
    let amended_from = doc.get("amended_from")?;
    let status = ctx
        .frappe
        .getattr("db")?
        .call_method1("get_value", (doctype, &amended_from, "docstatus"))?;
    if !crate::links::py_eq(&status, &pyint(py, 2))? {
        let link = py
            .module("frappe.utils")?
            .call_method1("get_link_to_form", (doctype, &amended_from))?;
        let message = crate::utils::tr(
            py,
            &pystr(py, "{0} cannot be amended because it is not cancelled. Please cancel the document before creating an amendment."),
        )?
        .call_method1("format", (link,))?;
        let title = crate::utils::tr(py, &pystr(py, "Amendment Not Allowed"))?;
        return Err(crate::utils::throw(
            py,
            &message.str()?.to_string(),
            None,
            Some(&title.str()?.to_string()),
        ));
    }
    Ok(())
}

/// `Document.copy_attachments_from_amended_from` (frappe:frappe/model/document.py:868-886):
/// stock's `get_attachments` read (frappe:frappe/desk/form/load.py:191-205); copying a File
/// needs the File controller, which RFrappe does not build, so an amendment with attachments
/// fails visibly.
fn copy_attachments_from_amended_from(ctx: &Ctx<'_>, doc: &Doc<'_>, doctype: &str) -> PyResult<()> {
    let py = ctx.py;
    let filters = PyDict::new(py);
    filters.set_item("attached_to_name", doc.get("amended_from")?.str()?)?;
    filters.set_item("attached_to_doctype", doctype)?;
    let fields = PyList::new(
        py,
        [
            "name",
            "file_name",
            "file_url",
            "file_type",
            "file_size",
            "is_private",
            "attached_to_field",
            "folder",
        ],
    )?;
    let rows = ctx.frappe.call_method(
        "get_all",
        ("File",),
        Some(&kwargs(
            py,
            &[
                ("fields", fields.into_any()),
                ("filters", filters.into_any()),
            ],
        )?),
    )?;
    if rows.is_truthy()? {
        return Err(ctx.not_built("copying attachments of an amended document (File)", doctype));
    }
    Ok(())
}
