//! Exporting reports (BOT-03 batch 5d, decision 0009): `frappe.desk.query_report.export_query`
//! (frappe:frappe/desk/query_report.py:469-837), `frappe.desk.reportview.export_query` for the list and
//! the Report Builder (frappe:frappe/desk/reportview.py:458-801), the CSV and file helpers of
//! `frappe.desk.utils`, and the Access Log an export leaves.
//!
//! The rows come from `run` and from `DatabaseQuery`, so a file holds what the user would see on the
//! screen and no more. The workbook is written by `frappe.utils.xlsxutils`, the CSV by Python's `csv`, as
//! in stock.

use crate::desk::{json_loads, tr_fmt};
use crate::desk_assign::{b, is_exc, mattr, none, o, session_user, throw, tr};
use crate::imports::Modules;
use crate::report::{cint, get, is_str, or, QR};
use crate::utils::{builtin, frappe, kw, local, pystr, s, sbool_impl, R};
use pyo3::exceptions::{PyUnboundLocalError, PyValueError};
use pyo3::prelude::*;
use pyo3::types::{
    PyBool, PyDate, PyDelta, PyDict, PyFloat, PyInt, PyList, PySet, PyString, PyTime, PyTuple,
};

const RV: &str = "frappe.desk.reportview";
const UTILS: &str = "frappe.desk.utils";
const XLSX: &str = "frappe.utils.xlsxutils";
const FOLDER: &str = "Home/Exported Reports";
const IN_BACKGROUND: &str = "Your report is being generated in the background. You will receive an email on {0} with a download link once it is ready.";

fn here<'py>(py: Python<'py>, name: &str) -> R<'py> {
    mattr(py, QR, name)
}

/// A name of `frappe.desk.reportview`, looked up when it is used.
fn rv<'py>(py: Python<'py>, name: &str) -> R<'py> {
    mattr(py, RV, name)
}

fn du<'py>(py: Python<'py>, name: &str) -> R<'py> {
    mattr(py, UTILS, name)
}

/// The error of a Python function that reads a variable no branch has set.
fn unbound(name: &str) -> PyErr {
    PyUnboundLocalError::new_err(format!(
        "cannot access local variable '{name}' where it is not associated with a value"
    ))
}

// ---- frappe.permissions and the Access Log -----------------------------------------------------

/// `can_export` (frappe:frappe/permissions.py:663-671).
#[pyfunction]
fn permissions_can_export<'py>(
    py: Python<'py>,
    doctype: Bound<'py, PyAny>,
    raise_exception: Bound<'py, PyAny>,
    is_owner: Bound<'py, PyAny>,
) -> R<'py> {
    let f = frappe(py)?;
    if f.getattr("get_roles")?
        .call0()?
        .contains("System Manager")?
    {
        return Ok(b(py, true));
    }
    let rights = mattr(py, "frappe.permissions", "get_role_permissions")?
        .call((&doctype,), Some(&kw(py, &[("is_owner", is_owner)])?))?;
    let allowed = or(get(&rights, "export")?, || {
        get(&get(&rights, "if_owner")?, "export")
    })?;
    if !allowed.is_truthy()? && raise_exception.is_truthy()? {
        return Err(no_export(py, &doctype));
    }
    Ok(allowed)
}

/// `raise frappe.PermissionError(...)`, without a message on the screen, as stock raises it.
fn no_export(py: Python<'_>, doctype: &Bound<'_, PyAny>) -> PyErr {
    let raised = || -> PyResult<PyErr> {
        let msg = tr_fmt(py, "You are not allowed to export {} doctype", (doctype,))?;
        let class = frappe(py)?.getattr("PermissionError")?;
        Ok(PyErr::from_value(class.call1((msg,))?))
    };
    raised().unwrap_or_else(|e| e)
}

/// `save_to_db` (frappe:frappe/deferred_insert.py:28-52): the rows put aside in Redis, inserted, a commit after every
/// hundred. Rows whose insert must be tried again go back to the head of their queue with those not committed yet;
/// so do rows of a DocType that RFrappe cannot insert, which stock's scheduler then writes.
#[pyfunction]
fn deferred_insert_save_to_db(py: Python<'_>) -> PyResult<()> {
    const MODULE: &str = "frappe.deferred_insert";
    let f = frappe(py)?;
    let (cache, db, json) = (f.getattr("cache")?, f.getattr("db")?, py.module("json")?);
    let keys = cache.call_method1("get_keys", (mattr(py, MODULE, "queue_prefix")?,))?;
    for key in keys.try_iter()? {
        let key = key?;
        let queue = mattr(py, MODULE, "get_key_name")?.call1((&key,))?;
        let doctype = mattr(py, MODULE, "get_doctype_name")?.call1((&key,))?;
        let mut count = 0;
        let uncommitted = PyList::empty(py);
        while cache.call_method1("llen", (&queue,))?.gt(0)? && count <= 10000 {
            let text = cache
                .call_method1("lpop", (&queue,))?
                .call_method1("decode", ("utf-8",))?;
            let mut records = json.call_method1("loads", (text,))?;
            if records.is_instance_of::<PyDict>() {
                records = PyList::new(py, [records])?.into_any();
            }
            for (index, record) in records.try_iter()?.enumerate() {
                let record = record?;
                count += 1;
                match mattr(py, MODULE, "insert_record")?.call1((&record, &doctype)) {
                    Ok(inserted) if inserted.is_truthy()? => uncommitted.append(&record)?,
                    Ok(_) => {}
                    Err(e) => {
                        let again = e.is_instance(py, &f.getattr("QueryDeadlockError")?)
                            || e.is_instance(py, &f.getattr("QueryTimeoutError")?)
                            || e.is_instance_of::<pyo3::exceptions::PyNotImplementedError>(py);
                        if again {
                            db.call_method0("rollback")?;
                            let rest = records.get_item(pyo3::types::PySlice::new(
                                py,
                                index as isize,
                                isize::MAX,
                                1,
                            ))?;
                            let text = json.call_method1("dumps", (uncommitted.add(rest)?,))?;
                            cache.call_method1("lpush", (&queue, text))?;
                        }
                        return Err(e);
                    }
                }
                if count % 100 == 0 {
                    db.call_method0("commit")?;
                    uncommitted.call_method0("clear")?;
                }
            }
        }
    }
    Ok(())
}

/// `make_access_log` (frappe:frappe/core/doctype/access_log/access_log.py:42-77), under `write_only` in
/// the Python layer: who exported what. Three attempts, for a name that is taken.
#[pyfunction]
fn access_log_make_access_log(py: Python<'_>, values: Bound<'_, PyDict>) -> PyResult<()> {
    let mut left = 3;
    loop {
        left -= 1;
        match write_access_log(py, &values) {
            Err(e) if left > 0 && is_exc(py, &e, "DuplicateEntryError")? => continue,
            other => return other,
        }
    }
}

