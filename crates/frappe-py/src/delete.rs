//! `frappe.delete_doc` and the link checks (frappe:frappe/model/delete_doc.py, M5).

use crate::doc::{kwargs, none, pybool, pystr, Doc};
use crate::imports::Modules;
use crate::is_db_error;
use crate::site::Ctx;
use pyo3::prelude::*;
use pyo3::types::{PyDict, PyInt, PySet, PyString};

/// `delete_doc` (delete_doc.py:24-247).
#[pyfunction]
#[pyo3(signature = (doctype=None, name=None, force=None, ignore_doctypes=None, for_reload=false,
    ignore_permissions=None, flags=None, ignore_on_trash=false, ignore_missing=true, delete_permanently=false))]
#[allow(clippy::too_many_arguments)]
fn delete_doc<'py>(
    py: Python<'py>,
    doctype: Option<String>,
    name: Option<Bound<'py, PyAny>>,
    force: Option<Bound<'py, PyAny>>,
    ignore_doctypes: Option<Vec<String>>,
    for_reload: bool,
    ignore_permissions: Option<Bound<'py, PyAny>>,
    flags: Option<Bound<'py, PyAny>>,
    ignore_on_trash: bool,
    ignore_missing: bool,
    mut delete_permanently: bool,
) -> PyResult<Bound<'py, PyAny>> {
    let ctx = Ctx::new(py)?;
    // `force` and `ignore_permissions` keep the caller's value (an int from apps' `force=1`),
    // as stock stores them in doc.flags (delete_doc.py:183, 296-303); stock's default force is 0.
    let force = force.unwrap_or_else(|| crate::doc::pyint(py, 0));
    let ignore_permissions = ignore_permissions.unwrap_or_else(|| pybool(py, false));
    let force_on = force.is_truthy()?;
    let ignore_doctypes = ignore_doctypes.unwrap_or_default();
    let (doctype, name) = match doctype {
        Some(dt) => (dt, name),
        None => {
            let form = ctx.frappe.getattr("local")?.getattr("form_dict")?;
            (
                form.call_method1("get", ("dt",))?.extract()?,
                Some(form.call_method1("get", ("dn",))?),
            )
        }
    };
    if is_virtual_doctype(&ctx, &doctype)? {
        return Err(ctx.not_built("deleting virtual DocType documents", &doctype));
    }
    let mut names = Vec::new();
    if let Some(name) = name.filter(|n| !n.is_none()) {
        if name.is_instance_of::<PyString>() || name.is_instance_of::<PyInt>() {
            names.push(name);
        } else {
            for n in name.try_iter()? {
                names.push(n?);
            }
        }
    }
    if doctype == "DocType" {
        return Err(ctx.not_built("deleting DocTypes", &doctype));
    }
    for name in names {
        // already deleted..?
        // frappe.db.exists(doctype, name), through the query engine (delete_doc.py:109).
        let exists = ctx
            .db()?
            .into_any()
            .call_method1("exists", (doctype.as_str(), &name))?;
        if !exists.is_truthy()? {
            if !ignore_missing {
                let kw = kwargs(py, &[("doctype", pystr(py, &doctype))])?;
                return Err(PyErr::from_value(
                    ctx.exc_class("DoesNotExistError")?.call((), Some(&kw))?,
                ));
            }
            return Ok(pybool(py, false));
        }
        ctx.note(|| {
            format!(
                "[txn] rust:delete::delete_doc lock {doctype} {} (FOR UPDATE NOWAIT)",
                name
            )
        });
        // frappe.db.get_value(doctype, name, for_update=True, wait=False), through the query
        // engine (delete_doc.py:167-177); a timeout or deadlock keeps its class.
        let lock = ctx.db()?.into_any().call_method(
            "get_value",
            (doctype.as_str(), &name),
            Some(&kwargs(
                py,
                &[
                    ("for_update", pybool(py, true)),
                    ("wait", pybool(py, false)),
                ],
            )?),
        );
        if let Err(e) = lock {
            let class = if is_db_error(py, ctx.db()?.get(), &e, "OperationalError", 1205)
                || e.is_instance(py, &ctx.exc_class("QueryTimeoutError")?)
            {
                Some("QueryTimeoutError")
            } else if is_db_error(py, ctx.db()?.get(), &e, "OperationalError", 1213)
                || e.is_instance(py, &ctx.exc_class("QueryDeadlockError")?)
            {
                Some("QueryDeadlockError")
            } else {
                None
            };
            return Err(match class {
                Some(class) => ctx.throw(
                    "This document can not be deleted right now as it's being modified by another user. Please try again after some time.",
                    class,
                ),
                None => e,
            });
        }
        let doc = Doc(ctx
            .frappe
            .getattr("get_doc")?
            .call1((doctype.as_str(), &name))?);
        if !for_reload {
            update_flags(&doc, flags.as_ref(), &ignore_permissions)?;
            check_permission_and_not_submitted(&ctx, &doc)?;
            doc.set_flag("force_delete", &force)?;
            if !ignore_on_trash {
                doc.call1("run_method", ("on_trash",))?;
                doc.set_flag("in_delete", true)?;
                doc.call1("run_method", ("on_change",))?;
            }
            if !force_on {
                let checked =
                    crate::links::check_if_doc_is_linked(&ctx, &doc, "Delete").and_then(|()| {
                        crate::links::check_if_doc_is_dynamically_linked(&ctx, &doc, "Delete")
                    });
                if let Err(e) = checked {
                    if e.is_instance(py, &ctx.exc_class("LinkExistsError")?) {
                        let meta = ctx.meta(&doctype)?;
                        if meta.meta.field("enabled").is_some()
                            || meta.meta.field("disabled").is_some()
                        {
                            return Err(ctx.throw(
                                &format!("You can disable this {doctype} instead of deleting it."),
                                "LinkExistsError",
                            ));
                        }
                    }
                    return Err(e);
                }
            }
        }
        update_naming_series(&ctx, &doc)?;
        delete_from_table(&ctx, &doctype, &name, &ignore_doctypes)?;
        doc.call1("run_method", ("after_delete",))?;
        remove_all(&ctx, &doctype, &name, delete_permanently)?;
        if !for_reload {
            let now = ctx.in_test()?
                || ctx.flag_on("in_install")?
                || ctx.flag_on("in_migrate")?
                || ctx.flag_on("in_setup_wizard")?;
            let (dt, dn): (String, String) = (doc.doctype()?, doc.name()?.str()?.to_string());
            if now {
                delete_dynamic_links(&ctx, &dt, &dn)?;
            } else {
                // Enqueued to run after the commit, as stock's job (delete_doc.py:211-224).
                ctx.note(|| {
                    format!("[txn] rust:delete::delete_doc enqueues delete_dynamic_links {dt} {dn} after commit")
                });
                let kw = pyo3::types::PyDict::new(py);
                kw.set_item("doctype", &dt)?;
                kw.set_item("name", &dn)?;
                // `now` is Python's `or` of the four (delete_doc.py:218-223): all falsy here, so
                // the last one, `frappe.flags.in_setup_wizard` (None when unset).
                kw.set_item(
                    "now",
                    ctx.frappe.getattr("flags")?.getattr("in_setup_wizard")?,
                )?;
                kw.set_item("enqueue_after_commit", true)?;
                ctx.frappe
                    .getattr("enqueue")?
                    .call(("frappe.model.delete_doc.delete_dynamic_links",), Some(&kw))?;
            }
        }
        // delete_all_passwords_for (frappe:frappe/utils/password.py:180-185)
        if let Err(e) = ctx.builder_sql(
            "DELETE FROM `__Auth` WHERE `doctype`=%s AND `name`=%s",
            vec![ctx.s(&doctype), name.clone()],
        ) {
            if !is_db_error(py, ctx.db()?.get(), &e, "OperationalError", 1054) {
                return Err(e);
            }
        }
        doc.call0("clear_cache")?;
        // delete_for_document (frappe:frappe/utils/global_search.py:500-506)
        ctx.builder_sql(
            "DELETE FROM `__global_search` WHERE `doctype`=%s AND `name`=%s",
            vec![ctx.s(&doctype), doc.name()?],
        )?;
        // delete_tags_for_document (frappe:frappe/desk/doctype/tag/tag.py:136-144)
        if ctx.table_exists("tabTag Link")? {
            ctx.builder_sql(
                "DELETE FROM `tabTag Link` WHERE `document_type`=%s AND `document_name`=%s",
                vec![ctx.s(&doctype), doc.name()?],
            )?;
        }
        if for_reload {
            delete_permanently = true;
        }
        if !delete_permanently {
            add_to_deleted_document(&ctx, &doc)?;
        }
        if !for_reload && !ctx.flag_on("in_patch")? {
            doc.call0("notify_update")?;
            insert_feed(&ctx, &doc)?;
        }
    }
    Ok(none(py))
}

