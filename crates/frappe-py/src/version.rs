//! The Version controller (frappe:frappe/core/doctype/version/version.py:13-91) and `get_diff`
//! (:94-209), which `Document.save_version` (frappe:frappe/model/document.py:1919-1943) runs for
//! every DocType with `track_changes` (ToDo, Comment, DocShare among them: BOT-03 batch 5b).
//!
//! A changed value is formatted with `get_formatted` (frappe:frappe/model/document.py:3548-3579,
//! frappe:frappe/utils/formatters.py:26-153) before it is compared and stored. The formats built
//! are the ones whose result is the value or a string rule: Data and the other plain types,
//! Check, Int, Text/Small Text/Long Text, Select, Link and Dynamic Link (without link titles) and
//! Text Editor. A change of any other fieldtype (dates, numbers with precision, currency, duration,
//! Markdown, Table MultiSelect) fails visibly.

use crate::desk_assign::{b, db, none};
use crate::imports::Modules;
use crate::utils::{frappe, kw, not_built, s, R};
use pyo3::prelude::*;
use pyo3::types::{PyDict, PyList, PyTuple};

const NO_VALUE_FIELDS: &[&str] = &[
    "Section Break",
    "Column Break",
    "Tab Break",
    "Attachment Gallery",
    "HTML",
    "Table",
    "Table MultiSelect",
    "Button",
    "Image",
    "Fold",
    "Heading",
    "Vue Component",
];
const TABLE_FIELDS: &[&str] = &["Table", "Table MultiSelect"];
const DATETIME_FIELDS: &[&str] = &["Datetime", "Date", "Time"];
const BLACKLISTED: &[&str] = &["Markdown Editor", "Text Editor", "Code", "HTML Editor"];

/// `FIELDTYPES_TO_IGNORE` (:10): no_value_fields that are not tables.
fn ignored(fieldtype: &str) -> bool {
    NO_VALUE_FIELDS.contains(&fieldtype) && !TABLE_FIELDS.contains(&fieldtype)
}

fn fstr(obj: &Bound<'_, PyAny>, key: &str) -> PyResult<String> {
    let v = obj.getattr(key)?;
    if v.is_none() {
        return Ok(String::new());
    }
    Ok(v.str()?.to_string())
}

fn cstr<'py>(py: Python<'py>, v: &Bound<'py, PyAny>) -> R<'py> {
    frappe(py)?.getattr("utils")?.getattr("cstr")?.call1((v,))
}

/// `doc.get_formatted(fieldname)` for the built fieldtypes.
fn get_formatted<'py>(py: Python<'py>, doc: &Bound<'py, PyAny>, df: &Bound<'py, PyAny>) -> R<'py> {
    let f = frappe(py)?;
    let fieldname = df.getattr("fieldname")?;
    let fieldtype = fstr(df, "fieldtype")?;
    let val = doc.call_method1("get", (&fieldname,))?;
    let value = if val.is_none() { s(py, "") } else { val };
    match fieldtype.as_str() {
        "Int" => {
            if value.eq("")? {
                return Ok(value);
            }
            if value.eq(0)? && df.getattr("print_hide_if_no_value")?.is_truthy()? {
                return Ok(s(py, ""));
            }
            cstr(py, &f.getattr("utils")?.getattr("cint")?.call1((&value,))?)
        }
        "Text" | "Small Text" | "Long Text" => {
            let block = py
                .module("re")?
                .call_method1("search", (r"(<br|<div|<p)", &value))?;
            if !block.is_truthy()? {
                return f
                    .getattr("safe_decode")?
                    .call1((&value,))?
                    .call_method1("replace", ("\n", "<br>"));
            }
            Ok(value)
        }
        "Text Editor" => Ok(s(
            py,
            &format!("<div class='ql-snow'>{}</div>", value.str()?),
        )),
        "Link" | "Dynamic Link" => {
            let parent = doc.getattr_opt("parent_doc")?.filter(|p| !p.is_none());
            let owner = parent.unwrap_or_else(|| doc.clone());
            if owner.call_method1("get", ("__link_titles",))?.is_truthy()?
                && df.getattr("options")?.is_truthy()?
            {
                return Err(not_built(
                    "get_formatted of a Link with __link_titles",
                    "frappe:frappe/utils/formatters.py:135-147",
                ));
            }
            Ok(value)
        }
        "Select" => {
            if value.is_instance_of::<pyo3::types::PyString>() {
                let context = df.getattr("parent")?;
                let context = if context.is_truthy()? {
                    context
                } else {
                    s(py, "")
                };
                return f
                    .getattr("_")?
                    .call((&value,), Some(&kw(py, &[("context", context)])?));
            }
            Ok(value)
        }
        // formatters.py:65-69.
        "Date" => f.getattr("utils")?.getattr("formatdate")?.call1((&value,)),
        "Datetime" => f
            .getattr("utils")?
            .getattr("format_datetime")?
            .call1((&value,)),
        "Time" | "Currency" | "Float" | "Percent" | "Markdown Editor" | "Table MultiSelect"
        | "Duration" => Err(not_built(
            &format!("get_formatted of a {fieldtype} field in a Version diff"),
            "frappe:frappe/utils/formatters.py:65-133",
        )),
        _ => Ok(value),
    }
}

