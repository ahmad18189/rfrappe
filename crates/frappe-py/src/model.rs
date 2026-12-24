//! BOT-03 batch 4a: the document helpers of `frappe.model` and `frappe` (copy, cached and single
//! documents, the last document, precision, bulk insert, the dynamic link map, `delete_fields`)
//! and the lazy child tables. Rust owns these (ARC-01); the Python layer keeps stock's names.
//!
//! Stock sources are `frappe:frappe/model/document.py` unless named. Every statement goes
//! through `frappe.db` (decision 0006), with stock's text.
//!
//! Document cache (decision 0005, item 2): RFrappe never reads or writes stock's
//! `document_cache::*` keys, because a pickled Document is not portable between the two
//! Document classes. `get_cached_doc` keeps the document on `frappe.local` for the rest of the
//! request, as stock's request-local tier (`frappe.local.cache`, frappe:frappe/utils/
//! redis_wrapper.py:72-150) does; `clear_document_cache` drops it and deletes stock's key on
//! every path stock deletes it, so a stock worker sharing the Redis never serves a stale copy.

use crate::doc::{none, Doc};
use crate::imports::Modules;
use crate::site::Ctx;
use crate::utils::{frappe, kw, local, s};
use frappe_core::model as consts;
use pyo3::exceptions::PyImportError;
use pyo3::prelude::*;
use pyo3::types::{PyDict, PyFrozenSet, PyList, PySet, PyString, PyTuple};

type R<'py> = PyResult<Bound<'py, PyAny>>;

/// The `frappe.local` attribute holding the request's cached documents (`get_cached_doc`).
pub(crate) const DOC_CACHE: &str = "rfrappe_document_cache";
/// The `frappe.local` attribute holding `frappe.client_cache.get_doc`'s documents: stock keeps
/// those apart from `frappe.cache`'s (redis_wrapper.py:483-510), so RFrappe does too.
pub(crate) const CLIENT_DOC_CACHE: &str = "rfrappe_client_document_cache";

fn tuple<'py>(py: Python<'py>, items: &[&str]) -> R<'py> {
    Ok(PyTuple::new(py, items)?.into_any())
}