fn update_flags(
    doc: &Doc<'_>,
    flags: Option<&Bound<'_, PyAny>>,
    ignore_permissions: &Bound<'_, PyAny>,
) -> PyResult<()> {
    let py = doc.py();
    let on = ignore_permissions.is_truthy()?;
    let flags = match flags.filter(|f| f.is_truthy().unwrap_or(false)) {
        Some(f) => Some(f.clone()),
        None if on => Some(PyDict::new(py).into_any()),
        None => None,
    };
    if let Some(flags) = flags {
        if on {
            flags.set_item("ignore_permissions", ignore_permissions)?;
        }
        if flags.is_truthy()? {
            doc.flags()?.call_method1("update", (flags,))?;
        }
    }
    Ok(())
}

/// `check_permission_and_not_submitted` (delete_doc.py:298-318).
fn check_permission_and_not_submitted(ctx: &Ctx<'_>, doc: &Doc<'_>) -> PyResult<()> {
    if !doc.flag("ignore_permissions")? && ctx.user()? != "Administrator" {
        doc.call1("check_permission", ("delete",))?;
    }
    let doctype = doc.doctype()?;
    let meta = ctx.meta(&doctype)?;
    if meta.meta.is_submittable && doc.docstatus()? == 1 {
        let msg = format!(
            "{doctype} {}: Submitted Record cannot be deleted. You must {} Cancel {} it first.",
            doc.name()?.str()?,
            "<a href='https://docs.frappe.io/erpnext/user/manual/en/delete-submitted-document' target='_blank'>",
            "</a>"
        );
        let kw = kwargs(ctx.py, &[("raise_exception", pybool(ctx.py, true))])?;
        ctx.frappe.getattr("msgprint")?.call((msg,), Some(&kw))?;
    }
    Ok(())
}