fn write_access_log(py: Python<'_>, given: &Bound<'_, PyDict>) -> PyResult<()> {
    let f = frappe(py)?;
    let given = given.as_any();
    let row = PyDict::new(py);
    row.set_item("doctype", "Access Log")?;
    row.set_item("user", session_user(py)?)?;
    row.set_item("export_from", given.get_item("doctype")?)?;
    row.set_item("reference_document", given.get_item("document")?)?;
    for key in ["file_type", "report_name", "page", "method"] {
        row.set_item(key, given.get_item(key)?)?;
    }
    let filters = mattr(py, "frappe.utils", "cstr")?.call1((given.get_item("filters")?,))?;
    row.set_item("filters", or(filters, || Ok(none(py)))?)?;
    row.set_item("columns", given.get_item("columns")?)?;
    let log = f.getattr("get_doc")?.call1((row,))?;
    let write = if f.getattr("in_test")?.is_truthy()? {
        "db_insert"
    } else {
        "deferred_insert"
    };
    log.call_method0(write)?;
    Ok(())
}

// ---- frappe.desk.utils -------------------------------------------------------------------------

/// `pop_csv_params` (frappe:frappe/desk/utils.py:83-93).
#[pyfunction]
fn desk_utils_pop_csv_params<'py>(py: Python<'py>, form_dict: Bound<'py, PyAny>) -> R<'py> {
    let pop = |key: &str, default: Bound<'py, PyAny>| form_dict.call_method1("pop", (key, default));
    let cstr = mattr(py, "frappe.utils.data", "cstr")?;
    let out = PyDict::new(py);
    let delimiter = cstr.call1((pop("csv_delimiter", s(py, ","))?,))?;
    out.set_item("delimiter", delimiter.get_item(0)?)?;
    let quoting = pop("csv_quoting", mattr(py, "csv", "QUOTE_NONNUMERIC")?)?;
    out.set_item("quoting", cint(py, &quoting)?)?;
    let decimal_sep = pop("csv_decimal_sep", s(py, "."))?;
    out.set_item("decimal_sep", cstr.call1((decimal_sep,))?)?;
    Ok(out.into_any())
}

/// `get_csv_bytes` (frappe:frappe/desk/utils.py:96-113).
#[pyfunction]
fn desk_utils_get_csv_bytes<'py>(
    py: Python<'py>,
    data: Bound<'py, PyAny>,
    csv_params: Bound<'py, PyAny>,
) -> R<'py> {
    let decimal_sep = csv_params.call_method1("pop", ("decimal_sep", none(py)))?;
    let escape = mattr(py, "frappe._core", "utils")?.getattr("escape_formula_row")?;
    let rows = PyList::empty(py);
    for row in data.try_iter()? {
        rows.append(escape.call1((row?,))?)?;
    }
    let mut rows = rows.into_any();
    if decimal_sep.is_truthy()? {
        rows = du(py, "apply_csv_decimal_sep")?.call1((rows, decimal_sep))?;
    }
    let file = mattr(py, "io", "StringIO")?.call0()?;
    let options = PyDict::new(py);
    options.call_method1("update", (csv_params,))?;
    mattr(py, "csv", "writer")?
        .call((&file,), Some(&options))?
        .call_method1("writerows", (rows,))?;
    file.call_method0("getvalue")?
        .call_method1("encode", ("utf-8",))
}

/// `apply_csv_decimal_sep` (frappe:frappe/desk/utils.py:116-124): the first point of a float.
#[pyfunction]
fn desk_utils_apply_csv_decimal_sep<'py>(
    py: Python<'py>,
    data: Bound<'py, PyAny>,
    decimal_sep: Bound<'py, PyAny>,
) -> R<'py> {
    if decimal_sep.eq(".")? {
        return Ok(data);
    }
    let rows = PyList::empty(py);
    for row in data.try_iter()? {
        let out = PyList::empty(py);
        for value in row?.try_iter()? {
            let value = value?;
            if value.is_instance_of::<PyFloat>() {
                out.append(
                    value
                        .str()?
                        .call_method1("replace", (".", &decimal_sep, 1))?,
                )?;
            } else {
                out.append(value)?;
            }
        }
        rows.append(out)?;
    }
    Ok(rows.into_any())
}

/// `provide_binary_file` (frappe:frappe/desk/utils.py:127-133).
#[pyfunction]
fn desk_utils_provide_binary_file<'py>(
    py: Python<'py>,
    filename: Bound<'py, PyAny>,
    extension: Bound<'py, PyAny>,
    content: Bound<'py, PyAny>,
) -> PyResult<()> {
    let response = local(py)?.getattr("response")?;
    response.set_item("type", "binary")?;
    response.set_item("filecontent", content)?;
    let name = crate::utils::tr(py, &filename)?;
    response.set_item(
        "filename",
        format!(
            "{}.{}",
            pystr(&name.str()?.into_any())?,
            pystr(&extension.str()?.into_any())?
        ),
    )
}

/// `as_binary` (frappe:frappe/utils/response.py:168-175): the file, as an attachment.
pub(crate) fn as_binary(py: Python<'_>) -> R<'_> {
    let given = local(py)?.getattr("response")?;
    let response = mattr(py, "werkzeug.wrappers", "Response")?.call0()?;
    response.setattr("mimetype", "application/octet-stream")?;
    let filename = given
        .get_item("filename")?
        .call_method1("encode", ("utf-8",))?
        .call_method1("decode", ("unicode-escape", "ignore"))?;
    response.getattr("headers")?.call_method(
        "add",
        ("Content-Disposition", "attachment"),
        Some(&kw(py, &[("filename", filename)])?),
    )?;
    response.setattr("data", given.get_item("filecontent")?)?;
    Ok(response)
}

/// `create_exported_report_folder_if_not_exists` (frappe:frappe/desk/utils.py:191-202).
#[pyfunction]
fn desk_utils_create_exported_report_folder(py: Python<'_>) -> PyResult<()> {
    let (parent, name) = FOLDER.split_once('/').unwrap_or((FOLDER, ""));
    let row = PyDict::new(py);
    row.set_item("doctype", "File")?;
    row.set_item("file_name", name)?;
    row.set_item("is_folder", 1)?;
    row.set_item("folder", parent)?;
    row.set_item("is_private", 1)?;
    frappe(py)?.getattr("get_doc")?.call1((row,))?.call_method(
        "insert",
        (),
        Some(&kw(
            py,
            &[
                ("ignore_permissions", b(py, true)),
                ("ignore_if_duplicate", b(py, true)),
            ],
        )?),
    )?;
    Ok(())
}

/// `send_report_email` (frappe:frappe/desk/utils.py:136-167): the file of an export in the background,
/// and the mail with its link.
#[pyfunction]
fn desk_utils_send_report_email<'py>(
    py: Python<'py>,
    user_email: Bound<'py, PyAny>,
    report_name: Bound<'py, PyAny>,
    file_extension: Bound<'py, PyAny>,
    content: Bound<'py, PyAny>,
    attached_to_name: Bound<'py, PyAny>,
) -> PyResult<()> {
    let f = frappe(py)?;
    du(py, "create_exported_report_folder_if_not_exists")?.call0()?;
    let row = PyDict::new(py);
    row.set_item("doctype", "File")?;
    row.set_item(
        "file_name",
        format!(
            "{}.{}",
            pystr(&report_name.str()?.into_any())?,
            pystr(&file_extension.str()?.into_any())?
        ),
    )?;
    row.set_item("attached_to_doctype", "Report")?;
    row.set_item("attached_to_name", attached_to_name)?;
    row.set_item("content", content)?;
    row.set_item("is_private", 1)?;
    row.set_item("folder", du(py, "EXPORTED_REPORT_FOLDER_PATH")?)?;
    let file = f.getattr("get_doc")?.call1((row,))?;
    file.getattr("flags")?
        .setattr("skip_file_size_check", true)?;
    file.call_method(
        "save",
        (),
        Some(&kw(py, &[("ignore_permissions", b(py, true))])?),
    )?;
    let url = mattr(py, "frappe.utils", "get_url")?.call1((file.call_method0("get_url")?,))?;
    let hours = or(
        f.getattr("get_system_settings")?
            .call1(("delete_background_exported_reports_after",))?,
        || o(py, 48),
    )?;
    let subject = tr_fmt(py, "Your exported report: {0}", (report_name,))?;
    let message = tr_fmt(
        py,
        "The report you requested has been generated.<br><br>Click here to download:<br><a href='{0}'>{0}</a><br><br>This link will expire in {1} hours.",
        (url, hours),
    )?;
    f.getattr("sendmail")?.call(
        (),
        Some(&kw(
            py,
            &[
                ("recipients", PyList::new(py, [user_email])?.into_any()),
                ("subject", subject),
                ("message", message),
                ("now", b(py, true)),
            ],
        )?),
    )?;
    Ok(())
}

