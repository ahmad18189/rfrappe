//! BOT-03 batch 4b: the Comment controller (frappe:frappe/core/doctype/comment/comment.py),
//! `Document.add_comment` (frappe:frappe/model/document.py:2074-2095) and `publish_realtime`
//! (frappe:frappe/realtime/__init__.py:30-120), which rename and workflow transitions reach.
//!
//! The controller class stays Python (python/frappe/core/doctype/comment/comment.py); each of its
//! methods is one call into these kernels. Mentions (`notify_mentions` with a `.mention` element
//! in the content) are not built and fail visibly.

use crate::links::{db, py_eq, R};
use crate::utils::{frappe, kw, local, s};
use pyo3::prelude::*;
use pyo3::types::{PyDict, PyList, PyString};

/// `Document.add_comment(comment_type="Comment", text=None, comment_email=None, comment_by=None)`.
#[pyfunction]
// Every argument is passed by the Python layer, which carries stock's defaults.
fn add_comment<'py>(
    py: Python<'py>,
    doc: Bound<'py, PyAny>,
    comment_type: Bound<'py, PyAny>,
    text: Option<Bound<'py, PyAny>>,
    comment_email: Option<Bound<'py, PyAny>>,
    comment_by: Option<Bound<'py, PyAny>>,
) -> R<'py> {
    let none = || py.None().into_bound(py);
    let or = |v: Option<Bound<'py, PyAny>>, d: Bound<'py, PyAny>| -> PyResult<Bound<'py, PyAny>> {
        Ok(match v {
            Some(v) if v.is_truthy()? => v,
            _ => d,
        })
    };
    let d = PyDict::new(py);
    d.set_item("doctype", "Comment")?;
    d.set_item("comment_type", &comment_type)?;
    d.set_item(
        "comment_email",
        or(
            comment_email,
            local(py)?.getattr("session")?.getattr("user")?,
        )?,
    )?;
    d.set_item("comment_by", comment_by.unwrap_or_else(none))?;
    d.set_item("reference_doctype", doc.getattr("doctype")?)?;
    d.set_item("reference_name", doc.getattr("name")?)?;
    d.set_item("content", or(text, comment_type.clone())?)?;
    frappe(py)?.getattr("get_doc")?.call1((d,))?.call_method(
        "insert",
        (),
        Some(&kw(py, &[("ignore_permissions", crate::links::t(py))])?),
    )
}

/// `Comment.validate` (comment.py:69-74).
#[pyfunction]
fn comment_validate(py: Python<'_>, doc: Bound<'_, PyAny>) -> PyResult<()> {
    if !doc.getattr("comment_email")?.is_truthy()? {
        doc.setattr(
            "comment_email",
            local(py)?.getattr("session")?.getattr("user")?,
        )?;
    }
    let sanitized = py.import("frappe.utils")?.getattr("sanitize_html")?.call(
        (doc.getattr("content")?,),
        Some(&kw(
            py,
            &[
                ("always_sanitize", crate::links::t(py)),
                (
                    "disallowed_tags",
                    PyList::new(py, ["form", "input", "button"])?.into_any(),
                ),
            ],
        )?),
    )?;
    doc.setattr("content", sanitized)
}

/// `notify_mentions(...)` as `Comment.after_insert` and `on_update` call it (comment.py:59-88):
/// the name `frappe.core.doctype.comment.comment` imported from `frappe.desk.notifications`.
fn notify_mentions(doc: &Bound<'_, PyAny>, previous: Option<&Bound<'_, PyAny>>) -> PyResult<()> {
    let py = doc.py();
    let kwargs = pyo3::types::PyDict::new(py);
    kwargs.set_item("source_doctype", doc.getattr("doctype")?)?;
    kwargs.set_item("source_name", doc.getattr("name")?)?;
    if let Some(previous) = previous {
        kwargs.set_item("previous_content", previous.getattr("content")?)?;
    }
    py.import("frappe.core.doctype.comment.comment")?
        .getattr("notify_mentions")?
        .call(
            (
                doc.getattr("reference_doctype")?,
                doc.getattr("reference_name")?,
                doc.getattr("content")?,
            ),
            Some(&kwargs),
        )?;
    Ok(())
}