/// The `frappe.model` constants (frappe:frappe/model/__init__.py:8-160), by stock name.
#[pyfunction]
fn constants(py: Python<'_>) -> PyResult<Bound<'_, PyDict>> {
    let out = PyDict::new(py);
    for (name, items, is_set) in consts::CONSTANTS {
        let value = if *is_set {
            PySet::new(py, *items)?.into_any()
        } else {
            tuple(py, items)?
        };
        out.set_item(*name, value)?;
    }
    for (name, items) in [
        ("NO_VALUE_FIELDS", consts::NO_VALUE_FIELDS),
        ("DEFAULT_FIELDS", consts::DEFAULT_FIELDS),
        ("OPTIONAL_FIELDS", consts::OPTIONAL_FIELDS),
        ("CORE_DOCTYPES", consts::CORE_DOCTYPES_LIST),
    ] {
        out.set_item(name, PyFrozenSet::new(py, items)?)?;
    }
    let std_fields = PyList::empty(py);
    for (fieldname, fieldtype, label, options) in consts::STD_FIELDS {
        let d = PyDict::new(py);
        d.set_item("fieldname", fieldname)?;
        d.set_item("fieldtype", fieldtype)?;
        d.set_item("label", label)?;
        if let Some(o) = options {
            d.set_item("options", o)?;
        }
        std_fields.append(d)?;
    }
    out.set_item("std_fields", std_fields)?;
    Ok(out)
}

fn db(py: Python<'_>) -> R<'_> {
    frappe(py)?.getattr("db")
}

/// `delete_fields(args_dict, delete=0)` (frappe:frappe/model/__init__.py:163-218), MariaDB.
#[pyfunction]
#[pyo3(signature = (args_dict, delete=None))]
fn delete_fields<'py>(
    py: Python<'py>,
    args_dict: &Bound<'py, PyAny>,
    delete: Option<Bound<'py, PyAny>>,
) -> PyResult<()> {
    let delete = match delete {
        Some(d) => d.is_truthy()?,
        None => false,
    };
    for dt in args_dict.try_iter()? {
        let dt = dt?;
        let fields = args_dict.get_item(&dt)?;
        if !fields.is_truthy()? {
            continue;
        }
        let filters = PyDict::new(py);
        filters.set_item("parent", &dt)?;
        filters.set_item(
            "fieldname",
            PyTuple::new(py, [s(py, "in"), fields.clone()])?,
        )?;
        db(py)?.call_method1("delete", ("DocField", filters))?;
        if !delete {
            continue;
        }
        if db(py)?
            .call_method1("get_value", ("DocType", &dt, "issingle"))?
            .is_truthy()?
        {
            let filters = PyDict::new(py);
            filters.set_item("doctype", &dt)?;
            filters.set_item("field", PyTuple::new(py, [s(py, "in"), fields.clone()])?)?;
            db(py)?.call_method1("delete", ("Singles", filters))?;
            continue;
        }
        // frappe.db.describe(dt) (frappe:frappe/database/mariadb/database.py:281-283).
        let described = db(py)?.call_method1("sql", (format!("DESC `tab{}`", dt.str()?),))?;
        let existing = PyList::empty(py);
        if described.is_truthy()? {
            for e in described.try_iter()? {
                existing.append(e?.get_item(0)?)?;
            }
        }
        let builtins = py.module("builtins")?;
        let need = builtins
            .getattr("set")?
            .call1((&fields,))?
            .call_method1("__and__", (builtins.getattr("set")?.call1((existing,))?,))?;
        if !need.is_truthy()? {
            continue;
        }
        // mariadb implicitly commits before DDL, make it explicit (:204-206).
        db(py)?.call_method0("commit")?;
        let mut drops = Vec::new();
        for f in need.try_iter()? {
            drops.push(format!("DROP COLUMN `{}`", f?.str()?));
        }
        let query = format!("ALTER TABLE `tab{}` {}", dt.str()?, drops.join(", "));
        db(py)?.call_method1("sql", (query,))?;
    }
    Ok(())
}

// ---- precision -----------------------------------------------------------------------------

/// `get_field_currency(df, doc)` (frappe:frappe/model/meta.py:888-937).
pub(crate) fn get_field_currency<'py>(
    py: Python<'py>,
    df: &Bound<'py, PyAny>,
    doc: Option<&Bound<'py, PyAny>>,
) -> R<'py> {
    let options = df.call_method1("get", ("options",))?;
    let Some(doc) = doc.filter(|d| !d.is_none()) else {
        return Ok(none(py));
    };
    if !options.is_truthy()? || !doc.is_truthy()? {
        return Ok(none(py));
    }
    let local = local(py)?;
    if !local
        .getattr_opt("field_currency")?
        .is_some_and(|v| v.is_truthy().unwrap_or(false))
    {
        local.setattr("field_currency", frappe(py)?.getattr("_dict")?.call0()?)?;
    }
    let fc = local.getattr("field_currency")?;
    let fieldname = df.getattr("fieldname")?;
    let lookup = |key: Bound<'py, PyAny>| -> R<'py> {
        fc.call_method1("get", (key, PyDict::new(py)))?
            .call_method1("get", (&fieldname,))
    };
    let doctype = doc.getattr("doctype")?;
    let name = doc.getattr("name")?;
    let parent = doc.call_method1("get", ("parent",))?;
    let key = |a: &Bound<'py, PyAny>, b: &Bound<'py, PyAny>| -> PyResult<Bound<'py, PyAny>> {
        Ok(PyTuple::new(py, [a.clone(), b.clone()])?.into_any())
    };
    let known = lookup(key(&doctype, &name)?)?.is_truthy()?
        || (parent.is_truthy()? && lookup(key(&doctype, &parent)?)?.is_truthy()?);
    if !known {
        let mut ref_docname = if parent.is_truthy()? {
            parent.clone()
        } else {
            name.clone()
        };
        let mut currency = none(py);
        let opts_text: String = frappe(py)?
            .getattr("utils")?
            .getattr("cstr")?
            .call1((&options,))?
            .extract()?;
        if opts_text.contains(':') {
            let split = options.call_method1("split", (":",))?;
            if split.len()? == 3
                && doc
                    .call_method1("get", (split.get_item(1)?,))?
                    .is_truthy()?
            {
                currency = get_cached_value(
                    py,
                    split.get_item(0)?,
                    doc.call_method1("get", (split.get_item(1)?,))?,
                    Some(split.get_item(2)?),
                    false,
                )?;
            }
        } else {
            currency = doc.call_method1("get", (&options,))?;
            let parenttype = doc.call_method1("get", ("parenttype",))?;
            if parenttype.is_truthy()? {
                if currency.is_truthy()? {
                    ref_docname = name.clone();
                } else if frappe(py)?
                    .getattr("get_meta")?
                    .call1((&parenttype,))?
                    .call_method1("has_field", (&options,))?
                    .is_truthy()?
                {
                    currency = db(py)?.call_method1(
                        "get_value",
                        (&parenttype, doc.getattr("parent")?, &options),
                    )?;
                    if !currency.is_truthy()? {
                        if let Some(p) = doc.getattr_opt("parent_doc")?.filter(|p| !p.is_none()) {
                            if p.is_truthy()? {
                                currency = p.call_method1("get", (&options,))?;
                            }
                        }
                    }
                }
            }
        }
        if currency.is_truthy()? {
            fc.call_method1(
                "setdefault",
                (
                    key(&doctype, &ref_docname)?,
                    frappe(py)?.getattr("_dict")?.call0()?,
                ),
            )?
            .call_method1("setdefault", (&fieldname, &currency))?;
        }
    }
    let first = lookup(key(&doctype, &name)?)?;
    if first.is_truthy()? {
        return Ok(first);
    }
    if !parent.is_truthy()? {
        return Ok(parent);
    }
    lookup(key(&doctype, &parent)?)
}

/// `get_precision_from_currency_format(currency)` (frappe:frappe/model/meta.py:957-967).
fn precision_from_currency_format(py: Python<'_>, currency: &Bound<'_, PyAny>) -> PyResult<i64> {
    let use_currency = crate::utils::system_setting(py, "use_number_format_from_currency")?;
    let mut number_format = crate::utils::number_format(py)?;
    if use_currency.is_truthy()? {
        let fmt = crate::utils::currency_value(py, currency, "number_format")?;
        if fmt.is_truthy()? {
            let text: String = fmt.extract()?;
            number_format = frappe_core::utils::num::NumberFormat::from_string(&text)
                .ok_or_else(|| pyo3::exceptions::PyKeyError::new_err(text))?;
        }
    }
    Ok(number_format.precision)
}