// ---- both exports ------------------------------------------------------------------------------

/// The export as a job: a worker builds the file and mails the link.
fn in_background<'py>(
    py: Python<'py>,
    method: &str,
    form_params: Bound<'py, PyAny>,
    csv_params: Bound<'py, PyAny>,
) -> PyResult<()> {
    let f = frappe(py)?;
    let user_email = f
        .getattr("get_cached_value")?
        .call1(("User", session_user(py)?, "email"))?;
    f.getattr("enqueue")?.call(
        (method,),
        Some(&kw(
            py,
            &[
                ("user_email", user_email.clone()),
                ("form_params", form_params),
                ("csv_params", csv_params),
                ("queue", s(py, "long")),
                ("now", f.getattr("flags")?.getattr("in_test")?),
            ],
        )?),
    )?;
    let msg = tr_fmt(py, IN_BACKGROUND, (user_email,))?;
    f.getattr("msgprint")?.call1((msg,))?;
    Ok(())
}

/// `[[handle_html(v) if isinstance(v, str) else v for v in r] for r in rows]`.
fn without_html<'py>(py: Python<'py>, rows: &Bound<'py, PyAny>) -> PyResult<Bound<'py, PyList>> {
    let handle_html = mattr(py, XLSX, "handle_html")?;
    let out = PyList::empty(py);
    for row in rows.try_iter()? {
        let cells = PyList::empty(py);
        for value in row?.try_iter()? {
            let value = value?;
            if is_str(&value) {
                cells.append(handle_html.call1((value,))?)?;
            } else {
                cells.append(value)?;
            }
        }
        out.append(cells)?;
    }
    Ok(out)
}

/// `int(value)`.
fn int_of<'py>(py: Python<'py>, value: Bound<'py, PyAny>) -> R<'py> {
    builtin(py, "int")?.call1((value,))
}

// ---- query reports -----------------------------------------------------------------------------

/// `export_query` (query_report.py:469-503).
#[pyfunction]
fn query_report_export_query(py: Python<'_>) -> R<'_> {
    let f = frappe(py)?;
    let form_params = f
        .getattr("_dict")?
        .call1((local(py)?.getattr("form_dict")?,))?;
    let csv_params = du(py, "pop_csv_params")?.call1((&form_params,))?;
    here(py, "clean_params")?.call1((&form_params,))?;
    here(py, "parse_json")?.call1((&form_params,))?;
    let report_name = form_params.getattr("report_name")?;
    let ref_doctype =
        f.getattr("get_cached_value")?
            .call1(("Report", report_name, "ref_doctype"))?;
    mattr(py, "frappe.permissions", "can_export")?.call(
        (ref_doctype,),
        Some(&kw(py, &[("raise_exception", b(py, true))])?),
    )?;
    let background = or(form_params.getattr("export_in_background")?, || o(py, 0))?;
    if int_of(py, background)?.is_truthy()? {
        in_background(
            py,
            "frappe.desk.query_report.run_export_query_job",
            form_params,
            csv_params,
        )?;
        return Ok(none(py));
    }
    here(py, "_export_query")?.call1((form_params, csv_params))
}

/// `run_export_query_job` (query_report.py:506-512).
#[pyfunction]
fn query_report_run_export_query_job<'py>(
    py: Python<'py>,
    user_email: Bound<'py, PyAny>,
    form_params: Bound<'py, PyAny>,
    csv_params: Bound<'py, PyAny>,
) -> PyResult<()> {
    let built = here(py, "_export_query")?.call(
        (&form_params, csv_params),
        Some(&kw(py, &[("populate_response", b(py, false))])?),
    )?;
    let name = form_params.getattr("report_name")?;
    send_built(py, user_email, built, Some(name))
}

fn send_built<'py>(
    py: Python<'py>,
    user_email: Bound<'py, PyAny>,
    built: Bound<'py, PyAny>,
    attached_to: Option<Bound<'py, PyAny>>,
) -> PyResult<()> {
    // Nothing to export: `_export_query` gave the "No data" page and None, which cannot be unpacked.
    let [name, extension, content] = crate::report::unpack3(&built)?;
    let attached_to = attached_to.unwrap_or_else(|| name.clone());
    du(py, "send_report_email")?.call(
        (user_email, name, extension, content),
        Some(&kw(py, &[("attached_to_name", attached_to)])?),
    )?;
    Ok(())
}

/// The rows the browser shows, in its order (query_report.py:551-566): indices this run does not have
/// are left out, and the total is made again.
fn visible_rows<'py>(
    py: Python<'py>,
    data: &Bound<'py, PyAny>,
    visible_idx: &Bound<'py, PyAny>,
    has_total_row: bool,
) -> R<'py> {
    let result = data.getattr("result")?;
    let count = result.len()?;
    let kept = PyList::empty(py);
    let zero = o(py, 0)?;
    for idx in visible_idx.try_iter()? {
        let idx = idx?;
        if zero.le(&idx)? && idx.lt(count)? {
            kept.append(result.get_item(idx)?)?;
        }
    }
    if has_total_row {
        return here(py, "add_total_row")?.call1((kept, data.getattr("columns")?));
    }
    Ok(kept.into_any())
}

