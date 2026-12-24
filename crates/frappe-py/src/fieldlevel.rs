//! What a user may see and change of a document's fields (BOT-03 batch 5c): the removal of fields
//! above the user's permission level and the masks when a document is read
//! (frappe:frappe/model/document.py:550-575, 1214-1268), and their restoration from the database
//! before a save (:1270-1350, 3621-3664).
//!
//! The steps are Rust's; each value is read and set through the document and its Meta, so an app's
//! override of `get_permlevel_access`, `mask_fields` or `get` is called as in stock.

use crate::desk_assign::{b, db, none, session_user};
use crate::imports::Modules;
use crate::utils::{builtin, frappe, kw, s, R};
use pyo3::prelude::*;
use pyo3::types::{PyDict, PyList, PySet};

fn get<'py>(d: &Bound<'py, PyAny>, key: &Bound<'py, PyAny>) -> R<'py> {
    d.call_method1("get", (key,))
}

fn is_administrator(py: Python<'_>) -> PyResult<bool> {
    session_user(py)?.eq("Administrator")
}

fn get_meta<'py>(py: Python<'py>, doctype: &Bound<'py, PyAny>) -> R<'py> {
    frappe(py)?.getattr("get_meta")?.call1((doctype,))
}

/// `x or []`, as an iterator's items.
fn items<'py>(v: Bound<'py, PyAny>) -> PyResult<Vec<Bound<'py, PyAny>>> {
    if v.is_truthy()? {
        v.try_iter()?.collect()
    } else {
        Ok(Vec::new())
    }
}

/// `meta.get_table_fields(include_computed=...)`.
fn table_fields<'py>(
    py: Python<'py>,
    meta: &Bound<'py, PyAny>,
    include_computed: bool,
) -> PyResult<Vec<Bound<'py, PyAny>>> {
    items(meta.call_method(
        "get_table_fields",
        (),
        Some(&kw(py, &[("include_computed", b(py, include_computed))])?),
    )?)
}

/// `meta.get_masked_fields(parenttype=...)`.
fn masked_fields<'py>(
    py: Python<'py>,
    meta: &Bound<'py, PyAny>,
    parenttype: Option<Bound<'py, PyAny>>,
) -> R<'py> {
    let args = PyDict::new(py);
    if let Some(p) = parenttype {
        args.set_item("parenttype", p)?;
    }
    meta.call_method("get_masked_fields", (), Some(&args))
}

fn fieldname_set<'py>(py: Python<'py>, fields: &Bound<'py, PyAny>) -> R<'py> {
    let out = PySet::empty(py)?;
    for f in fields.try_iter()? {
        out.add(f?.getattr("fieldname")?)?;
    }
    Ok(out.into_any())
}

fn delattr(obj: &Bound<'_, PyAny>, name: &Bound<'_, PyAny>) -> PyResult<()> {
    obj.delattr(name.cast::<pyo3::types::PyString>()?)
}

fn hasattr(obj: &Bound<'_, PyAny>, name: &Bound<'_, PyAny>) -> PyResult<bool> {
    obj.hasattr(name.cast::<pyo3::types::PyString>()?)
}

// ---- reading -------------------------------------------------------------------------------------

/// `apply_fieldlevel_read_permissions(self)` (document.py:1214-1244).
#[pyfunction]
fn doc_apply_fieldlevel_read_permissions(py: Python<'_>, doc: Bound<'_, PyAny>) -> PyResult<()> {
    if is_administrator(py)? {
        return Ok(());
    }
    let meta = doc.getattr("meta")?;
    let mut all_flat = true;
    let mut fields = items(meta.getattr("fields")?)?;
    for t in table_fields(py, &meta, true)? {
        fields.extend(items(
            get_meta(py, &t.getattr("options")?)?.getattr("fields")?,
        )?);
    }
    for df in &fields {
        if !df.getattr("permlevel")?.eq(0)? {
            all_flat = false;
            break;
        }
    }
    if all_flat {
        doc.call_method0("mask_fields")?;
        return Ok(());
    }
    let has_access_to = doc.call_method1("get_permlevel_access", ("read",))?;
    let hidden = |df: &Bound<'_, PyAny>| -> PyResult<bool> {
        let permlevel = df.getattr("permlevel")?;
        Ok(permlevel.is_truthy()? && !has_access_to.contains(permlevel)?)
    };
    for df in items(meta.getattr("fields")?)? {
        let name = df.getattr("fieldname")?;
        if df.getattr("permlevel")?.is_truthy()? && hasattr(&doc, &name)? && hidden(&df)? {
            match delattr(&doc, &name) {
                Ok(()) => {}
                // hasattr might return True for a class attribute, which can't be deleted
                Err(e) if e.is_instance_of::<pyo3::exceptions::PyAttributeError>(py) => {}
                Err(e) => return Err(e),
            }
        }
    }
    for t in table_fields(py, &meta, true)? {
        for df in items(get_meta(py, &t.getattr("options")?)?.getattr("fields")?)? {
            if !hidden(&df)? {
                continue;
            }
            let name = df.getattr("fieldname")?;
            for child in items(get(&doc, &t.getattr("fieldname")?)?)? {
                if hasattr(&child, &name)? {
                    delattr(&child, &name)?;
                }
            }
        }
    }
    doc.call_method0("mask_fields")?;
    Ok(())
}