/// `get_field_precision(df, doc=None, currency=None)` (frappe:frappe/model/meta.py:940-954).
#[pyfunction]
#[pyo3(signature = (df, doc=None, currency=None))]
pub(crate) fn get_field_precision<'py>(
    py: Python<'py>,
    df: &Bound<'py, PyAny>,
    doc: Option<Bound<'py, PyAny>>,
    currency: Option<Bound<'py, PyAny>>,
) -> PyResult<i64> {
    let cint = |v: &Bound<'py, PyAny>| -> PyResult<i64> {
        frappe(py)?
            .getattr("utils")?
            .getattr("cint")?
            .call1((v,))?
            .extract()
    };
    let precision = df.getattr("precision")?;
    if precision.is_truthy()? {
        return cint(&precision);
    }
    if df.getattr("fieldtype")?.eq("Currency")? {
        if let Some(p) = crate::utils::currency_precision(py)? {
            return Ok(p);
        }
        let currency = match currency.filter(|c| c.is_truthy().unwrap_or(false)) {
            Some(c) => c,
            None => get_field_currency(py, df, doc.as_ref())?,
        };
        return precision_from_currency_format(py, &currency);
    }
    let default = db(py)?.call_method1("get_default", ("float_precision",))?;
    let p = cint(&default)?;
    Ok(if p != 0 { p } else { 3 })
}

/// `frappe.get_precision(doctype, fieldname, currency=None, doc=None)` (frappe:frappe/
/// __init__.py:719-725).
#[pyfunction]
#[pyo3(signature = (doctype, fieldname, currency=None, doc=None))]
fn get_precision<'py>(
    py: Python<'py>,
    doctype: &Bound<'py, PyAny>,
    fieldname: &Bound<'py, PyAny>,
    currency: Option<Bound<'py, PyAny>>,
    doc: Option<Bound<'py, PyAny>>,
) -> PyResult<i64> {
    let df = frappe(py)?
        .getattr("get_meta")?
        .call1((doctype,))?
        .call_method1("get_field", (fieldname,))?;
    get_field_precision(py, &df, doc, currency)
}

// ---- documents -----------------------------------------------------------------------------

fn get_doc<'py>(
    py: Python<'py>,
    args: &Bound<'py, PyTuple>,
    kwargs: Option<&Bound<'py, PyDict>>,
) -> R<'py> {
    frappe(py)?.getattr("get_doc")?.call(args, kwargs)
}

fn document_class(py: Python<'_>) -> R<'_> {
    py.module("frappe.model.document")?.getattr("Document")
}

/// `copy_doc(doc, ignore_no_copy=True)` (:3954-3993).
#[pyfunction]
#[pyo3(signature = (doc, ignore_no_copy=true))]
fn copy_doc<'py>(py: Python<'py>, doc: &Bound<'py, PyAny>, ignore_no_copy: bool) -> R<'py> {
    let mut fields_to_clear = vec!["name", "owner", "creation", "modified", "modified_by"];
    if !frappe(py)?.getattr("in_test")?.is_truthy()? {
        fields_to_clear.push("docstatus");
    }
    let proxy = py.module("types")?.getattr("MappingProxyType")?;
    let d = if doc.is_instance(&document_class(py)?)? {
        doc.call_method0("as_dict")?
    } else if doc.is_instance(&proxy)? {
        py.module("builtins")?.getattr("dict")?.call1((doc,))?
    } else {
        doc.clone()
    };
    let copied = py.module("copy")?.getattr("deepcopy")?.call1((d,))?;
    let newdoc = get_doc(py, &PyTuple::new(py, [copied])?, None)?;
    let remove_no_copy = |d: &Bound<'py, PyAny>| -> PyResult<()> {
        let filters = PyDict::new(py);
        filters.set_item("no_copy", 1)?;
        let fields = d
            .getattr("meta")?
            .call_method1("get", ("fields", filters))?;
        for df in fields.try_iter()? {
            let fieldname = df?.getattr("fieldname")?;
            if d.hasattr(fieldname.cast::<PyString>()?)? {
                d.call_method1("set", (fieldname, none(py)))?;
            }
        }
        Ok(())
    };
    newdoc.call_method1("set", ("__islocal", 1))?;
    for f in fields_to_clear
        .iter()
        .chain(["amended_from", "amendment_date"].iter())
    {
        newdoc.call_method1("set", (*f, none(py)))?;
    }
    if !ignore_no_copy {
        remove_no_copy(&newdoc)?;
    }
    for child in newdoc.call_method0("get_all_children")?.try_iter()? {
        let child = child?;
        child.call_method1("set", ("__islocal", 1))?;
        for f in &fields_to_clear {
            child.call_method1("set", (*f, none(py)))?;
        }
        if !ignore_no_copy {
            remove_no_copy(&child)?;
        }
    }
    Ok(newdoc)
}

/// `get_document_cache_key(doctype, name)` (:4058-4059).
fn document_cache_key(doctype: &Bound<'_, PyAny>, name: &Bound<'_, PyAny>) -> PyResult<String> {
    Ok(format!(
        "document_cache::{}::{}",
        doctype.str()?,
        name.str()?
    ))
}

