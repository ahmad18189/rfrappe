//! BOT-03 batch 5c: `frappe.desk.form.load` (frappe:frappe/desk/form/load.py), what the desk
//! reads to open a form: the document, its DocType's bundle and the "docinfo" beside it
//! (comments, communications, attachments, versions, assignments, shares, views, tags); with
//! `frappe.desk.link_title` (frappe:frappe/desk/link_title.py), `share._get_users`
//! (frappe:frappe/share.py:170-180) and `get_document_comments`
//! (frappe:frappe/core/doctype/comment/comment.py:187-228).
//!
//! The Python module keeps stock's names and annotations. Where stock calls a function of its own
//! module by name, the kernel looks the name up on the module. A cached document older than the
//! row is dropped, not replaced (decision 0007, A).

use crate::desk_assign::{b, db, is_exc, mattr, none, o, session_user, throw, tr};
use crate::imports::Modules;
use crate::utils::{builtin, frappe, kw, local, s, R};
use pyo3::prelude::*;
use pyo3::types::{PyDict, PyList, PySet, PyString, PyTuple};

const LOAD: &str = "frappe.desk.form.load";
const FORM_META: &str = "frappe.desk.form.meta";
const LINK_TITLE: &str = "frappe.desk.link_title";
const COMMENT: &str = "frappe.core.doctype.comment.comment";

// ---- plumbing ------------------------------------------------------------------------------------

fn here<'py>(py: Python<'py>, name: &str) -> R<'py> {
    mattr(py, LOAD, name)
}

fn get<'py>(d: &Bound<'py, PyAny>, key: &str) -> R<'py> {
    d.call_method1("get", (key,))
}

fn strs<'py>(py: Python<'py>, items: &[&str]) -> R<'py> {
    Ok(PyList::new(py, items)?.into_any())
}

