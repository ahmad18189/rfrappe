//! BOT-03 batch 4b: the link lookups of `frappe.model.rename_doc` and `frappe.model.delete_doc`
//! (`get_link_fields`, `get_linked_docs`, `get_dynamic_linked_docs` and the two checks delete
//! and cancel run). Rust owns them (ARC-01); every statement goes through `frappe.db` or
//! `frappe.qb` with stock's composition, so PyPika renders stock's text (decision 0006).
//!
//! The helpers at the top build `frappe.qb` expressions with Python's own operators
//! (`==`, `!=`, `&`, `|`), so a comparison stock makes between a PyPika term and a value has the
//! same result here, whatever its type.

use crate::doc::Doc;
use crate::imports::Modules;
use crate::qb::RunQuery;
use crate::site::Ctx;
use crate::utils::{frappe, kw, local};
use pyo3::basic::CompareOp;
use pyo3::prelude::*;
use pyo3::types::{PyBool, PyDict, PyList, PySet, PyTuple};

pub(crate) type R<'py> = PyResult<Bound<'py, PyAny>>;

/// `frappe.qb`.
pub(crate) fn qb(py: Python<'_>) -> R<'_> {
    frappe(py)?.getattr("qb")
}

/// `frappe.qb.DocType(name)` for a literal name.
pub(crate) fn qdts<'py>(py: Python<'py>, name: &str) -> R<'py> {
    qb(py)?.call_method1("DocType", (name,))
}

/// `a == b`, with Python's semantics (a PyPika term gives a criterion).
pub(crate) fn eq<'py>(a: &Bound<'py, PyAny>, b: impl IntoPyObject<'py>) -> R<'py> {
    a.rich_compare(b, CompareOp::Eq)
}

/// `a != b`.
pub(crate) fn ne<'py>(a: &Bound<'py, PyAny>, b: impl IntoPyObject<'py>) -> R<'py> {
    a.rich_compare(b, CompareOp::Ne)
}

/// `a & b`.
pub(crate) fn and<'py>(a: &Bound<'py, PyAny>, b: &Bound<'py, PyAny>) -> R<'py> {
    a.bitand(b)
}

/// `True` for keyword arguments.
pub(crate) fn t(py: Python<'_>) -> Bound<'_, PyAny> {
    PyBool::new(py, true).to_owned().into_any()
}

/// `query.run(as_dict=True)`.
pub(crate) fn run_dict<'py>(query: &Bound<'py, PyAny>) -> R<'py> {
    let py = query.py();
    query.run_query_with(Some(&kw(py, &[("as_dict", t(py))])?))
}

/// `frappe.db`.
pub(crate) fn db(py: Python<'_>) -> R<'_> {
    frappe(py)?.getattr("db")
}

/// `x == y` for two Python values, as a bool.
pub(crate) fn py_eq(a: &Bound<'_, PyAny>, b: &Bound<'_, PyAny>) -> PyResult<bool> {
    a.rich_compare(b, CompareOp::Eq)?.is_truthy()
}

/// `DocStatus(value)` (frappe:frappe/model/docstatus.py), so a bad value raises as in stock.
pub(crate) fn docstatus<'py>(value: &Bound<'py, PyAny>) -> R<'py> {
    value
        .py()
        .module("frappe.model.docstatus")?
        .getattr("DocStatus")?
        .call1((value,))
}

fn overflow(py: Python<'_>) -> PyErr {
    match py
        .module("frappe.model.delete_doc")
        .and_then(|m| m.getattr("LinkedDocumentsOverflow"))
        .and_then(|c| c.call0())
    {
        Ok(e) => PyErr::from_value(e),
        Err(e) => e,
    }
}

/// `limit` as stock reads it: `limit and len(x) >= limit`.
fn reached(limit: &Option<Bound<'_, PyAny>>, len: usize) -> PyResult<bool> {
    match limit {
        Some(l) if l.is_truthy()? => Ok(l
            .rich_compare(len, CompareOp::Le)
            .and_then(|v| v.is_truthy())?),
        _ => Ok(false),
    }
}

