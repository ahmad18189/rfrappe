//! Prepared Report (BOT-03 batch 5d, decision 0009, E;
//! frappe:frappe/core/doctype/prepared_report/prepared_report.py): the controller, the job that makes a
//! result, asking for one, stopping, expiring and deleting, who may read one, and the CSV made from one.
//! Also `UserPermissions.get_all_reports` (frappe:frappe/desk/desk_views.py:170-305), which decides that.
//!
//! The rows, the job and the stored file are stock's, so either side can make a result and either side
//! can read it. Functions are looked up in the controller's module by stock's names when they are used.
//!
//! An error while a result is made is stored in it, as in stock, and so is "not built".

use crate::desk_assign::{b, bold, db, mattr, none, o, session_user, throw, tr};
use crate::jobs::{redis_conn, traceback_text};
use crate::report::get;
use crate::site::Ctx;
use crate::utils::{frappe, kw, local, pystr, s, R};
use pyo3::exceptions::{PyException, PyNotImplementedError};
use pyo3::prelude::*;
use pyo3::types::{PyDict, PyList, PySlice, PyString};

const MODULE: &str = "frappe.core.doctype.prepared_report.prepared_report";
const DOCTYPE: &str = "Prepared Report";
/// `DeskViews.CACHE_EXPIRY` (desk_views.py:17).
const ALLOWED_REPORTS_EXPIRY: i64 = 6 * 60 * 60;

/// A name of the controller's module, looked up when it is used.
fn here<'py>(py: Python<'py>, name: &str) -> R<'py> {
    mattr(py, MODULE, name)
}

fn now(py: Python<'_>) -> R<'_> {
    mattr(py, "frappe.utils", "now")?.call0()
}

/// `value[:end]`, as Python slices it.
fn upto<'py>(value: &Bound<'py, PyAny>, end: isize) -> R<'py> {
    value.get_item(PySlice::new(value.py(), 0, end, 1))
}

/// `frappe.as_json(value, indent=None, separators=(",", ":"))`.
fn compact_json<'py>(py: Python<'py>, value: &Bound<'py, PyAny>) -> R<'py> {
    let how = kw(
        py,
        &[("indent", none(py)), ("separators", o(py, (",", ":"))?)],
    )?;
    frappe(py)?.getattr("as_json")?.call((value,), Some(&how))
}

/// `add_data_to_monitor(name=value)`.
fn monitor<'py>(py: Python<'py>, name: &str, value: Bound<'py, PyAny>) -> PyResult<()> {
    here(py, "add_data_to_monitor")?.call((), Some(&kw(py, &[(name, value)])?))?;
    Ok(())
}

fn set_job_status<'py>(
    py: Python<'py>,
    name: Bound<'py, PyAny>,
    values: &[(&str, Bound<'py, PyAny>)],
) -> PyResult<()> {
    db(py)?.call_method1("set_value", (DOCTYPE, name, kw(py, values)?))?;
    Ok(())
}

// ---- the controller --------------------------------------------------------------------------------

/// `clear_old_logs` (prepared_report.py:57-64).
#[pyfunction]
fn prepared_report_clear_old_logs(py: Python<'_>, days: Bound<'_, PyAny>) -> PyResult<()> {
    let utils = |name: &str| mattr(py, "frappe.utils", name);
    let oldest = utils("add_days")?.call1((utils("now")?.call0()?, days.neg()?))?;
    let filters = PyDict::new(py);
    filters.set_item("creation", PyList::new(py, [s(py, "<"), oldest])?)?;
    let old = frappe(py)?.getattr("get_all")?.call(
        (DOCTYPE,),
        Some(&kw(py, &[("filters", filters.into_any())])?),
    )?;
    for batch in utils("create_batch")?.call1((old, 100))?.try_iter()? {
        let job = kw(
            py,
            &[
                ("method", here(py, "delete_prepared_reports")?),
                ("reports", batch?),
            ],
        )?;
        here(py, "enqueue")?.call((), Some(&job))?;
    }
    Ok(())
}

/// What `on_trash` does with the job, through stock's virtual `RQ Job`
/// (frappe:frappe/core/doctype/rq_job/rq_job.py:30-40, 64-77, 123-134).
fn end_job(doc: &Bound<'_, PyAny>) -> PyResult<()> {
    let py = doc.py();
    let job_id = doc.getattr("job_id")?;
    // A result that is still queued has no `job_id` yet: nothing to end, as in stock.
    if job_id.is_none() {
        return Ok(());
    }
    let own = kw(py, &[("connection", redis_conn(py)?)])?;
    let job = mattr(py, "rq.job", "Job")?.call_method("fetch", (&job_id,), Some(&own))?;
    let site = pystr(&local(py)?.getattr("site")?)?;
    if !pystr(&job.getattr("id")?)?.starts_with(&format!("{site}||")) {
        return Ok(());
    }
    // `serialize_job` reads the job's call; one that cannot be read is left alone.
    mattr(py, "frappe.utils.background_jobs", "get_queue_args")?.call1((&job,))?;
    frappe(py)?
        .getattr("only_for")?
        .call1(("System Manager",))?;
    if !doc.getattr("status")?.eq("Started")? {
        job.call_method0("delete")?;
        return Ok(());
    }
    stop_job(py, &job_id)?;
    Ok(())
}

/// `send_stop_job_command`; False after the message that the job is not running.
fn stop_job<'py>(py: Python<'py>, job_id: &Bound<'py, PyAny>) -> PyResult<bool> {
    let args = kw(
        py,
        &[("connection", redis_conn(py)?), ("job_id", job_id.clone())],
    )?;
    match here(py, "send_stop_job_command")?.call((), Some(&args)) {
        Ok(_) => Ok(true),
        Err(e) if e.value(py).is_instance(&here(py, "InvalidJobOperation")?)? => {
            let title = kw(py, &[("title", tr(py, "Invalid Operation")?)])?;
            frappe(py)?
                .getattr("msgprint")?
                .call((tr(py, "Job is not running.")?,), Some(&title))?;
            Ok(false)
        }
        Err(e) => Err(e),
    }
}