/// `update_naming_series(doc)` (delete_doc.py:264-270).
fn update_naming_series(ctx: &Ctx<'_>, doc: &Doc<'_>) -> PyResult<()> {
    let py = ctx.py;
    let meta = ctx.meta(&doc.doctype()?)?;
    let autoname = meta.meta.autoname.clone();
    if autoname.is_empty() {
        return Ok(());
    }
    let name: String = doc.name()?.str()?.to_string();
    if autoname.starts_with("naming_series:") {
        let series = doc.0.getattr_opt("naming_series")?;
        if let Some(series) = series.filter(|s| s.is_truthy().unwrap_or(false)) {
            crate::naming::revert_series_if_last(
                py,
                series.str()?.to_string(),
                name,
                Some(doc.0.clone()),
            )?;
        }
    } else if !matches!(
        autoname.split(':').next().unwrap_or(""),
        "Prompt" | "field" | "hash" | "autoincrement"
    ) {
        crate::naming::revert_series_if_last(py, autoname, name, Some(doc.0.clone()))?;
    }
    Ok(())
}

/// `delete_from_table` (delete_doc.py:272-288).
fn delete_from_table(
    ctx: &Ctx<'_>,
    doctype: &str,
    name: &Bound<'_, PyAny>,
    ignore: &[String],
) -> PyResult<()> {
    ctx.builder_sql(
        &format!("DELETE FROM `tab{doctype}` WHERE `name`=%s"),
        vec![name.clone()],
    )?;
    let meta = ctx.meta(doctype)?;
    // A Python set, as stock's (delete_doc.py:279-293): the order of the statements is its order.
    let children = PySet::empty(ctx.py)?;
    for df in meta.meta.table_fields(false) {
        let child = df.options.clone().unwrap_or_default();
        // frappe.get_meta(d.options).is_virtual == 0
        if !ctx.meta(&child)?.meta.is_virtual {
            children.add(child)?;
        }
    }
    let ignored = PySet::new(ctx.py, ignore)?;
    for child in children
        .call_method1("difference", (ignored,))?
        .try_iter()?
    {
        let child: String = child?.extract()?;
        ctx.builder_sql(
            &format!("DELETE FROM `tab{child}` WHERE `parenttype`=%s AND `parent`=%s"),
            vec![ctx.s(doctype), name.clone()],
        )?;
    }
    Ok(())
}

