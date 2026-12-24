//! BOT-03 batch 5b: assignments and what they write. `frappe.desk.form.assign_to`
//! (frappe:frappe/desk/form/assign_to.py), the ToDo controller (frappe:frappe/desk/doctype/todo/
//! todo.py:40-141), the Notification Log controller and helpers (frappe:frappe/desk/doctype/
//! notification_log/notification_log.py), Notification Settings' on_update and readers
//! (frappe:frappe/desk/doctype/notification_settings/notification_settings.py:35-98), sharing
//! (`add_docshare`, `validate_user_access` and their helpers, frappe:frappe/share.py:50-302;
//! the DocShare controller, frappe:frappe/core/doctype/docshare/docshare.py) and following
//! (`_follow_document`, frappe:frappe/desk/form/document_follow.py:28-79, 269-272).
//!
//! The Python modules keep stock's names and annotations; each function is one call into a kernel
//! here. Where stock calls a function of its own module by name (`_add`, `set_status`,
//! `notify_assignment`, the names a module imports), the kernel looks the name up on the module,
//! so a replaced attribute is called as in stock. Sending a notification email is not built: a
//! Notification Log whose recipient would be emailed fails visibly.

use crate::imports::Modules;
use crate::qb::RunQuery;
use crate::utils::{frappe, kw, local, not_built, s, R};
use pyo3::exceptions::PyException;
use pyo3::prelude::*;
use pyo3::types::{PyDict, PyList, PySet, PyString, PyTuple};
use pyo3::IntoPyObjectExt;

pub(crate) const ASSIGN_TO: &str = "frappe.desk.form.assign_to";
const NOTIFICATION_LOG: &str = "frappe.desk.doctype.notification_log.notification_log";
const NOTIFICATION_SETTINGS: &str =
    "frappe.desk.doctype.notification_settings.notification_settings";
const SHARE: &str = "frappe.share";

// ---- plumbing ------------------------------------------------------------------------------------

pub(crate) fn o<'py>(py: Python<'py>, v: impl IntoPyObjectExt<'py>) -> R<'py> {
    v.into_bound_py_any(py)
}

pub(crate) fn none(py: Python<'_>) -> Bound<'_, PyAny> {
    py.None().into_bound(py)
}

pub(crate) fn db(py: Python<'_>) -> R<'_> {
    frappe(py)?.getattr("db")
}

pub(crate) fn session_user(py: Python<'_>) -> R<'_> {
    local(py)?.getattr("session")?.getattr("user")
}

/// `module.name`: a function stock calls by its module-level name.
pub(crate) fn mattr<'py>(py: Python<'py>, module: &str, name: &str) -> R<'py> {
    py.module(module)?.getattr(name)
}

/// `frappe._(msg)`.
pub(crate) fn tr<'py>(py: Python<'py>, msg: &str) -> R<'py> {
    frappe(py)?.getattr("_")?.call1((msg,))
}

/// `frappe._(msg, lang=lang)`.
fn tr_lang<'py>(py: Python<'py>, msg: &Bound<'py, PyAny>, lang: &Bound<'py, PyAny>) -> R<'py> {
    frappe(py)?
        .getattr("_")?
        .call((msg,), Some(&kw(py, &[("lang", lang.clone())])?))
}

pub(crate) fn bold<'py>(py: Python<'py>, v: &Bound<'py, PyAny>) -> R<'py> {
    frappe(py)?.getattr("bold")?.call1((v,))
}

/// `isinstance(e, frappe.<name>)`.
pub(crate) fn is_exc(py: Python<'_>, e: &PyErr, name: &str) -> PyResult<bool> {
    e.value(py).is_instance(&frappe(py)?.getattr(name)?)
}

/// `frappe.throw(msg, exc, title=title)`, always an error.
pub(crate) fn throw(
    py: Python<'_>,
    msg: &Bound<'_, PyAny>,
    exc: Option<&str>,
    title: Option<Bound<'_, PyAny>>,
) -> PyErr {
    let call = || -> PyResult<()> {
        let f = frappe(py)?;
        let kwargs = PyDict::new(py);
        if let Some(exc) = exc {
            kwargs.set_item("exc", f.getattr(exc)?)?;
        }
        if let Some(title) = title {
            kwargs.set_item("title", title)?;
        }
        f.getattr("throw")?.call((msg,), Some(&kwargs))?;
        Ok(())
    };
    match call() {
        Ok(()) => pyo3::exceptions::PyRuntimeError::new_err("frappe.throw returned"),
        Err(e) => e,
    }
}

fn get<'py>(obj: &Bound<'py, PyAny>, key: &str) -> R<'py> {
    obj.call_method1("get", (key,))
}

fn get_or<'py>(obj: &Bound<'py, PyAny>, key: &str, default: Bound<'py, PyAny>) -> R<'py> {
    obj.call_method1("get", (key, default))
}

fn truthy_or_form_dict<'py>(py: Python<'py>, args: Option<Bound<'py, PyAny>>) -> R<'py> {
    match args {
        Some(a) if a.is_truthy()? => Ok(a),
        _ => local(py)?.getattr("form_dict"),
    }
}

