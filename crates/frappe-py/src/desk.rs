//! `frappe.desk` query helpers and notification counts (BOT-03 batch 5a): reportview's
//! `execute`, `get`, `get_filters_cond`, `delete_bulk` and the argument checks behind `get` and
//! `frappe.client.get_list`; calendar's `get_event_conditions` and `get_events`;
//! `treeview.make_tree_args`; `frappe.model.db_query.get_order_by`; `dashboard_chart.get_result`
//! with `get_dates_from_timegrain`. Search lives in `desk_search.rs`, the notification counts and
//! `frappe.get_user()` in `desk_user.rs`.
//!
//! Each function follows stock's statements in stock's order, calling the Python objects stock
//! calls (`frappe.get_list`, the query engine, the PyPika fork, `sql_metadata`, `json`, `re`), so
//! their results and errors are stock's. Whatever is not built raises NotImplementedError naming
//! the stock lines.

use crate::imports::Modules;
use crate::utils::{frappe, kw, s, R};
use frappe_core::desk::{DISALLOWED_PARAMS, FILTER_OPERATORS};
use pyo3::exceptions::{PyIndexError, PyNotImplementedError};
use pyo3::prelude::*;
use pyo3::types::{PyDict, PyList, PySet, PyString, PyTuple};

pub(crate) fn not_built(what: &str) -> PyErr {
    PyNotImplementedError::new_err(format!("{what} is not implemented in RFrappe yet"))
}

pub(crate) fn int(py: Python<'_>, v: i64) -> Bound<'_, PyAny> {
    v.into_pyobject(py).expect("int").into_any()
}

pub(crate) fn none(py: Python<'_>) -> Bound<'_, PyAny> {
    py.None().into_bound(py)
}

/// `frappe._(msg)`.
pub(crate) fn tr<'py>(py: Python<'py>, msg: &str) -> R<'py> {
    frappe(py)?.getattr("_")?.call1((msg,))
}

/// `frappe._(msg).format(*args)`.
pub(crate) fn tr_fmt<'py>(
    py: Python<'py>,
    msg: &str,
    args: impl pyo3::call::PyCallArgs<'py>,
) -> R<'py> {
    tr(py, msg)?.call_method1("format", args)
}

/// `d.get(key)` on a dict or `frappe._dict`.
pub(crate) fn get<'py>(d: &Bound<'py, PyAny>, key: &str) -> R<'py> {
    d.call_method1("get", (key,))
}

pub(crate) fn json_loads<'py>(py: Python<'py>, v: &Bound<'py, PyAny>) -> R<'py> {
    py.module("json")?.call_method1("loads", (v,))
}

/// `frappe.throw(msg, exc, title=title)` with a message object; always an error.
pub(crate) fn throw_obj(
    py: Python<'_>,
    msg: &Bound<'_, PyAny>,
    exc: Option<&str>,
    title: Option<&Bound<'_, PyAny>>,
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

fn is_str(o: &Bound<'_, PyAny>) -> bool {
    o.is_instance_of::<PyString>()
}

fn is_list_or_tuple(o: &Bound<'_, PyAny>) -> bool {
    o.is_instance_of::<PyList>() || o.is_instance_of::<PyTuple>()
}

/// A Python `set` built from `items` in order, then `list(...)` of it: stock's `list(set(...))`
/// and `list({... for ...})`, whose order is the set's (both sides run with the same hash seed).
pub(crate) fn list_of_set<'py>(
    py: Python<'py>,
    items: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyList>> {
    let set = PySet::empty(py)?;
    for item in items.try_iter()? {
        set.add(item?)?;
    }
    PyList::new(py, set.iter())
}

// ---- frappe.model.db_query.get_order_by (frappe:frappe/model/db_query.py:1382-1403) ---------

#[pyfunction]
fn db_query_get_order_by<'py>(
    py: Python<'py>,
    doctype: Bound<'py, PyAny>,
    meta: Bound<'py, PyAny>,
) -> PyResult<String> {
    let _ = doctype;
    let sort_field = meta.getattr("sort_field")?;
    if sort_field.is_truthy()? && sort_field.contains(",")? {
        // `idx desc, creation desc` -> `idx desc, creation desc` (each part split, two words)
        let mut parts = Vec::new();
        for f in sort_field.call_method1("split", (",",))?.try_iter()? {
            let f = f?;
            let split = f.call_method("split", (), Some(&kw(py, &[("maxsplit", int(py, 2))])?))?;
            if !split.is_truthy()? {
                continue;
            }
            if split.len()? < 2 {
                return Err(PyIndexError::new_err("list index out of range"));
            }
            let a = split.get_item(0)?.call_method0("strip")?;
            let b = split.get_item(1)?.call_method0("strip")?;
            parts.push(format!("{} {}", a.str()?, b.str()?));
        }
        return Ok(parts.join(", "));
    }
    let field = if sort_field.is_truthy()? {
        sort_field.clone()
    } else {
        s(py, "creation")
    };
    let order = if sort_field.is_truthy()? {
        meta.getattr("sort_order")?
    } else {
        sort_field.clone()
    };
    let order = if order.is_truthy()? {
        order
    } else {
        s(py, "desc")
    };
    Ok(format!("{} {}", field.str()?, order.str()?))
}

// ---- frappe.desk.treeview.make_tree_args (frappe:frappe/desk/treeview.py:81-96) -------------

