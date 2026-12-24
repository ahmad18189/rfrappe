//! BOT-03 batch 5c: `frappe.desk.form.linked_with` (frappe:frappe/desk/form/linked_with.py), the
//! documents linked to a document: what blocks its cancellation or deletion, cancelling or
//! deleting them with it, and the "Linked With" listing; with `frappe.modules`' lookup of a
//! DocType's module (frappe:frappe/modules/utils.py:293-372).
//!
//! The Python module keeps stock's names, annotations and the state of `SubmittableDocumentTree`;
//! each function is one call into a kernel here. Where stock calls a function of its own module by
//! name, the kernel looks the name up on the module, so a replaced attribute is called as in
//! stock. Sets are Python's own, made and subtracted in stock's order, because stock's results
//! keep their iteration order.

use crate::desk_assign::{b, db, is_exc, mattr, none, session_user, throw, tr};
use crate::imports::Modules;
use crate::qb::RunQuery;
use crate::utils::{builtin, frappe, kw, local, s, R};
use pyo3::basic::CompareOp;
use pyo3::exceptions::{PyImportError, PyKeyError, PyNotImplementedError, PyValueError};
use pyo3::prelude::*;
use pyo3::types::{PyDict, PyList, PyTuple};
use pyo3::IntoPyObjectExt;

const LINKED_WITH: &str = "frappe.desk.form.linked_with";
const MODULES: &str = "frappe.modules.utils";

/// Frappe's own DocTypes whose module sets `exclude_from_linked_with`
/// (frappe:frappe/core/doctype/communication/communication.py:33, docshare/docshare.py:9,
/// file/file.py:42, frappe:frappe/desk/doctype/todo/todo.py:11): the answer for the ones whose
/// module RFrappe has not built yet.
const EXCLUDED_FRAPPE_DOCTYPES: &[&str] = &["Communication", "DocShare", "File", "ToDo"];

// ---- plumbing ------------------------------------------------------------------------------------

fn here<'py>(py: Python<'py>, name: &str) -> R<'py> {
    mattr(py, LINKED_WITH, name)
}

fn list<'py>(py: Python<'py>, items: impl IntoIterator<Item = Bound<'py, PyAny>>) -> R<'py> {
    let out = PyList::empty(py);
    for item in items {
        out.append(item)?;
    }
    Ok(out.into_any())
}

/// `[field, op, value]`.
fn cond<'py>(py: Python<'py>, field: &str, op: &str, value: Bound<'py, PyAny>) -> R<'py> {
    list(py, [s(py, field), s(py, op), value])
}

/// `tuple(x)`, `list(x)`, `set(x)`.
fn to<'py>(py: Python<'py>, ty: &str, v: &Bound<'py, PyAny>) -> R<'py> {
    builtin(py, ty)?.call1((v,))
}

fn or_empty_list<'py>(py: Python<'py>, v: Bound<'py, PyAny>) -> R<'py> {
    if v.is_truthy()? {
        Ok(v)
    } else {
        Ok(PyList::empty(py).into_any())
    }
}

/// `collections.defaultdict(list)`.
fn default_dict(py: Python<'_>) -> R<'_> {
    py.module("collections")?
        .getattr("defaultdict")?
        .call1((builtin(py, "list")?,))
}

/// `a += b`.
fn iadd<'py>(py: Python<'py>, a: &Bound<'py, PyAny>, b: &Bound<'py, PyAny>) -> R<'py> {
    py.module("operator")?.getattr("iadd")?.call1((a, b))
}

/// `d.items()` as pairs.
fn items<'py>(d: &Bound<'py, PyAny>) -> PyResult<Vec<(Bound<'py, PyAny>, Bound<'py, PyAny>)>> {
    d.call_method0("items")?
        .try_iter()?
        .map(|i| {
            let i = i?;
            Ok((i.get_item(0)?, i.get_item(1)?))
        })
        .collect()
}

fn get<'py>(d: &Bound<'py, PyAny>, key: &str) -> R<'py> {
    d.call_method1("get", (key,))
}

/// `frappe.get_all(doctype, **kwargs)`.
fn get_all<'py>(py: Python<'py>, doctype: &str, args: &[(&str, Bound<'py, PyAny>)]) -> R<'py> {
    frappe(py)?
        .getattr("get_all")?
        .call((doctype,), Some(&kw(py, args)?))
}

fn strs<'py>(py: Python<'py>, items: &[&str]) -> R<'py> {
    Ok(PyList::new(py, items)?.into_any())
}

fn table_fields(py: Python<'_>) -> R<'_> {
    py.module("frappe.model")?.getattr("table_fields")
}

fn overflow(py: Python<'_>, e: &PyErr) -> PyResult<bool> {
    e.value(py)
        .is_instance(&here(py, "LinkedDocumentsOverflow")?)
}

fn has_permission_or_throw(
    py: Python<'_>,
    doctype: &Bound<'_, PyAny>,
    name: &Bound<'_, PyAny>,
) -> PyResult<()> {
    frappe(py)?.getattr("has_permission")?.call(
        (doctype,),
        Some(&kw(py, &[("doc", name.clone()), ("throw", b(py, true))])?),
    )?;
    Ok(())
}

/// `{"docs": docs, "count": len(docs), "truncated": truncated}`.
fn listing<'py>(py: Python<'py>, found: &Bound<'py, PyAny>) -> R<'py> {
    let docs = found.get_item(0)?;
    let out = PyDict::new(py);
    out.set_item("count", docs.len()?)?;
    let ordered = PyDict::new(py);
    ordered.set_item("docs", &docs)?;
    ordered.set_item("count", out.get_item("count")?)?;
    ordered.set_item("truncated", found.get_item(1)?)?;
    Ok(ordered.into_any())
}

/// `docs.sort(key=lambda doc: depth[doc["doctype"], doc["name"]], reverse=True)`: deepest first,
/// equal depths in their order.
fn sort_deepest_first(docs: &Bound<'_, PyList>, depth: &Bound<'_, PyAny>) -> PyResult<()> {
    let mut rows = Vec::with_capacity(docs.len());
    for doc in docs.iter() {
        let at: i64 = depth
            .get_item((doc.get_item("doctype")?, doc.get_item("name")?))?
            .extract()?;
        rows.push((at, doc));
    }
    rows.sort_by_key(|(at, _)| std::cmp::Reverse(*at));
    for (i, (_, doc)) in rows.into_iter().enumerate() {
        docs.set_item(i, doc)?;
    }
    Ok(())
}

// ---- the submitted documents linked to a document ------------------------------------------------

/// `get_submitted_linked_docs(doctype, name, ignore_doctypes_on_cancel_all=None)`
/// (linked_with.py:20-54).
#[pyfunction]
fn linked_with_get_submitted_linked_docs<'py>(
    py: Python<'py>,
    doctype: Bound<'py, PyAny>,
    name: Bound<'py, PyAny>,
    ignore_doctypes_on_cancel_all: Bound<'py, PyAny>,
) -> R<'py> {
    has_permission_or_throw(py, &doctype, &name)?;
    let found = here(py, "collect_cancellation_blockers")?.call(
        (doctype, name, ignore_doctypes_on_cancel_all),
        Some(&kw(
            py,
            &[("limit", here(py, "MAX_LINKED_DOCUMENTS_LISTED")?)],
        )?),
    )?;
    listing(py, &found)
}

/// `collect_cancellation_blockers(doctype, name, ignore_doctypes_on_cancel_all=None, limit=None)`
/// (linked_with.py:57-75).
#[pyfunction]
fn linked_with_collect_cancellation_blockers<'py>(
    py: Python<'py>,
    doctype: Bound<'py, PyAny>,
    name: Bound<'py, PyAny>,
    ignore_doctypes_on_cancel_all: Bound<'py, PyAny>,
    limit: Bound<'py, PyAny>,
) -> R<'py> {
    let ignore = frappe(py)?
        .getattr("parse_json")?
        .call1((ignore_doctypes_on_cancel_all,))?;
    let ignore = or_empty_list(py, ignore)?;
    let tree = here(py, "SubmittableDocumentTree")?.call1((doctype, name))?;
    let visited = tree.call_method(
        "get_all_children",
        (ignore,),
        Some(&kw(py, &[("limit", limit)])?),
    )?;
    if tree.getattr("truncated")?.is_truthy()? {
        return (PyList::empty(py), true).into_bound_py_any(py);
    }
    let docs = PyList::empty(py);
    for (dt, names) in items(&visited)? {
        for docname in names.try_iter()? {
            let doc = PyDict::new(py);
            doc.set_item("doctype", &dt)?;
            doc.set_item("name", docname?)?;
            doc.set_item("docstatus", 1)?;
            docs.append(doc)?;
        }
    }
    sort_deepest_first(&docs, &tree.getattr("depth_by_document")?)?;
    (docs, false).into_bound_py_any(py)
}

/// `SubmittableDocumentTree.get_all_children(ignore_doctypes_on_cancel_all, limit=None)`
/// (linked_with.py:101-136).
#[pyfunction]
fn linked_tree_get_all_children<'py>(
    py: Python<'py>,
    tree: Bound<'py, PyAny>,
    ignore_doctypes_on_cancel_all: Bound<'py, PyAny>,
    limit: Bound<'py, PyAny>,
) -> R<'py> {
    let limited = limit.is_truthy()?;
    tree.setattr(
        "fetch_limit",
        if limited { limit.add(1)? } else { none(py) },
    )?;
    let mut depth = 0i64;
    while tree.getattr("to_be_visited_documents")?.is_truthy()? {
        depth += 1;
        let current =
            tree.call_method1("visit_current_level", (&ignore_doctypes_on_cancel_all,))?;
        let next = default_dict(py)?;
        for (parent_dt, parent_docs) in items(&current)? {
            let children =
                match tree.call_method1("get_next_level_children", (parent_dt, parent_docs)) {
                    Ok(c) => c,
                    Err(e) if overflow(py, &e)? => {
                        tree.setattr("truncated", true)?;
                        return default_dict(py);
                    }
                    Err(e) => return Err(e),
                };
            for (linked_dt, linked_names) in items(&children)? {
                let visited = tree
                    .getattr("visited_documents")?
                    .call_method1("get", (&linked_dt, PyList::empty(py)))?;
                let slot = next.get_item(&linked_dt)?;
                let fresh = to(py, "set", &linked_names)?
                    .sub(to(py, "set", &visited)?)?
                    .sub(to(py, "set", &slot)?)?;
                slot.call_method1("extend", (&fresh,))?;
                let depths = tree.getattr("depth_by_document")?;
                for linked_name in fresh.try_iter()? {
                    depths.set_item((&linked_dt, linked_name?), depth)?;
                }
            }
        }
        tree.setattr("to_be_visited_documents", next)?;
        if limited {
            let found = tree.getattr("depth_by_document")?.len()?.saturating_sub(1);
            if limit.lt(found)? {
                tree.setattr("truncated", true)?;
                return default_dict(py);
            }
        }
    }
    let visited = tree.getattr("visited_documents")?;
    let (dt, name) = (tree.getattr("root_doctype")?, tree.getattr("root_docname")?);
    if visited
        .call_method1("get", (&dt, PyList::empty(py)))?
        .contains(&name)?
    {
        visited.get_item(&dt)?.call_method1("remove", (name,))?;
    }
    Ok(visited)
}