/// `remove_all(doctype, name, from_delete=True, delete_permanently=...)` (delete_doc.py:209,
/// frappe:frappe/utils/file_manager.py:250-268, `rust:files`): the attached Files go with the document,
/// their content when the deletion is committed.
fn remove_all(
    ctx: &Ctx<'_>,
    doctype: &str,
    name: &Bound<'_, PyAny>,
    delete_permanently: bool,
) -> PyResult<()> {
    let how = kwargs(
        ctx.py,
        &[
            ("from_delete", pybool(ctx.py, true)),
            ("delete_permanently", pybool(ctx.py, delete_permanently)),
        ],
    )?;
    ctx.py
        .module("frappe.utils.file_manager")?
        .getattr("remove_all")?
        .call((doctype, name), Some(&how))?;
    Ok(())
}

/// `add_to_deleted_document` (delete_doc.py:250-259). RFrappe has no controller for Deleted
/// Document yet, so the record is a base `Document` (stock's controller adds no insert hooks
/// that `db_insert` runs).
fn add_to_deleted_document(ctx: &Ctx<'_>, doc: &Doc<'_>) -> PyResult<()> {
    let py = ctx.py;
    if doc.doctype()? == "Deleted Document" || ctx.flag("in_install")?.eq("frappe")? {
        return Ok(());
    }
    let data = kwargs(
        py,
        &[
            ("doctype", pystr(py, "Deleted Document")),
            ("deleted_doctype", pystr(py, &doc.doctype()?)),
            ("deleted_name", doc.name()?),
            ("data", doc.call0("as_json")?),
            ("owner", pystr(py, &ctx.user()?)),
        ],
    )?;
    let base = py.module("frappe.model.document")?.getattr("Document")?;
    base.call1((data,))?.call_method0("db_insert")?;
    Ok(())
}

/// `insert_feed` (delete_doc.py:595-614): the delete feed, a "Deleted" Comment.
fn insert_feed(ctx: &Ctx<'_>, doc: &Doc<'_>) -> PyResult<()> {
    if ctx.flag_on("in_install")?
        || ctx.flag_on("in_uninstall")?
        || ctx.flag_on("in_import")?
        || doc
            .0
            .getattr_opt("no_feed_on_delete")?
            .is_some_and(|v| v.is_truthy().unwrap_or(false))
    {
        return Ok(());
    }
    let py = ctx.py;
    let doctype = doc.doctype()?;
    let values = PyDict::new(py);
    values.set_item("doctype", "Comment")?;
    values.set_item("comment_type", "Deleted")?;
    values.set_item("reference_doctype", &doctype)?;
    let translated = ctx.frappe.getattr("_")?.call1((&doctype,))?;
    values.set_item(
        "subject",
        format!("{} {}", translated.str()?, doc.name()?.str()?),
    )?;
    values.set_item(
        "full_name",
        py.module("frappe.utils")?
            .getattr("get_fullname")?
            .call1((doc.get("owner")?,))?,
    )?;
    ctx.frappe
        .getattr("get_doc")?
        .call1((values,))?
        .call_method(
            "insert",
            (),
            Some(&crate::utils::kw(
                py,
                &[(
                    "ignore_permissions",
                    pyo3::types::PyBool::new(py, true).to_owned().into_any(),
                )],
            )?),
        )?;
    Ok(())
}

/// `frappe.model.delete_doc.delete_dynamic_links(doctype, name)`, the job's entry point.
#[pyfunction]
fn delete_dynamic_links_job(py: Python<'_>, doctype: &str, name: &str) -> PyResult<()> {
    delete_dynamic_links(&Ctx::new(py)?, doctype, name)
}

