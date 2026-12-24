//! `frappe.desk.query_report` as far as running a report goes (BOT-03 batch 5d, decision 0009;
//! frappe:frappe/desk/query_report.py): who may open it, `run`, the rows and columns the viewer may see,
//! totals, added columns, prepared results, and the small routes beside `run`. The export is in
//! `report_export.rs`, the Report controller in `report_doc.rs`.
//!
//! Each function follows stock's statements in stock's order and calls the module's other functions by
//! their module-level names, so what an app or a test replaced there is what runs. An error inside a
//! report reaches the caller of `run`, and so does a NotImplementedError met while a prepared result is
//! read, which stock's `except Exception` would turn into a message.

use crate::desk::{json_loads, list_of_set, tr_fmt};
use crate::desk_assign::{b, bold, db, mattr, none, o, session_user, throw, tr};
use crate::utils::{builtin, cint_impl, flt_impl, frappe, kw, local, pystr, s, sbool_impl, R};
use pyo3::exceptions::{PyNotImplementedError, PyTypeError, PyValueError};
use pyo3::prelude::*;
use pyo3::types::{PyDict, PyFloat, PyInt, PyList, PyString, PyTuple};

pub(crate) const QR: &str = "frappe.desk.query_report";

/// A name of `frappe.desk.query_report`, looked up when it is used, as stock's functions do.
fn here<'py>(py: Python<'py>, name: &str) -> R<'py> {
    mattr(py, QR, name)
}

pub(crate) fn get<'py>(d: &Bound<'py, PyAny>, key: &str) -> R<'py> {
    d.call_method1("get", (key,))
}

pub(crate) fn new_dict(py: Python<'_>) -> R<'_> {
    frappe(py)?.getattr("_dict")?.call0()
}

pub(crate) fn is_str(v: &Bound<'_, PyAny>) -> bool {
    v.is_instance_of::<PyString>()
}

pub(crate) fn is_row_list(v: &Bound<'_, PyAny>) -> bool {
    v.is_instance_of::<PyList>() || v.is_instance_of::<PyTuple>()
}

pub(crate) fn cint<'py>(py: Python<'py>, v: &Bound<'py, PyAny>) -> R<'py> {
    cint_impl(py, v, o(py, 0)?)
}

fn flt<'py>(py: Python<'py>, v: &Bound<'py, PyAny>) -> R<'py> {
    flt_impl(py, v, None, None)
}

/// `left and right`, as Python answers it: the left value itself when it is false.
fn and<'py>(left: Bound<'py, PyAny>, right: impl FnOnce() -> R<'py>) -> R<'py> {
    if left.is_truthy()? {
        right()
    } else {
        Ok(left)
    }
}

/// `left or right`.
pub(crate) fn or<'py>(left: Bound<'py, PyAny>, right: impl FnOnce() -> R<'py>) -> R<'py> {
    if left.is_truthy()? {
        Ok(left)
    } else {
        right()
    }
}

/// `first, second = value`, with the interpreter's error for any other length.
pub(crate) fn unpack2<'py>(
    value: &Bound<'py, PyAny>,
) -> PyResult<(Bound<'py, PyAny>, Bound<'py, PyAny>)> {
    let n = value.len()?;
    if n != 2 {
        let side = if n > 2 { "too many" } else { "not enough" };
        return Err(PyValueError::new_err(format!(
            "{side} values to unpack (expected 2, got {n})"
        )));
    }
    Ok((value.get_item(0)?, value.get_item(1)?))
}

/// `a, b, c = value`, with the interpreter's errors.
pub(crate) fn unpack3<'py>(value: &Bound<'py, PyAny>) -> PyResult<[Bound<'py, PyAny>; 3]> {
    if value.getattr_opt("__iter__")?.is_none() && value.getattr_opt("__getitem__")?.is_none() {
        return Err(PyTypeError::new_err(format!(
            "cannot unpack non-iterable {} object",
            value.get_type().name()?
        )));
    }
    let part: Vec<Bound<'py, PyAny>> = value.try_iter()?.collect::<PyResult<_>>()?;
    <[_; 3]>::try_from(part).map_err(|v| {
        let n = v.len();
        let side = if n > 3 { "too many" } else { "not enough" };
        PyValueError::new_err(format!("{side} values to unpack (expected 3, got {n})"))
    })
}

/// `_(text).format(*args)`, thrown.
pub(crate) fn refuse<'py>(
    py: Python<'py>,
    text: &str,
    args: impl pyo3::call::PyCallArgs<'py>,
    exc: Option<&str>,
) -> PyErr {
    match tr_fmt(py, text, args) {
        Ok(msg) => throw(py, &msg, exc, None),
        Err(e) => e,
    }
}

fn tr_obj<'py>(py: Python<'py>, v: &Bound<'py, PyAny>) -> R<'py> {
    crate::utils::tr(py, v)
}

/// `frappe.has_permission(doctype, ptype)`.
fn may(py: Python<'_>, doctype: &Bound<'_, PyAny>, ptype: &str) -> PyResult<bool> {
    frappe(py)?
        .getattr("has_permission")?
        .call1((doctype, ptype))?
        .is_truthy()
}

// ---- who may open a report ---------------------------------------------------------------------

/// `get_report_doc` (:30-64).
#[pyfunction]
fn query_report_get_report_doc<'py>(py: Python<'py>, report_name: Bound<'py, PyAny>) -> R<'py> {
    let get_doc = frappe(py)?.getattr("get_doc")?;
    let mut doc = get_doc.call1(("Report", &report_name))?;
    doc.setattr("custom_columns", PyList::empty(py))?;
    doc.setattr("custom_filters", PyList::empty(py))?;
    if doc.getattr("report_type")?.eq("Custom Report")? {
        let custom = doc;
        doc = here(py, "get_reference_report")?.call1((&custom,))?;
        doc.setattr("custom_report", &report_name)?;
        let json = custom.getattr("json")?;
        if json.is_truthy()? {
            let data = json_loads(py, &json)?;
            if data.is_truthy()? {
                doc.setattr("custom_columns", get(&data, "columns")?)?;
                doc.setattr("custom_filters", get(&data, "filters")?)?;
            }
        }
        doc.setattr("is_custom_report", true)?;
        doc.setattr("prepared_report", custom.getattr("prepared_report")?)?;
    }
    if !doc.call_method0("is_permitted")?.is_truthy()? {
        let name = tr_obj(py, &doc.getattr("name")?)?;
        return Err(refuse(
            py,
            "You don't have access to Report: {0}",
            (name,),
            Some("PermissionError"),
        ));
    }
    let ref_doctype = doc.getattr("ref_doctype")?;
    if !may(py, &ref_doctype, "report")? {
        let name = tr_obj(py, &doc.getattr("ref_doctype")?)?;
        return Err(refuse(
            py,
            "You don't have permission to get a report on: {0}",
            (name,),
            Some("PermissionError"),
        ));
    }
    if doc.getattr("disabled")?.is_truthy()? {
        let name = tr_obj(py, &report_name)?;
        return Err(refuse(py, "Report {0} is disabled", (name,), None));
    }
    Ok(doc)
}

/// `get_reference_report` (:266-270).
#[pyfunction]
fn query_report_get_reference_report<'py>(py: Python<'py>, report: Bound<'py, PyAny>) -> R<'py> {
    // A custom report may name itself.
    let _level = crate::recursion::enter(py)?;
    if report.getattr("report_type")?.ne("Custom Report")? {
        return Ok(report);
    }
    let reference = frappe(py)?
        .getattr("get_doc")?
        .call1(("Report", report.getattr("reference_report")?))?;
    here(py, "get_reference_report")?.call1((reference,))
}