/// `SubmittableDocumentTree.visit_current_level(ignore_doctypes_on_cancel_all)`
/// (linked_with.py:138-149).
#[pyfunction]
fn linked_tree_visit_current_level<'py>(
    py: Python<'py>,
    tree: Bound<'py, PyAny>,
    ignore_doctypes_on_cancel_all: Bound<'py, PyAny>,
) -> R<'py> {
    let current = PyDict::new(py);
    let ignoring = ignore_doctypes_on_cancel_all.is_truthy()?;
    for (parent_dt, parent_docs) in items(&tree.getattr("to_be_visited_documents")?)? {
        if !parent_docs.is_truthy()?
            || (ignoring && ignore_doctypes_on_cancel_all.contains(&parent_dt)?)
        {
            continue;
        }
        current.set_item(&parent_dt, &parent_docs)?;
        tree.getattr("visited_documents")?
            .get_item(&parent_dt)?
            .call_method1("extend", (parent_docs,))?;
    }
    Ok(current.into_any())
}

/// `SubmittableDocumentTree.get_next_level_children(parent_dt, parent_names)`
/// (linked_with.py:151-175).
#[pyfunction]
fn linked_tree_get_next_level_children<'py>(
    py: Python<'py>,
    tree: Bound<'py, PyAny>,
    parent_dt: Bound<'py, PyAny>,
    parent_names: Bound<'py, PyAny>,
) -> R<'py> {
    let fields = tree.call_method1("get_doctype_references", (&parent_dt,))?;
    let children = default_dict(py)?;
    for field in fields.try_iter()? {
        let field = field?;
        // "amended_from links are always linked to cancelled documents"
        if field.get_item("fieldname")?.eq("amended_from")? {
            continue;
        }
        let submitted = ("docstatus", "=", 1).into_bound_py_any(py)?;
        let links = here(py, "get_referencing_documents")?.call(
            (&parent_dt, parent_names.call_method0("copy")?, field),
            Some(&kw(
                py,
                &[
                    ("get_parent_if_child_table_doc", b(py, true)),
                    ("parent_filters", list(py, [submitted])?),
                    ("allowed_parents", tree.call_method0("get_link_sources")?),
                    ("limit", tree.getattr("fetch_limit")?),
                ],
            )?),
        )?;
        if !links.is_truthy()? {
            continue;
        }
        for (dt, names) in items(&links)? {
            children.get_item(dt)?.call_method1("extend", (names,))?;
        }
    }
    Ok(children)
}

/// `SubmittableDocumentTree.get_doctype_references(doctype)` (linked_with.py:177-185).
#[pyfunction]
fn linked_tree_get_doctype_references<'py>(
    py: Python<'py>,
    tree: Bound<'py, PyAny>,
    doctype: Bound<'py, PyAny>,
) -> R<'py> {
    if tree.getattr("_references_across_doctypes")?.is_none() {
        let to_doctypes = tree.call_method0("get_document_sources")?;
        let limit = tree.call_method0("get_link_sources")?;
        let references = here(py, "get_references_across_doctypes")?.call1((to_doctypes, limit))?;
        tree.setattr("_references_across_doctypes", references)?;
    }
    tree.getattr("_references_across_doctypes")?
        .call_method1("get", (doctype, PyList::empty(py)))
}

/// `SubmittableDocumentTree.get_document_sources()` (linked_with.py:187-189).
#[pyfunction]
fn linked_tree_get_document_sources<'py>(py: Python<'py>, tree: Bound<'py, PyAny>) -> R<'py> {
    let sources = to(py, "list", &tree.call_method0("get_link_sources")?)?;
    sources.call_method1("append", (tree.getattr("root_doctype")?,))?;
    to(py, "list", &to(py, "set", &sources)?)
}

/// `SubmittableDocumentTree.get_link_sources()` (linked_with.py:191-193).
#[pyfunction]
fn linked_tree_get_link_sources<'py>(py: Python<'py>, tree: Bound<'py, PyAny>) -> R<'py> {
    let submittable = to(py, "set", &tree.call_method0("get_submittable_doctypes")?)?;
    let exempted = or_empty_list(py, here(py, "get_exempted_doctypes")?.call0()?)?;
    to(py, "list", &submittable.sub(to(py, "set", &exempted)?)?)
}

/// `SubmittableDocumentTree.get_submittable_doctypes()` (linked_with.py:195-201).
#[pyfunction]
fn linked_tree_get_submittable_doctypes<'py>(py: Python<'py>, tree: Bound<'py, PyAny>) -> R<'py> {
    if !tree.getattr("_submittable_doctypes")?.is_truthy()? {
        let filters = PyDict::new(py);
        filters.set_item("is_submittable", 1)?;
        let names = frappe(py)?.getattr("get_all")?.call(
            ("DocType", filters),
            Some(&kw(
                py,
                &[("pluck", s(py, "name")), ("order_by", none(py))],
            )?),
        )?;
        tree.setattr("_submittable_doctypes", names)?;
    }
    tree.getattr("_submittable_doctypes")
}

// ---- how DocTypes refer to one another -----------------------------------------------------------

/// The DocField query and the Custom Field query of one kind of field, as rows: `filters` on
/// both, and `parent in doctypes` (`dt in doctypes`) when there are any.
fn field_rows<'py>(
    py: Python<'py>,
    filters: &Bound<'py, PyAny>,
    doctypes: Option<&Bound<'py, PyAny>>,
    fields: [&str; 3],
    custom_fields: [&str; 3],
    unordered: bool,
) -> R<'py> {
    let mut rows: Option<Bound<'py, PyAny>> = None;
    for (table, parent, fields) in [
        ("DocField", "parent", fields),
        ("Custom Field", "dt", custom_fields),
    ] {
        let filters = to(py, "list", filters)?;
        if let Some(d) = doctypes {
            filters.call_method1("append", (cond(py, parent, "in", to(py, "tuple", d)?)?,))?;
        }
        let mut args = vec![
            ("fields", strs(py, &fields)?),
            ("filters", filters),
            ("as_list", 1.into_bound_py_any(py)?),
        ];
        if unordered {
            args.push(("order_by", none(py)));
        }
        let found = get_all(py, table, &args)?;
        rows = Some(match rows {
            None => found,
            Some(r) => iadd(py, &r, &found)?,
        });
    }
    rows.ok_or_else(|| PyKeyError::new_err("no rows"))
}

fn given<'a, 'py>(v: &'a Bound<'py, PyAny>) -> PyResult<Option<&'a Bound<'py, PyAny>>> {
    Ok(v.is_truthy()?.then_some(v))
}

/// `get_child_tables_of_doctypes(doctypes=None)` (linked_with.py:204-235).
#[pyfunction]
fn linked_with_get_child_tables_of_doctypes<'py>(
    py: Python<'py>,
    doctypes: Bound<'py, PyAny>,
) -> R<'py> {
    let filters = list(py, [cond(py, "fieldtype", "=", s(py, "Table"))?])?;
    let links = field_rows(
        py,
        &filters,
        given(&doctypes)?,
        ["parent", "fieldname", "options as child_table"],
        ["dt as parent", "fieldname", "options as child_table"],
        true,
    )?;
    let out = default_dict(py)?;
    for link in links.try_iter()? {
        let (doctype, fieldname, child_table): (
            Bound<'_, PyAny>,
            Bound<'_, PyAny>,
            Bound<'_, PyAny>,
        ) = link?.extract()?;
        let row = PyDict::new(py);
        row.set_item("doctype", &doctype)?;
        row.set_item("fieldname", fieldname)?;
        row.set_item("child_table", child_table)?;
        out.get_item(doctype)?.call_method1("append", (row,))?;
    }
    Ok(out)
}

/// `get_references_across_doctypes(to_doctypes=None, limit_link_doctypes=None)`
/// (linked_with.py:238-272).
#[pyfunction]
fn linked_with_get_references_across_doctypes<'py>(
    py: Python<'py>,
    to_doctypes: Bound<'py, PyAny>,
    limit_link_doctypes: Bound<'py, PyAny>,
) -> R<'py> {
    let child_tables = here(py, "get_child_tables_of_doctypes")?;
    let limited = limit_link_doctypes.is_truthy()?;
    let by_doctype = if limited {
        child_tables.call1((&limit_link_doctypes,))?
    } else {
        child_tables.call0()?
    };
    let all_child_tables = PyList::empty(py);
    for tables in by_doctype.call_method0("values")?.try_iter()? {
        for each in tables?.try_iter()? {
            all_child_tables.append(each?.get_item("child_table")?)?;
        }
    }
    let limit = if limited {
        limit_link_doctypes.add(&all_child_tables)?
    } else {
        limit_link_doctypes
    };
    let by_link =
        here(py, "get_references_across_doctypes_by_link_field")?.call1((&to_doctypes, &limit))?;
    let by_dynamic_link = here(py, "get_references_across_doctypes_by_dynamic_link_field")?
        .call1((&to_doctypes, &limit))?;
    let references = by_link.call_method0("copy")?;
    for (k, v) in items(&by_dynamic_link)? {
        references
            .call_method1("setdefault", (k, PyList::empty(py)))?
            .call_method1("extend", (v,))?;
    }
    for links in references.call_method0("values")?.try_iter()? {
        for link in links?.try_iter()? {
            let link = link?;
            link.set_item(
                "is_child",
                all_child_tables.contains(link.get_item("doctype")?)?,
            )?;
        }
    }
    Ok(references)
}

