//! `frappe.delete_doc` and the link checks (frappe:frappe/model/delete_doc.py, M5).

use crate::doc::{kwargs, none, pybool, pystr, Doc};
use crate::site::Ctx;
use crate::{is_db_error, quote_identifier, Database};
use pyo3::prelude::*;
use pyo3::types::{PyDict, PyInt, PyString};

/// `delete_doc` (delete_doc.py:24-247).
#[pyfunction]
#[pyo3(signature = (doctype=None, name=None, force=false, ignore_doctypes=None, for_reload=false,
    ignore_permissions=false, flags=None, ignore_on_trash=false, ignore_missing=true, delete_permanently=false))]
#[allow(clippy::too_many_arguments)]
fn delete_doc<'py>(
    py: Python<'py>,
    doctype: Option<String>,
    name: Option<Bound<'py, PyAny>>,
    force: bool,
    ignore_doctypes: Option<Vec<String>>,
    for_reload: bool,
    ignore_permissions: bool,
    flags: Option<Bound<'py, PyAny>>,
    ignore_on_trash: bool,
    ignore_missing: bool,
    mut delete_permanently: bool,
) -> PyResult<Bound<'py, PyAny>> {
    let ctx = Ctx::new(py)?;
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
    let Some(flags_of) = ctx.target_flags(&doctype)? else {
        return Err(ctx.throw(&format!("DocType {doctype} not found"), "DoesNotExistError"));
    };
    if flags_of.2 {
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
            update_flags(&doc, flags.as_ref(), ignore_permissions)?;
            check_permission_and_not_submitted(&ctx, &doc)?;
            doc.set_flag("force_delete", force)?;
            if !ignore_on_trash {
                doc.call1("run_method", ("on_trash",))?;
                doc.set_flag("in_delete", true)?;
                doc.call1("run_method", ("on_change",))?;
            }
            if !force {
                let checked = check_if_doc_is_linked(&ctx, &doc, "Delete")
                    .and_then(|()| check_if_doc_is_dynamically_linked(&ctx, &doc, "Delete"));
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
        remove_all(&ctx, &doctype, &name)?;
        if !for_reload {
            let now = ctx.in_test()?
                || ctx.flag_on("in_install")?
                || ctx.flag_on("in_migrate")?
                || ctx.flag_on("in_setup_wizard")?;
            let (dt, dn): (String, String) = (doc.doctype()?, doc.name()?.str()?.to_string());
            if now {
                delete_dynamic_links(py, ctx.db()?.get(), &dt, &dn)?;
            } else {
                // Enqueued to run after the commit, as stock's job (delete_doc.py:211-224).
                ctx.note(|| {
                    format!("[txn] rust:delete::delete_doc enqueues delete_dynamic_links {dt} {dn} after commit")
                });
                let kw = pyo3::types::PyDict::new(py);
                kw.set_item("doctype", &dt)?;
                kw.set_item("name", &dn)?;
                kw.set_item("now", false)?;
                kw.set_item("enqueue_after_commit", true)?;
                ctx.frappe
                    .getattr("enqueue")?
                    .call(("frappe.model.delete_doc.delete_dynamic_links",), Some(&kw))?;
            }
        }
        // delete_all_passwords_for (frappe:frappe/utils/password.py:180-185)
        if let Err(e) = ctx.sql(
            "DELETE FROM `__Auth` WHERE `doctype`=%s AND `name`=%s",
            vec![ctx.s(&doctype), name.clone()],
        ) {
            if !is_db_error(py, ctx.db()?.get(), &e, "OperationalError", 1054) {
                return Err(e);
            }
        }
        doc.call0("clear_cache")?;
        // delete_for_document (frappe:frappe/utils/global_search.py:500-506)
        ctx.sql(
            "DELETE FROM `__global_search` WHERE `doctype`=%s AND `name`=%s",
            vec![ctx.s(&doctype), doc.name()?],
        )?;
        // delete_tags_for_document (frappe:frappe/desk/doctype/tag/tag.py:136-144)
        if ctx.table_exists("tabTag Link")? {
            ctx.sql(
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
    ignore_permissions: bool,
) -> PyResult<()> {
    let py = doc.py();
    let flags = match flags.filter(|f| !f.is_none()) {
        Some(f) => Some(f.clone()),
        None if ignore_permissions => Some(PyDict::new(py).into_any()),
        None => None,
    };
    if let Some(flags) = flags {
        if ignore_permissions {
            flags.set_item("ignore_permissions", true)?;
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
    ctx.sql(
        &format!("DELETE FROM `tab{doctype}` WHERE `name`=%s"),
        vec![name.clone()],
    )?;
    let meta = ctx.meta(doctype)?;
    let mut done: Vec<String> = Vec::new();
    for df in meta.meta.table_fields(false) {
        let child = df.options.clone().unwrap_or_default();
        if ignore.contains(&child)
            || done.contains(&child)
            || ctx.target_flags(&child)?.is_some_and(|f| f.2)
        {
            continue;
        }
        ctx.sql(
            &format!("DELETE FROM `tab{child}` WHERE `parenttype`=%s AND `parent`=%s"),
            vec![ctx.s(doctype), name.clone()],
        )?;
        done.push(child);
    }
    Ok(())
}

/// `remove_all` (frappe:frappe/utils/file_manager.py:250-268): deleting attached files is not
/// built, so a document with attachments fails visibly.
fn remove_all(ctx: &Ctx<'_>, doctype: &str, name: &Bound<'_, PyAny>) -> PyResult<()> {
    let found = ctx.sql(
        "select `name` from `tabFile` where `attached_to_doctype`=%s and `attached_to_name`=%s limit 1",
        vec![ctx.s(doctype), name.clone()],
    );
    match found {
        Ok(rows) if rows.len()? > 0 => Err(ctx.not_built("deleting attached Files", doctype)),
        Ok(_) => Ok(()),
        Err(e) if is_db_error(ctx.py, ctx.db()?.get(), &e, "OperationalError", 1054) => Ok(()),
        Err(e) => Err(e),
    }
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
    let base = py.import("frappe.model.document")?.getattr("Document")?;
    base.call1((data,))?.call_method0("db_insert")?;
    Ok(())
}

/// `insert_feed` (delete_doc.py:590-606): the delete feed is a Comment insert, not built yet.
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
    Err(ctx.not_built("the delete feed (insert_feed Comment)", &doc.doctype()?))
}

/// `frappe.model.delete_doc.delete_dynamic_links(doctype, name)`, the job's entry point.
#[pyfunction]
fn delete_dynamic_links_job(py: Python<'_>, doctype: &str, name: &str) -> PyResult<()> {
    delete_dynamic_links(py, crate::current_db(py)?.get(), doctype, name)
}

/// `delete_dynamic_links` (delete_doc.py:542-558): the statements stock's background job runs.
pub(crate) fn delete_dynamic_links(
    py: Python<'_>,
    db: &Database,
    doctype: &str,
    name: &str,
) -> PyResult<()> {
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
    let params = pyo3::types::PyTuple::new(py, [doctype, name])?;
    for (table, dt_field, name_field) in deletes {
        db.execute(
            py,
            &format!("DELETE FROM `tab{table}` WHERE `{dt_field}`=%s AND `{name_field}`=%s"),
            Some(params.as_any()),
            false,
        )?;
    }
    for (table, dt_field, name_field) in [
        ("Communication", "reference_doctype", "reference_name"),
        ("Activity Log", "reference_doctype", "reference_name"),
        ("Activity Log", "timeline_doctype", "timeline_name"),
    ] {
        db.execute(
            py,
            &format!(
                "update\n\t\t\t`tab{table}`\n\t\tset\n\t\t\t{dt_field}=NULL, {name_field}=NULL\n\t\twhere\n\t\t\t{dt_field}=%s and {name_field}=%s"
            ),
            Some(params.as_any()),
            false,
        )?;
    }
    Ok(())
}

fn ignored_on_delete(ctx: &Ctx<'_>) -> PyResult<Vec<String>> {
    ctx.hook_strings("ignore_links_on_delete")
}

fn strings(v: &Bound<'_, PyAny>) -> PyResult<Vec<String>> {
    let mut out = Vec::new();
    if v.is_truthy()? {
        for x in v.try_iter()? {
            out.push(x?.str()?.to_string());
        }
    }
    Ok(out)
}

/// `check_if_doc_is_linked` with `get_linked_docs` (delete_doc.py:325-414) and `get_link_fields`
/// (frappe:frappe/model/rename_doc.py:458-526).
pub(crate) fn check_if_doc_is_linked(ctx: &Ctx<'_>, doc: &Doc<'_>, method: &str) -> PyResult<()> {
    let py = ctx.py;
    let doctype = doc.doctype()?;
    let name = doc.name()?;
    let mut ignored: Vec<String> = Vec::new();
    if method == "Cancel" {
        ignored.extend(strings(&doc.get("ignore_linked_doctypes")?)?);
    }
    if method == "Delete" {
        ignored.extend(ignored_on_delete(ctx)?);
    }
    let mut fields: Vec<(String, String, Option<i64>)> = Vec::new();
    let standard = ctx.sql_dicts(
        "select `tabDocField`.`parent`, `tabDocField`.`fieldname`, `tabDocType`.`issingle` from `tabDocField` \
         inner join `tabDocType` on `tabDocField`.`parent`=`tabDocType`.`name` \
         where `tabDocField`.`options`=%s and `tabDocField`.`fieldtype`='Link' and `tabDocType`.`is_virtual`=0 and `tabDocField`.`is_virtual`=0",
        vec![ctx.s(&doctype)],
    )?;
    let custom = ctx.sql_dicts(
        "select `tabCustom Field`.`dt` as `parent`, `tabCustom Field`.`fieldname`, `tabDocType`.`issingle` from `tabCustom Field` \
         left join `tabDocType` on `tabCustom Field`.`dt`=`tabDocType`.`name` \
         where `tabCustom Field`.`options`=%s and `tabCustom Field`.`fieldtype`='Link' and `tabCustom Field`.`is_virtual`=0 \
         and ifnull(`tabDocType`.`is_virtual`,0)=0",
        vec![ctx.s(&doctype)],
    )?;
    let setters = ctx.sql_dicts(
        "select `tabProperty Setter`.`doc_type` as `parent`, `tabProperty Setter`.`field_name` as `fieldname`, `tabDocType`.`issingle` \
         from `tabProperty Setter` left join `tabDocType` on `tabProperty Setter`.`doc_type`=`tabDocType`.`name` \
         where `tabProperty Setter`.`property`='options' and `tabProperty Setter`.`value`=%s \
         and `tabProperty Setter`.`field_name` is not null and ifnull(`tabDocType`.`is_virtual`,0)=0",
        vec![ctx.s(&doctype)],
    )?;
    let row = |r: &Bound<'_, PyDict>| -> PyResult<(String, String, Option<i64>)> {
        Ok((
            r.get_item("parent")?
                .map(|v| v.extract())
                .transpose()?
                .unwrap_or_default(),
            r.get_item("fieldname")?
                .map(|v| v.extract())
                .transpose()?
                .unwrap_or_default(),
            r.get_item("issingle")?.and_then(|v| v.extract().ok()),
        ))
    };
    for r in &standard {
        fields.push(row(r)?);
    }
    for r in custom.iter().chain(setters.iter()) {
        let f = row(r)?;
        // skip_dropped_doctypes (rename_doc.py:518-526)
        if f.2.is_some() || ctx.table_exists(&format!("tab{}", f.0))? {
            fields.push(f);
        }
    }
    for (link_dt, link_field, issingle) in fields {
        if ignored.contains(&link_dt) || (link_field == "amended_from" && method == "Cancel") {
            continue;
        }
        let Some((istable, ..)) = ctx.target_flags(&link_dt)? else {
            continue;
        };
        if issingle.unwrap_or(0) != 0 {
            let value = ctx.sql(
                "select `value` from `tabSingles` where `doctype`=%s and `field`=%s",
                vec![ctx.s(&link_dt), ctx.s(&link_field)],
            )?;
            if let Some(v) = value.try_iter()?.next() {
                if v?.get_item(0)?.eq(&name)? {
                    return raise_link_exists(ctx, doc, &link_dt, &link_dt, "");
                }
            }
            continue;
        }
        let columns = if istable {
            "`name`, `docstatus`, `parent`, `parenttype`"
        } else {
            "`name`, `docstatus`"
        };
        let table = quote_identifier(&format!("tab{link_dt}"))?;
        let field = quote_identifier(&link_field)?;
        let rows = ctx.sql_dicts(
            &format!("select {columns} from {table} where {field}=%s"),
            vec![name.clone()],
        )?;
        for item in rows {
            let parent = if istable {
                item.get_item("parent")?
                    .filter(|p| p.is_truthy().unwrap_or(false))
            } else {
                None
            };
            let linked_parent: String = match &parent {
                Some(_) => item
                    .get_item("parenttype")?
                    .map(|v| v.extract())
                    .transpose()?
                    .unwrap_or_default(),
                None => link_dt.clone(),
            };
            if ignored.contains(&linked_parent) {
                continue;
            }
            let docstatus = item
                .get_item("docstatus")?
                .and_then(|v| v.extract::<i64>().ok())
                .unwrap_or(0);
            if method != "Delete" && (method != "Cancel" || docstatus != 1) {
                continue;
            }
            let reference = match &parent {
                Some(p) => p.clone(),
                None => item.get_item("name")?.unwrap_or_else(|| none(py)),
            };
            if link_dt == doctype && reference.eq(&name)? {
                continue;
            }
            return raise_link_exists(ctx, doc, &linked_parent, &reference.str()?.to_string(), "");
        }
    }
    Ok(())
}

/// `check_if_doc_is_dynamically_linked` with `get_dynamic_linked_docs` (delete_doc.py:426-528)
/// over `get_dynamic_links` (frappe:frappe/model/dynamic_links.py:10-67). Stock builds a map of
/// the DocTypes each dynamic link points at (cached in Redis) and queries the tables for this
/// DocType; RFrappe queries each table with the DocType in the filter, which finds the same rows.
pub(crate) fn check_if_doc_is_dynamically_linked(
    ctx: &Ctx<'_>,
    doc: &Doc<'_>,
    method: &str,
) -> PyResult<()> {
    let py = ctx.py;
    let doctype = doc.doctype()?;
    let name = doc.name()?;
    let ignore_hook = ignored_on_delete(ctx)?;
    let ignore_linked = strings(&doc.get("ignore_linked_doctypes")?)?;
    let mut links = ctx.sql_dicts(
        "select `tabDocField`.parent, `tabDocType`.read_only, `tabDocType`.in_create, `tabDocField`.fieldname, `tabDocField`.options \
         from `tabDocField`, `tabDocType` where `tabDocField`.fieldtype='Dynamic Link' and `tabDocType`.`name`=`tabDocField`.parent \
         and `tabDocType`.is_virtual = 0 and `tabDocField`.is_virtual = 0 order by `tabDocType`.read_only, `tabDocType`.in_create",
        vec![],
    )?;
    links.extend(ctx.sql_dicts(
        "select `tabCustom Field`.dt as parent, `tabDocType`.read_only, `tabDocType`.in_create, `tabCustom Field`.fieldname, \
         `tabCustom Field`.options from `tabCustom Field`, `tabDocType` where `tabCustom Field`.fieldtype='Dynamic Link' \
         and `tabDocType`.`name`=`tabCustom Field`.dt order by `tabDocType`.read_only, `tabDocType`.in_create",
        vec![],
    )?);
    for df in links {
        let get = |k: &str| -> PyResult<String> {
            Ok(df
                .get_item(k)?
                .map(|v| v.extract())
                .transpose()?
                .unwrap_or_default())
        };
        let (parent, fieldname, options) = (get("parent")?, get("fieldname")?, get("options")?);
        if ignore_hook.contains(&parent) || (ignore_linked.contains(&parent) && method == "Cancel")
        {
            continue;
        }
        let Some((istable, issingle, ..)) = ctx.target_flags(&parent)? else {
            continue;
        };
        if issingle {
            let rows = ctx.sql(
                "select `field`, `value` from `tabSingles` where `doctype`=%s",
                vec![ctx.s(&parent)],
            )?;
            let ref_doc = PyDict::new(py);
            for r in rows.try_iter()? {
                let r = r?;
                ref_doc.set_item(r.get_item(0)?, r.get_item(1)?)?;
            }
            let at = |k: &str| -> PyResult<Bound<'_, PyAny>> {
                Ok(ref_doc.get_item(k)?.unwrap_or_else(|| none(py)))
            };
            let docstatus = crate::pyval::to_val(&at("docstatus")?).cint();
            if at(&options)?.eq(&doctype)?
                && at(&fieldname)?.eq(&name)?
                && ((method == "Delete" && docstatus != 2)
                    || (method == "Cancel" && docstatus == 1))
            {
                return raise_link_exists(ctx, doc, &parent, &parent, "");
            }
            continue;
        }
        if !ctx.table_exists(&format!("tab{parent}"))? {
            continue;
        }
        let columns = if istable {
            "`name`, `docstatus`, `parent`, `parenttype`, `idx`"
        } else {
            "`name`, `docstatus`"
        };
        let mut query = format!(
            "select {columns} from {} where {}=%s and {}=%s",
            quote_identifier(&format!("tab{parent}"))?,
            quote_identifier(&options)?,
            quote_identifier(&fieldname)?
        );
        if parent == "Submission Queue" && method == "Delete" {
            query.push_str(" and `status`='Queued'");
        }
        match method {
            "Delete" => query.push_str(" and `docstatus`!=2"),
            "Cancel" => query.push_str(" and `docstatus`=1"),
            _ => {}
        }
        for refdoc in ctx.sql_dicts(&query, vec![ctx.s(&doctype), name.clone()])? {
            let item = |k: &str| -> PyResult<Bound<'_, PyAny>> {
                Ok(refdoc.get_item(k)?.unwrap_or_else(|| none(py)))
            };
            let docstatus = crate::pyval::to_val(&item("docstatus")?).cint();
            if !((method == "Delete" && docstatus != 2) || (method == "Cancel" && docstatus == 1)) {
                continue;
            }
            let (ref_dt, ref_name) = if istable {
                (
                    item("parenttype")?.str()?.to_string(),
                    item("parent")?.str()?.to_string(),
                )
            } else {
                (parent.clone(), item("name")?.str()?.to_string())
            };
            if ignore_hook.contains(&ref_dt)
                || (ignore_linked.contains(&ref_dt) && method == "Cancel")
            {
                continue;
            }
            let at = if istable {
                format!("at Row: {}", item("idx")?.str()?)
            } else {
                String::new()
            };
            return raise_link_exists(ctx, doc, &ref_dt, &ref_name, &at);
        }
    }
    Ok(())
}

/// `raise_link_exists_exception` (delete_doc.py:520-535).
fn raise_link_exists(
    ctx: &Ctx<'_>,
    doc: &Doc<'_>,
    reference_doctype: &str,
    reference_name: &str,
    row: &str,
) -> PyResult<()> {
    let link = ctx.py.import("frappe.utils")?.getattr("get_link_to_form")?;
    let doctype = doc.doctype()?;
    let name = doc.name()?;
    let doc_link: String = link.call1((doctype.as_str(), &name, &name))?.extract()?;
    let reference_link: String = link
        .call1((reference_doctype, reference_name, reference_name))?
        .extract()?;
    let shown = if reference_doctype == reference_name {
        ""
    } else {
        reference_doctype
    };
    Err(ctx.throw(
        &format!("Cannot delete or cancel because {doctype} {doc_link} is linked with {shown} {reference_link} {row}"),
        "LinkExistsError",
    ))
}

pub fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_function(wrap_pyfunction!(delete_doc, module)?)?;
    module.add_function(wrap_pyfunction!(delete_dynamic_links_job, module)?)?;
    Ok(())
}
