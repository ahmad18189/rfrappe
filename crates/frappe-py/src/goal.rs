//! BOT-03 batch 1b: `frappe.utils.goal` (frappe:frappe/utils/goal.py), the month by month numbers
//! of a document's dashboard. `get_monthly_results` copies a stock defect: the aggregate is of the
//! field's name as text, not of its values (:43), so only "count" is a real number.

use crate::desk_assign::{mattr, o, throw, tr};
use crate::model::get_field_currency;
use crate::qb::RunQuery;
use crate::utils::{frappe, kw, pystr, s, R};
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;
use pyo3::types::{PyDict, PyList};

const GOAL: &str = "frappe.utils.goal";

fn sibling<'py>(py: Python<'py>, name: &str) -> R<'py> {
    mattr(py, GOAL, name)
}

/// `frappe.throw(f"Invalid ...: {value}")`, not translated.
fn invalid(py: Python<'_>, what: &str, value: &Bound<'_, PyAny>) -> PyResult<PyErr> {
    let msg = format!("Invalid {what}: {}", pystr(value)?);
    Ok(throw(py, &s(py, &msg), None, None))
}

/// `get_monthly_results` (:15-50): with the caller's permissions.
#[pyfunction]
fn goal_get_monthly_results<'py>(
    py: Python<'py>,
    goal_doctype: Bound<'py, PyAny>,
    goal_field: Bound<'py, PyAny>,
    date_col: Bound<'py, PyAny>,
    filters: Bound<'py, PyAny>,
    aggregation: Bound<'py, PyAny>,
) -> R<'py> {
    let lower = pystr(&aggregation.call_method0("lower")?)?;
    if !["sum", "avg", "count", "min", "max"].contains(&lower.as_str()) {
        return Err(invalid(py, "aggregation type", &aggregation)?);
    }
    let doctype: String = goal_doctype.extract()?;
    let valid = crate::site::Ctx::new(py)?
        .meta(&doctype)?
        .meta
        .valid_fields();
    for (what, field) in [("goal field", &goal_field), ("date field", &date_col)] {
        let known = field
            .extract::<String>()
            .is_ok_and(|name| valid.contains(&name));
        if !known {
            return Err(invalid(py, what, field)?);
        }
    }
    let table = sibling(py, "DocType")?.call1((&goal_doctype,))?;
    let month = sibling(py, "DateFormat")?
        .call1((table.get_item(date_col)?, "%m-%Y"))?
        .call_method1("as_", ("month_year",))?;
    let value = sibling(py, "Function")?.call1((aggregation, goal_field))?;
    let rows = frappe(py)?
        .getattr("qb")?
        .getattr("get_query")?
        .call(
            (),
            Some(&kw(
                py,
                &[
                    ("table", goal_doctype),
                    ("fields", PyList::new(py, [month, value])?.into_any()),
                    ("filters", filters),
                    ("ignore_permissions", o(py, false)?),
                ],
            )?),
        )?
        .call_method1("groupby", ("month_year",))?
        .run_query()?;
    let out = PyDict::new(py);
    out.call_method1("update", (rows,))?;
    Ok(out.into_any())
}

/// `with suppress(ValueError): return frappe.parse_json(text)`.
fn parse_or_none<'py>(text: Bound<'py, PyAny>) -> PyResult<Option<Bound<'py, PyAny>>> {
    let py = text.py();
    match frappe(py)?.getattr("parse_json")?.call1((text,)) {
        Ok(v) => Ok(Some(v)),
        Err(e) if e.is_instance_of::<PyValueError>(py) => Ok(None),
        Err(e) => Err(e),
    }
}

fn entry<'py>(title: Bound<'py, PyAny>, color: &str, value: Bound<'py, PyAny>) -> R<'py> {
    let py = title.py();
    let d = PyDict::new(py);
    d.set_item("title", title)?;
    d.set_item("color", color)?;
    d.set_item("value", value)?;
    Ok(d.into_any())
}

