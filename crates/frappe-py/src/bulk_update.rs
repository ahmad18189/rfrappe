//! BOT-03 batch 5c: submitting, cancelling and updating many documents
//! (frappe:frappe/desk/doctype/bulk_update/bulk_update.py), the Submission Queue a DocType with
//! `queue_in_background` goes through (frappe:frappe/core/doctype/submission_queue/
//! submission_queue.py) and the document locks behind it (frappe:frappe/utils/file_lock.py,
//! frappe:frappe/model/document.py:480-489,768-793,2202-2257,3753-3769,3836-3841).
//!
//! The caller's own permissions decide: each document is loaded, submitted, cancelled or saved as
//! the session user, in the request or in the job. `get_doc` stands outside the `try`, so a missing
//! name ends the request after the documents before it were committed, as in stock.

use crate::desk_assign::{b, db, mattr, none, o, throw, tr};
use crate::imports::Modules;
use crate::may_swallow;
use crate::utils::{builtin, frappe, kw, local, s, R};
use pyo3::exceptions::PyException;
use pyo3::prelude::*;
use pyo3::types::{PyDict, PyList, PyString, PyTuple};

const BULK_UPDATE: &str = "frappe.desk.doctype.bulk_update.bulk_update";
const SUBMISSION_QUEUE: &str = "frappe.core.doctype.submission_queue.submission_queue";
const FILE_LOCK: &str = "frappe.utils.file_lock";
const DOCUMENT: &str = "frappe.model.document";

/// `_(msg).format(*args)`.
fn message<'py>(py: Python<'py>, msg: &str, args: &[Bound<'py, PyAny>]) -> R<'py> {
    tr(py, msg)?.call_method1("format", PyTuple::new(py, args)?)
}

fn queue_link<'py>(py: Python<'py>, name: &Bound<'py, PyAny>) -> R<'py> {
    let link = format!(
        "<a href='/desk/submission-queue/{}'><b>here</b></a>",
        name.str()?
    );
    Ok(s(py, &link))
}

// ---- bulk_update.py ----------------------------------------------------------------------------------

/// `BulkUpdate.bulk_update(self)` (bulk_update.py:30-48).
#[pyfunction]
fn bulk_update_run<'py>(py: Python<'py>, doc: Bound<'py, PyAny>) -> R<'py> {
    let f = frappe(py)?;
    doc.call_method1("check_permission", ("write",))?;
    let limit = doc.getattr("limit")?;
    let limit =
        if limit.is_truthy()? && mattr(py, BULK_UPDATE, "cint")?.call1((&limit,))?.lt(500)? {
            limit
        } else {
            o(py, 500)?
        };
    let query = PyDict::new(py);
    query.set_item("doctype", doc.getattr("document_type")?)?;
    query.set_item("limit", limit)?;
    query.set_item("pluck", "name")?;
    let condition = doc.getattr("condition")?;
    if condition.is_truthy()? {
        let parse = || -> PyResult<()> {
            let filters = f.getattr("parse_json")?.call1((&condition,))?;
            if filters.is_instance_of::<PyDict>() && filters.contains("or_filters")? {
                query.set_item("or_filters", filters.call_method1("pop", ("or_filters",))?)?;
            }
            query.set_item("filters", filters)
        };
        if let Err(e) = parse() {
            if !may_swallow(py, &e) {
                return Err(e);
            }
            let reason = e.value(py).str()?.into_any();
            let msg = message(
                py,
                "The Bulk Update could not happen due to <b>{0}</b>",
                &[reason],
            )?;
            return Err(throw(py, &msg, None, None));
        }
    }
    let docnames = f.getattr("get_all")?.call((), Some(&query))?;
    let data = PyDict::new(py);
    data.set_item(doc.getattr("field")?, doc.getattr("update_value")?)?;
    mattr(py, BULK_UPDATE, "submit_cancel_or_update_docs")?.call1((
        doc.getattr("document_type")?,
        docnames,
        "update",
        data,
    ))
}

/// `submit_cancel_or_update_docs(doctype, docnames, action="submit", data=None, task_id=None)`
/// (bulk_update.py:51-77): under 20 documents at once, up to 500 in a job of the caller's.
#[pyfunction]
fn bulk_update_submit_cancel_or_update_docs<'py>(
    py: Python<'py>,
    doctype: Bound<'py, PyAny>,
    docnames: Bound<'py, PyAny>,
    action: Bound<'py, PyAny>,
    data: Bound<'py, PyAny>,
    task_id: Bound<'py, PyAny>,
) -> R<'py> {
    let f = frappe(py)?;
    let docnames = if docnames.is_instance_of::<PyString>() {
        f.getattr("parse_json")?.call1((docnames,))?
    } else {
        docnames
    };
    let work = mattr(py, BULK_UPDATE, "_bulk_action")?;
    let count = docnames.len()?;
    if count < 20 {
        return work.call1((doctype, docnames, action, data, task_id));
    }
    if count <= 500 {
        f.getattr("msgprint")?.call(
            (tr(py, "Bulk operation is enqueued in background.")?,),
            Some(&kw(py, &[("alert", b(py, true))])?),
        )?;
        f.getattr("enqueue")?.call(
            (work,),
            Some(&kw(
                py,
                &[
                    ("doctype", doctype),
                    ("docnames", docnames),
                    ("action", action),
                    ("data", data),
                    ("task_id", task_id),
                    ("queue", s(py, "short")),
                    ("timeout", o(py, 1000)?),
                ],
            )?),
        )?;
        return Ok(none(py));
    }
    Err(throw(
        py,
        &tr(py, "Bulk operations only support up to 500 documents.")?,
        None,
        Some(tr(py, "Too Many Documents")?),
    ))
}

