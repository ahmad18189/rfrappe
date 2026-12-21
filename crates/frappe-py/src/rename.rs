//! BOT-03 batch 4b: `frappe.model.rename_doc` (frappe:frappe/model/rename_doc.py),
//! `frappe.rename_doc` (frappe:frappe/__init__.py:825-853), `Document.rename`/`_rename`
//! (frappe:frappe/model/document.py:1663-1707), `frappe.model.naming.validate_name`
//! (frappe:frappe/model/naming.py:501-528), `frappe.model.utils.rename_doc.update_linked_doctypes`
//! and `frappe.model.utils.rename_field.rename_field`. Rust owns the order of the steps
//! (ARC-01); statements go through `frappe.qb` and `frappe.db` with stock's composition
//! (decision 0006); controllers' `before_rename`/`after_rename` run through the instance.
//!
//! Renaming a DocType (`doctype == "DocType"`: rename_doctype, update_customizations) is not built
//! and fails visibly, as does an autoincrement name passed as an int to `validate_name`.

use crate::links::{and, db, eq, get_link_fields, py_eq, qb, qdts, run_dict, t, R};
use crate::utils::{frappe, kw, s};
use pyo3::prelude::*;
use pyo3::types::{PyBool, PyDict, PyInt, PyList, PySet, PyTuple};

fn f<'py>(py: Python<'py>) -> R<'py> {
    Ok(frappe(py)?.into_any())
}

/// `_(template).format(*args)`, with Python's own formatting of each argument.
fn fmt(py: Python<'_>, template: &str, args: Vec<Bound<'_, PyAny>>) -> PyResult<String> {
    crate::utils::tr(py, &s(py, template))?
        .call_method1("format", PyTuple::new(py, args)?)?
        .extract()
}

fn throw(py: Python<'_>, msg: &str, exc: Option<&str>) -> PyErr {
    crate::utils::throw(py, msg, exc, None)
}

fn field<'py>(py: Python<'py>, name: &Bound<'py, PyAny>) -> R<'py> {
    py.import("frappe.query_builder")?
        .getattr("Field")?
        .call1((name,))
}

fn sbool<'py>(py: Python<'py>, v: &Bound<'py, PyAny>) -> PyResult<bool> {
    py.import("frappe.utils")?
        .getattr("sbool")?
        .call1((v,))?
        .is_truthy()
}

fn no<'py>(py: Python<'py>) -> Bound<'py, PyAny> {
    PyBool::new(py, false).to_owned().into_any()
}

/// `validate_name(doctype, name)` (frappe:frappe/model/naming.py:501-528).
#[pyfunction]
pub(crate) fn validate_name<'py>(
    py: Python<'py>,
    doctype: Bound<'py, PyAny>,
    name: Bound<'py, PyAny>,
) -> R<'py> {
    if !name.is_truthy()? {
        return Err(throw(
            py,
            &fmt(py, "No Name Specified for {0}", vec![doctype])?,
            None,
        ));
    }
    if name.is_instance_of::<PyInt>() {
        let meta = frappe(py)?.getattr("get_meta")?.call1((&doctype,))?;
        let single = meta
            .getattr_opt("issingle")?
            .is_some_and(|v| v.is_truthy().unwrap_or(false));
        if !single && meta.getattr("autoname")?.eq("autoincrement")? {
            return Err(crate::utils::not_built(
                "validate_name of an autoincrement name (set_next_sequence_val)",
                "frappe:frappe/model/naming.py:505-510",
            ));
        }
        return Err(throw(
            py,
            &crate::utils::tr_s(py, "Invalid name type (integer) for varchar name column")?,
            Some("NameError"),
        ));
    }
    let prefix = format!("New {}", doctype.str()?);
    if name.call_method1("startswith", (prefix,))?.is_truthy()? {
        return Err(throw(
            py,
            &crate::utils::tr_s(
                py,
                "There were some errors setting the name, please contact the administrator",
            )?,
            Some("NameError"),
        ));
    }
    let name = name.call_method0("strip")?;
    let meta = frappe(py)?.getattr("get_meta")?.call1((&doctype,))?;
    if !meta.call_method1("get", ("issingle",))?.is_truthy()?
        && py_eq(&doctype, &name)?
        && !name.eq("DocType")?
    {
        return Err(throw(
            py,
            &fmt(py, "Name of {0} cannot be {1}", vec![doctype, name])?,
            Some("NameError"),
        ));
    }
    let text = name.str()?.to_string();
    if text.contains('<') || text.contains('>') {
        let msg = fmt(
            py,
            "Name cannot contain special characters like {0}",
            vec![s(py, "'<', '>'")],
        )?;
        return Err(throw(py, &msg, Some("NameError")));
    }
    Ok(name)
}