/// `_export_query` (query_report.py:515-612).
#[pyfunction]
fn query_report_build_export<'py>(
    py: Python<'py>,
    form_params: Bound<'py, PyAny>,
    csv_params: Bound<'py, PyAny>,
    populate_response: Bound<'py, PyAny>,
) -> R<'py> {
    let f = frappe(py)?;
    let mut report_name = form_params.getattr("report_name")?;
    let file_format_type = form_params.getattr("file_format_type")?;
    let custom_columns = f
        .getattr("parse_json")?
        .call1((or(form_params.getattr("custom_columns")?, || {
            Ok(s(py, "[]"))
        })?,))?;
    let include_filters = form_params.getattr("include_filters")?;
    let mut visible_idx = or(form_params.getattr("visible_idx")?, || {
        Ok(PyList::empty(py).into_any())
    })?;
    let ignore_visible_idx = sbool_impl(py, &get(&form_params, "ignore_visible_idx")?)?;
    if is_str(&visible_idx) {
        visible_idx = json_loads(py, &visible_idx)?;
    }
    let data = here(py, "run")?.call(
        (&report_name, form_params.getattr("filters")?),
        Some(&kw(
            py,
            &[
                ("custom_columns", custom_columns),
                ("are_default_filters", b(py, false)),
            ],
        )?),
    )?;
    let data = f.getattr("_dict")?.call1((data,))?;
    data.setattr("report_name", &report_name)?;
    data.setattr("filters", form_params.getattr("filters")?)?;
    data.setattr("applied_filters", form_params.getattr("applied_filters")?)?;
    if !data.getattr("columns")?.is_truthy()? {
        f.getattr("respond_as_web_page")?.call1((
            tr(py, "No data to export")?,
            tr(py, "You can try changing the filters of your report.")?,
        ))?;
        return Ok(none(py));
    }
    let has_total_row = cint(py, &get(&data, "add_total_row")?)?.is_truthy()?;
    if visible_idx.is_truthy()? && !ignore_visible_idx.is_truthy()? {
        data.set_item(
            "result",
            visible_rows(py, &data, &visible_idx, has_total_row)?,
        )?;
    }
    here(py, "format_fields")?.call1((&data, &file_format_type))?;
    let is_excel = file_format_type.eq("Excel")?;
    let built = here(py, "build_xlsx_data")?.call(
        (&data,),
        Some(&kw(
            py,
            &[
                (
                    "include_indentation",
                    form_params.getattr("include_indentation")?,
                ),
                ("include_filters", include_filters.clone()),
                (
                    "include_hidden_columns",
                    form_params.getattr("include_hidden_columns")?,
                ),
                ("build_styles", b(py, is_excel)),
            ],
        )?),
    )?;
    let [rows, column_widths, styles] = crate::report::unpack3(&built)?;
    let (extension, content) = if file_format_type.eq("CSV")? {
        let rows = without_html(py, &rows)?;
        let content = du(py, "get_csv_bytes")?.call1((rows, csv_params))?;
        ("csv", content)
    } else if is_excel {
        let file = mattr(py, XLSX, "make_xlsx")?.call(
            (rows, &report_name),
            Some(&kw(
                py,
                &[("column_widths", column_widths), ("styles", styles)],
            )?),
        )?;
        ("xlsx", file.call_method0("getvalue")?)
    } else {
        let title = tr_fmt(py, "Unsupported file format: {0}", (file_format_type,))?;
        let msg = tr(py, "Only CSV and Excel formats are supported for export")?;
        return Err(throw(py, &msg, None, Some(title)));
    };
    if include_filters.is_truthy()? {
        let filters = or(data.getattr("filters")?, || Ok(PyDict::new(py).into_any()))?;
        for value in filters.call_method0("values")?.try_iter()? {
            let value = value?;
            let mut suffix = String::new();
            if value.is_instance_of::<PyList>() {
                let joined = s(py, ",").call_method1("join", (value,))?;
                suffix = format!("_{}", pystr(&joined)?);
            } else if is_str(&value) && !(value.eq("Yes")? || value.eq("No")?) {
                suffix = format!("_{}", pystr(&value)?);
            }
            if here(py, "valid_report_name")?
                .call1((&report_name, &suffix))?
                .is_truthy()?
            {
                report_name = report_name.add(suffix)?;
            }
        }
    }
    if !populate_response.is_truthy()? {
        return Ok(PyTuple::new(py, [report_name, s(py, extension), content])?.into_any());
    }
    let name = crate::utils::tr(py, &report_name)?;
    du(py, "provide_binary_file")?.call1((name, extension, content))?;
    Ok(none(py))
}

/// `valid_report_name` (query_report.py:615-618).
#[pyfunction]
fn query_report_valid_report_name(
    report_name: Bound<'_, PyAny>,
    suffix: Bound<'_, PyAny>,
) -> PyResult<bool> {
    Ok(report_name.len()? + suffix.len()? < 200)
}

type Convert<'a, 'py> = Box<dyn Fn(&Bound<'py, PyAny>) -> R<'py> + 'a>;

/// `format_fields` (query_report.py:621-654): the cells of columns whose values the file cannot hold as
/// they are. An Excel file keeps its dates.
#[pyfunction]
fn query_report_format_fields<'py>(
    py: Python<'py>,
    data: Bound<'py, PyAny>,
    file_format_type: Bound<'py, PyAny>,
) -> PyResult<()> {
    let stringify_dates = file_format_type.ne("Excel")?;
    for (i, col) in data.getattr("columns")?.try_iter()?.enumerate() {
        let col = col?;
        let fieldtype = get(&col, "fieldtype")?;
        let kind = if is_str(&fieldtype) {
            pystr(&fieldtype)?
        } else {
            String::new()
        };
        // What becomes of a value that is not empty.
        let convert: Convert<'_, 'py> = match kind.as_str() {
            "Duration" => {
                let f = here(py, "format_duration")?;
                Box::new(move |v| f.call1((v,)))
            }
            "Currency" if get(&col, "precision")?.is_truthy()? => {
                let precision = get(&col, "precision")?;
                let round = builtin(py, "round")?;
                Box::new(move |v| round.call1((v, &precision)))
            }
            "Date" if stringify_dates => {
                let f = here(py, "formatdate")?;
                Box::new(move |v| f.call1((v,)))
            }
            "Datetime" if stringify_dates => {
                let f = here(py, "format_datetime")?;
                Box::new(move |v| f.call1((v,)))
            }
            // The quotes some reports put around a text that is not a link.
            "Link" | "Dynamic Link" => Box::new(move |v| {
                if is_str(v)
                    && v.call_method1("startswith", ("'",))?.is_truthy()?
                    && v.call_method1("endswith", ("'",))?.is_truthy()?
                {
                    return v.get_item(pyo3::types::PySlice::new(py, 1, -1, 1));
                }
                Ok(v.clone())
            }),
            _ => continue,
        };
        for row in data.getattr("result")?.try_iter()? {
            let row = row?;
            let (index, value) = if row.is_instance_of::<PyDict>() {
                let index = get(&col, "fieldname")?;
                let value = row.call_method1("get", (&index,))?;
                (index, value)
            } else {
                (o(py, i)?, row.get_item(i)?)
            };
            if !value.is_truthy()? {
                continue;
            }
            let new = convert(&value)?;
            if !(kind.ends_with("Link") && new.is(&value)) {
                row.set_item(index, new)?;
            }
        }
    }
    Ok(())
}