/// `get_permitted_report_print_format` (:67-90).
#[pyfunction]
fn query_report_get_permitted_report_print_format<'py>(
    py: Python<'py>,
    print_format: Bound<'py, PyAny>,
) -> R<'py> {
    let filters = PyDict::new(py);
    filters.set_item("name", &print_format)?;
    filters.set_item("disabled", 0)?;
    filters.set_item("print_format_for", "Report")?;
    let fields = PyList::new(py, ["report", "html", "css", "print_format_type"])?;
    let pf = db(py)?.getattr("get_value")?.call(
        ("Print Format", filters, fields),
        Some(&kw(py, &[("as_dict", b(py, true))])?),
    )?;
    if !pf.is_truthy()? {
        return Err(refuse(
            py,
            "{0} is not an enabled Print Format for a Report",
            (bold(py, &print_format)?,),
            Some("DoesNotExistError"),
        ));
    }
    let report = here(py, "get_report_doc")?.call1((pf.getattr("report")?,))?;
    let ref_doctype = report.getattr("ref_doctype")?;
    if !may(py, &ref_doctype, "print")? {
        return Err(refuse(
            py,
            "You don't have permission to print: {0}",
            (tr_obj(py, &ref_doctype)?,),
            Some("PermissionError"),
        ));
    }
    Ok(pf)
}

/// `get_print_format_data` (:93-102): a Jinja template stays on the server.
#[pyfunction]
fn query_report_get_print_format_data<'py>(
    py: Python<'py>,
    print_format: Bound<'py, PyAny>,
) -> R<'py> {
    let pf = here(py, "get_permitted_report_print_format")?.call1((print_format,))?;
    let kind = pf.getattr("print_format_type")?;
    let out = PyDict::new(py);
    if kind.ne("Jinja")? {
        out.set_item("html", pf.getattr("html")?)?;
        out.set_item("css", pf.getattr("css")?)?;
    }
    out.set_item("print_format_type", kind)?;
    Ok(out.into_any())
}

/// `validate_filters_permissions` (:1242-1269): a Link filter may only name a document the user may
/// select, for the report's own filters and for those its script adds in the browser.
#[pyfunction]
fn query_report_validate_filters_permissions<'py>(
    py: Python<'py>,
    report_name: Bound<'py, PyAny>,
    mut filters: Bound<'py, PyAny>,
    user: Bound<'py, PyAny>,
    mut js_filters: Bound<'py, PyAny>,
) -> PyResult<()> {
    if !filters.is_truthy()? {
        return Ok(());
    }
    if js_filters.is_none() {
        js_filters = PyList::empty(py).into_any();
    }
    if is_str(&js_filters) {
        js_filters = json_loads(py, &js_filters)?;
    }
    if is_str(&filters) {
        filters = json_loads(py, &filters)?;
    }
    let report = frappe(py)?
        .getattr("get_doc")?
        .call1(("Report", report_name))?;
    let fields = report.getattr("filters")?.add(js_filters)?;
    for field in fields.try_iter()? {
        let mut field = field?;
        if let Some(as_dict) = field.getattr_opt("as_dict")? {
            field = as_dict.call0()?;
        }
        if !(filters.contains(get(&field, "fieldname")?)?
            && get(&field, "fieldtype")?.eq("Link")?)
        {
            continue;
        }
        let doctype = get(&field, "options")?;
        let value = filters.get_item(get(&field, "fieldname")?)?;
        let asked = kw(
            py,
            &[
                ("doctype", doctype.clone()),
                ("ptype", s(py, "select")),
                ("doc", value.clone()),
                ("user", user.clone()),
            ],
        )?;
        if !here(py, "has_permission")?
            .call((), Some(&asked))?
            .is_truthy()?
        {
            return Err(refuse(
                py,
                "You do not have permission to access {0}: {1}.",
                (doctype, value),
                None,
            ));
        }
    }
    Ok(())
}

// ---- running a report --------------------------------------------------------------------------

/// `get_report_result` (:105-118).
#[pyfunction]
fn query_report_get_report_result<'py>(
    py: Python<'py>,
    report: Bound<'py, PyAny>,
    filters: Bound<'py, PyAny>,
) -> R<'py> {
    let _level = crate::recursion::enter(py)?;
    let kind = report.getattr("report_type")?;
    if kind.eq("Query Report")? {
        report.call_method1("execute_query_report", (filters,))
    } else if kind.eq("Script Report")? {
        report.call_method1("execute_script_report", (filters,))
    } else if kind.eq("Custom Report")? {
        let reference = here(py, "get_report_doc")?.call1((report.getattr("report_name")?,))?;
        here(py, "get_report_result")?.call1((reference, filters))
    } else {
        Ok(none(py))
    }
}

/// The columns to show (:141-181): those of this run, or the saved ones that are still there and the
/// ones a user added; and which of them may skip User Permissions, as only the report itself can say.
fn shown_columns<'py>(
    py: Python<'py>,
    report: &Bound<'py, PyAny>,
    own: Bound<'py, PyList>,
    custom_columns: &Bound<'py, PyAny>,
) -> PyResult<(Bound<'py, PyAny>, Bound<'py, PyList>)> {
    let own_names = PyList::empty(py);
    let ignoring = PyDict::new(py);
    for column in own.iter() {
        let name = column.get_item("fieldname")?;
        own_names.append(&name)?;
        if get(&column, "ignore_user_permissions")?.is_truthy()? {
            ignoring.set_item(name, get(&column, "options")?)?;
        }
    }
    let mut columns = own.into_any();
    if get(report, "custom_columns")?.is_truthy()? {
        let kept = PyList::empty(py);
        for column in report.getattr("custom_columns")?.try_iter()? {
            let column = column?;
            if get(&column, "link_field")?.is_truthy()?
                || own_names.contains(column.get_item("fieldname")?)?
            {
                kept.append(column)?;
            }
        }
        columns = kept.into_any();
    }
    if custom_columns.is_truthy()? {
        for column in custom_columns.try_iter()? {
            let column = column?;
            let after = column.get_item("insert_after_index")?.add(1)?;
            columns.call_method1("insert", (after, column))?;
        }
    }
    let added = PyList::empty(py);
    for column in columns.try_iter()? {
        let column = column?;
        let name = column.get_item("fieldname")?;
        let skips = match ignoring.get_item(&name)? {
            Some(options) => get(&column, "options")?.eq(options)?,
            None => false,
        };
        if skips {
            column.set_item("ignore_user_permissions", 1)?;
        } else {
            column.call_method1("pop", ("ignore_user_permissions", none(py)))?;
        }
    }
    for column in columns.try_iter()? {
        let column = column?;
        if !own_names.contains(column.get_item("fieldname")?)? {
            added.append(column)?;
        }
    }
    Ok((columns, added))
}