/// `rename_doc(...)` (rename_doc.py:109-233).
#[pyfunction]
// Every argument is passed by the Python layer, which carries stock's defaults.
#[allow(clippy::too_many_arguments)]
pub(crate) fn rename_doc<'py>(
    py: Python<'py>,
    doctype: Option<Bound<'py, PyAny>>,
    old: Option<Bound<'py, PyAny>>,
    new: Option<Bound<'py, PyAny>>,
    force: Option<Bound<'py, PyAny>>,
    merge: Option<Bound<'py, PyAny>>,
    ignore_permissions: Bound<'py, PyAny>,
    ignore_if_exists: Bound<'py, PyAny>,
    show_alert: Bound<'py, PyAny>,
    rebuild_search: Bound<'py, PyAny>,
    doc: Option<Bound<'py, PyAny>>,
    validate: Bound<'py, PyAny>,
) -> R<'py> {
    let fr = frappe(py)?;
    let truthy = |v: &Option<Bound<'py, PyAny>>| -> PyResult<bool> {
        Ok(match v {
            Some(v) => v.is_truthy()?,
            None => false,
        })
    };
    let old_usage = truthy(&doctype)? && truthy(&old)? && truthy(&new)?;
    let new_usage = truthy(&doc)? && truthy(&new)?;
    if !(new_usage || old_usage) {
        return Err(pyo3::exceptions::PyTypeError::new_err(
            "{doctype, old, new} or {doc, new} are required arguments for frappe.model.rename_doc",
        ));
    }
    let doc = doc.filter(|d| !d.is_none());
    let mut old = match old.filter(|o| o.is_truthy().unwrap_or(false)) {
        Some(o) => o,
        None => doc.as_ref().expect("doc and new").getattr("name")?,
    };
    let doctype = match doctype.filter(|d| d.is_truthy().unwrap_or(false)) {
        Some(d) => d,
        None => doc.as_ref().expect("doc and new").getattr("doctype")?,
    };
    let mut new = new.expect("checked above");
    let force = sbool(py, &force.unwrap_or_else(|| no(py)))?;
    let merge = sbool(py, &merge.unwrap_or_else(|| no(py)))?;
    let meta = fr.getattr("get_meta")?.call1((&doctype,))?;

    if meta
        .getattr_opt("naming_rule")?
        .is_some_and(|r| r.eq("Autoincrement").unwrap_or(false))
    {
        let cint = py.import("frappe.utils")?.getattr("cint")?;
        old = cint.call1((&old,))?;
        new = cint.call1((&new,))?;
    }

    let validate = validate.is_truthy()?;
    let mut old_doc: Option<Bound<'py, PyAny>> = None;
    if validate {
        let od = match &doc {
            Some(d) if d.is_truthy()? => d.clone(),
            _ => fr.getattr("get_doc")?.call1((&doctype, &old))?,
        };
        let mut out = od.call_method1("run_method", ("before_rename", &old, &new, merge))?;
        if !out.is_truthy()? {
            out = PyDict::new(py).into_any();
        }
        new = if out.is_instance_of::<PyDict>() {
            let got = out.call_method1("get", ("new",))?;
            if got.is_truthy()? {
                got
            } else {
                new
            }
        } else if out.is_truthy()? {
            out
        } else {
            new
        };
        new = validate_rename(
            py,
            &doctype,
            &old,
            &new,
            &meta,
            merge,
            force,
            ignore_permissions.is_truthy()?,
            ignore_if_exists.is_truthy()?,
            Some(&od),
        )?;
        old_doc = Some(od);
    }

    if !merge {
        rename_parent_and_child(py, &doctype, &old, &new, &meta)?;
    } else {
        update_assignments(py, &old, &new, &doctype)?;
    }

    // update link fields' values
    let link_fields = get_link_fields(py, doctype.clone())?;
    update_link_field_values(
        py,
        link_fields.clone(),
        old.clone(),
        new.clone(),
        doctype.clone(),
    )?;

    rename_dynamic_links(py, &doctype, &old, &new)?;

    // save the user settings in the db
    update_user_settings(py, &old, &new, &link_fields)?;

    if doctype.eq("DocType")? {
        return Err(crate::utils::not_built(
            "renaming a DocType (rename_doctype, update_customizations)",
            "frappe:frappe/model/rename_doc.py:184-186",
        ));
    }

    update_attachments(py, &doctype, &old, &new)?;
    rename_versions(py, &doctype, &old, &new)?;

    // call after_rename
    let new_doc = fr.getattr("get_doc")?.call1((&doctype, &new))?;
    if let Some(od) = &old_doc {
        // copy any flags if required
        new_doc.setattr(
            "_local",
            od.getattr_opt("_local")?
                .unwrap_or_else(|| py.None().into_bound(py)),
        )?;
    }
    new_doc.call_method1("run_method", ("after_rename", &old, &new, merge))?;

    if !merge {
        rename_password(py, &doctype, &old, &new)?;
    }

    let bold = fr.getattr("bold")?;
    let (template, kind) = if merge {
        ("merged {0} into {1}", "Edit")
    } else {
        ("renamed from {0} to {1}", "Edit")
    };
    let text = fmt(
        py,
        template,
        vec![bold.call1((&old,))?, bold.call1((&new,))?],
    )?;
    new_doc.call_method1("add_comment", (kind, text))?;

    if merge {
        fr.getattr("delete_doc")?.call(
            (&doctype, &old),
            Some(&kw(
                py,
                &[("ignore_permissions", ignore_permissions.clone())],
            )?),
        )?;
    }

    new_doc.call_method0("clear_cache")?;
    fr.getattr("clear_cache")?.call0()?;
    if rebuild_search.is_truthy()? {
        fr.getattr("enqueue")?.call(
            ("frappe.utils.global_search.rebuild_for_doctype",),
            Some(&kw(py, &[("doctype", doctype.clone())])?),
        )?;
    }

    if show_alert.is_truthy()? {
        let msg = fmt(
            py,
            "Document renamed from {0} to {1}",
            vec![bold.call1((&old,))?, bold.call1((&new,))?],
        )?;
        fr.getattr("msgprint")?.call(
            (msg,),
            Some(&kw(py, &[("alert", t(py)), ("indicator", s(py, "green"))])?),
        )?;
    }

    // let people watching the old form know that it has been renamed
    let message = PyDict::new(py);
    message.set_item("doctype", &doctype)?;
    message.set_item("old", &old)?;
    message.set_item("new", &new)?;
    fr.getattr("publish_realtime")?.call(
        (),
        Some(&kw(
            py,
            &[
                ("event", s(py, "doc_rename")),
                ("message", message.into_any()),
                ("doctype", doctype.clone()),
                ("docname", old.clone()),
                ("after_commit", t(py)),
            ],
        )?),
    )?;
    Ok(new)
}