fn not_in_closed(py: Python<'_>, as_list: bool) -> R<'_> {
    let statuses = if as_list {
        PyList::new(py, ["Cancelled", "Closed"])?.into_any()
    } else {
        PyTuple::new(py, ["Cancelled", "Closed"])?.into_any()
    };
    Ok(PyTuple::new(py, [s(py, "not in"), statuses])?.into_any())
}

pub(crate) fn b(py: Python<'_>, v: bool) -> Bound<'_, PyAny> {
    pyo3::types::PyBool::new(py, v).to_owned().into_any()
}

// ---- frappe.desk.form.assign_to ------------------------------------------------------------------

/// `get(args=None)` (assign_to.py:27-41).
#[pyfunction]
#[pyo3(signature = (args=None))]
fn assign_get<'py>(py: Python<'py>, args: Option<Bound<'py, PyAny>>) -> R<'py> {
    let args = truthy_or_form_dict(py, args)?;
    let filters = PyDict::new(py);
    filters.set_item("reference_type", get(&args, "doctype")?)?;
    filters.set_item("reference_name", get(&args, "name")?)?;
    filters.set_item("status", not_in_closed(py, false)?)?;
    frappe(py)?.getattr("get_all")?.call(
        ("ToDo",),
        Some(&kw(
            py,
            &[
                (
                    "fields",
                    PyList::new(py, ["allocated_to as owner", "name"])?.into_any(),
                ),
                ("filters", filters.into_any()),
                ("limit", o(py, 5)?),
            ],
        )?),
    )
}

/// `add(args)` (assign_to.py:44-60).
#[pyfunction]
#[pyo3(signature = (args=None))]
fn assign_add<'py>(py: Python<'py>, args: Option<Bound<'py, PyAny>>) -> R<'py> {
    let validate =
        mattr(py, ASSIGN_TO, "is_endpoint_call")?.call1((format!("{ASSIGN_TO}.add"),))?;
    mattr(py, ASSIGN_TO, "_add")?.call(
        (args,),
        Some(&kw(
            py,
            &[
                ("ignore_permissions", b(py, false)),
                ("validate_assignees", validate),
            ],
        )?),
    )
}

/// `is_endpoint_call(method)` (assign_to.py:63-69): the request's path's last segment or
/// `form_dict.cmd`.
#[pyfunction]
fn assign_is_endpoint_call(py: Python<'_>, method: Bound<'_, PyAny>) -> PyResult<bool> {
    let request = local(py)?
        .getattr_opt("request")?
        .unwrap_or_else(|| none(py));
    if !request.is_truthy()? {
        return Ok(false);
    }
    let last = request
        .getattr("path")?
        .call_method1("removesuffix", ("/",))?
        .call_method1("rpartition", ("/",))?
        .get_item(2)?;
    let cmd = frappe(py)?.getattr("form_dict")?.getattr("cmd")?;
    PySet::new(py, [last, cmd])?.contains(method)
}

/// `_add(args, *, ignore_permissions, validate_assignees)` (assign_to.py:72-161).
#[pyfunction]
fn assign_private_add<'py>(
    py: Python<'py>,
    args: Option<Bound<'py, PyAny>>,
    ignore_permissions: bool,
    validate_assignees: Bound<'py, PyAny>,
) -> R<'py> {
    let f = frappe(py)?;
    let args = truthy_or_form_dict(py, args)?;
    let mut duplicates: Vec<Bound<'py, PyAny>> = Vec::new();
    let mut shared: Vec<Bound<'py, PyAny>> = Vec::new();
    let assignees = f
        .getattr("parse_json")?
        .call1((get(&args, "assign_to")?,))?;
    for assign_to in assignees.try_iter()? {
        let assign_to = assign_to?;
        let filters = PyDict::new(py);
        filters.set_item("reference_type", args.get_item("doctype")?)?;
        filters.set_item("reference_name", args.get_item("name")?)?;
        filters.set_item("status", "Open")?;
        filters.set_item("allocated_to", &assign_to)?;
        if !ignore_permissions {
            f.getattr("get_doc")?
                .call1((args.get_item("doctype")?, args.get_item("name")?))?
                .call_method0("check_permission")?;
        }
        if validate_assignees.is_truthy()? {
            mattr(py, SHARE, "validate_user_access")?
                .call1((&assign_to, tr(py, "Allocated To")?))?;
        }
        let existing = f.getattr("get_all")?.call(
            ("ToDo",),
            Some(&kw(py, &[("filters", filters.into_any())])?),
        )?;
        if existing.is_truthy()? {
            duplicates.push(assign_to);
            continue;
        }
        let description = get(&args, "description")?;
        let description = if description.is_truthy()? {
            description
        } else {
            s(py, "")
        };
        let has_content = mattr(py, ASSIGN_TO, "strip_html")?
            .call1((&description,))?
            .is_truthy()?
            || description.contains("<img")?;
        if !has_content {
            let text = tr(py, "Assignment for {0} {1}")?.call_method1(
                "format",
                (args.get_item("doctype")?, args.get_item("name")?),
            )?;
            args.set_item("description", text)?;
        }
        let todo = PyDict::new(py);
        todo.set_item("doctype", "ToDo")?;
        todo.set_item("allocated_to", &assign_to)?;
        todo.set_item("reference_type", args.get_item("doctype")?)?;
        todo.set_item("reference_name", args.get_item("name")?.str()?)?;
        todo.set_item("description", get(&args, "description")?)?;
        todo.set_item("priority", get_or(&args, "priority", s(py, "Medium"))?)?;
        todo.set_item("status", "Open")?;
        let today = py.module("frappe.utils")?.getattr("nowdate")?.call0()?;
        todo.set_item("date", get_or(&args, "date", today)?)?;
        todo.set_item(
            "assigned_by",
            get_or(&args, "assigned_by", session_user(py)?)?,
        )?;
        todo.set_item("assignment_rule", get(&args, "assignment_rule")?)?;
        let d = f.getattr("get_doc")?.call1((todo,))?.call_method(
            "insert",
            (),
            Some(&kw(py, &[("ignore_permissions", b(py, true))])?),
        )?;
        // set assigned_to if field exists (:117-119)
        if f.getattr("get_meta")?
            .call1((args.get_item("doctype")?,))?
            .call_method1("get_field", ("assigned_to",))?
            .is_truthy()?
        {
            db(py)?.call_method1(
                "set_value",
                (
                    args.get_item("doctype")?,
                    args.get_item("name")?,
                    "assigned_to",
                    &assign_to,
                ),
            )?;
        }
        let doc = f
            .getattr("get_doc")?
            .call1((args.get_item("doctype")?, args.get_item("name")?))?;
        // if assignee does not have permissions, share or inform (:123-135)
        let permitted = f.getattr("has_permission")?.call(
            (),
            Some(&kw(
                py,
                &[("doc", doc.clone()), ("user", assign_to.clone())],
            )?),
        )?;
        if !permitted.is_truthy()? {
            if f.getattr("get_system_settings")?
                .call1(("disable_document_sharing",))?
                .is_truthy()?
            {
                let who = bold(
                    py,
                    &mattr(py, ASSIGN_TO, "get_user_display_id")?.call1((&assign_to,))?,
                )?;
                let msg = tr(py, "User {0} is not permitted to access this document.")?
                    .call_method1("format", (who,))?;
                let msg = msg.add(s(py, "<br>"))?.add(tr(
                    py,
                    "As document sharing is disabled, please give them the required permissions before assigning.",
                )?)?;
                return Err(throw(py, &msg, None, Some(tr(py, "Missing Permission")?)));
            }
            mattr(py, SHARE, "add_docshare")?.call1((
                doc.getattr("doctype")?,
                doc.getattr("name")?.str()?,
                &assign_to,
            ))?;
            shared.push(assign_to.clone());
        }
        // make this document followed by assigned user (:137-139)
        if f.getattr("get_cached_value")?
            .call1(("User", &assign_to, "follow_assigned_documents"))?
            .is_truthy()?
        {
            mattr(py, ASSIGN_TO, "_follow_document")?.call1((
                args.get_item("doctype")?,
                args.get_item("name")?,
                &assign_to,
            ))?;
        }
        mattr(py, ASSIGN_TO, "notify_assignment")?.call(
            (
                d.getattr("assigned_by")?,
                d.getattr("allocated_to")?,
                d.getattr("reference_type")?,
                d.getattr("reference_name")?,
            ),
            Some(&kw(
                py,
                &[
                    ("action", s(py, "ASSIGN")),
                    ("description", get(&args, "description")?),
                ],
            )?),
        )?;
    }
    for (users, msg) in [
        (
            &shared,
            "Shared with the following Users with Read access:{0}",
        ),
        (&duplicates, "Already in the following Users ToDo list:{0}"),
    ] {
        if users.is_empty() {
            continue;
        }
        let user_list = mattr(py, ASSIGN_TO, "format_message_for_assign_to")?
            .call1((PyList::new(py, users.iter())?,))?;
        let text = tr(py, msg)?.call_method(
            "format",
            (user_list,),
            Some(&kw(py, &[("alert", b(py, true))])?),
        )?;
        f.getattr("msgprint")?.call1((text,))?;
    }
    mattr(py, ASSIGN_TO, "get")?.call1((args,))
}

/// `add_multiple(args)` (assign_to.py:164-173).
#[pyfunction]
#[pyo3(signature = (args=None))]
fn assign_add_multiple<'py>(py: Python<'py>, args: Option<Bound<'py, PyAny>>) -> R<'py> {
    let args = truthy_or_form_dict(py, args)?;
    let names = py
        .module("json")?
        .call_method1("loads", (args.get_item("name")?,))?;
    let add = mattr(py, ASSIGN_TO, "_add")?;
    for docname in names.try_iter()? {
        let update = PyDict::new(py);
        update.set_item("name", docname?)?;
        args.call_method1("update", (update,))?;
        add.call(
            (&args,),
            Some(&kw(
                py,
                &[
                    ("ignore_permissions", b(py, false)),
                    ("validate_assignees", b(py, true)),
                ],
            )?),
        )?;
    }
    Ok(none(py))
}

/// The ToDos of a reference as `close_all_assignments` and `clear` read them.
fn assignments_of<'py>(
    py: Python<'py>,
    doctype: &Bound<'py, PyAny>,
    name: &Bound<'py, PyAny>,
    open_only: bool,
) -> R<'py> {
    let filters = PyDict::new(py);
    filters.set_item("reference_type", doctype)?;
    filters.set_item("reference_name", name)?;
    if open_only {
        filters.set_item("status", not_in_closed(py, true)?)?;
    }
    frappe(py)?.getattr("get_all")?.call(
        ("ToDo",),
        Some(&kw(
            py,
            &[
                (
                    "fields",
                    PyList::new(py, ["allocated_to", "name"])?.into_any(),
                ),
                ("filters", filters.into_any()),
            ],
        )?),
    )
}

fn set_each_status<'py>(
    py: Python<'py>,
    doctype: &Bound<'py, PyAny>,
    name: &Bound<'py, PyAny>,
    assignments: &Bound<'py, PyAny>,
    status: &str,
    ignore_permissions: &Bound<'py, PyAny>,
) -> PyResult<()> {
    let set_status = mattr(py, ASSIGN_TO, "set_status")?;
    for a in assignments.try_iter()? {
        let a = a?;
        set_status.call(
            (doctype, name),
            Some(&kw(
                py,
                &[
                    ("todo", a.getattr("name")?),
                    ("assign_to", a.getattr("allocated_to")?),
                    ("status", s(py, status)),
                    ("ignore_permissions", ignore_permissions.clone()),
                ],
            )?),
        )?;
    }
    Ok(())
}

/// `close_all_assignments(doctype, name, ignore_permissions=False)` (assign_to.py:176-195).
#[pyfunction]
fn assign_close_all_assignments<'py>(
    py: Python<'py>,
    doctype: Bound<'py, PyAny>,
    name: Bound<'py, PyAny>,
    ignore_permissions: Bound<'py, PyAny>,
) -> PyResult<bool> {
    let assignments = assignments_of(py, &doctype, &name, true)?;
    if !assignments.is_truthy()? {
        return Ok(false);
    }
    set_each_status(
        py,
        &doctype,
        &name,
        &assignments,
        "Closed",
        &ignore_permissions,
    )?;
    Ok(true)
}

/// `clear(doctype, name, ignore_permissions=False)` (assign_to.py:282-304).
#[pyfunction]
fn assign_clear<'py>(
    py: Python<'py>,
    doctype: Bound<'py, PyAny>,
    name: Bound<'py, PyAny>,
    ignore_permissions: Bound<'py, PyAny>,
) -> PyResult<bool> {
    let assignments = assignments_of(py, &doctype, &name, false)?;
    if !assignments.is_truthy()? {
        return Ok(false);
    }
    set_each_status(
        py,
        &doctype,
        &name,
        &assignments,
        "Cancelled",
        &ignore_permissions,
    )?;
    Ok(true)
}

