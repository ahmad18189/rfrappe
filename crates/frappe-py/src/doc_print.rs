//! BOT-03 batch 1c: what a print, a template and `safer_get_meta` ask a document and its metadata:
//! formatted values, labels, hidden fields, permission levels and passwords
//! (frappe:frappe/model/document.py:1327-1350, 3027-3039, 3508-3517, 3548-3619) and the metadata as
//! plain data (frappe:frappe/model/meta.py:180-181, 970-981, 1077-1099).

use crate::desk_assign::{b, db, mattr, none, o};
use crate::imports::Modules;
use crate::utils::{builtin, frappe, kw, s, R};
use pyo3::prelude::*;
use pyo3::types::{PyBool, PyFloat, PyInt, PyList, PyString};

fn field<'py>(doc: &Bound<'py, PyAny>, fieldname: &Bound<'py, PyAny>) -> R<'py> {
    doc.getattr("meta")?.call_method1("get_field", (fieldname,))
}

/// `get_label_from_fieldname` (:3027-3039).
#[pyfunction]
fn doc_get_label<'py>(
    py: Python<'py>,
    doc: Bound<'py, PyAny>,
    fieldname: Bound<'py, PyAny>,
) -> R<'py> {
    let df = field(&doc, &fieldname)?;
    if df.is_truthy()? {
        let label = df.getattr("label")?;
        if label.is_truthy()? {
            return frappe(py)?.getattr("_")?.call1((label,));
        }
    }
    Ok(none(py))
}

/// `is_dummy_password` (:3516-3517): nothing but asterisks.
#[pyfunction]
fn doc_is_dummy_password(py: Python<'_>, pwd: Bound<'_, PyAny>) -> PyResult<bool> {
    let letters = builtin(py, "set")?.call1((pwd,))?;
    s(py, "").call_method1("join", (letters,))?.eq("*")
}

/// `get_password` (:3508-3514).
#[pyfunction]
fn doc_get_password<'py>(
    py: Python<'py>,
    doc: Bound<'py, PyAny>,
    fieldname: Bound<'py, PyAny>,
    raise_exception: Bound<'py, PyAny>,
) -> R<'py> {
    let value = doc.call_method1("get", (&fieldname,))?;
    if value.is_truthy()?
        && !doc
            .call_method1("is_dummy_password", (&value,))?
            .is_truthy()?
    {
        return Ok(value);
    }
    mattr(py, "frappe.utils.password", "get_decrypted_password")?.call(
        (doc.getattr("doctype")?, doc.getattr("name")?, fieldname),
        Some(&kw(py, &[("raise_exception", raise_exception)])?),
    )
}

/// `get_formatted` (:3548-3579).
#[pyfunction]
#[allow(clippy::too_many_arguments)]
fn doc_get_formatted<'py>(
    py: Python<'py>,
    this: Bound<'py, PyAny>,
    fieldname: Bound<'py, PyAny>,
    doc: Bound<'py, PyAny>,
    currency: Bound<'py, PyAny>,
    absolute_value: Bound<'py, PyAny>,
    translated: Bound<'py, PyAny>,
    format: Bound<'py, PyAny>,
) -> R<'py> {
    let mut df = field(&this, &fieldname)?;
    if !df.is_truthy()? {
        df = mattr(py, "frappe.model.meta", "get_default_df")?.call1((&fieldname,))?;
    }
    let mut currency = currency;
    if df.is_truthy()? && df.getattr("fieldtype")?.eq("Currency")? && !currency.is_truthy()? {
        let source = df.call_method1("get", ("options",))?;
        if source.is_truthy()? {
            let value = this.call_method1("get", (source,))?;
            if value.is_truthy()? {
                currency = db(py)?.getattr("get_value")?.call(
                    ("Currency", value),
                    Some(&kw(py, &[("cache", b(py, true))])?),
                )?;
            }
        }
    }
    let mut value = this.call_method1("get", (&fieldname,))?;
    if translated.is_truthy()? {
        value = frappe(py)?.getattr("_")?.call1((value,))?;
    }
    let doc = if doc.is_truthy()? {
        doc
    } else {
        match this.getattr_opt("parent_doc")? {
            Some(parent) if parent.is_truthy()? => parent,
            _ => this.clone(),
        }
    };
    let absolute =
        absolute_value.is_truthy()? || doc.call_method1("get", ("absolute_value",))?.is_truthy()?;
    if absolute && (value.is_instance_of::<PyInt>() || value.is_instance_of::<PyFloat>()) {
        value = this.call_method1("get", (&fieldname,))?.abs()?;
    }
    mattr(py, "frappe.utils.formatters", "format_value")?.call(
        (value,),
        Some(&kw(
            py,
            &[
                ("df", df),
                ("doc", doc),
                ("currency", currency),
                ("format", format),
            ],
        )?),
    )
}