#[pyfunction]
fn treeview_make_tree_args<'py>(py: Python<'py>, kwarg: Bound<'py, PyDict>) -> R<'py> {
    let f = frappe(py)?;
    kwarg.call_method1("pop", ("cmd", none(py)))?;
    let doctype = kwarg.as_any().get_item("doctype")?;
    let parent_field = s(py, "parent_").add(f.getattr("scrub")?.call1((&doctype,))?)?;
    if kwarg.as_any().get_item("is_root")?.eq("false")? {
        kwarg.set_item("is_root", false)?;
    }
    if kwarg.as_any().get_item("is_root")?.eq("true")? {
        kwarg.set_item("is_root", true)?;
    }
    let parent = get(kwarg.as_any(), "parent")?;
    let parent = if parent.is_truthy()? {
        parent
    } else {
        kwarg.call_method1("get", (&parent_field,))?
    };
    if doctype.ne(&parent)? {
        kwarg.set_item(&parent_field, &parent)?;
    }
    f.getattr("_dict")?.call1((kwarg,))
}

// ---- frappe.desk.reportview ----------------------------------------------------------------

/// `get_filters_cond` (frappe:frappe/desk/reportview.py:1035-1079). `conditions` is changed in
/// place, as in stock.
pub(crate) fn get_filters_cond<'py>(
    py: Python<'py>,
    doctype: &Bound<'py, PyAny>,
    filters: Bound<'py, PyAny>,
    conditions: &Bound<'py, PyAny>,
    ignore_permissions: &Bound<'py, PyAny>,
    with_match_conditions: bool,
) -> R<'py> {
    let filters = if is_str(&filters) {
        json_loads(py, &filters)?
    } else {
        filters
    };
    if !filters.is_truthy()? {
        return Ok(s(py, ""));
    }
    let flt = if filters.is_instance_of::<PyDict>() {
        let flt = PyList::empty(py);
        for item in filters.call_method0("items")?.try_iter()? {
            let item = item?;
            let (key, value) = (item.get_item(0)?, item.get_item(1)?);
            if is_str(&value) && value.get_item(0)?.eq("!")? {
                let rest = value.get_item(pyo3::types::PySlice::new(py, 1, isize::MAX, 1))?;
                flt.append(PyList::new(py, [doctype.clone(), key, s(py, "!="), rest])?)?;
            } else if is_list_or_tuple(&value) && {
                let op = value.get_item(0)?.call_method0("lower")?;
                let mut hit = false;
                for o in FILTER_OPERATORS {
                    if op.eq(o)? {
                        hit = true;
                        break;
                    }
                }
                hit
            } {
                flt.append(PyList::new(
                    py,
                    [doctype.clone(), key, value.get_item(0)?, value.get_item(1)?],
                )?)?;
            } else {
                flt.append(PyList::new(py, [doctype.clone(), key, s(py, "="), value])?)?;
            }
        }
        flt.into_any()
    } else {
        filters
    };
    let engine = py
        .module("frappe.database.query")?
        .getattr("Engine")?
        .call0()?;
    engine.call_method(
        "get_query",
        (doctype,),
        Some(&kw(
            py,
            &[
                ("ignore_permissions", ignore_permissions.clone()),
                (
                    "db_query_compat",
                    true.into_pyobject(py)?.to_owned().into_any(),
                ),
            ],
        )?),
    )?;
    if with_match_conditions {
        let match_cond = engine.call_method0("build_match_conditions")?;
        if match_cond.is_truthy()? {
            conditions.call_method1("append", (match_cond,))?;
        }
    }
    engine.call_method1("build_filter_conditions", (flt, conditions))?;
    if conditions.is_truthy()? {
        let joined = s(py, " and ").call_method1("join", (conditions,))?;
        s(py, " and ").add(joined)
    } else {
        Ok(s(py, ""))
    }
}

#[pyfunction]
#[pyo3(signature = (doctype, filters, conditions, ignore_permissions=None, with_match_conditions=None))]
fn reportview_get_filters_cond<'py>(
    py: Python<'py>,
    doctype: Bound<'py, PyAny>,
    filters: Bound<'py, PyAny>,
    conditions: Bound<'py, PyAny>,
    ignore_permissions: Option<Bound<'py, PyAny>>,
    with_match_conditions: Option<Bound<'py, PyAny>>,
) -> R<'py> {
    let wmc = match &with_match_conditions {
        Some(w) => w.is_truthy()?,
        None => false,
    };
    get_filters_cond(
        py,
        &doctype,
        filters,
        &conditions,
        &ignore_permissions.unwrap_or_else(|| none(py)),
        wmc,
    )
}

/// `execute(doctype, *args, **kwargs)` (frappe:frappe/desk/reportview.py:124-125).
#[pyfunction]
#[pyo3(signature = (doctype, *args, **kwargs))]
pub(crate) fn reportview_execute<'py>(
    py: Python<'py>,
    doctype: Bound<'py, PyAny>,
    args: Bound<'py, PyTuple>,
    kwargs: Option<Bound<'py, PyDict>>,
) -> R<'py> {
    py.module("frappe.model.qb_query")?
        .getattr("DatabaseQuery")?
        .call1((doctype,))?
        .call_method("execute", args, kwargs.as_ref())
}