/// `validate_rename(...)` (rename_doc.py:335-395), without a savepoint (stock's default).
#[allow(clippy::too_many_arguments)]
fn validate_rename<'py>(
    py: Python<'py>,
    doctype: &Bound<'py, PyAny>,
    old: &Bound<'py, PyAny>,
    new: &Bound<'py, PyAny>,
    meta: &Bound<'py, PyAny>,
    merge: bool,
    force: bool,
    ignore_permissions: bool,
    ignore_if_exists: bool,
    old_doc: Option<&Bound<'py, PyAny>>,
) -> R<'py> {
    let fr = frappe(py)?;
    if meta.getattr("issingle")?.is_truthy()? {
        return Err(throw(
            py,
            &crate::utils::tr_s(py, "Single DocTypes cannot be renamed")?,
            None,
        ));
    }
    // using for update so that it gets locked and someone else cannot edit it while this rename
    // is going on!
    let found = qb(py)?
        .call_method1("from_", (doctype,))?
        .call_method1("where", (eq(&field(py, &s(py, "name"))?, new)?,))?
        .call_method0("for_update")?
        .call_method1("select", ("name",))?
        .call_method("run", (), Some(&kw(py, &[("pluck", t(py))])?))?;
    let mut exists = if found.is_truthy()? {
        found.get_item(0)?
    } else {
        py.None().into_bound(py)
    };
    if !db(py)?
        .call_method1("exists", (doctype, old))?
        .is_truthy()?
    {
        return Err(throw(
            py,
            &fmt(
                py,
                "Can't rename {0} to {1} because {0} doesn't exist.",
                vec![old.clone(), new.clone()],
            )?,
            None,
        ));
    }
    if py_eq(old, new)? {
        return Err(throw(
            py,
            &fmt(
                py,
                "No changes made because old and new name are the same.",
                vec![old.clone(), new.clone()],
            )?,
            None,
        ));
    }
    if exists.is_truthy()? && !py_eq(&exists, new)? {
        // for fixing case, accents
        exists = py.None().into_bound(py);
    }
    if merge && !exists.is_truthy()? {
        return Err(throw(
            py,
            &fmt(
                py,
                "{0} {1} does not exist, select a new target to merge",
                vec![doctype.clone(), new.clone()],
            )?,
            None,
        ));
    }
    if !merge && exists.is_truthy()? && !ignore_if_exists {
        return Err(throw(
            py,
            &fmt(
                py,
                "Another {0} with name {1} exists, select another name",
                vec![doctype.clone(), new.clone()],
            )?,
            None,
        ));
    }
    let has_permission = py.import("frappe.permissions")?.getattr("has_permission")?;
    let kwargs = PyDict::new(py);
    kwargs.set_item("doctype", doctype)?;
    kwargs.set_item("ptype", "write")?;
    kwargs.set_item("print_logs", false)?;
    if let Some(od) = old_doc.filter(|d| d.is_truthy().unwrap_or(true)) {
        kwargs.set_item("doc", od)?;
    }
    if !(ignore_permissions || has_permission.call((), Some(&kwargs))?.is_truthy()?) {
        return Err(throw(
            py,
            &fmt(
                py,
                "You need write permission on {0} {1} to rename",
                vec![doctype.clone(), old.clone()],
            )?,
            None,
        ));
    }
    if merge {
        kwargs.set_item("doc", fr.getattr("get_doc")?.call1((doctype, new))?)?;
        if !(ignore_permissions || has_permission.call((), Some(&kwargs))?.is_truthy()?) {
            return Err(throw(
                py,
                &fmt(
                    py,
                    "You need write permission on {0} {1} to merge",
                    vec![doctype.clone(), new.clone()],
                )?,
                None,
            ));
        }
    }
    if !force && !ignore_permissions && !meta.getattr("allow_rename")?.is_truthy()? {
        let dt = crate::utils::tr(py, doctype)?;
        return Err(throw(
            py,
            &fmt(py, "{0} not allowed to be renamed", vec![dt])?,
            None,
        ));
    }
    // validate naming like it's done in doc.py
    validate_name(py, doctype.clone(), new.clone())
}

/// `update_assignments(old, new, doctype)` (rename_doc.py:236-257).
fn update_assignments<'py>(
    py: Python<'py>,
    old: &Bound<'py, PyAny>,
    new: &Bound<'py, PyAny>,
    doctype: &Bound<'py, PyAny>,
) -> PyResult<()> {
    let fr = f(py)?;
    let parse = fr.getattr("parse_json")?;
    let assigned = |name: &Bound<'py, PyAny>| -> R<'py> {
        let v = parse.call1((db(py)?.call_method1("get_value", (doctype, name, "_assign"))?,))?;
        Ok(if v.is_truthy()? {
            v
        } else {
            PyList::empty(py).into_any()
        })
    };
    let old_assignments = assigned(old)?;
    let new_assignments = assigned(new)?;
    let common = PyList::new(
        py,
        PySet::new(
            py,
            old_assignments.try_iter()?.collect::<PyResult<Vec<_>>>()?,
        )?
        .call_method1("intersection", (&new_assignments,))?
        .try_iter()?
        .collect::<PyResult<Vec<_>>>()?,
    )?;
    for user in common.iter() {
        // delete todos linked to old doc
        let filters = PyDict::new(py);
        filters.set_item("owner", &user)?;
        filters.set_item("reference_type", doctype)?;
        filters.set_item("reference_name", old)?;
        let todos = fr.getattr("get_all")?.call1((
            "ToDo",
            filters,
            PyList::new(py, ["name", "description"])?,
        ))?;
        for todo in todos.try_iter()? {
            fr.getattr("delete_doc")?.call(
                ("ToDo", todo?.getattr("name")?),
                Some(&kw(py, &[("force", t(py))])?),
            )?;
        }
    }
    let unique = PyList::new(
        py,
        PySet::new(
            py,
            old_assignments
                .add(&new_assignments)?
                .try_iter()?
                .collect::<PyResult<Vec<_>>>()?,
        )?
        .iter(),
    )?;
    let json = fr.getattr("as_json")?.call(
        (unique,),
        Some(&kw(py, &[("indent", 0i64.into_pyobject(py)?.into_any())])?),
    )?;
    db(py)?.call_method1("set_value", (doctype, new, "_assign", json))?;
    Ok(())
}

/// `update_user_settings(old, new, link_fields)` (rename_doc.py:260-296).
fn update_user_settings<'py>(
    py: Python<'py>,
    old: &Bound<'py, PyAny>,
    new: &Bound<'py, PyAny>,
    link_fields: &Bound<'py, PyAny>,
) -> PyResult<()> {
    // store the user settings data from the redis to db
    crate::model_utils::sync_user_settings(py)?;
    if !link_fields.is_truthy()? {
        return Ok(());
    }
    // find the user settings for the linked doctypes
    let linked = PySet::empty(py)?;
    for d in link_fields.try_iter()? {
        let d = d?;
        if !d.getattr("issingle")?.is_truthy()? {
            linked.add(d.getattr("parent")?)?;
        }
    }
    let user_settings = qb(py)?.call_method1("Table", ("__UserSettings",))?;
    let cstr = crate::utils::cstr_obj(py, old)?;
    let cond = and(
        &user_settings
            .getattr("data")?
            .call_method1("like", (cstr,))?,
        &user_settings
            .getattr("doctype")?
            .call_method1("isin", (&linked,))?,
    )?;
    let details = run_dict(
        &qb(py)?
            .call_method1("from_", (&user_settings,))?
            .call_method1("select", ("user", "doctype", "data"))?
            .call_method1("where", (cond,))?,
    )?;
    // create the dict using the doctype name as key and values as list of the user settings
    let by_doctype = PyDict::new(py);
    for us in details.try_iter()? {
        let us = us?;
        let key = us.getattr("doctype")?;
        if !by_doctype.contains(&key)? {
            by_doctype.set_item(&key, PyList::empty(py))?;
        }
        by_doctype
            .get_item(&key)?
            .expect("set")
            .call_method1("append", (us,))?;
    }
    // update the name in linked doctype whose user settings exists
    for fields in link_fields.try_iter()? {
        let fields = fields?;
        let Some(settings) = by_doctype.get_item(fields.getattr("parent")?)? else {
            continue;
        };
        if !settings.is_truthy()? {
            continue;
        }
        for us in settings.try_iter()? {
            crate::model_utils::update_user_settings_data(
                py,
                us?,
                "value",
                old.clone(),
                new.clone(),
                Some("docfield".into()),
                Some(fields.getattr("fieldname")?),
            )?;
        }
    }
    Ok(())
}

