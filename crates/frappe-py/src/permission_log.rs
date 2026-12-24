//! The Permission Log (BOT-03 batch 5d): frappe:frappe/core/doctype/permission_log/permission_log.py,
//! the `on_update` and `after_delete` handler of every DocType. It writes a row when a document whose
//! controller has `get_permission_log_options` (Report, Custom Role, Page, ...) changes who may do what.

use crate::desk_assign::{b, mattr, none, session_user};
use crate::report::get;
use crate::utils::{frappe, kw, s, R};
use pyo3::prelude::*;
use pyo3::types::{PyDict, PyFrozenSet, PyList, PySet, PyTuple};

const PL: &str = "frappe.core.doctype.permission_log.permission_log";

/// A name of the module, looked up when it is used, so a replaced one is called as in stock.
fn here<'py>(py: Python<'py>, name: &str) -> R<'py> {
    mattr(py, PL, name)
}

/// `make_perm_log(doc, method)` (permission_log.py:34-40).
#[pyfunction]
#[pyo3(signature = (doc, method=None))]
pub(crate) fn permission_log_make_perm_log(
    py: Python<'_>,
    doc: Bound<'_, PyAny>,
    method: Option<Bound<'_, PyAny>>,
) -> PyResult<()> {
    let Some(options) = doc.getattr_opt("get_permission_log_options")? else {
        return Ok(());
    };
    let params = options.call1((method,))?;
    let off = match doc.getattr_opt("_no_perm_log")? {
        Some(v) => v.is_truthy()?,
        None => false,
    };
    if off {
        return Ok(());
    }
    let kwargs = PyDict::new(py);
    if params.is_truthy()? {
        kwargs.call_method1("update", (params,))?;
    }
    let before = doc.call_method0("get_doc_before_save")?;
    here(py, "insert_perm_log")?.call((doc, before), Some(&kwargs))?;
    Ok(())
}

/// `insert_perm_log` (permission_log.py:43-72).
#[pyfunction]
#[pyo3(signature = (doc, doc_before_save=None, for_doctype=None, for_document=None, fields=None))]
fn permission_log_insert_perm_log<'py>(
    py: Python<'py>,
    doc: Bound<'py, PyAny>,
    doc_before_save: Option<Bound<'py, PyAny>>,
    for_doctype: Option<Bound<'py, PyAny>>,
    for_document: Option<Bound<'py, PyAny>>,
    fields: Option<Bound<'py, PyAny>>,
) -> PyResult<()> {
    let f = frappe(py)?;
    let flags = f.getattr("flags")?;
    if get(&flags, "in_install")?.is_truthy()? || get(&flags, "in_migrate")?.is_truthy()? {
        return Ok(());
    }
    let changes = here(py, "get_changes")?.call1((&doc, doc_before_save.clone(), fields))?;
    let (current, previous) = (changes.get_item(0)?, changes.get_item(1)?);
    if !previous.is_truthy()? && !current.is_truthy()? {
        return Ok(());
    }
    let before = match &doc_before_save {
        Some(d) => d.is_truthy()?,
        None => false,
    };
    let status = if before {
        "Updated"
    } else if get(&doc.getattr("flags")?, "in_insert")?.is_truthy()? {
        "Added"
    } else {
        "Removed"
    };
    // `for_doctype and doc.doctype`, `for_doctype or doc.doctype`.
    let (doctype, name) = (doc.getattr("doctype")?, doc.getattr("name")?);
    let pair = |given: Option<Bound<'py, PyAny>>, own: Bound<'py, PyAny>| -> PyResult<_> {
        Ok(match given {
            Some(v) if v.is_truthy()? => (own, v),
            Some(v) => (v, own),
            None => (none(py), own),
        })
    };
    let (reference_type, for_doctype) = pair(for_doctype, doctype)?;
    let (reference, for_document) = pair(for_document, name)?;
    let changed = kw(py, &[("from", previous), ("to", current)])?;
    let indent = crate::desk_assign::o(py, 0)?;
    let changed = f
        .getattr("as_json")?
        .call((changed,), Some(&kw(py, &[("indent", indent)])?))?;
    let user = session_user(py)?;
    let row = kw(
        py,
        &[
            ("doctype", s(py, "Permission Log")),
            ("owner", user.clone()),
            ("changed_by", user),
            ("reference_type", reference_type),
            ("reference", reference),
            ("for_doctype", for_doctype),
            ("for_document", for_document),
            ("status", s(py, status)),
            ("changes", changed),
        ],
    )?;
    f.getattr("get_doc")?
        .call1((row,))?
        .call_method0("db_insert")?;
    Ok(())
}

fn as_dict<'py>(py: Python<'py>, doc: &Bound<'py, PyAny>) -> R<'py> {
    let options = kw(
        py,
        &[
            ("no_default_fields", b(py, true)),
            ("no_child_table_fields", b(py, true)),
            ("no_private_properties", b(py, true)),
        ],
    )?;
    doc.getattr("as_dict")?.call((), Some(&options))
}

