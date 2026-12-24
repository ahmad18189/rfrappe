//! BOT-03 batch 5b: comments, likes, tags and mentions. `frappe.desk.form.utils.add_comment` and
//! `update_comment` (frappe:frappe/desk/form/utils.py:27-68), `frappe.desk.like`
//! (frappe:frappe/desk/like.py), the Tag and Tag Link modules (frappe:frappe/desk/doctype/tag/
//! tag.py, frappe:frappe/desk/doctype/tag_link/tag_link.py), `extract_images_from_html`
//! (frappe:frappe/core/doctype/file/utils.py:255-316), `notify_mentions` and `extract_mentions`
//! (frappe:frappe/desk/notifications.py:460-523), `add_column` (frappe:frappe/database/schema.py:
//! 476-498) and the user display helpers (frappe:frappe/utils/__init__.py:82-105).
//!
//! BeautifulSoup and `re.sub` are called where stock calls them. A data-URI image that would
//! become a File fails visibly (the File controller is not built).

use crate::desk_assign::{b, db, is_exc, mattr, none, o, session_user, tr};
use crate::qb::RunQuery;
use crate::utils::{frappe, kw, not_built, s, R};
use pyo3::exceptions::PyException;
use pyo3::prelude::*;
use pyo3::types::{PyCFunction, PyDict, PyList, PySet, PyString, PyTuple};

const FORM_UTILS: &str = "frappe.desk.form.utils";
const LIKE: &str = "frappe.desk.like";
const TAG: &str = "frappe.desk.doctype.tag.tag";
const TAG_LINK: &str = "frappe.desk.doctype.tag_link.tag_link";

// ---- frappe.desk.form.utils ------------------------------------------------------------------------

/// `add_comment(reference_doctype, reference_name, content, comment_email, comment_by)`
/// (utils.py:27-50): `comment_email` and `comment_by` are ignored, as in stock.
#[pyfunction]
fn form_add_comment<'py>(
    py: Python<'py>,
    reference_doctype: Bound<'py, PyAny>,
    reference_name: Bound<'py, PyAny>,
    content: Bound<'py, PyAny>,
    _comment_email: Bound<'py, PyAny>,
    _comment_by: Bound<'py, PyAny>,
) -> R<'py> {
    let f = frappe(py)?;
    let reference_doc = f.getattr("get_lazy_doc")?.call(
        (&reference_doctype, &reference_name),
        Some(&kw(py, &[("check_permission", b(py, true))])?),
    )?;
    let comment = f.getattr("new_doc")?.call1(("Comment",))?;
    let values = PyDict::new(py);
    values.set_item("comment_type", "Comment")?;
    values.set_item("reference_doctype", &reference_doctype)?;
    values.set_item("reference_name", &reference_name)?;
    values.set_item("comment_email", session_user(py)?)?;
    values.set_item(
        "comment_by",
        py.import("frappe.utils")?
            .getattr("get_fullname")?
            .call0()?,
    )?;
    values.set_item(
        "content",
        mattr(py, FORM_UTILS, "extract_images_from_html")?.call(
            (&reference_doc, &content),
            Some(&kw(py, &[("is_private", b(py, true))])?),
        )?,
    )?;
    comment.call_method1("update", (values,))?;
    comment.call_method(
        "insert",
        (),
        Some(&kw(py, &[("ignore_permissions", b(py, true))])?),
    )?;
    if f.getattr("get_cached_value")?
        .call1(("User", session_user(py)?, "follow_commented_documents"))?
        .is_truthy()?
    {
        mattr(py, FORM_UTILS, "_follow_document")?.call1((
            comment.getattr("reference_doctype")?,
            comment.getattr("reference_name")?,
            session_user(py)?,
        ))?;
    }
    Ok(comment)
}

/// `update_comment(name, content)` (utils.py:53-68).
#[pyfunction]
fn form_update_comment<'py>(
    py: Python<'py>,
    name: Bound<'py, PyAny>,
    content: Bound<'py, PyAny>,
) -> R<'py> {
    let f = frappe(py)?;
    let doc = f.getattr("get_doc")?.call1(("Comment", name))?;
    let user = session_user(py)?;
    if !PyList::new(py, [s(py, "Administrator"), doc.getattr("owner")?])?.contains(&user)? {
        return Err(crate::desk_assign::throw(
            py,
            &tr(py, "Comment can only be edited by the owner")?,
            Some("PermissionError"),
            None,
        ));
    }
    let (rt, rn) = (
        doc.getattr("reference_doctype")?,
        doc.getattr("reference_name")?,
    );
    if rt.is_truthy()? && rn.is_truthy()? {
        let reference_doc = f.getattr("get_lazy_doc")?.call(
            (rt, rn),
            Some(&kw(py, &[("check_permission", b(py, true))])?),
        )?;
        doc.setattr(
            "content",
            mattr(py, FORM_UTILS, "extract_images_from_html")?.call(
                (reference_doc, content),
                Some(&kw(py, &[("is_private", b(py, true))])?),
            )?,
        )?;
    } else {
        doc.setattr("content", content)?;
    }
    doc.call_method(
        "save",
        (),
        Some(&kw(py, &[("ignore_permissions", b(py, true))])?),
    )?;
    Ok(none(py))
}

