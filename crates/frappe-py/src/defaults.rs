//! BOT-03 batch 5e: setting and clearing a default (frappe:frappe/defaults.py), which a User's save does
//! for its time zone and language. Reading defaults is in `utils.rs`; the rest of the module is not
//! built.

use crate::desk_assign::{b, mattr, none};
use crate::qb::RunQuery;
use crate::utils::{cstr_obj, frappe, kw, s, R};
use pyo3::prelude::*;
use pyo3::types::PyDict;

const DEFAULTS: &str = "frappe.defaults";

/// A name of defaults.py, looked up when it is used, as stock's functions do.
fn here<'py>(py: Python<'py>, name: &str) -> R<'py> {
    mattr(py, DEFAULTS, name)
}

fn is_common(py: Python<'_>, parent: &Bound<'_, PyAny>) -> PyResult<bool> {
    here(py, "common_default_keys")?.contains(parent)
}

/// `_clear_cache(parent)` (:276-279): one user's caches, or the whole site's for the shared defaults.
#[pyfunction]
fn defaults_clear_cache(py: Python<'_>, parent: Bound<'_, PyAny>) -> PyResult<()> {
    let f = frappe(py)?;
    let flags = f.getattr("flags")?;
    if flags.call_method1("get", ("in_install",))?.is_truthy()? {
        return Ok(());
    }
    let user = if is_common(py, &parent)? {
        none(py)
    } else {
        parent
    };
    f.getattr("clear_cache")?
        .call((), Some(&kw(py, &[("user", user)])?))?;
    Ok(())
}

/// `set_default(key, value, parent, parenttype="__default")` (:153-182).
#[pyfunction]
fn defaults_set_default<'py>(
    py: Python<'py>,
    key: Bound<'py, PyAny>,
    value: Bound<'py, PyAny>,
    parent: Bound<'py, PyAny>,
    parenttype: Bound<'py, PyAny>,
) -> PyResult<()> {
    let f = frappe(py)?;
    let table = here(py, "DocType")?.call1(("DefaultValue",))?;
    let same_key = crate::links::eq(&table.getattr("defkey")?, &key)?;
    let same_parent = crate::links::eq(&table.getattr("parent")?, &parent)?;
    let current = f
        .getattr("qb")?
        .call_method1("from_", (&table,))?
        .call_method1("where", (crate::links::and(&same_key, &same_parent)?,))?
        .call_method1("select", (table.getattr("defvalue")?,))?
        .call_method0("for_update")?
        .run_query_with(Some(&kw(py, &[("as_dict", b(py, true))])?))?;
    if current.is_truthy()? {
        let kept = current.get_item(0)?.getattr("defvalue")?;
        if kept.eq(cstr_obj(py, &value)?)? {
            return Ok(());
        }
        let filters = kw(py, &[("defkey", key.clone()), ("parent", parent.clone())])?;
        f.getattr("db")?
            .call_method1("delete", ("DefaultValue", filters))?;
    } else if value.is_none() {
        return Ok(());
    }
    if value.is_none() {
        here(py, "_clear_cache")?.call1((&parent,))?;
    } else {
        here(py, "add_default")?.call1((key, value, &parent, parenttype))?;
    }
    if parent.is_truthy()? {
        here(py, "clear_defaults_cache")?.call1((parent,))?;
    }
    Ok(())
}

/// `add_default(key, value, parent, parenttype=None)` (:185-197).
#[pyfunction]
fn defaults_add_default<'py>(
    py: Python<'py>,
    key: Bound<'py, PyAny>,
    value: Bound<'py, PyAny>,
    parent: Bound<'py, PyAny>,
    parenttype: Bound<'py, PyAny>,
) -> PyResult<()> {
    let parenttype = if parenttype.is_truthy()? {
        parenttype
    } else {
        s(py, "__default")
    };
    let row = kw(
        py,
        &[
            ("doctype", s(py, "DefaultValue")),
            ("parent", parent.clone()),
            ("parenttype", parenttype),
            ("parentfield", s(py, "system_defaults")),
            ("defkey", key),
            ("defvalue", value),
        ],
    )?;
    frappe(py)?.getattr("get_doc")?.call1((row,))?.call_method(
        "insert",
        (),
        Some(&kw(py, &[("ignore_permissions", b(py, true))])?),
    )?;
    here(py, "_clear_cache")?.call1((parent,))?;
    Ok(())
}

/// `clear_default(key=None, value=None, parent=None, name=None, parenttype=None)` (:200-238).
#[pyfunction]
fn defaults_clear_default<'py>(
    py: Python<'py>,
    key: Bound<'py, PyAny>,
    value: Bound<'py, PyAny>,
    parent: Bound<'py, PyAny>,
    name: Bound<'py, PyAny>,
    parenttype: Bound<'py, PyAny>,
) -> PyResult<()> {
    let filters = PyDict::new(py);
    if name.is_truthy()? {
        filters.set_item("name", name)?;
    } else {
        for (field, given) in [
            ("defkey", &key),
            ("defvalue", &value),
            ("parent", &parent),
            ("parenttype", &parenttype),
        ] {
            if given.is_truthy()? {
                filters.set_item(field, given)?;
            }
        }
    }
    let clear = here(py, "clear_defaults_cache")?;
    if parent.is_truthy()? {
        clear.call1((&parent,))?;
    } else {
        for common in ["__default", "__global"] {
            clear.call1((common,))?;
        }
    }
    if filters.is_empty() {
        return Err(pyo3::exceptions::PyException::new_err(
            "[clear_default] No key specified.",
        ));
    }
    frappe(py)?
        .getattr("db")?
        .call_method1("delete", ("DefaultValue", filters))?;
    here(py, "_clear_cache")?.call1((parent,))?;
    Ok(())
}

pub(crate) fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(defaults_clear_cache, m)?)?;
    m.add_function(wrap_pyfunction!(defaults_set_default, m)?)?;
    m.add_function(wrap_pyfunction!(defaults_add_default, m)?)?;
    m.add_function(wrap_pyfunction!(defaults_clear_default, m)?)?;
    Ok(())
}