/// `_bulk_action(doctype, docnames, action, data, task_id=None)` (bulk_update.py:80-142): a commit
/// and a progress event per document, or an Error Log, the name in the answer and a rollback.
#[pyfunction]
fn bulk_update_bulk_action<'py>(
    py: Python<'py>,
    doctype: Bound<'py, PyAny>,
    docnames: Bound<'py, PyAny>,
    action: Bound<'py, PyAny>,
    data: Bound<'py, PyAny>,
    task_id: Bound<'py, PyAny>,
) -> R<'py> {
    let f = frappe(py)?;
    let data = if data.is_truthy()? {
        f.getattr("parse_json")?.call1((data,))?
    } else {
        data
    };
    let child_updates = if data.is_truthy()? {
        data.call_method1("get", ("child_table_updates",))?
    } else {
        none(py)
    };
    let failed = PyList::empty(py);
    let total = docnames.len()?;
    for (idx, docname) in docnames.try_iter()?.enumerate() {
        let docname = docname?;
        let doc = f.getattr("get_doc")?.call1((&doctype, &docname))?;
        let one = || -> PyResult<()> {
            let title = match bulk_one(py, &doc, &doctype, &action, &data, &child_updates)? {
                Some(title) => title,
                None => {
                    failed.append(&docname)?;
                    s(py, "")
                }
            };
            db(py)?.call_method0("commit")?;
            // idx / num_documents * 100, in Python's order of operations
            let percent = (idx + 1) as f64 / total as f64 * 100.0;
            f.getattr("publish_progress")?.call(
                (),
                Some(&kw(
                    py,
                    &[
                        ("percent", o(py, percent)?),
                        ("title", title),
                        ("description", docname.clone()),
                        ("task_id", task_id.clone()),
                    ],
                )?),
            )?;
            Ok(())
        };
        if let Err(e) = one() {
            if !may_swallow(py, &e) {
                return Err(e);
            }
            crate::jobs::log_error_for(py, "Bulk action failed", &e)?;
            failed.append(&docname)?;
            db(py)?.call_method0("rollback")?;
        }
    }
    Ok(failed.into_any())
}

/// One document of `_bulk_action`: the progress title, or None when its state does not allow the
/// action.
fn bulk_one<'py>(
    py: Python<'py>,
    doc: &Bound<'py, PyAny>,
    doctype: &Bound<'py, PyAny>,
    action: &Bound<'py, PyAny>,
    data: &Bound<'py, PyAny>,
    child_updates: &Bound<'py, PyAny>,
) -> PyResult<Option<Bound<'py, PyAny>>> {
    let status =
        |is: &str| -> PyResult<bool> { doc.getattr("docstatus")?.call_method0(is)?.is_truthy() };
    let titled = |msg: &str| message(py, msg, std::slice::from_ref(doctype)).map(Some);
    if action.eq("submit")? && status("is_draft")? {
        if doc
            .getattr("meta")?
            .getattr("queue_in_background")?
            .is_truthy()?
            && !mattr(py, BULK_UPDATE, "is_scheduler_inactive")?
                .call0()?
                .is_truthy()?
        {
            mattr(py, BULK_UPDATE, "queue_submission")?.call1((doc, action))?;
            return titled("Queuing {0} for Submission");
        }
        doc.call_method0("submit")?;
        return titled("Submitting {0}");
    }
    if action.eq("cancel")? && status("is_submitted")? {
        doc.call_method0("cancel")?;
        return titled("Cancelling {0}");
    }
    if action.eq("update")? && !status("is_cancelled")? {
        if child_updates.is_truthy()? {
            update_children(py, doc, child_updates)?;
        }
        if data.is_truthy()? {
            doc.call_method1("update", (data,))?;
        }
        doc.call_method0("save")?;
        return titled("Updating {0}");
    }
    Ok(None)
}