// ---- extract_images_from_html (file/utils.py:255-316) ----------------------------------------------

/// `headers, content = data.split(",")`: the unpacking error Python raises for any other count.
fn unpack2<'py>(
    py: Python<'py>,
    parts: &Bound<'py, PyAny>,
) -> PyResult<(Bound<'py, PyAny>, Bound<'py, PyAny>)> {
    let n = parts.len()?;
    if n != 2 {
        let msg = if n > 2 {
            format!("too many values to unpack (expected 2, got {n})")
        } else {
            format!("not enough values to unpack (expected 2, got {n})")
        };
        return Err(pyo3::exceptions::PyValueError::new_err(msg));
    }
    let _ = py;
    Ok((parts.get_item(0)?, parts.get_item(1)?))
}

/// `_save_file(match)` (:258-307), up to the File it would save.
fn save_file<'py>(py: Python<'py>, m: &Bound<'py, PyAny>) -> R<'py> {
    let data = m
        .call_method1("group", (1,))?
        .call_method1("split", ("data:",))?
        .get_item(1)?;
    let (headers, content) = unpack2(py, &data.call_method1("split", (",",))?)?;
    let _mtype = headers.call_method1("split", (";", 1))?.get_item(0)?;
    let mut content = content;
    if content.is_instance_of::<PyString>() {
        content = content.call_method1("encode", ("utf-8",))?;
    }
    let comma = pyo3::types::PyBytes::new(py, b",");
    if content.contains(&comma)? {
        content = content.call_method1("split", (&comma,))?.get_item(1)?;
    }
    if !content.is_truthy()? {
        // if there is no content, return the original tag
        return m.call_method1("group", (0,));
    }
    // safe_b64decode (frappe:frappe/utils/file_manager.py:22-33)
    let padded = content.add(pyo3::types::PyBytes::new(py, b"==="))?;
    match py.import("base64")?.call_method1("b64decode", (padded,)) {
        Ok(_) => {}
        Err(e) if e.is_instance(py, &py.import("binascii")?.getattr("Error")?) => {
            frappe(py)?.getattr("flags")?.setattr("has_dataurl", true)?;
            let alt = tr(py, "Image: Corrupted Data Stream")?;
            return Ok(s(
                py,
                &format!("<img src=\"#broken-image\" alt=\"{}\"", alt.str()?),
            ));
        }
        Err(e) => return Err(e),
    }
    Err(not_built(
        "a File made from a data-URI image (the File controller)",
        "frappe:frappe/core/doctype/file/utils.py:278-307",
    ))
}

/// `extract_images_from_html(doc, content, is_private=False)` (utils.py:255-312).
#[pyfunction]
#[pyo3(signature = (_doc, content, _is_private=false))]
fn file_extract_images_from_html<'py>(
    py: Python<'py>,
    _doc: Bound<'py, PyAny>,
    content: Bound<'py, PyAny>,
    _is_private: bool,
) -> R<'py> {
    frappe(py)?
        .getattr("flags")?
        .setattr("has_dataurl", false)?;
    if content.is_truthy()? && content.is_instance_of::<PyString>() {
        let replace = PyCFunction::new_closure(
            py,
            None,
            None,
            |args: &Bound<'_, PyTuple>, _kw: Option<&Bound<'_, PyDict>>| -> PyResult<Py<PyAny>> {
                let py = args.py();
                Ok(save_file(py, &args.get_item(0)?)?.unbind())
            },
        )?;
        return py.import("re")?.call_method1(
            "sub",
            (
                r#"<img[^>]*src\s*=\s*["'](?=data:)(.*?)["']"#,
                replace,
                content,
            ),
        );
    }
    Ok(content)
}

// ---- frappe.desk.like --------------------------------------------------------------------------------

/// `toggle_like(doctype, name, add=False)` (like.py:15-27).
#[pyfunction]
fn like_toggle_like<'py>(
    py: Python<'py>,
    doctype: Bound<'py, PyAny>,
    name: Bound<'py, PyAny>,
    add: Bound<'py, PyAny>,
) -> PyResult<()> {
    mattr(py, LIKE, "_toggle_like")?.call1((doctype, name, add))?;
    Ok(())
}