/// `delete_bulk(doctype, items)` (frappe:frappe/desk/reportview.py:819-859): one delete and one
/// commit per item, a rollback for each that fails, then once more over the failures if some
/// succeeded. RFrappe lets a NotImplementedError through: a path it has not built is never
/// reported as an item that could not be deleted.
#[pyfunction]
fn reportview_delete_bulk<'py>(
    py: Python<'py>,
    doctype: Bound<'py, PyAny>,
    items: Bound<'py, PyAny>,
) -> R<'py> {
    let _level = crate::recursion::enter(py)?;
    let f = frappe(py)?;
    let db = f.getattr("db")?;
    let n = items.len()?;
    let undeleted = PyList::empty(py);
    for (i, d) in items.try_iter()?.enumerate() {
        let d = d?;
        let step = || -> PyResult<()> {
            f.getattr("flags")?.setattr("in_bulk_delete", true)?;
            f.getattr("delete_doc")?.call1((&doctype, &d))?;
            if n >= 5 {
                let msg = PyDict::new(py);
                msg.set_item("progress", PyList::new(py, [i + 1, n])?)?;
                let title = tr(py, "Deleting {0}")?
                    .call_method1("format", (f.getattr("_")?.call1((&doctype,))?,))?;
                msg.set_item("title", title)?;
                msg.set_item("description", &d)?;
                f.getattr("publish_realtime")?.call(
                    ("progress", msg),
                    Some(&kw(
                        py,
                        &[("user", f.getattr("session")?.getattr("user")?)],
                    )?),
                )?;
            }
            db.call_method0("commit")?;
            Ok(())
        };
        if let Err(e) = step() {
            if e.is_instance_of::<PyNotImplementedError>(py)
                || !e.is_instance_of::<pyo3::exceptions::PyException>(py)
            {
                return Err(e);
            }
            undeleted.append(&d)?;
            db.call_method0("rollback")?;
        }
    }
    let failed = undeleted.len();
    if failed > 0 && n != failed {
        f.getattr("clear_messages")?.call0()?;
        return reportview_delete_bulk(py, doctype, undeleted.into_any());
    }
    let msgprint = f.getattr("msgprint")?;
    if failed > 0 {
        let joined = s(py, ", ").call_method1("join", (&undeleted,))?;
        let msg = tr_fmt(py, "Failed to delete {0} documents: {1}", (failed, joined))?;
        msgprint.call(
            (msg,),
            Some(&kw(
                py,
                &[
                    ("realtime", true.into_pyobject(py)?.to_owned().into_any()),
                    ("title", tr(py, "Bulk Operation Failed")?),
                ],
            )?),
        )?;
        return Ok(undeleted.into_any());
    }
    let msg = tr_fmt(py, "Deleted {0} records from {1} doctype", (n, &doctype))?;
    msgprint.call(
        (msg,),
        Some(&kw(
            py,
            &[
                ("realtime", true.into_pyobject(py)?.to_owned().into_any()),
                ("title", tr(py, "Bulk Operation Successful")?),
            ],
        )?),
    )?;
    Ok(PyList::empty(py).into_any())
}

/// `delete_items()` (frappe:frappe/desk/reportview.py:803-816): more than ten names go to the
/// queue as stock's job (`frappe.desk.reportview.delete_bulk` with `doctype` and `items`).
#[pyfunction]
fn reportview_delete_items(py: Python<'_>) -> R<'_> {
    let f = frappe(py)?;
    let form_dict = f.getattr("form_dict")?;
    let loaded = json_loads(py, &form_dict.call_method1("get", ("items",))?)?;
    let items = py.module("builtins")?.getattr("sorted")?.call(
        (loaded,),
        Some(&kw(
            py,
            &[("reverse", true.into_pyobject(py)?.to_owned().into_any())],
        )?),
    )?;
    let doctype = form_dict.call_method1("get", ("doctype",))?;
    if items.len()? > 10 {
        f.getattr("enqueue")?.call(
            ("frappe.desk.reportview.delete_bulk",),
            Some(&kw(py, &[("doctype", doctype), ("items", items)])?),
        )?;
        return Ok(none(py));
    }
    py.module("frappe.desk.reportview")?
        .getattr("delete_bulk")?
        .call1((doctype, items))
}

/// `extract_fieldnames(field)` (frappe:frappe/desk/reportview.py:278-294) without its
/// `lru_cache`, which stays on the Python function: `sql_metadata.Parser` is called where stock
/// calls it (decision 0006's precedent for third-party libraries).
#[pyfunction]
fn reportview_extract_fieldnames<'py>(py: Python<'py>, field: Bound<'py, PyAny>) -> R<'py> {
    let pattern = py
        .module("frappe.database.schema")?
        .getattr("SPECIAL_CHAR_PATTERN")?;
    if !pattern.call_method1("findall", (&field,))?.is_truthy()? {
        return Ok(PyList::new(py, [field])?.into_any());
    }
    let text = format!("select {} from _dummy", field.str()?);
    let columns = py
        .module("sql_metadata")?
        .getattr("Parser")?
        .call1((text,))?
        .getattr("columns")?;
    if !columns.is_truthy()? {
        let f: String = field.call_method0("lower")?.extract()?;
        if (f.contains("count(") || f.contains("sum(") || f.contains("avg(")) && f.contains('*') {
            return Ok(PyList::new(py, ["*"])?.into_any());
        }
    }
    Ok(columns)
}

fn model_const<'py>(py: Python<'py>, name: &str) -> R<'py> {
    py.module("frappe.model")?.getattr(name)
}

/// `is_standard(fieldname)` (frappe:frappe/desk/reportview.py:272-275).
fn is_standard(py: Python<'_>, fieldname: &Bound<'_, PyAny>) -> PyResult<bool> {
    let mut fieldname = fieldname.clone();
    if fieldname.contains(".")? {
        fieldname = fieldname
            .call_method1("split", (".",))?
            .get_item(1)?
            .call_method1("strip", ("`",))?;
    }
    for name in ["default_fields", "optional_fields", "child_table_fields"] {
        if model_const(py, name)?.contains(&fieldname)? {
            return Ok(true);
        }
    }
    Ok(false)
}