/// The child tables' values (bulk_update.py:113-130): the first table of each child DocType.
fn update_children<'py>(
    py: Python<'py>,
    doc: &Bound<'py, PyAny>,
    child_updates: &Bound<'py, PyAny>,
) -> PyResult<()> {
    let table_fields = doc.getattr("meta")?.call_method0("get_table_fields")?;
    for item in child_updates.call_method0("items")?.try_iter()? {
        let item = item?;
        let (child_doctype, updates) = (item.get_item(0)?, item.get_item(1)?);
        let mut table = None;
        for field in table_fields.try_iter()? {
            let field = field?;
            if field.getattr("options")?.eq(&child_doctype)? {
                table = Some(field.getattr("fieldname")?);
                break;
            }
        }
        let Some(table) = table else { continue };
        if !table.is_truthy()? || !builtin(py, "hasattr")?.call1((doc, &table))?.is_truthy()? {
            continue;
        }
        let child_meta = frappe(py)?.getattr("get_meta")?.call1((&child_doctype,))?;
        let rows = builtin(py, "getattr")?.call1((doc, &table))?;
        for row in rows.try_iter()? {
            let row = row?;
            for pair in updates.call_method0("items")?.try_iter()? {
                let pair = pair?;
                let fieldname = pair.get_item(0)?;
                if child_meta
                    .call_method1("has_field", (&fieldname,))?
                    .is_truthy()?
                {
                    builtin(py, "setattr")?.call1((&row, fieldname, pair.get_item(1)?))?;
                }
            }
        }
    }
    Ok(())
}

// ---- submission_queue.py ---------------------------------------------------------------------------------

/// `queue_submission(doc, action, alert=True)` (submission_queue.py:166-191).
#[pyfunction]
fn submission_queue_submission<'py>(
    py: Python<'py>,
    doc: Bound<'py, PyAny>,
    action: Bound<'py, PyAny>,
    alert: Bound<'py, PyAny>,
) -> PyResult<()> {
    let f = frappe(py)?;
    let print = |msg: Bound<'py, PyAny>, indicator: &str| -> PyResult<()> {
        f.getattr("msgprint")?.call(
            (msg,),
            Some(&kw(
                py,
                &[("indicator", s(py, indicator)), ("alert", b(py, true))],
            )?),
        )?;
        Ok(())
    };
    let filters = PyDict::new(py);
    filters.set_item("ref_doctype", doc.getattr("doctype")?)?;
    filters.set_item("ref_docname", doc.getattr("name")?)?;
    filters.set_item("status", "Queued")?;
    let existing = db(py)?.call_method1("get_value", ("Submission Queue", filters))?;
    if existing.is_truthy()? {
        let msg = message(
            py,
            "This document has already been queued for {0}. You can track the progress over {1}.",
            &[action, queue_link(py, &existing)?],
        )?;
        return print(msg, "orange");
    }
    let queue = f.getattr("new_doc")?.call1(("Submission Queue",))?;
    queue.setattr("ref_doctype", doc.getattr("doctype")?)?;
    queue.setattr("ref_docname", doc.getattr("name")?)?;
    queue.call_method1("insert", (&doc, &action))?;
    if alert.is_truthy()? {
        let msg = message(
            py,
            "Queued for {0}. You can track the progress over {1}.",
            &[action, queue_link(py, &queue.getattr("name")?)?],
        )?;
        print(msg, "green")?;
    }
    Ok(())
}