/// `_toggle_like(doctype, name, add, user=None)` (like.py:30-67).
#[pyfunction]
#[pyo3(signature = (doctype, name, add, user=None))]
fn like_private_toggle_like<'py>(
    py: Python<'py>,
    doctype: Bound<'py, PyAny>,
    name: Bound<'py, PyAny>,
    add: Bound<'py, PyAny>,
    user: Option<Bound<'py, PyAny>>,
) -> PyResult<()> {
    let f = frappe(py)?;
    let user = match user {
        Some(u) if u.is_truthy()? => u,
        _ => session_user(py)?,
    };
    f.getattr("has_permission")?.call(
        (&doctype, "read"),
        Some(&kw(py, &[("doc", name.clone()), ("throw", b(py, true))])?),
    )?;
    let attempt = || -> PyResult<()> {
        let liked_by = db(py)?.call_method1("get_value", (&doctype, &name, "_liked_by"))?;
        let liked_by = if liked_by.is_truthy()? {
            py.import("json")?.call_method1("loads", (liked_by,))?
        } else {
            PyList::empty(py).into_any()
        };
        if add.eq("Yes")? {
            if !liked_by.contains(&user)? {
                liked_by.call_method1("append", (&user,))?;
                mattr(py, LIKE, "add_comment")?.call1((&doctype, &name))?;
                if f.getattr("get_cached_value")?
                    .call1(("User", &user, "follow_liked_documents"))?
                    .is_truthy()?
                {
                    mattr(py, LIKE, "_follow_document")?.call1((&doctype, &name, &user))?;
                }
            }
        } else if liked_by.contains(&user)? {
            liked_by.call_method1("remove", (&user,))?;
            mattr(py, LIKE, "remove_like")?.call1((&doctype, &name))?;
        }
        let dumped = py.import("json")?.call_method1("dumps", (&liked_by,))?;
        let no_modified = kw(py, &[("update_modified", b(py, false))])?;
        if f.getattr("get_meta")?
            .call1((&doctype,))?
            .getattr("issingle")?
            .is_truthy()?
        {
            db(py)?.call_method(
                "set_single_value",
                (&doctype, "_liked_by", dumped),
                Some(&no_modified),
            )?;
        } else {
            db(py)?.call_method(
                "set_value",
                (&doctype, &name, "_liked_by", dumped),
                Some(&no_modified),
            )?;
        }
        Ok(())
    };
    match attempt() {
        Ok(()) => Ok(()),
        Err(e) if e.is_instance(py, &db(py)?.getattr("ProgrammingError")?) => {
            if db(py)?
                .call_method1("is_missing_column", (e.value(py),))?
                .is_truthy()?
            {
                mattr(py, LIKE, "add_column")?.call1((&doctype, "_liked_by", "Text"))?;
                mattr(py, LIKE, "_toggle_like")?.call1((&doctype, &name, &add, &user))?;
                Ok(())
            } else {
                Err(e)
            }
        }
        Err(e) => Err(e),
    }
}

/// `remove_like(doctype, name)` (like.py:70-89).
#[pyfunction]
fn like_remove_like<'py>(
    py: Python<'py>,
    doctype: Bound<'py, PyAny>,
    name: Bound<'py, PyAny>,
) -> PyResult<()> {
    let f = frappe(py)?;
    let filters = PyDict::new(py);
    filters.set_item("comment_type", "Like")?;
    filters.set_item("reference_doctype", &doctype)?;
    filters.set_item("reference_name", &name)?;
    filters.set_item("owner", session_user(py)?)?;
    let rows = f.getattr("get_all")?.call(
        ("Comment",),
        Some(&kw(py, &[("filters", filters.into_any())])?),
    )?;
    let names = PyList::empty(py);
    for c in rows.try_iter()? {
        names.append(c?.getattr("name")?)?;
    }
    f.getattr("delete_doc")?.call(
        ("Comment", names),
        Some(&kw(
            py,
            &[("ignore_permissions", b(py, true)), ("force", b(py, true))],
        )?),
    )?;
    Ok(())
}

/// `add_comment(doctype, name)` (like.py:92-94).
#[pyfunction]
fn like_add_comment<'py>(
    py: Python<'py>,
    doctype: Bound<'py, PyAny>,
    name: Bound<'py, PyAny>,
) -> PyResult<()> {
    frappe(py)?
        .getattr("get_lazy_doc")?
        .call1((doctype, name))?
        .call_method1("add_comment", ("Like", tr(py, "Liked")?))?;
    Ok(())
}