/// `format_filter_value` (query_report.py:657-658).
#[pyfunction]
fn query_report_format_filter_value<'py>(py: Python<'py>, value: Bound<'py, PyAny>) -> R<'py> {
    let cstr = here(py, "cstr")?;
    if !value.is_instance_of::<PyList>() {
        return cstr.call1((value,));
    }
    let parts = PyList::empty(py);
    for part in value.try_iter()? {
        parts.append(cstr.call1((part?,))?)?;
    }
    s(py, ", ").call_method1("join", (parts,))
}

/// What a cell of a sheet may hold (query_report.py:693-703); anything else becomes text.
fn fits_a_cell(v: &Bound<'_, PyAny>) -> bool {
    v.is_none()
        || v.is_instance_of::<PyString>()
        || v.is_instance_of::<PyBool>()
        || v.is_instance_of::<PyInt>()
        || v.is_instance_of::<PyFloat>()
        || v.is_instance_of::<PyDate>()
        || v.is_instance_of::<PyTime>()
        || v.is_instance_of::<PyDelta>()
}

/// `build_xlsx_data` (query_report.py:661-818): filters, header and rows as a sheet's cells, the column
/// widths, and the styles if they are asked for.
#[pyfunction]
#[allow(clippy::too_many_arguments)]
fn query_report_build_xlsx_data<'py>(
    py: Python<'py>,
    data: Bound<'py, PyAny>,
    mut visible_idx: Bound<'py, PyAny>,
    include_indentation: Bound<'py, PyAny>,
    include_filters: Bound<'py, PyAny>,
    ignore_visible_idx: Bound<'py, PyAny>,
    include_hidden_columns: Bound<'py, PyAny>,
    build_styles: Bound<'py, PyAny>,
) -> R<'py> {
    let build_styles = build_styles.is_truthy()?;
    let mut ignore = ignore_visible_idx.is_truthy()?;
    if visible_idx.is_truthy()? || ignore {
        mattr(py, "frappe.deprecation_dumpster", "deprecation_warning")?.call1((
            "2026-04-19",
            "v17",
            "The 'visible_idx' and 'ignore_visible_idx' parameters of build_xlsx_data are deprecated. Filter data.result before calling build_xlsx_data instead.",
        ))?;
    }
    let rows = data.getattr("result")?;
    if !visible_idx.is_truthy()? || visible_idx.len()? == rows.len()? {
        ignore = true;
    } else {
        let set = PySet::empty(py)?;
        for idx in visible_idx.try_iter()? {
            set.add(idx?)?;
        }
        visible_idx = set.into_any();
    }
    let cstr = here(py, "cstr")?;
    let result = PyList::empty(py);
    let widths = PyList::empty(py);
    let mut excel_row = 0usize;
    let include_filters = cint(py, &include_filters)?;
    let include_indentation = cint(py, &include_indentation)?;
    let include_hidden = cint(py, &include_hidden_columns)?.is_truthy()?;
    let has_total_row = sbool_impl(py, &get(&data, "add_total_row")?)?;
    let metadata = if build_styles {
        mattr(py, XLSX, "XLSXMetadata")?.call(
            (),
            Some(&kw(
                py,
                &[
                    ("report_name", data.getattr("report_name")?),
                    ("filters", data.getattr("filters")?),
                    ("has_total_row", has_total_row),
                    ("has_indentation", include_indentation.clone()),
                ],
            )?),
        )?
    } else {
        none(py)
    };
    let applied = data.getattr("applied_filters")?;
    if include_filters.is_truthy()? && applied.is_truthy()? {
        for item in applied.call_method0("items")?.try_iter()? {
            let (name, value): (Bound<'py, PyAny>, Bound<'py, PyAny>) = item?.extract()?;
            if !value.is_truthy()? {
                continue;
            }
            let value = here(py, "format_filter_value")?.call1((value,))?;
            let row = PyList::new(py, [cstr.call1((name,))?, value])?;
            if build_styles {
                metadata
                    .getattr("applied_filters_map")?
                    .set_item(excel_row, &row)?;
                excel_row += 1;
            }
            result.append(row)?;
        }
        result.append(PyList::empty(py))?;
        excel_row += 1;
    }
    let columns: Vec<Bound<'py, PyAny>> = data
        .getattr("columns")?
        .try_iter()?
        .collect::<PyResult<_>>()?;
    let hidden: Vec<bool> = columns
        .iter()
        .map(|c| Ok(!include_hidden && get(c, "hidden")?.is_truthy()?))
        .collect::<PyResult<_>>()?;
    let header = PyList::empty(py);
    for (column, _) in columns.iter().zip(&hidden).filter(|(_, hidden)| !**hidden) {
        if build_styles {
            metadata
                .getattr("column_map")?
                .set_item(header.len(), column)?;
        }
        header.append(crate::utils::tr(py, &get(column, "label")?)?)?;
        let width = cint(py, &column.call_method1("get", ("width", 0))?)?;
        // Pixels to the scale of xlsxwriter.
        widths.append(width.div(10)?)?;
    }
    result.append(header)?;
    excel_row += 1;
    let handle_indentation = include_indentation.is_truthy()? && !build_styles;
    for (row_idx, row) in rows.try_iter()?.enumerate() {
        let row = row?;
        if !ignore && !visible_idx.contains(row_idx)? {
            continue;
        }
        let is_dict = row.is_instance_of::<PyDict>();
        let mut indent = o(py, 0)?;
        if is_dict && handle_indentation {
            indent = cint(py, &or(get(&row, "indent")?, || o(py, 0))?)?;
        }
        if build_styles {
            metadata.getattr("row_map")?.set_item(excel_row, &row)?;
            excel_row += 1;
        }
        let cells = PyList::empty(py);
        for (col_idx, column) in columns.iter().enumerate() {
            if hidden[col_idx] {
                continue;
            }
            let mut cell = if is_dict {
                let by_label = row.call_method1("get", (get(column, "label")?, ""))?;
                row.call_method1("get", (get(column, "fieldname")?, by_label))?
            } else {
                row.get_item(col_idx)?
            };
            if !fits_a_cell(&cell) {
                cell = cstr.call1((cell,))?;
            }
            if col_idx == 0 && indent.is_truthy()? {
                cell = s(py, "    ").mul(&indent)?.add(cstr.call1((cell,))?)?;
            }
            cells.append(cell)?;
        }
        result.append(cells)?;
    }
    let styles = if build_styles {
        here(py, "get_xlsx_styles")?.call1((metadata, data.getattr("report_name")?))?
    } else {
        none(py)
    };
    Ok(PyTuple::new(py, [result.into_any(), widths.into_any(), styles])?.into_any())
}

/// `get_xlsx_styles` (query_report.py:821-837): the report's own, else the usual ones.
#[pyfunction]
fn query_report_get_xlsx_styles<'py>(
    py: Python<'py>,
    metadata: Bound<'py, PyAny>,
    report_name: Bound<'py, PyAny>,
) -> R<'py> {
    let mut styles = none(py);
    if report_name.is_truthy()? {
        let report = frappe(py)?
            .getattr("get_doc")?
            .call1(("Report", report_name))?;
        styles = report.call_method1("get_xlsx_styles_from_module", (&metadata,))?;
    }
    or(styles, || {
        mattr(py, XLSX, "XLSXStyleBuilder")?
            .call1((metadata,))?
            .getattr("result")
    })
}