/// `SubmissionQueue.update_job_id(self, job_id)` (submission_queue.py:68-75).
#[pyfunction]
fn submission_queue_update_job_id<'py>(
    py: Python<'py>,
    doc: Bound<'py, PyAny>,
    job_id: Bound<'py, PyAny>,
) -> PyResult<()> {
    let values = PyDict::new(py);
    values.set_item("job_id", job_id)?;
    set_queue_values(py, &doc, values)?;
    db(py)?.call_method0("commit")?;
    Ok(())
}

fn set_queue_values<'py>(
    py: Python<'py>,
    doc: &Bound<'py, PyAny>,
    values: Bound<'py, PyDict>,
) -> PyResult<()> {
    db(py)?.call_method(
        "set_value",
        (doc.getattr("doctype")?, doc.getattr("name")?, values),
        Some(&kw(py, &[("update_modified", b(py, false))])?),
    )?;
    Ok(())
}

/// `SubmissionQueue.after_insert(self)` (submission_queue.py:77-84).
#[pyfunction]
fn submission_queue_after_insert(py: Python<'_>, doc: Bound<'_, PyAny>) -> PyResult<()> {
    let queued = doc.getattr("queued_doc")?;
    let timeout = frappe(py)?
        .getattr("get_system_settings")?
        .call1(("submission_queue_timeout",))?;
    doc.call_method(
        "queue_action",
        ("background_submission",),
        Some(&kw(
            py,
            &[
                ("to_be_queued_doc", queued),
                ("action_for_queuing", doc.getattr("action_for_queuing")?),
                (
                    "timeout",
                    if timeout.is_truthy()? {
                        timeout
                    } else {
                        o(py, 600)?
                    },
                ),
                ("enqueue_after_commit", b(py, true)),
            ],
        )?),
    )?;
    Ok(())
}

/// `SubmissionQueue.background_submission(self, to_be_queued_doc, action_for_queuing)`
/// (submission_queue.py:86-110). `add_data_to_monitor` does nothing without a monitor, which
/// RFrappe refuses to start (`serve::built_in_hook`).
#[pyfunction]
fn submission_queue_background_submission<'py>(
    py: Python<'py>,
    doc: Bound<'py, PyAny>,
    to_be_queued_doc: Bound<'py, PyAny>,
    action_for_queuing: Bound<'py, PyAny>,
) -> PyResult<()> {
    let job = mattr(py, SUBMISSION_QUEUE, "get_current_job")?.call0()?;
    doc.call_method1("update_job_id", (job.getattr("id")?,))?;
    let action: String = action_for_queuing.call_method0("lower")?.extract()?;
    let action = if action == "update" {
        "submit"
    } else {
        &action
    };
    let values = PyDict::new(py);
    match to_be_queued_doc.call_method0(action) {
        Ok(_) => values.set_item("status", "Finished")?,
        Err(e) if e.is_instance_of::<PyException>(py) => {
            values.set_item("status", "Failed")?;
            values.set_item("exception", crate::jobs::traceback_text(py, &e)?)?;
            db(py)?.call_method0("rollback")?;
        }
        Err(e) => return Err(e),
    }
    values.set_item("ended_at", mattr(py, SUBMISSION_QUEUE, "now")?.call0()?)?;
    set_queue_values(py, &doc, values.clone())?;
    doc.call_method1("notify", (values.get_item("status")?, action_for_queuing))?;
    Ok(())
}