/// `generate_report_result` (:121-209), under `read_only` in the Python layer.
#[pyfunction]
fn query_report_generate_report_result<'py>(
    py: Python<'py>,
    report: Bound<'py, PyAny>,
    filters: Bound<'py, PyAny>,
    user: Bound<'py, PyAny>,
    custom_columns: Bound<'py, PyAny>,
    is_tree: Bound<'py, PyAny>,
    parent_field: Bound<'py, PyAny>,
) -> R<'py> {
    let user = or(user, || session_user(py))?;
    let mut filters = or(filters, || Ok(PyList::empty(py).into_any()))?;
    if filters.is_truthy()? && is_str(&filters) {
        filters = json_loads(py, &filters)?;
    }
    let res = or(
        here(py, "get_report_result")?.call1((&report, &filters))?,
        || Ok(PyList::empty(py).into_any()),
    )?;
    let six = here(py, "ljust_list")?.call1((res, 6))?;
    let part: Vec<Bound<'py, PyAny>> = six.try_iter()?.collect::<PyResult<_>>()?;
    let [columns, result, message, chart, summary, skip_total_row] = <[_; 6]>::try_from(part)
        .map_err(|v| {
            let n = v.len();
            let side = if n > 6 { "too many" } else { "not enough" };
            PyValueError::new_err(format!("{side} values to unpack (expected 6, got {n})"))
        })?;
    let get_column_as_dict = here(py, "get_column_as_dict")?;
    let own = PyList::empty(py);
    if columns.is_truthy()? {
        for column in columns.try_iter()? {
            own.append(get_column_as_dict.call1((column?,))?)?;
        }
    }
    // A column without a fieldname stops here, before the rows are read.
    for column in own.iter() {
        column.get_item("fieldname")?;
    }
    let mut result = here(py, "normalize_result")?.call1((result, &own))?;
    let (columns, added) = shown_columns(py, &report, own, &custom_columns)?;
    if !added.is_empty() {
        result = here(py, "add_custom_column_data")?.call1((added, result))?;
    }
    if result.is_truthy()? {
        result = here(py, "get_filtered_data")?.call1((
            report.getattr("ref_doctype")?,
            &columns,
            result,
            user,
        ))?;
    }
    let has_total_row = and(cint(py, &report.getattr("add_total_row")?)?, || {
        and(result.clone(), || Ok(b(py, !skip_total_row.is_truthy()?)))
    })?;
    if has_total_row.is_truthy()? {
        result = here(py, "add_total_row")?.call(
            (result, &columns),
            Some(&kw(
                py,
                &[("is_tree", is_tree), ("parent_field", parent_field)],
            )?),
        )?;
    }
    if filters.is_instance_of::<PyDict>() && get(&filters, "translate_data")?.is_truthy()? {
        result = here(py, "translate_report_data")?.call1((result, has_total_row))?;
    }
    let time = frappe(py)?
        .getattr("cache")?
        .call_method1("hget", ("report_execution_time", report.getattr("name")?))?;
    let out = PyDict::new(py);
    out.set_item("result", result)?;
    out.set_item("columns", columns)?;
    out.set_item("message", message)?;
    out.set_item("chart", chart)?;
    out.set_item("report_summary", summary)?;
    out.set_item("skip_total_row", or(skip_total_row, || o(py, 0))?)?;
    out.set_item("status", none(py))?;
    out.set_item("execution_time", or(time, || o(py, 0))?)?;
    if report.getattr("snapshot_report")?.is_truthy()? {
        let synced = report.getattr("doctype_to_sync")?;
        if synced.is_truthy()? {
            let latest = here(py, "get_latest_complete_sync")?
                .call1((synced.get_item(0)?.getattr("doc_type")?,))?;
            if latest.is_truthy()? {
                out.set_item("snapshot_report", true)?;
                out.set_item("snapshot_at", latest.getattr("creation")?)?;
            }
        }
    }
    Ok(out.into_any())
}

/// `normalize_result` (:212-225): rows as dicts.
#[pyfunction]
fn query_report_normalize_result<'py>(
    py: Python<'py>,
    result: Bound<'py, PyAny>,
    columns: Bound<'py, PyAny>,
) -> R<'py> {
    let names: Vec<Bound<'py, PyAny>> = columns
        .try_iter()?
        .map(|c| c?.get_item("fieldname"))
        .collect::<PyResult<_>>()?;
    if !(result.is_truthy()? && is_row_list(&result.get_item(0)?)) {
        return Ok(result);
    }
    let data = PyList::empty(py);
    for row in result.try_iter()? {
        let row = row?;
        let as_dict = PyDict::new(py);
        for (idx, name) in names.iter().enumerate() {
            as_dict.set_item(name, row.get_item(idx)?)?;
        }
        data.append(as_dict)?;
    }
    Ok(data.into_any())
}

/// Whose prepared result this is (:329-341): the user's own of this report, or of a custom report on
/// it; anything else needs permission on the Prepared Report itself.
fn check_prepared_report<'py>(
    py: Python<'py>,
    dn: &Bound<'py, PyAny>,
    report: &Bound<'py, PyAny>,
    report_name: &Bound<'py, PyAny>,
    user: &Bound<'py, PyAny>,
) -> PyResult<()> {
    let f = frappe(py)?;
    let db = db(py)?;
    let own = PyDict::new(py);
    own.set_item("name", dn)?;
    own.set_item("owner", user)?;
    let prepared_for = db.call_method1("get_value", ("Prepared Report", own, "report_name"))?;
    if prepared_for.eq(report_name)? {
        return Ok(());
    }
    let mut foreign = !prepared_for.is_truthy()?
        || !db
            .call_method1("exists", ("Report", &prepared_for))?
            .is_truthy()?;
    if !foreign {
        let doc = f.getattr("get_doc")?.call1(("Report", &prepared_for))?;
        let reference = here(py, "get_reference_report")?.call1((doc,))?;
        foreign = reference.getattr("name")?.ne(report.getattr("name")?)?;
    }
    if foreign {
        f.getattr("has_permission")?.call(
            ("Prepared Report", "read", dn),
            Some(&kw(py, &[("throw", b(py, true))])?),
        )?;
    }
    Ok(())
}

/// The part of `_run` that stock logs an error for (:324-349).
#[allow(clippy::too_many_arguments)]
fn answer<'py>(
    py: Python<'py>,
    report: &Bound<'py, PyAny>,
    report_name: &Bound<'py, PyAny>,
    mut filters: Bound<'py, PyAny>,
    user: Bound<'py, PyAny>,
    custom_columns: Bound<'py, PyAny>,
    is_tree: Bound<'py, PyAny>,
    parent_field: Bound<'py, PyAny>,
    prepared: bool,
) -> R<'py> {
    if !prepared {
        let result = here(py, "generate_report_result")?.call1((
            report,
            filters,
            user,
            custom_columns,
            is_tree,
            parent_field,
        ))?;
        let name = or(report.getattr("reference_report")?, || {
            report.getattr("name")
        })?;
        here(py, "add_data_to_monitor")?.call((), Some(&kw(py, &[("report", name)])?))?;
        return Ok(result);
    }
    let dn = if filters.is_truthy()? {
        if is_str(&filters) {
            filters = json_loads(py, &filters)?;
        }
        let dn = filters.call_method1("pop", ("prepared_report_name", none(py)))?;
        if dn.is_truthy()? {
            check_prepared_report(py, &dn, report, report_name, &user)?;
        }
        dn
    } else {
        s(py, "")
    };
    here(py, "get_prepared_report_result")?.call1((report, filters, dn, user))
}

/// `_run` (:298-363).
#[pyfunction]
#[pyo3(signature = (report_name, filters, user, ignore_prepared_report, custom_columns, is_tree,
    parent_field, are_default_filters, js_filters))]
#[allow(clippy::too_many_arguments)]
fn query_report_run<'py>(
    py: Python<'py>,
    report_name: Bound<'py, PyAny>,
    mut filters: Bound<'py, PyAny>,
    user: Bound<'py, PyAny>,
    ignore_prepared_report: Bound<'py, PyAny>,
    custom_columns: Bound<'py, PyAny>,
    is_tree: Bound<'py, PyAny>,
    parent_field: Bound<'py, PyAny>,
    are_default_filters: Bound<'py, PyAny>,
    js_filters: Bound<'py, PyAny>,
) -> R<'py> {
    let user = or(user, || session_user(py))?;
    here(py, "validate_filters_permissions")?.call1((&report_name, &filters, &user, js_filters))?;
    let report = here(py, "get_report_doc")?.call1((&report_name,))?;
    if !may(py, &report.getattr("ref_doctype")?, "report")? {
        frappe(py)?.getattr("msgprint")?.call(
            (tr(
                py,
                "Must have report permission to access this report.",
            )?,),
            Some(&kw(py, &[("raise_exception", b(py, true))])?),
        )?;
    }
    let with_defaults = || -> PyResult<bool> {
        Ok(sbool_impl(py, &are_default_filters)?.is_truthy()?
            && get(&report, "custom_filters")?.is_truthy()?)
    };
    if with_defaults()? {
        filters = report.getattr("custom_filters")?;
    }
    let prepared = report.getattr("prepared_report")?.is_truthy()?
        && !sbool_impl(py, &ignore_prepared_report)?.is_truthy()?
        && !custom_columns.is_truthy()?;
    let result = answer(
        py,
        &report,
        &report_name,
        filters,
        user,
        custom_columns,
        is_tree,
        parent_field,
        prepared,
    );
    let result = match result {
        Ok(result) => result,
        Err(e) => {
            if e.is_instance_of::<pyo3::exceptions::PyException>(py) {
                let title = format!("Report execution failed for: {}", pystr(&report_name)?);
                crate::jobs::log_error_for(py, &title, &e)?;
            }
            return Err(e);
        }
    };
    let total = and(report.getattr("add_total_row")?, || {
        let skip = result.call_method1("get", ("skip_total_row", false))?;
        Ok(b(py, !skip.is_truthy()?))
    })?;
    result.set_item("add_total_row", total)?;
    if with_defaults()? {
        result.set_item("custom_filters", report.getattr("custom_filters")?)?;
    }
    let get_column_as_dict = here(py, "get_column_as_dict")?;
    let columns = PyList::empty(py);
    let shown = get(&result, "columns")?;
    if shown.is_truthy()? {
        for column in shown.try_iter()? {
            columns.append(get_column_as_dict.call1((column?,))?)?;
        }
    }
    let titles = here(py, "get_report_link_titles")?.call1((columns, get(&result, "result")?))?;
    here(py, "send_link_titles")?.call1((titles,))?;
    Ok(result)
}