/// `get_link_fields(doctype)` (frappe:frappe/model/rename_doc.py:458-515) with
/// `skip_dropped_doctypes` (:518-526), cached in `frappe.flags.link_fields` as stock.
#[pyfunction]
pub(crate) fn get_link_fields<'py>(py: Python<'py>, doctype: Bound<'py, PyAny>) -> R<'py> {
    let flags = local(py)?.getattr("flags")?;
    if !flags.getattr("link_fields")?.is_truthy()? {
        flags.setattr("link_fields", PyDict::new(py))?;
    }
    let cached = flags.getattr("link_fields")?;
    if !cached.contains(&doctype)? {
        let dt = qdts(py, "DocType")?;
        let df = qdts(py, "DocField")?;
        let cf = qdts(py, "Custom Field")?;
        let ps = qdts(py, "Property Setter")?;
        let q = qb(py)?;
        let ifnull = py
            .module("frappe.query_builder.functions")?
            .getattr("IfNull")?;
        let a = |o: &Bound<'py, PyAny>, n: &str| o.getattr(n);
        let as_ = |o: Bound<'py, PyAny>, n: &str| o.call_method1("as_", (n,));

        let cond = and(
            &and(
                &and(
                    &eq(&a(&df, "options")?, &doctype)?,
                    &eq(&a(&df, "fieldtype")?, "Link")?,
                )?,
                &eq(&a(&dt, "is_virtual")?, 0)?,
            )?,
            &eq(&a(&df, "is_virtual")?, 0)?,
        )?;
        let standard = run_dict(
            &q.call_method1("from_", (&df,))?
                .call_method1("inner_join", (&dt,))?
                .call_method1("on", (eq(&a(&df, "parent")?, a(&dt, "name")?)?,))?
                .call_method1(
                    "select",
                    (
                        a(&df, "parent")?,
                        a(&df, "fieldname")?,
                        as_(a(&dt, "issingle")?, "issingle")?,
                    ),
                )?
                .call_method1("where", (cond,))?,
        )?;

        let cond = and(
            &and(
                &and(
                    &eq(&a(&cf, "options")?, &doctype)?,
                    &eq(&a(&cf, "fieldtype")?, "Link")?,
                )?,
                &eq(&a(&cf, "is_virtual")?, 0)?,
            )?,
            &eq(&ifnull.call1((a(&dt, "is_virtual")?, 0))?, 0)?,
        )?;
        let custom = run_dict(
            &q.call_method1("from_", (&cf,))?
                .call_method1("left_join", (&dt,))?
                .call_method1("on", (eq(&a(&cf, "dt")?, a(&dt, "name")?)?,))?
                .call_method1(
                    "select",
                    (
                        as_(a(&cf, "dt")?, "parent")?,
                        a(&cf, "fieldname")?,
                        as_(a(&dt, "issingle")?, "issingle")?,
                    ),
                )?
                .call_method1("where", (cond,))?,
        )?;

        let cond = and(
            &and(
                &and(
                    &eq(&a(&ps, "property")?, "options")?,
                    &eq(&a(&ps, "value")?, &doctype)?,
                )?,
                &a(&ps, "field_name")?.call_method0("notnull")?,
            )?,
            &eq(&ifnull.call1((a(&dt, "is_virtual")?, 0))?, 0)?,
        )?;
        let setters = run_dict(
            &q.call_method1("from_", (&ps,))?
                .call_method1("left_join", (&dt,))?
                .call_method1("on", (eq(&a(&ps, "doc_type")?, a(&dt, "name")?)?,))?
                .call_method1(
                    "select",
                    (
                        as_(a(&ps, "doc_type")?, "parent")?,
                        as_(a(&ps, "field_name")?, "fieldname")?,
                        as_(a(&dt, "issingle")?, "issingle")?,
                    ),
                )?
                .call_method1("where", (cond,))?,
        )?;

        let kept = PyList::empty(py);
        for field in custom.add(&setters)?.try_iter()? {
            let field = field?;
            let keep = !field.getattr("issingle")?.is_none()
                || db(py)?
                    .call_method(
                        "table_exists",
                        (field.getattr("parent")?,),
                        Some(&kw(
                            py,
                            &[("cached", PyBool::new(py, false).to_owned().into_any())],
                        )?),
                    )?
                    .is_truthy()?;
            if keep {
                kept.append(field)?;
            }
        }
        cached.set_item(&doctype, standard.add(kept)?)?;
    }
    cached.get_item(&doctype)
}