/// `SubmissionQueue.notify(self, submission_status, action)` (submission_queue.py:112-151): a
/// message to the user who asked, or a notification when that was over a minute ago.
#[pyfunction]
fn submission_queue_notify<'py>(
    py: Python<'py>,
    doc: Bound<'py, PyAny>,
    submission_status: Bound<'py, PyAny>,
    action: Bound<'py, PyAny>,
) -> PyResult<()> {
    let f = frappe(py)?;
    let failed = submission_status.eq("Failed")?;
    let (doctype, docname, text) = if failed {
        (
            doc.getattr("doctype")?,
            doc.getattr("name")?,
            "Action {0} failed on {1} {2}. View it {3}",
        )
    } else {
        (
            doc.getattr("ref_doctype")?,
            doc.getattr("ref_docname")?,
            "Action {0} completed successfully on {1} {2}. View it {3}",
        )
    };
    let bold = f.getattr("bold")?;
    let mut parts = vec![
        bold.call1((action,))?,
        bold.call1((doc.getattr("ref_doctype")?.str()?,))?,
        bold.call1((doc.getattr("ref_docname")?.str()?,))?,
    ];
    let age = mattr(py, SUBMISSION_QUEUE, "time_diff_in_seconds")?.call1((
        mattr(py, SUBMISSION_QUEUE, "now")?.call0()?,
        doc.getattr("created_at")?,
    ))?;
    if mattr(py, SUBMISSION_QUEUE, "cint")?.call1((age,))?.le(60)? {
        let quote = mattr(py, SUBMISSION_QUEUE, "quote")?;
        let slug = doctype
            .call_method0("lower")?
            .call_method1("replace", (" ", "-"))?;
        parts.push(s(
            py,
            &format!(
                "<a href='/desk/{}/{}'><b>here</b></a>",
                quote.call1((slug,))?.str()?,
                quote.call1((docname,))?.str()?
            ),
        ));
        let event = PyDict::new(py);
        event.set_item("message", message(py, text, &parts)?)?;
        event.set_item("alert", true)?;
        event.set_item("indicator", if failed { "red" } else { "green" })?;
        f.getattr("publish_realtime")?.call(
            ("msgprint", event),
            Some(&kw(py, &[("user", doc.getattr("enqueued_by")?)])?),
        )?;
        return Ok(());
    }
    parts.push(s(py, "here"));
    let notification = PyDict::new(py);
    notification.set_item("type", "Alert")?;
    notification.set_item("document_type", doctype)?;
    notification.set_item("document_name", docname)?;
    notification.set_item("subject", message(py, text, &parts)?)?;
    let notify_to = db(py)?.call_method(
        "get_value",
        ("User", doc.getattr("enqueued_by")?),
        Some(&kw(py, &[("fieldname", s(py, "email"))])?),
    )?;
    mattr(py, SUBMISSION_QUEUE, "enqueue_create_notification")?
        .call1((PyList::new(py, [notify_to])?, notification))?;
    Ok(())
}

/// `SubmissionQueue.unlock_doc(self)` (submission_queue.py:153-163).
#[pyfunction]
fn submission_queue_unlock_doc(py: Python<'_>, doc: Bound<'_, PyAny>) -> PyResult<()> {
    if doc.getattr("status")?.ne("Queued")? {
        return Ok(());
    }
    doc.getattr("queued_doc")?.call_method0("unlock")?;
    frappe(py)?
        .getattr("msgprint")?
        .call1((tr(py, "Document Unlocked")?,))?;
    Ok(())
}

/// `get_latest_submissions(doctype, docname)` (submission_queue.py:194-215).
#[pyfunction]
fn submission_queue_get_latest_submissions<'py>(
    py: Python<'py>,
    doctype: Bound<'py, PyAny>,
    docname: Bound<'py, PyAny>,
) -> R<'py> {
    frappe(py)?.getattr("has_permission")?.call(
        (&doctype, "read"),
        Some(&kw(
            py,
            &[("doc", docname.clone()), ("throw", b(py, true))],
        )?),
    )?;
    let filters = PyDict::new(py);
    filters.set_item("ref_doctype", doctype)?;
    filters.set_item("ref_docname", docname)?;
    let latest = db(py)?.call_method(
        "get_value",
        ("Submission Queue",),
        Some(&kw(
            py,
            &[
                ("filters", filters.into_any()),
                (
                    "fieldname",
                    PyList::new(py, ["name", "exception", "status"])?.into_any(),
                ),
            ],
        )?),
    )?;
    if !latest.is_truthy()? {
        return Ok(none(py));
    }
    let out = PyDict::new(py);
    out.set_item("latest_submission", latest.get_item(0)?)?;
    out.set_item(
        "exc",
        mattr(py, SUBMISSION_QUEUE, "format_tb")?.call1((latest.get_item(1)?,))?,
    )?;
    out.set_item("status", latest.get_item(2)?)?;
    Ok(out.into_any())
}

/// `format_tb(traceback=None)` (submission_queue.py:218-222): its last line.
#[pyfunction]
fn submission_queue_format_tb<'py>(py: Python<'py>, traceback: Bound<'py, PyAny>) -> R<'py> {
    if !traceback.is_truthy()? {
        return Ok(none(py));
    }
    traceback
        .call_method0("strip")?
        .call_method1("split", ("\n",))?
        .get_item(-1)
}

// ---- file_lock.py -----------------------------------------------------------------------------------------