// ---- Tag (tag.py) ------------------------------------------------------------------------------------

fn doctags<'py>(py: Python<'py>, dt: &Bound<'py, PyAny>) -> R<'py> {
    mattr(py, TAG, "DocTags")?.call1((dt,))
}

/// `check_user_tags(dt)` (tag.py:25-32).
#[pyfunction]
fn tag_check_user_tags(py: Python<'_>, dt: Bound<'_, PyAny>) -> PyResult<()> {
    let attempt = || -> PyResult<()> {
        let doctype = py
            .import("frappe.query_builder")?
            .getattr("DocType")?
            .call1((&dt,))?;
        frappe(py)?
            .getattr("qb")?
            .call_method1("from_", (&doctype,))?
            .call_method1("select", (doctype.getattr("_user_tags")?,))?
            .call_method1("limit", (1,))?
            .run_query()?;
        Ok(())
    };
    match attempt() {
        Ok(()) => Ok(()),
        Err(e) if crate::may_swallow(py, &e) => {
            if db(py)?
                .call_method1("is_missing_column", (e.value(py),))?
                .is_truthy()?
            {
                doctags(py, &dt)?.call_method0("setup")?;
            }
            Ok(())
        }
        Err(e) => Err(e),
    }
}

/// `add_tag(tag, dt, dn, color=None)` (tag.py:35-40).
#[pyfunction]
#[pyo3(signature = (tag, dt, dn, _color=None))]
fn tag_add_tag<'py>(
    py: Python<'py>,
    tag: Bound<'py, PyAny>,
    dt: Bound<'py, PyAny>,
    dn: Bound<'py, PyAny>,
    _color: Option<Bound<'py, PyAny>>,
) -> R<'py> {
    doctags(py, &dt)?.call_method1("add", (dn, &tag))?;
    Ok(tag)
}

/// `add_tags(tags, dt, docs, color=None)` (tag.py:43-50).
#[pyfunction]
#[pyo3(signature = (tags, dt, docs, _color=None))]
fn tag_add_tags<'py>(
    py: Python<'py>,
    tags: Bound<'py, PyAny>,
    dt: Bound<'py, PyAny>,
    docs: Bound<'py, PyAny>,
    _color: Option<Bound<'py, PyAny>>,
) -> PyResult<()> {
    let f = frappe(py)?;
    let tags = f.getattr("parse_json")?.call1((tags,))?;
    let docs = f.getattr("parse_json")?.call1((docs,))?;
    for doc in docs.try_iter()? {
        let doc = doc?;
        for tag in tags.try_iter()? {
            doctags(py, &dt)?.call_method1("add", (&doc, tag?))?;
        }
    }
    Ok(())
}

/// `remove_tag(tag, dt, dn)` (tag.py:53-56).
#[pyfunction]
fn tag_remove_tag<'py>(
    py: Python<'py>,
    tag: Bound<'py, PyAny>,
    dt: Bound<'py, PyAny>,
    dn: Bound<'py, PyAny>,
) -> PyResult<()> {
    doctags(py, &dt)?.call_method1("remove", (dn, tag))?;
    Ok(())
}

/// `get_tagged_docs(doctype, tag)` (tag.py:59-63): no row permission, as in stock.
#[pyfunction]
fn tag_get_tagged_docs<'py>(
    py: Python<'py>,
    doctype: Bound<'py, PyAny>,
    tag: Bound<'py, PyAny>,
) -> R<'py> {
    let f = frappe(py)?;
    f.getattr("has_permission")?
        .call((&doctype,), Some(&kw(py, &[("throw", b(py, true))])?))?;
    let dt = py
        .import("frappe.query_builder")?
        .getattr("DocType")?
        .call1((doctype,))?;
    f.getattr("qb")?
        .call_method1("from_", (&dt,))?
        .call_method1(
            "where",
            (dt.getattr("_user_tags")?.call_method1("like", (tag,))?,),
        )?
        .call_method1("select", (dt.getattr("name")?,))?
        .run_query()
}