/// `get_monthly_goal_graph_data` (:53-157): the last twelve months, from the document's stored
/// history when it has one, else counted now.
#[pyfunction]
#[allow(clippy::too_many_arguments)]
fn goal_get_monthly_goal_graph_data<'py>(
    py: Python<'py>,
    title: Bound<'py, PyAny>,
    doctype: Bound<'py, PyAny>,
    docname: Bound<'py, PyAny>,
    goal_value_field: Bound<'py, PyAny>,
    goal_total_field: Bound<'py, PyAny>,
    goal_history_field: Bound<'py, PyAny>,
    goal_doctype: Bound<'py, PyAny>,
    goal_doctype_link: Bound<'py, PyAny>,
    goal_field: Bound<'py, PyAny>,
    date_field: Bound<'py, PyAny>,
    aggregation: Bound<'py, PyAny>,
    filters: Bound<'py, PyAny>,
) -> R<'py> {
    let doc = frappe(py)?
        .getattr("get_doc")?
        .call1((&doctype, &docname))?;
    doc.call_method0("check_permission")?;
    let meta = doc.getattr("meta")?;
    let field = |name: &Bound<'py, PyAny>| meta.call_method1("get_field", (name,));
    let format_value = sibling(py, "format_value")?;
    let flt = |v: &Bound<'py, PyAny>| -> PyResult<f64> {
        sibling(py, "flt")?.call1((v,))?.extract::<f64>()
    };

    let goal = doc.call_method1("get", (&goal_value_field,))?;
    let today = sibling(py, "now_datetime")?.call0()?.call_method0("date")?;
    let current = doc.call_method1("get", (&goal_total_field,))?;
    let this_month = crate::utils_date::strftime(&today, "%m-%Y")?;
    let formatted = format_value.call1((&current, field(&goal_total_field)?, &doc))?;
    let history = doc.call_method1("get", (goal_history_field,))?;

    let mut by_month = None;
    if history.is_truthy()? && sibling(py, "cstr")?.call1((&history,))?.contains("{")? {
        by_month = parse_or_none(history)?.filter(|v| !v.is_none());
    }
    let by_month = match by_month {
        Some(v) => v,
        None => {
            let text = if filters.is_truthy()? {
                filters
            } else {
                s(py, "{}")
            };
            let filters = parse_or_none(text)?.unwrap_or_else(|| PyDict::new(py).into_any());
            if doctype.ne(&goal_doctype)? {
                filters.set_item(goal_doctype_link, docname)?;
            }
            sibling(py, "get_monthly_results")?.call1((
                goal_doctype,
                goal_field,
                date_field,
                filters,
                aggregation,
            ))?
        }
    };
    by_month.set_item(this_month, &current)?;

    let summary = PyList::new(py, [entry(tr(py, "This month")?, "#ffa00a", formatted)?])?;
    let data = PyDict::new(py);
    let target = flt(&goal)?;
    let markers = PyList::empty(py);
    if target > 0.0 {
        let formatted = format_value.call1((&goal, field(&goal_value_field)?, &doc))?;
        summary.append(entry(tr(py, "Goal")?, "#5e64ff", formatted)?)?;
        let share = mattr(py, "builtins", "round")?.call1((flt(&current)? / target * 100.0,))?;
        let share = s(py, &format!("{}%", pystr(&share)?));
        summary.append(entry(tr(py, "Completed")?, "#28a745", share)?)?;
        let marker = PyDict::new(py);
        marker.set_item("label", tr(py, "Goal")?)?;
        marker.set_item("lineType", "dashed")?;
        marker.set_item("value", sibling(py, "flt")?.call1((&goal,))?)?;
        markers.append(marker)?;
    }

    let (labels, values, texts) = (PyList::empty(py), PyList::empty(py), PyList::empty(py));
    for i in 0..12 {
        let date = sibling(py, "add_to_date")?.call(
            (&today,),
            Some(&kw(
                py,
                &[("months", o(py, -i)?), ("as_datetime", o(py, true)?)],
            )?),
        )?;
        labels.insert(0, crate::utils_date::strftime(&date, "%b %y")?)?;
        let month = crate::utils_date::strftime(&date, "%m-%Y")?;
        let value = by_month.call_method1("get", (month, 0))?;
        values.insert(0, &value)?;
        texts.insert(
            0,
            format_value.call1((value, field(&goal_total_field)?, &doc))?,
        )?;
    }
    let dataset = PyDict::new(py);
    dataset.set_item("values", values)?;
    dataset.set_item("formatted", texts)?;
    data.set_item("datasets", PyList::new(py, [dataset])?)?;
    data.set_item("labels", labels)?;
    if !markers.is_empty() {
        data.set_item("yMarkers", markers)?;
    }

    let mut total = field(&goal_total_field)?;
    if !total.is_truthy()? {
        total = frappe(py)?.getattr("_dict")?.call0()?;
    }
    let out = PyDict::new(py);
    out.set_item("title", title)?;
    out.set_item("fieldtype", total.getattr("fieldtype")?)?;
    out.set_item("currency", get_field_currency(py, &total, Some(&doc))?)?;
    out.set_item("data", data)?;
    out.set_item("summary", summary)?;
    Ok(out.into_any())
}

pub(crate) fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(goal_get_monthly_results, m)?)?;
    m.add_function(wrap_pyfunction!(goal_get_monthly_goal_graph_data, m)?)?;
    Ok(())
}