fn os_path<'py>(py: Python<'py>, name: &str) -> R<'py> {
    py.module("os")?.getattr("path")?.getattr(name)
}

fn now(py: Python<'_>) -> PyResult<f64> {
    py.module("time")?.call_method0("time")?.extract()
}

/// `get_lock_path(name)` (file_lock.py:67-68).
#[pyfunction]
fn file_lock_path<'py>(py: Python<'py>, name: Bound<'py, PyAny>) -> R<'py> {
    let file = format!("{}.lock", name.call_method0("lower")?.str()?);
    mattr(py, FILE_LOCK, "get_site_path")?.call1((mattr(py, FILE_LOCK, "LOCKS_DIR")?, file))
}

/// `create_lock(name)` (file_lock.py:25-37).
#[pyfunction]
fn file_lock_create<'py>(py: Python<'py>, name: Bound<'py, PyAny>) -> R<'py> {
    let path = mattr(py, FILE_LOCK, "get_lock_path")?.call1((name,))?;
    if mattr(py, FILE_LOCK, "check_lock")?
        .call1((&path,))?
        .is_truthy()?
    {
        return Ok(b(py, false));
    }
    // touch_file (frappe:frappe/utils/__init__.py:714-717)
    builtin(py, "open")?
        .call1((&path, "a"))?
        .call_method0("close")?;
    py.module("os")?.call_method1("utime", (&path, py.None()))?;
    Ok(path)
}

/// `lock_exists(name)` (file_lock.py:40-42).
#[pyfunction]
fn file_lock_exists<'py>(py: Python<'py>, name: Bound<'py, PyAny>) -> R<'py> {
    let path = mattr(py, FILE_LOCK, "get_lock_path")?.call1((name,))?;
    os_path(py, "exists")?.call1((path,))
}

/// `lock_age(name)` (file_lock.py:45-47), in seconds.
#[pyfunction]
fn file_lock_age(py: Python<'_>, name: Bound<'_, PyAny>) -> PyResult<f64> {
    let path = mattr(py, FILE_LOCK, "get_lock_path")?.call1((name,))?;
    let modified: f64 = os_path(py, "getmtime")?.call1((path,))?.extract()?;
    Ok(now(py)? - modified)
}

/// `check_lock(path, timeout=600)` (file_lock.py:50-55).
#[pyfunction]
fn file_lock_check(py: Python<'_>, path: Bound<'_, PyAny>, timeout: f64) -> PyResult<bool> {
    if !os_path(py, "exists")?.call1((&path,))?.is_truthy()? {
        return Ok(false);
    }
    let modified: f64 = os_path(py, "getmtime")?.call1((&path,))?.extract()?;
    if now(py)? - modified > timeout {
        return Err(PyErr::from_value(
            mattr(py, FILE_LOCK, "LockTimeoutError")?.call1((path,))?,
        ));
    }
    Ok(true)
}

/// `delete_lock(name)` (file_lock.py:58-64).
#[pyfunction]
fn file_lock_delete(py: Python<'_>, name: Bound<'_, PyAny>) -> PyResult<bool> {
    let path = mattr(py, FILE_LOCK, "get_lock_path")?.call1((name,))?;
    match py.module("os")?.call_method1("remove", (path,)) {
        Err(e) if !e.is_instance_of::<pyo3::exceptions::PyOSError>(py) => Err(e),
        _ => Ok(true),
    }
}

/// `release_document_locks()` (file_lock.py:71-74), run after a request and a job.
#[pyfunction]
pub(crate) fn file_lock_release_document_locks(py: Python<'_>) -> PyResult<()> {
    if let Some(locked) = local(py)?.getattr_opt("locked_documents")? {
        for doc in locked.try_iter()? {
            doc?.call_method0("unlock")?;
        }
    }
    Ok(())
}

// ---- the document's side (model/document.py) -----------------------------------------------------------------

fn lock_function<'py>(py: Python<'py>, name: &str, doc: &Bound<'py, PyAny>) -> R<'py> {
    mattr(py, FILE_LOCK, name)?.call1((doc.call_method0("get_signature")?,))
}

fn expiry(py: Python<'_>, name: &str) -> PyResult<f64> {
    mattr(py, DOCUMENT, name)?.extract()
}