fn int(py: Python<'_>, v: i64) -> R<'_> {
    o(py, v)
}

/// `frappe.get_all(doctype, **kwargs)`.
fn get_all<'py>(py: Python<'py>, doctype: &str, args: &[(&str, Bound<'py, PyAny>)]) -> R<'py> {
    frappe(py)?
        .getattr("get_all")?
        .call((doctype,), Some(&kw(py, args)?))
}

/// `[field, op, value]`.
fn cond<'py>(py: Python<'py>, field: &str, op: &str, value: Bound<'py, PyAny>) -> R<'py> {
    Ok(PyList::new(py, [s(py, field), s(py, op), value])?.into_any())
}

fn new_dict(py: Python<'_>) -> R<'_> {
    frappe(py)?.getattr("_dict")?.call0()
}

/// `str(value)`, a Python str.
fn pystr<'py>(value: &Bound<'py, PyAny>) -> R<'py> {
    Ok(value.str()?.into_any())
}

fn response(py: Python<'_>) -> R<'_> {
    local(py)?.getattr("response")
}

fn attachment_fields(py: Python<'_>) -> R<'_> {
    strs(
        py,
        &[
            "name",
            "file_name",
            "file_url",
            "file_type",
            "file_size",
            "is_private",
            "attached_to_field",
            "folder",
        ],
    )
}

// ---- getdoc, getdoctype ----------------------------------------------------------------------------

/// `getdoc(doctype, name)` (load.py:23-59).
#[pyfunction]
fn load_getdoc<'py>(
    py: Python<'py>,
    doctype: Bound<'py, PyAny>,
    name: Bound<'py, PyAny>,
) -> R<'py> {
    let f = frappe(py)?;
    if !doctype.is_truthy()? || !name.is_truthy()? {
        return Err(PyErr::from_value(
            builtin(py, "Exception")?.call1(("doctype and name required!",))?,
        ));
    }
    let doc = match f.getattr("get_doc")?.call1((&doctype, &name)) {
        Ok(doc) => doc,
        Err(e) if is_exc(py, &e, "DoesNotExistError")? => {
            here(py, "check_doctype_permission")?.call1((&doctype,))?;
            f.getattr("clear_last_message")?.call0()?;
            return Ok(PyList::empty(py).into_any());
        }
        Err(e) => return Err(e),
    };
    doc.call_method1("check_permission", ("read",))?;

    // stock replaces a stale copy (load.py:42-45); RFrappe takes it away (decision 0007, A)
    crate::model::replace_cached_document(py, &doctype, &name, &doc)?;

    here(py, "run_onload")?.call1((&doc,))?;
    doc.call_method0("apply_fieldlevel_read_permissions")?;

    doc.call_method0("add_viewed")?;
    here(py, "get_docinfo")?.call1((&doc,))?;

    doc.call_method0("add_seen")?;
    here(py, "set_link_titles")?.call1((&doc,))?;
    if response(py)?.getattr("docs")?.is_none() {
        let fresh = new_dict(py)?;
        fresh.set_item("docs", PyList::empty(py))?;
        local(py)?.setattr("response", fresh)?;
    }
    response(py)?
        .getattr("docs")?
        .call_method1("append", (doc,))?;
    Ok(none(py))
}

/// `getdoctype(doctype, with_parent=False)` (load.py:62-79).
#[pyfunction]
fn load_getdoctype(
    py: Python<'_>,
    doctype: Bound<'_, PyAny>,
    with_parent: Bound<'_, PyAny>,
) -> PyResult<()> {
    let mut docs = PyList::empty(py).into_any();
    let mut parent = none(py);
    if with_parent.is_truthy()? {
        parent = mattr(py, "frappe.model.meta", "get_parent_dt")?.call1((&doctype,))?;
        if parent.is_truthy()? {
            docs = here(py, "get_meta_bundle")?.call1((&parent,))?;
            response(py)?.set_item("parent_dt", &parent)?;
        }
    }
    if !docs.is_truthy()? {
        docs = here(py, "get_meta_bundle")?.call1((&doctype,))?;
    }
    let of = if parent.is_truthy()? {
        &parent
    } else {
        &doctype
    };
    let settings = here(py, "get_user_settings")?.call1((of,))?;
    response(py)?.set_item("user_settings", settings)?;
    response(py)?
        .getattr("docs")?
        .call_method1("extend", (docs,))?;
    Ok(())
}

/// `get_meta_bundle(doctype)` (load.py:82-90): the DocType and its child tables'.
#[pyfunction]
fn load_get_meta_bundle<'py>(py: Python<'py>, doctype: Bound<'py, PyAny>) -> R<'py> {
    let form_meta = mattr(py, FORM_META, "get_meta")?.call1((&doctype,))?;
    let bundle = PyList::empty(py);
    bundle.append(form_meta.call_method(
        "as_dict",
        (),
        Some(&kw(py, &[("no_nulls", b(py, true))])?),
    )?)?;
    let tables = mattr(py, "frappe.model", "table_fields")?;
    for df in form_meta.getattr("fields")?.try_iter()? {
        let df = df?;
        if !tables.contains(df.getattr("fieldtype")?)? {
            continue;
        }
        let child = mattr(py, FORM_META, "get_meta")?.call1((df.getattr("options")?,))?;
        bundle.append(child.call_method(
            "as_dict",
            (),
            Some(&kw(
                py,
                &[("no_nulls", b(py, true)), ("parenttype", doctype.clone())],
            )?),
        )?)?;
    }
    Ok(bundle.into_any())
}

// ---- get_docinfo -------------------------------------------------------------------------------------

/// `get_docinfo(doc=None, doctype=None, name=None)` (load.py:93-138). A given `doc` is not
/// checked, as in stock; a request can only send text or a plain dict there, which has no
/// `doctype` attribute.
#[pyfunction]
fn load_get_docinfo<'py>(
    py: Python<'py>,
    doc: Bound<'py, PyAny>,
    doctype: Bound<'py, PyAny>,
    name: Bound<'py, PyAny>,
) -> PyResult<()> {
    let f = frappe(py)?;
    let get_docshares = mattr(py, "frappe.share", "_get_users")?;
    let doc = if doc.is_truthy()? {
        doc
    } else {
        f.getattr("get_lazy_doc")?.call(
            (doctype, name),
            Some(&kw(py, &[("check_permission", b(py, true))])?),
        )?
    };
    let of = || -> PyResult<(Bound<'py, PyAny>, Bound<'py, PyAny>)> {
        Ok((doc.getattr("doctype")?, doc.getattr("name")?))
    };
    let all =
        here(py, "_get_communications")?.call(of()?, Some(&kw(py, &[("limit", int(py, 21)?)])?))?;
    let (automated, others) = (PyList::empty(py), PyList::empty(py));
    for msg in all.try_iter()? {
        let msg = msg?;
        if msg
            .get_item("communication_type")?
            .eq("Automated Message")?
        {
            automated.append(msg)?;
        } else {
            others.append(msg)?;
        }
    }

    let docinfo = f.getattr("_dict")?.call(
        (),
        Some(&kw(py, &[("user_info", PyDict::new(py).into_any())])?),
    )?;
    here(py, "add_comments")?.call1((&doc, &docinfo))?;

    let values = PyDict::new(py);
    values.set_item("doctype", doc.getattr("doctype")?)?;
    values.set_item("name", doc.getattr("name")?)?;
    values.set_item("attachments", here(py, "get_attachments")?.call1(of()?)?)?;
    values.set_item("communications", others)?;
    values.set_item("automated_messages", automated)?;
    values.set_item("versions", here(py, "get_versions")?.call1((&doc,))?)?;
    values.set_item("assignments", here(py, "get_assignments")?.call1(of()?)?)?;
    values.set_item(
        "permissions",
        here(py, "get_doc_permissions")?.call1((&doc,))?,
    )?;
    values.set_item("shared", get_docshares.call1((&doc,))?)?;
    values.set_item("views", here(py, "get_view_logs")?.call1((&doc,))?)?;
    values.set_item(
        "additional_timeline_content",
        here(py, "get_additional_timeline_content")?.call1(of()?)?,
    )?;
    values.set_item(
        "milestones",
        here(py, "get_milestones")?.call(of()?, Some(&kw(py, &[("limit", int(py, 0)?)])?))?,
    )?;
    let (dt, dn) = of()?;
    values.set_item(
        "is_document_followed",
        here(py, "is_document_followed")?.call1((dt, dn, session_user(py)?))?,
    )?;
    values.set_item("tags", here(py, "get_tags")?.call1(of()?)?)?;
    values.set_item(
        "document_email",
        here(py, "get_document_email")?.call1(of()?)?,
    )?;
    docinfo.call_method1("update", (values,))?;

    here(py, "update_user_info")?.call1((&docinfo, &doc))?;
    response(py)?.set_item("docinfo", docinfo)
}

/// `add_comments(doc, docinfo)` (load.py:141-175): the comments in one list per kind.
#[pyfunction]
fn load_add_comments<'py>(
    py: Python<'py>,
    doc: Bound<'py, PyAny>,
    docinfo: Bound<'py, PyAny>,
) -> R<'py> {
    for list in [
        "comments",
        "share_logs",
        "assignment_logs",
        "attachment_logs",
        "info_logs",
        "like_logs",
        "workflow_logs",
    ] {
        docinfo.setattr(list, PyList::empty(py))?;
    }
    let comments = here(py, "get_document_comments")?.call(
        (doc.getattr("doctype")?, doc.getattr("name")?),
        Some(&kw(
            py,
            &[(
                "fields",
                strs(
                    py,
                    &[
                        "name",
                        "creation",
                        "content",
                        "owner",
                        "comment_type",
                        "published",
                    ],
                )?,
            )],
        )?),
    )?;
    for c in comments.try_iter()? {
        let c = c?;
        let kind = c.getattr("comment_type")?;
        let list = match kind.extract::<String>().unwrap_or_default().as_str() {
            "Comment" => {
                as_markdown(py, &c)?;
                "comments"
            }
            "Shared" | "Unshared" => "share_logs",
            "Assignment Completed" | "Assigned" => "assignment_logs",
            "Attachment" | "Attachment Removed" => "attachment_logs",
            "Info" | "Edit" | "Label" => "info_logs",
            "Like" => "like_logs",
            "Workflow" => "workflow_logs",
            _ => continue,
        };
        docinfo.getattr(list)?.call_method1("append", (c,))?;
    }
    Ok(comments)
}