/// `Comment.notify_change(action)` (comment.py:94-113).
fn notify_change(py: Python<'_>, doc: &Bound<'_, PyAny>, action: &str) -> PyResult<()> {
    let comment_type = doc.getattr("comment_type")?;
    let key = match comment_type
        .extract::<String>()
        .unwrap_or_default()
        .as_str()
    {
        "Like" => "like_logs",
        "Assigned" | "Assignment Completed" => "assignment_logs",
        "Comment" => "comments",
        "Attachment" | "Attachment Removed" => "attachment_logs",
        _ => return Ok(()),
    };
    let message = PyDict::new(py);
    message.set_item("doc", doc.call_method0("as_dict")?)?;
    message.set_item("key", key)?;
    message.set_item("action", action)?;
    publish_realtime_impl(
        py,
        Some(s(py, "docinfo_update")),
        Some(message.into_any()),
        None,
        None,
        Some(doc.getattr("reference_doctype")?),
        Some(doc.getattr("reference_name")?),
        None,
        true,
    )
}

#[pyfunction]
fn comment_after_insert(py: Python<'_>, doc: Bound<'_, PyAny>) -> PyResult<()> {
    notify_mentions(&doc, None)?;
    notify_change(py, &doc, "add")
}

#[pyfunction]
fn comment_on_update(py: Python<'_>, doc: Bound<'_, PyAny>) -> PyResult<()> {
    update_comment_in_doc(py, &doc)?;
    if !doc.call_method0("is_new")?.is_truthy()? {
        notify_change(py, &doc, "update")?;
    }
    let previous = doc.call_method0("get_doc_before_save")?;
    if previous.is_truthy()? && !py_eq(&previous.getattr("content")?, &doc.getattr("content")?)? {
        notify_mentions(&doc, Some(&previous))?;
    }
    Ok(())
}

#[pyfunction]
fn comment_on_trash(py: Python<'_>, doc: Bound<'_, PyAny>) -> PyResult<()> {
    // remove_comment_from_cache (comment.py:115-121)
    let comments = get_comments_from_parent(py, &doc)?;
    let name = doc.getattr("name")?;
    for c in PyList::new(py, comments.try_iter()?.collect::<PyResult<Vec<_>>>()?)?.iter() {
        if py_eq(&c.call_method1("get", ("name",))?, &name)? {
            comments.call_method1("remove", (c,))?;
        }
    }
    update_comments_in_parent(
        py,
        &doc.getattr("reference_doctype")?,
        &doc.getattr("reference_name")?,
        &comments,
    )?;
    notify_change(py, &doc, "delete")
}

/// `is_virtual_doctype(doctype)` (frappe:frappe/model/utils/__init__.py:140-149).
fn is_virtual_doctype(py: Python<'_>, doctype: &Bound<'_, PyAny>) -> PyResult<bool> {
    let fr = frappe(py)?;
    let flags = local(py)?.getattr("flags")?;
    if flags.getattr("in_install")?.is_truthy()? || flags.getattr("in_migrate")?.is_truthy()? {
        return Err(crate::utils::not_built(
            "is_virtual_doctype during install or migrate",
            "frappe:frappe/model/utils/__init__.py:142-147",
        ));
    }
    let meta = fr.getattr("get_meta")?.call1((doctype,))?;
    Ok(meta
        .getattr_opt("is_virtual")?
        .map(|v| v.is_truthy())
        .transpose()?
        .unwrap_or(false))
}

/// `update_comment_in_doc` (comment.py:222-239).
fn update_comment_in_doc(py: Python<'_>, doc: &Bound<'_, PyAny>) -> PyResult<()> {
    // only comments get updates, not likes, assignments etc.
    if doc.getattr("doctype")?.eq("Comment")? && !doc.getattr("comment_type")?.eq("Comment")? {
        return Ok(());
    }
    if doc.getattr("reference_doctype")?.is_truthy()?
        && doc.getattr("reference_name")?.is_truthy()?
        && doc.getattr("content")?.is_truthy()?
    {
        let comments = get_comments_from_parent(py, doc)?;
        let name = doc.getattr("name")?;
        for c in comments.try_iter()? {
            if py_eq(&c?.call_method1("get", ("name",))?, &name)? {
                return Ok(());
            }
        }
        let entry = PyDict::new(py);
        entry.set_item("name", &name)?;
        comments.call_method1("append", (entry,))?;
        update_comments_in_parent(
            py,
            &doc.getattr("reference_doctype")?,
            &doc.getattr("reference_name")?,
            &comments,
        )?;
    }
    Ok(())
}