/// `get_diff(old, new, for_child=False, compare_cancelled=False)` (version.py:94-209).
#[pyfunction]
#[pyo3(signature = (old, new, for_child=false, compare_cancelled=false))]
fn version_get_diff<'py>(
    py: Python<'py>,
    old: Bound<'py, PyAny>,
    new: Bound<'py, PyAny>,
    for_child: bool,
    compare_cancelled: bool,
) -> R<'py> {
    let f = frappe(py)?;
    if !new.is_truthy()? {
        return Ok(none(py));
    }
    let flags = new.getattr("flags")?;
    let out = f.getattr("_dict")?.call(
        (),
        Some(&kw(
            py,
            &[
                ("changed", PyList::empty(py).into_any()),
                ("added", PyList::empty(py).into_any()),
                ("removed", PyList::empty(py).into_any()),
                ("row_changed", PyList::empty(py).into_any()),
                ("data_import", flags.getattr("via_data_import")?),
                ("updater_reference", flags.getattr("updater_reference")?),
            ],
        )?),
    )?;
    let (changed, added, removed, row_changed) = (
        out.getattr("changed")?,
        out.getattr("added")?,
        out.getattr("removed")?,
        out.getattr("row_changed")?,
    );
    let mut amended_from = none(py);
    let mut old_row_name_field = "name";
    if !for_child {
        amended_from = new.call_method1("get", ("amended_from",))?;
        if amended_from.is_truthy()? && amended_from.eq(old.getattr("name")?)? {
            old_row_name_field = "_amended_from";
        }
    }
    for df in new.getattr("meta")?.getattr("fields")?.try_iter()? {
        let df = df?;
        let fieldtype = fstr(&df, "fieldtype")?;
        if ignored(&fieldtype)
            || df
                .getattr_opt("is_virtual")?
                .is_some_and(|v| v.is_truthy().unwrap_or(false))
        {
            continue;
        }
        let fieldname = df.getattr("fieldname")?;
        let mut old_value = old.call_method1("get", (&fieldname,))?;
        let mut new_value = new.call_method1("get", (&fieldname,))?;
        if fieldtype == "Link" || fieldtype == "Dynamic Link" {
            old_value = cstr(py, &old_value)?;
            new_value = cstr(py, &new_value)?;
        }
        if DATETIME_FIELDS.contains(&fieldtype.as_str())
            && old_value.is_none()
            && new_value.eq("")?
        {
            new_value = none(py);
        }
        if !for_child && TABLE_FIELDS.contains(&fieldtype.as_str()) {
            let old_rows_by_name = PyDict::new(py);
            for d in old_value.try_iter()? {
                let d = d?;
                old_rows_by_name.set_item(d.getattr("name")?, &d)?;
            }
            let found_rows = pyo3::types::PySet::empty(py)?;
            for (i, d) in new_value.try_iter()?.enumerate() {
                let d = d?;
                let mut old_row_name = d
                    .getattr_opt(old_row_name_field)?
                    .unwrap_or_else(|| none(py));
                if compare_cancelled && amended_from.is_truthy()? && old_value.len()? > i {
                    old_row_name = old_value.get_item(i)?.getattr("name")?;
                }
                if old_row_name.is_truthy()? && old_rows_by_name.contains(&old_row_name)? {
                    found_rows.add(&old_row_name)?;
                    let diff = version_get_diff(
                        py,
                        old_rows_by_name.get_item(&old_row_name)?.unwrap(),
                        d.clone(),
                        true,
                        false,
                    )?;
                    if diff.is_truthy()? && diff.getattr("changed")?.is_truthy()? {
                        row_changed.call_method1(
                            "append",
                            (PyTuple::new(
                                py,
                                [
                                    fieldname.clone(),
                                    i.into_pyobject(py)?.into_any(),
                                    d.getattr("name")?,
                                    diff.getattr("changed")?,
                                ],
                            )?,),
                        )?;
                    }
                } else {
                    added.call_method1(
                        "append",
                        (PyList::new(
                            py,
                            [fieldname.clone(), d.call_method0("as_dict")?],
                        )?,),
                    )?;
                }
            }
            for d in old_value.try_iter()? {
                let d = d?;
                if !found_rows.contains(d.getattr("name")?)? {
                    removed.call_method1(
                        "append",
                        (PyList::new(
                            py,
                            [fieldname.clone(), d.call_method0("as_dict")?],
                        )?,),
                    )?;
                }
            }
        } else if old_value.ne(&new_value)? {
            if !BLACKLISTED.contains(&fieldtype.as_str()) {
                let odf = old
                    .getattr("meta")?
                    .call_method1("get_field", (&fieldname,))?;
                let ndf = new
                    .getattr("meta")?
                    .call_method1("get_field", (&fieldname,))?;
                if old_value.is_truthy()? {
                    old_value = get_formatted(py, &old, if odf.is_none() { &df } else { &odf })?;
                }
                if new_value.is_truthy()? {
                    new_value = get_formatted(py, &new, if ndf.is_none() { &df } else { &ndf })?;
                }
            }
            if old_value.ne(&new_value)? {
                let doctype = new.getattr("doctype")?;
                let doctype = if doctype.is_truthy()? {
                    doctype
                } else {
                    old.getattr("doctype")?
                };
                if doctype.is_truthy()? {
                    let meta = f.getattr("get_meta")?.call1((&doctype,))?;
                    let field_meta = meta.call_method1("get_field", (&fieldname,))?;
                    if field_meta.is_truthy()? && field_meta.getattr("fieldtype")?.eq("Link")? {
                        let options = field_meta.getattr("options")?;
                        let link_meta = f.getattr("get_meta")?.call1((&options,))?;
                        if link_meta.getattr("show_title_field_in_link")?.is_truthy()? {
                            let title_field = link_meta.call_method0("get_title_field")?;
                            if title_field.ne("name")? {
                                let (mut ot, mut nt) = (s(py, ""), s(py, ""));
                                let filters = PyDict::new(py);
                                filters.set_item(
                                    "name",
                                    PyTuple::new(
                                        py,
                                        [
                                            s(py, "in"),
                                            PyTuple::new(py, [&old_value, &new_value])?.into_any(),
                                        ],
                                    )?,
                                )?;
                                let result = db(py)?.call_method1(
                                    "get_values",
                                    (
                                        &options,
                                        filters,
                                        PyList::new(py, [s(py, "name"), title_field])?,
                                    ),
                                )?;
                                for r in result.try_iter()? {
                                    let r = r?;
                                    if r.get_item(0)?.eq(&old_value)? {
                                        ot = r.get_item(1)?;
                                    } else if r.get_item(0)?.eq(&new_value)? {
                                        nt = r.get_item(1)?;
                                    }
                                }
                                changed.call_method1(
                                    "append",
                                    (PyTuple::new(py, [fieldname.clone(), ot, nt])?,),
                                )?;
                                continue;
                            }
                        }
                    }
                }
                changed.call_method1(
                    "append",
                    (PyTuple::new(py, [fieldname.clone(), old_value, new_value])?,),
                )?;
            }
        }
    }
    if !for_child {
        for key in ["name", "docstatus"] {
            let (o, n) = (old.getattr(key)?, new.getattr(key)?);
            if o.ne(&n)? {
                changed.call_method1("append", (PyList::new(py, [s(py, key), o, n])?,))?;
            }
        }
    }
    for l in [&changed, &added, &removed, &row_changed] {
        if l.is_truthy()? {
            return Ok(out);
        }
    }
    Ok(none(py))
}