/// `c.content = frappe.utils.markdown(c.content)`.
fn as_markdown<'py>(py: Python<'py>, c: &Bound<'py, PyAny>) -> PyResult<()> {
    let html = mattr(py, "frappe.utils", "markdown")?.call1((c.getattr("content")?,))?;
    c.setattr("content", html)
}

/// `get_milestones(doctype, name, start=0, limit=20)` (load.py:178-188).
#[pyfunction]
fn load_get_milestones<'py>(
    py: Python<'py>,
    doctype: Bound<'py, PyAny>,
    name: Bound<'py, PyAny>,
    start: Bound<'py, PyAny>,
    limit: Bound<'py, PyAny>,
) -> R<'py> {
    get_all(
        py,
        "Milestone",
        &[
            (
                "fields",
                strs(py, &["name", "creation", "owner", "track_field", "value"])?,
            ),
            (
                "filters",
                kw(
                    py,
                    &[
                        ("reference_type", doctype),
                        ("reference_name", pystr(&name)?),
                    ],
                )?
                .into_any(),
            ),
            ("limit_start", start),
            ("limit", limit),
            ("order_by", s(py, "creation desc")),
        ],
    )
}

/// `get_attachments(dt, dn)` (load.py:191-205).
#[pyfunction]
fn load_get_attachments<'py>(
    py: Python<'py>,
    dt: Bound<'py, PyAny>,
    dn: Bound<'py, PyAny>,
) -> R<'py> {
    get_all(
        py,
        "File",
        &[
            ("fields", attachment_fields(py)?),
            (
                "filters",
                kw(
                    py,
                    &[
                        ("attached_to_name", pystr(&dn)?),
                        ("attached_to_doctype", dt),
                    ],
                )?
                .into_any(),
            ),
        ],
    )
}

/// `get_filtered_attachments(dt, dn, filters)` (load.py:208-240).
#[pyfunction]
fn load_get_filtered_attachments<'py>(
    py: Python<'py>,
    dt: Bound<'py, PyAny>,
    dn: Bound<'py, PyAny>,
    filters: Bound<'py, PyAny>,
) -> R<'py> {
    let f = frappe(py)?;
    f.getattr("get_doc")?
        .call1((&dt, &dn))?
        .call_method1("check_permission", ("read",))?;
    let filters = f.getattr("parse_json")?.call1((filters,))?;
    let four_values = |row: &Bound<'py, PyAny>| -> PyResult<bool> {
        let Ok(row) = row.cast::<PyList>() else {
            return Ok(false);
        };
        if row.len() != 4 {
            return Ok(false);
        }
        for i in 0..3 {
            if !row.get_item(i)?.is_instance_of::<PyString>() {
                return Ok(false);
            }
        }
        Ok(true)
    };
    let mut valid = filters.is_instance_of::<PyList>();
    if valid {
        for row in filters.try_iter()? {
            if !four_values(&row?)? {
                valid = false;
                break;
            }
        }
    }
    if !valid {
        let msg = "Filters must be four-value rows with string doctypes, fields, and operators.";
        return Err(throw(py, &tr(py, msg)?, None, None));
    }
    let rows = PyList::new(
        py,
        [
            PyList::new(
                py,
                [
                    s(py, "File"),
                    s(py, "attached_to_name"),
                    s(py, "="),
                    pystr(&dn)?,
                ],
            )?,
            PyList::new(
                py,
                [s(py, "File"), s(py, "attached_to_doctype"), s(py, "="), dt],
            )?,
        ],
    )?;
    let mut of_files = true;
    for row in filters.try_iter()? {
        let row = row?;
        of_files &= row.get_item(0)?.eq("File")?;
        rows.append(row)?;
    }
    if !of_files {
        let msg = tr(py, "Attachment Gallery filters must target File.")?;
        return Err(throw(py, &msg, None, None));
    }
    get_all(
        py,
        "File",
        &[
            ("fields", attachment_fields(py)?),
            ("filters", rows.into_any()),
            ("limit", int(py, 0)?),
        ],
    )
}

/// `get_versions(doc)` (load.py:243-252).
#[pyfunction]
fn load_get_versions<'py>(py: Python<'py>, doc: Bound<'py, PyAny>) -> R<'py> {
    if !doc.getattr("meta")?.getattr("track_changes")?.is_truthy()? {
        return Ok(PyList::empty(py).into_any());
    }
    get_all(
        py,
        "Version",
        &[
            (
                "filters",
                kw(
                    py,
                    &[
                        ("ref_doctype", doc.getattr("doctype")?),
                        ("docname", pystr(&doc.getattr("name")?)?),
                    ],
                )?
                .into_any(),
            ),
            ("fields", strs(py, &["name", "owner", "creation", "data"])?),
            ("limit", int(py, 10)?),
            ("order_by", s(py, "creation desc")),
        ],
    )
}

// ---- communications ------------------------------------------------------------------------------------

/// `get_communications(doctype, name, start=0, limit=20)` (load.py:255-261).
#[pyfunction]
fn load_get_communications<'py>(
    py: Python<'py>,
    doctype: Bound<'py, PyAny>,
    name: Bound<'py, PyAny>,
    start: Bound<'py, PyAny>,
    limit: Bound<'py, PyAny>,
) -> R<'py> {
    let cint = mattr(py, "frappe.utils", "cint")?;
    frappe(py)?
        .getattr("get_lazy_doc")?
        .call1((&doctype, &name))?
        .call_method0("check_permission")?;
    here(py, "_get_communications")?.call1((
        doctype,
        name,
        cint.call1((start,))?,
        cint.call1((limit,))?,
    ))
}