/// `is_locked` (document.py:480-489).
#[pyfunction]
fn doc_is_locked(py: Python<'_>, doc: Bound<'_, PyAny>) -> PyResult<bool> {
    if !lock_function(py, "lock_exists", &doc)?.is_truthy()? {
        return Ok(false);
    }
    let age: f64 = lock_function(py, "lock_age", &doc)?.extract()?;
    Ok(age <= expiry(py, "DOCUMENT_LOCK_EXPIRY")?)
}

/// The end of `check_if_locked` (document.py:772-792), once the lock is known to hold.
pub(crate) fn locked_error<'py>(py: Python<'py>, doc: &Bound<'py, PyAny>) -> PyResult<PyErr> {
    let age: f64 = lock_function(py, "lock_age", doc)?.extract()?;
    let mut primary_action = none(py);
    if age > expiry(py, "DOCUMENT_LOCK_SOFT_EXPIRY")? {
        let args = PyDict::new(py);
        args.set_item("doctype", doc.getattr("doctype")?)?;
        args.set_item("name", doc.getattr("name")?)?;
        let action = PyDict::new(py);
        action.set_item("label", "Force Unlock")?;
        action.set_item("server_action", "frappe.model.document.unlock_document")?;
        action.set_item("hide_on_success", true)?;
        action.set_item("args", args)?;
        primary_action = action.into_any();
    }
    let f = frappe(py)?;
    let thrown = f.getattr("throw")?.call(
        (tr(py, "This document is currently locked and queued for execution. Please try again after some time.")?,),
        Some(&kw(
            py,
            &[
                ("title", tr(py, "Document Queued")?),
                ("primary_action", primary_action),
                ("exc", f.getattr("DocumentLockedError")?),
            ],
        )?),
    );
    match thrown {
        Ok(_) => Ok(pyo3::exceptions::PyRuntimeError::new_err(
            "frappe.throw returned",
        )),
        Err(e) => Ok(e),
    }
}

/// `lock(self, timeout=None)` (document.py:2231-2251).
#[pyfunction]
fn doc_lock(py: Python<'_>, doc: Bound<'_, PyAny>, timeout: Bound<'_, PyAny>) -> PyResult<()> {
    if lock_function(py, "lock_exists", &doc)?.is_truthy()? {
        let mut held = true;
        let age: f64 = lock_function(py, "lock_age", &doc)?.extract()?;
        if age > expiry(py, "DOCUMENT_LOCK_EXPIRY")? {
            lock_function(py, "delete_lock", &doc)?;
            held = false;
        }
        if timeout.is_truthy()? {
            for _ in builtin(py, "range")?.call1((timeout,))?.try_iter()? {
                py.module("time")?.call_method1("sleep", (1,))?;
                if !lock_function(py, "lock_exists", &doc)?.is_truthy()? {
                    held = false;
                    break;
                }
            }
        }
        if held {
            return Err(PyErr::from_value(
                frappe(py)?.getattr("DocumentLockedError")?.call0()?,
            ));
        }
    }
    lock_function(py, "create_lock", &doc)?;
    local(py)?
        .getattr("locked_documents")?
        .call_method1("append", (doc,))?;
    Ok(())
}

/// `unlock(self)` (document.py:2253-2257).
#[pyfunction]
fn doc_unlock(py: Python<'_>, doc: Bound<'_, PyAny>) -> PyResult<()> {
    lock_function(py, "delete_lock", &doc)?;
    let locked = local(py)?.getattr("locked_documents")?;
    if locked.contains(&doc)? {
        locked.call_method1("remove", (doc,))?;
    }
    Ok(())
}

/// `queue_action(self, action, **kwargs)` (document.py:2202-2229).
#[pyfunction]
fn doc_queue_action<'py>(
    py: Python<'py>,
    doc: Bound<'py, PyAny>,
    action: Bound<'py, PyAny>,
    kwargs: Bound<'py, PyDict>,
) -> R<'py> {
    let inner = format!("_{}", action.str()?);
    let action = if doc.hasattr(inner.as_str())? {
        s(py, &inner)
    } else {
        action
    };
    doc.call_method0("check_if_locked")?;
    doc.call_method0("lock")?;
    let after_commit = kwargs.call_method1("pop", ("enqueue_after_commit", py.None()))?;
    let after_commit = if after_commit.is_none() {
        b(py, true)
    } else {
        after_commit
    };
    if after_commit.is_truthy()? {
        db(py)?
            .getattr("after_rollback")?
            .call_method1("add", (doc.getattr("unlock")?,))?;
    }
    let args = PyDict::new(py);
    args.set_item("__doctype", doc.getattr("doctype")?)?;
    args.set_item("__name", doc.getattr("name")?)?;
    args.set_item("__action", action)?;
    args.set_item("enqueue_after_commit", after_commit.is_truthy()?)?;
    args.update(kwargs.as_mapping())?;
    mattr(py, "frappe.utils.background_jobs", "enqueue")?
        .call(("frappe.model.document.execute_action",), Some(&args))
}

