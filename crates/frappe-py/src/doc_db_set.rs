//! `Document.db_set` (frappe:frappe/model/document.py:1846-1905, BOT-03 batch 5d: `Report.toggle_disable`
//! and `set_print_defaults` write with it): a value set in the document and in its row at once, with the
//! `before_change` and `on_change` events and without the controller's validations.

use crate::desk_assign::{db, mattr, session_user};
use crate::report::get;
use crate::utils::{frappe, kw, R};
use pyo3::prelude::*;
use pyo3::types::{PyDict, PyTuple};

#[pyfunction]
fn document_db_set<'py>(
    py: Python<'py>,
    doc: Bound<'py, PyAny>,
    fieldname: Bound<'py, PyAny>,
    value: Bound<'py, PyAny>,
    update_modified: Bound<'py, PyAny>,
    notify: Bound<'py, PyAny>,
    commit: Bound<'py, PyAny>,
) -> PyResult<()> {
    if fieldname.is_instance_of::<PyDict>() {
        doc.call_method1("update", (&fieldname,))?;
    } else {
        doc.call_method1("set", (&fieldname, &value))?;
    }
    let (doctype, name) = (doc.getattr("doctype")?, doc.getattr("name")?);
    if update_modified.is_truthy()? {
        // "don't update modified timestamp if called from post save methods like on_update or on_submit"
        let saving = get(&frappe(py)?.getattr("flags")?, "currently_saving")?;
        let own = PyTuple::new(py, [&doctype, &name])?;
        if !saving.contains(own)? {
            let now = mattr(py, "frappe.utils", "now")?.call0()?;
            doc.call_method1("set", ("modified", now))?;
            doc.call_method1("set", ("modified_by", session_user(py)?))?;
        }
    }
    let meta = doc.getattr("meta")?;
    // "load but do not reload doc_before_save because before_change or on_change might expect it"
    if !doc.call_method0("get_doc_before_save")?.is_truthy()?
        && !meta.getattr("istable")?.is_truthy()?
    {
        doc.call_method0("load_doc_before_save")?;
    }
    doc.call_method1("run_method", ("before_change",))?;
    if doc.getattr("name")?.is_none() {
        return Ok(());
    }
    let (modified, modified_by) = (doc.getattr("modified")?, doc.getattr("modified_by")?);
    let db = db(py)?;
    if meta.getattr("issingle")?.is_truthy()? {
        let options = kw(
            py,
            &[
                ("modified", modified),
                ("modified_by", modified_by),
                ("update_modified", update_modified),
            ],
        )?;
        db.getattr("set_single_value")?
            .call((&doctype, &fieldname, &value), Some(&options))?;
    } else {
        let options = kw(py, &[("update_modified", update_modified)])?;
        db.getattr("set_value")?.call(
            (&doctype, &name, &fieldname, &value, modified, modified_by),
            Some(&options),
        )?;
    }
    doc.call_method1("run_method", ("on_change",))?;
    if notify.is_truthy()? {
        doc.call_method0("notify_update")?;
    }
    if commit.is_truthy()? {
        db.call_method0("commit")?;
    }
    Ok(())
}

/// `df.as_dict()` of a field of `frappe.get_meta`: a DocField document in stock, a plain row in RFrappe.
pub(crate) fn docfield_as_dict<'py>(py: Python<'py>, field: &Bound<'py, PyAny>) -> R<'py> {
    if !field.is_instance_of::<PyDict>() {
        return field.call_method0("as_dict");
    }
    let row = field.call_method0("copy")?;
    row.set_item("doctype", "DocField")?;
    frappe(py)?
        .getattr("get_doc")?
        .call1((row,))?
        .call_method0("as_dict")
}

pub(crate) fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_function(wrap_pyfunction!(document_db_set, module)?)
}