/// `get_references_across_doctypes_by_link_field(to_doctypes=None, limit_link_doctypes=None)`
/// (linked_with.py:275-312).
#[pyfunction]
fn linked_with_get_references_by_link_field<'py>(
    py: Python<'py>,
    to_doctypes: Bound<'py, PyAny>,
    limit_link_doctypes: Bound<'py, PyAny>,
) -> R<'py> {
    let filters = list(py, [cond(py, "fieldtype", "=", s(py, "Link"))?])?;
    if to_doctypes.is_truthy()? {
        filters.call_method1(
            "append",
            (cond(py, "options", "in", to(py, "tuple", &to_doctypes)?)?,),
        )?;
    }
    let links = field_rows(
        py,
        &filters,
        given(&limit_link_doctypes)?,
        ["parent", "fieldname", "options as linked_to"],
        ["dt as parent", "fieldname", "options as linked_to"],
        false,
    )?;
    let out = default_dict(py)?;
    for link in links.try_iter()? {
        let (doctype, fieldname, linked_to): (
            Bound<'_, PyAny>,
            Bound<'_, PyAny>,
            Bound<'_, PyAny>,
        ) = link?.extract()?;
        let row = PyDict::new(py);
        row.set_item("doctype", doctype)?;
        row.set_item("fieldname", fieldname)?;
        out.get_item(linked_to)?.call_method1("append", (row,))?;
    }
    Ok(out)
}

/// `get_references_across_doctypes_by_dynamic_link_field(to_doctypes=None,
/// limit_link_doctypes=None)` (linked_with.py:315-367): the DocTypes each Dynamic Link field
/// holds now. A DocType without a table is passed over, as in stock.
#[pyfunction]
fn linked_with_get_references_by_dynamic_link_field<'py>(
    py: Python<'py>,
    to_doctypes: Bound<'py, PyAny>,
    limit_link_doctypes: Bound<'py, PyAny>,
) -> R<'py> {
    let filters = list(py, [cond(py, "fieldtype", "=", s(py, "Dynamic Link"))?])?;
    let links = field_rows(
        py,
        &filters,
        given(&limit_link_doctypes)?,
        [
            "parent as doctype",
            "fieldname",
            "options as doctype_fieldname",
        ],
        ["dt as doctype", "fieldname", "options as doctype_fieldname"],
        true,
    )?;
    let out = default_dict(py)?;
    let narrowed = to_doctypes.is_truthy()?;
    for link in links.try_iter()? {
        let (doctype, fieldname, doctype_fieldname): (
            Bound<'_, PyAny>,
            Bound<'_, PyAny>,
            Bound<'_, PyAny>,
        ) = link?.extract()?;
        let filters = PyList::empty(py);
        if narrowed {
            filters.append(list(
                py,
                [doctype_fieldname.clone(), s(py, "in"), to_doctypes.clone()],
            )?)?;
        }
        let found = frappe(py)?.getattr("get_all")?.call(
            (&doctype,),
            Some(&kw(
                py,
                &[
                    ("pluck", doctype_fieldname.clone()),
                    ("filters", filters.into_any()),
                    ("distinct", 1.into_bound_py_any(py)?),
                ],
            )?),
        );
        let found = match found {
            Ok(f) => f,
            Err(e)
                if e.value(py)
                    .is_instance(&db(py)?.getattr("ProgrammingError")?)? =>
            {
                continue
            }
            Err(e) => return Err(e),
        };
        for linked_to in found.try_iter()? {
            let linked_to = linked_to?;
            if linked_to.is_truthy()? {
                let row = PyDict::new(py);
                row.set_item("doctype", &doctype)?;
                row.set_item("fieldname", &fieldname)?;
                row.set_item("doctype_fieldname", &doctype_fieldname)?;
                out.get_item(linked_to)?.call_method1("append", (row,))?;
            }
        }
    }
    Ok(out)
}

/// `get_referencing_documents(reference_doctype, reference_names, link_info,
/// get_parent_if_child_table_doc=True, parent_filters=None, child_filters=None,
/// allowed_parents=None, limit=None)` (linked_with.py:370-418). `get_parent_if_child_table_doc`
/// is not read, as in stock.
#[pyfunction]
#[allow(clippy::too_many_arguments)]
fn linked_with_get_referencing_documents<'py>(
    py: Python<'py>,
    reference_doctype: Bound<'py, PyAny>,
    reference_names: Bound<'py, PyAny>,
    link_info: Bound<'py, PyAny>,
    parent_filters: Bound<'py, PyAny>,
    child_filters: Bound<'py, PyAny>,
    allowed_parents: Bound<'py, PyAny>,
    limit: Bound<'py, PyAny>,
) -> R<'py> {
    let f = frappe(py)?;
    let from_table = link_info.get_item("doctype")?;
    let filters = list(
        py,
        [list(
            py,
            [
                link_info.get_item("fieldname")?,
                s(py, "in"),
                to(py, "tuple", &reference_names)?,
            ],
        )?],
    )?;
    let type_field = get(&link_info, "doctype_fieldname")?;
    if type_field.is_truthy()? {
        filters.call_method1(
            "append",
            (list(py, [type_field, s(py, "="), reference_doctype])?,),
        )?;
    }
    let full = |rows: &Bound<'py, PyAny>| -> PyResult<()> {
        if limit.is_truthy()? && limit.le(rows.len()?)? {
            return Err(PyErr::from_value(
                here(py, "LinkedDocumentsOverflow")?.call0()?,
            ));
        }
        Ok(())
    };
    if !get(&link_info, "is_child")?.is_truthy()? {
        if parent_filters.is_truthy()? {
            filters.call_method1("extend", (&parent_filters,))?;
        }
        let names = f.getattr("get_all")?.call(
            (&from_table, filters),
            Some(&kw(
                py,
                &[
                    ("pluck", s(py, "name")),
                    ("order_by", none(py)),
                    ("limit", limit.clone()),
                ],
            )?),
        )?;
        full(&names)?;
        let out = PyDict::new(py);
        out.set_item(from_table, names)?;
        return Ok(out.into_any());
    }
    if child_filters.is_truthy()? {
        filters.call_method1("extend", (child_filters,))?;
    }
    let rows = f.getattr("get_all")?.call(
        (from_table,),
        Some(&kw(
            py,
            &[
                ("filters", filters),
                ("fields", strs(py, &["name", "parenttype", "parent"])?),
                ("order_by", none(py)),
                ("limit", limit.clone()),
            ],
        )?),
    )?;
    full(&rows)?;
    // itertools.groupby: consecutive rows of the same parenttype.
    let mut groups: Vec<(Bound<'py, PyAny>, Vec<Bound<'py, PyAny>>)> = Vec::new();
    for row in rows.try_iter()? {
        let row = row?;
        let (parenttype, parent) = (row.get_item("parenttype")?, row.getattr("parent")?);
        match groups.last_mut() {
            Some((key, parents)) if key.eq(&parenttype)? => parents.push(parent),
            _ => groups.push((parenttype, vec![parent])),
        }
    }
    let documents = default_dict(py)?;
    for (parenttype, parents) in groups {
        if allowed_parents.is_truthy()? && !allowed_parents.contains(&parenttype)? {
            continue;
        }
        let filters = to(py, "list", &or_empty_list(py, parent_filters.clone())?)?;
        filters.call_method1(
            "append",
            (cond(
                py,
                "name",
                "in",
                PyTuple::new(py, parents)?.into_any(),
            )?,),
        )?;
        let names = f.getattr("get_all")?.call(
            (&parenttype,),
            Some(&kw(
                py,
                &[
                    ("filters", filters),
                    ("pluck", s(py, "name")),
                    ("order_by", none(py)),
                ],
            )?),
        )?;
        documents
            .get_item(&parenttype)?
            .call_method1("extend", (or_empty_list(py, names)?,))?;
    }
    Ok(documents)
}

// ---- cancelling and deleting them ----------------------------------------------------------------

/// `frappe._dict(doctype=doctype, name=name)`.
fn doc_key<'py>(py: Python<'py>, doctype: &Bound<'py, PyAny>, name: &Bound<'py, PyAny>) -> R<'py> {
    frappe(py)?.getattr("_dict")?.call(
        (),
        Some(&kw(
            py,
            &[("doctype", doctype.clone()), ("name", name.clone())],
        )?),
    )
}

/// `[*docs, doc]`.
fn with_last<'py>(py: Python<'py>, docs: &Bound<'py, PyAny>, last: Bound<'py, PyAny>) -> R<'py> {
    let docs = to(py, "list", docs)?;
    docs.call_method1("append", (last,))?;
    Ok(docs)
}

/// `cancel_all_linked_docs(docs=None, ignore_doctypes_on_cancel_all=None, root_doctype=None,
/// root_name=None)` (linked_with.py:424-459).
#[pyfunction]
fn linked_with_cancel_all_linked_docs<'py>(
    py: Python<'py>,
    docs: Bound<'py, PyAny>,
    ignore_doctypes_on_cancel_all: Bound<'py, PyAny>,
    root_doctype: Bound<'py, PyAny>,
    root_name: Bound<'py, PyAny>,
) -> R<'py> {
    let parse_json = frappe(py)?.getattr("parse_json")?;
    let ignore = or_empty_list(py, parse_json.call1((ignore_doctypes_on_cancel_all,))?)?;
    if docs.is_none() {
        return here(py, "enqueue_discovery")?.call1(("cancel", root_doctype, root_name, ignore));
    }
    let docs = here(py, "deduplicated")?.call1((parse_json.call1((docs,))?,))?;
    let mut to_cancel = PyList::empty(py).into_any();
    for doc in docs.try_iter()? {
        let doc = doc?;
        if here(py, "validate_linked_doc")?
            .call1((&doc, &ignore))?
            .is_truthy()?
        {
            to_cancel.call_method1("append", (doc,))?;
        }
    }
    if here(py, "MAX_SYNCHRONOUS_LINKED_DOCS")?.lt(to_cancel.len()?)?
        || here(py, "is_cancelled_in_background")?
            .call1((&root_doctype,))?
            .is_truthy()?
    {
        return here(py, "enqueue_linked_docs_processing")?.call1((
            to_cancel,
            "cancel",
            root_doctype,
            root_name,
            ignore,
        ));
    }
    if root_doctype.is_truthy()? && root_name.is_truthy()? {
        let current = here(py, "keep_currently_linked")?.call(
            (&to_cancel, "cancel", &root_doctype, &root_name, &ignore),
            Some(&kw(
                py,
                &[("limit", here(py, "MAX_LINKED_DOCUMENTS_LISTED")?)],
            )?),
        );
        to_cancel = match current {
            Ok(c) => c,
            Err(e) if overflow(py, &e)? => {
                return here(py, "enqueue_discovery")?.call1((
                    "cancel",
                    root_doctype,
                    root_name,
                    ignore,
                ));
            }
            Err(e) => return Err(e),
        };
        // "the root goes last, in the same transaction as its links"
        to_cancel = with_last(py, &to_cancel, doc_key(py, &root_doctype, &root_name)?)?;
    }
    here(py, "process_linked_docs_in_dependency_order")?.call1((
        to_cancel,
        here(py, "cancel_linked_doc")?,
        tr(py, "Cancelling documents")?,
    ))?;
    Ok(none(py))
}