/// `can_cache_doc(args)` (:4041-4055).
fn can_cache_doc(args: &Bound<'_, PyTuple>) -> PyResult<Option<String>> {
    if args.is_empty() {
        return Ok(None);
    }
    let doctype = args.get_item(0)?;
    let name = if args.len() == 1 || args.get_item(1)?.is_none() {
        doctype.clone()
    } else {
        args.get_item(1)?
    };
    if doctype.is_instance_of::<PyString>() && name.is_instance_of::<PyString>() {
        return Ok(Some(document_cache_key(&doctype, &name)?));
    }
    Ok(None)
}

/// The request's document store on `frappe.local` (created on first use).
fn store<'py>(py: Python<'py>, attr: &str) -> PyResult<Bound<'py, PyDict>> {
    let local = local(py)?;
    if let Some(d) = local.getattr_opt(attr)? {
        if let Ok(d) = d.cast_into::<PyDict>() {
            return Ok(d);
        }
    }
    let d = PyDict::new(py);
    local.setattr(attr, &d)?;
    Ok(d)
}

/// Stock's "Replace cache if stale one exists" (frappe:frappe/desk/form/load.py:42-45): the
/// shared copy is deleted rather than written, and the live document takes its place for the rest
/// of the request, as `set_value` puts it in `frappe.local.cache` (decision 0007, A). A copy this
/// request made is one that exists in stock's Redis too.
pub(crate) fn replace_cached_document<'py>(
    py: Python<'py>,
    doctype: &Bound<'py, PyAny>,
    name: &Bound<'py, PyAny>,
    doc: &Bound<'py, PyAny>,
) -> PyResult<()> {
    let args = PyTuple::new(py, [doctype, name])?;
    if let Some(key) = can_cache_doc(&args)? {
        let shared = crate::cache::unlink_document(py, &key)?;
        let store = store(py, DOC_CACHE)?;
        if shared || store.contains(&key)? {
            store.set_item(key, doc)?;
        }
    }
    Ok(())
}

/// Drop the request's cached documents of `doctype` (one name or all), from both stores.
pub(crate) fn forget_documents(py: Python<'_>, doctype: &str, name: Option<&str>) -> PyResult<()> {
    let local = local(py)?;
    let prefix = format!("document_cache::{doctype}::");
    for attr in [DOC_CACHE, CLIENT_DOC_CACHE] {
        let Some(d) = local.getattr_opt(attr)? else {
            continue;
        };
        let Ok(d) = d.cast_into::<PyDict>() else {
            continue;
        };
        let stale: Vec<Bound<'_, PyAny>> = d
            .keys()
            .iter()
            .filter(|k| {
                k.extract::<String>().is_ok_and(|k| match name {
                    Some(n) => k == format!("{prefix}{n}"),
                    None => k.starts_with(&prefix),
                })
            })
            .collect();
        for k in stale {
            d.del_item(k)?;
        }
    }
    Ok(())
}

/// `get_cached_doc(*args, **kwargs)` (:4020-4035), on the request-local tier only.
#[pyfunction]
#[pyo3(signature = (*args, **kwargs))]
fn get_cached_doc<'py>(
    py: Python<'py>,
    args: &Bound<'py, PyTuple>,
    kwargs: Option<&Bound<'py, PyDict>>,
) -> R<'py> {
    let key = can_cache_doc(args)?;
    let cache = store(py, DOC_CACHE)?;
    if let Some(k) = &key {
        if let Some(doc) = cache.get_item(k)? {
            if doc.is_truthy()? {
                return Ok(doc);
            }
        }
    }
    let doc = get_doc(py, args, kwargs)?;
    let key = match key {
        Some(k) => k,
        None => document_cache_key(&doc.getattr("doctype")?, &doc.getattr("name")?)?,
    };
    cache.set_item(key, &doc)?;
    Ok(doc)
}

/// `get_cached_value(doctype, name, fieldname="name", as_dict=False)` (:4083-4100).
#[pyfunction]
#[pyo3(signature = (doctype, name, fieldname=None, as_dict=false))]
pub(crate) fn get_cached_value<'py>(
    py: Python<'py>,
    doctype: Bound<'py, PyAny>,
    name: Bound<'py, PyAny>,
    fieldname: Option<Bound<'py, PyAny>>,
    as_dict: bool,
) -> R<'py> {
    let fieldname = fieldname.unwrap_or_else(|| s(py, "name"));
    let args = PyTuple::new(py, [doctype, name])?;
    let doc = match get_cached_doc(py, &args, None) {
        Ok(doc) => doc,
        Err(e) if e.is_instance(py, &frappe(py)?.getattr("DoesNotExistError")?) => {
            frappe(py)?.getattr("clear_last_message")?.call0()?;
            return Ok(none(py));
        }
        Err(e) => return Err(e),
    };
    if fieldname.is_instance_of::<PyString>() {
        if as_dict {
            frappe(py)?
                .getattr("throw")?
                .call1(("Cannot make dict for single fieldname",))?;
        }
        return doc.call_method1("get", (fieldname,));
    }
    let names: Vec<Bound<'py, PyAny>> = fieldname.try_iter()?.collect::<PyResult<_>>()?;
    let mut values = Vec::new();
    for f in &names {
        values.push(doc.call_method1("get", (f,))?);
    }
    if as_dict {
        let pairs = PyList::empty(py);
        for (f, v) in names.iter().zip(values) {
            pairs.append(PyTuple::new(py, [f.clone(), v])?)?;
        }
        return frappe(py)?.getattr("_dict")?.call1((pairs,));
    }
    Ok(PyList::new(py, values)?.into_any())
}