/// The methods of `DocTags` (tag.py:74-133), called on the Python instance so a subclass's
/// override of another method is used.
#[pyfunction]
#[pyo3(signature = (this, method, *args))]
fn tag_doctags<'py>(
    py: Python<'py>,
    this: Bound<'py, PyAny>,
    method: &str,
    args: Bound<'py, PyTuple>,
) -> R<'py> {
    let f = frappe(py)?;
    let dt = this.getattr("dt")?;
    let arg = |i: usize| args.get_item(i);
    match method {
        "get_tag_fields" => db(py)?.call_method1("get_value", ("DocType", &dt, "tag_fields")),
        "get_tags" => {
            let v = db(py)?.call_method(
                "get_value",
                (&dt, arg(0)?, "_user_tags"),
                Some(&kw(py, &[("ignore", o(py, 1)?)])?),
            )?;
            let v = if v.is_truthy()? { v } else { s(py, "") };
            v.call_method0("strip")
        }
        "add" => {
            let (dn, tag) = (arg(0)?, arg(1)?);
            let tl = this
                .call_method1("get_tags", (&dn,))?
                .call_method1("split", (",",))?;
            if !tl.contains(&tag)? {
                tl.call_method1("append", (&tag,))?;
                if !db(py)?.call_method1("exists", ("Tag", &tag))?.is_truthy()? {
                    let d = PyDict::new(py);
                    d.set_item("doctype", "Tag")?;
                    d.set_item("name", &tag)?;
                    f.getattr("get_doc")?.call1((d,))?.call_method(
                        "insert",
                        (),
                        Some(&kw(py, &[("ignore_permissions", b(py, true))])?),
                    )?;
                }
                this.call_method1("update", (&dn, tl))?;
            }
            Ok(none(py))
        }
        "remove" => {
            let (dn, tag) = (arg(0)?, arg(1)?);
            let lower = tag.call_method0("lower")?;
            let kept = PyList::empty(py);
            for x in this
                .call_method1("get_tags", (&dn,))?
                .call_method1("split", (",",))?
                .try_iter()?
            {
                let x = x?;
                if x.call_method0("lower")?.ne(&lower)? {
                    kept.append(x)?;
                }
            }
            // stock passes a `filter` object, which is always true; a list of the same items gives
            // the same tags (an empty one included: "").
            this.call_method1("update", (&dn, kept))?;
            Ok(none(py))
        }
        "remove_all" => {
            this.call_method1("update", (arg(0)?, PyList::empty(py)))?;
            Ok(none(py))
        }
        "update" => {
            let (dn, tl) = (arg(0)?, arg(1)?);
            let (tl, tags) = if !tl.is_truthy()? || tl.len().ok() == Some(0) {
                (tl, s(py, ""))
            } else {
                let filtered = PyList::empty(py);
                for x in tl.try_iter()? {
                    let x = x?;
                    if x.is_truthy()? {
                        filtered.append(x)?;
                    }
                }
                let tl = py
                    .import("frappe.utils")?
                    .getattr("unique")?
                    .call1((filtered,))?;
                let tags = s(py, ",").call_method1("join", (&tl,))?;
                (tl, tags)
            };
            let attempt = || -> PyResult<()> {
                db(py)?.call_method(
                    "set_value",
                    (&dt, &dn, "_user_tags", &tags),
                    Some(&kw(py, &[("update_modified", b(py, false))])?),
                )?;
                let doc = f.getattr("get_lazy_doc")?.call1((&dt, &dn))?;
                mattr(py, TAG, "update_tags")?.call1((doc, &tags))?;
                Ok(())
            };
            match attempt() {
                Ok(()) => Ok(none(py)),
                Err(e) if e.is_instance_of::<PyException>(py) => {
                    if db(py)?
                        .call_method1("is_missing_column", (e.value(py),))?
                        .is_truthy()?
                    {
                        if !tags.is_truthy()? {
                            return Ok(none(py));
                        }
                        this.call_method0("setup")?;
                        this.call_method1("update", (&dn, &tl))?;
                        Ok(none(py))
                    } else {
                        Err(e)
                    }
                }
                Err(e) => Err(e),
            }
        }
        "setup" => {
            mattr(py, "frappe.database.schema", "add_column")?.call1((
                &dt,
                "_user_tags",
                "Data",
            ))?;
            Ok(none(py))
        }
        _ => Err(pyo3::exceptions::PyAttributeError::new_err(
            method.to_string(),
        )),
    }
}

/// `delete_tags_for_document(doc)` (tag.py:136-144).
#[pyfunction]
fn tag_delete_tags_for_document(py: Python<'_>, doc: Bound<'_, PyAny>) -> PyResult<()> {
    if !db(py)?
        .call_method1("table_exists", ("Tag Link",))?
        .is_truthy()?
    {
        return Ok(());
    }
    let filters = PyDict::new(py);
    filters.set_item("document_type", doc.getattr("doctype")?)?;
    filters.set_item("document_name", doc.getattr("name")?)?;
    db(py)?.call_method1("delete", ("Tag Link", filters))?;
    Ok(())
}