/// `cancel_linked_doc(docinfo)` (linked_with.py:462-466).
#[pyfunction]
fn linked_with_cancel_linked_doc(py: Python<'_>, docinfo: Bound<'_, PyAny>) -> PyResult<()> {
    let doc = frappe(py)?
        .getattr("get_doc")?
        .call1((get(&docinfo, "doctype")?, get(&docinfo, "name")?))?;
    if doc
        .getattr("docstatus")?
        .call_method0("is_submitted")?
        .is_truthy()?
    {
        doc.call_method0("cancel")?;
    }
    Ok(())
}

/// `is_cancelled_in_background(doctype)` (linked_with.py:469-471).
#[pyfunction]
fn linked_with_is_cancelled_in_background(
    py: Python<'_>,
    doctype: Bound<'_, PyAny>,
) -> PyResult<bool> {
    if !doctype.is_truthy()? {
        return Ok(false);
    }
    let meta = frappe(py)?.getattr("get_meta")?.call1((doctype,))?;
    if !meta.getattr("queue_in_background")?.is_truthy()? {
        return Ok(false);
    }
    Ok(!here(py, "is_scheduler_inactive")?.call0()?.is_truthy()?)
}

/// `get_linked_docs_to_delete(doctype, name)` (linked_with.py:477-484).
#[pyfunction]
fn linked_with_get_linked_docs_to_delete<'py>(
    py: Python<'py>,
    doctype: Bound<'py, PyAny>,
    name: Bound<'py, PyAny>,
) -> R<'py> {
    has_permission_or_throw(py, &doctype, &name)?;
    let found = here(py, "collect_deletion_blockers")?.call(
        (doctype, name),
        Some(&kw(
            py,
            &[("limit", here(py, "MAX_LINKED_DOCUMENTS_LISTED")?)],
        )?),
    )?;
    listing(py, &found)
}

/// `collect_deletion_blockers(doctype, name, limit=None)` (linked_with.py:487-518): breadth first
/// over what `frappe.delete_doc` would refuse for.
#[pyfunction]
fn linked_with_collect_deletion_blockers<'py>(
    py: Python<'py>,
    doctype: Bound<'py, PyAny>,
    name: Bound<'py, PyAny>,
    limit: Bound<'py, PyAny>,
) -> R<'py> {
    let truncated = || (PyList::empty(py), true).into_bound_py_any(py);
    let limited = limit.is_truthy()?;
    let fetch_limit = if limited { limit.add(1)? } else { none(py) };
    let root = (doctype, name).into_bound_py_any(py)?;
    let depths = PyDict::new(py);
    depths.set_item(&root, 0)?;
    let mut queue = std::collections::VecDeque::from([root.clone()]);
    while let Some(parent_key) = queue.pop_front() {
        let parent = doc_key(py, &parent_key.get_item(0)?, &parent_key.get_item(1)?)?;
        let mut links = Vec::new();
        for lookup in ["get_statically_linked_docs", "get_dynamic_linked_docs"] {
            let found = here(py, lookup)?.call(
                (&parent,),
                Some(&kw(
                    py,
                    &[("method", s(py, "Delete")), ("limit", fetch_limit.clone())],
                )?),
            );
            match found {
                Ok(f) => {
                    for link in f.try_iter()? {
                        links.push(link?);
                    }
                }
                Err(e) if overflow(py, &e)? => return truncated(),
                Err(e) => return Err(e),
            }
        }
        for link in links {
            let (dt, docname) = (
                link.get_item("reference_doctype")?,
                link.get_item("reference_docname")?,
            );
            let key = (&dt, &docname).into_bound_py_any(py)?;
            if depths.contains(&key)? {
                continue;
            }
            if limited && limit.lt(depths.len())? {
                return truncated();
            }
            if !frappe(py)?
                .getattr("has_permission")?
                .call((dt,), Some(&kw(py, &[("doc", docname)])?))?
                .is_truthy()?
            {
                continue;
            }
            let depth: i64 = depths.as_any().get_item(&parent_key)?.extract()?;
            depths.set_item(&key, depth + 1)?;
            queue.push_back(key);
        }
    }
    let docs = PyList::empty(py);
    for key in depths.keys() {
        if !key.eq(&root)? {
            let doc = PyDict::new(py);
            doc.set_item("doctype", key.get_item(0)?)?;
            doc.set_item("name", key.get_item(1)?)?;
            docs.append(doc)?;
        }
    }
    sort_deepest_first(&docs, depths.as_any())?;
    (docs, false).into_bound_py_any(py)
}

/// `delete_all_linked_docs(docs=None, root_doctype=None, root_name=None)` (linked_with.py:521-546).
#[pyfunction]
fn linked_with_delete_all_linked_docs<'py>(
    py: Python<'py>,
    docs: Bound<'py, PyAny>,
    root_doctype: Bound<'py, PyAny>,
    root_name: Bound<'py, PyAny>,
) -> R<'py> {
    if docs.is_none() {
        return here(py, "enqueue_discovery")?.call1(("delete", root_doctype, root_name));
    }
    let parsed = frappe(py)?.getattr("parse_json")?.call1((docs,))?;
    let mut to_delete = here(py, "deduplicated")?.call1((parsed,))?;
    if here(py, "MAX_SYNCHRONOUS_LINKED_DOCS")?.lt(to_delete.len()?)? {
        return here(py, "enqueue_linked_docs_processing")?.call1((
            to_delete,
            "delete",
            root_doctype,
            root_name,
        ));
    }
    if root_doctype.is_truthy()? && root_name.is_truthy()? {
        let current = here(py, "keep_currently_linked")?.call(
            (&to_delete, "delete", &root_doctype, &root_name),
            Some(&kw(
                py,
                &[("limit", here(py, "MAX_LINKED_DOCUMENTS_LISTED")?)],
            )?),
        );
        to_delete = match current {
            Ok(c) => c,
            Err(e) if overflow(py, &e)? => {
                return here(py, "enqueue_discovery")?.call1(("delete", root_doctype, root_name));
            }
            Err(e) => return Err(e),
        };
        // "the root goes last: its on_trash may remove blockers nothing else can"
        to_delete = with_last(py, &to_delete, doc_key(py, &root_doctype, &root_name)?)?;
    }
    here(py, "process_linked_docs_in_dependency_order")?
        .call1((to_delete, here(py, "delete_linked_doc")?))?;
    Ok(none(py))
}

/// `keep_currently_linked(docs, action, root_doctype, root_name,
/// ignore_doctypes_on_cancel_all=None, limit=None)` (linked_with.py:549-564).
#[pyfunction]
fn linked_with_keep_currently_linked<'py>(
    py: Python<'py>,
    docs: Bound<'py, PyAny>,
    action: Bound<'py, PyAny>,
    root_doctype: Bound<'py, PyAny>,
    root_name: Bound<'py, PyAny>,
    ignore_doctypes_on_cancel_all: Bound<'py, PyAny>,
    limit: Bound<'py, PyAny>,
) -> R<'py> {
    let limit = kw(py, &[("limit", limit)])?;
    let found = if action.eq("cancel")? {
        here(py, "collect_cancellation_blockers")?.call(
            (root_doctype, root_name, ignore_doctypes_on_cancel_all),
            Some(&limit),
        )?
    } else {
        here(py, "collect_deletion_blockers")?.call((root_doctype, root_name), Some(&limit))?
    };
    if found.get_item(1)?.is_truthy()? {
        return Err(PyErr::from_value(
            here(py, "LinkedDocumentsOverflow")?.call0()?,
        ));
    }
    let current = pyo3::types::PySet::empty(py)?;
    for doc in found.get_item(0)?.try_iter()? {
        let doc = doc?;
        current.add((doc.get_item("doctype")?, doc.get_item("name")?))?;
    }
    let kept = PyList::empty(py);
    for doc in docs.try_iter()? {
        let doc = doc?;
        if current.contains((get(&doc, "doctype")?, get(&doc, "name")?))? {
            kept.append(doc)?;
        }
    }
    Ok(kept.into_any())
}

/// `delete_linked_doc(docinfo)` (linked_with.py:567-569).
#[pyfunction]
fn linked_with_delete_linked_doc(py: Python<'_>, docinfo: Bound<'_, PyAny>) -> PyResult<()> {
    frappe(py)?
        .getattr("delete_doc")?
        .call1((get(&docinfo, "doctype")?, get(&docinfo, "name")?))?;
    Ok(())
}

/// `enqueue_discovery(action, root_doctype, root_name, ignore_doctypes_on_cancel_all=None)`
/// (linked_with.py:572-579).
#[pyfunction]
fn linked_with_enqueue_discovery<'py>(
    py: Python<'py>,
    action: Bound<'py, PyAny>,
    root_doctype: Bound<'py, PyAny>,
    root_name: Bound<'py, PyAny>,
    ignore_doctypes_on_cancel_all: Bound<'py, PyAny>,
) -> R<'py> {
    if !(root_doctype.is_truthy()? && root_name.is_truthy()?) {
        let msg = tr(
            py,
            "Either the documents to process or a root document is required",
        )?;
        return Err(throw(py, &msg, None, None));
    }
    has_permission_or_throw(py, &root_doctype, &root_name)?;
    here(py, "enqueue_linked_docs_processing")?.call(
        (
            PyList::empty(py),
            action,
            root_doctype,
            root_name,
            ignore_doctypes_on_cancel_all,
        ),
        Some(&kw(py, &[("discover", b(py, true))])?),
    )
}

/// `enqueue_linked_docs_processing(docs, action, root_doctype, root_name,
/// ignore_doctypes_on_cancel_all=None, discover=False)` (linked_with.py:582-604).
#[pyfunction]
fn linked_with_enqueue_linked_docs_processing<'py>(
    py: Python<'py>,
    docs: Bound<'py, PyAny>,
    action: Bound<'py, PyAny>,
    root_doctype: Bound<'py, PyAny>,
    root_name: Bound<'py, PyAny>,
    ignore_doctypes_on_cancel_all: Bound<'py, PyAny>,
    discover: Bound<'py, PyAny>,
) -> R<'py> {
    let f = frappe(py)?;
    let rooted = root_doctype.is_truthy()? && root_name.is_truthy()?;
    let root = if rooted {
        (&root_doctype, &root_name).into_bound_py_any(py)?
    } else {
        none(py)
    };
    let args = kw(
        py,
        &[
            ("docs", docs),
            ("action", action.clone()),
            ("root", root),
            ("discover", discover),
            (
                "ignore_doctypes_on_cancel_all",
                ignore_doctypes_on_cancel_all,
            ),
            ("queue", s(py, "long")),
            ("now", f.getattr("in_test")?),
        ],
    )?;
    if rooted {
        // "hash the identity: doctype and name may contain any separator"
        let identity = (action, root_doctype, root_name)
            .into_bound_py_any(py)?
            .str()?;
        let digest: String = py
            .module("hashlib")?
            .call_method1("sha256", (identity.call_method0("encode")?,))?
            .call_method0("hexdigest")?
            .extract()?;
        args.set_item("job_id", format!("linked_docs_{}", &digest[..16]))?;
        args.set_item("deduplicate", true)?;
    }
    f.getattr("enqueue")?.call(
        (here(py, "process_linked_docs_in_background")?,),
        Some(&args),
    )?;
    let out = PyDict::new(py);
    out.set_item("queued", true)?;
    Ok(out.into_any())
}