/// `on_trash` (prepared_report.py:69-76): the job goes with the row; an error there is passed over.
#[pyfunction]
fn prepared_report_on_trash(doc: Bound<'_, PyAny>) -> PyResult<()> {
    let py = doc.py();
    let status = doc.getattr("status")?;
    if !status.eq("Started")? && !status.eq("Queued")? {
        return Ok(());
    }
    match end_job(&doc) {
        Err(e)
            if e.is_instance_of::<PyNotImplementedError>(py)
                || !e.is_instance_of::<PyException>(py) =>
        {
            Err(e)
        }
        _ => Ok(()),
    }
}

/// `after_insert` (prepared_report.py:78-87): the job, pushed when the row is committed.
#[pyfunction]
fn prepared_report_after_insert(doc: Bound<'_, PyAny>) -> PyResult<()> {
    let py = doc.py();
    let mut timeout = frappe(py)?.getattr("get_value")?.call1((
        "Report",
        doc.getattr("report_name")?,
        "timeout",
    ))?;
    if !timeout.is_truthy()? {
        timeout = here(py, "REPORT_TIMEOUT")?;
    }
    let job = kw(
        py,
        &[
            ("queue", s(py, "long")),
            ("prepared_report", doc.getattr("name")?),
            ("timeout", timeout),
            ("enqueue_after_commit", b(py, true)),
            ("at_front_when_starved", b(py, true)),
        ],
    )?;
    here(py, "enqueue")?.call((here(py, "generate_report")?,), Some(&job))?;
    Ok(())
}

/// `get_prepared_data` (prepared_report.py:89-104): the first attached file whose URL ends in .gz,
/// unpacked.
#[pyfunction]
fn prepared_report_get_prepared_data<'py>(
    doc: Bound<'py, PyAny>,
    with_file_name: Bound<'py, PyAny>,
) -> R<'py> {
    let py = doc.py();
    let files =
        here(py, "get_attachments")?.call1((doc.getattr("doctype")?, doc.getattr("name")?))?;
    if !files.is_truthy()? {
        let msg = tr(py, "No attachment found for the prepared report")?;
        return Err(throw(py, &msg, None, Some(tr(py, "Attachment Not Found")?)));
    }
    let mut attached = none(py);
    for file in files.try_iter()? {
        let file = file?;
        if file
            .getattr("file_url")?
            .call_method1("endswith", (".gz",))?
            .is_truthy()?
        {
            attached = file;
            break;
        }
    }
    let file = frappe(py)?
        .getattr("get_doc")?
        .call1(("File", attached.getattr("name")?))?;
    let data = mattr(py, "gzip", "decompress")?.call1((file.call_method0("get_content")?,))?;
    if with_file_name.is_truthy()? {
        return o(py, (data, attached.getattr("file_name")?));
    }
    Ok(data)
}

// ---- making a result --------------------------------------------------------------------------------

/// The body of `generate_report`'s `try` (prepared_report.py:115-130).
fn make_result<'py>(instance: &Bound<'py, PyAny>, mut report: Bound<'py, PyAny>) -> PyResult<()> {
    let py = instance.py();
    report.setattr("custom_columns", PyList::empty(py))?;
    if report.getattr("report_type")?.eq("Custom Report")? {
        let custom = report;
        report = frappe(py)?
            .getattr("get_doc")?
            .call1(("Report", custom.getattr("reference_report")?))?;
        let saved = custom.getattr("json")?;
        if saved.is_truthy()? {
            let saved = mattr(py, "json", "loads")?.call1((saved,))?;
            if saved.is_truthy()? {
                report.setattr("custom_columns", saved.get_item("columns")?)?;
            }
        }
    }
    let wanted = kw(
        py,
        &[
            ("report", report),
            ("filters", instance.getattr("filters")?),
            ("user", instance.getattr("owner")?),
        ],
    )?;
    let result = here(py, "generate_report_result")?.call((), Some(&wanted))?;
    here(py, "create_json_gz_file")?.call1((
        result,
        instance.getattr("doctype")?,
        instance.getattr("name")?,
        instance.getattr("report_name")?,
    ))?;
    instance.setattr("status", "Completed")
}

/// `instance.save(ignore_permissions=True)`.
fn save(instance: &Bound<'_, PyAny>) -> PyResult<()> {
    let py = instance.py();
    let how = kw(py, &[("ignore_permissions", b(py, true))])?;
    instance.call_method("save", (), Some(&how))?;
    Ok(())
}