/// `update_tags(doc, tags)` (tag.py:147-175): Tag Links added and deleted in Python's set order,
/// as stock.
#[pyfunction]
fn tag_update_tags(py: Python<'_>, doc: Bound<'_, PyAny>, tags: Bound<'_, PyAny>) -> PyResult<()> {
    let f = frappe(py)?;
    doc.call_method1("check_permission", ("write",))?;
    let new_tags = PySet::empty(py)?;
    for tag in tags.call_method1("split", (",",))?.try_iter()? {
        let tag = tag?;
        if tag.is_truthy()? {
            new_tags.add(tag.call_method0("strip")?)?;
        }
    }
    let filters = PyDict::new(py);
    filters.set_item("document_type", doc.getattr("doctype")?)?;
    filters.set_item("document_name", doc.getattr("name")?)?;
    let rows = f.getattr("get_list")?.call(
        ("Tag Link",),
        Some(&kw(
            py,
            &[
                ("filters", filters.into_any()),
                ("fields", PyList::new(py, ["tag"])?.into_any()),
            ],
        )?),
    )?;
    let existing = PyList::empty(py);
    for row in rows.try_iter()? {
        existing.append(row?.getattr("tag")?)?;
    }
    let builtins = py.import("builtins")?;
    let set = builtins.getattr("set")?;
    let added = set
        .call1((&new_tags,))?
        .call_method1("__sub__", (set.call1((&existing,))?,))?;
    for tag in added.try_iter()? {
        let title = doc.call_method0("get_title")?;
        let d = PyDict::new(py);
        d.set_item("doctype", "Tag Link")?;
        d.set_item("document_type", doc.getattr("doctype")?)?;
        d.set_item("document_name", doc.getattr("name")?)?;
        d.set_item("title", if title.is_truthy()? { title } else { s(py, "") })?;
        d.set_item("tag", tag?)?;
        f.getattr("get_doc")?.call1((d,))?.call_method(
            "insert",
            (),
            Some(&kw(py, &[("ignore_permissions", b(py, true))])?),
        )?;
    }
    let deleted = builtins.getattr("list")?.call1((set
        .call1((&existing,))?
        .call_method1("__sub__", (set.call1((&new_tags,))?,))?,))?;
    for tag in deleted.try_iter()? {
        let filters = PyDict::new(py);
        filters.set_item("document_type", doc.getattr("doctype")?)?;
        filters.set_item("document_name", doc.getattr("name")?)?;
        filters.set_item("tag", tag?)?;
        db(py)?.call_method1("delete", ("Tag Link", filters))?;
    }
    Ok(())
}

// ---- Tag Link (tag_link.py) --------------------------------------------------------------------------

/// `has_tags(doctype)` (tag_link.py:48-54): stock's shared `doctype_has_tags::{doctype}` client-cache
/// key (decision 0005, batch 5b amendment). Stock's ClientCache keeps the value it set in its
/// process tier, None included, so a read later in the same request returns it without Redis
/// (frappe:frappe/utils/redis_wrapper.py:567-620); RFrappe keeps it for the request in
/// `frappe.local.cache` under the same key, which `client_cache.delete_value` drops.
#[pyfunction]
fn tag_link_has_tags<'py>(py: Python<'py>, doctype: Bound<'py, PyAny>) -> R<'py> {
    let key = format!("doctype_has_tags::{}", doctype.str()?);
    let local = crate::utils::local(py)?.getattr("cache")?;
    let name = pyo3::types::PyBytes::new(py, &crate::cache::make_key(py, &key)?);
    if local.contains(&name)? {
        return local.get_item(&name);
    }
    if let Some(v) = crate::cache::get_shared(py, &key)? {
        if !v.is_none() {
            local.set_item(&name, &v)?;
            return Ok(v);
        }
    }
    let filters = PyDict::new(py);
    filters.set_item("document_type", &doctype)?;
    let v = db(py)?.call_method1("exists", ("Tag Link", filters))?;
    crate::cache::set_shared(py, &key, &v)?;
    local.set_item(&name, &v)?;
    Ok(v)
}

/// The rest of `TagLink.clear_cache` (tag_link.py:25-28), after `super().clear_cache()`.
#[pyfunction]
fn tag_link_clear_cache(py: Python<'_>, doc: Bound<'_, PyAny>) -> PyResult<()> {
    let document_type = doc.getattr("document_type")?;
    if mattr(py, TAG_LINK, "has_tags")?
        .call1((&document_type,))?
        .is_truthy()?
    {
        frappe(py)?.getattr("client_cache")?.call_method1(
            "delete_value",
            (format!("doctype_has_tags::{}", document_type.str()?),),
        )?;
    }
    Ok(())
}

// ---- mentions (notifications.py:460-523) -------------------------------------------------------------