/// `update_attachments(doctype, old, new)` (rename_doc.py:303-309).
fn update_attachments<'py>(
    py: Python<'py>,
    doctype: &Bound<'py, PyAny>,
    old: &Bound<'py, PyAny>,
    new: &Bound<'py, PyAny>,
) -> PyResult<()> {
    if doctype.eq("DocType")? {
        return Ok(());
    }
    let file = qdts(py, "File")?;
    qb(py)?
        .call_method1("update", (&file,))?
        .call_method1("set", (file.getattr("attached_to_name")?, new))?
        .call_method1(
            "where",
            (and(
                &eq(&file.getattr("attached_to_name")?, old)?,
                &eq(&file.getattr("attached_to_doctype")?, doctype)?,
            )?,),
        )?
        .call_method0("run")?;
    Ok(())
}

/// `rename_versions(doctype, old, new)` (rename_doc.py:312-317).
fn rename_versions<'py>(
    py: Python<'py>,
    doctype: &Bound<'py, PyAny>,
    old: &Bound<'py, PyAny>,
    new: &Bound<'py, PyAny>,
) -> PyResult<()> {
    let version = qdts(py, "Version")?;
    qb(py)?
        .call_method1("update", (&version,))?
        .call_method1("set", (version.getattr("docname")?, new))?
        .call_method1(
            "where",
            (and(
                &eq(&version.getattr("docname")?, old)?,
                &eq(&version.getattr("ref_doctype")?, doctype)?,
            )?,),
        )?
        .call_method0("run")?;
    Ok(())
}

/// `rename_password(doctype, old_name, new_name)` (frappe:frappe/utils/password.py:188-192).
fn rename_password<'py>(
    py: Python<'py>,
    doctype: &Bound<'py, PyAny>,
    old: &Bound<'py, PyAny>,
    new: &Bound<'py, PyAny>,
) -> PyResult<()> {
    let auth = qb(py)?.call_method1("Table", ("__Auth",))?;
    qb(py)?
        .call_method1("update", (&auth,))?
        .call_method1("set", (auth.getattr("name")?, new))?
        .call_method1(
            "where",
            (and(
                &eq(&auth.getattr("doctype")?, doctype)?,
                &eq(&auth.getattr("name")?, old)?,
            )?,),
        )?
        .call_method0("run")?;
    Ok(())
}

/// `rename_parent_and_child` (rename_doc.py:320-324) with `update_autoname_field` (:327-332)
/// and `update_child_docs` (:409-416).
fn rename_parent_and_child<'py>(
    py: Python<'py>,
    doctype: &Bound<'py, PyAny>,
    old: &Bound<'py, PyAny>,
    new: &Bound<'py, PyAny>,
    meta: &Bound<'py, PyAny>,
) -> PyResult<()> {
    let name = s(py, "name");
    qb(py)?
        .call_method1("update", (doctype,))?
        .call_method1("set", ("name", new))?
        .call_method1("where", (eq(&field(py, &name)?, old)?,))?
        .call_method0("run")?;

    let autoname = meta.call_method1("get", ("autoname",))?;
    if autoname.is_truthy()? {
        let parts = autoname.call_method1("split", (":",))?;
        if parts.is_truthy()? && parts.get_item(0)?.eq("field")? {
            qb(py)?
                .call_method1("update", (doctype,))?
                .call_method1("set", (parts.get_item(1)?, new))?
                .call_method1("where", (eq(&field(py, &name)?, new)?,))?
                .call_method0("run")?;
        }
    }

    let meta_name = meta.getattr("name")?;
    for df in meta.call_method0("get_table_fields")?.try_iter()? {
        let df = df?;
        qb(py)?
            .call_method1("update", (df.getattr("options")?,))?
            .call_method1("set", ("parent", new))?
            .call_method1(
                "where",
                (and(
                    &eq(&field(py, &s(py, "parent"))?, old)?,
                    &eq(&field(py, &s(py, "parenttype"))?, &meta_name)?,
                )?,),
            )?
            .call_method0("run")?;
    }
    Ok(())
}

/// `update_link_field_values(link_fields, old, new, doctype)` (rename_doc.py:419-455).
#[pyfunction]
pub(crate) fn update_link_field_values<'py>(
    py: Python<'py>,
    link_fields: Bound<'py, PyAny>,
    old: Bound<'py, PyAny>,
    new: Bound<'py, PyAny>,
    doctype: Bound<'py, PyAny>,
) -> PyResult<()> {
    let fr = frappe(py)?;
    let cstr = |v: &Bound<'py, PyAny>| crate::utils::cstr_obj(py, v);
    for fld in link_fields.try_iter()? {
        let fld = fld?;
        if fld.get_item("issingle")?.is_truthy()? {
            let res: PyResult<()> = (|| {
                let single = fr.getattr("get_doc")?.call1((fld.get_item("parent")?,))?;
                let fieldname = fld.get_item("fieldname")?;
                if py_eq(&single.call_method1("get", (&fieldname,))?, &old)? {
                    single.call_method1("set", (&fieldname, &new))?;
                    // update single docs using ORM rather then query
                    // as single docs also sometimes sets defaults!
                    let flags = single.getattr("flags")?;
                    flags.setattr("ignore_mandatory", true)?;
                    flags.setattr("ignore_links", true)?;
                    single.call_method(
                        "save",
                        (),
                        Some(&kw(py, &[("ignore_permissions", t(py))])?),
                    )?;
                }
                Ok(())
            })();
            match res {
                Ok(()) => {}
                // fails in patches where the doctype has been renamed or no longer exists
                Err(e) if e.is_instance_of::<pyo3::exceptions::PyImportError>(py) => {}
                Err(e) => return Err(e),
            }
        } else {
            let mut parent = fld.get_item("parent")?;
            let docfield = fld.get_item("fieldname")?;
            if py_eq(&parent, &new)? && doctype.eq("DocType")? {
                parent = old.clone();
            }
            // link values are always stored as varchar: cast the values to string
            let filters = PyDict::new(py);
            filters.set_item(&docfield, cstr(&old)?)?;
            db(py)?.call_method(
                "set_value",
                (parent, filters, &docfield, cstr(&new)?),
                Some(&kw(py, &[("update_modified", no(py))])?),
            )?;
        }
        // update cached link_fields as per new
        if doctype.eq("DocType")? && py_eq(&fld.get_item("parent")?, &old)? {
            fld.set_item("parent", &new)?;
        }
    }
    Ok(())
}