/// `get_single_value(setting, fieldname, /, *, as_dict=False)` (:4103-4109).
#[pyfunction]
#[pyo3(signature = (setting, fieldname, /, *, as_dict=false))]
fn get_single_value<'py>(
    py: Python<'py>,
    setting: Bound<'py, PyAny>,
    fieldname: Bound<'py, PyAny>,
    as_dict: bool,
) -> R<'py> {
    get_cached_value(py, setting.clone(), setting, Some(fieldname), as_dict)
}

/// `get_last_doc(doctype, filters=None, order_by="creation desc", *, for_update=False)`
/// (:4112-4124).
#[pyfunction]
#[pyo3(signature = (doctype, filters=None, order_by=None, *, for_update=false))]
fn get_last_doc<'py>(
    py: Python<'py>,
    doctype: Bound<'py, PyAny>,
    filters: Option<Bound<'py, PyAny>>,
    order_by: Option<Bound<'py, PyAny>>,
    for_update: bool,
) -> R<'py> {
    let filters = filters.unwrap_or_else(|| none(py));
    let order_by = order_by.unwrap_or_else(|| s(py, "creation desc"));
    let d = frappe(py)?.getattr("get_all")?.call(
        (&doctype,),
        Some(&kw(
            py,
            &[
                ("filters", filters),
                ("limit_page_length", 1i64.into_pyobject(py)?.into_any()),
                ("order_by", order_by),
                ("pluck", s(py, "name")),
            ],
        )?),
    )?;
    if d.is_truthy()? {
        let args = PyTuple::new(py, [doctype, d.get_item(0)?])?;
        let kwargs = kw(
            py,
            &[(
                "for_update",
                pyo3::types::PyBool::new(py, for_update)
                    .to_owned()
                    .into_any(),
            )],
        )?;
        return get_doc(py, &args, Some(&kwargs));
    }
    let exc = frappe(py)?
        .getattr("DoesNotExistError")?
        .call((), Some(&kw(py, &[("doctype", doctype)])?))?;
    Err(PyErr::from_value(exc))
}

/// `get_single(doctype)` (:4127-4129).
#[pyfunction]
fn get_single<'py>(py: Python<'py>, doctype: Bound<'py, PyAny>) -> R<'py> {
    get_doc(py, &PyTuple::new(py, [doctype.clone(), doctype])?, None)
}

/// `ClientCache.get_doc(doctype, name=None)` (frappe:frappe/utils/redis_wrapper.py:629-638): the
/// generator is `frappe.get_doc(doctype, name)`; RFrappe keeps the document for the request.
#[pyfunction]
#[pyo3(signature = (doctype, name=None))]
fn client_cache_get_doc<'py>(
    py: Python<'py>,
    doctype: Bound<'py, PyAny>,
    name: Option<Bound<'py, PyAny>>,
) -> R<'py> {
    let name = match name.filter(|n| n.is_truthy().unwrap_or(false)) {
        Some(n) => n,
        None => doctype.clone(),
    };
    let key = document_cache_key(&doctype, &name)?;
    let cache = store(py, CLIENT_DOC_CACHE)?;
    if let Some(doc) = cache.get_item(&key)? {
        return Ok(doc);
    }
    let doc = get_doc(py, &PyTuple::new(py, [doctype, name])?, None)?;
    cache.set_item(key, &doc)?;
    Ok(doc)
}

/// `ClientCache.delete_value(key)` (frappe:frappe/utils/redis_wrapper.py:622-627): the shared
/// key, this process's copy, and `frappe.cache`'s request-local copy, which is RFrappe's
/// request store for a document key.
#[pyfunction]
fn client_cache_delete_value(py: Python<'_>, key: &str) -> PyResult<()> {
    crate::cache::delete_shared(py, key)?;
    let local = local(py)?;
    for attr in [DOC_CACHE, CLIENT_DOC_CACHE] {
        if let Some(d) = local.getattr_opt(attr)? {
            if let Ok(d) = d.cast_into::<PyDict>() {
                if d.contains(key)? {
                    d.del_item(key)?;
                }
            }
        }
    }
    Ok(())
}

// ---- bulk insert ---------------------------------------------------------------------------

/// `_document_values_generator(documents, columns)` (:3821-3834), lazy as stock's generator is:
/// each document's timestamps and owner are set when `frappe.db.bulk_insert` takes its row.
#[pyclass]
struct DocumentValues {
    docs: Vec<Py<PyAny>>,
    columns: Vec<String>,
    next: usize,
}