/// `is_print_hide` (:3581-3608).
#[pyfunction]
fn doc_is_print_hide<'py>(
    py: Python<'py>,
    doc: Bound<'py, PyAny>,
    fieldname: Bound<'py, PyAny>,
    df: Bound<'py, PyAny>,
) -> R<'py> {
    let meta_df = field(&doc, &fieldname)?;
    let has_meta_df = meta_df.is_truthy()?;
    if has_meta_df
        && meta_df
            .call_method1("get", ("__print_hide",))?
            .is_truthy()?
    {
        return Ok(b(py, true));
    }
    let mut hide = o(py, 0)?;
    if doc.call_method1("get", (&fieldname,))?.eq(0)?
        && !doc.getattr("meta")?.getattr("istable")?.is_truthy()?
    {
        // `(df and df.x) or (meta_df and meta_df.x)`
        hide = if df.is_truthy()? {
            df.getattr("print_hide_if_no_value")?
        } else {
            df.clone()
        };
        if !hide.is_truthy()? {
            hide = if has_meta_df {
                meta_df.getattr("print_hide_if_no_value")?
            } else {
                meta_df.clone()
            };
        }
    }
    if hide.is_truthy()? {
        return Ok(hide);
    }
    if df.is_truthy()? {
        let own = df.getattr("print_hide")?;
        if !own.is_none() {
            return Ok(own);
        }
    }
    if has_meta_df {
        return meta_df.getattr("print_hide");
    }
    Ok(hide)
}

/// `in_format_data` (:3610-3619). A document that is no child row has the parent None in stock too,
/// so the answer for it is always yes.
#[pyfunction]
fn doc_in_format_data(doc: Bound<'_, PyAny>, fieldname: Bound<'_, PyAny>) -> PyResult<bool> {
    let parent = match doc.getattr_opt("parent_doc")? {
        Some(parent) => parent,
        None => doc,
    };
    match parent.getattr_opt("format_data_map")? {
        Some(shown) => shown.contains(fieldname),
        None => Ok(true),
    }
}

// ---- metadata ------------------------------------------------------------------------------------

/// `get_default_df` (meta.py:970-981).
#[pyfunction]
fn model_get_default_df<'py>(py: Python<'py>, fieldname: Bound<'py, PyAny>) -> R<'py> {
    let model = py.module("frappe.model")?;
    if !model.getattr("default_fields")?.contains(&fieldname)?
        && !model.getattr("child_table_fields")?.contains(&fieldname)?
    {
        return Ok(none(py));
    }
    let name = fieldname.extract::<String>().unwrap_or_default();
    let kind = match name.as_str() {
        "creation" | "modified" => "Datetime",
        "idx" | "docstatus" => "Int",
        "owner" | "modified_by" => "Link",
        _ => "Data",
    };
    let mut args = vec![("fieldname", fieldname), ("fieldtype", s(py, kind))];
    if kind == "Link" {
        args.push(("options", s(py, "User")));
    }
    frappe(py)?
        .getattr("_dict")?
        .call((), Some(&kw(py, &args)?))
}

// ---- the right to print (frappe:frappe/www/printview.py) ---------------------------------------

/// `validate_print_permission` (printview.py:612-626).
#[pyfunction]
fn printview_validate_print_permission<'py>(
    py: Python<'py>,
    doc: Bound<'py, PyAny>,
) -> PyResult<()> {
    let f = frappe(py)?;
    if f.getattr("flags")?
        .getattr("ignore_print_permissions")?
        .is_truthy()?
    {
        return Ok(());
    }
    let doctype = doc.getattr("doctype")?;
    for ptype in ["read", "print"] {
        if f.getattr("has_permission")?
            .call1((&doctype, ptype, &doc))?
            .is_truthy()?
        {
            return Ok(());
        }
    }
    if f.getattr("has_website_permission")?
        .call1((&doc,))?
        .is_truthy()?
    {
        return Ok(());
    }
    let key = f.getattr("form_dict")?.getattr("key")?;
    if key.is_instance_of::<PyString>() && key.is_truthy()? {
        let answer = mattr(py, PRINTVIEW, "validate_key")?.call1((key, &doc))?;
        if !answer.is(PyBool::new(py, false)) {
            return Ok(());
        }
    }
    doc.call_method1("_handle_permission_failure", ("print",))?;
    Ok(())
}

const PRINTVIEW: &str = "frappe.www.printview";