/// `get_comments(doctype, name, comment_type="Comment")` (load.py:264-292).
#[pyfunction]
fn load_get_comments<'py>(
    py: Python<'py>,
    doctype: Bound<'py, PyAny>,
    name: Bound<'py, PyAny>,
    comment_type: Bound<'py, PyAny>,
) -> R<'py> {
    let types = if comment_type.is_instance_of::<PyList>() {
        comment_type
    } else {
        match comment_type
            .extract::<String>()
            .unwrap_or_default()
            .as_str()
        {
            "share" => strs(py, &["Shared", "Unshared"])?,
            "assignment" => strs(py, &["Assignment Completed", "Assigned"])?,
            "attachment" => strs(py, &["Attachment", "Attachment Removed"])?,
            _ => PyList::new(py, [comment_type])?.into_any(),
        }
    };
    let comments = here(py, "get_document_comments")?.call(
        (doctype, name),
        Some(&kw(
            py,
            &[
                (
                    "fields",
                    strs(
                        py,
                        &["name", "creation", "content", "owner", "comment_type"],
                    )?,
                ),
                ("comment_types", types),
            ],
        )?),
    )?;
    for c in comments.try_iter()? {
        let c = c?;
        if c.getattr("comment_type")?.eq("Comment")? {
            as_markdown(py, &c)?;
        }
    }
    Ok(comments)
}

/// `_get_communications(doctype, name, start=0, limit=20)` (load.py:295-307).
#[pyfunction]
fn load_private_get_communications<'py>(
    py: Python<'py>,
    doctype: Bound<'py, PyAny>,
    name: Bound<'py, PyAny>,
    start: Bound<'py, PyAny>,
    limit: Bound<'py, PyAny>,
) -> R<'py> {
    let communications =
        here(py, "get_communication_data")?.call1((doctype, name, start, limit))?;
    for c in communications.try_iter()? {
        let c = c?;
        let kind = c.getattr("communication_type")?;
        if kind.eq("Communication")? || kind.eq("Automated Message")? {
            let files = get_all(
                py,
                "File",
                &[
                    ("fields", strs(py, &["file_url", "is_private"])?),
                    (
                        "filters",
                        kw(
                            py,
                            &[
                                ("attached_to_doctype", s(py, "Communication")),
                                ("attached_to_name", c.getattr("name")?),
                            ],
                        )?
                        .into_any(),
                    ),
                ],
            )?;
            c.setattr(
                "attachments",
                py.module("json")?.call_method1("dumps", (files,))?,
            )?;
        }
    }
    Ok(communications)
}

/// The columns `get_communication_data` reads by default (load.py:335-342), in stock's layout.
const COMMUNICATION_FIELDS: &str = "
			C.name, C.communication_type, C.communication_medium,
			C.communication_date, C.content,
			C.sender, C.sender_full_name, C.cc, C.bcc,
			C.creation AS creation, C.subject, C.delivery_status,
			C._liked_by, C.reference_doctype, C.reference_name,
			C.read_by_recipient, C.recipients
		";

/// `get_communication_data(...)` (load.py:310-397): the document's own communications and those
/// linked in their timeline, newest first, in stock's statement text. Only MariaDB is served, so
/// the SQLite text is not made.
#[pyfunction]
#[allow(clippy::too_many_arguments)]
fn load_get_communication_data<'py>(
    py: Python<'py>,
    doctype: Bound<'py, PyAny>,
    name: Bound<'py, PyAny>,
    start: Bound<'py, PyAny>,
    limit: Bound<'py, PyAny>,
    after: Bound<'py, PyAny>,
    fields: Bound<'py, PyAny>,
    group_by: Bound<'py, PyAny>,
    as_dict: Bound<'py, PyAny>,
) -> R<'py> {
    let text = |v: &Bound<'py, PyAny>| -> PyResult<String> {
        builtin(py, "format")?.call1((v,))?.extract()
    };
    let fields = if fields.is_truthy()? {
        text(&fields)?
    } else {
        COMMUNICATION_FIELDS.to_string()
    };
    let mut conditions = String::new();
    if after.is_truthy()? {
        conditions += &format!(
            "
			AND C.communication_date > {}
		",
            text(&after)?
        );
    }
    if doctype.eq("User")? {
        conditions += "
			AND NOT (C.reference_doctype='User' AND C.communication_type='Communication')
		";
    }
    let group_by = if group_by.is_truthy()? {
        text(&group_by)?
    } else {
        String::new()
    };
    let part1 = format!(
        "
		SELECT {fields}
		FROM `tabCommunication` as C
		WHERE C.communication_type IN ('Communication', 'Automated Message')
		AND (C.reference_doctype = %(doctype)s AND C.reference_name = %(name)s)
		{conditions}
		ORDER BY C.communication_date DESC
		LIMIT %(cte_limit)s
	"
    );
    let part2 = format!(
        "
		SELECT {fields}
		FROM `tabCommunication` as C
		INNER JOIN `tabCommunication Link` ON C.name=`tabCommunication Link`.parent
		WHERE C.communication_type IN ('Communication', 'Automated Message')
		AND `tabCommunication Link`.link_doctype = %(doctype)s AND `tabCommunication Link`.link_name = %(name)s
		{conditions}
		ORDER BY `tabCommunication Link`.communication_date DESC
		LIMIT %(cte_limit)s
	"
    );
    let query = format!(
        "
		WITH part1 AS ({part1}), part2 AS ({part2})
		SELECT *
		FROM (
			SELECT * FROM part1
			UNION
			SELECT * FROM part2
		) AS combined
		{group_by}
		ORDER BY communication_date DESC
		LIMIT %(limit)s
		OFFSET %(start)s
		"
    );
    let values = PyDict::new(py);
    values.set_item("doctype", doctype)?;
    values.set_item("name", pystr(&name)?)?;
    values.set_item(
        "start",
        mattr(py, "frappe.utils", "cint")?.call1((&start,))?,
    )?;
    values.set_item("limit", &limit)?;
    values.set_item("cte_limit", limit.add(start)?)?;
    let by_type = PyDict::new(py);
    by_type.set_item("*", query)?;
    db(py)?.call_method(
        "multisql",
        (by_type, values),
        Some(&kw(py, &[("as_dict", as_dict)])?),
    )
}