/// `process_linked_docs_in_background(docs, action, root=None, discover=False,
/// ignore_doctypes_on_cancel_all=None)` (linked_with.py:607-639).
#[pyfunction]
fn linked_with_process_linked_docs_in_background(
    py: Python<'_>,
    docs: Bound<'_, PyAny>,
    action: Bound<'_, PyAny>,
    root: Bound<'_, PyAny>,
    discover: Bound<'_, PyAny>,
    ignore_doctypes_on_cancel_all: Bound<'_, PyAny>,
) -> PyResult<()> {
    if !db(py)?
        .call_method1("get_value", ("User", session_user(py)?, "enabled"))?
        .is_truthy()?
    {
        // "the initiating account was disabled after this job was queued"
        return Ok(());
    }
    let cancel = action.eq("cancel")?;
    let mut docs = docs;
    if root.is_truthy()? {
        let (dt, name) = (root.get_item(0)?, root.get_item(1)?);
        docs = if discover.is_truthy()? && cancel {
            here(py, "collect_cancellation_blockers")?
                .call1((&dt, &name, &ignore_doctypes_on_cancel_all))?
                .get_item(0)?
        } else if discover.is_truthy()? {
            here(py, "collect_deletion_blockers")?
                .call1((&dt, &name))?
                .get_item(0)?
        } else {
            here(py, "keep_currently_linked")?.call1((
                docs,
                &action,
                &dt,
                &name,
                &ignore_doctypes_on_cancel_all,
            ))?
        };
        docs = with_last(py, &docs, doc_key(py, &dt, &name)?)?;
    }
    let process = here(
        py,
        if cancel {
            "cancel_linked_doc"
        } else {
            "delete_linked_doc"
        },
    )?;
    let counts = here(py, "capture_pending_side_effects")?.call0()?;
    let save_point = "linked_docs_job";
    db(py)?.call_method1("savepoint", (save_point,))?;
    let mut error = none(py);
    if let Err(e) = here(py, "process_linked_docs_in_dependency_order")?.call1((&docs, process)) {
        if deferrable(py, &e)? {
            db(py)?.call_method(
                "rollback",
                (),
                Some(&kw(py, &[("save_point", s(py, save_point))])?),
            )?;
            here(py, "discard_side_effects_since")?.call1((counts,))?;
        } else if is_exc(py, &e, "QueryDeadlockError")? {
            // "the database has already discarded the whole transaction, savepoint included"
            db(py)?.call_method0("rollback")?;
        } else {
            return Err(e);
        }
        error = e.value(py).clone().into_any();
    }
    let message = here(py, "linked_docs_job_message")?.call1((action, docs.len()?, error))?;
    here(py, "notify_linked_docs_processed")?.call1((message,))?;
    Ok(())
}

/// `linked_docs_job_message(action, count, error=None)` (linked_with.py:642-649).
#[pyfunction]
fn linked_with_job_message<'py>(
    py: Python<'py>,
    action: Bound<'py, PyAny>,
    count: Bound<'py, PyAny>,
    error: Bound<'py, PyAny>,
) -> R<'py> {
    let messages = PyDict::new(py);
    messages.set_item(
        "cancel",
        (
            tr(py, "Cancelled {0} linked documents.")?,
            tr(py, "Could not cancel {0} linked documents: {1}")?,
        ),
    )?;
    messages.set_item(
        "delete",
        (
            tr(py, "Deleted {0} linked documents.")?,
            tr(py, "Could not delete {0} linked documents: {1}")?,
        ),
    )?;
    let texts = messages.as_any().get_item(action)?;
    if error.is_truthy()? {
        texts.get_item(1)?.call_method1("format", (count, error))
    } else {
        texts.get_item(0)?.call_method1("format", (count,))
    }
}

/// `notify_linked_docs_processed(message)` (linked_with.py:652-659).
#[pyfunction]
fn linked_with_notify_processed(py: Python<'_>, message: Bound<'_, PyAny>) -> PyResult<()> {
    let payload = PyDict::new(py);
    payload.set_item("message", &message)?;
    payload.set_item("alert", true)?;
    let user = session_user(py)?;
    frappe(py)?.getattr("publish_realtime")?.call(
        ("msgprint", payload),
        Some(&kw(
            py,
            &[("user", user.clone()), ("after_commit", b(py, true))],
        )?),
    )?;
    let doc = PyDict::new(py);
    doc.set_item("type", "Alert")?;
    doc.set_item("subject", message)?;
    mattr(
        py,
        "frappe.desk.doctype.notification_log.notification_log",
        "enqueue_create_notification",
    )?
    .call1((PyList::new(py, [user])?, doc))?;
    Ok(())
}

/// `deduplicated(docs)` (linked_with.py:662-671).
#[pyfunction]
fn linked_with_deduplicated<'py>(py: Python<'py>, docs: Bound<'py, PyAny>) -> R<'py> {
    let seen = pyo3::types::PySet::empty(py)?;
    let unique = PyList::empty(py);
    for doc in docs.try_iter()? {
        let doc = doc?;
        let key = (get(&doc, "doctype")?, get(&doc, "name")?).into_bound_py_any(py)?;
        if !seen.contains(&key)? {
            seen.add(key)?;
            unique.append(doc)?;
        }
    }
    Ok(unique.into_any())
}

/// `except DEFERRABLE_ERRORS` (linked_with.py:631, 676, 699).
fn deferrable(py: Python<'_>, e: &PyErr) -> PyResult<bool> {
    e.value(py).is_instance(&here(py, "DEFERRABLE_ERRORS")?)
}

/// `process_linked_docs_in_dependency_order(docs, process, progress_title=None)`
/// (linked_with.py:679-713): each document in its own savepoint; a blocked one waits for the next
/// pass, until a pass gets nowhere.
#[pyfunction]
fn linked_with_process_in_dependency_order(
    py: Python<'_>,
    docs: Bound<'_, PyAny>,
    process: Bound<'_, PyAny>,
    progress_title: Bound<'_, PyAny>,
) -> PyResult<()> {
    let total = docs.len()?;
    let mut processed = 0usize;
    let save_point = "process_linked_doc";
    let mut mark_processed = || -> PyResult<()> {
        processed += 1;
        if progress_title.is_truthy()? {
            frappe(py)?.getattr("publish_progress")?.call(
                (),
                Some(&kw(
                    py,
                    &[
                        (
                            "percent",
                            (processed as f64 / total as f64 * 100.0).into_bound_py_any(py)?,
                        ),
                        ("title", progress_title.clone()),
                    ],
                )?),
            )?;
        }
        Ok(())
    };
    let mut docs: Vec<Bound<'_, PyAny>> = docs.try_iter()?.collect::<PyResult<_>>()?;
    while !docs.is_empty() {
        let mut deferred = Vec::new();
        for doc in &docs {
            let counts = here(py, "capture_pending_side_effects")?.call0()?;
            db(py)?.call_method1("savepoint", (save_point,))?;
            match process.call1((doc,)) {
                Ok(_) => {}
                Err(e) if deferrable(py, &e)? => {
                    // "hooks ran before the failing check; undo their writes and side effects"
                    db(py)?.call_method(
                        "rollback",
                        (),
                        Some(&kw(py, &[("save_point", s(py, save_point))])?),
                    )?;
                    here(py, "discard_side_effects_since")?.call1((counts,))?;
                    deferred.push(doc.clone());
                    continue;
                }
                Err(e) => return Err(e),
            }
            db(py)?.call_method1("release_savepoint", (save_point,))?;
            mark_processed()?;
        }
        if deferred.len() == docs.len() {
            // "surface the blocker's error; a success means the block was transient"
            process.call1((&deferred[0],))?;
            mark_processed()?;
            deferred.remove(0);
        }
        docs = deferred;
    }
    Ok(())
}

/// The queues of `frappe.db` a savepoint cannot restore, in stock's order.
const DB_QUEUES: [&str; 4] = [
    "before_commit",
    "after_commit",
    "before_rollback",
    "after_rollback",
];

/// `capture_pending_side_effects()` (linked_with.py:716-727).
#[pyfunction]
fn linked_with_capture_side_effects(py: Python<'_>) -> R<'_> {
    let loc = local(py)?;
    let counts = PyDict::new(py);
    counts.set_item("message_log", to(py, "list", &loc.getattr("message_log")?)?)?;
    let saving = get(&loc.getattr("flags")?, "currently_saving")?;
    counts.set_item(
        "currently_saving",
        to(py, "list", &or_empty_list(py, saving)?)?,
    )?;
    let database = db(py)?;
    for queue in DB_QUEUES {
        counts.set_item(queue, database.getattr(queue)?.len()?)?;
    }
    match loc.getattr_opt("_realtime_log")? {
        Some(log) => counts.set_item("realtime_log", log.len()?)?,
        None => counts.set_item("realtime_log", none(py))?,
    }
    let webhooks = match loc.getattr_opt("_webhook_queue")? {
        Some(q) if q.is_truthy()? => q.len()?,
        _ => 0,
    };
    counts.set_item("webhook_queue", webhooks)?;
    Ok(counts.into_any())
}

/// `x[:n]`.
fn head<'py>(py: Python<'py>, x: &Bound<'py, PyAny>, n: Bound<'py, PyAny>) -> R<'py> {
    x.get_item(builtin(py, "slice")?.call1((n,))?)
}