#[pymethods]
impl DocumentValues {
    fn __iter__(slf: PyRef<'_, Self>) -> PyRef<'_, Self> {
        slf
    }

    fn __next__<'py>(
        mut slf: PyRefMut<'py, Self>,
        py: Python<'py>,
    ) -> PyResult<Option<Bound<'py, PyAny>>> {
        let Some(doc) = slf.docs.get(slf.next).map(|d| d.bind(py).clone()) else {
            return Ok(None);
        };
        slf.next += 1;
        let columns = slf.columns.clone();
        drop(slf);
        let now = py.module("frappe.utils")?.getattr("now")?.call0()?;
        doc.setattr("creation", &now)?;
        doc.setattr("modified", &now)?;
        let user = frappe(py)?.getattr("session")?.getattr("user")?;
        doc.setattr("owner", &user)?;
        doc.setattr("modified_by", &user)?;
        let t = pyo3::types::PyBool::new(py, true).to_owned().into_any();
        let values = doc.call_method(
            "get_valid_dict",
            (),
            Some(&kw(
                py,
                &[
                    ("convert_dates_to_str", t.clone()),
                    ("ignore_nulls", t.clone()),
                    ("ignore_virtual", t),
                ],
            )?),
        )?;
        let mut row = Vec::new();
        for col in &columns {
            row.push(values.call_method1("get", (col.as_str(),))?);
        }
        Ok(Some(PyTuple::new(py, row)?.into_any()))
    }
}

/// `bulk_insert(doctype, documents, ignore_duplicates=False, chunk_size=1000,
/// commit_chunks=False)` (:3772-3818). The Python wrapper (python/frappe/model/document.py)
/// holds the defaults and passes every argument; `chunk_size` goes to `itertools.islice` as
/// given, so None makes one batch of every document, as stock's `islice(documents, None)`.
#[pyfunction]
fn bulk_insert<'py>(
    py: Python<'py>,
    doctype: String,
    documents: &Bound<'py, PyAny>,
    ignore_duplicates: bool,
    chunk_size: Bound<'py, PyAny>,
    commit_chunks: bool,
) -> PyResult<()> {
    let ctx = Ctx::new(py)?;
    let meta = ctx.meta(&doctype)?;
    // valid_column_map, a dict in stock: a child DocType named twice keeps its first position
    // and its last table field.
    let mut columns: Vec<(String, Vec<String>)> = vec![(
        doctype.clone(),
        crate::permissions::valid_columns(&ctx, &meta)?,
    )];
    let tables: Vec<(String, String)> = meta
        .meta
        .table_fields(false)
        .into_iter()
        .map(|df| (df.fieldname.clone(), df.options.clone().unwrap_or_default()))
        .collect();
    for (_, child) in &tables {
        let child_meta = ctx.meta(child)?;
        let cols = crate::permissions::valid_columns(&ctx, &child_meta)?;
        match columns.iter_mut().find(|(dt, _)| dt == child) {
            Some(entry) => entry.1 = cols,
            None => columns.push((child.clone(), cols)),
        }
    }
    let islice = py.module("itertools")?.getattr("islice")?;
    let documents = py
        .module("builtins")?
        .getattr("iter")?
        .call1((documents,))?;
    loop {
        let batch: Vec<Bound<'py, PyAny>> = islice
            .call1((&documents, &chunk_size))?
            .try_iter()?
            .collect::<PyResult<_>>()?;
        if batch.is_empty() {
            break;
        }
        let mut values: Vec<(String, Vec<Py<PyAny>>)> = vec![(
            doctype.clone(),
            batch.iter().map(|d| d.clone().unbind()).collect(),
        )];
        for (fieldname, child) in &tables {
            let mut rows = Vec::new();
            for doc in &batch {
                for ch in doc.call_method1("get", (fieldname.as_str(),))?.try_iter()? {
                    rows.push(ch?.unbind());
                }
            }
            match values.iter_mut().find(|(dt, _)| dt == child) {
                Some(entry) => entry.1 = rows,
                None => values.push((child.clone(), rows)),
            }
        }
        for (dt, docs) in values {
            let cols = columns
                .iter()
                .find(|(d, _)| *d == dt)
                .map(|(_, c)| c.clone())
                .unwrap_or_default();
            let gen = Py::new(
                py,
                DocumentValues {
                    docs,
                    columns: cols.clone(),
                    next: 0,
                },
            )?;
            db(py)?.call_method(
                "bulk_insert",
                (dt.as_str(), PyList::new(py, &cols)?, gen),
                Some(&kw(
                    py,
                    &[(
                        "ignore_duplicates",
                        pyo3::types::PyBool::new(py, ignore_duplicates)
                            .to_owned()
                            .into_any(),
                    )],
                )?),
            )?;
        }
        if commit_chunks {
            db(py)?.call_method0("commit")?;
        }
    }
    Ok(())
}

// ---- dynamic links -------------------------------------------------------------------------

/// `dynamic_link_queries` (frappe:frappe/model/dynamic_links.py:10-25), byte for byte.
const DYNAMIC_LINK_QUERIES: [&str; 2] = [
    "select `tabDocField`.parent,\n\t\t`tabDocType`.read_only, `tabDocType`.in_create,\n\t\t`tabDocField`.fieldname, `tabDocField`.options\n\tfrom `tabDocField`, `tabDocType`\n\twhere `tabDocField`.fieldtype='Dynamic Link' and\n\t`tabDocType`.`name`=`tabDocField`.parent and `tabDocType`.is_virtual = 0 and `tabDocField`.is_virtual = 0\n\torder by `tabDocType`.read_only, `tabDocType`.in_create",
    "select `tabCustom Field`.dt as parent,\n\t\t`tabDocType`.read_only, `tabDocType`.in_create,\n\t\t`tabCustom Field`.fieldname, `tabCustom Field`.options\n\tfrom `tabCustom Field`, `tabDocType`\n\twhere `tabCustom Field`.fieldtype='Dynamic Link' and\n\t`tabDocType`.`name`=`tabCustom Field`.dt\n\torder by `tabDocType`.read_only, `tabDocType`.in_create",
];