/// `get_comments_from_parent` (comment.py:242-263).
fn get_comments_from_parent<'py>(py: Python<'py>, doc: &Bound<'py, PyAny>) -> R<'py> {
    let reference_doctype = doc.getattr("reference_doctype")?;
    let raw = if is_virtual_doctype(py, &reference_doctype)? {
        PyString::new(py, "[]").into_any()
    } else {
        match db(py)?.call_method1(
            "get_value",
            (
                &reference_doctype,
                doc.getattr("reference_name")?,
                "_comments",
            ),
        ) {
            Ok(v) if v.is_truthy()? => v,
            Ok(_) => PyString::new(py, "[]").into_any(),
            Err(e) => {
                if db(py)?
                    .call_method1("is_missing_table_or_column", (e.value(py),))?
                    .is_truthy()?
                {
                    PyString::new(py, "[]").into_any()
                } else {
                    return Err(e);
                }
            }
        }
    };
    match py.import("json")?.call_method1("loads", (raw,)) {
        Ok(v) => Ok(v),
        Err(e) if e.is_instance_of::<pyo3::exceptions::PyValueError>(py) => {
            Ok(PyList::empty(py).into_any())
        }
        Err(e) => Err(e),
    }
}

/// `update_comments_in_parent` (comment.py:266-299).
fn update_comments_in_parent(
    py: Python<'_>,
    reference_doctype: &Bound<'_, PyAny>,
    reference_name: &Bound<'_, PyAny>,
    comments: &Bound<'_, PyAny>,
) -> PyResult<()> {
    if !reference_doctype.is_truthy()?
        || !reference_name.is_truthy()?
        || db(py)?
            .call_method1("get_value", ("DocType", reference_doctype, "issingle"))?
            .is_truthy()?
        || is_virtual_doctype(py, reference_doctype)?
    {
        return Ok(());
    }
    // _comments[-100:], only the names
    let kept = PyList::empty(py);
    let all: Vec<Bound<'_, PyAny>> = comments.try_iter()?.collect::<PyResult<_>>()?;
    let start = all.len().saturating_sub(100);
    for c in &all[start..] {
        let name = c.call_method1("get", ("name",))?;
        if name.is_truthy()? {
            let d = PyDict::new(py);
            d.set_item("name", c.get_item("name")?)?;
            kept.append(d)?;
        }
    }
    let dumped = py.import("json")?.call_method1("dumps", (kept,))?;
    let set = db(py)?.call_method(
        "set_value",
        (reference_doctype, reference_name, "_comments", dumped),
        Some(&kw(
            py,
            &[(
                "update_modified",
                pyo3::types::PyBool::new(py, false).to_owned().into_any(),
            )],
        )?),
    );
    if let Err(e) = set {
        let ev = e.value(py);
        if db(py)?
            .call_method1("is_missing_column", (ev,))?
            .is_truthy()?
            && local(py)?
                .getattr_opt("request")?
                .is_some_and(|r| !r.is_none())
        {
            return Ok(());
        } else if db(py)?
            .call_method1("is_data_too_long", (ev,))?
            .is_truthy()?
        {
            return Err(PyErr::from_value(
                py.import("frappe.exceptions")?
                    .getattr("DataTooLongException")?
                    .call0()?,
            ));
        }
        return Err(e);
    }
    if local(py)?
        .getattr("flags")?
        .getattr("in_patch")?
        .is_truthy()?
    {
        return Ok(());
    }
    let route = frappe(py)?.getattr("get_cached_value")?.call1((
        reference_doctype,
        reference_name,
        "route",
    ))?;
    if route.is_truthy()? {
        website_clear_cache(py, &route)?;
    }
    Ok(())
}