/// `discard_side_effects_since(counts)` (linked_with.py:730-752): the rollback callbacks a
/// rolled-back attempt queued are run, the others dropped.
#[pyfunction]
fn linked_with_discard_side_effects(py: Python<'_>, counts: Bound<'_, PyAny>) -> PyResult<()> {
    let loc = local(py)?;
    loc.setattr("message_log", counts.get_item("message_log")?)?;
    loc.getattr("flags")?
        .setattr("currently_saving", counts.get_item("currently_saving")?)?;
    let database = db(py)?;
    for queue in ["before_commit", "after_commit"] {
        database
            .getattr(queue)?
            .call_method1("truncate", (counts.get_item(queue)?,))?;
    }
    let mut callbacks = Vec::new();
    for queue in ["before_rollback", "after_rollback"] {
        for callback in database
            .getattr(queue)?
            .call_method1("cut", (counts.get_item(queue)?,))?
            .try_iter()?
        {
            callbacks.push(callback?);
        }
    }
    for callback in callbacks {
        callback.call0()?;
    }
    if let Some(log) = loc.getattr_opt("_realtime_log")? {
        let count = counts.get_item("realtime_log")?;
        if count.is_none() {
            // "its flush hook was truncated above; drop the log so it re-registers"
            loc.delattr("_realtime_log")?;
        } else {
            loc.setattr("_realtime_log", head(py, &log, count)?)?;
        }
    }
    if let Some(queue) = loc.getattr_opt("_webhook_queue")? {
        if queue.is_truthy()? {
            loc.setattr(
                "_webhook_queue",
                head(py, &queue, counts.get_item("webhook_queue")?)?,
            )?;
        }
    }
    Ok(())
}

/// `validate_linked_doc(docinfo, ignore_doctypes_on_cancel_all=None)` (linked_with.py:755-783).
#[pyfunction]
fn linked_with_validate_linked_doc(
    py: Python<'_>,
    docinfo: Bound<'_, PyAny>,
    ignore_doctypes_on_cancel_all: Bound<'_, PyAny>,
) -> PyResult<bool> {
    let doctype = get(&docinfo, "doctype")?;
    if or_empty_list(py, ignore_doctypes_on_cancel_all)?.contains(&doctype)? {
        return Ok(false);
    }
    if !frappe(py)?
        .getattr("get_meta")?
        .call1((&doctype,))?
        .getattr("is_submittable")?
        .is_truthy()?
    {
        return Ok(false);
    }
    if !get(&docinfo, "docstatus")?.eq(1)? {
        return Ok(false);
    }
    Ok(!here(py, "get_exempted_doctypes")?
        .call0()?
        .contains(doctype)?)
}

/// `get_exempted_doctypes()` (linked_with.py:786-788).
#[pyfunction]
fn linked_with_get_exempted_doctypes(py: Python<'_>) -> R<'_> {
    let hook = frappe(py)?
        .getattr("get_hooks")?
        .call1(("auto_cancel_exempted_doctypes",))?;
    to(py, "list", &hook)
}

// ---- the "Linked With" listing -------------------------------------------------------------------

/// `get_linked_docs(doctype, name, linkinfo=None)` (linked_with.py:791-907).
#[pyfunction]
fn linked_with_get_linked_docs<'py>(
    py: Python<'py>,
    doctype: Bound<'py, PyAny>,
    name: Bound<'py, PyAny>,
    linkinfo: Bound<'py, PyAny>,
) -> R<'py> {
    let f = frappe(py)?;
    let linkinfo = if linkinfo.is_instance_of::<pyo3::types::PyString>() {
        py.module("json")?.call_method1("loads", (linkinfo,))?
    } else {
        linkinfo
    };
    let results = PyDict::new(py);
    if !linkinfo.is_truthy()? {
        return Ok(results.into_any());
    }
    let get_meta = f.getattr("get_meta")?;
    let is_table = get_meta
        .call1((&doctype,))?
        .getattr("istable")?
        .is_truthy()?;
    let equals = |dt: &Bound<'py, PyAny>, field: Bound<'py, PyAny>, value: &Bound<'py, PyAny>| {
        list(py, [dt.clone(), field, s(py, "="), value.clone()])
    };
    for (linked_doctype, context) in items(&linkinfo)? {
        let meta = get_meta.call1((&linked_doctype,))?;
        if meta.getattr("issingle")?.is_truthy()? {
            continue;
        }
        let permitted = f
            .getattr("has_permission")?
            .call1((&linked_doctype,))?
            .is_truthy()?;
        let mut filters = PyList::empty(py).into_any();
        let or_filters = PyList::empty(py);
        let context_filters = get(&context, "filters")?;
        let child_doctype = get(&context, "child_doctype")?;
        let fieldnames = get(&context, "fieldname")?;
        if context_filters.is_truthy()? {
            filters = context_filters;
        } else if get(&context, "get_parent")?.is_truthy()? {
            if !is_table {
                continue;
            }
            let parent = db(py)?.call_method(
                "get_value",
                (&doctype, &name, strs(py, &["parenttype", "parent"])?),
                Some(&kw(
                    py,
                    &[("as_dict", b(py, true)), ("order_by", none(py))],
                )?),
            )?;
            if !parent.is_truthy()? || !parent.getattr("parenttype")?.eq(&linked_doctype)? {
                continue;
            }
            filters = list(
                py,
                [equals(
                    &linked_doctype,
                    s(py, "name"),
                    &parent.getattr("parent")?,
                )?],
            )?;
        } else if child_doctype.is_truthy()? {
            let mut child_links = get(&context, "child_links")?;
            if !child_links.is_truthy()? {
                let only = PyDict::new(py);
                only.set_item("child_doctype", &child_doctype)?;
                only.set_item("fieldname", context.get_item("fieldname")?)?;
                child_links = list(py, [only.into_any()])?;
            }
            for link in child_links.try_iter()? {
                let link = link?;
                let child = link.get_item("child_doctype")?;
                for fieldname in link.get_item("fieldname")?.try_iter()? {
                    or_filters.append(equals(&child, fieldname?, &name)?)?;
                }
            }
            let type_field = get(&context, "doctype_fieldname")?;
            if type_field.is_truthy()? {
                filters.call_method1("append", (equals(&child_doctype, type_field, &doctype)?,))?;
            }
        } else if fieldnames.is_truthy()? {
            let fieldnames = if fieldnames.is_instance_of::<pyo3::types::PyString>() {
                list(py, [fieldnames])?
            } else {
                fieldnames
            };
            for fieldname in fieldnames.try_iter()? {
                or_filters.append(equals(&linked_doctype, fieldname?, &name)?)?;
            }
            let type_field = get(&context, "doctype_fieldname")?;
            if type_field.is_truthy()? {
                filters
                    .call_method1("append", (equals(&linked_doctype, type_field, &doctype)?,))?;
            }
            // "check for child table that no one links to"
            if meta.getattr("istable")?.is_truthy()? {
                let exists = db(py)?.getattr("exists")?;
                let used = PyDict::new(py);
                used.set_item("options", &linked_doctype)?;
                if !exists.call1(("DocField", used))?.is_truthy()? {
                    let child = PyDict::new(py);
                    child.set_item("parenttype", &doctype)?;
                    child.set_item("parent", &name)?;
                    if !exists.call1((&linked_doctype, child))?.is_truthy()? {
                        continue;
                    }
                }
            }
        }
        let total = f
            .getattr("get_all")?
            .call(
                (&linked_doctype,),
                Some(&kw(
                    py,
                    &[
                        ("filters", filters.clone()),
                        ("or_filters", or_filters.clone().into_any()),
                        ("fields", strs(py, &["name"])?),
                        ("order_by", none(py)),
                    ],
                )?),
            )?
            .len()?;
        if total == 0 {
            continue;
        }
        let mut docs = PyList::empty(py).into_any();
        if permitted {
            let hidden = PyList::new(py, ["Image", "HTML", "Button"])?;
            hidden.call_method1("extend", (table_fields(py)?,))?;
            let shown = PyDict::new(py);
            shown.set_item("in_list_view", 1)?;
            shown.set_item(
                "fieldtype",
                ("not in", hidden.to_tuple()).into_bound_py_any(py)?,
            )?;
            let fields = PyList::empty(py);
            for df in meta.call_method1("get", ("fields", shown))?.try_iter()? {
                fields.append(df?.getattr("fieldname")?)?;
            }
            fields.call_method1("extend", (strs(py, &["name", "modified", "docstatus"])?,))?;
            let extra = get(&context, "add_fields")?;
            if extra.is_truthy()? {
                fields.call_method1("extend", (extra,))?;
            }
            let stripped = PyList::empty(py);
            for field in fields.iter() {
                if field.is_truthy()? {
                    stripped.append(field.call_method0("strip")?)?;
                }
            }
            let found = f.getattr("get_list")?.call(
                (),
                Some(&kw(
                    py,
                    &[
                        ("doctype", linked_doctype.clone()),
                        ("fields", stripped.into_any()),
                        ("filters", filters),
                        ("or_filters", or_filters.into_any()),
                        ("distinct", b(py, true)),
                        ("order_by", none(py)),
                    ],
                )?),
            )?;
            docs = or_empty_list(py, found)?;
        }
        let row = PyDict::new(py);
        row.set_item("docs", &docs)?;
        row.set_item("hidden_count", total as i64 - docs.len()? as i64)?;
        results.set_item(linked_doctype, row)?;
    }
    Ok(results.into_any())
}

/// `get(doctype, docname)` (linked_with.py:910-914).
#[pyfunction]
fn linked_with_get<'py>(
    py: Python<'py>,
    doctype: Bound<'py, PyAny>,
    docname: Bound<'py, PyAny>,
) -> R<'py> {
    has_permission_or_throw(py, &doctype, &docname)?;
    let linked = here(py, "get_linked_doctypes")?
        .call((), Some(&kw(py, &[("doctype", doctype.clone())])?))?;
    here(py, "get_linked_docs")?.call(
        (),
        Some(&kw(
            py,
            &[
                ("doctype", doctype),
                ("name", docname),
                ("linkinfo", linked),
            ],
        )?),
    )
}

/// `get_linked_doctypes(doctype, without_ignore_user_permissions_enabled=False)`
/// (linked_with.py:917-936): the static links through stock's shared hashes (decision 0005), the
/// dynamic ones read each time.
#[pyfunction]
fn linked_with_get_linked_doctypes<'py>(
    py: Python<'py>,
    doctype: Bound<'py, PyAny>,
    without_ignore_user_permissions_enabled: Bound<'py, PyAny>,
) -> R<'py> {
    let without = without_ignore_user_permissions_enabled.is_truthy()?;
    let key = if without {
        "linked_doctypes_without_ignore_user_permissions_enabled"
    } else {
        "linked_doctypes"
    };
    let field: String = doctype.extract()?;
    let linked = match crate::cache::hget(py, key, &field)? {
        Some(v) if !v.is_none() => v,
        _ => {
            let compute = here(py, "_get_linked_doctypes")?;
            let v = if without {
                compute.call1((&doctype, &without_ignore_user_permissions_enabled))?
            } else {
                compute.call1((&doctype,))?
            };
            crate::cache::hset(py, key, &field, &v)?;
            v
        }
    };
    let dynamic = here(py, "get_dynamic_linked_fields")?
        .call1((&doctype, &without_ignore_user_permissions_enabled))?;
    linked.bitor(here(py, "remove_excluded_doctypes")?.call1((dynamic,))?)
}