/// `rename_dynamic_links(doctype, old, new)` (rename_doc.py:670-689). Stock compares
/// `Singles.field` (PyPika's `Selectable.field` method, not the column) with the fieldname; the
/// same expression is built here, with Python's operators, so it behaves as stock's.
fn rename_dynamic_links<'py>(
    py: Python<'py>,
    doctype: &Bound<'py, PyAny>,
    old: &Bound<'py, PyAny>,
    new: &Bound<'py, PyAny>,
) -> PyResult<()> {
    let fr = frappe(py)?;
    let singles = qdts(py, "Singles")?;
    let map = crate::model::get_dynamic_link_map(py, false)?;
    for df in map
        .call_method1("get", (doctype, PyList::empty(py)))?
        .try_iter()?
    {
        let df = df?;
        let parent = df.getattr("parent")?;
        let options = df.getattr("options")?;
        let fieldname = df.getattr("fieldname")?;
        // dynamic link in single, just one value to check
        let meta = fr.getattr("get_meta")?.call1((&parent,))?;
        if meta.getattr("is_virtual")?.is_truthy()? {
            continue;
        }
        if meta.getattr("issingle")?.is_truthy()? {
            let refdoc = db(py)?.call_method1("get_singles_dict", (&parent,))?;
            if py_eq(&refdoc.call_method1("get", (&options,))?, doctype)?
                && py_eq(&refdoc.call_method1("get", (&fieldname,))?, old)?
            {
                let cond = and(
                    &and(
                        &eq(&singles.getattr("field")?, &fieldname)?,
                        &eq(&singles.getattr("doctype")?, &parent)?,
                    )?,
                    &eq(&singles.getattr("value")?, old)?,
                )?;
                qb(py)?
                    .call_method1("update", (&singles,))?
                    .call_method1("set", (singles.getattr("value")?, new))?
                    .call_method1("where", (cond,))?
                    .call_method0("run")?;
            }
        } else {
            // because the table hasn't been renamed yet!
            let table = if py_eq(&parent, new)? {
                old.clone()
            } else {
                parent
            };
            let cond = and(
                &eq(&field(py, &options)?, doctype)?,
                &eq(&field(py, &fieldname)?, old)?,
            )?;
            qb(py)?
                .call_method1("update", (table,))?
                .call_method1("set", (&fieldname, new))?
                .call_method1("where", (cond,))?
                .call_method0("run")?;
        }
    }
    Ok(())
}

/// `bulk_rename(doctype, rows=None, via_console=False)` (rename_doc.py:692-729).
#[pyfunction]
#[pyo3(signature = (doctype, rows=None, via_console=false))]
fn bulk_rename<'py>(
    py: Python<'py>,
    doctype: Bound<'py, PyAny>,
    rows: Option<Bound<'py, PyAny>>,
    via_console: bool,
) -> R<'py> {
    let fr = frappe(py)?;
    let rows = rows.filter(|r| r.is_truthy().unwrap_or(false));
    let Some(rows) = rows else {
        return Err(throw(
            py,
            &crate::utils::tr_s(py, "Please select a valid csv file with data")?,
            None,
        ));
    };
    if !via_console {
        let max_rows = frappe_core::model::BULK_RENAME_MAX_ROWS;
        if rows.len()? > max_rows {
            return Err(throw(
                py,
                &fmt(
                    py,
                    "Maximum {0} rows allowed",
                    vec![max_rows.into_pyobject(py)?.into_any()],
                )?,
                None,
            ));
        }
    }
    let log = PyList::empty(py);
    for row in rows.try_iter()? {
        let row = row?;
        // if row has some content
        if !(row.len()? > 1 && row.get_item(0)?.is_truthy()? && row.get_item(1)?.is_truthy()?) {
            continue;
        }
        let merge = row.len()? > 2 && {
            let m = row.get_item(2)?;
            m.eq("1")? || m.call_method0("lower")?.eq("true")?
        };
        let attempt: PyResult<Option<String>> = (|| {
            let renamed = rename_doc(
                py,
                Some(doctype.clone()),
                Some(row.get_item(0)?),
                Some(row.get_item(1)?),
                None,
                Some(PyBool::new(py, merge).to_owned().into_any()),
                no(py),
                no(py),
                t(py),
                no(py),
                None,
                t(py),
            )?;
            if renamed.is_truthy()? {
                let msg = fmt(
                    py,
                    "Successful: {0} to {1}",
                    vec![row.get_item(0)?, row.get_item(1)?],
                )?;
                db(py)?.call_method0("commit")?;
                Ok(Some(msg))
            } else {
                Ok(None)
            }
        })();
        let msg = match attempt {
            Ok(m) => m,
            Err(e) if e.is_instance_of::<pyo3::exceptions::PyException>(py) => {
                let r = e.value(py).repr()?;
                let msg = fmt(
                    py,
                    "** Failed: {0} to {1}: {2}",
                    vec![row.get_item(0)?, row.get_item(1)?, r.into_any()],
                )?;
                db(py)?.call_method0("rollback")?;
                Some(msg)
            }
            Err(e) => return Err(e),
        };
        if let Some(msg) = msg {
            if via_console {
                py.import("builtins")?.getattr("print")?.call1((msg,))?;
            } else {
                log.append(msg)?;
            }
        }
    }
    fr.getattr("enqueue")?.call(
        ("frappe.utils.global_search.rebuild_for_doctype",),
        Some(&kw(py, &[("doctype", doctype)])?),
    )?;
    if via_console {
        Ok(py.None().into_bound(py))
    } else {
        Ok(log.into_any())
    }
}

