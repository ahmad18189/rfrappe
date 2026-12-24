//! BOT-03 batch 1b: `frappe.utils.global_search.search` (frappe:frappe/utils/global_search.py:
//! 509-573) and `get_doctypes_for_global_search` (frappe:frappe/desk/doctype/
//! global_search_settings/global_search_settings.py:48-53). Filling the table is stock's scheduled
//! job; what a save queues for it is `doc::update_global_search`.

use crate::desk_assign::{mattr, o};
use crate::qb::RunQuery;
use crate::utils::{frappe, kw, R};
use pyo3::basic::CompareOp;
use pyo3::exceptions::{PyException, PyNotImplementedError};
use pyo3::prelude::*;
use pyo3::types::{PyList, PyString};

const SETTINGS: &str = "frappe.desk.doctype.global_search_settings.global_search_settings";

/// `get_doctypes_for_global_search`: the shared `global_search` hash (decision 0005), else the
/// settings' rows in their order.
#[pyfunction]
fn global_search_get_doctypes(py: Python<'_>) -> R<'_> {
    if let Some(kept) = crate::cache::hget(py, "global_search", "search_priorities")? {
        if !kept.is_none() {
            return Ok(kept);
        }
    }
    let rows = frappe(py)?.getattr("get_all")?.call(
        ("Global Search DocType",),
        Some(&kw(
            py,
            &[
                ("fields", PyList::new(py, ["document_type"])?.into_any()),
                ("order_by", o(py, "idx ASC")?),
            ],
        )?),
    )?;
    let names = PyList::empty(py);
    for row in rows.try_iter()? {
        names.append(row?.getattr("document_type")?)?;
    }
    crate::cache::hset(py, "global_search", "search_priorities", names.as_any())?;
    Ok(names.into_any())
}

/// `search` (:509-573): the rows the user may read, by the order of the allowed DocTypes' set.
#[pyfunction]
fn global_search_search<'py>(
    py: Python<'py>,
    text: Bound<'py, PyAny>,
    start: Bound<'py, PyAny>,
    limit: Bound<'py, PyAny>,
    doctype: Bound<'py, PyAny>,
) -> R<'py> {
    let f = frappe(py)?;
    let set = mattr(py, "builtins", "set")?;
    let listed = set.call1((mattr(py, SETTINGS, "get_doctypes_for_global_search")?.call0()?,))?;
    let readable = f
        .getattr("get_user")?
        .call0()?
        .call_method0("get_can_read")?;
    let allowed = listed.bitand(set.call1((readable,))?)?;
    let out = PyList::empty(py);
    if !allowed.is_truthy()? || (doctype.is_truthy()? && !allowed.contains(&doctype)?) {
        return Ok(out.into_any());
    }

    let qb = f.getattr("qb")?;
    let matcher = mattr(py, "frappe.query_builder.functions", "Match")?;
    let mut found: Vec<Bound<'py, PyAny>> = Vec::new();
    for word in set
        .call1((text.call_method1("split", ("&",))?,))?
        .try_iter()?
    {
        let word = word?.call_method0("strip")?;
        if !word.is_truthy()? {
            continue;
        }
        let table = qb.call_method1("Table", ("__global_search",))?;
        let column = |name: &str| table.getattr(name);
        let rank = matcher
            .call1((column("content")?,))?
            .call_method1("Against", (word,))?;
        let mut query = qb
            .call_method1("from_", (&table,))?
            .call_method1(
                "select",
                (
                    column("doctype")?,
                    column("name")?,
                    column("content")?,
                    rank.call_method1("as_", ("rank",))?,
                ),
            )?
            .call_method1("where", (rank,))?
            .call_method(
                "orderby",
                ("rank",),
                Some(&kw(py, &[("order", qb.getattr("desc")?)])?),
            )?
            .call_method1("limit", (&limit,))?;
        let own = if doctype.is_truthy()? {
            column("doctype")?.rich_compare(&doctype, CompareOp::Eq)?
        } else {
            column("doctype")?.call_method1("isin", (&allowed,))?
        };
        query = query.call_method1("where", (own,))?;
        if mattr(py, "frappe.utils.global_search", "cint")?
            .call1((&start,))?
            .gt(0)?
        {
            query = query.call_method1("offset", (&start,))?;
        }
        let rows = query.run_query_with(Some(&kw(py, &[("as_dict", o(py, true)?)])?))?;
        for row in rows.try_iter()? {
            found.push(row?);
        }
    }

    for doctype in allowed.try_iter()? {
        let doctype = doctype?;
        for row in &found {
            if !row.getattr("doctype")?.eq(&doctype)? || !row.getattr("rank")?.gt(0.0)? {
                continue;
            }
            match readable_row(row) {
                Ok(true) => out.append(row)?,
                Ok(false) => {}
                // Stock drops a row that fails to load. What RFrappe has not built is not one.
                Err(e) if e.is_instance_of::<PyNotImplementedError>(py) => return Err(e),
                Err(e) if e.is_instance_of::<PyException>(py) => {
                    f.call_method0("clear_messages")?;
                }
                Err(e) => return Err(e),
            }
        }
    }
    Ok(out.into_any())
}

/// The row's document with its title and image, when the user may read it (:561-569).
fn readable_row(row: &Bound<'_, PyAny>) -> PyResult<bool> {
    let py = row.py();
    let f = frappe(py)?;
    let doctype = row.getattr("doctype")?;
    let meta = f.getattr("get_meta")?.call1((&doctype,))?;
    let doc = f
        .getattr("get_lazy_doc")?
        .call1((&doctype, row.getattr("name")?))?;
    for (field, key) in [("image_field", "image"), ("title_field", "title")] {
        let field = meta.getattr(field)?;
        if field.is_truthy()? {
            row.setattr(PyString::new(py, key), doc.call_method1("get", (field,))?)?;
        }
    }
    f.getattr("has_permission")?
        .call((doctype,), Some(&kw(py, &[("doc", doc)])?))?
        .is_truthy()
}

pub(crate) fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(global_search_get_doctypes, m)?)?;
    m.add_function(wrap_pyfunction!(global_search_search, m)?)?;
    Ok(())
}