/// The standard reports Frappe ships with a script. RFrappe has none of its reports' files, and says so
/// where the browser would otherwise get a report without its filters.
const FRAPPE_REPORTS_WITH_JS: [&str; 8] = [
    "addresses_and_contacts",
    "audit_system_hooks",
    "database_storage_usage_by_tables",
    "permitted_documents_for_user",
    "prepared_report_analytics",
    "todo",
    "user_doctype_permissions",
    "website_analytics",
];

/// `get_script` (:228-263).
#[pyfunction]
fn query_report_get_script<'py>(py: Python<'py>, report_name: Bound<'py, PyAny>) -> R<'py> {
    let f = frappe(py)?;
    let report = here(py, "get_report_doc")?.call1((&report_name,))?;
    let module = or(report.getattr("module")?, || {
        db(py)?.call_method1(
            "get_value",
            ("DocType", report.getattr("ref_doctype")?, "module"),
        )
    })?;
    let custom = f
        .getattr("get_cached_value")?
        .call1(("Module Def", &module, "custom"))?;
    let os_path = mattr(py, "os", "path")?;
    let scrubbed = pystr(&here(py, "scrub")?.call1((report.getattr("name")?,))?)?;
    let module_path = if custom.is_truthy()? {
        s(py, "")
    } else {
        here(py, "get_module_path")?.call1((&module,))?
    };
    // A custom module is a row without a folder; its paths stay empty.
    let (mut script_path, mut print_path) = (module_path.clone(), module_path.clone());
    if module_path.is_truthy()? {
        let folder = os_path.call_method1("join", (&module_path, "report", &scrubbed))?;
        script_path = os_path.call_method1("join", (&folder, format!("{scrubbed}.js")))?;
        print_path = os_path.call_method1("join", (&folder, format!("{scrubbed}.html")))?;
    }
    let mut script = none(py);
    if os_path
        .call_method1("exists", (&script_path,))?
        .is_truthy()?
    {
        let file = builtin(py, "open")?.call1((script_path,))?;
        let text = file.call_method0("read");
        file.call_method0("close")?;
        script = text?.add(format!("\n\n//# sourceURL={scrubbed}.js"))?;
    } else if FRAPPE_REPORTS_WITH_JS.contains(&scrubbed.as_str())
        && module_path.is_truthy()?
        && crate::form_meta::is_frappes(py, &module)?
    {
        return Err(PyNotImplementedError::new_err(format!(
            "the script of Frappe's own report {} (frappe/*/report/{scrubbed}/{scrubbed}.js) is not in RFrappe yet",
            report.getattr("name")?
        )));
    }
    let html_format = here(py, "get_html_format")?.call1((print_path,))?;
    if !script.is_truthy()? && report.getattr("javascript")?.is_truthy()? {
        script = report
            .getattr("javascript")?
            .add(format!("\n\n//# sourceURL={scrubbed}__custom"))?;
    }
    if !script.is_truthy()? {
        let name = pystr(&mattr(py, "json", "dumps")?.call1((&report_name,))?)?;
        script = s(py, &format!("frappe.query_reports[{name}]={{}}"));
    }
    let out = PyDict::new(py);
    out.set_item("script", here(py, "render_include")?.call1((script,))?)?;
    out.set_item("html_format", html_format)?;
    let time = f
        .getattr("cache")?
        .call_method1("hget", ("report_execution_time", report_name))?;
    out.set_item("execution_time", or(time, || o(py, 0))?)?;
    out.set_item("filters", report.getattr("filters")?)?;
    let custom_name = if get(&report, "is_custom_report")?.is_truthy()? {
        report.getattr("name")?
    } else {
        none(py)
    };
    out.set_item("custom_report_name", custom_name)?;
    Ok(out.into_any())
}

// ---- prepared results --------------------------------------------------------------------------

/// `get_user_facing_error` (:401-423): the message of a traceback, without the exception's class.
#[pyfunction]
fn query_report_get_user_facing_error<'py>(
    py: Python<'py>,
    traceback: Bound<'py, PyAny>,
    keep_line_breaks: Bound<'py, PyAny>,
) -> R<'py> {
    if !traceback.is_truthy()? {
        return Ok(s(py, ""));
    }
    let lines = traceback
        .call_method0("strip")?
        .call_method0("splitlines")?;
    let mut message = lines.get_item(-1)?;
    if lines.len()? > 1 {
        message = message.call_method1("partition", (": ",))?.get_item(2)?;
    }
    let sub = mattr(py, "re", "sub")?;
    if keep_line_breaks.is_truthy()? {
        let flags = kw(py, &[("flags", mattr(py, "re", "IGNORECASE")?)])?;
        message = sub.call((r"<br\s*/?>", "\n", message), Some(&flags))?;
    }
    message = sub.call1((r"<[^>]*>", " ", message))?;
    let mut out = Vec::new();
    for line in message.call_method1("split", ("\n",))?.try_iter()? {
        let words = line?.call_method0("split")?;
        out.push(pystr(&s(py, " ").call_method1("join", (words,))?)?);
    }
    let text = s(py, &out.join("\n")).call_method0("strip")?;
    mattr(py, "html", "unescape")?.call1((text,))
}

/// `get_report_data` (:430-446): the stored result with its columns, their labels in the reader's
/// language. Older documents keep the columns in a field, or in the first row.
fn stored_result<'py>(py: Python<'py>, doc: &Bound<'py, PyAny>, data: Bound<'py, PyAny>) -> R<'py> {
    let own = get(doc, "columns")?;
    let (data, columns) = if own.is_truthy()? || data.is_instance_of::<PyList>() {
        let mut columns = own;
        if columns.is_truthy()? {
            columns = json_loads(py, &doc.getattr("columns")?)?;
        }
        let columns = or(columns, || data.get_item(0))?;
        let wrapped = PyDict::new(py);
        wrapped.set_item("result", data)?;
        (wrapped.into_any(), columns)
    } else {
        let columns = get(&data, "columns")?;
        (data, columns)
    };
    for column in columns.try_iter()? {
        let column = column?;
        if column.is_instance_of::<PyDict>() && get(&column, "label")?.is_truthy()? {
            column.set_item("label", tr_obj(py, &column.get_item("label")?)?)?;
        }
    }
    let with = PyDict::new(py);
    with.set_item("columns", columns)?;
    data.bitor(with)
}