// ---- the list view and the Report Builder ------------------------------------------------------

/// `export_query` (reportview.py:458-492), under `read_only` in the Python layer.
#[pyfunction]
fn reportview_export_query(py: Python<'_>) -> R<'_> {
    let form_params = rv(py, "get_form_params")?.call0()?;
    form_params.set_item("limit_page_length", none(py))?;
    form_params.set_item("as_list", true)?;
    let csv_params = du(py, "pop_csv_params")?.call1((&form_params,))?;
    form_params.call_method1("pop", ("with_link_titles", none(py)))?;
    let background = form_params.call_method1("pop", ("export_in_background", 0))?;
    if int_of(py, background)?.is_truthy()? {
        in_background(
            py,
            "frappe.desk.reportview.run_report_view_export_job",
            form_params,
            csv_params,
        )?;
        return Ok(none(py));
    }
    rv(py, "_export_query")?.call1((form_params, csv_params))
}

/// `run_report_view_export_job` (reportview.py:495-499).
#[pyfunction]
fn reportview_run_report_view_export_job<'py>(
    py: Python<'py>,
    user_email: Bound<'py, PyAny>,
    form_params: Bound<'py, PyAny>,
    csv_params: Bound<'py, PyAny>,
) -> PyResult<()> {
    let built = rv(py, "_export_query")?.call(
        (form_params, csv_params),
        Some(&kw(py, &[("populate_response", b(py, false))])?),
    )?;
    send_built(py, user_email, built, None)
}

/// `_restrict_to_names` (reportview.py:502-507).
#[pyfunction]
fn reportview_restrict_to_names<'py>(
    py: Python<'py>,
    form_params: Bound<'py, PyAny>,
    doctype: Bound<'py, PyAny>,
    names: Bound<'py, PyAny>,
) -> PyResult<()> {
    let given = or(get(&form_params, "filters")?, || {
        Ok(PyList::empty(py).into_any())
    })?;
    let filters = mattr(py, "frappe.types.filter", "Filters")?
        .call((given,), Some(&kw(py, &[("doctype", doctype.clone())])?))?;
    let only = PyTuple::new(py, [s(py, "name"), s(py, "in"), names])?;
    filters.call_method1("append", (only, doctype))?;
    form_params.set_item("filters", filters)
}

/// `1 if form_params.pop(key, None) == "1" else None`.
fn pop_one(form_params: &Bound<'_, PyAny>, key: &str) -> PyResult<bool> {
    let py = form_params.py();
    form_params.call_method1("pop", (key, none(py)))?.eq("1")
}

/// Who may export these rows (reportview.py:555-564): the DocType, or only one's own documents. The
/// owner is the last column.
fn check_export<'py>(
    py: Python<'py>,
    doctype: &Bound<'py, PyAny>,
    rows: &Bound<'py, PyAny>,
) -> PyResult<()> {
    let can_export = mattr(py, "frappe.permissions", "can_export")?;
    if can_export.call1((doctype,))?.is_truthy()? {
        return Ok(());
    }
    let as_owner = kw(py, &[("is_owner", b(py, true))])?;
    if !can_export.call((doctype,), Some(&as_owner))?.is_truthy()? {
        return Err(no_export(py, doctype));
    }
    for row in rows.try_iter()? {
        if row?.get_item(-1)?.ne(session_user(py)?)? {
            return Err(no_export(py, doctype));
        }
    }
    Ok(())
}

/// `_export_query` (reportview.py:510-619).
#[pyfunction]
fn reportview_build_export<'py>(
    py: Python<'py>,
    form_params: Bound<'py, PyAny>,
    csv_params: Bound<'py, PyAny>,
    populate_response: Bound<'py, PyAny>,
) -> R<'py> {
    let f = frappe(py)?;
    let pop = |key: &str| form_params.call_method1("pop", (key, none(py)));
    let doctype = form_params.call_method1("pop", ("doctype",))?;
    let owner_field = format!("`tab{}`.`owner`", pystr(&doctype.str()?.into_any())?);
    let fields = form_params.get_item("fields")?;
    if fields.is_instance_of::<PyList>() {
        fields.call_method1("append", (owner_field,))?;
    } else if fields.is_instance_of::<PyTuple>() {
        form_params.set_item("fields", fields.add(PyTuple::new(py, [owner_field])?)?)?;
    }
    let file_format_type = form_params.call_method1("pop", ("file_format_type",))?;
    let title = form_params.call_method1("pop", ("title", &doctype))?;
    let add_totals_row = pop_one(&form_params, "add_totals_row")?;
    let translate_values = pop_one(&form_params, "translate_values")?;
    let parse_json = f.getattr("parse_json")?;
    let mut visible_names = pop("visible_names")?;
    if is_str(&visible_names) {
        visible_names = parse_json.call1((visible_names,))?;
    }
    let by_names = visible_names.is_instance_of::<PyList>() && visible_names.is_truthy()?;
    let selection = pop("selected_items")?;
    if selection.is_truthy()? {
        let names = parse_json.call1((selection,))?;
        rv(py, "_restrict_to_names")?.call1((&form_params, &doctype, names))?;
    }
    if by_names {
        rv(py, "_restrict_to_names")?.call1((&form_params, &doctype, &visible_names))?;
        form_params.set_item("order_by", none(py))?;
        for key in ["page_length", "limit_page_length", "start"] {
            pop(key)?;
        }
    }
    rv(py, "make_access_log")?.call(
        (),
        Some(&kw(
            py,
            &[
                ("doctype", doctype.clone()),
                ("file_type", file_format_type.clone()),
                ("report_name", form_params.getattr("report_name")?),
                ("filters", form_params.getattr("filters")?),
            ],
        )?),
    )?;
    let query = rv(py, "DatabaseQuery")?.call1((&doctype,))?;
    let params = PyDict::new(py);
    params.call_method1("update", (&form_params,))?;
    let mut ret = query.call_method("execute", (), Some(&params))?;
    if by_names {
        let fields = form_params.call_method1("get", ("fields", PyList::empty(py)))?;
        ret =
            rv(py, "_reorder_by_visible_names")?.call1((ret, fields, &doctype, &visible_names))?;
    }
    check_export(py, &doctype, &ret)?;
    if add_totals_row {
        ret = rv(py, "append_totals_row")?.call1((ret,))?;
    }
    let fields_info = rv(py, "get_field_info")?.call1((query.getattr("fields")?, &doctype))?;
    let sr_label = tr(py, "Sr")?;
    let header = PyList::new(py, [&sr_label])?;
    let mut translatable = Vec::new();
    for info in fields_info.try_iter()? {
        let info = info?;
        header.append(info.get_item("label")?)?;
        translatable.push(info.get_item("translatable")?.is_truthy()?);
    }
    let translate = translate_values && local(py)?.getattr("lang")?.ne("en")?;
    let data = PyList::new(py, [header])?;
    for (i, row) in ret.try_iter()?.enumerate() {
        let cells = PyList::new(py, [i + 1])?;
        for (idx, value) in row?.try_iter()?.enumerate() {
            let value = value?;
            if translate {
                let on = translatable.get(idx).ok_or_else(|| {
                    pyo3::exceptions::PyIndexError::new_err("list index out of range")
                })?;
                if *on {
                    cells.append(crate::utils::tr(py, &value)?)?;
                    continue;
                }
            }
            cells.append(value)?;
        }
        data.append(cells)?;
    }
    let data = rv(py, "handle_duration_fieldtype_values")?.call1((
        &doctype,
        data,
        query.getattr("fields")?,
    ))?;
    let (extension, content) = if file_format_type.eq("CSV")? {
        let rows = without_html(py, &data)?;
        let content = du(py, "get_csv_bytes")?.call1((rows, csv_params))?;
        ("csv", content)
    } else if file_format_type.eq("Excel")? {
        let sr = PyDict::new(py);
        sr.set_item("fieldname", "sr")?;
        sr.set_item("label", sr_label)?;
        sr.set_item("fieldtype", "Int")?;
        let columns = PyList::new(py, [sr])?;
        columns.call_method1("extend", (fields_info,))?;
        let body = data.get_item(pyo3::types::PySlice::new(py, 1, isize::MAX, 1))?;
        let styles = mattr(py, XLSX, "get_default_xlsx_styles")?.call(
            (),
            Some(&kw(
                py,
                &[
                    ("columns", columns.into_any()),
                    ("data", body),
                    ("has_total_row", b(py, add_totals_row)),
                ],
            )?),
        )?;
        let file = mattr(py, XLSX, "make_xlsx")?
            .call((data, &doctype), Some(&kw(py, &[("styles", styles)])?))?;
        ("xlsx", file.call_method0("getvalue")?)
    } else {
        if populate_response.is_truthy()? {
            crate::utils::tr(py, &title)?;
        }
        return Err(unbound("file_extension"));
    };
    if !populate_response.is_truthy()? {
        return Ok(PyTuple::new(py, [title, s(py, extension), content])?.into_any());
    }
    let title = crate::utils::tr(py, &title)?;
    du(py, "provide_binary_file")?.call1((title, extension, content))?;
    Ok(none(py))
}