/// `remove(doctype, name, assign_to)` (assign_to.py:198-200).
#[pyfunction]
fn assign_remove<'py>(
    py: Python<'py>,
    doctype: Bound<'py, PyAny>,
    name: Bound<'py, PyAny>,
    assign_to: Bound<'py, PyAny>,
) -> R<'py> {
    mattr(py, ASSIGN_TO, "_remove")?.call(
        (doctype, name, assign_to),
        Some(&kw(py, &[("ignore_permissions", b(py, false))])?),
    )
}

/// `_remove(doctype, name, assign_to, ignore_permissions=False)` (assign_to.py:203-204).
#[pyfunction]
fn assign_private_remove<'py>(
    py: Python<'py>,
    doctype: Bound<'py, PyAny>,
    name: Bound<'py, PyAny>,
    assign_to: Bound<'py, PyAny>,
    ignore_permissions: Bound<'py, PyAny>,
) -> R<'py> {
    mattr(py, ASSIGN_TO, "set_status")?.call(
        (doctype, name, "", assign_to),
        Some(&kw(
            py,
            &[
                ("status", s(py, "Cancelled")),
                ("ignore_permissions", ignore_permissions),
            ],
        )?),
    )
}

/// `remove_multiple(doctype, names)` (assign_to.py:207-218).
#[pyfunction]
fn assign_remove_multiple<'py>(
    py: Python<'py>,
    doctype: Bound<'py, PyAny>,
    names: Bound<'py, PyAny>,
) -> R<'py> {
    let names = py.module("json")?.call_method1("loads", (names,))?;
    let get_fn = mattr(py, ASSIGN_TO, "get")?;
    for name in names.try_iter()? {
        let name = name?;
        let a = PyDict::new(py);
        a.set_item("doctype", &doctype)?;
        a.set_item("name", &name)?;
        let assignments = get_fn.call1((a,))?;
        if !assignments.is_truthy()? {
            continue;
        }
        for assignment in assignments.try_iter()? {
            mattr(py, ASSIGN_TO, "remove")?.call1((
                &doctype,
                &name,
                get(&assignment?, "owner")?,
            ))?;
        }
    }
    Ok(none(py))
}

/// `close(doctype, name, assign_to)` (assign_to.py:221-226).
#[pyfunction]
fn assign_close<'py>(
    py: Python<'py>,
    doctype: Bound<'py, PyAny>,
    name: Bound<'py, PyAny>,
    assign_to: Bound<'py, PyAny>,
) -> R<'py> {
    if assign_to.ne(session_user(py)?)? {
        return Err(throw(
            py,
            &tr(py, "Only the assignee can complete this to-do.")?,
            None,
            None,
        ));
    }
    mattr(py, ASSIGN_TO, "set_status")?.call(
        (doctype, name, "", assign_to),
        Some(&kw(
            py,
            &[
                ("status", s(py, "Closed")),
                ("ignore_permissions", b(py, false)),
            ],
        )?),
    )
}

/// `set_status(doctype, name, todo, assign_to, status, ignore_permissions)` (assign_to.py:229-258).
#[pyfunction]
fn assign_set_status<'py>(
    py: Python<'py>,
    doctype: Bound<'py, PyAny>,
    name: Bound<'py, PyAny>,
    todo: Bound<'py, PyAny>,
    assign_to: Bound<'py, PyAny>,
    status: Bound<'py, PyAny>,
    ignore_permissions: Bound<'py, PyAny>,
) -> R<'py> {
    let f = frappe(py)?;
    if !ignore_permissions.is_truthy()? {
        f.getattr("get_doc")?
            .call1((&doctype, &name))?
            .call_method0("check_permission")?;
    }
    let mut assign_to = assign_to;
    let body = |assign_to: &mut Bound<'py, PyAny>| -> PyResult<()> {
        let mut todo = todo.clone();
        if !todo.is_truthy()? {
            let filters = PyDict::new(py);
            filters.set_item("reference_type", &doctype)?;
            filters.set_item("reference_name", &name)?;
            filters.set_item("allocated_to", &*assign_to)?;
            filters.set_item("status", PyTuple::new(py, [s(py, "!="), status.clone()])?)?;
            todo = db(py)?.call_method1("get_value", ("ToDo", filters))?;
        }
        if todo.is_truthy()? {
            let todo = f.getattr("get_doc")?.call1(("ToDo", todo))?;
            todo.setattr("status", &status)?;
            todo.call_method(
                "save",
                (),
                Some(&kw(py, &[("ignore_permissions", b(py, true))])?),
            )?;
            *assign_to = todo.getattr("allocated_to")?;
            mattr(py, ASSIGN_TO, "notify_assignment")?.call1((
                todo.getattr("assigned_by")?,
                todo.getattr("allocated_to")?,
                todo.getattr("reference_type")?,
                todo.getattr("reference_name")?,
            ))?;
        }
        Ok(())
    };
    match body(&mut assign_to) {
        Ok(()) => {}
        Err(e) if is_exc(py, &e, "DoesNotExistError")? => {}
        Err(e) => return Err(e),
    }
    if PyTuple::new(py, ["Cancelled", "Closed"])?.contains(&status)? {
        mattr(py, ASSIGN_TO, "reassign_assigned_to")?.call1((&doctype, &name, &assign_to))?;
    }
    let a = PyDict::new(py);
    a.set_item("doctype", &doctype)?;
    a.set_item("name", &name)?;
    mattr(py, ASSIGN_TO, "get")?.call1((a,))
}

/// `reassign_assigned_to(doctype, name, removed_user)` (assign_to.py:261-279).
#[pyfunction]
fn assign_reassign_assigned_to<'py>(
    py: Python<'py>,
    doctype: Bound<'py, PyAny>,
    name: Bound<'py, PyAny>,
    removed_user: Bound<'py, PyAny>,
) -> PyResult<()> {
    let f = frappe(py)?;
    if !f
        .getattr("get_meta")?
        .call1((&doctype,))?
        .call_method1("get_field", ("assigned_to",))?
        .is_truthy()?
    {
        return Ok(());
    }
    if !removed_user.is_truthy()?
        || db(py)?
            .call_method1("get_value", (&doctype, &name, "assigned_to"))?
            .ne(&removed_user)?
    {
        return Ok(());
    }
    let filters = PyDict::new(py);
    filters.set_item("reference_type", &doctype)?;
    filters.set_item("reference_name", name.str()?)?;
    filters.set_item("status", not_in_closed(py, false)?)?;
    filters.set_item("allocated_to", PyTuple::new(py, ["is", "set"])?)?;
    let next = db(py)?.call_method(
        "get_value",
        ("ToDo", filters, "allocated_to"),
        Some(&kw(py, &[("order_by", s(py, "creation asc"))])?),
    )?;
    db(py)?.call_method1("set_value", (&doctype, &name, "assigned_to", next))?;
    Ok(())
}

/// `notify_assignment(assigned_by, allocated_to, doc_type, doc_name, action, description)`
/// (assign_to.py:307-346).
#[pyfunction]
fn assign_notify_assignment<'py>(
    py: Python<'py>,
    assigned_by: Bound<'py, PyAny>,
    allocated_to: Bound<'py, PyAny>,
    doc_type: Bound<'py, PyAny>,
    doc_name: Bound<'py, PyAny>,
    action: Bound<'py, PyAny>,
    description: Bound<'py, PyAny>,
) -> PyResult<()> {
    let f = frappe(py)?;
    if !(assigned_by.is_truthy()?
        && allocated_to.is_truthy()?
        && doc_type.is_truthy()?
        && doc_name.is_truthy()?)
    {
        return Ok(());
    }
    let assigned_user = db(py)?.call_method(
        "get_value",
        (
            "User",
            &allocated_to,
            PyList::new(py, ["language", "enabled"])?,
        ),
        Some(&kw(py, &[("as_dict", b(py, true))])?),
    )?;
    // return if self assigned or user disabled (:316-318)
    if assigned_by.eq(&allocated_to)? || !assigned_user.getattr("enabled")?.is_truthy()? {
        return Ok(());
    }
    let user_name =
        f.getattr("get_cached_value")?
            .call1(("User", session_user(py)?, "full_name"))?;
    let title = mattr(py, ASSIGN_TO, "get_title")?.call1((&doc_type, &doc_name))?;
    let description_html = if description.is_truthy()? {
        s(py, &format!("<div>{}</div>", description.str()?))
    } else {
        none(py)
    };
    let lang = assigned_user.getattr("language")?;
    let title_html = mattr(py, ASSIGN_TO, "get_title_html")?;
    let subject = if action.eq("CLOSE")? {
        let template = tr_lang(
            py,
            &s(py, "Your assignment on {0} {1} has been removed by {2}"),
            &lang,
        )?;
        template.call_method1(
            "format",
            (
                bold(py, &f.getattr("_")?.call1((&doc_type,))?)?,
                title_html.call1((&title,))?,
                bold(py, &user_name)?,
            ),
        )?
    } else {
        let user_name = bold(py, &user_name)?;
        let document_type = bold(py, &tr_lang(py, &doc_type, &lang)?)?;
        let title = title_html.call1((&title,))?;
        tr_lang(py, &s(py, "{0} assigned a new task {1} {2} to you"), &lang)?
            .call_method1("format", (user_name, document_type, title))?
    };
    let notification_doc = PyDict::new(py);
    notification_doc.set_item("type", "Assignment")?;
    notification_doc.set_item("document_type", &doc_type)?;
    notification_doc.set_item("subject", subject)?;
    notification_doc.set_item("document_name", &doc_name)?;
    notification_doc.set_item("from_user", session_user(py)?)?;
    notification_doc.set_item("email_content", description_html)?;
    mattr(py, ASSIGN_TO, "enqueue_create_notification")?.call1((allocated_to, notification_doc))?;
    Ok(())
}

