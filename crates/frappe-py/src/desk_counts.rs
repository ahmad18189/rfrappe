//! BOT-03 batch 5c: `frappe.desk.notifications.get_open_count` and its helpers
//! (frappe:frappe/desk/notifications.py:241-459): how many documents of each kind a form's
//! dashboard links to.
//!
//! The link itself is checked for read permission, the counted documents are not (stock counts
//! with `frappe.get_all`). Every function is looked up on the Python module, as stock calls it.

use crate::desk_assign::{b, db, mattr, none, o};
use crate::utils::{frappe, kw, s, R};
use pyo3::prelude::*;
use pyo3::types::{PyDict, PyList, PyString, PyTuple};

const NOTIFICATIONS: &str = "frappe.desk.notifications";

fn here<'py>(py: Python<'py>, name: &str) -> R<'py> {
    mattr(py, NOTIFICATIONS, name)
}

fn get<'py>(d: &Bound<'py, PyAny>, key: &str) -> R<'py> {
    d.call_method1("get", (key,))
}

/// `d.get(key, {})`.
fn get_dict<'py>(d: &Bound<'py, PyAny>, key: &str) -> R<'py> {
    d.call_method1("get", (key, PyDict::new(d.py())))
}

fn is_statement_timeout(py: Python<'_>, e: &PyErr) -> PyResult<bool> {
    db(py)?
        .call_method1("is_statement_timeout", (e.value(py),))?
        .is_truthy()
}

/// `except Exception`.
fn is_exception(py: Python<'_>, e: &PyErr) -> bool {
    e.is_instance_of::<pyo3::exceptions::PyException>(py)
}

fn no_counts(py: Python<'_>) -> R<'_> {
    let out = PyDict::new(py);
    out.set_item("count", PyList::empty(py))?;
    Ok(out.into_any())
}

/// `get_open_count(doctype, name, items=None)` (notifications.py:241-260).
#[pyfunction]
fn notifications_get_open_count<'py>(
    py: Python<'py>,
    doctype: Bound<'py, PyAny>,
    name: Bound<'py, PyAny>,
    items: Bound<'py, PyAny>,
) -> R<'py> {
    let flags = frappe(py)?.getattr("flags")?;
    if flags.getattr("in_migrate")?.is_truthy()? || flags.getattr("in_install")?.is_truthy()? {
        return no_counts(py);
    }
    let limited = || -> R<'py> {
        let timeout = db(py)?.call_method1("execution_timeout", (1,))?;
        timeout.call_method0("__enter__")?;
        match here(py, "_get_linked_document_counts")?.call1((doctype, name, items)) {
            Ok(counts) => {
                timeout.call_method1("__exit__", (py.None(), py.None(), py.None()))?;
                Ok(counts)
            }
            Err(e) => {
                timeout.call_method1("__exit__", (e.get_type(py), e.value(py), e.traceback(py)))?;
                Err(e)
            }
        }
    };
    match limited() {
        Err(e) if is_exception(py, &e) && is_statement_timeout(py, &e)? => no_counts(py),
        other => other,
    }
}

/// `_get_linked_document_counts(doctype, name, items=None)` (notifications.py:263-311).
#[pyfunction]
fn notifications_get_linked_document_counts<'py>(
    py: Python<'py>,
    doctype: Bound<'py, PyAny>,
    name: Bound<'py, PyAny>,
    items: Bound<'py, PyAny>,
) -> R<'py> {
    let f = frappe(py)?;
    let doc = f.getattr("get_lazy_doc")?.call(
        (&doctype, &name),
        Some(&kw(py, &[("check_permission", b(py, true))])?),
    )?;
    let meta = doc.getattr("meta")?;
    let links = meta.call_method0("get_dashboard_data")?;

    let mut items = items;
    if items.is_none() {
        let all = PyList::empty(py);
        for group in links.getattr("transactions")?.try_iter()? {
            all.call_method1("extend", (get(&group?, "items")?,))?;
        }
        items = all.into_any();
    }
    if !items.is_instance_of::<PyList>() {
        items = mattr(py, "json", "loads")?.call1((items,))?;
    }

    let (external, internal) = (PyList::empty(py), PyList::empty(py));
    let add_external = |d: &Bound<'py, PyAny>| -> PyResult<()> {
        let fieldnames = here(py, "get_external_link_fieldnames")?.call1((d, &links))?;
        for fieldname in fieldnames.try_iter()? {
            external
                .append(here(py, "get_external_links")?.call1((d, &name, &links, fieldname?))?)?;
        }
        Ok(())
    };
    for d in here(py, "unique")?.call1((items,))?.try_iter()? {
        let d = d?;
        let mut link = get_dict(&links, "internal_links")?.call_method1("get", (&d,))?;
        if !link.is_truthy()? {
            link = get_dict(&links, "internal_and_external_links")?.call_method1("get", (&d,))?;
        }
        if !link.is_truthy()? {
            add_external(&d)?;
            continue;
        }
        let data = here(py, "get_internal_links")?.call1((&doc, link, &d))?;
        if data.get_item("count")?.is_truthy()? {
            internal.append(data)?;
        } else if here(py, "has_external_link_field")?
            .call1((&d, &links))?
            .is_truthy()?
        {
            add_external(&d)?;
        } else {
            let zero = PyDict::new(py);
            zero.set_item("doctype", d)?;
            zero.set_item("open_count", 0)?;
            zero.set_item("count", 0)?;
            external.append(zero)?;
        }
    }

    let count = PyDict::new(py);
    count.set_item("external_links_found", external)?;
    count.set_item("internal_links_found", internal)?;
    let out = PyDict::new(py);
    out.set_item("count", count)?;
    if !meta.getattr("custom")?.is_truthy()? {
        if let Some(get_timeline_data) = timeline_function(py, &doctype)? {
            out.set_item("timeline_data", get_timeline_data.call1((&doctype, &name))?)?;
        }
    }
    Ok(out.into_any())
}