fn link_entry<'py>(
    py: Python<'py>,
    doc_name: &Bound<'py, PyAny>,
    reference_doctype: &Bound<'py, PyAny>,
    reference_docname: &Bound<'py, PyAny>,
    at_position: Option<&Bound<'py, PyAny>>,
) -> PyResult<Bound<'py, PyDict>> {
    let d = PyDict::new(py);
    d.set_item("doc", doc_name)?;
    d.set_item("reference_doctype", reference_doctype)?;
    d.set_item("reference_docname", reference_docname)?;
    if let Some(at) = at_position {
        d.set_item("at_position", at)?;
    }
    Ok(d)
}

/// `get_linked_docs(doc, method="Delete", limit=None)` (frappe:frappe/model/delete_doc.py:331-411).
#[pyfunction]
#[pyo3(signature = (doc, method="Delete", limit=None))]
pub(crate) fn get_linked_docs<'py>(
    py: Python<'py>,
    doc: Bound<'py, PyAny>,
    method: &str,
    limit: Option<Bound<'py, PyAny>>,
) -> R<'py> {
    let fr = frappe(py)?;
    let doctype = doc.getattr("doctype")?;
    let name = doc.getattr("name")?;
    let link_fields = get_link_fields(py, doctype.clone())?;
    let ignored = PySet::empty(py)?;
    if method == "Cancel" {
        let flags = doc.call_method1("get", ("ignore_linked_doctypes",))?;
        if flags.is_truthy()? {
            ignored.call_method1("update", (flags,))?;
        }
    }
    if method == "Delete" {
        ignored.call_method1(
            "update",
            (fr.getattr("get_hooks")?
                .call1(("ignore_links_on_delete",))?,),
        )?;
    }
    let linked = PyList::empty(py);
    let not_found = py
        .module("frappe.exceptions")?
        .getattr("DoesNotExistError")?;
    for lf in link_fields.try_iter()? {
        let lf = lf?;
        let link_dt = lf.get_item("parent")?;
        let link_field = lf.get_item("fieldname")?;
        let issingle = lf.get_item("issingle")?;
        if ignored.contains(&link_dt)? || (link_field.eq("amended_from")? && method == "Cancel") {
            continue;
        }
        let meta = match fr.getattr("get_meta")?.call1((&link_dt,)) {
            Ok(m) => m,
            Err(e) if e.is_instance(py, &not_found) => {
                fr.getattr("clear_last_message")?.call0()?;
                continue;
            }
            Err(e) => return Err(e),
        };
        if issingle.is_truthy()? {
            let value = db(py)?.call_method1("get_single_value", (&link_dt, &link_field))?;
            if py_eq(&value, &name)? {
                linked.append(link_entry(py, &name, &link_dt, &link_dt, None)?)?;
            }
            continue;
        }
        let fields = PyList::new(py, ["name", "docstatus"])?;
        if meta.getattr("istable")?.is_truthy()? {
            fields.append("parent")?;
            fields.append("parenttype")?;
        }
        if reached(&limit, linked.len())? {
            return Err(overflow(py));
        }
        let filters = PyDict::new(py);
        filters.set_item(&link_field, &name)?;
        let limit_obj = limit.clone().unwrap_or_else(|| py.None().into_bound(py));
        let rows = db(py)?.call_method(
            "get_values",
            (&link_dt, filters, fields),
            Some(&kw(
                py,
                &[
                    ("as_dict", t(py)),
                    ("order_by", py.None().into_bound(py)),
                    ("limit", limit_obj),
                ],
            )?),
        )?;
        if reached(&limit, rows.len()?)? {
            return Err(overflow(py));
        }
        for item in rows.try_iter()? {
            let item = item?;
            let item_parent = item.call_method1("get", ("parent",))?;
            let linked_parent = if item_parent.is_truthy()? {
                item.getattr("parenttype")?
            } else {
                link_dt.clone()
            };
            if ignored.contains(&linked_parent)? {
                continue;
            }
            if method != "Delete"
                && (method != "Cancel"
                    || !docstatus(&item.getattr("docstatus")?)?
                        .call_method0("is_submitted")?
                        .is_truthy()?)
            {
                continue;
            }
            let reference = if item_parent.is_truthy()? {
                item_parent.clone()
            } else {
                item.getattr("name")?
            };
            if py_eq(&link_dt, &doctype)? && py_eq(&reference, &name)? {
                continue;
            }
            linked.append(link_entry(py, &name, &linked_parent, &reference, None)?)?;
        }
    }
    Ok(linked.into_any())
}

