//! BOT-03 batch 6b1: `attach_files_to_document` (frappe:frappe/core/doctype/file/utils.py:339-406), which
//! every save runs: the File of an Attach field whose value the save changed. A Contact's picture and a
//! User's go through it.

use crate::desk_assign::{db, none, o, session_user};
use crate::doc::Doc;
use crate::site::Ctx;
use crate::utils::{frappe, kw, local, s, R};
use pyo3::prelude::*;
use pyo3::types::{PyDict, PyList, PyTuple};

pub(crate) const HANDLER: &str = "frappe.core.doctype.file.utils.attach_files_to_document";

/// `attach_files_to_document(doc, event)`.
pub(crate) fn attach_files_to_document(
    ctx: &Ctx<'_>,
    doc: &Doc<'_>,
    doctype: &str,
) -> PyResult<()> {
    let meta = ctx.meta(doctype)?;
    for df in meta.meta.attach_fields() {
        attach(&doc.0, &df.fieldname)?;
    }
    Ok(())
}

fn attach(doc: &Bound<'_, PyAny>, fieldname: &str) -> PyResult<()> {
    let py = doc.py();
    if !doc
        .call_method1("has_value_changed", (fieldname,))?
        .is_truthy()?
    {
        return Ok(());
    }
    let value = doc.call_method1("get", (fieldname,))?;
    if !value.is_truthy()? {
        return Ok(());
    }
    let starts = PyTuple::new(py, ["/files", "/private/files", "http://", "https://"])?;
    if !value.call_method1("startswith", (starts,))?.is_truthy()? {
        return Ok(());
    }

    let attached = kw(
        py,
        &[
            ("attached_to_name", doc.getattr("name")?),
            ("attached_to_doctype", doc.getattr("doctype")?),
            ("attached_to_field", s(py, fieldname)),
        ],
    )?;
    let find = |to: &Bound<'_, PyDict>| -> R<'_> {
        let filters = kw(py, &[("file_url", value.clone())])?;
        filters.update(to.as_mapping())?;
        db(py)?.call_method1("exists", ("File", filters))
    };
    if find(&attached)?.is_truthy()? {
        return Ok(());
    }

    let mine = kw(
        py,
        &[
            ("attached_to_name", none(py)),
            ("attached_to_doctype", none(py)),
            ("attached_to_field", none(py)),
            ("owner", session_user(py)?),
        ],
    )?;
    let unattached = find(&mine)?;
    if unattached.is_truthy()? {
        let private = value
            .call_method1("startswith", ("/private",))?
            .is_truthy()?;
        attached.set_item("is_private", i32::from(private))?;
        db(py)?.call_method(
            "set_value",
            ("File", unattached),
            Some(&kw(py, &[("field", attached.into_any())])?),
        )?;
        return Ok(());
    }

    let args = kw(
        py,
        &[("doctype", s(py, "File")), ("file_url", value.clone())],
    )?;
    args.update(attached.as_mapping())?;
    args.set_item("folder", "Home/Attachments")?;
    let file = frappe(py)?.getattr("get_doc")?.call((), Some(&args))?;
    let log = || local(py)?.getattr("message_log");
    let messages = log()?.len()?;
    let how = kw(py, &[("ignore_permissions", o(py, true)?)])?;
    match file.call_method("insert", (), Some(&how)) {
        Err(e) if crate::may_swallow(py, &e) => {
            // a File that cannot be made does not stop the save
            let log = log()?;
            while log.len()? > messages {
                log.call_method0("pop")?;
            }
            crate::jobs::log_doc_error(py, doc, "Error Attaching File", &e)
        }
        other => other.map(drop),
    }
}

/// The function of stock's module, which a caller can give any document: the fields are `doc.meta`'s.
#[pyfunction]
fn file_utils_attach_files_to_document(doc: Bound<'_, PyAny>) -> PyResult<()> {
    let py = doc.py();
    let types = PyList::new(py, ["Attach", "Attach Image"])?;
    let filters = kw(
        py,
        &[("fieldtype", ("in", types).into_pyobject(py)?.into_any())],
    )?;
    let fields = doc
        .getattr("meta")?
        .call_method1("get", ("fields", filters))?;
    for df in fields.try_iter()? {
        attach(&doc, &df?.getattr("fieldname")?.extract::<String>()?)?;
    }
    Ok(())
}

pub(crate) fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(file_utils_attach_files_to_document, m)?)
}