/// `Version.set_impersonator(data)` (:31-39).
#[pyfunction]
fn version_set_impersonator(py: Python<'_>, data: Bound<'_, PyAny>) -> PyResult<()> {
    let session = crate::utils::local(py)?.getattr_opt("session")?;
    let Some(session) = session.filter(|s| s.is_truthy().unwrap_or(false)) else {
        return Ok(());
    };
    let sdata = session.getattr("data")?;
    for key in ["impersonated_by", "audit_user"] {
        let v = sdata.call_method1("get", (key,))?;
        if v.is_truthy()? {
            data.set_item(key, v)?;
        }
    }
    Ok(())
}

fn as_json<'py>(py: Python<'py>, data: &Bound<'py, PyAny>) -> R<'py> {
    frappe(py)?.getattr("as_json")?.call(
        (data,),
        Some(&kw(
            py,
            &[
                ("indent", none(py)),
                ("separators", PyTuple::new(py, [",", ":"])?.into_any()),
            ],
        )?),
    )
}

/// `Version.update_version_info(old, new)` (:22-27), `set_diff` (:41-51) and `for_insert` (:53-67).
#[pyfunction]
fn version_update_version_info(
    py: Python<'_>,
    this: Bound<'_, PyAny>,
    old: Bound<'_, PyAny>,
    new: Bound<'_, PyAny>,
) -> PyResult<bool> {
    let module = py.module("frappe.core.doctype.version.version")?;
    if !old.is_truthy()? {
        let updater_reference = new.getattr("flags")?.getattr("updater_reference")?;
        if !updater_reference.is_truthy()? {
            return Ok(false);
        }
        let data = PyDict::new(py);
        data.set_item("creation", new.getattr("creation")?)?;
        data.set_item("updater_reference", updater_reference)?;
        data.set_item("created_by", new.getattr("owner")?)?;
        this.call_method1("set_impersonator", (&data,))?;
        this.setattr("ref_doctype", new.getattr("doctype")?)?;
        this.setattr("docname", new.getattr("name")?)?;
        this.setattr("data", as_json(py, &data)?)?;
        return Ok(true);
    }
    let diff = module.getattr("get_diff")?.call1((&old, &new))?;
    if !diff.is_truthy()? {
        return Ok(false);
    }
    this.call_method1("set_impersonator", (&diff,))?;
    this.setattr("ref_doctype", new.getattr("doctype")?)?;
    this.setattr("docname", new.getattr("name")?)?;
    this.setattr("data", as_json(py, &diff)?)?;
    Ok(true)
}