/// `frappe.website.utils.clear_cache(path)` (frappe:frappe/website/utils.py:408-441) for one
/// route, as comment.py:298-299 calls it. `clear_routing_cache` (frappe:frappe/website/
/// router.py:313-323) clears four per-process `site_cache` tables that RFrappe does not have
/// (none of those functions is built), then the shared `home_page` key; then the route's
/// `website_redirects` field and page key, the fixed keys, and the `website_clear_cache` hooks.
/// Shared keys: decision 0005, batch 5b amendment.
fn website_clear_cache(py: Python<'_>, path: &Bound<'_, PyAny>) -> PyResult<()> {
    let path_s = path.str()?.to_string();
    crate::cache::delete_value(py, "home_page")?;
    crate::cache::hdel_names(py, &["website_redirects".to_string()], &path_s)?;
    crate::cache::delete_value(py, &format!("website_page::{path_s}"))?;
    let keys: Vec<String> = [
        "website_generator_routes",
        "website_pages",
        "website_full_index",
        "languages_with_name",
        "languages",
        "website_404",
    ]
    .iter()
    .map(|k| k.to_string())
    .collect();
    crate::cache::delete_values(py, &keys)?;
    let f = frappe(py)?;
    for method in f
        .call_method1("get_hooks", ("website_clear_cache",))?
        .try_iter()?
    {
        f.call_method1("get_attr", (method?,))?.call1((path,))?;
    }
    Ok(())
}

// ---- publish_realtime ---------------------------------------------------------------------

/// `publish_realtime(...)` (frappe:frappe/realtime/__init__.py:30-90).
#[pyfunction]
#[pyo3(signature = (event=None, message=None, room=None, user=None, doctype=None, docname=None,
    task_id=None, after_commit=false))]
#[allow(clippy::too_many_arguments)]
fn publish_realtime<'py>(
    py: Python<'py>,
    event: Option<Bound<'py, PyAny>>,
    message: Option<Bound<'py, PyAny>>,
    room: Option<Bound<'py, PyAny>>,
    user: Option<Bound<'py, PyAny>>,
    doctype: Option<Bound<'py, PyAny>>,
    docname: Option<Bound<'py, PyAny>>,
    task_id: Option<Bound<'py, PyAny>>,
    after_commit: bool,
) -> PyResult<()> {
    publish_realtime_impl(
        py,
        event,
        message,
        room,
        user,
        doctype,
        docname,
        task_id,
        after_commit,
    )
}

fn some<'py>(v: Option<Bound<'py, PyAny>>) -> Option<Bound<'py, PyAny>> {
    v.filter(|v| !v.is_none())
}

fn truthy(v: &Option<Bound<'_, PyAny>>) -> PyResult<bool> {
    match v {
        Some(v) => v.is_truthy(),
        None => Ok(false),
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn publish_realtime_impl<'py>(
    py: Python<'py>,
    event: Option<Bound<'py, PyAny>>,
    message: Option<Bound<'py, PyAny>>,
    room: Option<Bound<'py, PyAny>>,
    mut user: Option<Bound<'py, PyAny>>,
    mut doctype: Option<Bound<'py, PyAny>>,
    docname: Option<Bound<'py, PyAny>>,
    mut task_id: Option<Bound<'py, PyAny>>,
    mut after_commit: bool,
) -> PyResult<()> {
    let loc = local(py)?;
    let message = some(message).unwrap_or_else(|| PyDict::new(py).into_any());
    if !truthy(&task_id)? {
        if let Some(t) = loc.getattr_opt("task_id")? {
            task_id = Some(t);
        }
    }
    let mut room = some(room);
    let cstr = |v: &Bound<'py, PyAny>| {
        crate::utils::cstr_obj(py, v).and_then(|c| Ok(c.str()?.to_string()))
    };
    let event: Bound<'py, PyAny> = match some(event) {
        None => s(
            py,
            if truthy(&task_id)? {
                "task_progress"
            } else {
                "global"
            },
        ),
        Some(e) => {
            if e.eq("msgprint")? && !truthy(&user)? {
                user = Some(loc.getattr("session")?.getattr("user")?);
            } else if e.eq("list_update")? {
                if !truthy(&doctype)? {
                    doctype = Some(message.call_method1("get", ("doctype",))?);
                }
                room = Some(s(
                    py,
                    &format!("doctype:{}", doctype.as_ref().expect("set").str()?),
                ));
            } else if e.eq("docinfo_update")? {
                let dt = doctype.clone().unwrap_or_else(|| py.None().into_bound(py));
                let dn = docname.clone().unwrap_or_else(|| py.None().into_bound(py));
                room = Some(s(py, &format!("doc:{}/{}", dt.str()?, cstr(&dn)?)));
            }
            e
        }
    };
    if !truthy(&room)? {
        if let Some(t) = task_id.as_ref().filter(|t| t.is_truthy().unwrap_or(false)) {
            after_commit = false;
            if !message.contains("task_id")? {
                message.set_item("task_id", t)?;
            }
            room = Some(s(py, &format!("task_progress:{}", t.str()?)));
        } else if let Some(u) = user.as_ref().filter(|u| u.is_truthy().unwrap_or(false)) {
            room = Some(s(py, &format!("user:{}", u.str()?)));
        } else if truthy(&doctype)? && truthy(&docname)? {
            room = Some(s(
                py,
                &format!(
                    "doc:{}/{}",
                    doctype.as_ref().expect("set").str()?,
                    cstr(docname.as_ref().expect("set"))?
                ),
            ));
        } else {
            room = Some(s(py, "all"));
        }
    }
    let room = room.expect("set above");
    if after_commit {
        if !loc.hasattr("_realtime_log")? {
            loc.setattr("_realtime_log", PyList::empty(py))?;
            let db = db(py)?;
            db.getattr("after_commit")?
                .call_method1("add", (wrap_pyfunction!(flush_realtime_log, py)?,))?;
            db.getattr("after_rollback")?
                .call_method1("add", (wrap_pyfunction!(clear_realtime_log, py)?,))?;
        }
        let params = PyList::new(py, [event, message, room])?;
        let log = loc.getattr("_realtime_log")?;
        if !log.contains(&params)? {
            log.call_method1("append", (params,))?;
        }
        Ok(())
    } else {
        emit_via_redis(py, &event, &message, &room)
    }
}