/// `_reorder_by_visible_names` (reportview.py:622-656): the rows in the order of the names on the screen.
/// With a child table's column a document has several rows; each time its name comes, its next row does.
#[pyfunction]
fn reportview_reorder_by_visible_names<'py>(
    py: Python<'py>,
    ret: Bound<'py, PyAny>,
    fields: Bound<'py, PyAny>,
    doctype: Bound<'py, PyAny>,
    visible_names: Bound<'py, PyAny>,
) -> R<'py> {
    let name_field = format!("`tab{}`.`name`", pystr(&doctype.str()?.into_any())?);
    let mut name_idx = None;
    for (i, field) in fields.try_iter()?.enumerate() {
        let field = field?;
        if is_str(&field) && (field.eq(&name_field)? || field.eq("name")?) {
            name_idx = Some(i);
            break;
        }
    }
    let Some(name_idx) = name_idx else {
        return Ok(ret);
    };
    let by_name = PyDict::new(py);
    for row in ret.try_iter()? {
        let row = row?;
        let name = row.get_item(name_idx)?;
        by_name
            .call_method1("setdefault", (name, PyList::empty(py)))?
            .call_method1("append", (row,))?;
    }
    let taken = PyDict::new(py);
    let out = PyList::empty(py);
    for name in visible_names.try_iter()? {
        let name = name?;
        let Some(group) = by_name.get_item(&name)? else {
            continue;
        };
        let next: usize = match taken.get_item(&name)? {
            Some(n) => n.extract()?,
            None => 0,
        };
        if next < group.len()? {
            out.append(group.get_item(next)?)?;
            taken.set_item(name, next + 1)?;
        }
    }
    Ok(out.into_any())
}

fn is_number(v: &Bound<'_, PyAny>) -> bool {
    v.is_instance_of::<PyInt>() || v.is_instance_of::<PyFloat>()
}

/// `append_totals_row` (reportview.py:659-676): the sum of every column that holds numbers.
#[pyfunction]
fn reportview_append_totals_row<'py>(py: Python<'py>, data: Bound<'py, PyAny>) -> R<'py> {
    if !data.is_truthy()? {
        return Ok(data);
    }
    let data = builtin(py, "list")?.call1((data,))?;
    let totals = PyList::new(py, vec![""; data.get_item(0)?.len()?])?;
    for row in data.try_iter()? {
        let row = row?;
        for i in 0..row.len()? {
            let value = row.get_item(i)?;
            if is_number(&value) {
                let sum = or(totals.as_any().get_item(i)?, || o(py, 0))?.add(value)?;
                totals.set_item(i, sum)?;
            }
        }
    }
    if !is_number(&totals.as_any().get_item(0)?) {
        totals.set_item(0, "Total")?;
    }
    data.call_method1("append", (totals,))?;
    Ok(data)
}

/// `parse_field` (reportview.py:780-801): the child table, if the field names one, and the fieldname.
/// An aggregate is refused with a bare ValueError.
fn split_field(field: &Bound<'_, PyAny>) -> PyResult<(Option<String>, String)> {
    if field.is_instance_of::<PyDict>() {
        return Err(PyValueError::new_err(()));
    }
    let key = pystr(&field.call_method1("split", (" as ", 1))?.get_item(0)?)?;
    if ["count(", "sum(", "avg("]
        .iter()
        .any(|p| key.starts_with(p))
    {
        return Err(PyValueError::new_err(()));
    }
    let bare = |t: &str| t.trim_matches('`').to_string();
    let mut parts = key.splitn(3, '.');
    match (parts.next(), parts.next()) {
        (Some(table), Some(column)) => {
            // `table[4:-1]`: without "`tab" and the last backtick.
            let chars: Vec<char> = table.chars().collect();
            let end = chars.len().saturating_sub(1).max(4.min(chars.len()));
            let table = chars.get(4..end).unwrap_or(&[]).iter().collect();
            Ok((Some(table), bare(column)))
        }
        _ => Ok((None, bare(&key))),
    }
}

#[pyfunction]
fn reportview_parse_field(field: Bound<'_, PyAny>) -> PyResult<(Option<String>, String)> {
    split_field(&field)
}

fn parsed_field<'py>(
    py: Python<'py>,
    field: &Bound<'py, PyAny>,
) -> PyResult<Option<(Bound<'py, PyAny>, Bound<'py, PyAny>)>> {
    match rv(py, "parse_field")?.call1((field,)) {
        Ok(pair) => Ok(Some(pair.extract()?)),
        Err(e) if e.is_instance_of::<PyValueError>(py) => Ok(None),
        Err(e) => Err(e),
    }
}