/// `generate_report` (prepared_report.py:107-145), the job. The traceback of an error is stored without
/// the values of its variables, which stock adds in developer mode only.
#[pyfunction]
fn prepared_report_generate_report(
    py: Python<'_>,
    prepared_report: Bound<'_, PyAny>,
) -> PyResult<()> {
    here(py, "update_job_id")?.call1((&prepared_report,))?;
    let get_doc = frappe(py)?.getattr("get_doc")?;
    let instance = get_doc.call1((DOCTYPE, prepared_report))?;
    let report_name = instance.getattr("report_name")?;
    let report = get_doc.call1(("Report", &report_name))?;
    monitor(py, "report", report_name)?;
    if let Err(e) = make_result(&instance, report) {
        if !e.is_instance_of::<PyException>(py) {
            return Err(e);
        }
        let error = kw(py, &[("error", s(py, &traceback_text(py, &e)?))])?;
        here(py, "_save_error")?.call((&instance,), Some(&error))?;
        here(py, "notify_report_status")?.call1((instance,))?;
        return Ok(());
    }
    instance.call_method0("reload")?;
    instance.setattr("status", "Completed")?;
    instance.setattr("report_end_time", now(py)?)?;
    let whole = mattr(py, "resource", "RUSAGE_SELF")?;
    let peak = mattr(py, "resource", "getrusage")?
        .call1((whole,))?
        .getattr("ru_maxrss")?;
    instance.setattr("peak_memory_usage", &peak)?;
    monitor(py, "peak_memory_usage", peak)?;
    save(&instance)?;
    here(py, "notify_report_status")?.call1((instance,))?;
    Ok(())
}

/// `notify_report_status` (prepared_report.py:148-180): a Notification Log and an event for the owner.
#[pyfunction]
fn prepared_report_notify_report_status(instance: Bound<'_, PyAny>) -> PyResult<()> {
    let py = instance.py();
    let f = frappe(py)?;
    let status = instance.getattr("status")?;
    let completed = status.eq("Completed")?;
    if !completed && !status.eq("Error")? {
        return Ok(());
    }
    let report_name = instance.getattr("report_name")?;
    let text = if completed {
        "Report {0} is ready."
    } else {
        "Report {0} failed to generate."
    };
    let mut subject = tr(py, text)?.call_method1("format", (bold(py, &report_name)?,))?;
    if !completed {
        let error =
            here(py, "get_user_facing_error")?.call1((instance.getattr("error_message")?,))?;
        if error.is_truthy()? {
            let context = kw(py, &[("context", s(py, "Prepared Report Notification"))])?;
            subject = f
                .getattr("_")?
                .call(("{0} Error: {1}",), Some(&context))?
                .call_method1("format", (subject, error))?;
        }
    }
    let name = instance.getattr("name")?;
    let owner = instance.getattr("owner")?;
    // get_url_to_report_with_filters (frappe:frappe/utils/data.py:2180-2185).
    let safe = kw(py, &[("safe", s(py, ""))])?;
    let quoted = mattr(py, "urllib.parse", "quote")?
        .call((crate::utils::cstr_obj(py, &report_name)?,), Some(&safe))?;
    let uri = format!(
        "/desk/query-report/{}?prepared_report_name={}",
        pystr(&quoted)?,
        pystr(&name.str()?.into_any())?
    );
    let link =
        mattr(py, "frappe.utils", "get_url")?.call((), Some(&kw(py, &[("uri", s(py, &uri))])?))?;
    let log = kw(
        py,
        &[
            ("doctype", s(py, "Notification Log")),
            ("subject", subject),
            ("for_user", owner.clone()),
            ("document_type", s(py, "Report")),
            ("document_name", report_name.clone()),
            ("link", link),
            ("type", s(py, "Alert")),
        ],
    )?;
    insert(py, log)?;
    let message = kw(py, &[("report_name", report_name), ("name", name)])?;
    let to = kw(py, &[("user", owner), ("after_commit", b(py, true))])?;
    f.getattr("publish_realtime")?
        .call(("report_processed", message), Some(&to))?;
    Ok(())
}

/// `frappe.get_doc(values).insert(ignore_permissions=True)`.
fn insert<'py>(py: Python<'py>, values: Bound<'py, PyDict>) -> R<'py> {
    let doc = frappe(py)?.getattr("get_doc")?.call1((values,))?;
    let how = kw(py, &[("ignore_permissions", b(py, true))])?;
    doc.call_method("insert", (), Some(&how))?;
    Ok(doc)
}

/// `_save_error` (prepared_report.py:184-189) under `dangerously_reconnect_on_connection_abort`
/// (frappe:frappe/database/utils.py:173-193): when the connection is gone, once more on a new one.
#[pyfunction]
fn prepared_report_save_error<'py>(
    instance: Bound<'py, PyAny>,
    error: Bound<'py, PyAny>,
) -> PyResult<()> {
    let py = instance.py();
    let store = || -> PyResult<()> {
        instance.call_method0("reload")?;
        instance.setattr("status", "Error")?;
        instance.setattr("error_message", &error)?;
        instance.setattr("report_end_time", now(py)?)?;
        save(&instance)
    };
    let Err(e) = store() else {
        return Ok(());
    };
    let database = db(py)?;
    for class in ["InterfaceError", "OperationalError"] {
        if e.value(py).is_instance(&database.getattr(class)?)? {
            let how = kw(py, &[("set_admin_as_user", b(py, false))])?;
            frappe(py)?.getattr("connect")?.call((), Some(&how))?;
            return store();
        }
    }
    Err(e)
}