/// `copy_with_fieldlevel_read_permissions(self)` (document.py:1246-1254).
#[pyfunction]
fn doc_copy_with_fieldlevel_read_permissions<'py>(
    py: Python<'py>,
    doc: Bound<'py, PyAny>,
) -> R<'py> {
    if is_administrator(py)?
        || !doc
            .call_method0("_has_fieldlevel_read_restrictions")?
            .is_truthy()?
    {
        return Ok(doc);
    }
    let copy = py
        .module("copy")?
        .call_method1("deepcopy", (doc.call_method0("as_dict")?,))?;
    let doc = frappe(py)?.getattr("get_doc")?.call1((copy,))?;
    doc.call_method0("apply_fieldlevel_read_permissions")?;
    Ok(doc)
}

/// `_has_fieldlevel_read_restrictions(self)` (document.py:1256-1268).
#[pyfunction]
fn doc_has_fieldlevel_read_restrictions(py: Python<'_>, doc: Bound<'_, PyAny>) -> PyResult<bool> {
    let meta = doc.getattr("meta")?;
    if masked_fields(py, &meta, None)?.is_truthy()? {
        return Ok(true);
    }
    let permlevels = PySet::empty(py)?;
    let collect = |fields: Bound<'_, PyAny>| -> PyResult<()> {
        for df in fields.try_iter()? {
            let p = df?.getattr("permlevel")?;
            if p.is_truthy()? {
                permlevels.add(p)?;
            }
        }
        Ok(())
    };
    collect(meta.getattr("fields")?)?;
    for t in table_fields(py, &meta, true)? {
        let child = get_meta(py, &t.getattr("options")?)?;
        collect(child.getattr("fields")?)?;
        if masked_fields(py, &child, Some(doc.getattr("doctype")?))?.is_truthy()? {
            return Ok(true);
        }
    }
    let access =
        builtin(py, "set")?.call1((doc.call_method1("get_permlevel_access", ("read",))?,))?;
    permlevels.call_method1("__sub__", (access,))?.is_truthy()
}

/// `mask_fields(self)` (document.py:550-575).
#[pyfunction]
fn doc_mask_fields(py: Python<'_>, doc: Bound<'_, PyAny>) -> PyResult<()> {
    let mask = py
        .module("frappe.model.utils.mask")?
        .getattr("mask_field_value")?;
    let doctype = doc.getattr("doctype")?;
    let masked = masked_fields(py, &get_meta(py, &doctype)?, None)?;
    if masked.is_truthy()? {
        // get_valid_dict() leaves these alone: the placeholder is not cast to the field's type
        doc.getattr("flags")?
            .setattr("masked_fieldnames", fieldname_set(py, &masked)?)?;
    }
    for field in masked.try_iter()? {
        let field = field?;
        let name = field.getattr("fieldname")?;
        let val = get(&doc, &name)?;
        doc.call_method1("set", (name, mask.call1((&field, val))?))?;
    }
    for t in table_fields(py, &doc.getattr("meta")?, false)? {
        let child = get_meta(py, &t.getattr("options")?)?;
        let masked = masked_fields(py, &child, Some(doctype.clone()))?;
        if !masked.is_truthy()? {
            continue;
        }
        let names = fieldname_set(py, &masked)?;
        for row in items(get(&doc, &t.getattr("fieldname")?)?)? {
            row.getattr("flags")?.setattr("masked_fieldnames", &names)?;
            for field in masked.try_iter()? {
                let field = field?;
                let name = field.getattr("fieldname")?;
                let val = get(&row, &name)?;
                row.call_method1("set", (name, mask.call1((&field, val))?))?;
            }
        }
    }
    Ok(())
}

// ---- permission levels ---------------------------------------------------------------------------