/// `fetch_distinct_link_doctypes(doctype, fieldname)` (dynamic_links.py:68-84): stock's shared
/// key `dynamic_link_map::{doctype}::{fieldname}`, a `list` of the linked DocTypes, 12 hours.
fn fetch_distinct_link_doctypes<'py>(py: Python<'py>, doctype: &str, fieldname: &str) -> R<'py> {
    let key = consts::dynamic_link_map_key(doctype, fieldname);
    if let Some(v) = crate::cache::get_value_opt(py, &key)? {
        return Ok(v);
    }
    let doctypes = db(py)?.call_method(
        "sql",
        (format!("select distinct `{fieldname}` from `tab{doctype}`"),),
        Some(&kw(
            py,
            &[(
                "pluck",
                pyo3::types::PyBool::new(py, true).to_owned().into_any(),
            )],
        )?),
    )?;
    crate::cache::set_value_ex(py, &key, &doctypes, 12 * 60 * 60)?;
    Ok(doctypes)
}

/// `invalidate_distinct_link_doctypes(doctype, fieldname, linked_doctype)`
/// (frappe:frappe/model/dynamic_links.py:87-100), called for every Dynamic Link a save checks
/// (`_get_link_doctype`, frappe:frappe/model/document.py:3160-3171). When the shared list of
/// linked DocTypes exists and lacks `linked_doctype`, the key is deleted now (local tier and
/// Redis), this request's map is dropped, and the key is deleted again after commit.
pub(crate) fn invalidate_distinct_link_doctypes(
    py: Python<'_>,
    doctype: &str,
    fieldname: &str,
    linked_doctype: &str,
) -> PyResult<()> {
    let key = consts::dynamic_link_map_key(doctype, fieldname);
    // `doctypes = frappe.cache.get_value(key)`; `if doctypes is None or not isinstance(doctypes,
    // list): return` (:91-94).
    let Some(doctypes) = crate::cache::get_value_opt(py, &key)? else {
        return Ok(());
    };
    if !doctypes.is_instance_of::<PyList>() || doctypes.contains(linked_doctype)? {
        return Ok(());
    }
    // :98-100.
    crate::cache::delete_value(py, &key)?;
    local(py)?.setattr("dynamic_link_map", py.None())?;
    let again = pyo3::types::PyCFunction::new_closure(
        py,
        None,
        None,
        move |args: &Bound<'_, PyTuple>, _kw: Option<&Bound<'_, PyDict>>| -> PyResult<()> {
            crate::cache::delete_value(args.py(), &key)
        },
    )?;
    db(py)?
        .getattr("after_commit")?
        .call_method1("add", (again,))?;
    Ok(())
}

/// `get_dynamic_link_map(for_delete=False)` (dynamic_links.py:28-52).
#[pyfunction]
#[pyo3(signature = (for_delete=false))]
pub(crate) fn get_dynamic_link_map<'py>(py: Python<'py>, for_delete: bool) -> R<'py> {
    let _ = for_delete;
    let local = local(py)?;
    let cached = local
        .getattr_opt("dynamic_link_map")?
        .filter(|v| !v.is_none());
    if let Some(map) = cached {
        if !frappe(py)?.getattr("in_test")?.is_truthy()? {
            return Ok(map);
        }
    }
    let map = PyDict::new(py);
    let mut links = Vec::new();
    for q in DYNAMIC_LINK_QUERIES {
        let rows = db(py)?.call_method(
            "sql",
            (q,),
            Some(&kw(
                py,
                &[(
                    "as_dict",
                    pyo3::types::PyBool::new(py, true).to_owned().into_any(),
                )],
            )?),
        )?;
        for r in rows.try_iter()? {
            links.push(r?);
        }
    }
    let missing = db(py)?.getattr("TableMissingError")?;
    for df in links {
        let parent = df.getattr("parent")?;
        let meta = frappe(py)?.getattr("get_meta")?.call1((&parent,))?;
        if meta.getattr("issingle")?.is_truthy()? {
            map.call_method1("setdefault", (meta.getattr("name")?, PyList::empty(py)))?
                .call_method1("append", (&df,))?;
            continue;
        }
        let parent_s: String = parent.extract()?;
        let options: String = df.getattr("options")?.extract()?;
        match fetch_distinct_link_doctypes(py, &parent_s, &options) {
            Ok(doctypes) => {
                for dt in doctypes.try_iter()? {
                    map.call_method1("setdefault", (dt?, PyList::empty(py)))?
                        .call_method1("append", (&df,))?;
                }
            }
            Err(e) if e.is_instance(py, &missing) => {}
            Err(e) => return Err(e),
        }
    }
    local.setattr("dynamic_link_map", &map)?;
    Ok(map.into_any())
}

// ---- lazy child tables -----------------------------------------------------------------------