/// `update_job_id` (prepared_report.py:192-204).
#[pyfunction]
fn prepared_report_update_job_id<'py>(
    py: Python<'py>,
    prepared_report: Bound<'py, PyAny>,
) -> PyResult<()> {
    let mut job = here(py, "get_current_job")?.call0()?;
    if job.is_truthy()? {
        job = job.getattr("id")?;
    }
    set_job_status(
        py,
        prepared_report,
        &[("job_id", job), ("status", s(py, "Started"))],
    )?;
    db(py)?.call_method0("commit")?;
    Ok(())
}

/// `create_json_gz_file` (prepared_report.py:325-346).
#[pyfunction]
fn prepared_report_create_json_gz_file<'py>(
    py: Python<'py>,
    data: Bound<'py, PyAny>,
    dt: Bound<'py, PyAny>,
    dn: Bound<'py, PyAny>,
    report_name: Bound<'py, PyAny>,
) -> PyResult<()> {
    let day = mattr(py, "frappe.utils.data", "format_datetime")?.call1((now(py)?, "Y-m-d-H-M"))?;
    let scrubbed = frappe(py)?.getattr("scrub")?.call1((report_name,))?;
    let file_name = format!(
        "{}_{}.json.gz",
        pystr(&scrubbed.str()?.into_any())?,
        pystr(&day.str()?.into_any())?
    );
    let content = crate::file_doc::safe_encode(&compact_json(py, &data)?)?;
    let content = mattr(py, "gzip", "compress")?
        .call((content,), Some(&kw(py, &[("compresslevel", o(py, 5)?)])?))?;
    attach(py, s(py, &file_name), dt, dn, content)?;
    Ok(())
}

/// A private File with this content on a document, of any size.
fn attach<'py>(
    py: Python<'py>,
    file_name: Bound<'py, PyAny>,
    dt: Bound<'py, PyAny>,
    dn: Bound<'py, PyAny>,
    content: Bound<'py, PyAny>,
) -> R<'py> {
    let values = kw(
        py,
        &[
            ("doctype", s(py, "File")),
            ("file_name", file_name),
            ("attached_to_doctype", dt),
            ("attached_to_name", dn),
            ("content", content),
            ("is_private", o(py, 1)?),
        ],
    )?;
    let file = frappe(py)?.getattr("get_doc")?.call1((values,))?;
    file.getattr("flags")?
        .setattr("skip_file_size_check", true)?;
    save(&file)?;
    Ok(file)
}

// ---- asking, stopping, finding -----------------------------------------------------------------------

/// `make_prepared_report` (prepared_report.py:208-221).
#[pyfunction]
fn prepared_report_make_prepared_report<'py>(
    py: Python<'py>,
    report_name: Bound<'py, PyAny>,
    filters: Bound<'py, PyAny>,
) -> R<'py> {
    mattr(py, "frappe.desk.query_report", "get_report_doc")?.call1((&report_name,))?;
    let filters = here(py, "process_filters_for_prepared_report")?.call1((filters,))?;
    let doc = insert(
        py,
        kw(
            py,
            &[
                ("doctype", s(py, DOCTYPE)),
                ("report_name", report_name),
                ("filters", filters),
            ],
        )?,
    )?;
    Ok(kw(py, &[("name", doc.getattr("name")?)])?.into_any())
}

/// `stop_prepared_report` (prepared_report.py:225-243).
#[pyfunction]
fn prepared_report_stop_prepared_report<'py>(
    py: Python<'py>,
    report_name: Bound<'py, PyAny>,
) -> PyResult<()> {
    let f = frappe(py)?;
    let doc = f.getattr("get_doc")?.call1((DOCTYPE, report_name))?;
    doc.call_method1("check_permission", ("write",))?;
    let job_id = doc.getattr("job_id")?;
    let site = pystr(&local(py)?.getattr("site")?)?;
    if !job_id
        .call_method1("startswith", (format!("{site}||"),))?
        .is_truthy()?
    {
        let msg = s(py, &format!("Invalid job_id: must start with {site}"));
        return Err(throw(py, &msg, None, None));
    }
    if !stop_job(py, &job_id)? {
        return Ok(());
    }
    set_job_status(py, doc.getattr("name")?, &[("status", s(py, "Cancelled"))])?;
    let how = kw(py, &[("alert", b(py, true)), ("indicator", s(py, "green"))])?;
    f.getattr("msgprint")?
        .call((tr(py, "Job stopped successfully")?,), Some(&how))?;
    Ok(())
}

/// `process_filters_for_prepared_report` (prepared_report.py:246-254): one text for equal filters.
#[pyfunction]
fn prepared_report_process_filters<'py>(py: Python<'py>, mut filters: Bound<'py, PyAny>) -> R<'py> {
    if filters.is_instance_of::<PyString>() {
        filters = mattr(py, "json", "loads")?.call1((filters,))?;
    }
    compact_json(py, &filters)
}

