//! BOT-03 batch 6a: the whitelisted half of `frappe.share` (frappe:frappe/share.py:21-47, 104-108, 163-167)
//! over the kernels of batches 5b and 5c, and `frappe.core.doctype.role.role.get_users`
//! (frappe:frappe/core/doctype/role/role.py:148-152). As there, a function of the module is called by its
//! module name.

use crate::desk_assign::{db, mattr, o, tr};
use crate::utils::{frappe, kw, s, R};
use pyo3::prelude::*;
use pyo3::types::{PyDict, PyList};

const SHARE: &str = "frappe.share";

/// `add(...)` (share.py:21-47): the user must be one the caller may see, then `add_docshare`, whose
/// `flags` no caller of the whitelisted function can set (`frappe.call` takes them out).
#[pyfunction]
fn share_add<'py>(
    py: Python<'py>,
    doctype: Bound<'py, PyAny>,
    name: Bound<'py, PyAny>,
    user: Bound<'py, PyAny>,
    rights: Bound<'py, PyDict>,
    kwargs: Bound<'py, PyDict>,
) -> R<'py> {
    mattr(py, SHARE, "validate_user_access")?.call1((&user, tr(py, "User")?))?;
    rights.set_item("user", user)?;
    rights.update(kwargs.as_mapping())?;
    mattr(py, SHARE, "add_docshare")?.call((doctype, name), Some(&rights))
}

/// `remove(doctype, name, user, flags=None)` (share.py:104-108).
#[pyfunction]
fn share_remove<'py>(
    py: Python<'py>,
    doctype: Bound<'py, PyAny>,
    name: Bound<'py, PyAny>,
    user: Bound<'py, PyAny>,
    flags: Bound<'py, PyAny>,
) -> PyResult<()> {
    let filters = PyDict::new(py);
    filters.set_item("user", user)?;
    filters.set_item("share_name", name)?;
    filters.set_item("share_doctype", doctype)?;
    let share = db(py)?.call_method1("get_value", ("DocShare", filters))?;
    if share.is_truthy()? {
        frappe(py)?
            .getattr("delete_doc")?
            .call(("DocShare", share), Some(&kw(py, &[("flags", flags)])?))?;
    }
    Ok(())
}

/// `get_users(doctype, name)` (share.py:163-167).
#[pyfunction]
fn share_get_users<'py>(
    py: Python<'py>,
    doctype: Bound<'py, PyAny>,
    name: Bound<'py, PyAny>,
) -> R<'py> {
    let doc = frappe(py)?
        .getattr("get_lazy_doc")?
        .call1((doctype, name))?;
    mattr(py, SHARE, "_get_users")?.call1((doc,))
}

/// `frappe.core.doctype.role.role.get_users(role)` (role.py:148-152).
#[pyfunction]
fn role_get_users<'py>(py: Python<'py>, role: Bound<'py, PyAny>) -> R<'py> {
    let filters = PyDict::new(py);
    filters.set_item("role", role)?;
    filters.set_item("parenttype", "User")?;
    let rows = frappe(py)?.getattr("get_all")?.call(
        ("Has Role",),
        Some(&kw(
            py,
            &[
                ("filters", filters.into_any()),
                ("fields", PyList::new(py, [s(py, "parent")])?.into_any()),
            ],
        )?),
    )?;
    let users = PyList::empty(py);
    for row in rows.try_iter()? {
        users.append(row?.getattr("parent")?)?;
    }
    o(py, users)
}

pub(crate) fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(share_add, m)?)?;
    m.add_function(wrap_pyfunction!(share_remove, m)?)?;
    m.add_function(wrap_pyfunction!(share_get_users, m)?)?;
    m.add_function(wrap_pyfunction!(role_get_users, m)?)?;
    Ok(())
}