/// `format_message_for_assign_to(users)` (assign_to.py:349-350).
#[pyfunction]
fn assign_format_message_for_assign_to<'py>(py: Python<'py>, users: Bound<'py, PyAny>) -> R<'py> {
    let display = mattr(py, ASSIGN_TO, "get_user_display_id")?;
    let ids = PyList::empty(py);
    for user in users.try_iter()? {
        ids.append(display.call1((user?,))?)?;
    }
    s(py, "<br><br>").add(s(py, "<br>").call_method1("join", (ids,))?)
}

// ---- ToDo controller (todo.py:40-141) ------------------------------------------------------------

fn fullname<'py>(py: Python<'py>, user: &Bound<'py, PyAny>) -> R<'py> {
    py.module("frappe.utils")?
        .getattr("get_fullname")?
        .call1((user,))
}

/// `ToDo.validate` (todo.py:40-66).
#[pyfunction]
fn todo_validate(py: Python<'_>, doc: Bound<'_, PyAny>) -> PyResult<()> {
    doc.setattr("_assignment", none(py))?;
    if doc.call_method0("is_new")?.is_truthy()? {
        let assigned_by = doc.getattr("assigned_by")?;
        let message = if assigned_by.eq(doc.getattr("allocated_to")?)? {
            tr(py, "{0} self assigned this task: {1}")?.call_method1(
                "format",
                (fullname(py, &assigned_by)?, doc.getattr("description")?),
            )?
        } else {
            tr(py, "{0} assigned {1}: {2}")?.call_method1(
                "format",
                (
                    fullname(py, &assigned_by)?,
                    fullname(py, &doc.getattr("allocated_to")?)?,
                    doc.getattr("description")?,
                ),
            )?
        };
        let a = PyDict::new(py);
        a.set_item("text", message)?;
        a.set_item("comment_type", "Assigned")?;
        doc.setattr("_assignment", a)?;
    } else if doc
        .call_method1("get_db_value", ("status",))?
        .ne(doc.getattr("status")?)?
    {
        // NOTE the previous value is only available in validate method
        let user = session_user(py)?;
        let message = if doc.getattr("allocated_to")?.eq(&user)? {
            tr(py, "{0} removed their assignment.")?
                .call_method1("format", (fullname(py, &user)?,))?
        } else {
            tr(py, "Assignment of {0} removed by {1}")?.call_method1(
                "format",
                (
                    fullname(py, &doc.getattr("allocated_to")?)?,
                    fullname(py, &user)?,
                ),
            )?
        };
        let a = PyDict::new(py);
        a.set_item("text", message)?;
        a.set_item("comment_type", "Assignment Completed")?;
        doc.setattr("_assignment", a)?;
    }
    Ok(())
}

/// `ToDo.on_update` (todo.py:68-72).
#[pyfunction]
fn todo_on_update(_py: Python<'_>, doc: Bound<'_, PyAny>) -> PyResult<()> {
    let assignment = doc.getattr("_assignment")?;
    if assignment.is_truthy()? {
        doc.getattr("add_assign_comment")?
            .call((), Some(assignment.cast::<PyDict>()?))?;
    }
    doc.call_method0("update_in_reference")?;
    Ok(())
}

/// `ToDo.on_trash` (todo.py:74-76).
#[pyfunction]
fn todo_on_trash(_py: Python<'_>, doc: Bound<'_, PyAny>) -> PyResult<()> {
    doc.call_method0("delete_communication_links")?;
    doc.call_method0("update_in_reference")?;
    Ok(())
}

/// `ToDo.add_assign_comment(text, comment_type)` (todo.py:78-82).
#[pyfunction]
fn todo_add_assign_comment<'py>(
    py: Python<'py>,
    doc: Bound<'py, PyAny>,
    text: Bound<'py, PyAny>,
    comment_type: Bound<'py, PyAny>,
) -> R<'py> {
    let (rt, rn) = (
        doc.getattr("reference_type")?,
        doc.getattr("reference_name")?,
    );
    if !(rt.is_truthy()? && rn.is_truthy()?) {
        return Ok(none(py));
    }
    frappe(py)?
        .getattr("get_doc")?
        .call1((rt, rn))?
        .call_method1("add_comment", (comment_type, text))?;
    Ok(none(py))
}

/// `ToDo.delete_communication_links` (todo.py:84-86).
#[pyfunction]
fn todo_delete_communication_links<'py>(py: Python<'py>, doc: Bound<'py, PyAny>) -> R<'py> {
    let filters = PyDict::new(py);
    filters.set_item("link_doctype", doc.getattr("doctype")?)?;
    filters.set_item("link_name", doc.getattr("name")?)?;
    db(py)?.call_method1("delete", ("Communication Link", filters))
}

/// `ToDo.update_in_reference` (todo.py:88-135): the reference's `_assign`, from the open ToDos
/// read FOR UPDATE.
#[pyfunction]
fn todo_update_in_reference<'py>(py: Python<'py>, doc: Bound<'py, PyAny>) -> R<'py> {
    let f = frappe(py)?;
    let (rt, rn) = (
        doc.getattr("reference_type")?,
        doc.getattr("reference_name")?,
    );
    if !(rt.is_truthy()? && rn.is_truthy()?) {
        return Ok(none(py));
    }
    let attempt = || -> PyResult<()> {
        let filters = PyDict::new(py);
        filters.set_item("reference_type", &rt)?;
        filters.set_item("reference_name", rn.str()?)?;
        filters.set_item("status", not_in_closed(py, false)?)?;
        filters.set_item("allocated_to", PyTuple::new(py, ["is", "set"])?)?;
        let assignments = db(py)?.call_method(
            "get_values",
            ("ToDo", filters, "allocated_to"),
            Some(&kw(
                py,
                &[("pluck", b(py, true)), ("for_update", b(py, true))],
            )?),
        )?;
        assignments.call_method0("reverse")?;
        let value = if assignments.is_truthy()? {
            py.module("json")?.call_method1("dumps", (&assignments,))?
        } else {
            s(py, "")
        };
        let no_modified = kw(py, &[("update_modified", b(py, false))])?;
        if f.getattr("get_meta")?
            .call1((&rt,))?
            .getattr("issingle")?
            .is_truthy()?
        {
            db(py)?.call_method(
                "set_single_value",
                (&rt, "_assign", value),
                Some(&no_modified),
            )?;
        } else {
            db(py)?.call_method(
                "set_value",
                (&rt, &rn, "_assign", value),
                Some(&no_modified),
            )?;
        }
        Ok(())
    };
    match attempt() {
        Ok(()) => Ok(none(py)),
        Err(e) if e.is_instance_of::<PyException>(py) => {
            let ev = e.value(py);
            if db(py)?
                .call_method1("is_table_missing", (ev,))?
                .is_truthy()?
                && local(py)?
                    .getattr("flags")?
                    .getattr("in_install")?
                    .is_truthy()?
            {
                return Ok(none(py));
            }
            if db(py)?
                .call_method1("is_missing_column", (ev,))?
                .is_truthy()?
            {
                mattr(py, "frappe.database.schema", "add_column")?
                    .call1((&rt, "_assign", "Text"))?;
                doc.call_method0("update_in_reference")?;
                return Ok(none(py));
            }
            Err(e)
        }
        Err(e) => Err(e),
    }
}

/// `ToDo.get_owners(filters)` (todo.py:137-141).
#[pyfunction]
#[pyo3(signature = (doctype, filters=None))]
fn todo_get_owners<'py>(
    py: Python<'py>,
    doctype: Bound<'py, PyAny>,
    filters: Option<Bound<'py, PyAny>>,
) -> R<'py> {
    let filters = match filters {
        Some(v) if v.is_truthy()? => v,
        _ => PyDict::new(py).into_any(),
    };
    let rows = frappe(py)?.getattr("get_all")?.call(
        (doctype,),
        Some(&kw(
            py,
            &[
                ("filters", filters),
                ("fields", PyList::new(py, ["allocated_to"])?.into_any()),
            ],
        )?),
    )?;
    let parse_addr = py.module("frappe.utils")?.getattr("parse_addr")?;
    let out = PyList::empty(py);
    for row in rows.try_iter()? {
        let allocated = row?.getattr("allocated_to")?;
        if allocated.is_truthy()? {
            out.append(parse_addr.call1((allocated,))?.get_item(1)?)?;
        }
    }
    Ok(out.into_any())
}