/// `get_reports_in_queued_state` (prepared_report.py:258-267).
#[pyfunction]
fn prepared_report_get_reports_in_queued_state<'py>(
    py: Python<'py>,
    report_name: Bound<'py, PyAny>,
    filters: Bound<'py, PyAny>,
) -> R<'py> {
    let filters = here(py, "process_filters_for_prepared_report")?.call1((filters,))?;
    let wanted = kw(
        py,
        &[
            ("report_name", report_name),
            ("filters", filters),
            ("status", o(py, ("in", ("Queued", "Started")))?),
            ("owner", session_user(py)?),
        ],
    )?;
    frappe(py)?.getattr("get_all")?.call(
        (DOCTYPE,),
        Some(&kw(py, &[("filters", wanted.into_any())])?),
    )
}

/// `get_last_processed_prepared_report` (prepared_report.py:270-280).
#[pyfunction]
fn prepared_report_get_last_processed<'py>(
    py: Python<'py>,
    filters: Bound<'py, PyAny>,
    user: Bound<'py, PyAny>,
    report_name: Bound<'py, PyAny>,
) -> R<'py> {
    let filters = here(py, "process_filters_for_prepared_report")?.call1((filters,))?;
    let wanted = kw(
        py,
        &[
            ("status", o(py, ("in", ("Completed", "Error")))?),
            ("filters", filters),
            ("owner", user),
            ("report_name", report_name),
        ],
    )?;
    let how = kw(
        py,
        &[
            ("filters", wanted.into_any()),
            ("order_by", s(py, "creation desc")),
        ],
    )?;
    db(py)?.call_method("get_value", (DOCTYPE,), Some(&how))
}

/// `expire_stalled_report` (prepared_report.py:283-313): results that started more than
/// `FAILURE_THRESHOLD` seconds ago.
#[pyfunction]
fn prepared_report_expire_stalled_report(py: Python<'_>) -> PyResult<()> {
    let ago = kw(
        py,
        &[
            ("seconds", here(py, "FAILURE_THRESHOLD")?.neg()?),
            ("as_datetime", b(py, true)),
        ],
    )?;
    let since = here(py, "add_to_date")?.call((here(py, "now")?.call0()?,), Some(&ago))?;
    let filters = kw(
        py,
        &[
            ("status", s(py, "Started")),
            ("creation", o(py, ("<", since))?),
        ],
    )?;
    let wanted = kw(
        py,
        &[
            ("filters", filters.into_any()),
            (
                "fields",
                PyList::new(py, ["name", "report_name", "owner"])?.into_any(),
            ),
        ],
    )?;
    let stalled = frappe(py)?
        .getattr("get_all")?
        .call((DOCTYPE,), Some(&wanted))?;
    if !stalled.is_truthy()? {
        return Ok(());
    }
    let error = tr(py, "Report timed out.")?;
    let names = PyList::empty(py);
    for row in stalled.try_iter()? {
        names.append(row?.getattr("name")?)?;
    }
    let values = kw(
        py,
        &[
            ("status", s(py, "Error")),
            ("error_message", error.clone()),
            ("report_end_time", here(py, "now")?.call0()?),
        ],
    )?;
    let which = kw(py, &[("name", o(py, ("in", names))?)])?;
    db(py)?.call_method(
        "set_value",
        (DOCTYPE, which, values),
        Some(&kw(py, &[("update_modified", b(py, false))])?),
    )?;
    for row in stalled.try_iter()? {
        let row = row?;
        row.setattr("status", "Error")?;
        row.setattr("error_message", &error)?;
        here(py, "notify_report_status")?.call1((row,))?;
    }
    Ok(())
}

/// `delete_prepared_reports` (prepared_report.py:317-322).
#[pyfunction]
fn prepared_report_delete_prepared_reports(
    py: Python<'_>,
    reports: Bound<'_, PyAny>,
) -> PyResult<()> {
    let f = frappe(py)?;
    let reports = f.getattr("parse_json")?.call1((reports,))?;
    for report in reports.try_iter()? {
        let doc = f
            .getattr("get_doc")?
            .call1((DOCTYPE, report?.get_item("name")?))?;
        doc.call_method1("check_permission", ("read",))?;
        let how = kw(
            py,
            &[
                ("ignore_permissions", b(py, true)),
                ("delete_permanently", b(py, true)),
            ],
        )?;
        doc.call_method("delete", (), Some(&how))?;
    }
    Ok(())
}

/// `download_attachment` (prepared_report.py:351-359).
#[pyfunction]
fn prepared_report_download_attachment<'py>(
    py: Python<'py>,
    dn: Bound<'py, PyAny>,
) -> PyResult<()> {
    let f = frappe(py)?;
    let doc = f.getattr("get_doc")?.call1((DOCTYPE, dn))?;
    let of = kw(py, &[("doc", doc.clone())])?;
    if !f
        .getattr("has_permission")?
        .call((DOCTYPE, "read"), Some(&of))?
        .is_truthy()?
    {
        let msg = tr(py, "Cannot Download Report due to insufficient permissions")?;
        return Err(throw(py, &msg, None, None));
    }
    let named = kw(py, &[("with_file_name", b(py, true))])?;
    let found = doc.call_method("get_prepared_data", (), Some(&named))?;
    let response = local(py)?.getattr("response")?;
    response.setattr("filename", upto(&found.get_item(1)?, -3)?)?;
    response.setattr("filecontent", found.get_item(0)?)?;
    response.setattr("type", "binary")
}