/// `emit_via_redis` (realtime/__init__.py:107-124), on the bench's `redis_queue`.
fn emit_via_redis(
    py: Python<'_>,
    event: &Bound<'_, PyAny>,
    message: &Bound<'_, PyAny>,
    room: &Bound<'_, PyAny>,
) -> PyResult<()> {
    let payload = PyDict::new(py);
    payload.set_item("event", event)?;
    payload.set_item("message", message)?;
    payload.set_item("room", room)?;
    payload.set_item("namespace", local(py)?.getattr("site")?)?;
    let text = frappe(py)?.getattr("as_json")?.call1((payload,))?;
    let connection_error = py.import("redis.exceptions")?.getattr("ConnectionError")?;
    let sent =
        crate::jobs::redis_conn(py).and_then(|r| r.call_method1("publish", ("events", text)));
    match sent {
        Ok(_) => Ok(()),
        Err(e) if e.is_instance(py, &connection_error) => Ok(()),
        Err(e) => Err(e),
    }
}

/// `flush_realtime_log` (realtime/__init__.py:93-99).
#[pyfunction]
fn flush_realtime_log(py: Python<'_>) -> PyResult<()> {
    let loc = local(py)?;
    let Some(log) = loc.getattr_opt("_realtime_log")? else {
        return Ok(());
    };
    for args in log.try_iter()? {
        let args = args?;
        emit_via_redis(
            py,
            &args.get_item(0)?,
            &args.get_item(1)?,
            &args.get_item(2)?,
        )?;
    }
    clear_realtime_log(py)
}

/// `clear_realtime_log` (realtime/__init__.py:102-104).
#[pyfunction]
fn clear_realtime_log(py: Python<'_>) -> PyResult<()> {
    let loc = local(py)?;
    if loc.hasattr("_realtime_log")? {
        loc.delattr("_realtime_log")?;
    }
    Ok(())
}

pub(crate) fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add("doc_add_comment", wrap_pyfunction!(add_comment, module)?)?;
    module.add(
        "comment_validate",
        wrap_pyfunction!(comment_validate, module)?,
    )?;
    module.add(
        "comment_after_insert",
        wrap_pyfunction!(comment_after_insert, module)?,
    )?;
    module.add(
        "comment_on_update",
        wrap_pyfunction!(comment_on_update, module)?,
    )?;
    module.add(
        "comment_on_trash",
        wrap_pyfunction!(comment_on_trash, module)?,
    )?;
    module.add(
        "realtime_publish",
        wrap_pyfunction!(publish_realtime, module)?,
    )?;
    module.add(
        "realtime_flush",
        wrap_pyfunction!(flush_realtime_log, module)?,
    )?;
    module.add(
        "realtime_clear",
        wrap_pyfunction!(clear_realtime_log, module)?,
    )?;
    Ok(())
}