/// `raise_invalid_field(fieldname)` (frappe:frappe/desk/reportview.py:235-236).
fn raise_invalid_field(py: Python<'_>, fieldname: &Bound<'_, PyAny>) -> PyErr {
    let msg = match tr(py, "Field not permitted in query")
        .and_then(|m| m.add(format!(": {}", fieldname.str()?)))
    {
        Ok(m) => m,
        Err(e) => return e,
    };
    throw_obj(py, &msg, Some("DataError"), None)
}

/// `get_parenttype_and_fieldname(field, data)` (frappe:frappe/desk/reportview.py:342-358).
fn get_parenttype_and_fieldname<'py>(
    py: Python<'py>,
    field: &Bound<'py, PyAny>,
    data: &Bound<'py, PyAny>,
) -> PyResult<(Bound<'py, PyAny>, Bound<'py, PyAny>)> {
    let f = frappe(py)?;
    if field.contains(".")? {
        let parts = field.call_method1("split", (".",))?;
        let mut parenttype = parts.get_item(0)?;
        let fieldname = parts.get_item(1)?;
        let df = f
            .getattr("get_meta")?
            .call1((get(data, "doctype")?,))?
            .call_method1("get_field", (&parenttype,))?;
        if !df.is_truthy()?
            && parenttype
                .call_method1("startswith", ("tab",))?
                .is_truthy()?
        {
            parenttype = parenttype.get_item(pyo3::types::PySlice::new(py, 3, isize::MAX, 1))?;
        } else {
            parenttype = df.getattr("options")?;
        }
        Ok((parenttype, fieldname))
    } else {
        Ok((get(data, "doctype")?, field.call_method1("strip", ("`",))?))
    }
}

/// `get_meta_and_docfield(fieldname, data)` (frappe:frappe/desk/reportview.py:297-301).
fn get_meta_and_docfield<'py>(
    py: Python<'py>,
    fieldname: &Bound<'py, PyAny>,
    data: &Bound<'py, PyAny>,
) -> PyResult<(Bound<'py, PyAny>, Bound<'py, PyAny>)> {
    let (parenttype, fieldname) = get_parenttype_and_fieldname(py, fieldname, data)?;
    let meta = frappe(py)?.getattr("get_meta")?.call1((parenttype,))?;
    let df = meta.call_method1("get_field", (fieldname,))?;
    Ok((meta, df))
}

/// `parse_json(data)` (frappe:frappe/desk/reportview.py:321-339).
fn parse_json(py: Python<'_>, data: &Bound<'_, PyAny>) -> PyResult<()> {
    for key in ["filters", "applied_filters", "or_filters"] {
        let v = get(data, key)?;
        if v.is_truthy()? && is_str(&v) {
            data.set_item(key, json_loads(py, &v)?)?;
        }
    }
    let fields = get(data, "fields")?;
    if fields.is_truthy()? && is_str(&fields) {
        if fields.eq("*")? {
            data.set_item("fields", PyList::new(py, ["*"])?)?;
        } else {
            data.set_item("fields", json_loads(py, &fields)?)?;
        }
    }
    let docstatus = get(data, "docstatus")?;
    if is_str(&docstatus) {
        data.set_item("docstatus", json_loads(py, &docstatus)?)?;
    }
    let sus = get(data, "save_user_settings")?;
    if is_str(&sus) {
        data.set_item("save_user_settings", json_loads(py, &sus)?)?;
    } else {
        data.set_item("save_user_settings", true)?;
    }
    let cint = frappe(py)?.getattr("cint")?;
    for key in ["start", "page_length"] {
        let v = get(data, key)?;
        if is_str(&v) {
            data.set_item(key, cint.call1((v,))?)?;
        }
    }
    Ok(())
}

/// `setup_group_by(data)` (frappe:frappe/desk/reportview.py:218-232).
fn setup_group_by(py: Python<'_>, data: &Bound<'_, PyAny>) -> PyResult<()> {
    let f = frappe(py)?;
    let aggregate_function = get(data, "aggregate_function")?;
    if !(get(data, "group_by")?.is_truthy()? && aggregate_function.is_truthy()?) {
        return Ok(());
    }
    let lower = aggregate_function.call_method0("lower")?;
    if !(lower.eq("count")? || lower.eq("sum")? || lower.eq("avg")?) {
        return Err(throw_obj(
            py,
            &tr(py, "Invalid aggregate function")?,
            None,
            None,
        ));
    }
    let on_doctype = get(data, "aggregate_on_doctype")?;
    let on_field = get(data, "aggregate_on_field")?;
    if f.getattr("db")?
        .call_method1("has_column", (&on_doctype, &on_field))?
        .is_truthy()?
    {
        let field = format!("`tab{}`.`{}`", on_doctype.str()?, on_field.str()?);
        let entry = PyDict::new(py);
        entry.set_item(aggregate_function.call_method0("upper")?, field)?;
        entry.set_item("as", "_aggregate_column")?;
        get(data, "fields")?.call_method1("append", (entry,))?;
    } else {
        return Err(raise_invalid_field(py, &on_field));
    }
    for key in [
        "aggregate_on_doctype",
        "aggregate_on_field",
        "aggregate_function",
    ] {
        data.call_method1("pop", (key,))?;
    }
    Ok(())
}

/// `update_wildcard_field_param(data)` (frappe:frappe/desk/reportview.py:304-312).
fn update_wildcard_field_param(py: Python<'_>, data: &Bound<'_, PyAny>) -> PyResult<bool> {
    let fields = get(data, "fields")?;
    let star = (is_str(&fields) && fields.eq("*")?)
        || (is_list_or_tuple(&fields) && fields.len()? == 1 && fields.get_item(0)?.eq("*")?);
    if !star {
        return Ok(false);
    }
    let parenttype = get(data, "parenttype")?;
    let parent_type = if parenttype.is_truthy()? {
        parenttype
    } else {
        get(data, "parent_doctype")?
    };
    let permitted = model_const(py, "get_permitted_fields")?.call(
        (get(data, "doctype")?,),
        Some(&kw(
            py,
            &[
                ("parenttype", parent_type),
                (
                    "ignore_virtual",
                    true.into_pyobject(py)?.to_owned().into_any(),
                ),
            ],
        )?),
    )?;
    data.set_item("fields", permitted)?;
    Ok(true)
}