/// `extract_mentions(txt)` (notifications.py:507-523), with BeautifulSoup's html.parser as stock.
#[pyfunction]
fn notifications_extract_mentions<'py>(py: Python<'py>, txt: Bound<'py, PyAny>) -> R<'py> {
    let f = frappe(py)?;
    let soup = py
        .import("bs4")?
        .getattr("BeautifulSoup")?
        .call1((txt, "html.parser"))?;
    let emails = PyList::empty(py);
    let mentions = soup.call_method(
        "find_all",
        (),
        Some(&kw(py, &[("class_", s(py, "mention"))])?),
    )?;
    for mention in mentions.try_iter()? {
        let mention = mention?;
        if mention
            .call_method1("get", ("data-is-group",))?
            .eq("true")?
        {
            match f
                .getattr("get_cached_doc")?
                .call1(("User Group", mention.get_item("data-id")?))
            {
                Ok(group) => {
                    for d in group.getattr("user_group_members")?.try_iter()? {
                        emails.append(d?.getattr("user")?)?;
                    }
                }
                Err(e) if is_exc(py, &e, "DoesNotExistError")? => {}
                Err(e) => return Err(e),
            }
            continue;
        }
        emails.append(mention.get_item("data-id")?)?;
    }
    Ok(emails.into_any())
}

/// `notify_mentions(ref_doctype, ref_name, content, source_doctype, source_name,
/// previous_content)` (notifications.py:460-505).
#[pyfunction]
#[pyo3(signature = (ref_doctype, ref_name, content, source_doctype=None, source_name=None, previous_content=None))]
fn notifications_notify_mentions<'py>(
    py: Python<'py>,
    ref_doctype: Bound<'py, PyAny>,
    ref_name: Bound<'py, PyAny>,
    content: Bound<'py, PyAny>,
    source_doctype: Option<Bound<'py, PyAny>>,
    source_name: Option<Bound<'py, PyAny>>,
    previous_content: Option<Bound<'py, PyAny>>,
) -> PyResult<()> {
    const N: &str = "frappe.desk.notifications";
    if !(ref_doctype.is_truthy()? && ref_name.is_truthy()? && content.is_truthy()?) {
        return Ok(());
    }
    let extract = mattr(py, N, "extract_mentions")?;
    let mut mentions = extract.call1((&content,))?;
    if let Some(previous) = previous_content.filter(|p| p.is_truthy().unwrap_or(false)) {
        let previous = extract.call1((previous,))?;
        let kept = PyList::empty(py);
        for m in mentions.try_iter()? {
            let m = m?;
            if !previous.contains(&m)? {
                kept.append(m)?;
            }
        }
        mentions = kept.into_any();
    }
    if !mentions.is_truthy()? {
        return Ok(());
    }
    let sender_fullname = mattr(py, N, "get_fullname")?.call1((session_user(py)?,))?;
    let title = mattr(py, N, "get_title")?.call1((&ref_doctype, &ref_name))?;
    let recipients = PyList::empty(py);
    for name in mentions.try_iter()? {
        let filters = PyDict::new(py);
        filters.set_item("enabled", 1)?;
        filters.set_item("name", name?)?;
        filters.set_item("user_type", "System User")?;
        filters.set_item("allowed_in_mentions", 1)?;
        recipients.append(db(py)?.call_method1("get_value", ("User", filters, "email"))?)?;
    }
    let bold = |v: &Bound<'py, PyAny>| frappe(py)?.getattr("bold")?.call1((v,));
    let message = tr(py, "{0} mentioned you in a comment in {1} {2}")?.call_method1(
        "format",
        (
            bold(&sender_fullname)?,
            bold(&ref_doctype)?,
            mattr(py, N, "get_title_html")?.call1((title,))?,
        ),
    )?;
    let doc = PyDict::new(py);
    doc.set_item("type", "Mention")?;
    doc.set_item("document_type", &ref_doctype)?;
    doc.set_item("document_name", &ref_name)?;
    doc.set_item("source_doctype", source_doctype.unwrap_or_else(|| none(py)))?;
    doc.set_item("source_name", source_name.unwrap_or_else(|| none(py)))?;
    doc.set_item("subject", message)?;
    doc.set_item("from_user", session_user(py)?)?;
    doc.set_item("email_content", &content)?;
    mattr(py, N, "enqueue_create_notification")?.call1((recipients, doc))?;
    Ok(())
}

// ---- add_column (schema.py:476-498) ------------------------------------------------------------------