// ---- Notification Log (notification_log.py) -------------------------------------------------------

/// `set(frappe.get_hooks(name) or [])` (notification_log.py:95-102).
#[pyfunction]
fn notification_log_hook_set<'py>(py: Python<'py>, name: &str) -> R<'py> {
    let hooks = frappe(py)?.getattr("get_hooks")?.call1((name,))?;
    let hooks = if hooks.is_truthy()? {
        hooks
    } else {
        PyList::empty(py).into_any()
    };
    Ok(PySet::new(py, hooks.try_iter()?.collect::<PyResult<Vec<_>>>()?)?.into_any())
}

/// `get_doctype_module(doctype)` (frappe:frappe/modules/utils.py:293-303): through stock's shared
/// `doctype_modules` key (decision 0005, batch 5b amendment).
pub(crate) fn get_doctype_module<'py>(py: Python<'py>, doctype: &Bound<'py, PyAny>) -> R<'py> {
    let map = crate::cache::get_value_or(py, "doctype_modules", || {
        let f = frappe(py)?;
        let rows = f
            .getattr("qb")?
            .call_method1("from_", ("DocType",))?
            .call_method1("select", ("name", "module"))?
            .run_query()?;
        py.module("builtins")?.getattr("dict")?.call1((rows,))
    })?;
    let module = map.call_method1("get", (doctype,))?;
    if module.is_truthy()? {
        return Ok(module);
    }
    let msg = tr(py, "DocType {} not found")?.call_method1("format", (doctype,))?;
    Err(throw(py, &msg, Some("DoesNotExistError"), None))
}

/// `get_module_app(module)` (frappe:frappe/modules/utils.py:335-339).
pub(crate) fn get_module_app<'py>(py: Python<'py>, module: &Bound<'py, PyAny>) -> R<'py> {
    let f = frappe(py)?;
    let app = local(py)?
        .getattr("module_app")?
        .call_method1("get", (f.getattr("scrub")?.call1((module,))?,))?;
    if app.is_none() {
        let msg = tr(py, "Module {} not found")?.call_method1("format", (module,))?;
        return Err(throw(py, &msg, Some("DoesNotExistError"), None));
    }
    Ok(app)
}

/// `NotificationLog.before_insert` (notification_log.py:40-58) with `_resolve_app_for_doctype`
/// (:80-92).
#[pyfunction]
fn notification_log_before_insert(py: Python<'_>, doc: Bound<'_, PyAny>) -> PyResult<()> {
    for (target, source) in [
        ("title", "subject"),
        ("subject", "title"),
        ("description", "email_content"),
        ("email_content", "description"),
    ] {
        if !doc.getattr(target)?.is_truthy()? {
            let v = doc.getattr(source)?;
            if v.is_truthy()? {
                doc.setattr(target, v)?;
            }
        }
    }
    let document_type = doc.getattr("document_type")?;
    if !doc.getattr("app")?.is_truthy()? && document_type.is_truthy()? {
        let app = match get_doctype_module(py, &document_type).and_then(|m| get_module_app(py, &m))
        {
            Ok(app) => app,
            Err(e) if is_exc(py, &e, "DoesNotExistError")? => {
                frappe(py)?.getattr("clear_last_message")?.call0()?;
                none(py)
            }
            Err(e) => return Err(e),
        };
        doc.setattr("app", app)?;
    }
    Ok(())
}

/// `EmailAccount.find_outgoing()` with no arguments (frappe:frappe/email/doctype/email_account/
/// email_account.py:32-54, 484-535, 559-584, frappe:frappe/__init__.py:1474-1475): whether an
/// outgoing account would be found, with stock's statements. A found account means an email would
/// be sent, which is not built.
fn outgoing_email_account(py: Python<'_>) -> PyResult<bool> {
    let l = local(py)?;
    if !l.hasattr("outgoing_email_account")? {
        l.setattr("outgoing_email_account", PyDict::new(py))?;
    }
    let cached = l.getattr("outgoing_email_account")?;
    let key = PyTuple::new(py, [none(py), none(py)])?;
    if cached.call_method1("get", (key,))?.is_truthy()? {
        return Ok(true);
    }
    let filters = PyDict::new(py);
    filters.set_item("enable_outgoing", 1)?;
    filters.set_item("default_outgoing", 1)?;
    if db(py)?
        .call_method1("get_value", ("Email Account", filters))?
        .is_truthy()?
    {
        return Ok(true);
    }
    let conf = l.getattr("conf")?;
    if conf.call_method1("get", ("mail_server",))?.is_truthy()? {
        return Ok(true);
    }
    let muted = l.getattr("flags")?.getattr("mute_emails")?.is_truthy()?
        || frappe(py)?
            .getattr("utils")?
            .getattr("cint")?
            .call1((conf.call_method1("get", ("mute_emails", 0))?,))?
            .is_truthy()?;
    Ok(muted)
}

/// `NotificationLog.after_insert` (notification_log.py:60-69).
#[pyfunction]
fn notification_log_after_insert(py: Python<'_>, doc: Bound<'_, PyAny>) -> PyResult<()> {
    let f = frappe(py)?;
    let for_user = doc.getattr("for_user")?;
    f.getattr("publish_realtime")?.call(
        ("notification",),
        Some(&kw(
            py,
            &[("after_commit", b(py, true)), ("user", for_user.clone())],
        )?),
    )?;
    mattr(py, NOTIFICATION_LOG, "set_notifications_as_unseen")?.call1((&for_user,))?;
    if mattr(
        py,
        NOTIFICATION_LOG,
        "is_email_notifications_enabled_for_type",
    )?
    .call1((&for_user, doc.getattr("type")?))?
    .is_truthy()?
        && outgoing_email_account(py)?
    {
        return Err(not_built(
            "the notification email of a Notification Log (send_notification_email, frappe.sendmail)",
            "frappe:frappe/desk/doctype/notification_log/notification_log.py:65-69, 201-230",
        ));
    }
    Ok(())
}

/// `get_title(doctype, docname, title_field=None)` (notification_log.py:121-126).
#[pyfunction]
#[pyo3(signature = (doctype, docname, title_field=None))]
fn notification_log_get_title<'py>(
    py: Python<'py>,
    doctype: Bound<'py, PyAny>,
    docname: Bound<'py, PyAny>,
    title_field: Option<Bound<'py, PyAny>>,
) -> R<'py> {
    let title_field = match title_field {
        Some(t) if t.is_truthy()? => t,
        _ => frappe(py)?
            .getattr("get_meta")?
            .call1((&doctype,))?
            .call_method0("get_title_field")?,
    };
    if title_field.eq("name")? {
        return Ok(docname);
    }
    let v = db(py)?.call_method1("get_value", (doctype, &docname, title_field))?;
    Ok(if v.is_truthy()? { v } else { docname })
}

/// `enqueue_create_notification(users, doc, dedupe_on=None)` (notification_log.py:133-163): the
/// RQ job stock's worker runs, by dotted path, after commit.
#[pyfunction]
#[pyo3(signature = (users, doc, dedupe_on=None))]
fn notification_log_enqueue_create_notification<'py>(
    py: Python<'py>,
    users: Bound<'py, PyAny>,
    doc: Bound<'py, PyAny>,
    dedupe_on: Option<Bound<'py, PyAny>>,
) -> PyResult<()> {
    let f = frappe(py)?;
    if local(py)?
        .getattr("flags")?
        .getattr("in_install")?
        .is_truthy()?
    {
        return Ok(());
    }
    let doc = f.getattr("_dict")?.call1((doc,))?;
    if let Some(d) = dedupe_on.filter(|d| d.is_truthy().unwrap_or(false)) {
        doc.setattr("dedupe_on", d)?;
    }
    let users = if users.is_instance_of::<PyString>() {
        let out = PyList::empty(py);
        for user in users.call_method1("split", (",",))?.try_iter()? {
            let user = user?.call_method0("strip")?;
            if user.is_truthy()? {
                out.append(user)?;
            }
        }
        out.into_any()
    } else {
        users
    };
    let builtins = py.module("builtins")?;
    let users = builtins
        .getattr("list")?
        .call1((builtins.getattr("set")?.call1((users,))?,))?;
    let in_test = f.getattr("in_test")?;
    f.getattr("enqueue")?.call(
        (format!("{NOTIFICATION_LOG}.make_notification_logs"),),
        Some(&kw(
            py,
            &[
                ("doc", doc),
                ("users", users),
                ("now", in_test.clone()),
                ("enqueue_after_commit", b(py, !in_test.is_truthy()?)),
            ],
        )?),
    )?;
    Ok(())
}