/// `get_prepared_report_result` (:426-466).
#[pyfunction]
fn query_report_get_prepared_report_result<'py>(
    py: Python<'py>,
    report: Bound<'py, PyAny>,
    filters: Bound<'py, PyAny>,
    mut dn: Bound<'py, PyAny>,
    user: Bound<'py, PyAny>,
) -> R<'py> {
    let last = mattr(
        py,
        "frappe.core.doctype.prepared_report.prepared_report",
        "get_last_processed_prepared_report",
    )?;
    if !dn.is_truthy()? {
        let name = or(get(&report, "custom_report")?, || {
            get(&report, "report_name")
        })?;
        dn = last.call1((filters, user, name))?;
    }
    let mut doc = none(py);
    if dn.is_truthy()? {
        doc = frappe(py)?
            .getattr("get_doc")?
            .call1(("Prepared Report", dn))?;
    }
    let out = PyDict::new(py);
    if doc.is_truthy()? && doc.getattr("status")?.eq("Error")? {
        let error = here(py, "get_user_facing_error")?.call(
            (doc.getattr("error_message")?,),
            Some(&kw(py, &[("keep_line_breaks", b(py, true))])?),
        )?;
        // The browser gets the message, not the traceback.
        doc.setattr("error_message", none(py))?;
        out.set_item("prepared_report", true)?;
        out.set_item("doc", doc)?;
        out.set_item("error", error)?;
        return Ok(out.into_any());
    }
    let mut report_data = out.into_any();
    if doc.is_truthy()? {
        let read = || -> R<'py> {
            let content = doc.call_method0("get_prepared_data")?;
            let data = json_loads(py, &content.call_method1("decode", ("utf-8",))?)?;
            if data.is_truthy()? {
                return stored_result(py, &doc, data);
            }
            Ok(PyDict::new(py).into_any())
        };
        match read() {
            Ok(data) => report_data = data,
            // What RFrappe cannot do yet must not pass for a broken result.
            Err(e) if e.is_instance_of::<PyNotImplementedError>(py) => return Err(e),
            Err(e) if e.is_instance_of::<pyo3::exceptions::PyException>(py) => {
                crate::jobs::log_doc_error(py, &doc, "Prepared report render failed", &e)?;
                let text = tr(py, "Prepared report render failed")?
                    .add(format!(": {}", pystr(&e.value(py).str()?.into_any())?))?;
                frappe(py)?.getattr("msgprint")?.call1((text,))?;
                doc = none(py);
            }
            Err(e) => return Err(e),
        }
    }
    let with = PyDict::new(py);
    with.set_item("prepared_report", true)?;
    with.set_item("doc", doc)?;
    report_data.bitor(with)
}

// ---- columns a user added ----------------------------------------------------------------------

/// `link_field` of an added column; old custom reports store the fieldname alone.
fn link_field<'py>(py: Python<'py>, column: &Bound<'py, PyAny>) -> R<'py> {
    let link_field = get(column, "link_field")?;
    if !is_str(&link_field) {
        return Ok(link_field);
    }
    let d = new_dict(py)?;
    d.set_item("fieldname", link_field)?;
    d.set_item("names", PyList::empty(py))?;
    Ok(d)
}

/// `add_custom_column_data` (:366-398): column by column, because one may be reached through another.
#[pyfunction]
fn query_report_add_custom_column_data<'py>(
    py: Python<'py>,
    custom_columns: Bound<'py, PyAny>,
    result: Bound<'py, PyAny>,
) -> R<'py> {
    let mut pending = custom_columns;
    while pending.is_truthy()? {
        let data = here(py, "get_data_for_custom_report")?.call1((&pending, &result))?;
        let unresolved = PyList::empty(py);
        for column in pending.try_iter()? {
            let column = column?;
            let key = PyTuple::new(py, [get(&column, "doctype")?, get(&column, "fieldname")?])?;
            if !data.contains(&key)? {
                unresolved.append(column)?;
                continue;
            }
            let values = data.call_method1("get", (&key,))?;
            let link_field = link_field(py, &column)?;
            for row in result.try_iter()? {
                let row = row?;
                let reference = row.call_method1("get", (get(&link_field, "fieldname")?,))?;
                if !reference.is_truthy()? {
                    continue;
                }
                let value = values.call_method1("get", (reference,))?;
                row.set_item(get(&column, "fieldname")?, value)?;
            }
        }
        if unresolved.len() == pending.len()? {
            break;
        }
        pending = unresolved.into_any();
    }
    Ok(result)
}

/// `get_data_for_custom_report` (:937-962).
#[pyfunction]
fn query_report_get_data_for_custom_report<'py>(
    py: Python<'py>,
    columns: Bound<'py, PyAny>,
    result: Bound<'py, PyAny>,
) -> R<'py> {
    let out = PyDict::new(py);
    for column in columns.try_iter()? {
        let column = column?;
        if !get(&column, "link_field")?.is_truthy()? {
            continue;
        }
        let link_field = link_field(py, &column)?;
        let fieldname = get(&column, "fieldname")?;
        let doctype = get(&column, "doctype")?;
        let row_key = get(&link_field, "fieldname")?;
        let names = PyList::empty(py);
        for row in result.try_iter()? {
            let value = row?.call_method1("get", (&row_key,))?;
            if value.is_truthy()? {
                names.append(value)?;
            }
        }
        let names = list_of_set(py, names.as_any())?;
        if !names.is_empty() {
            // A fieldname that a report column has too comes as `fieldname-doctype`.
            let field = fieldname.call_method1("split", ("-",))?.get_item(0)?;
            let values = here(py, "get_data_for_custom_field")?.call1((&doctype, field, names))?;
            out.set_item(PyTuple::new(py, [doctype, fieldname])?, values)?;
        }
    }
    Ok(out.into_any())
}

/// `get_data_for_custom_field` (:922-934): one field of the documents the user may read.
#[pyfunction]
fn query_report_get_data_for_custom_field<'py>(
    py: Python<'py>,
    doctype: Bound<'py, PyAny>,
    field: Bound<'py, PyAny>,
    mut names: Bound<'py, PyAny>,
) -> R<'py> {
    let f = frappe(py)?;
    if !may(py, &doctype, "read")? {
        return Err(refuse(
            py,
            "Not Permitted to read {0}",
            (tr_obj(py, &doctype)?,),
            Some("PermissionError"),
        ));
    }
    let filters = PyDict::new(py);
    if names.is_truthy()? {
        if is_str(&names) || names.is_instance_of::<pyo3::types::PyByteArray>() {
            names = f.getattr("json")?.call_method1("loads", (names,))?;
        }
        filters.set_item("name", PyList::new(py, [s(py, "in"), names])?)?;
    }
    let asked = kw(
        py,
        &[
            ("filters", filters.into_any()),
            (
                "fields",
                PyList::new(py, [s(py, "name"), field])?.into_any(),
            ),
            ("as_list", o(py, 1)?),
        ],
    )?;
    let rows = f.getattr("get_list")?.call((doctype,), Some(&asked))?;
    f.getattr("_dict")?.call1((rows,))
}

/// `save_report` (:965-1001): a Custom Report on a report the user may open.
#[pyfunction]
fn query_report_save_report<'py>(
    py: Python<'py>,
    reference_report: Bound<'py, PyAny>,
    report_name: Bound<'py, PyAny>,
    columns: Bound<'py, PyAny>,
    filters: Bound<'py, PyAny>,
) -> R<'py> {
    let f = frappe(py)?;
    let report_doc = here(py, "get_report_doc")?.call1((&reference_report,))?;
    let own = PyDict::new(py);
    own.set_item("report_name", &report_name)?;
    own.set_item("is_standard", "No")?;
    own.set_item("report_type", "Custom Report")?;
    let docname = db(py)?.call_method1("exists", ("Report", own))?;
    let get_doc = f.getattr("get_doc")?;
    let msgprint = f.getattr("msgprint")?;
    if docname.is_truthy()? {
        let report = get_doc.call1(("Report", &docname))?;
        let parse_json = f.getattr("parse_json")?;
        let json = parse_json.call1((or(report.getattr("json")?, || Ok(s(py, "{}")))?,))?;
        json.set_item("columns", parse_json.call1((columns,))?)?;
        json.set_item("filters", parse_json.call1((filters,))?)?;
        let compact = kw(
            py,
            &[("separators", PyTuple::new(py, [",", ":"])?.into_any())],
        )?;
        let changed = PyDict::new(py);
        changed.set_item(
            "json",
            mattr(py, "json", "dumps")?.call((json,), Some(&compact))?,
        )?;
        report.call_method1("update", (changed,))?;
        report.call_method0("save")?;
        msgprint.call1((tr(py, "Report updated successfully")?,))?;
        return Ok(docname);
    }
    let values = PyDict::new(py);
    values.set_item("doctype", "Report")?;
    values.set_item("report_name", report_name)?;
    values.set_item(
        "json",
        format!(
            "{{\"columns\":{},\"filters\":{}}}",
            pystr(&columns.str()?.into_any())?,
            pystr(&filters.str()?.into_any())?
        ),
    )?;
    values.set_item("ref_doctype", report_doc.getattr("ref_doctype")?)?;
    values.set_item("is_standard", "No")?;
    values.set_item("report_type", "Custom Report")?;
    values.set_item("reference_report", reference_report)?;
    let report = get_doc.call1((values,))?.call_method(
        "insert",
        (),
        Some(&kw(py, &[("ignore_permissions", b(py, true))])?),
    )?;
    let name = report.getattr("name")?;
    msgprint.call1((tr_fmt(py, "{0} saved successfully", (tr_obj(py, &name)?,))?,))?;
    report.getattr("name")
}