/// `execute_action(__doctype, __name, __action, **kwargs)` (document.py:3753-3769).
#[pyfunction]
fn doc_execute_action<'py>(
    py: Python<'py>,
    doctype: Bound<'py, PyAny>,
    name: Bound<'py, PyAny>,
    action: Bound<'py, PyAny>,
    kwargs: Bound<'py, PyDict>,
) -> PyResult<()> {
    let doc = frappe(py)?.getattr("get_doc")?.call1((doctype, name))?;
    doc.call_method0("unlock")?;
    let act = builtin(py, "getattr")?
        .call1((&doc, action))
        .and_then(|f| f.call((), Some(&kwargs)));
    if let Err(e) = act {
        // what is not built fails the job: the comment could show an earlier message in its place
        if !may_swallow(py, &e) {
            return Err(e);
        }
        db(py)?.call_method0("rollback")?;
        let log = local(py)?.getattr("message_log")?;
        let msg = if log.is_truthy()? {
            log.get_item(-1)?.call_method1("get", ("message",))?
        } else {
            let text = crate::jobs::traceback_text(py, &e)?;
            s(py, &format!("<pre><code>{text}</pre></code>"))
        };
        let text = tr(py, "Action Failed")?.add("<br><br>")?.add(msg)?;
        doc.call_method1("add_comment", ("Comment", text))?;
    }
    doc.call_method0("notify_update")?;
    Ok(())
}

/// `unlock_document(doctype, name)` (document.py:3836-3841).
#[pyfunction]
fn doc_unlock_document<'py>(
    py: Python<'py>,
    doctype: Bound<'py, PyAny>,
    name: Bound<'py, PyAny>,
) -> PyResult<()> {
    let f = frappe(py)?;
    let doc = f.getattr("get_lazy_doc")?.call1((doctype, name))?;
    doc.call_method1("check_permission", ("write",))?;
    doc.call_method0("unlock")?;
    f.getattr("msgprint")?.call(
        (tr(py, "Document Unlocked")?,),
        Some(&kw(py, &[("alert", b(py, true))])?),
    )?;
    Ok(())
}

pub(crate) fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    for f in [
        wrap_pyfunction!(bulk_update_run, module)?,
        wrap_pyfunction!(bulk_update_submit_cancel_or_update_docs, module)?,
        wrap_pyfunction!(bulk_update_bulk_action, module)?,
        wrap_pyfunction!(submission_queue_submission, module)?,
        wrap_pyfunction!(submission_queue_update_job_id, module)?,
        wrap_pyfunction!(submission_queue_after_insert, module)?,
        wrap_pyfunction!(submission_queue_background_submission, module)?,
        wrap_pyfunction!(submission_queue_notify, module)?,
        wrap_pyfunction!(submission_queue_unlock_doc, module)?,
        wrap_pyfunction!(submission_queue_get_latest_submissions, module)?,
        wrap_pyfunction!(submission_queue_format_tb, module)?,
        wrap_pyfunction!(file_lock_path, module)?,
        wrap_pyfunction!(file_lock_create, module)?,
        wrap_pyfunction!(file_lock_exists, module)?,
        wrap_pyfunction!(file_lock_age, module)?,
        wrap_pyfunction!(file_lock_check, module)?,
        wrap_pyfunction!(file_lock_delete, module)?,
        wrap_pyfunction!(file_lock_release_document_locks, module)?,
        wrap_pyfunction!(doc_is_locked, module)?,
        wrap_pyfunction!(doc_lock, module)?,
        wrap_pyfunction!(doc_unlock, module)?,
        wrap_pyfunction!(doc_queue_action, module)?,
        wrap_pyfunction!(doc_execute_action, module)?,
        wrap_pyfunction!(doc_unlock_document, module)?,
    ] {
        module.add_function(f)?;
    }
    Ok(())
}