/// `Document._rename(name, merge=False, force=False, validate_rename=True)` (document.py:1663-1670).
#[pyfunction]
#[pyo3(signature = (doc, name, merge=None, force=None, validate_rename=None))]
fn doc_rename_inner<'py>(
    py: Python<'py>,
    doc: Bound<'py, PyAny>,
    name: Bound<'py, PyAny>,
    merge: Option<Bound<'py, PyAny>>,
    force: Option<Bound<'py, PyAny>>,
    validate_rename: Option<Bound<'py, PyAny>>,
) -> PyResult<()> {
    let renamed = rename_doc(
        py,
        None,
        None,
        Some(name),
        Some(force.unwrap_or_else(|| no(py))),
        Some(merge.unwrap_or_else(|| no(py))),
        no(py),
        no(py),
        t(py),
        t(py),
        Some(doc.clone()),
        validate_rename.unwrap_or_else(|| t(py)),
    )?;
    doc.setattr("name", renamed)?;
    doc.call_method0("reload")?;
    Ok(())
}

/// `Document.rename(name, merge=False, force=False, validate_rename=True)` (document.py:1703-1707):
/// stock passes `validate_rename` on to `_rename` only positionally as its default.
#[pyfunction]
#[pyo3(signature = (doc, name, merge=None, force=None, validate_rename=None))]
fn doc_rename<'py>(
    py: Python<'py>,
    doc: Bound<'py, PyAny>,
    name: Bound<'py, PyAny>,
    merge: Option<Bound<'py, PyAny>>,
    force: Option<Bound<'py, PyAny>>,
    validate_rename: Option<Bound<'py, PyAny>>,
) -> R<'py> {
    let _ = validate_rename;
    if !doc
        .getattr("flags")?
        .getattr("ignore_permissions")?
        .is_truthy()?
    {
        frappe(py)?.getattr("has_permission")?.call(
            (doc.getattr("doctype")?, "write", doc.getattr("name")?),
            Some(&kw(py, &[("throw", t(py))])?),
        )?;
    }
    let mkw = PyDict::new(py);
    mkw.set_item("name", name)?;
    mkw.set_item("merge", merge.unwrap_or_else(|| no(py)))?;
    mkw.set_item("force", force.unwrap_or_else(|| no(py)))?;
    doc.call_method("_rename", (), Some(&mkw))
}

/// `frappe.rename_doc(doctype, old, new, force=False, merge=False, *, ignore_if_exists=False,
/// show_alert=True, rebuild_search=True)` (frappe:frappe/__init__.py:825-853).
#[pyfunction]
#[pyo3(signature = (doctype, old, new, force=None, merge=None, *, ignore_if_exists=None,
    show_alert=None, rebuild_search=None))]
#[allow(clippy::too_many_arguments)]
fn frappe_rename_doc<'py>(
    py: Python<'py>,
    doctype: Bound<'py, PyAny>,
    old: Bound<'py, PyAny>,
    new: Bound<'py, PyAny>,
    force: Option<Bound<'py, PyAny>>,
    merge: Option<Bound<'py, PyAny>>,
    ignore_if_exists: Option<Bound<'py, PyAny>>,
    show_alert: Option<Bound<'py, PyAny>>,
    rebuild_search: Option<Bound<'py, PyAny>>,
) -> R<'py> {
    rename_doc(
        py,
        Some(doctype),
        Some(old),
        Some(new),
        Some(force.unwrap_or_else(|| no(py))),
        Some(merge.unwrap_or_else(|| no(py))),
        no(py),
        ignore_if_exists.unwrap_or_else(|| no(py)),
        show_alert.unwrap_or_else(|| t(py)),
        rebuild_search.unwrap_or_else(|| t(py)),
        None,
        t(py),
    )
}

/// `update_document_title(*, doctype, docname, title=None, name=None, merge=False,
/// enqueue=False, **kwargs)` (frappe:frappe/model/rename_doc.py:23-106), the desk rename
/// dialog's path. The queued rename (`enqueue` with the scheduler active) is not built.
#[pyfunction]
#[pyo3(signature = (doctype, docname, title, name, merge, enqueue, kwargs))]
#[allow(clippy::too_many_arguments)]
fn update_document_title<'py>(
    py: Python<'py>,
    doctype: Bound<'py, PyAny>,
    docname: Bound<'py, PyAny>,
    title: Bound<'py, PyAny>,
    name: Bound<'py, PyAny>,
    merge: Bound<'py, PyAny>,
    enqueue: Bound<'py, PyAny>,
    kwargs: Bound<'py, PyDict>,
) -> R<'py> {
    let or = |a: Option<Bound<'py, PyAny>>, b: Bound<'py, PyAny>| -> PyResult<Bound<'py, PyAny>> {
        Ok(match a {
            Some(v) if v.is_truthy()? => v,
            _ => b,
        })
    };
    let updated_title = or(kwargs.get_item("new_title")?, title)?;
    let updated_name = or(kwargs.get_item("new_name")?, name)?;
    let builtins = py.import("builtins")?;
    for obj in [&docname, &updated_title, &updated_name] {
        if !(obj.is_none() || obj.is_instance(&builtins.getattr("str")?)?) {
            return Err(throw(
                py,
                &format!("obj={} must be of type str or None", obj.repr()?),
                None,
            ));
        }
    }
    let sbool_fn = py.import("frappe.utils")?.getattr("sbool")?;
    let merge = sbool_fn.call1((&merge,))?;
    let enqueue = sbool_fn.call1((&enqueue,))?;
    if enqueue.is_truthy()? {
        return Err(crate::utils::not_built(
            "update_document_title with enqueue (queue_action rename)",
            "frappe:frappe/model/rename_doc.py:55-80",
        ));
    }
    let fr = frappe(py)?;
    let doc = fr.getattr("get_doc")?.call1((&doctype, &docname))?;
    doc.call_method(
        "check_permission",
        (),
        Some(&kw(py, &[("permtype", s(py, "write"))])?),
    )?;
    let title_field = doc.getattr("meta")?.call_method0("get_title_field")?;
    let title_updated = updated_title.is_truthy()?
        && !py_eq(&title_field, &s(py, "name"))?
        && !py_eq(&updated_title, &doc.call_method1("get", (&title_field,))?)?;
    let name_updated = updated_name.is_truthy()? && !py_eq(&updated_name, &doc.getattr("name")?)?;
    if name_updated {
        doc.call_method(
            "_rename",
            (&updated_name,),
            Some(&kw(py, &[("merge", merge)])?),
        )?;
    }
    if title_updated {
        doc.setattr(title_field.str()?, &updated_title)?;
        if let Err(e) = doc.call_method0("save") {
            let db = fr.getattr("db")?;
            if db
                .call_method1("is_duplicate_entry", (e.value(py),))?
                .is_truthy()?
            {
                let msg = fmt(
                    py,
                    "{0} {1} already exists",
                    vec![doctype.clone(), fr.getattr("bold")?.call1((&docname,))?],
                )?;
                return Err(crate::utils::throw(
                    py,
                    &msg,
                    Some("DuplicateEntryError"),
                    Some(
                        &crate::utils::tr(py, &s(py, "Duplicate Name"))?
                            .str()?
                            .to_string(),
                    ),
                ));
            }
            return Err(e);
        }
        fr.getattr("msgprint")?.call(
            (crate::utils::tr(py, &s(py, "Saved"))?,),
            Some(&kw(py, &[("alert", t(py)), ("indicator", s(py, "green"))])?),
        )?;
    }
    doc.getattr("name")
}