// ---- the rows the viewer may see ---------------------------------------------------------------

/// `get_filtered_data` (:1004-1048): masks, then the rows a share or the User Permissions of every
/// linked DocType allow.
#[pyfunction]
fn query_report_get_filtered_data<'py>(
    py: Python<'py>,
    ref_doctype: Bound<'py, PyAny>,
    columns: Bound<'py, PyAny>,
    data: Bound<'py, PyAny>,
    user: Bound<'py, PyAny>,
) -> R<'py> {
    let f = frappe(py)?;
    let linked = here(py, "get_linked_doctypes")?.call1((&columns, &data))?;
    let match_filters = here(py, "get_user_match_filters")?
        .call((&linked,), Some(&kw(py, &[("user", user.clone())])?))?;
    let shared = if ref_doctype.is_none() {
        shares_of_none(py, &user)?
    } else {
        f.getattr("share")?
            .getattr("get_shared")?
            .call1((&ref_doctype, &user))?
    };
    let columns_dict = here(py, "get_columns_dict")?.call1((columns,))?;
    if ref_doctype.is_none() {
        return Err(no_doctype(py)?);
    }
    let meta = f.getattr("get_meta")?.call1((&ref_doctype,))?;
    let rights = here(py, "get_role_permissions")?.call1((&meta, &user))?;
    let if_owner = get(
        &rights.call_method1("get", ("if_owner", PyDict::new(py)))?,
        "report",
    )?;
    if meta.call_method0("get_masked_fields")?.is_truthy()? {
        let mask = mattr(py, "frappe.model.utils.mask", "mask_field_value")?;
        for field in meta.call_method0("get_masked_fields")?.try_iter()? {
            let field = field?;
            let fieldname = field.getattr("fieldname")?;
            for row in data.try_iter()? {
                let row = row?;
                let value = row.call_method1("get", (&fieldname,))?;
                row.set_item(&fieldname, mask.call1((&field, value))?)?;
            }
        }
    }
    if !match_filters.is_truthy()? {
        return builtin(py, "list")?.call1((data,));
    }
    let result = PyList::empty(py);
    let has_match = here(py, "has_match")?;
    let own_key = linked.call_method1("get", (&ref_doctype,))?;
    let by_share = own_key.is_truthy()? && shared.is_truthy()?;
    for row in data.try_iter()? {
        let row = row?;
        let mut keep = by_share && shared.contains(row.call_method1("get", (&own_key,))?)?;
        if !keep {
            keep = has_match
                .call1((
                    &row,
                    &linked,
                    &match_filters,
                    &ref_doctype,
                    &if_owner,
                    &columns_dict,
                    &user,
                ))?
                .is_truthy()?;
        }
        if keep {
            result.append(row)?;
        }
    }
    Ok(result.into_any())
}

/// `has_match` (:1051-1124): every linked DocType must have one set of User Permissions that the row
/// fits, or be the user's own row. An empty row is kept.
#[pyfunction]
#[allow(clippy::too_many_arguments)]
fn query_report_has_match<'py>(
    py: Python<'py>,
    row: Bound<'py, PyAny>,
    linked_doctypes: Bound<'py, PyAny>,
    doctype_match_filters: Bound<'py, PyAny>,
    ref_doctype: Bound<'py, PyAny>,
    if_owner: Bound<'py, PyAny>,
    columns_dict: Bound<'py, PyAny>,
    user: Bound<'py, PyAny>,
) -> PyResult<bool> {
    if !row.is_truthy()? {
        return Ok(true);
    }
    let owner = get(&columns_dict, "owner")?;
    let is_owner_column = |idx: &Bound<'py, PyAny>| columns_dict.get_item(idx)?.eq(&owner);
    let links: Vec<(Bound<'py, PyAny>, Bound<'py, PyAny>)> = linked_doctypes
        .call_method0("items")?
        .try_iter()?
        .map(|i| i?.extract())
        .collect::<PyResult<_>>()?;
    for entry in doctype_match_filters.call_method0("items")?.try_iter()? {
        let (doctype, filter_list): (Bound<'py, PyAny>, Bound<'py, PyAny>) = entry?.extract()?;
        let mut matched = false;
        if doctype.eq(&ref_doctype)? && if_owner.is_truthy()? {
            let idx = get(&linked_doctypes, "User")?;
            matched = !idx.is_none() && row.get_item(&idx)?.eq(&user)? && is_owner_column(&idx)?;
        }
        if !matched {
            for allowed in filter_list.try_iter()? {
                let allowed = allowed?;
                if fits(py, &row, &links, &allowed, &ref_doctype, &is_owner_column)? {
                    matched = true;
                    break;
                }
            }
        }
        if !matched {
            return Ok(false);
        }
    }
    Ok(true)
}

/// One set of User Permissions against a row (:1085-1111).
fn fits<'py>(
    py: Python<'py>,
    row: &Bound<'py, PyAny>,
    links: &[(Bound<'py, PyAny>, Bound<'py, PyAny>)],
    allowed: &Bound<'py, PyAny>,
    ref_doctype: &Bound<'py, PyAny>,
    is_owner_column: &dyn Fn(&Bound<'py, PyAny>) -> PyResult<bool>,
) -> PyResult<bool> {
    let mut fits = true;
    for (doctype, idx) in links {
        if doctype.eq("User")? && is_owner_column(idx)? {
            continue;
        }
        let cell = if row.is_instance_of::<PyDict>() {
            row.call_method1("get", (idx,))?
        } else if is_row_list(row) {
            row.get_item(idx)?
        } else {
            none(py)
        };
        if allowed.contains(doctype)?
            && !allowed.call_method1("get", (doctype,))?.contains(&cell)?
            && db(py)?
                .call_method1("exists", (doctype, &cell))?
                .is_truthy()?
        {
            return Ok(false);
        }
        if fits {
            let asked = kw(
                py,
                &[
                    ("doctype", ref_doctype.clone()),
                    ("user", session_user(py)?),
                ],
            )?;
            fits = here(py, "has_unrestricted_read_access")?
                .call((), Some(&asked))?
                .is_truthy()?;
        }
    }
    Ok(fits)
}

/// `has_unrestricted_read_access` (:1127-1150), under `request_cache` in the Python layer: a rule for
/// one of the user's roles that is not "only if creator".
#[pyfunction]
fn query_report_has_unrestricted_read_access<'py>(
    py: Python<'py>,
    doctype: Bound<'py, PyAny>,
    user: Bound<'py, PyAny>,
) -> PyResult<bool> {
    let roles = here(py, "get_roles")?.call1((user,))?;
    let filters = PyDict::new(py);
    filters.set_item("parent", doctype)?;
    filters.set_item("role", PyList::new(py, [s(py, "in"), roles])?)?;
    filters.set_item("permlevel", 0)?;
    filters.set_item("read", 1)?;
    filters.set_item("if_owner", 0)?;
    let exists = db(py)?.getattr("exists")?;
    let standard = exists.call1(("DocPerm", &filters))?.is_truthy()?;
    let custom = exists.call1(("Custom DocPerm", &filters))?.is_truthy()?;
    Ok(custom || standard)
}

