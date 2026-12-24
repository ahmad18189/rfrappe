//! BOT-03 batch 1b: the functions of `frappe.utils.user` (frappe:frappe/utils/user.py:314-479) that
//! ERPNext, CRM and HRMS call. `UserPermissions` is `rust:desk_user`.

use crate::desk_assign::{mattr, o, session_user};
use crate::qb::RunQuery;
use crate::utils::{frappe, kw, s, R};
use pyo3::basic::CompareOp;
use pyo3::prelude::*;
use pyo3::types::PyList;

fn doctype<'py>(py: Python<'py>, name: &str) -> R<'py> {
    mattr(py, "frappe.utils.user", "DocType")?.call1((name,))
}

fn cmp<'py>(
    table: &Bound<'py, PyAny>,
    field: &str,
    op: CompareOp,
    value: impl IntoPyObject<'py>,
) -> R<'py> {
    table.getattr(field)?.rich_compare(value, op)
}

/// `get_user_fullname` (:314-323): first and last name, "" for no such user.
#[pyfunction]
fn user_get_user_fullname<'py>(py: Python<'py>, user: Bound<'py, PyAny>) -> R<'py> {
    let table = doctype(py, "User")?;
    let name = mattr(py, "frappe.utils.user", "Concat_ws")?.call1((
        " ",
        table.getattr("first_name")?,
        table.getattr("last_name")?,
    ))?;
    let filters = kw(py, &[("name", user)])?.into_any();
    let found = frappe(py)?.getattr("get_value")?.call(
        (table,),
        Some(&kw(py, &[("filters", filters), ("fieldname", name)])?),
    )?;
    if found.is_truthy()? {
        Ok(found)
    } else {
        Ok(s(py, ""))
    }
}

/// `get_system_managers` (:339-372): enabled ones, newest first, never the standard users.
#[pyfunction]
fn user_get_system_managers<'py>(
    py: Python<'py>,
    only_name: Bound<'py, PyAny>,
    only_email: Bound<'py, PyAny>,
) -> R<'py> {
    let has_role = doctype(py, "Has Role")?;
    let user = doctype(py, "User")?;
    let (only_name, only_email) = (only_name.is_truthy()?, only_email.is_truthy()?);
    let fields = if only_name {
        vec!["name"]
    } else if only_email {
        vec!["email"]
    } else {
        vec!["full_name", "email"]
    };
    let f = frappe(py)?;
    let cond = cmp(&has_role, "parenttype", CompareOp::Eq, "User")?
        .bitand(cmp(&user, "enabled", CompareOp::Eq, 1)?)?
        .bitand(cmp(&has_role, "role", CompareOp::Eq, "System Manager")?)?
        .bitand(cmp(&user, "docstatus", CompareOp::Lt, 2)?)?
        .bitand(
            user.getattr("name")?
                .call_method1("notin", (f.getattr("STANDARD_USERS")?,))?,
        )?;
    let columns = fields
        .iter()
        .map(|c| user.getattr(*c))
        .collect::<PyResult<Vec<_>>>()?;
    let desc = mattr(py, "frappe.utils.user", "Order")?.getattr("desc")?;
    let rows = f
        .getattr("qb")?
        .call_method1("from_", (&user,))?
        .call_method1("join", (&has_role,))?
        .call_method1(
            "on",
            (cmp(
                &has_role,
                "parent",
                CompareOp::Eq,
                user.getattr("name")?,
            )?,),
        )?
        .call_method1("where", (cond,))?
        .call_method1("select", pyo3::types::PyTuple::new(py, columns)?)?
        .call_method(
            "orderby",
            (user.getattr("creation")?,),
            Some(&kw(py, &[("order", desc)])?),
        )?
        .run_query_with(Some(&kw(py, &[("as_dict", o(py, true)?)])?))?;
    let out = PyList::empty(py);
    for row in rows.try_iter()? {
        let row = row?;
        if fields.len() == 1 {
            out.append(row.getattr(fields[0])?)?;
        } else {
            let pair = (row.getattr("full_name")?, row.getattr("email")?);
            out.append(mattr(py, "frappe.utils.user", "formataddr")?.call1((pair,))?)?;
        }
    }
    Ok(out.into_any())
}

/// `add_role` (:375-376).
#[pyfunction]
fn user_add_role<'py>(
    py: Python<'py>,
    user: Bound<'py, PyAny>,
    role: Bound<'py, PyAny>,
) -> PyResult<()> {
    frappe(py)?
        .getattr("get_doc")?
        .call1(("User", user))?
        .call_method1("add_roles", (role,))?;
    Ok(())
}

/// `is_website_user` (:430-431).
#[pyfunction]
fn user_is_website_user<'py>(py: Python<'py>, username: Bound<'py, PyAny>) -> R<'py> {
    let user = if username.is_truthy()? {
        username
    } else {
        session_user(py)?
    };
    frappe(py)?
        .getattr("get_cached_value")?
        .call1(("User", user, "user_type"))?
        .rich_compare("Website User", CompareOp::Eq)
}

/// `get_users_with_role` (:463-479): enabled users other than Administrator.
#[pyfunction]
fn user_get_users_with_role<'py>(py: Python<'py>, role: Bound<'py, PyAny>) -> R<'py> {
    let user = doctype(py, "User")?;
    let has_role = doctype(py, "Has Role")?;
    let cond = cmp(&has_role, "role", CompareOp::Eq, role)?
        .bitand(cmp(&user, "name", CompareOp::Ne, "Administrator")?)?
        .bitand(cmp(&user, "enabled", CompareOp::Eq, 1)?)?
        .bitand(cmp(
            &has_role,
            "parent",
            CompareOp::Eq,
            user.getattr("name")?,
        )?)?;
    frappe(py)?
        .getattr("qb")?
        .call_method1("from_", (&has_role,))?
        .call_method1("from_", (&user,))?
        .call_method1("where", (cond,))?
        .call_method1("select", (user.getattr("name")?,))?
        .call_method0("distinct")?
        .run_query_with(Some(&kw(py, &[("pluck", o(py, true)?)])?))
}

pub(crate) fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(user_get_user_fullname, m)?)?;
    m.add_function(wrap_pyfunction!(user_get_system_managers, m)?)?;
    m.add_function(wrap_pyfunction!(user_add_role, m)?)?;
    m.add_function(wrap_pyfunction!(user_is_website_user, m)?)?;
    m.add_function(wrap_pyfunction!(user_get_users_with_role, m)?)?;
    Ok(())
}