// ---- frappe.model.utils.rename_doc -----------------------------------------------------------

/// `get_fetch_fields(doctype, linked_to, ignore_doctypes=None)` (model/utils/rename_doc.py:32-63).
#[pyfunction]
#[pyo3(signature = (doctype, linked_to, ignore_doctypes=None))]
fn get_fetch_fields<'py>(
    py: Python<'py>,
    doctype: Bound<'py, PyAny>,
    linked_to: Bound<'py, PyAny>,
    ignore_doctypes: Option<Bound<'py, PyAny>>,
) -> R<'py> {
    let out = PyList::empty(py);
    let master = get_link_fields(py, doctype)?;
    let linked = get_link_fields(py, linked_to)?;
    let dict = frappe(py)?.getattr("_dict")?;
    let ignore = ignore_doctypes.filter(|i| i.is_truthy().unwrap_or(false));
    let linked: Vec<Bound<'py, PyAny>> = linked.try_iter()?.collect::<PyResult<_>>()?;
    for a in master.try_iter()? {
        let a = a?;
        for b in &linked {
            let info = dict.call0()?;
            let same = py_eq(&a.get_item("parent")?, &b.get_item("parent")?)?;
            let not_ignored = match &ignore {
                None => true,
                Some(i) => !i.contains(a.get_item("parent")?)?,
            };
            if same && not_ignored && !b.get_item("issingle")?.is_truthy()? {
                info.set_item("doctype", a.get_item("parent")?)?;
                info.set_item("master_fieldname", a.get_item("fieldname")?)?;
                info.set_item("linked_to_fieldname", b.get_item("fieldname")?)?;
                out.append(info)?;
            }
        }
    }
    Ok(out.into_any())
}

/// `update_linked_doctypes(doctype, docname, linked_to, value, ignore_doctypes=None)`
/// (model/utils/rename_doc.py:10-29).
#[pyfunction]
#[pyo3(signature = (doctype, docname, linked_to, value, ignore_doctypes=None))]
fn update_linked_doctypes<'py>(
    py: Python<'py>,
    doctype: Bound<'py, PyAny>,
    docname: Bound<'py, PyAny>,
    linked_to: Bound<'py, PyAny>,
    value: Bound<'py, PyAny>,
    ignore_doctypes: Option<Bound<'py, PyAny>>,
) -> PyResult<()> {
    for d in get_fetch_fields(py, doctype, linked_to, ignore_doctypes)?.try_iter()? {
        let d = d?;
        let filters = PyDict::new(py);
        filters.set_item(d.getattr("master_fieldname")?, &docname)?;
        filters.set_item(
            d.getattr("linked_to_fieldname")?,
            PyTuple::new(py, [s(py, "!="), value.clone()])?,
        )?;
        db(py)?.call_method1(
            "set_value",
            (
                d.getattr("doctype")?,
                filters,
                d.getattr("linked_to_fieldname")?,
                &value,
            ),
        )?;
    }
    Ok(())
}

// ---- frappe.model.utils.rename_field ---------------------------------------------------------

/// `rename_field(doctype, old_fieldname, new_fieldname, validate=True)`
/// (model/utils/rename_field.py:11-56).
#[pyfunction]
#[pyo3(signature = (doctype, old_fieldname, new_fieldname, validate=true))]
fn rename_field<'py>(
    py: Python<'py>,
    doctype: Bound<'py, PyAny>,
    old_fieldname: Bound<'py, PyAny>,
    new_fieldname: Bound<'py, PyAny>,
    validate: bool,
) -> PyResult<()> {
    let fr = frappe(py)?;
    let print = py.import("builtins")?.getattr("print")?;
    let meta = fr
        .getattr("get_meta")?
        .call((&doctype,), Some(&kw(py, &[("cached", no(py))])?))?;
    let new_field = meta.call_method1("get_field", (&new_fieldname,))?;
    if validate {
        if !new_field.is_truthy()? {
            print.call1((format!(
                "rename_field: {} not found in {}",
                new_fieldname.str()?,
                doctype.str()?
            ),))?;
            return Ok(());
        }
        if !meta.getattr("issingle")?.is_truthy()?
            && !db(py)?
                .call_method1("has_column", (&doctype, &old_fieldname))?
                .is_truthy()?
        {
            print.call1((format!(
                "rename_field: {} not found in table for: {}",
                old_fieldname.str()?,
                doctype.str()?
            ),))?;
            // never had the field?
            return Ok(());
        }
    }
    let model = py.import("frappe.model")?;
    let fieldtype = new_field.getattr("fieldtype")?;
    if model.getattr("table_fields")?.contains(&fieldtype)? {
        // change parentfield of table mentioned in options
        let child = new_field
            .getattr("options")?
            .call_method1("split", ("\n", 1))?
            .get_item(0)?;
        db(py)?.call_method1(
            "sql",
            (
                format!(
                    "update `tab{}` set parentfield={}\n\t\t\twhere parentfield={}",
                    child.str()?,
                    "%s",
                    "%s"
                ),
                PyTuple::new(py, [new_fieldname.clone(), old_fieldname.clone()])?,
            ),
        )?;
    } else if !model.getattr("no_value_fields")?.contains(&fieldtype)? {
        if meta.getattr("issingle")?.is_truthy()? {
            db(py)?.call_method1(
                "sql",
                (
                    "update `tabSingles` set field=%s\n\t\t\t\twhere doctype=%s and field=%s",
                    PyTuple::new(
                        py,
                        [
                            new_fieldname.clone(),
                            doctype.clone(),
                            old_fieldname.clone(),
                        ],
                    )?,
                ),
            )?;
        } else {
            // copy field value
            db(py)?.call_method1(
                "sql",
                (format!(
                    "update `tab{}` set `{}`=`{}`",
                    doctype.str()?,
                    new_fieldname.str()?,
                    old_fieldname.str()?
                ),),
            )?;
        }
        update_reports(py, &doctype, &old_fieldname, &new_fieldname)?;
        update_users_report_view_settings(py, &doctype, &old_fieldname, &new_fieldname)?;
        if fieldtype.eq("Password")? {
            let auth = qb(py)?.call_method1("Table", ("__Auth",))?;
            qb(py)?
                .call_method1("update", (&auth,))?
                .call_method1("set", (auth.getattr("fieldname")?, &new_fieldname))?
                .call_method1(
                    "where",
                    (and(
                        &eq(&auth.getattr("doctype")?, &doctype)?,
                        &eq(&auth.getattr("fieldname")?, &old_fieldname)?,
                    )?,),
                )?
                .call_method0("run")?;
        }
    }
    // update in property setter
    db(py)?.call_method1(
        "sql",
        (
            "update `tabProperty Setter` set field_name = %s\n\t\twhere doc_type=%s and field_name=%s",
            PyTuple::new(py, [new_fieldname.clone(), doctype.clone(), old_fieldname.clone()])?,
        ),
    )?;
    db(py)?.call_method1(
        "sql",
        (
            "update `tabCustom Field` set insert_after=%s\n\t\twhere insert_after=%s and dt=%s",
            PyTuple::new(
                py,
                [
                    new_fieldname.clone(),
                    old_fieldname.clone(),
                    doctype.clone(),
                ],
            )?,
        ),
    )?;
    // update in user settings
    crate::model_utils::sync_user_settings(py)?;
    let settings = db(py)?.call_method(
        "sql",
        (
            " select user, doctype, data from `__UserSettings`\n\t\twhere doctype=%s and data like %s",
            PyTuple::new(
                py,
                [doctype.clone(), s(py, &format!("%{}%", old_fieldname.str()?))],
            )?,
        ),
        Some(&kw(py, &[("as_dict", 1i64.into_pyobject(py)?.into_any())])?),
    )?;
    for us in settings.try_iter()? {
        crate::model_utils::update_user_settings_data(
            py,
            us?,
            "docfield",
            old_fieldname.clone(),
            new_fieldname.clone(),
            None,
            None,
        )?;
    }
    Ok(())
}