// ---- who may read a result ------------------------------------------------------------------------------

/// What the two handlers begin with (prepared_report.py:362-375, 383-396): the reports they compare with and
/// the user, or None where stock returns before that. The look-ups and their order are stock's; "b5p sec
/// Prepared Report handlers" compares them.
fn readable<'py>(
    py: Python<'py>,
    user: &str,
) -> PyResult<Option<(Bound<'py, PyAny>, Bound<'py, PyAny>)>> {
    if user == "Administrator" {
        return Ok(None);
    }
    let user = mattr(py, "frappe.utils.user", "UserPermissions")?.call1((user,))?;
    if user.getattr("roles")?.contains("System Manager")? {
        return Ok(None);
    }
    Ok(Some((user.call_method0("get_all_reports")?, user)))
}

/// `get_permission_query_condition` (prepared_report.py:362-380).
pub(crate) fn query_condition<'py>(py: Python<'py>, user: &str) -> R<'py> {
    let Some((reports, _)) = readable(py, user)? else {
        return Ok(none(py));
    };
    let escape = |v: &Bound<'py, PyAny>| -> PyResult<String> {
        pystr(&db(py)?.call_method1("escape", (v,))?)
    };
    let names: Vec<String> = reports
        .try_iter()?
        .map(|report| escape(&report?))
        .collect::<PyResult<_>>()?;
    let text = format!(
        "`tabPrepared Report`.report_name in ({}) and `tabPrepared Report`.owner = {}",
        names.join(","),
        escape(&s(py, user))?
    );
    Ok(s(py, &text))
}

/// `has_permission` (prepared_report.py:383-396): the user's own result of a report the user may run.
pub(crate) fn has_permission<'py>(
    py: Python<'py>,
    doc: &Bound<'py, PyAny>,
    user: &str,
) -> PyResult<bool> {
    let Some((reports, user)) = readable(py, user)? else {
        return Ok(true);
    };
    Ok(reports.contains(doc.getattr("report_name")?)?
        && doc.getattr("owner")?.eq(user.getattr("name")?)?)
}

/// The rows of one of `_build_user_pages_or_reports`' statements, into `allowed`: the first statement to
/// name a report has it. `at` is where the title, ref_doctype and module are.
fn add_reports<'py>(
    allowed: &Bound<'py, PyDict>,
    rows: &Bound<'py, PyAny>,
    at: [usize; 3],
    custom: bool,
) -> PyResult<()> {
    let py = allowed.py();
    for row in rows.try_iter()? {
        let row = row?;
        let name = row.get_item(0)?;
        if !custom && allowed.contains(&name)? {
            continue;
        }
        let [title, ref_doctype, module] = at;
        let values = PyDict::new(py);
        values.set_item("modified", row.get_item(1)?)?;
        values.set_item("title", row.get_item(title)?)?;
        // The order of the keys is stock's.
        if custom {
            values.set_item("ref_doctype", row.get_item(ref_doctype)?)?;
            values.set_item("module", row.get_item(module)?)?;
        } else {
            values.set_item("module", row.get_item(module)?)?;
            values.set_item("ref_doctype", row.get_item(ref_doctype)?)?;
        }
        allowed.set_item(name, values)?;
    }
    Ok(())
}