/// `make_notification_logs(doc, users)` (notification_log.py:166-198), the job.
#[pyfunction]
fn notification_log_make_notification_logs<'py>(
    py: Python<'py>,
    doc: Bound<'py, PyAny>,
    users: Bound<'py, PyAny>,
) -> PyResult<()> {
    let f = frappe(py)?;
    let dedupe_on = if doc.is_instance_of::<PyDict>() {
        doc.call_method1("pop", ("dedupe_on", none(py)))?
    } else {
        none(py)
    };
    let self_notify_types = mattr(py, NOTIFICATION_LOG, "get_self_notify_types")?.call0()?;
    // _get_user_ids (:194-198)
    let filters = PyDict::new(py);
    filters.set_item("enabled", 1)?;
    filters.set_item("email", PyTuple::new(py, [s(py, "in"), users])?)?;
    let names = db(py)?.call_method(
        "get_values",
        ("User", filters, "name"),
        Some(&kw(py, &[("pluck", b(py, true))])?),
    )?;
    let enabled = mattr(py, NOTIFICATION_LOG, "is_notifications_enabled")?;
    let mut user_ids = Vec::new();
    for user in names.try_iter()? {
        let user = user?;
        if enabled.call1((&user,))?.is_truthy()? {
            user_ids.push(user);
        }
    }
    for user in user_ids {
        if dedupe_on.is_truthy()? {
            // _notification_exists (:181-191)
            let filters = PyDict::new(py);
            filters.set_item("for_user", &user)?;
            for fieldname in dedupe_on.try_iter()? {
                let fieldname = fieldname?;
                filters.set_item(&fieldname, doc.call_method1("get", (&fieldname,))?)?;
            }
            if db(py)?
                .call_method1("exists", ("Notification Log", filters))?
                .is_truthy()?
            {
                continue;
            }
        }
        let notification = f.getattr("new_doc")?.call1(("Notification Log",))?;
        notification.call_method1("update", (&doc,))?;
        notification.setattr("for_user", &user)?;
        if notification
            .getattr("for_user")?
            .ne(notification.getattr("from_user")?)?
            || self_notify_types.contains(doc.getattr("type")?)?
        {
            notification.call_method(
                "insert",
                (),
                Some(&kw(py, &[("ignore_permissions", b(py, true))])?),
            )?;
        }
    }
    Ok(())
}

/// `set_notifications_as_unseen(user)` (notification_log.py:309-313).
#[pyfunction]
fn notification_log_set_notifications_as_unseen(
    py: Python<'_>,
    user: Bound<'_, PyAny>,
) -> PyResult<()> {
    let r = db(py)?.call_method(
        "set_value",
        ("Notification Settings", user, "seen", 0),
        Some(&kw(py, &[("update_modified", b(py, false))])?),
    );
    match r {
        Ok(_) => Ok(()),
        Err(e) if is_exc(py, &e, "DoesNotExistError")? => Ok(()),
        Err(e) => Err(e),
    }
}

// ---- Notification Settings (notification_settings.py) ---------------------------------------------

/// `NotificationSettings.on_update` (notification_settings.py:35-38).
#[pyfunction]
fn notification_settings_on_update(py: Python<'_>, _doc: Bound<'_, PyAny>) -> PyResult<()> {
    mattr(py, "frappe.desk.notifications", "clear_notification_config")?
        .call1((session_user(py)?,))?;
    Ok(())
}

/// `is_notifications_enabled` and `is_email_notifications_enabled` (notification_settings.py:
/// 41-52): the user's flag, True when the user has no Notification Settings.
#[pyfunction]
fn notification_settings_enabled<'py>(
    py: Python<'py>,
    user: Bound<'py, PyAny>,
    fieldname: &str,
) -> R<'py> {
    let enabled = db(py)?.call_method1("get_value", ("Notification Settings", user, fieldname))?;
    if enabled.is_none() {
        return o(py, true);
    }
    Ok(enabled)
}

/// `is_email_notifications_enabled_for_type(user, notification_type)`
/// (notification_settings.py:70-98). Stock reads the settings through `get_cached_doc`, from its
/// document cache when warm; RFrappe keeps no shared document cache (decision 0005 item 2).
#[pyfunction]
fn notification_settings_email_enabled_for_type<'py>(
    py: Python<'py>,
    user: Bound<'py, PyAny>,
    notification_type: Bound<'py, PyAny>,
) -> PyResult<bool> {
    let f = frappe(py)?;
    if !mattr(py, NOTIFICATION_SETTINGS, "is_email_notifications_enabled")?
        .call1((&user,))?
        .is_truthy()?
    {
        return Ok(false);
    }
    if mattr(py, NOTIFICATION_LOG, "get_skip_email_types")?
        .call0()?
        .contains(&notification_type)?
    {
        return Ok(false);
    }
    let settings = match f
        .getattr("get_cached_doc")?
        .call1(("Notification Settings", &user))
    {
        Ok(s) => s,
        Err(e) if is_exc(py, &e, "DoesNotExistError")? => {
            f.getattr("clear_last_message")?.call0()?;
            return Ok(true);
        }
        Err(e) => return Err(e),
    };
    for row in settings.getattr("email_notification_types")?.try_iter()? {
        if row?.getattr("notification_type")?.eq(&notification_type)? {
            return Ok(true);
        }
    }
    Ok(false)
}

// ---- frappe.share ----------------------------------------------------------------------------------

fn cint<'py>(py: Python<'py>, v: &Bound<'py, PyAny>) -> R<'py> {
    frappe(py)?.getattr("utils")?.getattr("cint")?.call1((v,))
}

/// `validate_user_access(user, label)` (share.py:50-57).
#[pyfunction]
fn share_validate_user_access(
    py: Python<'_>,
    user: Bound<'_, PyAny>,
    label: Bound<'_, PyAny>,
) -> PyResult<()> {
    let perms = mattr(
        py,
        "frappe.core.doctype.user_permission.user_permission",
        "get_user_permissions",
    )?
    .call0()?;
    let allowed = mattr(py, "frappe.permissions", "get_allowed_docs_for_doctype")?.call1((
        perms.call_method1("get", ("User", PyList::empty(py)))?,
        "User",
    ))?;
    if user.is_truthy()? && allowed.is_truthy()? && !allowed.contains(&user)? {
        let what = s(py, &format!("{}: {}", label.str()?, user.str()?));
        let msg = tr(py, "Could not find {0}")?.call_method1("format", (what,))?;
        return Err(throw(py, &msg, Some("LinkValidationError"), None));
    }
    Ok(())
}

/// `add_docshare(doctype, name, user, read, write, submit, share, everyone, flags, notify,
/// **kwargs)` (share.py:60-101).
#[pyfunction]
#[allow(clippy::too_many_arguments)]
fn share_add_docshare<'py>(
    py: Python<'py>,
    doctype: Bound<'py, PyAny>,
    name: Bound<'py, PyAny>,
    user: Bound<'py, PyAny>,
    _read: Bound<'py, PyAny>,
    write: Bound<'py, PyAny>,
    submit: Bound<'py, PyAny>,
    share: Bound<'py, PyAny>,
    everyone: Bound<'py, PyAny>,
    flags: Bound<'py, PyAny>,
    notify: Bound<'py, PyAny>,
    kwargs: Bound<'py, PyDict>,
) -> R<'py> {
    let f = frappe(py)?;
    let user = if user.is_truthy()? {
        user
    } else {
        session_user(py)?
    };
    let share_perms = PyDict::new(py);
    share_perms.set_item("read", 1)?;
    share_perms.set_item("write", cint(py, &write)?)?;
    share_perms.set_item("submit", cint(py, &submit)?)?;
    share_perms.set_item("share", cint(py, &share)?)?;
    let custom_perms = mattr(py, SHARE, "get_doctype_ptype_map")?
        .call0()?
        .call_method1("get", (&doctype, PyList::empty(py)))?;
    if kwargs.is_truthy()? && custom_perms.is_truthy()? {
        for ptype in custom_perms.try_iter()? {
            let ptype = ptype?;
            if kwargs.contains(&ptype)? {
                share_perms.set_item(&ptype, cint(py, &kwargs.call_method1("get", (&ptype,))?)?)?;
            }
        }
    }
    let flag_dict = if flags.is_truthy()? {
        flags.clone()
    } else {
        PyDict::new(py).into_any()
    };
    if !flag_dict
        .call_method1("get", ("ignore_share_permission",))?
        .is_truthy()?
    {
        mattr(py, SHARE, "check_share_permission")?.call1((
            &doctype,
            &name,
            &share_perms,
            &custom_perms,
        ))?;
    }
    let share_name =
        mattr(py, SHARE, "get_share_name")?.call1((&doctype, &name, &user, &everyone))?;
    let doc = if share_name.is_truthy()? {
        f.getattr("get_doc")?.call1(("DocShare", share_name))?
    } else {
        let doc = f.getattr("new_doc")?.call1(("DocShare",))?;
        let values = PyDict::new(py);
        values.set_item("user", &user)?;
        values.set_item("share_doctype", &doctype)?;
        values.set_item("share_name", &name)?;
        values.set_item("everyone", cint(py, &everyone)?)?;
        doc.call_method1("update", (values,))?;
        doc
    };
    if flags.is_truthy()? {
        doc.getattr("flags")?.call_method1("update", (&flags,))?;
    }
    doc.call_method1("update", (&share_perms,))?;
    doc.call_method(
        "save",
        (),
        Some(&kw(py, &[("ignore_permissions", b(py, true))])?),
    )?;
    mattr(py, SHARE, "notify_assignment")?.call(
        (&user, &doctype, &name, &everyone),
        Some(&kw(py, &[("notify", notify)])?),
    )?;
    if (user.ne(&name)? || doctype.ne("User")?)
        && f.getattr("get_cached_value")?
            .call1(("User", &user, "follow_shared_documents"))?
            .is_truthy()?
    {
        mattr(py, SHARE, "_follow_document")?.call1((&doctype, &name, &user))?;
    }
    Ok(doc)
}