/// `get_timeline_data` of the DocType's module, if it has one (notifications.py:306-309). None of
/// Frappe's own DocTypes has one, so a module of Frappe's that RFrappe has not built, or has built
/// in part, answers as stock's does.
fn timeline_function<'py>(
    py: Python<'py>,
    doctype: &Bound<'py, PyAny>,
) -> PyResult<Option<Bound<'py, PyAny>>> {
    let found = frappe(py)?
        .getattr("get_meta_module")?
        .call1((doctype,))
        .and_then(|module| module.getattr_opt("get_timeline_data"));
    match found {
        Err(e) if e.is_instance_of::<pyo3::exceptions::PyNotImplementedError>(py) => {
            let module =
                mattr(py, "frappe.modules.utils", "get_doctype_module")?.call1((doctype,))?;
            let app = mattr(py, "frappe.modules.utils", "get_module_app")?.call1((module,))?;
            if app.eq("frappe")? {
                Ok(None)
            } else {
                Err(e)
            }
        }
        other => other,
    }
}

/// `get_internal_links(doc, link, link_doctype)` (notifications.py:314-335): the names this
/// document links to itself.
#[pyfunction]
fn notifications_get_internal_links<'py>(
    py: Python<'py>,
    doc: Bound<'py, PyAny>,
    link: Bound<'py, PyAny>,
    link_doctype: Bound<'py, PyAny>,
) -> R<'py> {
    let names = PyList::empty(py);
    let add = |value: Bound<'py, PyAny>| -> PyResult<()> {
        if value.is_truthy()? && !names.contains(&value)? {
            names.append(value)?;
        }
        Ok(())
    };
    if link.is_instance_of::<PyString>() {
        add(doc.call_method1("get", (&link,))?)?;
    } else if let Ok(pair) = link.cast::<PyList>() {
        // `table_fieldname, link_fieldname = link`
        let what = match pair.len() {
            2 => None,
            0 | 1 => Some("not enough"),
            _ => Some("too many"),
        };
        if let Some(what) = what {
            return Err(pyo3::exceptions::PyValueError::new_err(format!(
                "{what} values to unpack (expected 2, got {})",
                pair.len()
            )));
        }
        let (table, field) = (pair.get_item(0)?, pair.get_item(1)?);
        let rows = doc.call_method1("get", (table,))?;
        if rows.is_truthy()? {
            for row in rows.try_iter()? {
                add(row?.call_method1("get", (&field,))?)?;
            }
        }
    }
    let data = PyDict::new(py);
    data.set_item("doctype", link_doctype)?;
    data.set_item("open_count", 0)?;
    data.set_item("count", names.len())?;
    data.set_item("names", names)?;
    Ok(data.into_any())
}

/// `get_external_link_fieldname(doctype, links)` (notifications.py:338-339).
#[pyfunction]
fn notifications_get_external_link_fieldname<'py>(
    doctype: Bound<'py, PyAny>,
    links: Bound<'py, PyAny>,
) -> R<'py> {
    get_dict(&links, "non_standard_fieldnames")?
        .call_method1("get", (doctype, get(&links, "fieldname")?))
}