// ---- the smaller parts of docinfo ------------------------------------------------------------------------

/// `get_assignments(dt, dn)` (load.py:400-410).
#[pyfunction]
fn load_get_assignments<'py>(
    py: Python<'py>,
    dt: Bound<'py, PyAny>,
    dn: Bound<'py, PyAny>,
) -> R<'py> {
    let closed = PyTuple::new(py, ["Cancelled", "Closed"])?.into_any();
    get_all(
        py,
        "ToDo",
        &[
            (
                "fields",
                strs(
                    py,
                    &["name", "allocated_to as owner", "description", "status"],
                )?,
            ),
            (
                "filters",
                kw(
                    py,
                    &[
                        ("reference_type", dt),
                        ("reference_name", pystr(&dn)?),
                        (
                            "status",
                            PyTuple::new(py, [s(py, "not in"), closed])?.into_any(),
                        ),
                        ("allocated_to", PyTuple::new(py, ["is", "set"])?.into_any()),
                    ],
                )?
                .into_any(),
            ),
        ],
    )
}

/// `run_onload(doc)` (load.py:413-415).
#[pyfunction]
fn load_run_onload(py: Python<'_>, doc: Bound<'_, PyAny>) -> PyResult<()> {
    doc.call_method1("set", ("__onload", new_dict(py)?))?;
    doc.call_method1("run_method", ("onload",))?;
    Ok(())
}

/// `get_view_logs(doc)` (load.py:418-431).
#[pyfunction]
fn load_get_view_logs<'py>(py: Python<'py>, doc: Bound<'py, PyAny>) -> R<'py> {
    if !doc.getattr("meta")?.getattr("track_views")?.is_truthy()? {
        return Ok(PyList::empty(py).into_any());
    }
    get_all(
        py,
        "View Log",
        &[
            (
                "filters",
                kw(
                    py,
                    &[
                        ("reference_doctype", doc.getattr("doctype")?),
                        ("reference_name", pystr(&doc.getattr("name")?)?),
                    ],
                )?
                .into_any(),
            ),
            ("fields", strs(py, &["name", "creation", "owner"])?),
            ("order_by", s(py, "creation desc")),
        ],
    )
}

/// `get_tags(doctype, name)` (load.py:434-447).
#[pyfunction]
fn load_get_tags<'py>(
    py: Python<'py>,
    doctype: Bound<'py, PyAny>,
    name: Bound<'py, PyAny>,
) -> R<'py> {
    if !mattr(py, "frappe.desk.doctype.tag_link.tag_link", "has_tags")?
        .call1((&doctype,))?
        .is_truthy()?
    {
        return Ok(s(py, ""));
    }
    let tags = get_all(
        py,
        "Tag Link",
        &[
            (
                "filters",
                kw(
                    py,
                    &[("document_type", doctype), ("document_name", pystr(&name)?)],
                )?
                .into_any(),
            ),
            ("fields", strs(py, &["tag"])?),
            ("pluck", s(py, "tag")),
        ],
    )?;
    s(py, ",").call_method1("join", (tags,))
}

/// `get_document_email(doctype, name)` (load.py:450-458).
#[pyfunction]
fn load_get_document_email<'py>(
    py: Python<'py>,
    doctype: Bound<'py, PyAny>,
    name: Bound<'py, PyAny>,
) -> R<'py> {
    let email = mattr(
        py,
        "frappe.email.doctype.email_account.email_account",
        "get_automatic_email_link",
    )?
    .call0()?;
    if !email.is_truthy()? {
        return Ok(none(py));
    }
    let email = email.call_method1("split", ("@",))?;
    let quote = |v: Bound<'py, PyAny>| -> R<'py> {
        here(py, "quote")?.call((v,), Some(&kw(py, &[("safe", s(py, ""))])?))
    };
    let text = format!(
        "{}+{}={}@{}",
        email.get_item(0)?.str()?,
        quote(doctype)?.str()?,
        quote(here(py, "cstr")?.call1((name,))?)?.str()?,
        email.get_item(1)?.str()?
    );
    Ok(s(py, &text))
}

/// `get_automatic_email_link()` (frappe:frappe/email/doctype/email_account/email_account.py:
/// 1168-1174): stock's shared key, which `EmailAccount.clear_cache` (:354-356) deletes; None is
/// kept for the request only.
#[pyfunction]
fn email_get_automatic_email_link(py: Python<'_>) -> R<'_> {
    let key = "automatic_linking_email";
    let local = local(py)?.getattr("cache")?;
    let name = pyo3::types::PyBytes::new(py, &crate::cache::make_key(py, key)?);
    if local.contains(&name)? {
        return local.get_item(&name);
    }
    if let Some(v) = crate::cache::get_shared(py, key)? {
        if !v.is_none() {
            local.set_item(&name, &v)?;
            return Ok(v);
        }
    }
    let filters = PyDict::new(py);
    filters.set_item("enable_incoming", 1)?;
    filters.set_item("enable_automatic_linking", 1)?;
    let email = db(py)?.call_method1("get_value", ("Email Account", filters, "email_id"))?;
    crate::cache::set_shared(py, key, &email)?;
    local.set_item(&name, &email)?;
    Ok(email)
}

/// `get_additional_timeline_content(doctype, docname)` (load.py:461-470).
#[pyfunction]
fn load_get_additional_timeline_content<'py>(
    py: Python<'py>,
    doctype: Bound<'py, PyAny>,
    docname: Bound<'py, PyAny>,
) -> R<'py> {
    let f = frappe(py)?;
    let contents = PyList::empty(py);
    let hooks = f
        .getattr("get_hooks")?
        .call1(("additional_timeline_content", PyDict::new(py)))?;
    let all = hooks.call_method1("get", ("*", PyList::empty(py)))?;
    let current = hooks.call_method1("get", (&doctype, PyList::empty(py)))?;
    for method in all.add(current)?.try_iter()? {
        let rows = f
            .getattr("get_attr")?
            .call1((method?,))?
            .call1((&doctype, &docname))?;
        if rows.is_truthy()? {
            contents.call_method1("extend", (rows,))?;
        }
    }
    Ok(contents.into_any())
}