/// `get_dynamic_linked_docs(doc, method="Delete", limit=None)` (delete_doc.py:424-513), over the
/// dynamic link map (frappe:frappe/model/dynamic_links.py:28-52).
#[pyfunction]
#[pyo3(signature = (doc, method="Delete", limit=None))]
pub(crate) fn get_dynamic_linked_docs<'py>(
    py: Python<'py>,
    doc: Bound<'py, PyAny>,
    method: &str,
    limit: Option<Bound<'py, PyAny>>,
) -> R<'py> {
    let fr = frappe(py)?;
    let doctype = doc.getattr("doctype")?;
    let name = doc.getattr("name")?;
    let linked = PyList::empty(py);
    let map = crate::model::get_dynamic_link_map(py, false)?;
    let entries = map.call_method1("get", (&doctype, PyList::empty(py)))?;
    let hooks = || fr.getattr("get_hooks")?.call1(("ignore_links_on_delete",));
    for df in entries.try_iter()? {
        let df = df?;
        if reached(&limit, linked.len())? {
            return Err(overflow(py));
        }
        let ignore_linked = {
            let v = doc.call_method1("get", ("ignore_linked_doctypes",))?;
            if v.is_truthy()? {
                v
            } else {
                PyList::empty(py).into_any()
            }
        };
        let parent = df.getattr("parent")?;
        if hooks()?.contains(&parent)? || (ignore_linked.contains(&parent)? && method == "Cancel") {
            continue;
        }
        let meta = fr.getattr("get_meta")?.call1((&parent,))?;
        let options = df.getattr("options")?;
        let fieldname = df.getattr("fieldname")?;
        if meta.getattr("issingle")?.is_truthy()? {
            let refdoc = db(py)?.call_method1("get_singles_dict", (&parent,))?;
            if py_eq(&refdoc.call_method1("get", (&options,))?, &doctype)?
                && py_eq(&refdoc.call_method1("get", (&fieldname,))?, &name)?
                && ((method == "Delete"
                    && !docstatus(&refdoc.getattr("docstatus")?)?
                        .call_method0("is_cancelled")?
                        .is_truthy()?)
                    || (method == "Cancel"
                        && docstatus(&refdoc.getattr("docstatus")?)?
                            .call_method0("is_submitted")?
                            .is_truthy()?))
            {
                linked.append(link_entry(
                    py,
                    &name,
                    &parent,
                    &parent,
                    Some(&crate::utils::s(py, "")),
                )?)?;
            }
            continue;
        }
        let ref_doc = py
            .module("frappe.query_builder")?
            .getattr("DocType")?
            .call1((&parent,))?;
        let istable = meta.getattr("istable")?.is_truthy()?;
        let mut fields = vec![ref_doc.getattr("name")?, ref_doc.getattr("docstatus")?];
        if istable {
            fields.push(ref_doc.getattr("parent")?);
            fields.push(ref_doc.getattr("parenttype")?);
            fields.push(ref_doc.getattr("idx")?);
        }
        let mut query = qb(py)?
            .call_method1("from_", (&ref_doc,))?
            .call_method1("select", PyTuple::new(py, fields)?)?
            .call_method1("where", (eq(&ref_doc.get_item(&options)?, &doctype)?,))?
            .call_method1("where", (eq(&ref_doc.get_item(&fieldname)?, &name)?,))?;
        if parent.eq("Submission Queue")? && method == "Delete" {
            query = query.call_method1("where", (eq(&ref_doc.getattr("status")?, "Queued")?,))?;
        }
        let ds = py.module("frappe.model.docstatus")?.getattr("DocStatus")?;
        if method == "Delete" {
            query = query.call_method1(
                "where",
                (ne(
                    &ref_doc.getattr("docstatus")?,
                    ds.call_method0("cancelled")?,
                )?,),
            )?;
        } else if method == "Cancel" {
            query = query.call_method1(
                "where",
                (eq(
                    &ref_doc.getattr("docstatus")?,
                    ds.call_method0("submitted")?,
                )?,),
            )?;
        }
        if let Some(l) = limit.as_ref().filter(|l| l.is_truthy().unwrap_or(false)) {
            query = query.call_method1("limit", (l,))?;
        }
        let rows = run_dict(&query)?;
        if reached(&limit, rows.len()?)? {
            return Err(overflow(py));
        }
        for refdoc in rows.try_iter()? {
            let refdoc = refdoc?;
            let status = docstatus(&refdoc.getattr("docstatus")?)?;
            let counts = (method == "Delete"
                && !status.call_method0("is_cancelled")?.is_truthy()?)
                || (method == "Cancel" && status.call_method0("is_submitted")?.is_truthy()?);
            if !counts {
                continue;
            }
            let (reference_doctype, reference_docname) = if istable {
                (refdoc.getattr("parenttype")?, refdoc.getattr("parent")?)
            } else {
                (parent.clone(), refdoc.getattr("name")?)
            };
            if hooks()?.contains(&reference_doctype)?
                || (ignore_linked.contains(&reference_doctype)? && method == "Cancel")
            {
                continue;
            }
            let at = if istable {
                format!("at Row: {}", refdoc.getattr("idx")?.str()?)
            } else {
                String::new()
            };
            linked.append(link_entry(
                py,
                &name,
                &reference_doctype,
                &reference_docname,
                Some(&crate::utils::s(py, &at)),
            )?)?;
        }
    }
    Ok(linked.into_any())
}