/// `update_reports` (rename_field.py:59-124): Report Builder reports naming the field are not
/// rewritten yet; the query runs as stock's and any match fails visibly.
fn update_reports<'py>(
    py: Python<'py>,
    doctype: &Bound<'py, PyAny>,
    old: &Bound<'py, PyAny>,
    _new: &Bound<'py, PyAny>,
) -> PyResult<()> {
    let reports = db(py)?.call_method(
        "sql",
        (
            "select name, ref_doctype, json from tabReport\n\t\twhere report_type = 'Report Builder' and ifnull(is_standard, 'No') = 'No'\n\t\tand json like %s and json like %s",
            PyTuple::new(
                py,
                [
                    s(py, &format!("%{}%", old.str()?)),
                    s(py, &format!("%{}%", doctype.str()?)),
                ],
            )?,
        ),
        Some(&kw(py, &[("as_dict", t(py))])?),
    )?;
    if reports.len()? > 0 {
        return Err(crate::utils::not_built(
            "rewriting Report Builder reports in rename_field (update_reports)",
            "frappe:frappe/model/utils/rename_field.py:85-124",
        ));
    }
    Ok(())
}

/// `update_users_report_view_settings` (rename_field.py:127-147).
fn update_users_report_view_settings<'py>(
    py: Python<'py>,
    doctype: &Bound<'py, PyAny>,
    old: &Bound<'py, PyAny>,
    new: &Bound<'py, PyAny>,
) -> PyResult<()> {
    let json = py.import("json")?;
    let rows = db(py)?.call_method1(
        "sql",
        ("select defkey, defvalue from `tabDefaultValue` where\n\t\tdefkey like '_list_settings:%'",),
    )?;
    for row in rows.try_iter()? {
        let row = row?;
        let (key, value) = (row.get_item(0)?, row.get_item(1)?);
        let columns = PyList::empty(py);
        let mut modified = false;
        for pair in json.call_method1("loads", (value,))?.try_iter()? {
            let pair = pair?;
            let (fieldname, field_doctype) = (pair.get_item(0)?, pair.get_item(1)?);
            if py_eq(&fieldname, old)? && py_eq(&field_doctype, doctype)? {
                columns.append(PyList::new(py, [new.clone(), field_doctype])?)?;
                modified = true;
            } else {
                columns.append(PyList::new(py, [fieldname, field_doctype])?)?;
            }
        }
        if modified {
            db(py)?.call_method1(
                "sql",
                (
                    "update `tabDefaultValue` set defvalue=%s\n\t\t\t\twhere defkey=%s",
                    PyTuple::new(py, [json.call_method1("dumps", (columns,))?, key])?,
                ),
            )?;
        }
    }
    Ok(())
}

pub(crate) fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add(
        "naming_validate_name",
        wrap_pyfunction!(validate_name, module)?,
    )?;
    module.add("rename_rename_doc", wrap_pyfunction!(rename_doc, module)?)?;
    module.add(
        "rename_frappe_rename_doc",
        wrap_pyfunction!(frappe_rename_doc, module)?,
    )?;
    module.add("rename_bulk_rename", wrap_pyfunction!(bulk_rename, module)?)?;
    module.add(
        "rename_update_document_title",
        wrap_pyfunction!(update_document_title, module)?,
    )?;
    module.add(
        "rename_update_link_field_values",
        wrap_pyfunction!(update_link_field_values, module)?,
    )?;
    module.add("rename_doc_rename", wrap_pyfunction!(doc_rename, module)?)?;
    module.add(
        "rename_doc_rename_inner",
        wrap_pyfunction!(doc_rename_inner, module)?,
    )?;
    module.add(
        "rename_get_fetch_fields",
        wrap_pyfunction!(get_fetch_fields, module)?,
    )?;
    module.add(
        "rename_update_linked_doctypes",
        wrap_pyfunction!(update_linked_doctypes, module)?,
    )?;
    module.add(
        "rename_rename_field",
        wrap_pyfunction!(rename_field, module)?,
    )?;
    Ok(())
}