// ---- link titles -------------------------------------------------------------------------------------------

/// `set_link_titles(doc)` (load.py:473-478).
#[pyfunction]
fn load_set_link_titles(py: Python<'_>, doc: Bound<'_, PyAny>) -> PyResult<()> {
    let titles = PyDict::new(py);
    for name in [
        "get_title_values_for_link_and_dynamic_link_fields",
        "get_title_values_for_table_and_multiselect_fields",
    ] {
        titles.call_method1("update", (here(py, name)?.call1((&doc,))?,))?;
    }
    here(py, "send_link_titles")?.call1((titles,))?;
    Ok(())
}

/// `get_title_values_for_link_and_dynamic_link_fields(doc, link_fields=None)` (load.py:481-501):
/// the titles are read without a permission check, as in stock.
#[pyfunction]
fn load_get_title_values_for_links<'py>(
    py: Python<'py>,
    doc: Bound<'py, PyAny>,
    link_fields: Bound<'py, PyAny>,
) -> R<'py> {
    let get_meta = frappe(py)?.getattr("get_meta")?;
    let titles = PyDict::new(py);
    let link_fields = if link_fields.is_truthy()? {
        link_fields
    } else {
        let meta = get_meta.call1((doc.getattr("doctype")?,))?;
        meta.call_method0("get_link_fields")?
            .add(meta.call_method0("get_dynamic_link_fields")?)?
    };
    for field in link_fields.try_iter()? {
        let field = field?;
        let fieldname = field.getattr("fieldname")?;
        let value = builtin(py, "getattr")?.call1((&doc, fieldname, py.None()))?;
        if !value.is_truthy()? {
            continue;
        }
        let options = field.getattr("options")?;
        let doctype = if field.getattr("fieldtype")?.eq("Link")? {
            options
        } else {
            doc.call_method1("get", (options,))?
        };
        if !doctype.is_truthy()? {
            continue;
        }
        let meta = get_meta.call1((&doctype,))?;
        if !meta.is_truthy()?
            || !meta.getattr("title_field")?.is_truthy()?
            || !meta.getattr("show_title_field_in_link")?.is_truthy()?
        {
            continue;
        }
        let title = db(py)?.call_method(
            "get_value",
            (&doctype, &value, meta.getattr("title_field")?),
            Some(&kw(py, &[("cache", b(py, true)), ("order_by", none(py))])?),
        )?;
        let key = doctype.add("::")?.add(&value)?;
        titles.set_item(key, if title.is_truthy()? { title } else { value })?;
    }
    Ok(titles.into_any())
}

/// `get_title_values_for_table_and_multiselect_fields(doc, table_fields=None)` (load.py:504-518).
#[pyfunction]
fn load_get_title_values_for_tables<'py>(
    py: Python<'py>,
    doc: Bound<'py, PyAny>,
    table_fields: Bound<'py, PyAny>,
) -> R<'py> {
    let titles = PyDict::new(py);
    let table_fields = if table_fields.is_truthy()? {
        table_fields
    } else {
        frappe(py)?
            .getattr("get_meta")?
            .call1((doc.getattr("doctype")?,))?
            .call_method(
                "get_table_fields",
                (),
                Some(&kw(py, &[("include_computed", b(py, true))])?),
            )?
    };
    for field in table_fields.try_iter()? {
        let fieldname = field?.getattr("fieldname")?;
        if !doc.call_method1("get", (&fieldname,))?.is_truthy()? {
            continue;
        }
        for value in doc.call_method1("get", (&fieldname,))?.try_iter()? {
            let of_row =
                here(py, "get_title_values_for_link_and_dynamic_link_fields")?.call1((value?,))?;
            titles.call_method1("update", (of_row,))?;
        }
    }
    Ok(titles.into_any())
}

/// `update_user_info(docinfo, doc=None)` (load.py:521-541).
#[pyfunction]
fn load_update_user_info<'py>(
    py: Python<'py>,
    docinfo: Bound<'py, PyAny>,
    doc: Bound<'py, PyAny>,
) -> PyResult<()> {
    let users = PySet::empty(py)?;
    if doc.is_truthy()? {
        for field in ["owner", "modified_by"] {
            let user = get(&doc, field)?;
            if user.is_truthy()? {
                users.add(user)?;
            }
        }
    }
    for (list, field) in [
        ("communications", "sender"),
        ("shared", "user"),
        ("assignments", "owner"),
        ("views", "owner"),
        ("workflow_logs", "owner"),
        ("like_logs", "owner"),
        ("info_logs", "owner"),
        ("attachment_logs", "owner"),
        ("assignment_logs", "owner"),
        ("comments", "owner"),
        ("versions", "owner"),
    ] {
        for d in docinfo.getattr(list)?.try_iter()? {
            users.add(d?.getattr(field)?)?;
        }
    }
    mattr(py, "frappe.utils", "add_user_info")?.call1((users, docinfo.getattr("user_info")?))?;
    Ok(())
}

/// `get_user_info_for_viewers(users)` (load.py:544-550).
#[pyfunction]
fn load_get_user_info_for_viewers<'py>(py: Python<'py>, users: Bound<'py, PyAny>) -> R<'py> {
    let info = PyDict::new(py);
    let users = frappe(py)?.getattr("parse_json")?.call1((users,))?;
    for user in users.try_iter()? {
        mattr(py, "frappe.utils", "add_user_info")?.call1((user?, &info))?;
    }
    Ok(info.into_any())
}

// ---- frappe.desk.link_title ------------------------------------------------------------------------------