/// `get_external_link_fieldnames(doctype, links)` (notifications.py:342-350).
#[pyfunction]
fn notifications_get_external_link_fieldnames<'py>(
    py: Python<'py>,
    doctype: Bound<'py, PyAny>,
    links: Bound<'py, PyAny>,
) -> R<'py> {
    let default = here(py, "get_external_link_fieldname")?.call1((&doctype, &links))?;
    let fieldnames = PyList::empty(py);
    for group in links.getattr("transactions")?.try_iter()? {
        let group = group?;
        if !group.get_item("items")?.contains(&doctype)? {
            continue;
        }
        let mut fieldname = get_dict(&group, "fieldnames")?.call_method1("get", (&doctype,))?;
        if !fieldname.is_truthy()? {
            fieldname = get(&group, "fieldname")?;
        }
        if !fieldname.is_truthy()? {
            fieldname = default.clone();
        }
        fieldnames.append(fieldname)?;
    }
    let found = here(py, "unique")?.call1((fieldnames,))?;
    if found.is_truthy()? {
        return Ok(found);
    }
    Ok(PyList::new(py, [default])?.into_any())
}

/// `has_external_link_field(doctype, links)` (notifications.py:353-360).
#[pyfunction]
fn notifications_has_external_link_field<'py>(
    py: Python<'py>,
    doctype: Bound<'py, PyAny>,
    links: Bound<'py, PyAny>,
) -> R<'py> {
    let fieldname = here(py, "get_external_link_fieldname")?.call1((&doctype, links))?;
    if !fieldname.is_truthy()? {
        return Ok(b(py, false));
    }
    let own = frappe(py)?
        .getattr("get_meta")?
        .call1((&doctype,))?
        .call_method1("has_field", (&fieldname,))?;
    if own.is_truthy()? {
        return Ok(own);
    }
    let in_children = here(py, "get_child_doctypes_with_field")?.call1((doctype, fieldname))?;
    Ok(b(py, in_children.is_truthy()?))
}

/// `get_child_doctypes_with_field(doctype, fieldname)` (notifications.py:363-368).
#[pyfunction]
fn notifications_get_child_doctypes_with_field<'py>(
    py: Python<'py>,
    doctype: Bound<'py, PyAny>,
    fieldname: Bound<'py, PyAny>,
) -> R<'py> {
    let get_meta = frappe(py)?.getattr("get_meta")?;
    let meta = get_meta.call1((doctype,))?;
    let found = PyList::empty(py);
    if meta.call_method1("has_field", (&fieldname,))?.is_truthy()? {
        return Ok(found.into_any());
    }
    for df in meta.call_method0("get_table_fields")?.try_iter()? {
        let df = df?;
        if get_meta
            .call1((df.getattr("options")?,))?
            .call_method1("has_field", (&fieldname,))?
            .is_truthy()?
        {
            found.append(df.getattr("options")?)?;
        }
    }
    Ok(found.into_any())
}

/// `get_external_links(doctype, name, links, fieldname=None)` (notifications.py:371-389).
#[pyfunction]
fn notifications_get_external_links<'py>(
    py: Python<'py>,
    doctype: Bound<'py, PyAny>,
    name: Bound<'py, PyAny>,
    links: Bound<'py, PyAny>,
    fieldname: Bound<'py, PyAny>,
) -> R<'py> {
    let fieldname = if fieldname.is_truthy()? {
        fieldname
    } else {
        here(py, "get_external_link_fieldname")?.call1((&doctype, &links))?
    };
    let mut filters =
        here(py, "get_dynamic_link_filters")?.call1((&doctype, &links, &fieldname))?;
    if !filters.is_truthy()? {
        filters = PyDict::new(py).into_any();
    }
    let children = here(py, "get_child_doctypes_with_field")?.call1((&doctype, &fieldname))?;
    if children.len()? > 1 {
        return here(py, "get_external_links_in_child_tables")?
            .call1((doctype, name, fieldname, children, filters));
    }
    filters.set_item(&fieldname, name)?;
    let total = here(py, "get_doc_count")?.call1((&doctype, &filters))?;
    let mut open = o(py, 0)?;
    let open_filters = here(py, "get_filters_for")?.call1((&doctype,))?;
    if open_filters.is_truthy()? {
        filters.call_method1("update", (open_filters,))?;
        open = here(py, "get_doc_count")?.call1((&doctype, filters))?;
    }
    let out = PyDict::new(py);
    out.set_item("doctype", doctype)?;
    out.set_item("fieldname", fieldname)?;
    out.set_item("count", total)?;
    out.set_item("open_count", open)?;
    Ok(out.into_any())
}

