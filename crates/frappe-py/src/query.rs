//! The read helpers M5 needs: `frappe.db.exists`, `frappe.db.get_value`, `frappe.get_all`
//! (frappe:frappe/database/database.py:465-620, frappe:frappe/__init__.py `get_all`). Only plain
//! equality and the common operators are built; anything else fails visibly.

use crate::doc::none;
use crate::quote_identifier;
use crate::site::Ctx;
use pyo3::exceptions::PyNotImplementedError;
use pyo3::prelude::*;
use pyo3::types::{PyDict, PyInt, PyList, PyString, PyTuple};

/// `where` text and parameters from stock's filter forms: a name, a dict, or a list of
/// `[field, op, value]` / `[doctype, field, op, value]`.
pub(crate) fn conditions<'py>(
    ctx: &Ctx<'py>,
    filters: Option<&Bound<'py, PyAny>>,
) -> PyResult<(String, Vec<Bound<'py, PyAny>>)> {
    let mut parts = Vec::new();
    let mut params = Vec::new();
    let Some(filters) = filters.filter(|f| !f.is_none()) else {
        return Ok((String::new(), params));
    };
    if filters.is_instance_of::<PyString>() || filters.is_instance_of::<PyInt>() {
        parts.push("`name`=%s".to_string());
        params.push(filters.clone());
    } else if let Ok(dict) = filters.cast::<PyDict>() {
        for (k, v) in dict.iter() {
            let field: String = k.extract()?;
            condition(ctx, &field, &v, &mut parts, &mut params)?;
        }
    } else if filters.is_instance_of::<PyList>() || filters.is_instance_of::<PyTuple>() {
        for f in filters.try_iter()? {
            let f = f?;
            let items: Vec<Bound<'py, PyAny>> = f.try_iter()?.collect::<PyResult<_>>()?;
            let (field, op, value) = match items.len() {
                3 => (&items[0], &items[1], &items[2]),
                4 => (&items[1], &items[2], &items[3]),
                _ => {
                    return Err(PyNotImplementedError::new_err(
                        "filters of this form are not built in RFrappe yet",
                    ))
                }
            };
            let field: String = field.extract()?;
            let pair = PyTuple::new(ctx.py, [op.clone(), value.clone()])?;
            condition(ctx, &field, pair.as_any(), &mut parts, &mut params)?;
        }
    } else {
        return Err(PyNotImplementedError::new_err(
            "filters of this type are not built in RFrappe yet",
        ));
    }
    let text = if parts.is_empty() {
        String::new()
    } else {
        format!(" where {}", parts.join(" and "))
    };
    Ok((text, params))
}

fn condition<'py>(
    ctx: &Ctx<'py>,
    field: &str,
    value: &Bound<'py, PyAny>,
    parts: &mut Vec<String>,
    params: &mut Vec<Bound<'py, PyAny>>,
) -> PyResult<()> {
    let column = quote_identifier(field)?;
    let (op, value) = if value.is_instance_of::<PyList>() || value.is_instance_of::<PyTuple>() {
        let op: String = value.get_item(0)?.extract()?;
        (op.to_lowercase(), value.get_item(1)?)
    } else {
        ("=".to_string(), value.clone())
    };
    match op.as_str() {
        "=" | "!=" | ">" | "<" | ">=" | "<=" | "like" | "not like" => {
            if value.is_none() && op == "=" {
                parts.push(format!("{column} is null"));
            } else {
                parts.push(format!("{column} {op} %s"));
                params.push(value);
            }
        }
        "in" | "not in" => {
            let items: Vec<Bound<'py, PyAny>> = value.try_iter()?.collect::<PyResult<_>>()?;
            if items.is_empty() {
                parts.push(if op == "in" {
                    "1=0".into()
                } else {
                    "1=1".into()
                });
            } else {
                parts.push(format!(
                    "{column} {op} ({})",
                    vec!["%s"; items.len()].join(", ")
                ));
                params.extend(items);
            }
        }
        "is" => {
            let v: String = value.extract()?;
            parts.push(match v.as_str() {
                "set" => format!("ifnull({column}, '')!=''"),
                "not set" => format!("ifnull({column}, '')=''"),
                _ => return Err(PyNotImplementedError::new_err(format!("filter 'is' {v:?}"))),
            });
        }
        other => {
            let _ = ctx;
            return Err(PyNotImplementedError::new_err(format!(
                "filter operator {other:?} is not built in RFrappe yet"
            )));
        }
    }
    Ok(())
}

fn columns(fields: Option<&Bound<'_, PyAny>>) -> PyResult<(String, Vec<String>, bool)> {
    let Some(fields) = fields.filter(|f| !f.is_none()) else {
        return Ok(("`name`".into(), vec!["name".into()], true));
    };
    let names: Vec<String> = if fields.is_instance_of::<PyString>() {
        vec![fields.extract()?]
    } else {
        fields
            .try_iter()?
            .map(|f| f?.extract())
            .collect::<PyResult<_>>()?
    };
    let single = fields.is_instance_of::<PyString>() && names[0] != "*";
    if names.iter().any(|n| n == "*") {
        return Ok(("*".into(), names, single));
    }
    let sql = names
        .iter()
        .map(|n| quote_identifier(n))
        .collect::<PyResult<Vec<_>>>()?
        .join(", ");
    Ok((sql, names, single))
}