/// `get_field_info` (reportview.py:679-757): fieldname, label, type and options of each exported column.
#[pyfunction]
fn reportview_get_field_info<'py>(
    py: Python<'py>,
    fields: Bound<'py, PyAny>,
    parent_doctype: Bound<'py, PyAny>,
) -> R<'py> {
    let f = frappe(py)?;
    let get_meta = f.getattr("get_meta")?;
    let get_default_df = mattr(py, "frappe.model.meta", "get_default_df")?;
    let out = PyList::empty(py);
    for field in fields.try_iter()? {
        let field = field?;
        let (doctype, mut fieldname) = match parsed_field(py, &field)? {
            Some(pair) => pair,
            None => (none(py), aggregate_name(py, &field)?),
        };
        let doctype = or(doctype, || Ok(parent_doctype.clone()))?;
        let is_child = doctype.ne(&parent_doctype)?;
        let label;
        let mut fieldtype = s(py, "Data");
        let (mut translatable, mut options) = (b(py, false), none(py));
        let mut ignore_user_permissions = o(py, 0)?;
        if !is_child && fieldname.eq("name")? {
            label = f.getattr("_")?.call(
                ("ID",),
                Some(&kw(
                    py,
                    &[("context", s(py, "Label of name column in report"))],
                )?),
            )?;
            translatable = b(py, true);
        } else {
            let meta = get_meta.call1((&doctype,))?;
            let plain;
            let df = or(meta.call_method1("get_field", (&fieldname,))?, || {
                get_default_df.call1((&fieldname,))
            })?;
            if df.is_truthy()? {
                fieldname = df.getattr("fieldname")?;
                let own = df.getattr("label")?;
                plain = if own.is_truthy()? {
                    crate::utils::tr(py, &own)?
                } else {
                    or(meta.call_method1("get_label", (&fieldname,))?, || {
                        Ok(s(py, ""))
                    })?
                };
                fieldtype = df.getattr("fieldtype")?;
                translatable = or(df.getattr("translatable")?, || Ok(b(py, false)))?;
                options = df.getattr("options")?;
                ignore_user_permissions = or(df.getattr("ignore_user_permissions")?, || o(py, 0))?;
                if fieldtype.eq("Link")?
                    && options.is_truthy()?
                    && get_meta
                        .call1((&options,))?
                        .getattr("translated_doctype")?
                        .is_truthy()?
                {
                    translatable = b(py, true);
                }
            } else {
                let words = f.getattr("unscrub")?.call1((&fieldname,))?;
                plain = crate::utils::tr(py, &words)?;
            }
            // A child table's column names its DocType.
            label = if is_child {
                let of = pystr(&crate::utils::tr(py, &doctype)?.str()?.into_any())?;
                plain.add(format!(" ({of})"))?
            } else {
                plain
            };
        }
        let info = PyDict::new(py);
        info.set_item("fieldname", fieldname)?;
        info.set_item("label", label)?;
        info.set_item("fieldtype", fieldtype)?;
        info.set_item("translatable", translatable)?;
        info.set_item("options", options)?;
        info.set_item("ignore_user_permissions", ignore_user_permissions)?;
        out.append(info)?;
    }
    Ok(out.into_any())
}

/// The name of an aggregate's column (reportview.py:679-757): "count(name)" and `{"COUNT": "name"}` are
/// both "Count".
fn aggregate_name<'py>(py: Python<'py>, field: &Bound<'py, PyAny>) -> R<'py> {
    let mut name = None;
    if field.is_instance_of::<PyDict>() {
        for key in field.try_iter()? {
            let key = key?;
            if key.ne("as")? {
                name = Some(key);
                break;
            }
        }
    } else {
        name = Some(field.call_method1("split", ("(", 1))?.get_item(0)?);
    }
    match name {
        Some(name) => name.call_method0("capitalize"),
        None => Err(PyErr::from_value(builtin(py, "StopIteration")?.call0()?)),
    }
}

/// `handle_duration_fieldtype_values` (reportview.py:760-777).
#[pyfunction]
fn reportview_handle_duration_fieldtype_values<'py>(
    py: Python<'py>,
    parent_doctype: Bound<'py, PyAny>,
    data: Bound<'py, PyAny>,
    fields: Bound<'py, PyAny>,
) -> R<'py> {
    let get_meta = frappe(py)?.getattr("get_meta")?;
    for field in fields.try_iter()? {
        let field = field?;
        let Some((doctype, fieldname)) = parsed_field(py, &field)? else {
            continue;
        };
        let doctype = or(doctype, || Ok(parent_doctype.clone()))?;
        let df = get_meta
            .call1((doctype,))?
            .call_method1("get_field", (fieldname,))?;
        if !df.is_truthy()? || df.getattr("fieldtype")?.ne("Duration")? {
            continue;
        }
        let index: usize = fields.call_method1("index", (&field,))?.extract()?;
        for i in 1..data.len()? {
            let row = data.get_item(i)?;
            let seconds = row.get_item(index + 1)?;
            if seconds.is_truthy()? {
                let text = rv(py, "format_duration")?.call1((seconds, df.getattr("hide_days")?))?;
                row.set_item(index + 1, text)?;
            }
        }
    }
    Ok(data)
}

pub(crate) fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(deferred_insert_save_to_db, m)?)?;
    m.add_function(wrap_pyfunction!(permissions_can_export, m)?)?;
    m.add_function(wrap_pyfunction!(access_log_make_access_log, m)?)?;
    m.add_function(wrap_pyfunction!(desk_utils_pop_csv_params, m)?)?;
    m.add_function(wrap_pyfunction!(desk_utils_get_csv_bytes, m)?)?;
    m.add_function(wrap_pyfunction!(desk_utils_apply_csv_decimal_sep, m)?)?;
    m.add_function(wrap_pyfunction!(desk_utils_provide_binary_file, m)?)?;
    m.add_function(wrap_pyfunction!(
        desk_utils_create_exported_report_folder,
        m
    )?)?;
    m.add_function(wrap_pyfunction!(desk_utils_send_report_email, m)?)?;
    m.add_function(wrap_pyfunction!(query_report_export_query, m)?)?;
    m.add_function(wrap_pyfunction!(query_report_run_export_query_job, m)?)?;
    m.add_function(wrap_pyfunction!(query_report_build_export, m)?)?;
    m.add_function(wrap_pyfunction!(query_report_valid_report_name, m)?)?;
    m.add_function(wrap_pyfunction!(query_report_format_fields, m)?)?;
    m.add_function(wrap_pyfunction!(query_report_format_filter_value, m)?)?;
    m.add_function(wrap_pyfunction!(query_report_build_xlsx_data, m)?)?;
    m.add_function(wrap_pyfunction!(query_report_get_xlsx_styles, m)?)?;
    m.add_function(wrap_pyfunction!(reportview_export_query, m)?)?;
    m.add_function(wrap_pyfunction!(reportview_run_report_view_export_job, m)?)?;
    m.add_function(wrap_pyfunction!(reportview_restrict_to_names, m)?)?;
    m.add_function(wrap_pyfunction!(reportview_build_export, m)?)?;
    m.add_function(wrap_pyfunction!(reportview_reorder_by_visible_names, m)?)?;
    m.add_function(wrap_pyfunction!(reportview_append_totals_row, m)?)?;
    m.add_function(wrap_pyfunction!(reportview_parse_field, m)?)?;
    m.add_function(wrap_pyfunction!(reportview_get_field_info, m)?)?;
    m.add_function(wrap_pyfunction!(
        reportview_handle_duration_fieldtype_values,
        m
    )?)?;
    Ok(())
}