/// `_get_linked_doctypes(doctype, without_ignore_user_permissions_enabled=False)`
/// (linked_with.py:939-950).
#[pyfunction]
fn linked_with_compute_linked_doctypes<'py>(
    py: Python<'py>,
    doctype: Bound<'py, PyAny>,
    without_ignore_user_permissions_enabled: Bound<'py, PyAny>,
) -> R<'py> {
    let ret = PyDict::new(py);
    let linked = here(py, "get_linked_fields")?
        .call1((&doctype, &without_ignore_user_permissions_enabled))?;
    ret.call_method1("update", (linked,))?;
    let parents = here(py, "get_parent_doctypes")?.call1((
        PyList::new(py, [&doctype])?,
        &without_ignore_user_permissions_enabled,
    ))?;
    for dt in parents.get_item(&doctype)?.try_iter()? {
        let dt = dt?;
        if !ret.contains(&dt)? {
            let entry = PyDict::new(py);
            entry.set_item("get_parent", true)?;
            ret.set_item(dt, entry)?;
        }
    }
    here(py, "remove_excluded_doctypes")?.call1((ret,))
}

/// `remove_excluded_doctypes(linked_doctypes)` (linked_with.py:972-993): a DocType whose module
/// sets `exclude_from_linked_with` is taken out; one whose module does not import stays.
#[pyfunction]
fn linked_with_remove_excluded_doctypes<'py>(
    py: Python<'py>,
    linked_doctypes: Bound<'py, PyAny>,
) -> R<'py> {
    let names = to(py, "list", &linked_doctypes)?;
    let custom_rows = frappe(py)?.getattr("get_all")?.call(
        (),
        Some(&kw(
            py,
            &[
                ("doctype", s(py, "DocType")),
                (
                    "filters",
                    list(
                        py,
                        [
                            cond(py, "custom", "=", 1.into_bound_py_any(py)?)?,
                            cond(py, "name", "in", names.clone())?,
                        ],
                    )?,
                ),
                ("as_list", b(py, true)),
            ],
        )?),
    )?;
    let custom = PyList::empty(py);
    for row in custom_rows.try_iter()? {
        custom.append(row?.get_item(0)?)?;
    }
    for dt in names.try_iter()? {
        let dt = dt?;
        if custom.contains(&dt)? {
            continue;
        }
        let excluded = match here(py, "load_doctype_module")?.call1((&dt,)) {
            Ok(module) => match module.getattr_opt("exclude_from_linked_with") {
                Ok(Some(v)) => v.is_truthy()?,
                Ok(None) => false,
                // A module built in part: its `__getattr__` refuses the names it has not built.
                Err(e) if e.is_instance_of::<PyNotImplementedError>(py) => {
                    EXCLUDED_FRAPPE_DOCTYPES.contains(&dt.extract::<String>()?.as_str())
                }
                Err(e) => return Err(e),
            },
            Err(e)
                if e.is_instance_of::<PyImportError>(py) || e.is_instance_of::<PyKeyError>(py) =>
            {
                continue
            }
            // A module of Frappe's own that RFrappe has not built (`load_doctype_module` below).
            Err(e) if e.is_instance_of::<PyNotImplementedError>(py) => {
                EXCLUDED_FRAPPE_DOCTYPES.contains(&dt.extract::<String>()?.as_str())
            }
            Err(e) => return Err(e),
        };
        if excluded {
            linked_doctypes.del_item(dt)?;
        }
    }
    Ok(linked_doctypes)
}

/// `get_linked_fields(doctype, without_ignore_user_permissions_enabled=False)`
/// (linked_with.py:996-1048).
#[pyfunction]
fn linked_with_get_linked_fields<'py>(
    py: Python<'py>,
    doctype: Bound<'py, PyAny>,
    without_ignore_user_permissions_enabled: Bound<'py, PyAny>,
) -> R<'py> {
    let without = without_ignore_user_permissions_enabled.is_truthy()?;
    let one = 1.into_bound_py_any(py)?;
    let filters = list(
        py,
        [
            cond(py, "fieldtype", "=", s(py, "Link"))?,
            cond(py, "options", "=", doctype)?,
        ],
    )?;
    if without {
        filters.call_method1(
            "append",
            (cond(py, "ignore_user_permissions", "!=", one.clone())?,),
        )?;
    }
    let found = get_all(
        py,
        "DocField",
        &[
            ("fields", strs(py, &["parent", "fieldname"])?),
            ("filters", filters.clone()),
            ("as_list", one.clone()),
        ],
    )?;
    let links_dict = default_dict(py)?;
    let mut any = false;
    let mut add = |parent: Bound<'py, PyAny>, fieldname: Bound<'py, PyAny>| -> PyResult<()> {
        any = true;
        links_dict
            .get_item(parent)?
            .call_method1("append", (fieldname,))?;
        Ok(())
    };
    for link in found.try_iter()? {
        let link = link?;
        add(link.get_item(0)?, link.get_item(1)?)?;
    }
    let custom = here(py, "get_custom_fields_of_existing_doctypes")?.call(
        (filters,),
        Some(&kw(
            py,
            &[("fields", strs(py, &["dt as parent", "fieldname"])?)],
        )?),
    )?;
    for row in custom.try_iter()? {
        let row = row?;
        add(row.getattr("parent")?, row.getattr("fieldname")?)?;
    }
    let ret = PyDict::new(py);
    if !any {
        return Ok(ret.into_any());
    }
    for (name, fieldnames) in items(&links_dict)? {
        let entry = PyDict::new(py);
        entry.set_item("fieldname", fieldnames)?;
        ret.set_item(name, entry)?;
    }
    let tables = get_all(
        py,
        "DocType",
        &[(
            "filters",
            list(
                py,
                [
                    cond(py, "istable", "=", s(py, "1"))?,
                    cond(py, "is_virtual", "=", s(py, "0"))?,
                    cond(py, "name", "in", to(py, "tuple", &links_dict)?)?,
                ],
            )?,
        )],
    )?;
    let mut table_names = Vec::new();
    for table in tables.try_iter()? {
        table_names.push(table?.getattr("name")?);
    }
    let child_filters = list(
        py,
        [
            cond(py, "fieldtype", "in", table_fields(py)?)?,
            cond(
                py,
                "options",
                "in",
                PyTuple::new(py, table_names)?.into_any(),
            )?,
        ],
    )?;
    if without {
        child_filters.call_method1(
            "append",
            (cond(py, "ignore_user_permissions", "!=", one.clone())?,),
        )?;
    }
    let parents = get_all(
        py,
        "DocField",
        &[
            ("fields", strs(py, &["parent", "options"])?),
            ("filters", child_filters),
            ("as_list", one),
        ],
    )?;
    for row in parents.try_iter()? {
        let row = row?;
        let (parent, options) = (row.get_item(0)?, row.get_item(1)?);
        let child_link = PyDict::new(py);
        child_link.set_item("child_doctype", &options)?;
        child_link.set_item("fieldname", links_dict.get_item(&options)?)?;
        match ret.get_item(&parent)? {
            Some(entry) if entry.contains("child_doctype")? => {
                // "parent links to doctype through more than one child table"
                if !entry.contains("child_links")? {
                    let first = to(py, "dict", &entry)?;
                    entry.set_item("child_links", list(py, [first])?)?;
                }
                entry
                    .get_item("child_links")?
                    .call_method1("append", (child_link,))?;
            }
            _ => ret.set_item(&parent, child_link)?,
        }
        ret.call_method1("pop", (options, none(py)))?;
    }
    let is_virtual = PyDict::new(py);
    is_virtual.set_item("is_virtual", 1)?;
    let virtual_doctypes = frappe(py)?.getattr("get_all")?.call(
        ("DocType", is_virtual),
        Some(&kw(py, &[("pluck", s(py, "name"))])?),
    )?;
    for dt in virtual_doctypes.try_iter()? {
        ret.call_method1("pop", (dt?, none(py)))?;
    }
    Ok(ret.into_any())
}

/// `get_custom_fields_of_existing_doctypes(filters, fields)` (linked_with.py:1051-1060).
#[pyfunction]
fn linked_with_get_custom_fields_of_existing_doctypes<'py>(
    py: Python<'py>,
    filters: Bound<'py, PyAny>,
    fields: Bound<'py, PyAny>,
) -> R<'py> {
    let rows = get_all(
        py,
        "Custom Field",
        &[("filters", filters), ("fields", fields)],
    )?;
    if !rows.is_truthy()? {
        return Ok(rows);
    }
    let parents = pyo3::types::PySet::empty(py)?;
    for row in rows.try_iter()? {
        parents.add(row?.getattr("parent")?)?;
    }
    let filters = PyDict::new(py);
    filters.set_item("name", ("in", parents))?;
    let existing = get_all(
        py,
        "DocType",
        &[("filters", filters.into_any()), ("pluck", s(py, "name"))],
    )?;
    let existing = to(py, "set", &existing)?;
    let kept = PyList::empty(py);
    for row in rows.try_iter()? {
        let row = row?;
        if existing.contains(row.getattr("parent")?)? {
            kept.append(row)?;
        }
    }
    Ok(kept.into_any())
}

/// `get_dynamic_linked_fields(doctype, without_ignore_user_permissions_enabled=False)`
/// (linked_with.py:1063-1085).
#[pyfunction]
fn linked_with_get_dynamic_linked_fields<'py>(
    py: Python<'py>,
    doctype: Bound<'py, PyAny>,
    without_ignore_user_permissions_enabled: Bound<'py, PyAny>,
) -> R<'py> {
    let without = without_ignore_user_permissions_enabled.is_truthy()?;
    let get_meta = frappe(py)?.getattr("get_meta")?;
    let linked = here(py, "get_dynamic_link_map")?
        .call0()?
        .call_method1("get", (doctype, PyList::empty(py)))?;
    let mut fields = Vec::new();
    let children = pyo3::types::PySet::empty(py)?;
    for df in linked.try_iter()? {
        let df = df?;
        let meta = get_meta.call1((df.getattr("parent")?,))?;
        if meta.getattr("issingle")?.is_truthy()? {
            continue;
        }
        if without
            && meta
                .call_method1("get_field", (df.getattr("fieldname")?,))?
                .getattr("ignore_user_permissions")?
                .is_truthy()?
        {
            continue;
        }
        let is_child = meta.getattr("istable")?.is_truthy()?;
        if is_child {
            children.add(df.getattr("parent")?)?;
        }
        fields.push((df, is_child));
    }
    let parents = here(py, "get_parent_doctypes")?
        .call1((children, &without_ignore_user_permissions_enabled))?;
    let ret = PyDict::new(py);
    for (df, is_child) in fields {
        let parent = df.getattr("parent")?;
        let link = |child: bool| -> PyResult<Bound<'py, PyDict>> {
            let link = PyDict::new(py);
            if child {
                link.set_item("child_doctype", &parent)?;
            }
            link.set_item("fieldname", PyList::new(py, [df.getattr("fieldname")?])?)?;
            link.set_item("doctype_fieldname", df.getattr("options")?)?;
            Ok(link)
        };
        if is_child {
            for parenttype in parents.get_item(&parent)?.try_iter()? {
                ret.set_item(parenttype?, link(true)?)?;
            }
        } else {
            ret.set_item(&parent, link(false)?)?;
        }
    }
    Ok(ret.into_any())
}