/// The tail of `save_version` (frappe:frappe/model/document.py:1932-1942), after its guards.
pub(crate) fn save_version_tail(
    py: Python<'_>,
    doc: &Bound<'_, PyAny>,
    before: Option<Bound<'_, PyAny>>,
) -> PyResult<()> {
    let f = frappe(py)?;
    let mut doc_to_compare = before.unwrap_or_else(|| none(py));
    if !doc_to_compare.is_truthy()? {
        let amended_from = doc.call_method1("get", ("amended_from",))?;
        if amended_from.is_truthy()? {
            doc_to_compare = f
                .getattr("get_doc")?
                .call1((doc.getattr("doctype")?, amended_from))?;
        }
    }
    let version = f.getattr("new_doc")?.call1(("Version",))?;
    if !doc_to_compare.is_truthy()?
        && !doc
            .getattr("flags")?
            .getattr("updater_reference")?
            .is_truthy()?
    {
        return Ok(());
    }
    if version
        .call_method1("update_version_info", (doc_to_compare, doc))?
        .is_truthy()?
    {
        version.call_method(
            "insert",
            (),
            Some(&kw(py, &[("ignore_permissions", b(py, true))])?),
        )?;
    }
    Ok(())
}

pub(crate) fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_function(wrap_pyfunction!(version_get_diff, module)?)?;
    module.add_function(wrap_pyfunction!(version_set_impersonator, module)?)?;
    module.add_function(wrap_pyfunction!(version_update_version_info, module)?)?;
    Ok(())
}