/// `validate_fields(data)` (frappe:frappe/desk/reportview.py:151-185).
fn validate_fields(py: Python<'_>, data: &Bound<'_, PyAny>) -> PyResult<()> {
    let wildcard = update_wildcard_field_param(py, data)?;
    let fields = get(data, "fields")?;
    let fields = if fields.is_truthy()? {
        fields
    } else {
        PyList::empty(py).into_any()
    };
    let extract = py
        .module("frappe.desk.reportview")?
        .getattr("extract_fieldnames")?;
    for field in PyList::new(py, fields.try_iter()?.collect::<PyResult<Vec<_>>>()?)?.iter() {
        if field.is_instance_of::<PyDict>() {
            continue;
        }
        let fieldname = extract.call1((&field,))?.get_item(0)?;
        if !fieldname.is_truthy()? {
            return Err(raise_invalid_field(py, &fieldname));
        }
        let last = fieldname
            .call_method1("rsplit", (".", 1))?
            .get_item(-1)?
            .call_method1("strip", ("`",))?;
        if last.eq("_comments")? {
            get(data, "fields")?.call_method1("remove", (&field,))?;
            continue;
        }
        if is_standard(py, &fieldname)? {
            continue;
        }
        let (meta, df) = get_meta_and_docfield(py, &fieldname, data)?;
        if !df.is_truthy()? {
            if wildcard {
                continue;
            }
            return Err(raise_invalid_field(py, &fieldname));
        }
        if df.getattr("report_hide")?.is_truthy()? && get(data, "view")?.eq("Report")? {
            get(data, "fields")?.call_method1("remove", (&field,))?;
            continue;
        }
        let high = meta.call_method0("get_high_permlevel_fields")?;
        let df_fieldname = df.getattr("fieldname")?;
        let mut is_high = false;
        for h in high.try_iter()? {
            if h?.getattr("fieldname")?.eq(&df_fieldname)? {
                is_high = true;
                break;
            }
        }
        if is_high {
            let access = meta.call_method(
                "get_permlevel_access",
                (),
                Some(&kw(py, &[("parenttype", get(data, "doctype")?)])?),
            )?;
            if !access.contains(df.call_method1("get", ("permlevel",))?)? {
                get(data, "fields")?.call_method1("remove", (&field,))?;
            }
        }
    }
    Ok(())
}

/// `validate_filters(data, filters)` (frappe:frappe/desk/reportview.py:188-215).
fn validate_filters(
    py: Python<'_>,
    data: &Bound<'_, PyAny>,
    filters: &Bound<'_, PyAny>,
) -> PyResult<()> {
    if filters.is_instance_of::<PyList>() {
        for condition in filters.try_iter()? {
            let condition = condition?;
            if condition.len()? == 3 {
                let fieldname = condition.get_item(0)?;
                if is_standard(py, &fieldname)? {
                    continue;
                }
                let (_, df) = get_meta_and_docfield(py, &fieldname, data)?;
                if !df.is_truthy()? {
                    return Err(raise_invalid_field(py, &condition.get_item(0)?));
                }
            } else {
                let fieldname = condition.get_item(1)?;
                if is_standard(py, &fieldname)? {
                    continue;
                }
                let meta = frappe(py)?
                    .getattr("get_meta")?
                    .call1((condition.get_item(0)?,))?;
                if !meta.call_method1("get_field", (&fieldname,))?.is_truthy()? {
                    return Err(raise_invalid_field(py, &fieldname));
                }
            }
        }
    } else {
        for fieldname in filters.try_iter()? {
            let fieldname = fieldname?;
            if is_standard(py, &fieldname)? {
                continue;
            }
            let (_, df) = get_meta_and_docfield(py, &fieldname, data)?;
            if !df.is_truthy()? {
                return Err(raise_invalid_field(py, &fieldname));
            }
        }
    }
    Ok(())
}

/// `validate_args(data)` (frappe:frappe/desk/reportview.py:136-148).
pub(crate) fn validate_args<'py>(py: Python<'py>, data: &Bound<'py, PyAny>) -> R<'py> {
    parse_json(py, data)?;
    setup_group_by(py, data)?;
    validate_fields(py, data)?;
    let filters = get(data, "filters")?;
    if filters.is_truthy()? {
        validate_filters(py, data, &filters)?;
    }
    let or_filters = get(data, "or_filters")?;
    if or_filters.is_truthy()? {
        validate_filters(py, data, &or_filters)?;
    }
    data.set_item("strict", none(py))?;
    Ok(data.clone())
}

#[pyfunction]
fn reportview_validate_args<'py>(py: Python<'py>, data: Bound<'py, PyAny>) -> R<'py> {
    validate_args(py, &data)
}