/// `DeskViews._build_user_pages_or_reports("Report", user)` (desk_views.py:180-305).
fn build_allowed_reports<'py>(py: Python<'py>, user: &Bound<'py, PyAny>) -> R<'py> {
    let f = frappe(py)?;
    let ctx = Ctx::new(py)?;
    let roles: Vec<Bound<'py, PyAny>> = f
        .getattr("get_roles")?
        .call1((user,))?
        .try_iter()?
        .collect::<PyResult<_>>()?;
    let marks = if roles.is_empty() {
        "NULL".to_string()
    } else {
        vec!["%s"; roles.len()].join(",")
    };
    let allowed = PyDict::new(py);
    let with = |more: &[i64]| -> PyResult<Vec<Bound<'py, PyAny>>> {
        let mut values = roles.clone();
        for v in more {
            values.push(o(py, *v)?);
        }
        Ok(values)
    };
    let rows = ctx.builder_sql(
        &format!(
            "SELECT `tabCustom Role`.`report` `name`,`tabCustom Role`.`modified`,\
             `tabCustom Role`.`ref_doctype`,`tabReport`.`name` `title`,`tabReport`.`ref_doctype`,\
             `tabReport`.`report_type`,`tabReport`.`module` \
             FROM `tabCustom Role`,`tabHas Role`,`tabReport` \
             WHERE `tabHas Role`.`parent`=`tabCustom Role`.`name` \
             AND `tabReport`.`name`=`tabCustom Role`.`report` AND `tabCustom Role`.`report` IS NOT NULL \
             AND `tabHas Role`.`role` IN ({marks}) AND `tabReport`.`disabled`=%s"
        ),
        with(&[0])?,
    )?;
    // Two columns are called ref_doctype: a dict of the row has the second, the Report's.
    add_reports(&allowed, &rows, [3, 4, 6], true)?;
    let rows = ctx.builder_sql(
        &format!(
            "SELECT DISTINCT `tabReport`.`name` `name`,`tabReport`.`modified`,`tabReport`.`name` `title`,\
             `tabReport`.`ref_doctype`,`tabReport`.`report_type`,`tabReport`.`module` \
             FROM `tabHas Role`,`tabReport` WHERE `tabHas Role`.`role` IN ({marks}) \
             AND `tabHas Role`.`parent`=`tabReport`.`name` AND `tabReport`.`name` NOT IN \
             (SELECT `report` FROM `tabCustom Role` WHERE `report` IS NOT NULL) \
             AND `tabReport`.`disabled`=%s"
        ),
        with(&[0])?,
    )?;
    add_reports(&allowed, &rows, [2, 3, 5], false)?;
    let rows = ctx.builder_sql(
        "SELECT `name`,`modified`,`name` `title`,`ref_doctype`,`report_type`,`module` FROM `tabReport` \
         WHERE (SELECT COUNT(*) FROM `tabHas Role` WHERE `tabHas Role`.`parent`=`tabReport`.`name`)=%s \
         AND `disabled`=%s",
        vec![o(py, 0)?, o(py, 0)?],
    )?;
    add_reports(&allowed, &rows, [2, 3, 5], false)?;

    let quiet = kw(py, &[("user", user.clone()), ("print_logs", b(py, false))])?;
    if !mattr(py, "frappe.permissions", "has_permission")?
        .call(("Report",), Some(&quiet))?
        .is_truthy()?
    {
        return Ok(PyDict::new(py).into_any());
    }
    let filters = PyDict::new(py);
    filters.set_item("name", ("in", allowed.call_method0("keys")?))?;
    let wanted = kw(
        py,
        &[
            (
                "fields",
                PyList::new(py, ["name", "report_type"])?.into_any(),
            ),
            ("filters", filters.into_any()),
            ("ignore_ifnull", b(py, true)),
            ("user", user.clone()),
        ],
    )?;
    let listed = f.getattr("get_list")?.call(("Report",), Some(&wanted))?;
    let permitted = PyDict::new(py);
    for row in listed.try_iter()? {
        let row = row?;
        let name = row.getattr("name")?;
        allowed
            .as_any()
            .get_item(&name)?
            .set_item("report_type", row.getattr("report_type")?)?;
        permitted.set_item(name, true)?;
    }
    for name in allowed.keys() {
        if !permitted.contains(&name)? {
            allowed.del_item(name)?;
        }
    }
    Ok(allowed.into_any())
}

/// `UserPermissions.get_all_reports` (frappe:frappe/utils/user.py:310-311): `DeskViews`' allowed
/// reports, built anew and stored for the readers that ask for the cached ones.
#[pyfunction]
fn prepared_report_all_reports(py: Python<'_>) -> R<'_> {
    let user = session_user(py)?;
    let reports = build_allowed_reports(py, &user)?;
    frappe(py)?.getattr("cache")?.call_method1(
        "set_value",
        ("has_role:Report", &reports, user, ALLOWED_REPORTS_EXPIRY),
    )?;
    Ok(reports)
}

/// The two handlers by their own names, for a caller that has them from the module. No user is the
/// session's.
#[pyfunction]
fn prepared_report_query_condition<'py>(py: Python<'py>, user: Bound<'py, PyAny>) -> R<'py> {
    query_condition(py, &asked_user(py, user)?)
}

#[pyfunction]
fn prepared_report_has_permission<'py>(
    py: Python<'py>,
    doc: Bound<'py, PyAny>,
    user: Bound<'py, PyAny>,
) -> PyResult<bool> {
    has_permission(py, &doc, &asked_user(py, user)?)
}

fn asked_user<'py>(py: Python<'py>, user: Bound<'py, PyAny>) -> PyResult<String> {
    if user.is_truthy()? {
        pystr(&user)
    } else {
        pystr(&session_user(py)?)
    }
}

// ---- the CSV of a result -----------------------------------------------------------------------------------

/// `enqueue_json_to_csv_conversion` (prepared_report.py:400-403).
#[pyfunction]
fn prepared_report_enqueue_json_to_csv_conversion<'py>(
    py: Python<'py>,
    name: Bound<'py, PyAny>,
) -> PyResult<()> {
    frappe(py)?
        .getattr("get_doc")?
        .call1((DOCTYPE, &name))?
        .call_method1("check_permission", ("read",))?;
    here(py, "_enqueue_json_to_csv_conversion")?.call1((name,))?;
    Ok(())
}

/// `_enqueue_json_to_csv_conversion` (prepared_report.py:406-407).
#[pyfunction]
fn prepared_report_enqueue_conversion<'py>(
    py: Python<'py>,
    name: Bound<'py, PyAny>,
) -> PyResult<()> {
    let job = kw(
        py,
        &[
            ("method", here(py, "convert_json_to_csv")?),
            ("queue", s(py, "long")),
            ("prepared_report_name", name),
        ],
    )?;
    here(py, "enqueue")?.call((), Some(&job))?;
    Ok(())
}

/// `parsed.get(key, [])`.
fn list_of<'py>(parsed: &Bound<'py, PyAny>, key: &str) -> R<'py> {
    parsed.call_method1("get", (key, PyList::empty(parsed.py())))
}