/// `get_permissions(self)` (document.py:1343-1350): a child row's are its parent DocType's.
#[pyfunction]
fn doc_get_permissions<'py>(py: Python<'py>, doc: Bound<'py, PyAny>) -> R<'py> {
    let meta = doc.getattr("meta")?;
    if meta.getattr("istable")?.is_truthy()? {
        return get_meta(py, &doc.getattr("parenttype")?)?.getattr("permissions");
    }
    meta.getattr("permissions")
}

/// `get_permlevel_access(self, permission_type="write")` (document.py:1327-1335).
#[pyfunction]
fn doc_get_permlevel_access<'py>(
    py: Python<'py>,
    doc: Bound<'py, PyAny>,
    permission_type: Bound<'py, PyAny>,
) -> R<'py> {
    let allowed = PyList::empty(py);
    let roles = frappe(py)?.getattr("get_roles")?.call0()?;
    for perm in doc.call_method0("get_permissions")?.try_iter()? {
        let perm = perm?;
        let permlevel = perm.getattr("permlevel")?;
        if roles.contains(perm.getattr("role")?)?
            && get(&perm, &permission_type)?.is_truthy()?
            && !allowed.contains(&permlevel)?
        {
            allowed.append(permlevel)?;
        }
    }
    Ok(allowed.into_any())
}

/// `has_permlevel_access_to(self, fieldname, df=None, permission_type="read")`
/// (document.py:1337-1341).
#[pyfunction]
fn doc_has_permlevel_access_to<'py>(
    doc: Bound<'py, PyAny>,
    fieldname: Bound<'py, PyAny>,
    df: Bound<'py, PyAny>,
    permission_type: Bound<'py, PyAny>,
) -> PyResult<bool> {
    let df = if df.is_truthy()? {
        df
    } else {
        doc.getattr("meta")?
            .call_method1("get_field", (fieldname,))?
    };
    doc.call_method1("get_permlevel_access", (permission_type,))?
        .contains(df.getattr("permlevel")?)
}

// ---- before a save -------------------------------------------------------------------------------

/// `_restore_masked_fields_from_db(self)` (document.py:1270-1300): the placeholder a form sends
/// back for a masked field is replaced by the stored value.
pub(crate) fn restore_masked_fields_from_db(doc: &Bound<'_, PyAny>) -> PyResult<()> {
    let py = doc.py();
    if frappe(py)?
        .getattr("flags")?
        .call_method1("get", ("in_install",))?
        .is_truthy()?
        || is_administrator(py)?
        || doc.call_method0("is_new")?.is_truthy()?
    {
        return Ok(());
    }
    let meta = doc.getattr("meta")?;
    let doctype = doc.getattr("doctype")?;
    let masked = masked_fields(py, &meta, None)?;
    let mut children = Vec::new();
    for t in table_fields(py, &meta, false)? {
        let child = get_meta(py, &t.getattr("options")?)?;
        let fields = masked_fields(py, &child, Some(doctype.clone()))?;
        if fields.is_truthy()? {
            children.push((t.getattr("fieldname")?, fields));
        }
    }
    if !masked.is_truthy()? && children.is_empty() {
        return Ok(());
    }
    // load_from_db returns the stored values; frappe.db.get_value would mask them again
    let db_doc = frappe(py)?
        .getattr("get_doc")?
        .call1((&doctype, doc.getattr("name")?))?;
    for df in masked.try_iter()? {
        let name = df?.getattr("fieldname")?;
        let value = get(&db_doc, &name)?;
        doc.call_method1("set", (name, value))?;
    }
    for (fieldname, fields) in children {
        let rows = PyDict::new(py);
        for row in get(&db_doc, &fieldname)?.try_iter()? {
            let row = row?;
            rows.set_item(row.getattr("name")?, row)?;
        }
        for row in items(get(doc, &fieldname)?)? {
            // a new row has no stored one
            let Some(db_row) = rows.get_item(row.getattr("name")?)? else {
                continue;
            };
            for df in fields.try_iter()? {
                let name = df?.getattr("fieldname")?;
                let value = get(&db_row, &name)?;
                row.call_method1("set", (name, value))?;
            }
        }
    }
    Ok(())
}