// ---- frappe.modules ------------------------------------------------------------------------------

/// `get_doc_module(module, doctype, name)` (modules/utils.py:46-54).
#[pyfunction]
fn modules_get_doc_module<'py>(
    py: Python<'py>,
    module: Bound<'py, PyAny>,
    doctype: Bound<'py, PyAny>,
    name: Bound<'py, PyAny>,
) -> R<'py> {
    let scrub = mattr(py, MODULES, "scrub")?;
    let scrubbed =
        |v: &Bound<'py, PyAny>| -> PyResult<String> { Ok(scrub.call1((v,))?.str()?.to_string()) };
    let app = local(py)?
        .getattr("module_app")?
        .get_item(scrub.call1((&module,))?)?;
    let (doctype, module, name) = (scrubbed(&doctype)?, scrubbed(&module)?, scrubbed(&name)?);
    let path = format!("{}.{module}.{doctype}.{name}.{name}", app.str()?);
    frappe(py)?.getattr("get_module")?.call1((path,))
}

/// `get_doc_path(module, doctype, name)` (modules/utils.py:262-268): refuses a name that leaves
/// the module's folder.
#[pyfunction]
fn modules_get_doc_path<'py>(
    py: Python<'py>,
    module: Bound<'py, PyAny>,
    doctype: Bound<'py, PyAny>,
    name: Bound<'py, PyAny>,
) -> R<'py> {
    let path_class = py.module("pathlib")?.getattr("Path")?;
    let module_path =
        path_class.call1((mattr(py, MODULES, "get_module_path")?.call1((&module,))?,))?;
    let parts = mattr(py, MODULES, "scrub_dt_dn")?.call1((doctype, name))?;
    let below = path_class.call1(parts.cast_into::<PyTuple>()?)?;
    let path = module_path.div(below)?;
    let inside = path
        .call_method0("resolve")?
        .call_method1("is_relative_to", (module_path.call_method0("resolve")?,))?;
    if !inside.is_truthy()? {
        let msg =
            tr(py, "Path {0} is not within module {1}")?.call_method1("format", (path, module))?;
        return Err(PyValueError::new_err(msg.unbind()));
    }
    path.call_method0("resolve")
}

/// `get_doctype_module(doctype)` (modules/utils.py:293-303).
#[pyfunction]
fn modules_get_doctype_module<'py>(py: Python<'py>, doctype: Bound<'py, PyAny>) -> R<'py> {
    crate::desk_assign::get_doctype_module(py, &doctype)
}

/// `get_module_app(module)` (modules/utils.py:335-339).
#[pyfunction]
fn modules_get_module_app<'py>(py: Python<'py>, module: Bound<'py, PyAny>) -> R<'py> {
    crate::desk_assign::get_module_app(py, &module)
}

/// `get_doctype_app_map()` (modules/utils.py:342-352).
#[pyfunction]
fn modules_get_doctype_app_map(py: Python<'_>) -> R<'_> {
    let qb = frappe(py)?.getattr("qb")?;
    let doctype = qb.call_method1("DocType", ("DocType",))?;
    let module = qb.call_method1("DocType", ("Module Def",))?;
    let rows = qb
        .call_method1("from_", (&doctype,))?
        .call_method1("left_join", (&module,))?
        .call_method1(
            "on",
            (doctype
                .getattr("module")?
                .rich_compare(module.getattr("name")?, CompareOp::Eq)?,),
        )?
        .call_method1(
            "select",
            (doctype.getattr("name")?, module.getattr("app_name")?),
        )?
        .run_query()?;
    to(py, "dict", &rows)
}

/// `get_app_publisher(module)` (modules/utils.py:355-359).
#[pyfunction]
fn modules_get_app_publisher<'py>(py: Python<'py>, module: Bound<'py, PyAny>) -> R<'py> {
    let app = mattr(py, MODULES, "get_module_app")?.call1((&module,))?;
    if !app.is_truthy()? {
        let msg = tr(py, "App not found for module: {0}")?.call_method1("format", (module,))?;
        return Err(throw(py, &msg, None, None));
    }
    frappe(py)?
        .getattr("get_hooks")?
        .call(
            (),
            Some(&kw(
                py,
                &[("hook", s(py, "app_publisher")), ("app_name", app)],
            )?),
        )?
        .get_item(0)
}

/// `load_doctype_module(doctype, module=None, prefix="", suffix="")` (modules/utils.py:306-325).
/// A module of Frappe's own that RFrappe has not built raises NotImplementedError where stock
/// would import it.
#[pyfunction]
fn modules_load_doctype_module<'py>(
    py: Python<'py>,
    doctype: Bound<'py, PyAny>,
    module: Bound<'py, PyAny>,
    prefix: Bound<'py, PyAny>,
    suffix: Bound<'py, PyAny>,
) -> R<'py> {
    let module = if module.is_truthy()? {
        module
    } else {
        mattr(py, MODULES, "get_doctype_module")?.call1((&doctype,))?
    };
    let app = mattr(py, MODULES, "get_module_app")?.call1((&module,))?;
    let key = (&app, &doctype, &prefix, &suffix).into_bound_py_any(py)?;
    let module_name =
        mattr(py, MODULES, "get_module_name")?.call1((&doctype, module, prefix, suffix, &app))?;
    let loaded = mattr(py, MODULES, "doctype_python_modules")?;
    if !loaded.contains(&key)? {
        let found = match frappe(py)?.getattr("get_module")?.call1((&module_name,)) {
            Ok(m) => m,
            Err(e) if e.is_instance_of::<PyImportError>(py) => {
                if app.eq("frappe")? {
                    return Err(PyNotImplementedError::new_err(format!(
                        "Frappe's own module {module_name} is not built in RFrappe yet"
                    )));
                }
                let msg = format!(
                    "Module import failed for {doctype}, the DocType you're trying to open might be deleted.\nError: {}",
                    e.value(py).str()?
                );
                let err = PyImportError::new_err(msg);
                err.set_cause(py, Some(e));
                return Err(err);
            }
            Err(e) => return Err(e),
        };
        loaded.set_item(&key, found)?;
    }
    loaded.get_item(key)
}

pub(crate) fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_function(wrap_pyfunction!(
        linked_with_get_submitted_linked_docs,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        linked_with_collect_cancellation_blockers,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(linked_tree_get_all_children, module)?)?;
    module.add_function(wrap_pyfunction!(linked_tree_visit_current_level, module)?)?;
    module.add_function(wrap_pyfunction!(
        linked_tree_get_next_level_children,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        linked_tree_get_doctype_references,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(linked_tree_get_document_sources, module)?)?;
    module.add_function(wrap_pyfunction!(linked_tree_get_link_sources, module)?)?;
    module.add_function(wrap_pyfunction!(
        linked_tree_get_submittable_doctypes,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        linked_with_get_child_tables_of_doctypes,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        linked_with_get_references_across_doctypes,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        linked_with_get_references_by_link_field,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        linked_with_get_references_by_dynamic_link_field,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        linked_with_get_referencing_documents,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        linked_with_cancel_all_linked_docs,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(linked_with_cancel_linked_doc, module)?)?;
    module.add_function(wrap_pyfunction!(
        linked_with_is_cancelled_in_background,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        linked_with_get_linked_docs_to_delete,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        linked_with_collect_deletion_blockers,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        linked_with_delete_all_linked_docs,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(linked_with_keep_currently_linked, module)?)?;
    module.add_function(wrap_pyfunction!(linked_with_delete_linked_doc, module)?)?;
    module.add_function(wrap_pyfunction!(linked_with_enqueue_discovery, module)?)?;
    module.add_function(wrap_pyfunction!(
        linked_with_enqueue_linked_docs_processing,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        linked_with_process_linked_docs_in_background,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(linked_with_job_message, module)?)?;
    module.add_function(wrap_pyfunction!(linked_with_notify_processed, module)?)?;
    module.add_function(wrap_pyfunction!(linked_with_deduplicated, module)?)?;
    module.add_function(wrap_pyfunction!(
        linked_with_process_in_dependency_order,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(linked_with_capture_side_effects, module)?)?;
    module.add_function(wrap_pyfunction!(linked_with_discard_side_effects, module)?)?;
    module.add_function(wrap_pyfunction!(linked_with_validate_linked_doc, module)?)?;
    module.add_function(wrap_pyfunction!(linked_with_get_exempted_doctypes, module)?)?;
    module.add_function(wrap_pyfunction!(linked_with_get_linked_docs, module)?)?;
    module.add_function(wrap_pyfunction!(linked_with_get, module)?)?;
    module.add_function(wrap_pyfunction!(linked_with_get_linked_doctypes, module)?)?;
    module.add_function(wrap_pyfunction!(
        linked_with_compute_linked_doctypes,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        linked_with_remove_excluded_doctypes,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(linked_with_get_linked_fields, module)?)?;
    module.add_function(wrap_pyfunction!(
        linked_with_get_custom_fields_of_existing_doctypes,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        linked_with_get_dynamic_linked_fields,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(modules_load_doctype_module, module)?)?;
    module.add_function(wrap_pyfunction!(modules_get_doc_module, module)?)?;
    module.add_function(wrap_pyfunction!(modules_get_doc_path, module)?)?;
    module.add_function(wrap_pyfunction!(modules_get_doctype_module, module)?)?;
    module.add_function(wrap_pyfunction!(modules_get_module_app, module)?)?;
    module.add_function(wrap_pyfunction!(modules_get_doctype_app_map, module)?)?;
    module.add_function(wrap_pyfunction!(modules_get_app_publisher, module)?)?;
    Ok(())
}