/// `get_linked_doctypes` (:1153-1187): the Link columns by DocType, without those that hold nothing.
#[pyfunction]
fn query_report_get_linked_doctypes<'py>(
    py: Python<'py>,
    columns: Bound<'py, PyAny>,
    data: Bound<'py, PyAny>,
) -> R<'py> {
    let linked = PyDict::new(py);
    let columns_dict = here(py, "get_columns_dict")?.call1((&columns,))?;
    for idx in 0..columns.len()? {
        let df = columns_dict.get_item(idx)?;
        if get(&df, "fieldtype")?.eq("Link")?
            && !get(&df, "ignore_user_permissions")?.is_truthy()?
        {
            let by_index = data.is_truthy()? && is_row_list(&data.get_item(0)?);
            let options = df.get_item("options")?;
            if by_index {
                linked.set_item(options, idx)?;
            } else {
                linked.set_item(options, df.get_item("fieldname")?)?;
            }
        }
    }
    let with_value = PyList::empty(py);
    for row in data.try_iter()? {
        let row = row?;
        if !row.is_truthy()? || row.len()? == with_value.len() {
            continue;
        }
        let cells = if is_row_list(&row) {
            builtin(py, "enumerate")?.call1((row,))?
        } else if row.is_instance_of::<PyDict>() {
            row.call_method0("items")?
        } else {
            row
        };
        for cell in cells.try_iter()? {
            let (column, value) = unpack2(&cell?)?;
            if value.is_truthy()? && !with_value.contains(&column)? {
                with_value.append(column)?;
            }
        }
    }
    for (doctype, key) in linked.copy()?.iter() {
        if !with_value.contains(key)? {
            linked.del_item(doctype)?;
        }
    }
    Ok(linked.into_any())
}

/// `get_columns_dict` (:1190-1202): each column under its index and its fieldname.
#[pyfunction]
fn query_report_get_columns_dict<'py>(py: Python<'py>, columns: Bound<'py, PyAny>) -> R<'py> {
    let out = new_dict(py)?;
    let get_column_as_dict = here(py, "get_column_as_dict")?;
    for (idx, column) in columns.try_iter()?.enumerate() {
        let column = get_column_as_dict.call1((column?,))?;
        out.set_item(idx, &column)?;
        out.set_item(column.get_item("fieldname")?, &column)?;
    }
    Ok(out)
}

/// `get_column_as_dict` (:1205-1228): a column's dict, or its `Label:Type/Options:Width` text.
#[pyfunction]
fn query_report_get_column_as_dict<'py>(py: Python<'py>, col: Bound<'py, PyAny>) -> R<'py> {
    let out = new_dict(py)?;
    let scrub = |label: Bound<'py, PyAny>| frappe(py)?.getattr("scrub")?.call1((label,));
    if is_str(&col) {
        let parts = col.call_method1("split", (":",))?;
        let n = parts.len()?;
        if n > 1 {
            let kind = parts.get_item(1)?;
            if kind.contains("/")? {
                let (kind, options) = unpack2(&kind.call_method1("split", ("/",))?)?;
                out.set_item("fieldtype", kind)?;
                out.set_item("options", options)?;
            } else {
                out.set_item("fieldtype", kind)?;
            }
            if n == 3 {
                out.set_item("width", parts.get_item(2)?)?;
            }
        }
        out.set_item("label", parts.get_item(0)?)?;
        out.set_item("fieldname", scrub(parts.get_item(0)?)?)?;
    } else {
        out.call_method1("update", (col,))?;
        if !out.contains("fieldname")? {
            out.set_item("fieldname", scrub(out.get_item("label")?)?)?;
        }
    }
    Ok(out)
}

/// `frappe.share.get_shared(None, user)` (share.py:183-214): `share_get_shared` takes a DocType's name only.
fn shares_of_none<'py>(py: Python<'py>, user: &Bound<'py, PyAny>) -> R<'py> {
    let equals = |field: &str, value: &Bound<'py, PyAny>| (field, "=", value).into_pyobject(py);
    let one = o(py, 1)?;
    let filters = PyList::new(
        py,
        [equals("read", &one)?, equals("share_doctype", &none(py))?],
    )?;
    let or_filters = PyList::new(py, [equals("user", user)?])?;
    if user.ne("Guest")? {
        or_filters.append(equals("everyone", &one)?)?;
    }
    frappe(py)?.getattr("get_all")?.call(
        ("DocShare",),
        Some(&kw(
            py,
            &[
                ("fields", PyList::new(py, ["share_name"])?.into_any()),
                ("filters", filters.into_any()),
                ("or_filters", or_filters.into_any()),
                ("order_by", none(py)),
            ],
        )?),
    )
}

/// What `frappe.get_meta(None)` raises in stock.
pub(crate) fn no_doctype(py: Python<'_>) -> PyResult<PyErr> {
    let text = tr_fmt(py, "{0} {1} not found", (tr(py, "DocType")?, none(py)))?;
    Ok(throw(py, &text, Some("DoesNotExistError"), None))
}

/// `get_user_match_filters` (:1231-1239).
#[pyfunction]
fn query_report_get_user_match_filters<'py>(
    py: Python<'py>,
    doctypes: Bound<'py, PyAny>,
    user: Bound<'py, PyAny>,
) -> R<'py> {
    let out = PyDict::new(py);
    let build = mattr(py, "frappe.desk.reportview", "build_match_conditions")?;
    for doctype in doctypes.try_iter()? {
        let doctype = doctype?;
        let filters = build.call1((&doctype, &user, false))?;
        if filters.is_truthy()? {
            out.set_item(doctype, filters)?;
        }
    }
    Ok(out.into_any())
}

// ---- totals and translation --------------------------------------------------------------------

/// What `add_total_row` reads from a column (:852-874): fieldtype, options, fieldname.
fn total_column<'py>(
    py: Python<'py>,
    col: &Bound<'py, PyAny>,
    meta: &Bound<'py, PyAny>,
) -> PyResult<[Bound<'py, PyAny>; 3]> {
    if !is_str(col) {
        return Ok([
            get(col, "fieldtype")?,
            get(col, "options")?,
            get(col, "fieldname")?,
        ]);
    }
    let (mut fieldtype, mut options, mut fieldname) = (none(py), none(py), none(py));
    if meta.is_truthy()? {
        let field = meta.call_method1("get_field", (col,))?;
        if field.is_truthy()? {
            fieldtype = field.getattr("fieldtype")?;
            fieldname = field.getattr("fieldname")?;
        }
    } else {
        let parts = col.call_method1("split", (":",))?;
        if parts.len()? > 1 {
            fieldtype = parts.get_item(1)?;
            if !fieldtype.is_truthy()? {
                fieldtype = s(py, "Data");
            } else if fieldtype.contains("/")? {
                (fieldtype, options) = unpack2(&fieldtype.call_method1("split", ("/",))?)?;
            }
        }
    }
    Ok([fieldtype, options, fieldname])
}