/// `get_link_title_field(doctype)` (link_title.py:13-25).
#[pyfunction]
fn link_title_get_link_title_field<'py>(py: Python<'py>, doctype: Bound<'py, PyAny>) -> R<'py> {
    let f = frappe(py)?;
    let meta = f.getattr("get_meta")?.call1((&doctype,))?;
    if !meta.getattr("show_title_field_in_link")?.is_truthy()?
        || !meta.getattr("title_field")?.is_truthy()?
    {
        return Ok(none(py));
    }
    let title_field = meta.getattr("title_field")?.call_method0("strip")?;
    if title_field.eq("name")?
        || !f
            .getattr("has_permission")?
            .call1((&doctype, "select"))?
            .is_truthy()?
    {
        return Ok(none(py));
    }
    let permitted = mattr(py, LINK_TITLE, "get_permitted_fields")?.call(
        (&doctype,),
        Some(&kw(py, &[("ignore_virtual", b(py, true))])?),
    )?;
    if !permitted.contains(&title_field)? {
        return Ok(none(py));
    }
    Ok(title_field)
}

/// `get_link_titles(doctype, title_field, names, *, ignore_user_permissions=False)`
/// (link_title.py:28-42).
#[pyfunction]
fn link_title_get_link_titles<'py>(
    py: Python<'py>,
    doctype: Bound<'py, PyAny>,
    title_field: Bound<'py, PyAny>,
    names: Bound<'py, PyAny>,
    ignore_user_permissions: Bound<'py, PyAny>,
) -> R<'py> {
    let titles = PyDict::new(py);
    let names = builtin(py, "list")?.call1((names,))?;
    let batches = mattr(py, LINK_TITLE, "create_batch")?
        .call1((names, mattr(py, LINK_TITLE, "TITLE_BATCH_SIZE")?))?;
    for batch in batches.try_iter()? {
        let batch = batch?;
        let limit = batch.len()?;
        let filters = PyDict::new(py);
        filters.set_item("name", PyTuple::new(py, [s(py, "in"), batch])?)?;
        let rows = frappe(py)?.getattr("get_list")?.call(
            (&doctype,),
            Some(&kw(
                py,
                &[
                    ("filters", filters.into_any()),
                    (
                        "fields",
                        PyList::new(py, [s(py, "name"), title_field.clone()])?.into_any(),
                    ),
                    ("limit", o(py, limit)?),
                    ("ignore_user_permissions", ignore_user_permissions.clone()),
                ],
            )?),
        )?;
        for row in rows.try_iter()? {
            let row = row?;
            titles.set_item(
                row.getattr("name")?,
                row.call_method1("get", (&title_field,))?,
            )?;
        }
    }
    Ok(titles.into_any())
}

/// `send_link_titles(link_titles)` (link_title.py:45-50).
#[pyfunction]
fn link_title_send_link_titles(py: Python<'_>, link_titles: Bound<'_, PyAny>) -> PyResult<()> {
    let response = response(py)?;
    if !response.contains("_link_titles")? {
        response.set_item("_link_titles", PyDict::new(py))?;
    }
    response
        .get_item("_link_titles")?
        .call_method1("update", (link_titles,))?;
    Ok(())
}

/// `get_report_link_titles(columns, rows)` (link_title.py:53-65).
#[pyfunction]
fn link_title_get_report_link_titles<'py>(
    py: Python<'py>,
    columns: Bound<'py, PyAny>,
    rows: Bound<'py, PyAny>,
) -> R<'py> {
    let or_list = |v: Bound<'py, PyAny>| -> R<'py> {
        Ok(if v.is_truthy()? {
            v
        } else {
            PyList::empty(py).into_any()
        })
    };
    let titles = PyDict::new(py);
    let by_doctype = mattr(py, LINK_TITLE, "get_link_names_by_doctype")?
        .call1((or_list(columns)?, or_list(rows)?))?;
    for item in by_doctype.call_method0("items")?.try_iter()? {
        let item = item?;
        let (key, names) = (item.get_item(0)?, item.get_item(1)?);
        let (doctype, ignore) = (key.get_item(0)?, key.get_item(1)?);
        let title_field = mattr(py, LINK_TITLE, "get_link_title_field")?.call1((&doctype,))?;
        if !title_field.is_truthy()? {
            continue;
        }
        let found = mattr(py, LINK_TITLE, "get_link_titles")?.call(
            (&doctype, title_field, names),
            Some(&kw(py, &[("ignore_user_permissions", ignore)])?),
        )?;
        for pair in found.call_method0("items")?.try_iter()? {
            let pair = pair?;
            titles.set_item(
                format!("{}::{}", doctype.str()?, pair.get_item(0)?.str()?),
                pair.get_item(1)?,
            )?;
        }
    }
    Ok(titles.into_any())
}

/// `get_link_names_by_doctype(columns, rows)` (link_title.py:68-90).
#[pyfunction]
fn link_title_get_link_names_by_doctype<'py>(
    py: Python<'py>,
    columns: Bound<'py, PyAny>,
    rows: Bound<'py, PyAny>,
) -> R<'py> {
    let mut link_columns = Vec::new();
    for (index, column) in columns.try_iter()?.enumerate() {
        let column = column?;
        if !column.is_instance_of::<PyDict>()
            || !get(&column, "fieldtype")?.eq("Link")?
            || !get(&column, "fieldname")?.is_truthy()?
            || !get(&column, "options")?.is_truthy()?
        {
            continue;
        }
        let key = PyTuple::new(
            py,
            [
                column.get_item("options")?,
                b(py, get(&column, "ignore_user_permissions")?.is_truthy()?),
            ],
        )?;
        link_columns.push((index, column.get_item("fieldname")?, key));
    }
    let by_doctype = PyDict::new(py);
    for row in rows.try_iter()? {
        let row = row?;
        for (index, fieldname, key) in &link_columns {
            // report rows are dicts, except in the prepared report path where they stay lists
            let name = if row.is_instance_of::<PyDict>() {
                row.call_method1("get", (fieldname,))?
            } else if *index < row.len()? {
                row.get_item(*index)?
            } else {
                none(py)
            };
            if name.is_truthy()? {
                by_doctype
                    .call_method1("setdefault", (key, PySet::empty(py)?))?
                    .call_method1("add", (name,))?;
            }
        }
    }
    Ok(by_doctype.into_any())
}