fn select<'py>(
    ctx: &Ctx<'py>,
    doctype: &str,
    filters: Option<&Bound<'py, PyAny>>,
    fields: &str,
    order_by: Option<&str>,
    limit: Option<i64>,
    for_update: bool,
) -> PyResult<Vec<Bound<'py, PyDict>>> {
    if ctx.target_flags(doctype)?.is_some_and(|f| f.1) {
        return Err(ctx.not_built("reading Single DocTypes through get_value/get_all", doctype));
    }
    let (wh, params) = conditions(ctx, filters)?;
    let mut sql = format!(
        "select {fields} from {}{wh}",
        quote_identifier(&format!("tab{doctype}"))?
    );
    if let Some(o) = order_by.filter(|o| !o.is_empty()) {
        sql.push_str(&format!(" order by {o}"));
    }
    if let Some(l) = limit {
        sql.push_str(&format!(" limit {l}"));
    }
    if for_update {
        sql.push_str(" for update");
    }
    ctx.sql_dicts(&sql, params)
}

fn default_order(filters: Option<&Bound<'_, PyAny>>) -> Option<&'static str> {
    match filters {
        Some(f) if f.is_instance_of::<PyString>() || f.is_instance_of::<PyInt>() => None,
        _ => Some("`creation` desc"),
    }
}

/// `Database.get_value` for a plain table.
pub(crate) fn get_value<'py>(
    ctx: &Ctx<'py>,
    doctype: &str,
    filters: Option<&Bound<'py, PyAny>>,
    fieldname: Option<&Bound<'py, PyAny>>,
    as_dict: bool,
    for_update: bool,
    order_by: Option<&str>,
) -> PyResult<Bound<'py, PyAny>> {
    let py = ctx.py;
    let (sql_fields, names, single) = columns(fieldname)?;
    let order = order_by.or_else(|| default_order(filters));
    let rows = select(
        ctx,
        doctype,
        filters,
        &sql_fields,
        order,
        Some(1),
        for_update,
    )?;
    let Some(row) = rows.into_iter().next() else {
        return Ok(none(py));
    };
    if as_dict {
        let out = ctx.frappe.getattr("_dict")?.call0()?;
        for (k, v) in row.iter() {
            out.set_item(k, v)?;
        }
        return Ok(out);
    }
    let values: Vec<Bound<'py, PyAny>> = if sql_fields == "*" {
        row.values().iter().collect()
    } else {
        names
            .iter()
            .map(|n| row.get_item(n).map(|v| v.unwrap_or_else(|| none(py))))
            .collect::<PyResult<_>>()?
    };
    if single {
        return Ok(values.into_iter().next().unwrap_or_else(|| none(py)));
    }
    Ok(PyTuple::new(py, values)?.into_any())
}

/// `frappe.get_all(doctype, filters=, fields=, pluck=, order_by=, limit=)`.
#[pyfunction]
#[pyo3(signature = (doctype, filters=None, fields=None, pluck=None, order_by=None, limit=None, limit_page_length=None))]
#[allow(clippy::too_many_arguments)]
fn get_all<'py>(
    py: Python<'py>,
    doctype: &str,
    filters: Option<Bound<'py, PyAny>>,
    fields: Option<Bound<'py, PyAny>>,
    pluck: Option<String>,
    order_by: Option<String>,
    limit: Option<i64>,
    limit_page_length: Option<i64>,
) -> PyResult<Bound<'py, PyAny>> {
    let ctx = Ctx::new(py)?;
    let order = match &order_by {
        Some(o) => Some(o.clone()),
        None => {
            let meta = ctx.meta(doctype)?;
            let field = meta
                .meta
                .row
                .get("sort_field")
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
                .unwrap_or("creation")
                .to_string();
            let dir = meta
                .meta
                .row
                .get("sort_order")
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
                .unwrap_or("DESC")
                .to_string();
            Some(format!("`tab{doctype}`.`{field}` {dir}"))
        }
    };
    let fields_value = match &pluck {
        Some(p) => Some(PyString::new(py, p).into_any()),
        None => fields,
    };
    let (sql_fields, _, _) = columns(fields_value.as_ref())?;
    let rows = select(
        &ctx,
        doctype,
        filters.as_ref(),
        &sql_fields,
        order.as_deref(),
        limit.or(limit_page_length),
        false,
    )?;
    let out = PyList::empty(py);
    for row in rows {
        match &pluck {
            Some(p) => out.append(row.get_item(p)?.unwrap_or_else(|| none(py)))?,
            None => {
                let d = ctx.frappe.getattr("_dict")?.call0()?;
                for (k, v) in row.iter() {
                    d.set_item(k, v)?;
                }
                out.append(d)?;
            }
        }
    }
    Ok(out.into_any())
}

pub fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_function(wrap_pyfunction!(get_all, module)?)?;
    Ok(())
}