/// `get_form_params()` (frappe:frappe/desk/reportview.py:128-133).
#[pyfunction]
pub(crate) fn reportview_get_form_params(py: Python<'_>) -> R<'_> {
    let f = frappe(py)?;
    let data = f
        .getattr("_dict")?
        .call1((f.getattr("local")?.getattr("form_dict")?,))?;
    reportview_clean_params(data.clone())?;
    validate_args(py, &data)?;
    Ok(data)
}

/// `clean_params(data)` (frappe:frappe/desk/reportview.py:315-318).
#[pyfunction]
fn reportview_clean_params(data: Bound<'_, PyAny>) -> PyResult<()> {
    for param in DISALLOWED_PARAMS {
        if data.contains(param)? {
            data.del_item(param)?;
        }
    }
    Ok(())
}

/// `parse_json(data)` (frappe:frappe/desk/reportview.py:321-344).
#[pyfunction]
fn reportview_parse_json(py: Python<'_>, data: Bound<'_, PyAny>) -> PyResult<()> {
    parse_json(py, &data)
}

/// `add_user_info(user, user_info)` (frappe:frappe/utils/__init__.py:1213-1237).
#[pyfunction]
pub(crate) fn utils_add_user_info<'py>(
    py: Python<'py>,
    user: Bound<'py, PyAny>,
    user_info: Bound<'py, PyAny>,
) -> PyResult<()> {
    if !user.is_truthy()? {
        return Ok(());
    }
    let users = if is_str(&user) {
        PyList::new(py, [user])?.into_any()
    } else {
        user
    };
    let missing = PyList::empty(py);
    for u in users.try_iter()? {
        let u = u?;
        if !user_info.contains(&u)? {
            missing.append(u)?;
        }
    }
    if missing.is_empty() {
        return Ok(());
    }
    let f = frappe(py)?;
    let filters = PyDict::new(py);
    filters.set_item("name", PyTuple::new(py, [s(py, "in"), missing.into_any()])?)?;
    let rows = f.getattr("get_all")?.call1((
        "User",
        filters,
        PyList::new(
            py,
            ["full_name", "user_image", "name", "email", "time_zone"],
        )?,
    ))?;
    for info in rows.try_iter()? {
        let info = info?;
        let name = info.getattr("name")?;
        let slot = user_info.call_method1("setdefault", (&name, f.getattr("_dict")?.call0()?))?;
        let full_name = info.getattr("full_name")?;
        let up = kw(
            py,
            &[
                (
                    "fullname",
                    if full_name.is_truthy()? {
                        full_name
                    } else {
                        name.clone()
                    },
                ),
                ("image", info.getattr("user_image")?),
                ("name", name),
                ("email", info.getattr("email")?),
                ("time_zone", info.getattr("time_zone")?),
            ],
        )?;
        slot.call_method("update", (), Some(&up))?;
    }
    Ok(())
}

/// `compress(data, args=None)` (frappe:frappe/desk/reportview.py:368-392).
#[pyfunction]
#[pyo3(signature = (data, args=None))]
fn reportview_compress<'py>(
    py: Python<'py>,
    data: Bound<'py, PyAny>,
    args: Option<Bound<'py, PyAny>>,
) -> R<'py> {
    let user_info = PyDict::new(py);
    if !data.is_truthy()? {
        return Ok(data);
    }
    let args = match args {
        Some(a) if !a.is_none() => a,
        _ => PyDict::new(py).into_any(),
    };
    let values = PyList::empty(py);
    let keys = PyList::new(
        py,
        data.get_item(0)?
            .try_iter()?
            .collect::<PyResult<Vec<_>>>()?,
    )?;
    for row in data.try_iter()? {
        let row = row?;
        let mut vals = Vec::with_capacity(keys.len());
        for key in keys.iter() {
            vals.push(row.call_method1("get", (key,))?);
        }
        values.append(PyList::new(py, vals)?)?;
        if row.call_method1("get", ("_assign", ""))?.is_truthy()? {
            for user in json_loads(py, &row.getattr("_assign")?)?.try_iter()? {
                utils_add_user_info(py, user?, user_info.clone().into_any())?;
            }
        }
    }
    let mut values = values.into_any();
    if get(&args, "add_total_row")?.is_truthy()? {
        let meta = frappe(py)?
            .getattr("get_meta")?
            .call1((args.getattr("doctype")?,))?;
        values = py
            .module("frappe.desk.query_report")?
            .getattr("add_total_row")?
            .call1((values, &keys, meta))?;
    }
    let out = PyDict::new(py);
    out.set_item("keys", keys)?;
    out.set_item("values", values)?;
    out.set_item("user_info", user_info)?;
    Ok(out.into_any())
}

/// `is_virtual_doctype(doctype)` (frappe:frappe/model/utils/__init__.py:141-149).
pub(crate) fn is_virtual_doctype(py: Python<'_>, doctype: &Bound<'_, PyAny>) -> PyResult<bool> {
    let f = frappe(py)?;
    let flags = f.getattr("flags")?;
    if flags.getattr("in_install")?.is_truthy()? || flags.getattr("in_migrate")?.is_truthy()? {
        return Err(not_built(
            "is_virtual_doctype during install or migrate (frappe:frappe/model/utils/__init__.py:142-147)",
        ));
    }
    let meta = f.getattr("get_meta")?.call1((doctype,))?;
    match meta.getattr_opt("is_virtual")? {
        Some(v) => v.is_truthy(),
        None => Ok(false),
    }
}