/// `validate_key` (printview.py:654-666): None for a key of this document, False for any other.
#[pyfunction]
fn printview_validate_key<'py>(
    py: Python<'py>,
    key: Bound<'py, PyAny>,
    doc: Bound<'py, PyAny>,
) -> R<'py> {
    let f = frappe(py)?;
    let filters = kw(
        py,
        &[
            ("reference_doctype", doc.getattr("doctype")?),
            ("reference_docname", doc.getattr("name")?),
            ("key", key),
        ],
    )?;
    let expiry = f.getattr("get_cached_value")?.call1((
        "Document Share Key",
        filters,
        PyList::new(py, ["expires_on"])?,
    ))?;
    if expiry.is_none() {
        return o(py, false);
    }
    if mattr(py, PRINTVIEW, "is_expired")?
        .call1((expiry.get_item(0)?,))?
        .is_truthy()?
    {
        let class = mattr(py, "frappe.exceptions", "LinkExpired")?;
        return Err(PyErr::from_value(class.call0()?));
    }
    Ok(none(py))
}

/// `DocumentShareKey.before_insert` (frappe:frappe/core/doctype/document_share_key/document_share_key.py:25-30).
#[pyfunction]
fn share_key_before_insert(py: Python<'_>, doc: Bound<'_, PyAny>) -> PyResult<()> {
    let f = frappe(py)?;
    let length = py.module("random")?.call_method1("randrange", (25, 35))?;
    let key = f
        .getattr("generate_hash")?
        .call((), Some(&kw(py, &[("length", length)])?))?;
    doc.setattr("key", key)?;
    if doc.getattr("expires_on")?.is_truthy()?
        || doc.getattr("flags")?.getattr("no_expiry")?.is_truthy()?
    {
        return Ok(());
    }
    let mut days = f
        .getattr("get_system_settings")?
        .call1(("document_share_key_expiry",))?;
    if !days.is_truthy()? {
        days = o(py, 90)?;
    }
    let expires_on = mattr(py, "frappe.utils", "add_days")?
        .call((py.None(),), Some(&kw(py, &[("days", days)])?))?;
    doc.setattr("expires_on", expires_on)
}

/// `has_website_permission` (frappe:frappe/__init__.py:670-706): the document's own method, else every
/// hook for its DocType, else no.
#[pyfunction]
fn frappe_has_website_permission<'py>(
    py: Python<'py>,
    doc: Bound<'py, PyAny>,
    ptype: Bound<'py, PyAny>,
    user: Bound<'py, PyAny>,
    verbose: Bound<'py, PyAny>,
    mut doctype: Bound<'py, PyAny>,
) -> R<'py> {
    let f = frappe(py)?;
    let user = if user.is_truthy()? {
        user
    } else {
        f.getattr("session")?.getattr("user")?
    };
    let mut doc = doc;
    if doc.is_truthy()? {
        if doc.is_instance_of::<PyString>() {
            doc = f.getattr("get_lazy_doc")?.call1((doctype, doc))?;
        }
        doctype = doc.getattr("doctype")?;
        if doc
            .getattr("flags")?
            .getattr("ignore_permissions")?
            .is_truthy()?
        {
            return o(py, true);
        }
        if let Some(own) = doc.getattr_opt("has_website_permission")? {
            return own.call((ptype, user), Some(&kw(py, &[("verbose", verbose)])?));
        }
    }
    let hooks = f.getattr("get_hooks")?.call1(("has_website_permission",))?;
    if !hooks.is_truthy()? {
        return o(py, false);
    }
    let methods = hooks.call_method1("get", (doctype, PyList::empty(py)))?;
    if !methods.is_truthy()? {
        return o(py, false);
    }
    for method in methods.try_iter()? {
        let answer = f.getattr("call")?.call(
            (method?,),
            Some(&kw(
                py,
                &[
                    ("doc", doc.clone()),
                    ("ptype", ptype.clone()),
                    ("user", user.clone()),
                    ("verbose", verbose.clone()),
                ],
            )?),
        )?;
        if !answer.is_truthy()? {
            return o(py, false);
        }
    }
    o(py, true)
}

pub(crate) fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    macro_rules! add {
        ($($f:ident),* $(,)?) => { $( m.add_function(wrap_pyfunction!($f, m)?)?; )* };
    }
    add!(
        doc_get_label,
        doc_is_dummy_password,
        doc_get_password,
        doc_get_formatted,
        doc_is_print_hide,
        doc_in_format_data,
        model_get_default_df,
        printview_validate_print_permission,
        printview_validate_key,
        share_key_before_insert,
        frappe_has_website_permission,
    );
    Ok(())
}