/// `get_external_links_in_child_tables(doctype, name, fieldname, child_doctypes, filters)`
/// (notifications.py:392-426).
#[pyfunction]
fn notifications_get_external_links_in_child_tables<'py>(
    py: Python<'py>,
    doctype: Bound<'py, PyAny>,
    name: Bound<'py, PyAny>,
    fieldname: Bound<'py, PyAny>,
    child_doctypes: Bound<'py, PyAny>,
    filters: Bound<'py, PyAny>,
) -> R<'py> {
    let find = || -> R<'py> {
        let mut names = PyList::empty(py).into_any();
        for child in child_doctypes.try_iter()? {
            let link = PyList::new(py, [child?, fieldname.clone(), s(py, "="), name.clone()])?;
            let found = frappe(py)?.getattr("get_list")?.call(
                (&doctype,),
                Some(&kw(
                    py,
                    &[
                        ("filters", filters.clone()),
                        ("or_filters", PyList::new(py, [link])?.into_any()),
                        ("limit", o(py, 100)?),
                        ("distinct", b(py, true)),
                        ("ignore_ifnull", b(py, true)),
                        ("order_by", none(py)),
                        ("pluck", s(py, "name")),
                    ],
                )?),
            )?;
            names = here(py, "unique")?
                .call1((names.add(found)?,))?
                .cast_into::<PyList>()?
                .get_slice(0, 100)
                .into_any();
            if names.len()? == 100 {
                break;
            }
        }
        Ok(names)
    };
    let out = PyDict::new(py);
    out.set_item("doctype", &doctype)?;
    out.set_item("fieldname", &fieldname)?;
    let names = match find() {
        Ok(names) => names,
        Err(e) if is_exception(py, &e) && is_statement_timeout(py, &e)? => {
            out.set_item("count", "?")?;
            out.set_item("open_count", 0)?;
            return Ok(out.into_any());
        }
        Err(e) => return Err(e),
    };
    let mut open = o(py, 0)?;
    if names.is_truthy()? {
        let open_filters = here(py, "get_filters_for")?.call1((&doctype,))?;
        if open_filters.is_truthy()? {
            let filters = PyDict::new(py);
            filters.set_item("name", PyTuple::new(py, [s(py, "in"), names.clone()])?)?;
            filters.call_method1("update", (open_filters,))?;
            open = here(py, "get_doc_count")?.call1((&doctype, filters))?;
        }
    }
    out.set_item("count", names.len()?)?;
    out.set_item("open_count", open)?;
    out.set_item("names", names)?;
    Ok(out.into_any())
}

/// `get_doc_count(doctype, filters)` (notifications.py:429-438): 100 at most, "?" when too slow.
#[pyfunction]
fn notifications_get_doc_count<'py>(
    py: Python<'py>,
    doctype: Bound<'py, PyAny>,
    filters: Bound<'py, PyAny>,
) -> R<'py> {
    let docs = frappe(py)?.getattr("get_all")?.call(
        (doctype,),
        Some(&kw(
            py,
            &[
                ("filters", filters),
                ("limit", o(py, 100)?),
                ("distinct", b(py, true)),
                ("ignore_ifnull", b(py, true)),
                ("order_by", none(py)),
            ],
        )?),
    );
    match docs {
        Ok(docs) => o(py, docs.len()?),
        Err(e) if is_exception(py, &e) && is_statement_timeout(py, &e)? => Ok(s(py, "?")),
        Err(e) => Err(e),
    }
}

/// `get_dynamic_link_filters(doctype, links, fieldname)` (notifications.py:441-457).
#[pyfunction]
fn notifications_get_dynamic_link_filters<'py>(
    py: Python<'py>,
    doctype: Bound<'py, PyAny>,
    links: Bound<'py, PyAny>,
    fieldname: Bound<'py, PyAny>,
) -> R<'py> {
    let link = get_dict(&links, "dynamic_links")?.call_method1("get", (fieldname,))?;
    if !link.is_truthy()? {
        return Ok(none(py));
    }
    let (value, doctype_fieldname) = (link.get_item(0)?, link.get_item(1)?);
    if !frappe(py)?
        .getattr("get_meta")?
        .call1((doctype,))?
        .call_method1("has_field", (&doctype_fieldname,))?
        .is_truthy()?
    {
        return Ok(none(py));
    }
    let filters = PyDict::new(py);
    filters.set_item(doctype_fieldname, value)?;
    Ok(filters.into_any())
}

pub(crate) fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    for f in [
        wrap_pyfunction!(notifications_get_open_count, module)?,
        wrap_pyfunction!(notifications_get_linked_document_counts, module)?,
        wrap_pyfunction!(notifications_get_internal_links, module)?,
        wrap_pyfunction!(notifications_get_external_link_fieldname, module)?,
        wrap_pyfunction!(notifications_get_external_link_fieldnames, module)?,
        wrap_pyfunction!(notifications_has_external_link_field, module)?,
        wrap_pyfunction!(notifications_get_child_doctypes_with_field, module)?,
        wrap_pyfunction!(notifications_get_external_links, module)?,
        wrap_pyfunction!(notifications_get_external_links_in_child_tables, module)?,
        wrap_pyfunction!(notifications_get_doc_count, module)?,
        wrap_pyfunction!(notifications_get_dynamic_link_filters, module)?,
    ] {
        module.add_function(f)?;
    }
    Ok(())
}
