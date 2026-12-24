//! A client's call of a document's own whitelisted method: `run_doc_method` (frappe:frappe/handler.py:296-358),
//! `/api/v2/document/<doctype>/<name>/method/<method>` (frappe:frappe/api/v2.py:225-243),
//! `Document.is_whitelisted` (frappe:frappe/model/document.py:1996-2001) and `Document.discard` (:1682-1700).
//! BOT-03 batch 6b2.

use crate::desk::none;
use crate::imports::Modules;
use crate::serve::{is_valid_http_method, is_whitelisted};
use crate::utils::{frappe, kw, local, s, tr_s, R};
use pyo3::exceptions::{PyNotImplementedError, PyValueError};
use pyo3::prelude::*;
use pyo3::types::{PyBool, PyDict, PyInt, PyString, PyTuple};

fn yes(py: Python<'_>) -> Bound<'_, PyAny> {
    PyBool::new(py, true).to_owned().into_any()
}

/// The function of a bound method, which is what `frappe.whitelist` marked.
fn function_of<'py>(method: &Bound<'py, PyAny>) -> R<'py> {
    Ok(method
        .getattr_opt("__func__")?
        .unwrap_or_else(|| method.clone()))
}

/// Refuse a method that stock's class has and RFrappe's lacks by its name, not as one that does not exist.
fn refuse_unbuilt(doc: &Bound<'_, PyAny>, method: &Bound<'_, PyAny>) -> PyResult<()> {
    match crate::stock_attributes::unbuilt(doc, method)? {
        Some((path, _)) => Err(PyNotImplementedError::new_err(format!(
            "{path} is not implemented in RFrappe yet"
        ))),
        None => Ok(()),
    }
}

/// The document a client names (`dt`, `dn`), read from the database.
fn stored_document<'py>(dt: &Bound<'py, PyAny>, dn: Bound<'py, PyAny>) -> R<'py> {
    let py = dt.py();
    let f = frappe(py)?;
    let dn = if dn.is_truthy()? { dn } else { dt.clone() }; // a Single
    if !dn.is_instance_of::<PyString>() && !dn.is_instance_of::<PyInt>() {
        f.getattr("throw")?
            .call1(("'dn' must be a string or an integer",))?;
    }
    f.getattr("get_doc")?
        .call((dt, dn), Some(&kw(py, &[("check_permission", yes(py))])?))
}

/// The document a client sends (`docs`): with the right to read the stored one if there is one, and only
/// while it is as the client read it.
fn sent_document(docs: Bound<'_, PyAny>) -> R<'_> {
    let py = docs.py();
    let f = frappe(py)?;
    let docs = f.getattr("parse_json")?.call1((docs,))?;
    let doc = f.getattr("get_doc")?.call1((docs,))?;
    let (doctype, name) = (doc.getattr("doctype")?, doc.getattr("name")?);
    let stored = !doc.call_method0("is_new")?.is_truthy()?
        || doc.getattr("meta")?.getattr("issingle")?.is_truthy()?
        || f.getattr("db")?
            .call_method1("exists", (&doctype, &name))?
            .is_truthy()?;
    if stored {
        f.getattr("has_permission")?.call(
            (doctype, "read", name),
            Some(&kw(py, &[("throw", yes(py))])?),
        )?;
    } else {
        doc.call_method1("check_permission", ("read",))?;
    }
    doc.setattr("_original_modified", doc.getattr("modified")?)?;
    doc.call_method0("check_if_latest")?;
    Ok(doc)
}

#[pyfunction]
fn handler_run_doc_method<'py>(
    py: Python<'py>,
    method: Bound<'py, PyAny>,
    docs: Bound<'py, PyAny>,
    dt: Bound<'py, PyAny>,
    dn: Bound<'py, PyAny>,
    arg: Bound<'py, PyAny>,
    args: Bound<'py, PyAny>,
) -> PyResult<()> {
    let f = frappe(py)?;
    let args = if args.is_truthy()? {
        args
    } else {
        either(arg, args)?
    };
    let doc = if dt.is_truthy()? {
        stored_document(&dt, dn)?
    } else {
        sent_document(docs)?
    };
    if !doc.is_truthy()? {
        f.getattr("throw_permission_error")?.call0()?;
    }
    let args = match f.getattr("parse_json")?.call1((&args,)) {
        Ok(parsed) => parsed,
        Err(e) if e.is_instance_of::<PyValueError>(py) => args,
        Err(e) => return Err(e),
    };
    refuse_unbuilt(&doc, &method)?;
    let object = py
        .module("builtins")?
        .call_method1("getattr", (&doc, &method))?;
    let function = function_of(&object)?;
    is_whitelisted(py, &function)?;
    is_valid_http_method(py, &function)?;

    let names = py
        .module("inspect")?
        .getattr("signature")?
        .call1((&object,))?
        .getattr("parameters")?;
    let count = names.len()?;
    let run = doc.getattr("run_method")?;
    let response = if count == 0 || (count == 1 && names.contains("self")?) {
        run.call1((&method,))?
    } else if names.contains("args")? || !args.is_instance_of::<PyDict>() {
        run.call1((&method, args))?
    } else {
        run.call((&method,), Some(args.cast::<PyDict>()?))?
    };

    doc.call_method0("apply_fieldlevel_read_permissions")?;
    let answer = f.getattr("response")?;
    answer.getattr("docs")?.call_method1("append", (&doc,))?;
    if response.is_none() {
        return Ok(());
    }
    let as_csv = local(py)?
        .getattr("form_dict")?
        .call_method1("get", ("as_csv",))?;
    if f.getattr("cint")?.call1((as_csv,))?.is_truthy()? {
        let filename = f
            .getattr("_")?
            .call1((doc.getattr("doctype")?,))?
            .call_method1("replace", (" ", ""))?;
        py.module("frappe.utils.csvutils")?
            .getattr("build_csv_response")?
            .call1((response, filename))?;
        return Ok(());
    }
    answer.set_item("message", response)?;
    py.module("frappe.monitor")?
        .getattr("add_data_to_monitor")?
        .call((), Some(&kw(py, &[("methodname", method)])?))?;
    Ok(())
}