// ---- share and comment helpers ------------------------------------------------------------------------------

/// `share._get_users(doc)` (frappe:frappe/share.py:170-180).
#[pyfunction]
fn share_get_users_of<'py>(py: Python<'py>, doc: Bound<'py, PyAny>) -> R<'py> {
    let readable = mattr(py, "frappe.permissions", "has_permission")?.call(
        (doc.getattr("doctype")?, "read", &doc),
        Some(&kw(py, &[("print_logs", b(py, false))])?),
    )?;
    if !readable.is_truthy()? {
        return Ok(PyList::empty(py).into_any());
    }
    get_all(
        py,
        "DocShare",
        &[
            ("fields", strs(py, &["*"])?),
            (
                "filters",
                kw(
                    py,
                    &[
                        ("share_doctype", doc.getattr("doctype")?),
                        ("share_name", pystr(&doc.getattr("name")?)?),
                    ],
                )?
                .into_any(),
            ),
        ],
    )
}

/// `get_document_comments(reference_doctype, reference_name, fields, comment_types=None,
/// extra_filters=None, user=None, **kwargs)` (comment.py:181-219).
#[pyfunction]
#[allow(clippy::too_many_arguments)]
fn comment_get_document_comments<'py>(
    py: Python<'py>,
    reference_doctype: Bound<'py, PyAny>,
    reference_name: Bound<'py, PyAny>,
    fields: Bound<'py, PyAny>,
    comment_types: Bound<'py, PyAny>,
    extra_filters: Bound<'py, PyAny>,
    user: Bound<'py, PyAny>,
    kwargs: Bound<'py, PyDict>,
) -> R<'py> {
    let filters = PyList::new(
        py,
        [
            cond(py, "reference_doctype", "=", reference_doctype.clone())?,
            cond(py, "reference_name", "=", reference_name.clone())?,
        ],
    )?;
    if extra_filters.is_truthy()? {
        filters.call_method1("extend", (extra_filters,))?;
    }
    let comment_types = if comment_types.is_none() {
        get_all(
            py,
            "Comment",
            &[
                ("filters", filters.clone().into_any()),
                ("pluck", s(py, "comment_type")),
                ("distinct", b(py, true)),
            ],
        )?
    } else {
        comment_types
    };
    let allowed = PyList::empty(py);
    for comment_type in comment_types.try_iter()? {
        let comment_type = comment_type?;
        let probe = frappe(py)?.getattr("_dict")?.call(
            (),
            Some(&kw(
                py,
                &[
                    ("doctype", s(py, "Comment")),
                    ("name", none(py)),
                    ("reference_doctype", reference_doctype.clone()),
                    ("reference_name", reference_name.clone()),
                    ("comment_type", comment_type.clone()),
                ],
            )?),
        )?;
        if mattr(py, COMMENT, "has_controller_permissions")?
            .call((probe, "read"), Some(&kw(py, &[("user", user.clone())])?))?
            .is_truthy()?
        {
            allowed.append(comment_type)?;
        }
    }
    if allowed.is_empty() {
        return Ok(PyList::empty(py).into_any());
    }
    filters.append(cond(py, "comment_type", "in", allowed.into_any())?)?;
    let args = PyDict::new(py);
    args.set_item("fields", fields)?;
    args.set_item("filters", filters)?;
    for (k, v) in kwargs.iter() {
        if args.contains(&k)? {
            return Err(pyo3::exceptions::PyTypeError::new_err(format!(
                "frappe.get_all() got multiple values for keyword argument '{}'",
                k.str()?
            )));
        }
        args.set_item(k, v)?;
    }
    frappe(py)?
        .getattr("get_all")?
        .call(("Comment",), Some(&args))
}

pub(crate) fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    for f in [
        wrap_pyfunction!(load_getdoc, module)?,
        wrap_pyfunction!(load_getdoctype, module)?,
        wrap_pyfunction!(load_get_meta_bundle, module)?,
        wrap_pyfunction!(load_get_docinfo, module)?,
        wrap_pyfunction!(load_add_comments, module)?,
        wrap_pyfunction!(load_get_milestones, module)?,
        wrap_pyfunction!(load_get_attachments, module)?,
        wrap_pyfunction!(load_get_filtered_attachments, module)?,
        wrap_pyfunction!(load_get_versions, module)?,
        wrap_pyfunction!(load_get_communications, module)?,
        wrap_pyfunction!(load_get_comments, module)?,
        wrap_pyfunction!(load_private_get_communications, module)?,
        wrap_pyfunction!(load_get_communication_data, module)?,
        wrap_pyfunction!(load_get_assignments, module)?,
        wrap_pyfunction!(load_run_onload, module)?,
        wrap_pyfunction!(load_get_view_logs, module)?,
        wrap_pyfunction!(load_get_tags, module)?,
        wrap_pyfunction!(load_get_document_email, module)?,
        wrap_pyfunction!(email_get_automatic_email_link, module)?,
        wrap_pyfunction!(load_get_additional_timeline_content, module)?,
        wrap_pyfunction!(load_set_link_titles, module)?,
        wrap_pyfunction!(load_get_title_values_for_links, module)?,
        wrap_pyfunction!(load_get_title_values_for_tables, module)?,
        wrap_pyfunction!(load_update_user_info, module)?,
        wrap_pyfunction!(load_get_user_info_for_viewers, module)?,
        wrap_pyfunction!(link_title_get_link_title_field, module)?,
        wrap_pyfunction!(link_title_get_link_titles, module)?,
        wrap_pyfunction!(link_title_send_link_titles, module)?,
        wrap_pyfunction!(link_title_get_report_link_titles, module)?,
        wrap_pyfunction!(link_title_get_link_names_by_doctype, module)?,
        wrap_pyfunction!(share_get_users_of, module)?,
        wrap_pyfunction!(comment_get_document_comments, module)?,
    ] {
        module.add_function(f)?;
    }
    Ok(())
}