/// `delete_dynamic_links` (delete_doc.py:542-558): the statements stock's background job runs.
/// The deletes go through the query builder there, the updates are text.
pub(crate) fn delete_dynamic_links(ctx: &Ctx<'_>, doctype: &str, name: &str) -> PyResult<()> {
    let deletes: [(&str, &str, &str); 10] = [
        ("Submission Queue", "ref_doctype", "ref_docname"),
        ("ToDo", "reference_type", "reference_name"),
        ("Email Unsubscribe", "reference_doctype", "reference_name"),
        ("DocShare", "share_doctype", "share_name"),
        ("Version", "ref_doctype", "docname"),
        ("Comment", "reference_doctype", "reference_name"),
        ("View Log", "reference_doctype", "reference_name"),
        ("Document Follow", "ref_doctype", "ref_docname"),
        ("Notification Log", "document_type", "document_name"),
        ("Communication Link", "link_doctype", "link_name"),
    ];
    for (table, dt_field, name_field) in deletes {
        ctx.builder_sql(
            &format!("DELETE FROM `tab{table}` WHERE `{dt_field}`=%s AND `{name_field}`=%s"),
            vec![ctx.s(doctype), ctx.s(name)],
        )?;
    }
    for (table, dt_field, name_field) in [
        ("Communication", "reference_doctype", "reference_name"),
        ("Activity Log", "reference_doctype", "reference_name"),
        ("Activity Log", "timeline_doctype", "timeline_name"),
    ] {
        ctx.sql(
            &format!(
                "update\n\t\t\t`tab{table}`\n\t\tset\n\t\t\t{dt_field}=NULL, {name_field}=NULL\n\t\twhere\n\t\t\t{dt_field}=%s and {name_field}=%s"
            ),
            vec![ctx.s(doctype), ctx.s(name)],
        )?;
    }
    Ok(())
}

/// `raise_link_exists_exception` (delete_doc.py:526-539).
pub(crate) fn raise_link_exists(
    ctx: &Ctx<'_>,
    doc: &Doc<'_>,
    reference_doctype: &Bound<'_, PyAny>,
    reference_name: &Bound<'_, PyAny>,
    row: &str,
) -> PyResult<()> {
    let py = ctx.py;
    let link = py.module("frappe.utils")?.getattr("get_link_to_form")?;
    let doctype = doc.doctype()?;
    let name = doc.name()?;
    let doc_link: String = link.call1((doctype.as_str(), &name, &name))?.extract()?;
    let reference_link: String = link
        .call1((reference_doctype, reference_name, reference_name))?
        .extract()?;
    // hack to display Single doctype only once in message
    let shown = if crate::links::py_eq(reference_doctype, reference_name)? {
        String::new()
    } else {
        reference_doctype.str()?.to_string()
    };
    let template = crate::utils::tr_s(
        py,
        "Cannot delete or cancel because {0} {1} is linked with {2} {3} {4}",
    )?;
    let msg = template
        .replacen("{0}", &crate::utils::tr_s(py, &doctype)?, 1)
        .replacen("{1}", &doc_link, 1)
        .replacen("{2}", &crate::utils::tr_s(py, &shown)?, 1)
        .replacen("{3}", &reference_link, 1)
        .replacen("{4}", row, 1);
    Err(ctx.throw(&msg, "LinkExistsError"))
}

pub fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_function(wrap_pyfunction!(delete_doc, module)?)?;
    module.add_function(wrap_pyfunction!(delete_dynamic_links_job, module)?)?;
    Ok(())
}

/// `is_virtual_doctype(doctype)` (frappe:frappe/model/utils/__init__.py:140-149): the meta's flag
/// (no statement once the meta is loaded), except while installing or migrating, where stock
/// reads the DocType row.
fn is_virtual_doctype(ctx: &Ctx<'_>, doctype: &str) -> PyResult<bool> {
    if ctx.flag_on("in_install")? || ctx.flag_on("in_migrate")? {
        return Ok(ctx.target_flags(doctype)?.is_some_and(|f| f.2));
    }
    Ok(ctx.meta(doctype)?.meta.is_virtual)
}