/// `a or b`, for values.
fn either<'py>(a: Bound<'py, PyAny>, b: Bound<'py, PyAny>) -> R<'py> {
    Ok(if a.is_truthy()? { a } else { b })
}

/// `v2.execute_doc_method(doctype, name, method)`: the method of a stored document. The whole form is the
/// method's arguments, and the HTTP method decides which right the user needs.
pub(crate) fn execute_doc_method_v2<'py>(
    py: Python<'py>,
    doctype: &str,
    name: &str,
    method: &str,
) -> R<'py> {
    let f = frappe(py)?;
    let doc = f.getattr("get_doc")?.call1((doctype, name))?;
    doc.call_method1("is_whitelisted", (method,))?;
    is_valid_http_method(py, &function_of(&doc.getattr(method)?)?)?;
    let http_method = local(py)?.getattr("request")?.getattr("method")?;
    let rights = kw(
        py,
        &[
            ("GET", s(py, "read")),
            ("POST", s(py, "write")),
            ("QUERY", s(py, "read")),
        ],
    )?;
    let right = rights.as_any().get_item(http_method)?; // HEAD has none: KeyError
    doc.call_method1("check_permission", (right,))?;
    let form = local(py)?.getattr("form_dict")?;
    let result = doc
        .getattr("run_method")?
        .call((method,), Some(form.cast::<PyDict>()?))?;
    doc.call_method0("apply_fieldlevel_read_permissions")?;
    f.getattr("response")?
        .getattr("docs")?
        .call_method1("append", (doc.call_method0("as_dict")?,))?;
    Ok(result)
}

/// `Document.is_whitelisted(method_name)`.
#[pyfunction]
fn doc_is_whitelisted(
    py: Python<'_>,
    doc: Bound<'_, PyAny>,
    method_name: Bound<'_, PyAny>,
) -> PyResult<()> {
    refuse_unbuilt(&doc, &method_name)?;
    let method = py
        .module("builtins")?
        .call_method1("getattr", (doc, &method_name, none(py)))?;
    if !method.is_truthy()? {
        let e = py
            .module("werkzeug.exceptions")?
            .getattr("NotFound")?
            .call1((format!("Method {} not found", method_name.str()?),))?;
        return Err(PyErr::from_value(e));
    }
    is_whitelisted(py, &function_of(&method)?)
}

/// `Document.discard()`: a draft that will never be submitted becomes cancelled, by db_set.
#[pyfunction]
fn doc_discard(py: Python<'_>, doc: Bound<'_, PyAny>) -> PyResult<()> {
    let f = frappe(py)?;
    doc.setattr("_action", "discard")?;
    doc.call_method0("check_if_locked")?;
    doc.call_method0("set_user_and_timestamp")?;
    doc.call_method0("check_if_latest")?;
    let docstatus = doc.getattr("docstatus")?;
    if !docstatus.call_method0("is_draft")?.is_truthy()? {
        let msg = tr_s(py, "Only draft documents can be discarded")?;
        let args = PyTuple::new(py, [s(py, &msg), docstatus])?;
        return Err(PyErr::from_value(
            f.getattr("ValidationError")?.call1(args)?,
        ));
    }
    let flags = doc.getattr("flags")?;
    if !flags.getattr("ignore_permissions")?.is_truthy()? {
        f.getattr("has_permission")?.call(
            (doc.getattr("doctype")?, "write", doc.getattr("name")?),
            Some(&kw(py, &[("throw", yes(py))])?),
        )?;
    }
    doc.call_method1("run_method", ("before_discard",))?;
    let cancelled = py
        .module("frappe.model.docstatus")?
        .getattr("DocStatus")?
        .getattr("CANCELLED")?;
    doc.call_method1("db_set", ("docstatus", cancelled))?;
    doc.delattr("_action")?;
    doc.call_method1("run_method", ("on_discard",))?;
    Ok(())
}

pub(crate) fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_function(wrap_pyfunction!(handler_run_doc_method, module)?)?;
    module.add_function(wrap_pyfunction!(doc_is_whitelisted, module)?)?;
    module.add_function(wrap_pyfunction!(doc_discard, module)?)?;
    Ok(())
}
