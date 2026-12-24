//! BOT-03 batch 5e: the controllers of the records that the setup of ERPNext and HRMS hands to
//! `make_records` (erpnext:erpnext/setup/setup_wizard/operations/install_fixtures.py:26-355,
//! hrms:hrms/setup.py:598-667) and that have a few lines of their own: Address Template, Email Template
//! and UTM Source. Also Event's `has_permission` as its module's function, for a caller that names no
//! user.
//!
//! Not built, and failing visibly: a template with a text, until `frappe.utils.jinja` (batch 1c) is
//! there to check it, and rendering an Email Template.

use crate::desk_assign::{b, db, mattr, throw, tr};
use crate::utils::{frappe, not_built, s, R};
use pyo3::exceptions::PyModuleNotFoundError;
use pyo3::prelude::*;
use pyo3::types::{PyDict, PyTuple};

const ADDRESS_TEMPLATE: &str = "frappe.contacts.doctype.address_template.address_template";

fn on(doc: &Bound<'_, PyAny>, field: &str) -> PyResult<bool> {
    doc.getattr(field)?.is_truthy()
}

/// `validate_template` (frappe:frappe/utils/jinja.py:97-109) of batch 1c, looked up when there is a text
/// to check: without one stock returns at once.
fn validate_template(html: &Bound<'_, PyAny>) -> PyResult<()> {
    if !html.is_truthy()? {
        return Ok(());
    }
    let py = html.py();
    match mattr(py, "frappe.utils.jinja", "validate_template") {
        Ok(check) => check.call1((html,)).map(drop),
        Err(e) if e.is_instance_of::<PyModuleNotFoundError>(py) => Err(not_built(
            "frappe.utils.jinja.validate_template",
            "frappe/utils/jinja.py:97",
        )),
        Err(e) => Err(e),
    }
}

// ---- Address Template ------------------------------------------------------------------------------

/// `validate` (address_template.py:26-35).
#[pyfunction]
fn address_template_validate(doc: Bound<'_, PyAny>) -> PyResult<()> {
    let py = doc.py();
    validate_template(&doc.getattr("template")?)?;
    if !on(&doc, "template")? {
        let text = mattr(py, ADDRESS_TEMPLATE, "get_default_address_template")?.call0()?;
        doc.setattr("template", text)?;
    }
    if !on(&doc, "is_default")? && !doc.call_method0("_get_previous_default")?.is_truthy()? {
        doc.setattr("is_default", 1)?;
        let f = frappe(py)?;
        if f.call_method0("is_setup_complete")?.is_truthy()? {
            let msg = tr(
                py,
                "Setting this Address Template as default as there is no other default",
            )?;
            f.call_method1("msgprint", (msg,))?;
        }
    }
    Ok(())
}

/// `on_update` (:37-39).
#[pyfunction]
fn address_template_on_update(doc: Bound<'_, PyAny>) -> PyResult<()> {
    if on(&doc, "is_default")? {
        let previous = doc.call_method0("_get_previous_default")?;
        if previous.is_truthy()? {
            db(doc.py())?
                .call_method1("set_value", ("Address Template", previous, "is_default", 0))?;
        }
    }
    Ok(())
}

/// `on_trash` (:41-43).
#[pyfunction]
fn address_template_on_trash(doc: Bound<'_, PyAny>) -> PyResult<()> {
    let py = doc.py();
    if on(&doc, "is_default")? {
        let msg = tr(py, "Default Address Template cannot be deleted")?;
        return Err(throw(py, &msg, None, None));
    }
    Ok(())
}

/// `_get_previous_default` (:45-46).
#[pyfunction]
fn address_template_get_previous_default(doc: Bound<'_, PyAny>) -> R<'_> {
    let py = doc.py();
    let filters = PyDict::new(py);
    filters.set_item("is_default", 1)?;
    let other = PyTuple::new(py, [s(py, "!="), doc.getattr("name")?])?;
    filters.set_item("name", other)?;
    db(py)?.call_method1("get_value", ("Address Template", filters))
}

// ---- Email Template and UTM Source -----------------------------------------------------------------

/// `EmailTemplate.validate` (frappe:frappe/email/doctype/email_template/email_template.py:33-35).
#[pyfunction]
fn email_template_validate(doc: Bound<'_, PyAny>) -> PyResult<()> {
    validate_template(&doc.getattr("subject")?)?;
    validate_template(&doc.getattr("response_")?)
}

/// `UTMSource.before_save` (frappe:frappe/website/doctype/utm_source/utm_source.py:21-23) with `slug`
/// (frappe:frappe/desk/utils.py:32-33).
#[pyfunction]
fn utm_source_before_save(doc: Bound<'_, PyAny>) -> PyResult<()> {
    let slug = doc.getattr("slug")?;
    if slug.is_truthy()? {
        let slug = slug
            .call_method0("lower")?
            .call_method1("replace", (" ", "-"))?;
        doc.setattr("slug", slug)?;
    }
    Ok(())
}

// ---- Event -----------------------------------------------------------------------------------------

/// `has_permission` (frappe:frappe/desk/doctype/event/event.py:298-308) as the module's function. The
/// permission engine calls the built-in of permissions.rs, always with a user; here `None` is compared
/// as it is.
#[pyfunction]
#[pyo3(signature = (doc, ptype=None, user=None))]
fn event_has_permission<'py>(
    doc: Bound<'py, PyAny>,
    ptype: Option<Bound<'py, PyAny>>,
    user: Option<Bound<'py, PyAny>>,
) -> R<'py> {
    let py = doc.py();
    if doc.getattr("event_type")?.eq("Public")? || doc.getattr("owner")?.eq(&user)? {
        return Ok(b(py, true));
    }
    for participant in doc.getattr("event_participants")?.try_iter()? {
        if participant?.getattr("email")?.eq(&user)? {
            let refused = match &ptype {
                Some(p) => PyTuple::new(py, ["write", "create", "delete"])?.contains(p)?,
                None => false,
            };
            return Ok(b(py, !refused));
        }
    }
    Ok(b(py, false))
}

pub(crate) fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(address_template_validate, m)?)?;
    m.add_function(wrap_pyfunction!(address_template_on_update, m)?)?;
    m.add_function(wrap_pyfunction!(address_template_on_trash, m)?)?;
    m.add_function(wrap_pyfunction!(address_template_get_previous_default, m)?)?;
    m.add_function(wrap_pyfunction!(email_template_validate, m)?)?;
    m.add_function(wrap_pyfunction!(utm_source_before_save, m)?)?;
    m.add_function(wrap_pyfunction!(event_has_permission, m)?)?;
    Ok(())
}