/// `add_total_row` (:840-919): sums, the mean of a percentage over the rows at the top of the tree,
/// "Total" in the first cell unless its column can hold a sum or a date.
#[pyfunction]
fn query_report_add_total_row<'py>(
    py: Python<'py>,
    result: Bound<'py, PyAny>,
    columns: Bound<'py, PyAny>,
    meta: Bound<'py, PyAny>,
    is_tree: Bound<'py, PyAny>,
    parent_field: Bound<'py, PyAny>,
) -> R<'py> {
    let total_row = PyList::new(py, std::iter::repeat_n("", columns.len()?))?;
    let mut percent_columns: Vec<usize> = Vec::new();
    let is_tree = is_tree.is_truthy()?;
    let dict_rows = result.is_truthy()? && result.get_item(0)?.is_instance_of::<PyDict>();
    let is_child = |row: &Bound<'py, PyAny>| -> PyResult<bool> {
        Ok(is_tree && row.call_method1("get", (&parent_field,))?.is_truthy()?)
    };
    for (idx, col) in columns.try_iter()?.enumerate() {
        let [mut fieldtype, options, fieldname] = total_column(py, &col?, &meta)?;
        for row in result.try_iter()? {
            let row = row?;
            if !dict_rows && idx >= row.len()? {
                continue;
            }
            let cell = if dict_rows {
                row.call_method1("get", (&fieldname,))?
            } else {
                row.get_item(idx)?
            };
            if fieldtype.is_none() {
                if cell.is_instance_of::<PyInt>() {
                    fieldtype = s(py, "Int");
                } else if cell.is_instance_of::<PyFloat>() {
                    fieldtype = s(py, "Float");
                }
            }
            let kind = fieldtype.extract::<String>().unwrap_or_default();
            if matches!(
                kind.as_str(),
                "Currency" | "Int" | "Float" | "Percent" | "Duration"
            ) {
                let value = flt(py, &cell)?;
                if value.is_truthy()? && !is_child(&row)? {
                    let sum = flt(py, &total_row.get_item(idx)?)?.add(value)?;
                    total_row.set_item(idx, sum)?;
                }
            }
            if kind == "Percent" && !percent_columns.contains(&idx) {
                percent_columns.push(idx);
            }
            if kind == "Time" && cell.is_truthy()? {
                if !total_row.get_item(idx)?.is_truthy()? {
                    let zero = mattr(py, "datetime", "timedelta")?.call0()?;
                    total_row.set_item(idx, zero)?;
                }
                total_row.set_item(idx, total_row.get_item(idx)?.add(cell)?)?;
            }
        }
        if fieldtype.eq("Link")? && options.eq("Currency")? {
            let first = result.get_item(0)?;
            let currency = if dict_rows {
                first.call_method1("get", (&fieldname,))?
            } else {
                first.get_item(idx)?
            };
            total_row.set_item(idx, currency)?;
        }
    }
    let mut rows = 0usize;
    for row in result.try_iter()? {
        if !is_child(&row?)? {
            rows += 1;
        }
    }
    for idx in percent_columns {
        let mean = flt(py, &total_row.get_item(idx)?)?.div(rows.max(1))?;
        total_row.set_item(idx, mean)?;
    }
    let first = columns.get_item(0)?;
    let first_type = if is_str(&first) {
        let parts = first.call_method1("split", (":",))?;
        if parts.len()? > 1 {
            parts
                .get_item(1)?
                .call_method1("split", ("/", 1))?
                .get_item(0)?
        } else {
            none(py)
        }
    } else {
        get(&first, "fieldtype")?
    };
    let numeric = [
        "Currency", "Int", "Float", "Percent", "Date", "Datetime", "Time",
    ];
    if !PyTuple::new(py, numeric)?.contains(first_type)? {
        total_row.set_item(0, tr(py, "Total")?)?;
    }
    result.call_method1("append", (total_row,))?;
    Ok(result)
}

/// `translate_report_data` (:1272-1277): every text of the rows, but not of the total row.
#[pyfunction]
fn query_report_translate_report_data<'py>(
    py: Python<'py>,
    data: Bound<'py, PyAny>,
    total_row: Bound<'py, PyAny>,
) -> R<'py> {
    let rows = if total_row.is_truthy()? {
        data.get_item(pyo3::types::PySlice::new(py, 0, -1, 1))?
    } else {
        data.clone()
    };
    for row in rows.try_iter()? {
        let row = row?;
        for item in row.call_method0("items")?.try_iter()? {
            let (field, value): (Bound<'py, PyAny>, Bound<'py, PyAny>) = item?.extract()?;
            if is_str(&value) {
                row.set_item(field, tr_obj(py, &value)?)?;
            }
        }
    }
    Ok(data)
}

// ---- frappe.monitor ----------------------------------------------------------------------------

/// `add_data_to_monitor` (frappe:frappe/monitor.py:35-39): the request's monitor, which only a site
/// with `monitor` in its config has.
#[pyfunction]
fn monitor_add_data_to_monitor<'py>(py: Python<'py>, kwargs: Bound<'py, PyDict>) -> PyResult<()> {
    if let Some(monitor) = local(py)?.getattr_opt("monitor")? {
        monitor.call_method("add_custom_data", (), Some(&kwargs))?;
    }
    Ok(())
}

/// `get_trace_id` (frappe:frappe/monitor.py:42-45).
#[pyfunction]
pub(crate) fn monitor_get_trace_id(py: Python<'_>) -> R<'_> {
    match local(py)?.getattr_opt("monitor")? {
        Some(monitor) if monitor.is_truthy()? => monitor.getattr("data")?.getattr("uuid"),
        _ => Ok(none(py)),
    }
}

// ---- frappe.core.utils -------------------------------------------------------------------------

/// `ljust_list` (frappe:frappe/core/utils.py:72-86): a copy, made longer.
#[pyfunction]
fn core_ljust_list<'py>(
    py: Python<'py>,
    list: Bound<'py, PyAny>,
    length: Bound<'py, PyAny>,
    fill_word: Bound<'py, PyAny>,
) -> R<'py> {
    let list = builtin(py, "list")?.call1((list,))?;
    let missing = length.sub(list.len()?)?;
    if missing.gt(0)? {
        let filled = PyList::new(py, [fill_word])?.into_any().mul(missing)?;
        list.call_method1("extend", (filled,))?;
    }
    Ok(list)
}

pub(crate) fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(query_report_get_report_doc, m)?)?;
    m.add_function(wrap_pyfunction!(query_report_get_reference_report, m)?)?;
    m.add_function(wrap_pyfunction!(
        query_report_get_permitted_report_print_format,
        m
    )?)?;
    m.add_function(wrap_pyfunction!(query_report_get_print_format_data, m)?)?;
    m.add_function(wrap_pyfunction!(
        query_report_validate_filters_permissions,
        m
    )?)?;
    m.add_function(wrap_pyfunction!(query_report_get_report_result, m)?)?;
    m.add_function(wrap_pyfunction!(query_report_generate_report_result, m)?)?;
    m.add_function(wrap_pyfunction!(query_report_normalize_result, m)?)?;
    m.add_function(wrap_pyfunction!(query_report_run, m)?)?;
    m.add_function(wrap_pyfunction!(query_report_get_script, m)?)?;
    m.add_function(wrap_pyfunction!(query_report_get_user_facing_error, m)?)?;
    m.add_function(wrap_pyfunction!(
        query_report_get_prepared_report_result,
        m
    )?)?;
    m.add_function(wrap_pyfunction!(query_report_add_custom_column_data, m)?)?;
    m.add_function(wrap_pyfunction!(
        query_report_get_data_for_custom_report,
        m
    )?)?;
    m.add_function(wrap_pyfunction!(query_report_get_data_for_custom_field, m)?)?;
    m.add_function(wrap_pyfunction!(query_report_save_report, m)?)?;
    m.add_function(wrap_pyfunction!(query_report_get_filtered_data, m)?)?;
    m.add_function(wrap_pyfunction!(query_report_has_match, m)?)?;
    m.add_function(wrap_pyfunction!(
        query_report_has_unrestricted_read_access,
        m
    )?)?;
    m.add_function(wrap_pyfunction!(query_report_get_linked_doctypes, m)?)?;
    m.add_function(wrap_pyfunction!(query_report_get_columns_dict, m)?)?;
    m.add_function(wrap_pyfunction!(query_report_get_column_as_dict, m)?)?;
    m.add_function(wrap_pyfunction!(query_report_get_user_match_filters, m)?)?;
    m.add_function(wrap_pyfunction!(query_report_add_total_row, m)?)?;
    m.add_function(wrap_pyfunction!(query_report_translate_report_data, m)?)?;
    m.add_function(wrap_pyfunction!(monitor_add_data_to_monitor, m)?)?;
    m.add_function(wrap_pyfunction!(monitor_get_trace_id, m)?)?;
    m.add_function(wrap_pyfunction!(core_ljust_list, m)?)?;
    Ok(())
}