/// `get_share_name(doctype, name, user, everyone)` (share.py:231-241).
#[pyfunction]
fn share_get_share_name<'py>(
    py: Python<'py>,
    doctype: Bound<'py, PyAny>,
    name: Bound<'py, PyAny>,
    user: Bound<'py, PyAny>,
    everyone: Bound<'py, PyAny>,
) -> R<'py> {
    let filters = PyDict::new(py);
    if cint(py, &everyone)?.is_truthy()? {
        filters.set_item("everyone", 1)?;
    } else {
        filters.set_item("user", user)?;
    }
    filters.set_item("share_name", name)?;
    filters.set_item("share_doctype", doctype)?;
    db(py)?.call_method1("get_value", ("DocShare", filters))
}

/// `check_share_permission(doctype, name, permissions=None, custom_perms=None)` (share.py:244-278).
#[pyfunction]
#[pyo3(signature = (doctype, name, permissions=None, custom_perms=None))]
fn share_check_share_permission<'py>(
    py: Python<'py>,
    doctype: Bound<'py, PyAny>,
    name: Bound<'py, PyAny>,
    permissions: Option<Bound<'py, PyAny>>,
    custom_perms: Option<Bound<'py, PyAny>>,
) -> PyResult<()> {
    let f = frappe(py)?;
    let has = |ptype: &Bound<'py, PyAny>, doc: &Bound<'py, PyAny>| -> PyResult<bool> {
        f.getattr("has_permission")?
            .call(
                (&doctype,),
                Some(&kw(py, &[("ptype", ptype.clone()), ("doc", doc.clone())])?),
            )?
            .is_truthy()
    };
    if !has(&s(py, "share"), &name)? {
        let msg = tr(py, "No permission to {0} {1} {2}")?.call_method1(
            "format",
            ("share", f.getattr("_")?.call1((&doctype,))?, &name),
        )?;
        return Err(throw(py, &msg, Some("PermissionError"), None));
    }
    let Some(permissions) = permissions.filter(|p| p.is_truthy().unwrap_or(false)) else {
        return Ok(());
    };
    let restricted = PyList::new(py, ["read", "write", "submit"])?;
    let custom_perms = match custom_perms {
        Some(c) if !c.is_none() => c,
        _ => mattr(py, SHARE, "get_doctype_ptype_map")?
            .call0()?
            .call_method1("get", (&doctype, PyList::empty(py)))?,
    };
    restricted.call_method1("extend", (custom_perms,))?;
    let doc = f.getattr("get_doc")?.call1((&doctype, &name))?;
    for ptype in restricted.iter() {
        if cint(py, &permissions.call_method1("get", (&ptype,))?)?.is_truthy()?
            && !has(&ptype, &doc)?
        {
            let msg = tr(
                py,
                "You cannot share `{0}` on {1} `{2}` as you do not have `{0}` permission on `{1}`",
            )?
            .call_method1(
                "format",
                (
                    f.getattr("_")?.call1((&ptype,))?,
                    f.getattr("_")?.call1((&doctype,))?,
                    &name,
                ),
            )?;
            return Err(throw(py, &msg, Some("PermissionError"), None));
        }
    }
    Ok(())
}

/// `notify_assignment(shared_by, doctype, doc_name, everyone, notify=0)` (share.py:281-302).
#[pyfunction]
#[pyo3(signature = (shared_by, doctype, doc_name, everyone, notify=None))]
fn share_notify_assignment<'py>(
    py: Python<'py>,
    shared_by: Bound<'py, PyAny>,
    doctype: Bound<'py, PyAny>,
    doc_name: Bound<'py, PyAny>,
    everyone: Bound<'py, PyAny>,
    notify: Option<Bound<'py, PyAny>>,
) -> PyResult<()> {
    let f = frappe(py)?;
    let notify = notify.unwrap_or_else(|| o(py, 0).unwrap());
    if !(shared_by.is_truthy()? && doctype.is_truthy()? && doc_name.is_truthy()?)
        || cint(py, &everyone)?.is_truthy()?
        || !cint(py, &notify)?.is_truthy()?
    {
        return Ok(());
    }
    let title = mattr(py, SHARE, "get_title")?.call1((&doctype, &doc_name))?;
    let reference_user = fullname(py, &session_user(py)?)?;
    let message = tr(py, "{0} shared a document {1} {2} with you")?.call_method1(
        "format",
        (
            bold(py, &reference_user)?,
            bold(py, &f.getattr("_")?.call1((&doctype,))?)?,
            mattr(py, SHARE, "get_title_html")?.call1((title,))?,
        ),
    )?;
    let notification_doc = PyDict::new(py);
    notification_doc.set_item("type", "Share")?;
    notification_doc.set_item("document_type", &doctype)?;
    notification_doc.set_item("subject", message)?;
    notification_doc.set_item("document_name", &doc_name)?;
    notification_doc.set_item("from_user", session_user(py)?)?;
    mattr(py, SHARE, "enqueue_create_notification")?.call1((shared_by, notification_doc))?;
    Ok(())
}

// ---- DocShare controller (docshare.py) --------------------------------------------------------------

/// `DocShare.validate` (docshare.py:34-39).
#[pyfunction]
fn docshare_validate(_py: Python<'_>, doc: Bound<'_, PyAny>) -> PyResult<()> {
    doc.call_method0("validate_user")?;
    doc.call_method0("check_share_permission")?;
    doc.call_method0("check_is_submittable")?;
    doc.call_method0("cascade_permissions_downwards")?;
    doc.call_method0("get_doc")?
        .call_method1("run_method", ("validate_share", &doc))?;
    Ok(())
}

/// The other DocShare methods (docshare.py:41-71).
#[pyfunction]
fn docshare_method<'py>(py: Python<'py>, doc: Bound<'py, PyAny>, method: &str) -> R<'py> {
    let f = frappe(py)?;
    match method {
        "cascade_permissions_downwards" => {
            if doc.getattr("share")?.is_truthy()?
                || doc.getattr("write")?.is_truthy()?
                || doc.getattr("submit")?.is_truthy()?
            {
                doc.setattr("read", 1)?;
            }
            if doc.getattr("submit")?.is_truthy()? {
                doc.setattr("write", 1)?;
            }
            Ok(none(py))
        }
        "get_doc" => {
            let cached = doc.getattr_opt("_doc")?.unwrap_or_else(|| none(py));
            if !cached.is_truthy()? {
                let lazy = f
                    .getattr("get_lazy_doc")?
                    .call1((doc.getattr("share_doctype")?, doc.getattr("share_name")?))?;
                doc.setattr("_doc", lazy)?;
            }
            doc.getattr("_doc")
        }
        "validate_user" => {
            if doc.getattr("everyone")?.is_truthy()? {
                doc.setattr("user", none(py))?;
            } else if !doc.getattr("user")?.is_truthy()? {
                return Err(throw(
                    py,
                    &tr(py, "User is mandatory for Share")?,
                    Some("MandatoryError"),
                    None,
                ));
            }
            Ok(none(py))
        }
        "check_share_permission" => {
            if !doc
                .getattr("flags")?
                .getattr("ignore_share_permission")?
                .is_truthy()?
                && !f
                    .getattr("has_permission")?
                    .call1((
                        doc.getattr("share_doctype")?,
                        "share",
                        doc.call_method0("get_doc")?,
                    ))?
                    .is_truthy()?
            {
                return Err(throw(
                    py,
                    &tr(py, "You need to have \"Share\" permission")?,
                    Some("PermissionError"),
                    None,
                ));
            }
            Ok(none(py))
        }
        "check_is_submittable" => {
            if doc.getattr("submit")?.is_truthy()?
                && !cint(
                    py,
                    &db(py)?.call_method1(
                        "get_value",
                        ("DocType", doc.getattr("share_doctype")?, "is_submittable"),
                    )?,
                )?
                .is_truthy()?
            {
                let msg = tr(
                    py,
                    "Cannot share {0} with submit permission as the doctype {1} is not submittable",
                )?
                .call_method1(
                    "format",
                    (
                        bold(py, &doc.getattr("share_name")?)?,
                        bold(py, &doc.getattr("share_doctype")?)?,
                    ),
                )?;
                return Err(throw(py, &msg, None, None));
            }
            Ok(none(py))
        }
        _ => Err(pyo3::exceptions::PyAttributeError::new_err(
            method.to_string(),
        )),
    }
}