/// `get()` (frappe:frappe/desk/reportview.py:30-46), the list view's route, under `read_only`.
#[pyfunction]
fn reportview_get(py: Python<'_>) -> R<'_> {
    let args = reportview_get_form_params(py)?;
    let sbool = frappe(py)?.getattr("sbool")?;
    let with_link_titles = sbool
        .call1((args.call_method1("pop", ("with_link_titles", false))?,))?
        .is_truthy()?;
    let doctype = get(&args, "doctype")?;
    if is_virtual_doctype(py, &doctype)? {
        return Err(not_built(
            "reportview.get on a virtual DocType (controller.get_list, frappe:frappe/desk/reportview.py:37-39)",
        ));
    }
    let kwargs = args.clone().cast_into::<PyDict>()?;
    let doctype = kwargs.as_any().get_item("doctype")?;
    let rest = kwargs.copy()?;
    rest.del_item("doctype")?;
    let rows = reportview_execute(py, doctype, PyTuple::empty(py), Some(rest))?;
    let data = reportview_compress(py, rows, Some(args))?;
    if with_link_titles {
        return Err(not_built(
            "reportview.get with_link_titles (send_compressed_link_titles, frappe:frappe/desk/reportview.py:43-60)",
        ));
    }
    Ok(data)
}

// ---- frappe.desk.calendar (frappe:frappe/desk/calendar.py) ---------------------------------

/// `get_event_conditions(doctype, filters=None)` (calendar.py:24-31).
#[pyfunction]
#[pyo3(signature = (doctype, filters=None))]
fn calendar_get_event_conditions<'py>(
    py: Python<'py>,
    doctype: Bound<'py, PyAny>,
    filters: Option<Bound<'py, PyAny>>,
) -> R<'py> {
    let f = frappe(py)?;
    if !f
        .getattr("has_permission")?
        .call1((&doctype,))?
        .is_truthy()?
    {
        return Err(throw_obj(
            py,
            &tr(py, "Not Permitted")?,
            Some("PermissionError"),
            None,
        ));
    }
    get_filters_cond(
        py,
        &doctype,
        filters.unwrap_or_else(|| none(py)),
        &PyList::empty(py).into_any(),
        &none(py),
        true,
    )
}

/// `get_events(doctype, start, end, field_map, filters=None, fields=None, order_by=None)`
/// (calendar.py:34-77).
#[pyfunction]
#[pyo3(signature = (doctype, start, end, field_map, filters=None, fields=None, order_by=None))]
#[allow(clippy::too_many_arguments)]
fn calendar_get_events<'py>(
    py: Python<'py>,
    doctype: Bound<'py, PyAny>,
    start: Bound<'py, PyAny>,
    end: Bound<'py, PyAny>,
    field_map: Bound<'py, PyAny>,
    filters: Option<Bound<'py, PyAny>>,
    fields: Option<Bound<'py, PyAny>>,
    order_by: Option<Bound<'py, PyAny>>,
) -> R<'py> {
    let f = frappe(py)?;
    let utils = py.module("frappe.utils")?;
    let start = utils.getattr("getdate")?.call1((start,))?;
    let end = utils.getattr("get_datetime")?.call1((end,))?;
    let field_map = f.getattr("_dict")?.call1((json_loads(py, &field_map)?,))?;
    let fields = f
        .getattr("parse_json")?
        .call1((fields.unwrap_or_else(|| none(py)),))?;
    let doc_meta = f.getattr("get_meta")?.call1((&doctype,))?;
    for d in doc_meta.getattr("fields")?.try_iter()? {
        let d = d?;
        if d.getattr("fieldtype")?.eq("Color")? {
            let up = PyDict::new(py);
            up.set_item("color", d.getattr("fieldname")?)?;
            field_map.call_method1("update", (up,))?;
        }
    }
    let filters = match filters {
        Some(fl) if fl.is_truthy()? => json_loads(py, &fl)?,
        _ => PyList::empty(py).into_any(),
    };
    let fields = if fields.is_truthy()? {
        fields
    } else {
        PyList::new(
            py,
            [
                get(&field_map, "start")?,
                get(&field_map, "end")?,
                get(&field_map, "title")?,
                s(py, "name"),
            ],
        )?
        .into_any()
    };
    let color = get(&field_map, "color")?;
    if color.is_truthy()? {
        fields.call_method1("append", (color,))?;
    }
    let valid_columns = doc_meta.call_method0("get_valid_columns")?;
    for key in ["start", "end"] {
        let v = get(&field_map, key)?;
        if !valid_columns.contains(&v)? {
            let msg = tr_fmt(py, "{0} is not a valid field of {1}", (v, &doctype))?;
            return Err(throw_obj(py, &msg, None, None));
        }
    }
    let dt = f.getattr("qb")?.call_method1("DocType", (&doctype,))?;
    let ifnull = py
        .module("frappe.query_builder.functions")?
        .getattr("IfNull")?;
    let (fs, fe) = (get(&field_map, "start")?, get(&field_map, "end")?);
    let start_field = ifnull.call1((dt.get_item(&fs)?, dt.get_item(&fe)?))?;
    let end_field = ifnull.call1((dt.get_item(&fe)?, dt.get_item(&fs)?))?;
    let extra = PyList::new(
        py,
        [
            PyList::new(py, [start_field, s(py, "<="), end])?,
            PyList::new(py, [end_field, s(py, ">="), start])?,
        ],
    )?;
    let filters = py
        .module("operator")?
        .call_method1("iadd", (filters, extra))?;
    let truthy = PyList::empty(py);
    for field in fields.try_iter()? {
        let field = field?;
        if field.is_truthy()? {
            truthy.append(field)?;
        }
    }
    let fields = list_of_set(py, truthy.as_any())?;
    f.getattr("get_list")?.call(
        (doctype,),
        Some(&kw(
            py,
            &[
                ("fields", fields.into_any()),
                ("filters", filters),
                ("order_by", order_by.unwrap_or_else(|| none(py))),
            ],
        )?),
    )
}

// ---- dashboard_chart.get_result and get_dates_from_timegrain --------------------------------