/// `get_changes` (permission_log.py:75-98).
#[pyfunction]
#[pyo3(signature = (doc, doc_before_save=None, fields=None))]
fn permission_log_get_changes<'py>(
    py: Python<'py>,
    doc: Bound<'py, PyAny>,
    doc_before_save: Option<Bound<'py, PyAny>>,
    fields: Option<Bound<'py, PyAny>>,
) -> R<'py> {
    let filtered = here(py, "get_filtered_changes")?;
    let current = filtered.call1((as_dict(py, &doc)?, fields.clone()))?;
    let before = match doc_before_save {
        Some(d) if d.is_truthy()? => d,
        _ => {
            let empty = PyDict::new(py);
            for key in current.try_iter()? {
                empty.set_item(key?, "")?;
            }
            let empty = empty.into_any();
            let pair = if get(&doc.getattr("flags")?, "in_insert")?.is_truthy()? {
                [current, empty]
            } else {
                [empty, current]
            };
            return Ok(PyTuple::new(py, pair)?.into_any());
        }
    };
    let previous = filtered.call1((as_dict(py, &before)?, fields))?;
    here(py, "get_changes_diff")?.call1((current, previous))
}

/// `{frozenset(row.items()) for row in rows}`.
fn rows_set<'py>(py: Python<'py>, rows: &Bound<'py, PyAny>) -> PyResult<Bound<'py, PySet>> {
    let out = PySet::empty(py)?;
    for row in rows.try_iter()? {
        let items: Vec<_> = row?
            .call_method0("items")?
            .try_iter()?
            .collect::<PyResult<_>>()?;
        out.add(PyFrozenSet::new(py, items)?)?;
    }
    Ok(out)
}

/// `[dict(i) for i in left - right]`, in the order Python's set gives.
fn only_in<'py>(py: Python<'py>, left: &Bound<'py, PySet>, right: &Bound<'py, PySet>) -> R<'py> {
    let out = PyList::empty(py);
    let dict = py.get_type::<PyDict>();
    for row in left.call_method1("difference", (right,))?.try_iter()? {
        out.append(dict.call1((row?,))?)?;
    }
    Ok(out.into_any())
}

/// `get_changes_diff` (permission_log.py:101-124).
#[pyfunction]
fn permission_log_get_changes_diff<'py>(
    py: Python<'py>,
    current_changes: Bound<'py, PyAny>,
    previous_changes: Bound<'py, PyAny>,
) -> R<'py> {
    let (current_values, previous_values) = (PyDict::new(py), PyDict::new(py));
    for item in current_changes.call_method0("items")?.try_iter()? {
        let (key, value): (Bound<'py, PyAny>, Bound<'py, PyAny>) = item?.extract()?;
        if value.is_instance_of::<PyList>() {
            let current = rows_set(py, &value)?;
            let previous = rows_set(py, &previous_changes.get_item(&key)?)?;
            if current.eq(&previous)? {
                continue;
            }
            previous_values.set_item(&key, only_in(py, &previous, &current)?)?;
            current_values.set_item(&key, only_in(py, &current, &previous)?)?;
            continue;
        }
        if previous_changes
            .call_method1("get", (&key, py.None()))?
            .eq(&value)?
        {
            continue;
        }
        previous_values.set_item(&key, previous_changes.get_item(&key)?)?;
        current_values.set_item(&key, value)?;
    }
    Ok(PyTuple::new(py, [current_values, previous_values])?.into_any())
}

/// `get_filtered_changes` (permission_log.py:127-150).
#[pyfunction]
#[pyo3(signature = (changes, filters=None))]
fn permission_log_get_filtered_changes<'py>(
    py: Python<'py>,
    changes: Bound<'py, PyAny>,
    filters: Option<Bound<'py, PyAny>>,
) -> R<'py> {
    let filters = match filters {
        Some(v) if v.is_truthy()? => v,
        _ => return Ok(changes),
    };
    let out = PyDict::new(py);
    for field in filters.try_iter()? {
        let field = field?;
        if !field.is_instance_of::<PyDict>() {
            out.set_item(&field, changes.call_method1("get", (&field, py.None()))?)?;
            continue;
        }
        for item in field.call_method0("items")?.try_iter()? {
            let (name, keys): (Bound<'py, PyAny>, Bound<'py, PyAny>) = item?.extract()?;
            let rows = PyList::empty(py);
            for child in changes
                .call_method1("get", (&name, PyList::empty(py)))?
                .try_iter()?
            {
                let child = child?;
                let row = PyDict::new(py);
                for key in keys.try_iter()? {
                    let key = key?;
                    row.set_item(&key, child.get_item(&key)?)?;
                }
                rows.append(row)?;
            }
            out.set_item(name, rows)?;
        }
    }
    Ok(out.into_any())
}

pub(crate) fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_function(wrap_pyfunction!(permission_log_make_perm_log, module)?)?;
    module.add_function(wrap_pyfunction!(permission_log_insert_perm_log, module)?)?;
    module.add_function(wrap_pyfunction!(permission_log_get_changes, module)?)?;
    module.add_function(wrap_pyfunction!(permission_log_get_changes_diff, module)?)?;
    module.add_function(wrap_pyfunction!(
        permission_log_get_filtered_changes,
        module
    )?)?;
    Ok(())
}