/// `DocShare.after_insert` (docshare.py:73-82).
#[pyfunction]
fn docshare_after_insert(py: Python<'_>, doc: Bound<'_, PyAny>) -> PyResult<()> {
    let target = doc.call_method0("get_doc")?;
    let owner = fullname(py, &doc.getattr("owner")?)?;
    let text = if doc.getattr("everyone")?.is_truthy()? {
        tr(py, "{0} shared this document with everyone")?.call_method1("format", (owner,))?
    } else {
        tr(py, "{0} shared this document with {1}")?
            .call_method1("format", (owner, fullname(py, &doc.getattr("user")?)?))?
    };
    target.call_method1("add_comment", ("Shared", text))?;
    Ok(())
}

/// `DocShare.on_trash` (docshare.py:84-94).
#[pyfunction]
fn docshare_on_trash(py: Python<'_>, doc: Bound<'_, PyAny>) -> PyResult<()> {
    if !doc
        .getattr("flags")?
        .getattr("ignore_share_permission")?
        .is_truthy()?
    {
        doc.call_method0("check_share_permission")?;
    }
    let text = tr(py, "{0} un-shared this document with {1}")?.call_method1(
        "format",
        (
            fullname(py, &doc.getattr("owner")?)?,
            fullname(py, &doc.getattr("user")?)?,
        ),
    )?;
    doc.call_method0("get_doc")?
        .call_method1("add_comment", ("Unshared", text))?;
    Ok(())
}

// ---- frappe.desk.form.document_follow ----------------------------------------------------------------

/// `_follow_document(doctype, doc_name, user, *, ignore_permissions=False)`
/// (document_follow.py:28-79); `ignore_permissions` is unused, as in stock.
#[pyfunction]
fn follow_follow_document<'py>(
    py: Python<'py>,
    doctype: Bound<'py, PyAny>,
    doc_name: Bound<'py, PyAny>,
    user: Bound<'py, PyAny>,
    _ignore_permissions: Bound<'py, PyAny>,
) -> R<'py> {
    let f = frappe(py)?;
    let excluded = PyTuple::new(
        py,
        [
            "Communication",
            "ToDo",
            "Email Unsubscribe",
            "File",
            "Comment",
            "Email Account",
            "Email Domain",
        ],
    )?;
    let log_types = py.module("frappe.model")?.getattr("log_types")?;
    if excluded.contains(&doctype)? || log_types.contains(&doctype)? {
        return o(py, false);
    }
    let toast = |msg: Bound<'py, PyAny>| -> PyResult<()> {
        f.getattr("toast")?.call1((msg,))?;
        Ok(())
    };
    if !f
        .getattr("get_meta")?
        .call1((&doctype,))?
        .getattr("track_changes")?
        .is_truthy()?
    {
        toast(tr(py, "Can't follow since changes are not tracked.")?)?;
        return o(py, false);
    }
    if user.eq("Administrator")? {
        toast(tr(py, "Administrator can't follow")?)?;
        return o(py, false);
    }
    if !f
        .getattr("has_permission")?
        .call(
            (&doctype, "read"),
            Some(&kw(
                py,
                &[("doc", doc_name.clone()), ("user", user.clone())],
            )?),
        )?
        .is_truthy()?
    {
        return o(py, false);
    }
    if !db(py)?
        .call_method(
            "get_value",
            ("User", &user, "document_follow_notify"),
            Some(&kw(py, &[("ignore", b(py, true)), ("cache", b(py, true))])?),
        )?
        .is_truthy()?
    {
        toast(tr(py, "Document follow is not enabled for this user.")?)?;
        return o(py, false);
    }
    if !mattr(
        py,
        "frappe.desk.form.document_follow",
        "is_document_followed",
    )?
    .call1((&doctype, &doc_name, &user))?
    .is_truthy()?
    {
        if !f
            .getattr("has_permission")?
            .call(
                ("Document Follow", "create"),
                Some(&kw(py, &[("user", user.clone())])?),
            )?
            .is_truthy()?
        {
            return o(py, false);
        }
        let doc = f.getattr("new_doc")?.call1(("Document Follow",))?;
        let values = PyDict::new(py);
        values.set_item("ref_doctype", &doctype)?;
        values.set_item("ref_docname", &doc_name)?;
        values.set_item("user", &user)?;
        doc.call_method1("update", (values,))?;
        doc.call_method(
            "save",
            (),
            Some(&kw(py, &[("ignore_permissions", b(py, true))])?),
        )?;
        toast(tr(py, "Following document {0}")?.call_method1("format", (&doc_name,))?)?;
        return Ok(doc);
    }
    o(py, false)
}

/// `is_document_followed(doctype, doc_name, user)` (document_follow.py:269-272).
#[pyfunction]
fn follow_is_document_followed<'py>(
    py: Python<'py>,
    doctype: Bound<'py, PyAny>,
    doc_name: Bound<'py, PyAny>,
    user: Bound<'py, PyAny>,
) -> R<'py> {
    let filters = PyDict::new(py);
    filters.set_item("ref_doctype", doctype)?;
    filters.set_item("ref_docname", doc_name.str()?)?;
    filters.set_item("user", user)?;
    db(py)?.call_method1("exists", ("Document Follow", filters))
}

pub(crate) fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_function(wrap_pyfunction!(assign_get, module)?)?;
    module.add_function(wrap_pyfunction!(assign_add, module)?)?;
    module.add_function(wrap_pyfunction!(assign_is_endpoint_call, module)?)?;
    module.add_function(wrap_pyfunction!(assign_private_add, module)?)?;
    module.add_function(wrap_pyfunction!(assign_add_multiple, module)?)?;
    module.add_function(wrap_pyfunction!(assign_close_all_assignments, module)?)?;
    module.add_function(wrap_pyfunction!(assign_clear, module)?)?;
    module.add_function(wrap_pyfunction!(assign_remove, module)?)?;
    module.add_function(wrap_pyfunction!(assign_private_remove, module)?)?;
    module.add_function(wrap_pyfunction!(assign_remove_multiple, module)?)?;
    module.add_function(wrap_pyfunction!(assign_close, module)?)?;
    module.add_function(wrap_pyfunction!(assign_set_status, module)?)?;
    module.add_function(wrap_pyfunction!(assign_reassign_assigned_to, module)?)?;
    module.add_function(wrap_pyfunction!(assign_notify_assignment, module)?)?;
    module.add_function(wrap_pyfunction!(
        assign_format_message_for_assign_to,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(todo_validate, module)?)?;
    module.add_function(wrap_pyfunction!(todo_on_update, module)?)?;
    module.add_function(wrap_pyfunction!(todo_on_trash, module)?)?;
    module.add_function(wrap_pyfunction!(todo_add_assign_comment, module)?)?;
    module.add_function(wrap_pyfunction!(todo_delete_communication_links, module)?)?;
    module.add_function(wrap_pyfunction!(todo_update_in_reference, module)?)?;
    module.add_function(wrap_pyfunction!(todo_get_owners, module)?)?;
    module.add_function(wrap_pyfunction!(notification_log_hook_set, module)?)?;
    module.add_function(wrap_pyfunction!(notification_log_before_insert, module)?)?;
    module.add_function(wrap_pyfunction!(notification_log_after_insert, module)?)?;
    module.add_function(wrap_pyfunction!(notification_log_get_title, module)?)?;
    module.add_function(wrap_pyfunction!(
        notification_log_enqueue_create_notification,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        notification_log_make_notification_logs,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        notification_log_set_notifications_as_unseen,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(notification_settings_on_update, module)?)?;
    module.add_function(wrap_pyfunction!(notification_settings_enabled, module)?)?;
    module.add_function(wrap_pyfunction!(
        notification_settings_email_enabled_for_type,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(share_validate_user_access, module)?)?;
    module.add_function(wrap_pyfunction!(share_add_docshare, module)?)?;
    module.add_function(wrap_pyfunction!(share_get_share_name, module)?)?;
    module.add_function(wrap_pyfunction!(share_check_share_permission, module)?)?;
    module.add_function(wrap_pyfunction!(share_notify_assignment, module)?)?;
    module.add_function(wrap_pyfunction!(docshare_validate, module)?)?;
    module.add_function(wrap_pyfunction!(docshare_method, module)?)?;
    module.add_function(wrap_pyfunction!(docshare_after_insert, module)?)?;
    module.add_function(wrap_pyfunction!(docshare_on_trash, module)?)?;
    module.add_function(wrap_pyfunction!(follow_follow_document, module)?)?;
    module.add_function(wrap_pyfunction!(follow_is_document_followed, module)?)?;
    Ok(())
}