/// `LazyChildTable` (:3933-3951): a non-data descriptor that loads a child table when first
/// read, through the instance's `_load_child_table_from_db`.
#[pyclass(module = "frappe.model.document", name = "LazyChildTable", frozen)]
pub(crate) struct LazyChildTable {
    #[pyo3(get)]
    fieldname: String,
    #[pyo3(get)]
    doctype: String,
}

#[pymethods]
impl LazyChildTable {
    #[new]
    fn new(fieldname: String, doctype: String) -> Self {
        LazyChildTable { fieldname, doctype }
    }

    fn __get__<'py>(
        slf: Bound<'py, Self>,
        doc: Option<Bound<'py, PyAny>>,
        objtype: Option<Bound<'py, PyAny>>,
    ) -> R<'py> {
        let _ = objtype;
        let py = slf.py();
        let Some(doc) = doc.filter(|d| !d.is_none()) else {
            return Ok(slf.into_any());
        };
        let me = slf.get();
        let dict = doc.getattr("__dict__")?.cast_into::<PyDict>()?;
        if dict.contains(&me.fieldname)? {
            return Err(pyo3::exceptions::PyAssertionError::new_err(
                "Descriptor should not override existing values",
            ));
        }
        let children = doc.call_method1(
            "_load_child_table_from_db",
            (me.fieldname.as_str(), me.doctype.as_str()),
        )?;
        let children = if children.is_truthy()? {
            children
        } else {
            PyList::empty(py).into_any()
        };
        dict.set_item(&me.fieldname, PyList::empty(py))?;
        doc.call_method1("extend", (me.fieldname.as_str(), children))?;
        Ok(dict.get_item(&me.fieldname)?.unwrap_or_else(|| none(py)))
    }
}

/// Whether `doc`'s class has a lazy child table under `key` (then `self.get(key)` triggers it,
/// as `LazyDocument.get` does, :3902-3907).
pub(crate) fn lazy_table(doc: &Bound<'_, PyAny>, key: &str) -> PyResult<bool> {
    Ok(doc
        .get_type()
        .getattr_opt(key)?
        .is_some_and(|a| a.is_instance_of::<LazyChildTable>()))
}

/// `LazyDocument.load_children_from_db` (:3894-3900).
#[pyfunction]
fn lazy_forget_children(doc: &Bound<'_, PyAny>) -> PyResult<()> {
    let dict = doc.getattr("__dict__")?.cast_into::<PyDict>()?;
    for fieldname in doc.getattr("_table_fieldnames")?.try_iter()? {
        let fieldname = fieldname?;
        if dict.contains(&fieldname)? {
            dict.del_item(&fieldname)?;
        }
    }
    Ok(())
}

/// `get_lazy_doc` when the controller is missing (:390): stock raises `ImportError(doctype)`.
#[pyfunction]
fn lazy_controller_missing(doctype: String) -> PyErr {
    PyImportError::new_err(doctype)
}

/// `_load_child_table_from_db(fieldname, child_doctype)` (:604-624), with stock's text.
pub(crate) fn load_child_table<'py>(
    ctx: &Ctx<'py>,
    doc: &Doc<'py>,
    fieldname: &str,
    child: &str,
) -> R<'py> {
    let for_update = if doc.flag("for_update")? {
        "FOR UPDATE"
    } else {
        ""
    };
    let table = crate::quote_identifier(&format!("tab{child}"))?;
    let params = PyDict::new(ctx.py);
    params.set_item("parent", doc.name()?.str()?)?;
    params.set_item("parenttype", doc.doctype()?)?;
    params.set_item("parentfield", fieldname)?;
    db(ctx.py)?.call_method(
        "sql",
        (
            format!(
                "SELECT * FROM {table}\n\t\t\tWHERE `parent`= %(parent)s\n\t\t\t\tAND `parenttype`= %(parenttype)s\n\t\t\t\tAND `parentfield`= %(parentfield)s\n\t\t\tORDER BY `idx` ASC {for_update}"
            ),
            params,
        ),
        Some(&kw(ctx.py, &[("as_dict", pyo3::types::PyBool::new(ctx.py, true).to_owned().into_any())])?),
    )
}

pub(crate) fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_class::<LazyChildTable>()?;
    for f in [
        wrap_pyfunction!(constants, module)?,
        wrap_pyfunction!(delete_fields, module)?,
        wrap_pyfunction!(get_field_precision, module)?,
        wrap_pyfunction!(get_precision, module)?,
        wrap_pyfunction!(copy_doc, module)?,
        wrap_pyfunction!(get_cached_doc, module)?,
        wrap_pyfunction!(get_cached_value, module)?,
        wrap_pyfunction!(get_single_value, module)?,
        wrap_pyfunction!(get_last_doc, module)?,
        wrap_pyfunction!(get_single, module)?,
        wrap_pyfunction!(client_cache_get_doc, module)?,
        wrap_pyfunction!(client_cache_delete_value, module)?,
        wrap_pyfunction!(bulk_insert, module)?,
        wrap_pyfunction!(get_dynamic_link_map, module)?,
        wrap_pyfunction!(lazy_forget_children, module)?,
        wrap_pyfunction!(lazy_controller_missing, module)?,
    ] {
        let name: String = f.getattr("__name__")?.extract()?;
        module.add(format!("model_{name}"), f)?;
    }
    Ok(())
}