/// `validate_higher_perm_levels(self)` (document.py:1302-1325).
pub(crate) fn validate_higher_perm_levels(doc: &Bound<'_, PyAny>) -> PyResult<()> {
    let py = doc.py();
    let f = frappe(py)?;
    if doc
        .getattr("flags")?
        .call_method1("get", ("ignore_permissions",))?
        .is_truthy()?
        || f.getattr("flags")?
            .call_method1("get", ("in_install",))?
            .is_truthy()?
        || is_administrator(py)?
    {
        return Ok(());
    }
    let has_access_to = doc.call_method0("get_permlevel_access")?;
    let meta = doc.getattr("meta")?;
    let high = meta.call_method0("get_high_permlevel_fields")?;
    if high.is_truthy()? {
        doc.call_method1(
            "reset_values_if_no_permlevel_access",
            (&has_access_to, high),
        )?;
    }
    // a new record's child tables are not reset
    if doc.call_method0("is_new")?.is_truthy()? {
        return Ok(());
    }
    for t in table_fields(py, &meta, false)? {
        let high =
            get_meta(py, &t.getattr("options")?)?.call_method0("get_high_permlevel_fields")?;
        if high.is_truthy()? {
            for d in get(doc, &t.getattr("fieldname")?)?.try_iter()? {
                d?.call_method1(
                    "reset_values_if_no_permlevel_access",
                    (&has_access_to, &high),
                )?;
            }
        }
    }
    Ok(())
}

/// `reset_values_if_no_permlevel_access(self, has_access_to, high_permlevel_fields,
/// mask_fields=None)` (document.py:3621-3665).
#[pyfunction]
fn doc_reset_values_if_no_permlevel_access<'py>(
    py: Python<'py>,
    doc: Bound<'py, PyAny>,
    has_access_to: Bound<'py, PyAny>,
    high_permlevel_fields: Bound<'py, PyAny>,
    mask_fields: Bound<'py, PyAny>,
) -> PyResult<()> {
    let f = frappe(py)?;
    let display = py.module("frappe.model")?.getattr("display_fieldtypes")?;
    let ignored = doc
        .getattr("flags")?
        .call_method1("get", ("ignore_permlevel_for_fields", PyList::empty(py)))?;
    let mut to_reset = Vec::new();
    for df in high_permlevel_fields.try_iter()? {
        let df = df?;
        if !has_access_to.contains(df.getattr("permlevel")?)?
            && !display.contains(df.getattr("fieldtype")?)?
            && !ignored.contains(df.getattr("fieldname")?)?
        {
            to_reset.push(df);
        }
    }
    to_reset.extend(items(mask_fields)?);
    if to_reset.is_empty() {
        return Ok(());
    }
    let is_new = doc.call_method0("is_new")?.is_truthy()?;
    let ref_doc = if is_new {
        f.getattr("new_doc")?.call1((doc.getattr("doctype")?,))?
    } else {
        let parent = doc.getattr("parent_doc")?;
        if parent.is_truthy()? {
            let latest = parent.call_method0("get_latest")?;
            let name = doc.getattr("name")?;
            let mut found = None;
            for d in get(&latest, &doc.getattr("parentfield")?)?.try_iter()? {
                let d = d?;
                if d.getattr("name")?.eq(&name)? {
                    found = Some(d);
                    break;
                }
            }
            match found {
                Some(d) => d,
                None => return Ok(()),
            }
        } else {
            doc.call_method0("get_latest")?
        }
    };
    let readonly = |df: &Bound<'py, PyAny>| get(df, &s(py, "mask_readonly"))?.is_truthy();
    let names = PyList::empty(py);
    for df in &to_reset {
        if readonly(df)? {
            names.append(df.getattr("fieldname")?)?;
        }
    }
    let mut ref_values = none(py);
    if !is_new && !names.is_empty() {
        ref_values = db(py)?.call_method(
            "get_value",
            (doc.getattr("doctype")?, doc.getattr("name")?, names),
            Some(&kw(py, &[("as_dict", b(py, true))])?),
        )?;
    }
    for df in &to_reset {
        let name = df.getattr("fieldname")?;
        if readonly(df)? && !is_new {
            if ref_values.is_truthy()? && ref_values.contains(&name)? {
                let value = ref_values.get_item(&name)?;
                doc.call_method1("set", (name, value))?;
            }
        } else {
            let value = get(&ref_doc, &name)?;
            doc.call_method1("set", (name, value))?;
        }
    }
    Ok(())
}

pub(crate) fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_function(wrap_pyfunction!(
        doc_apply_fieldlevel_read_permissions,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        doc_copy_with_fieldlevel_read_permissions,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        doc_has_fieldlevel_read_restrictions,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(doc_mask_fields, module)?)?;
    module.add_function(wrap_pyfunction!(doc_get_permissions, module)?)?;
    module.add_function(wrap_pyfunction!(doc_get_permlevel_access, module)?)?;
    module.add_function(wrap_pyfunction!(doc_has_permlevel_access_to, module)?)?;
    module.add_function(wrap_pyfunction!(
        doc_reset_values_if_no_permlevel_access,
        module
    )?)?;
    Ok(())
}