/// `convert_json_to_csv` (prepared_report.py:410-473), the job.
#[pyfunction]
fn prepared_report_convert_json_to_csv<'py>(
    py: Python<'py>,
    name: Bound<'py, PyAny>,
) -> PyResult<()> {
    let f = frappe(py)?;
    let doc = f.getattr("get_doc")?.call1((DOCTYPE, &name))?;
    let named = kw(py, &[("with_file_name", b(py, true))])?;
    let found = doc.call_method("get_prepared_data", (), Some(&named))?;
    let (content, file_name) = (found.get_item(0)?, found.get_item(1)?);
    let log = |text: String| f.getattr("log_error")?.call1((text, "CSV Conversion"));
    if !content.is_truthy()? {
        let name = pystr(&name.str()?.into_any())?;
        log(format!("No JSON content found for {name}"))?;
        return Ok(());
    }
    let parsed = mattr(py, "json", "loads")?.call1((content,))?;
    let columns = list_of(&parsed, "columns")?;
    let result = list_of(&parsed, "result")?;
    if !columns.is_truthy()? || !result.is_truthy()? {
        log("Columns or result is empty".to_string())?;
        return Ok(());
    }
    let mut fieldnames = Vec::new();
    for column in columns.try_iter()? {
        let fieldname = get(&column?, "fieldname")?;
        if fieldname.is_truthy()? {
            fieldnames.push(fieldname);
        }
    }
    let safe = mattr(py, "frappe.utils.csvutils", "escape_formula_injection")?;
    let output = mattr(py, "io", "StringIO")?.call0()?;
    let names = PyList::new(py, &fieldnames)?.into_any();
    let writer = mattr(py, "csv", "DictWriter")?
        .call((&output,), Some(&kw(py, &[("fieldnames", names)])?))?;
    let write = |cell: &dyn Fn(usize, &Bound<'py, PyAny>) -> R<'py>| -> PyResult<()> {
        let line = PyDict::new(py);
        for (at, field) in fieldnames.iter().enumerate() {
            line.set_item(field, safe.call1((cell(at, field)?,))?)?;
        }
        writer.call_method1("writerow", (line,))?;
        Ok(())
    };
    write(&|_, field| Ok(field.clone()))?;
    for row in result.try_iter()? {
        let row = row?;
        if row.is_instance_of::<PyDict>() {
            write(&|_, field| row.call_method1("get", (field, "")))?;
        } else {
            write(&|at, _| row.get_item(at))?;
        }
    }
    let text = output
        .call_method0("getvalue")?
        .call_method1("encode", ("utf-8",))?;
    let csv_name = format!("csv_{}.csv", pystr(&upto(&file_name, -8)?)?);
    let file = attach(py, s(py, &csv_name), s(py, DOCTYPE), name, text)?;
    let url = file.getattr("file_url")?;
    let mail = format!(
        "Click <a href=\"{}\" target=\"_blank\">here</a> to download the file.",
        pystr(&url)?
    );
    insert(
        py,
        kw(
            py,
            &[
                ("doctype", s(py, "Notification Log")),
                ("subject", s(py, "Your CSV file is ready for download")),
                ("email_content", s(py, &mail)),
                ("for_user", session_user(py)?),
                ("type", s(py, "Alert")),
                ("document_type", s(py, "File")),
                ("document_name", file.getattr("name")?),
                ("link", url),
            ],
        )?,
    )?;
    Ok(())
}

pub(crate) fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    for function in [
        wrap_pyfunction!(prepared_report_clear_old_logs, m)?,
        wrap_pyfunction!(prepared_report_on_trash, m)?,
        wrap_pyfunction!(prepared_report_after_insert, m)?,
        wrap_pyfunction!(prepared_report_get_prepared_data, m)?,
        wrap_pyfunction!(prepared_report_generate_report, m)?,
        wrap_pyfunction!(prepared_report_notify_report_status, m)?,
        wrap_pyfunction!(prepared_report_save_error, m)?,
        wrap_pyfunction!(prepared_report_update_job_id, m)?,
        wrap_pyfunction!(prepared_report_create_json_gz_file, m)?,
        wrap_pyfunction!(prepared_report_make_prepared_report, m)?,
        wrap_pyfunction!(prepared_report_stop_prepared_report, m)?,
        wrap_pyfunction!(prepared_report_process_filters, m)?,
        wrap_pyfunction!(prepared_report_get_reports_in_queued_state, m)?,
        wrap_pyfunction!(prepared_report_get_last_processed, m)?,
        wrap_pyfunction!(prepared_report_expire_stalled_report, m)?,
        wrap_pyfunction!(prepared_report_delete_prepared_reports, m)?,
        wrap_pyfunction!(prepared_report_download_attachment, m)?,
        wrap_pyfunction!(prepared_report_all_reports, m)?,
        wrap_pyfunction!(prepared_report_query_condition, m)?,
        wrap_pyfunction!(prepared_report_has_permission, m)?,
        wrap_pyfunction!(prepared_report_enqueue_json_to_csv_conversion, m)?,
        wrap_pyfunction!(prepared_report_enqueue_conversion, m)?,
        wrap_pyfunction!(prepared_report_convert_json_to_csv, m)?,
    ] {
        m.add_function(function)?;
    }
    Ok(())
}