/// `check_if_doc_is_linked(doc, method)` (delete_doc.py:414-421).
pub(crate) fn check_if_doc_is_linked(ctx: &Ctx<'_>, doc: &Doc<'_>, method: &str) -> PyResult<()> {
    let links = get_linked_docs(ctx.py, doc.0.clone(), method, None)?;
    if links.len()? > 0 {
        let link = links.get_item(0)?;
        return crate::delete::raise_link_exists(
            ctx,
            doc,
            &link.get_item("reference_doctype")?,
            &link.get_item("reference_docname")?,
            "",
        );
    }
    Ok(())
}

/// `check_if_doc_is_dynamically_linked(doc, method)` (delete_doc.py:516-523).
pub(crate) fn check_if_doc_is_dynamically_linked(
    ctx: &Ctx<'_>,
    doc: &Doc<'_>,
    method: &str,
) -> PyResult<()> {
    let links = get_dynamic_linked_docs(ctx.py, doc.0.clone(), method, None)?;
    if links.len()? > 0 {
        let link = links.get_item(0)?;
        let at: String = link.get_item("at_position")?.extract()?;
        return crate::delete::raise_link_exists(
            ctx,
            doc,
            &link.get_item("reference_doctype")?,
            &link.get_item("reference_docname")?,
            &at,
        );
    }
    Ok(())
}

#[pyfunction]
#[pyo3(signature = (doc, method="Delete"))]
fn check_if_doc_is_linked_py(py: Python<'_>, doc: Bound<'_, PyAny>, method: &str) -> PyResult<()> {
    check_if_doc_is_linked(&Ctx::new(py)?, &Doc(doc), method)
}

#[pyfunction]
#[pyo3(signature = (doc, method="Delete"))]
fn check_if_doc_is_dynamically_linked_py(
    py: Python<'_>,
    doc: Bound<'_, PyAny>,
    method: &str,
) -> PyResult<()> {
    check_if_doc_is_dynamically_linked(&Ctx::new(py)?, &Doc(doc), method)
}

pub(crate) fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add(
        "links_get_link_fields",
        wrap_pyfunction!(get_link_fields, module)?,
    )?;
    module.add(
        "links_get_linked_docs",
        wrap_pyfunction!(get_linked_docs, module)?,
    )?;
    module.add(
        "links_get_dynamic_linked_docs",
        wrap_pyfunction!(get_dynamic_linked_docs, module)?,
    )?;
    module.add(
        "links_check_if_doc_is_linked",
        wrap_pyfunction!(check_if_doc_is_linked_py, module)?,
    )?;
    module.add(
        "links_check_if_doc_is_dynamically_linked",
        wrap_pyfunction!(check_if_doc_is_dynamically_linked_py, module)?,
    )?;
    Ok(())
}