/// `get_dates_from_timegrain(from_date, to_date, timegrain="Daily")`
/// (frappe:frappe/utils/dateutils.py:95-119). "Yearly" steps one month, as stock (:108-109).
#[pyfunction]
#[pyo3(signature = (from_date, to_date, timegrain=None))]
pub(crate) fn dateutils_get_dates_from_timegrain<'py>(
    py: Python<'py>,
    from_date: Bound<'py, PyAny>,
    to_date: Bound<'py, PyAny>,
    timegrain: Option<Bound<'py, PyAny>>,
) -> PyResult<Bound<'py, PyList>> {
    let timegrain = timegrain.unwrap_or_else(|| s(py, "Daily"));
    let data = py.module("frappe.utils.data")?;
    let getdate = data.getattr("getdate")?;
    let add_to_date = data.getattr("add_to_date")?;
    let period_ending = py
        .module("frappe.utils.dateutils")?
        .getattr("get_period_ending")?;
    let from_date = getdate.call1((from_date,))?;
    let to_date = getdate.call1((to_date,))?;
    let (mut days, mut months) = (0i64, 0i64);
    let tg = |name: &str| -> PyResult<bool> { s(py, name).eq(&timegrain) };
    if tg("Daily")? {
        days = 1;
    } else if tg("Weekly")? {
        days = 7;
    } else if tg("Monthly")? {
        months = 1;
    } else if tg("Quarterly")? {
        months = 3;
    } else if tg("Yearly")? {
        months = 1;
    }
    let dates = PyList::new(py, [period_ending.call1((&from_date, &timegrain))?])?;
    let weekly = tg("Weekly")?;
    loop {
        let last = dates.get_item(dates.len() - 1)?;
        if !getdate.call1((&last,))?.lt(getdate.call1((&to_date,))?)? {
            break;
        }
        let step = add_to_date.call(
            (last,),
            Some(&kw(
                py,
                &[
                    ("years", int(py, 0)),
                    ("months", months.into_pyobject(py)?.into_any()),
                    ("days", days.into_pyobject(py)?.into_any()),
                ],
            )?),
        )?;
        let date = if weekly {
            // get_last_day_of_week (frappe:frappe/utils/data.py:566-573)
            let first = data.getattr("get_first_day_of_week")?.call1((step,))?;
            let delta = py
                .module("datetime")?
                .getattr("timedelta")?
                .call((), Some(&kw(py, &[("days", int(py, 6))])?))?;
            first.add(delta)?
        } else {
            period_ending.call1((step, &timegrain))?
        };
        dates.append(date)?;
    }
    Ok(dates)
}

/// `get_result(data, timegrain, from_date, to_date, chart_type)`
/// (frappe:frappe/desk/doctype/dashboard_chart/dashboard_chart.py:306-322).
#[pyfunction]
fn dashboard_chart_get_result<'py>(
    py: Python<'py>,
    data: Bound<'py, PyAny>,
    timegrain: Bound<'py, PyAny>,
    from_date: Bound<'py, PyAny>,
    to_date: Bound<'py, PyAny>,
    chart_type: Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyList>> {
    let dates = dateutils_get_dates_from_timegrain(py, from_date, to_date, Some(timegrain))?;
    let result = PyList::empty(py);
    for date in dates.iter() {
        result.append(PyList::new(py, [date, int(py, 0)])?)?;
    }
    if !data.is_truthy()? {
        return Ok(result);
    }
    let utils = py.module("frappe.utils.data")?;
    let getdate = utils.getattr("getdate")?;
    let flt = utils.getattr("flt")?;
    let n = data.len()?;
    let mut index = 0usize;
    for d in result.iter() {
        let mut count = int(py, 0);
        while index < n
            && getdate
                .call1((data.get_item(index)?.get_item(0)?,))?
                .le(d.get_item(0)?)?
        {
            let row = data.get_item(index)?;
            d.set_item(1, d.get_item(1)?.add(flt.call1((row.get_item(1)?,))?)?)?;
            count = count.add(flt.call1((row.get_item(2)?,))?)?;
            index += 1;
        }
        if chart_type.eq("Average")? && count.ne(0)? {
            d.set_item(1, d.get_item(1)?.div(&count)?)?;
        }
        if chart_type.eq("Count")? {
            d.set_item(1, &count)?;
        }
    }
    Ok(result)
}

pub(crate) fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_function(wrap_pyfunction!(db_query_get_order_by, module)?)?;
    module.add_function(wrap_pyfunction!(treeview_make_tree_args, module)?)?;
    module.add_function(wrap_pyfunction!(reportview_get_filters_cond, module)?)?;
    module.add_function(wrap_pyfunction!(reportview_execute, module)?)?;
    module.add_function(wrap_pyfunction!(reportview_delete_bulk, module)?)?;
    module.add_function(wrap_pyfunction!(reportview_delete_items, module)?)?;
    module.add_function(wrap_pyfunction!(reportview_extract_fieldnames, module)?)?;
    module.add_function(wrap_pyfunction!(reportview_validate_args, module)?)?;
    module.add_function(wrap_pyfunction!(reportview_get_form_params, module)?)?;
    module.add_function(wrap_pyfunction!(reportview_clean_params, module)?)?;
    module.add_function(wrap_pyfunction!(reportview_parse_json, module)?)?;
    module.add_function(wrap_pyfunction!(reportview_compress, module)?)?;
    module.add_function(wrap_pyfunction!(reportview_get, module)?)?;
    module.add_function(wrap_pyfunction!(utils_add_user_info, module)?)?;
    module.add_function(wrap_pyfunction!(calendar_get_event_conditions, module)?)?;
    module.add_function(wrap_pyfunction!(calendar_get_events, module)?)?;
    module.add_function(wrap_pyfunction!(
        dateutils_get_dates_from_timegrain,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(dashboard_chart_get_result, module)?)?;
    Ok(())
}