/// `add_column(doctype, column_name, fieldtype, ...)`: commits, then the ALTER.
#[pyfunction]
#[allow(clippy::too_many_arguments)]
fn db_add_column<'py>(
    py: Python<'py>,
    doctype: Bound<'py, PyAny>,
    column_name: Bound<'py, PyAny>,
    fieldtype: Bound<'py, PyAny>,
    precision: Bound<'py, PyAny>,
    length: Bound<'py, PyAny>,
    default: Bound<'py, PyAny>,
    not_null: Bound<'py, PyAny>,
) -> PyResult<()> {
    let d = db(py)?;
    d.call_method0("commit")?;
    if d.getattr("db_type")?.eq("sqlite")? {
        return Err(not_built(
            "add_column on SQLite",
            "frappe:frappe/database/schema.py:478-485",
        ));
    }
    let definition = mattr(py, "frappe.database.schema", "get_definition")?
        .call1((fieldtype, precision, length))?;
    let mut query: String = s(py, "alter table `tab{}` add column if not exists {} {}")
        .call_method1("format", (doctype, column_name, definition))?
        .extract()?;
    if not_null.is_truthy()? {
        query.push_str(" not null");
    }
    if default.is_truthy()? {
        query.push_str(&format!(" default '{}'", default.str()?));
    }
    d.call_method1("sql", (query,))?;
    Ok(())
}

// ---- frappe.utils user helpers (utils/__init__.py:82-105) --------------------------------------------

/// `get_email_address(user=None)` (utils/__init__.py:82-90).
#[pyfunction]
#[pyo3(signature = (user=None))]
fn utils_get_email_address<'py>(py: Python<'py>, user: Option<Bound<'py, PyAny>>) -> R<'py> {
    let user = match user {
        Some(u) if u.is_truthy()? => u,
        _ => session_user(py)?,
    };
    frappe(py)?
        .getattr("get_cached_value")?
        .call1(("User", user, "email"))
}

/// `get_user_display_id(user=None)` (utils/__init__.py:93-105).
#[pyfunction]
#[pyo3(signature = (user=None))]
fn utils_get_user_display_id<'py>(py: Python<'py>, user: Option<Bound<'py, PyAny>>) -> R<'py> {
    let user = match user {
        Some(u) if u.is_truthy()? => u,
        _ => session_user(py)?,
    };
    if frappe(py)?.getattr("STANDARD_USERS")?.contains(&user)? {
        return Ok(user);
    }
    let email = mattr(py, "frappe.utils", "get_email_address")?.call1((&user,))?;
    Ok(if email.is_truthy()? { email } else { user })
}

/// `frappe.cache.delete_key("user_groups")`, as User Group's after_insert and on_trash call it
/// (frappe:frappe/core/doctype/user_group/user_group.py:22-26; decision 0005, batch 5b).
#[pyfunction]
fn user_group_clear_cache(py: Python<'_>) -> PyResult<()> {
    crate::cache::delete_values(py, &["user_groups".to_string()])
}

pub(crate) fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_function(wrap_pyfunction!(user_group_clear_cache, module)?)?;
    module.add_function(wrap_pyfunction!(form_add_comment, module)?)?;
    module.add_function(wrap_pyfunction!(form_update_comment, module)?)?;
    module.add_function(wrap_pyfunction!(file_extract_images_from_html, module)?)?;
    module.add_function(wrap_pyfunction!(like_toggle_like, module)?)?;
    module.add_function(wrap_pyfunction!(like_private_toggle_like, module)?)?;
    module.add_function(wrap_pyfunction!(like_remove_like, module)?)?;
    module.add_function(wrap_pyfunction!(like_add_comment, module)?)?;
    module.add_function(wrap_pyfunction!(tag_check_user_tags, module)?)?;
    module.add_function(wrap_pyfunction!(tag_add_tag, module)?)?;
    module.add_function(wrap_pyfunction!(tag_add_tags, module)?)?;
    module.add_function(wrap_pyfunction!(tag_remove_tag, module)?)?;
    module.add_function(wrap_pyfunction!(tag_get_tagged_docs, module)?)?;
    module.add_function(wrap_pyfunction!(tag_doctags, module)?)?;
    module.add_function(wrap_pyfunction!(tag_delete_tags_for_document, module)?)?;
    module.add_function(wrap_pyfunction!(tag_update_tags, module)?)?;
    module.add_function(wrap_pyfunction!(tag_link_has_tags, module)?)?;
    module.add_function(wrap_pyfunction!(tag_link_clear_cache, module)?)?;
    module.add_function(wrap_pyfunction!(notifications_extract_mentions, module)?)?;
    module.add_function(wrap_pyfunction!(notifications_notify_mentions, module)?)?;
    module.add_function(wrap_pyfunction!(db_add_column, module)?)?;
    module.add_function(wrap_pyfunction!(utils_get_email_address, module)?)?;
    module.add_function(wrap_pyfunction!(utils_get_user_display_id, module)?)?;
    Ok(())
}
