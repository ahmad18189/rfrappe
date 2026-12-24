//! BOT-03 batch 1b: ending a user's sessions, which `update_password(logout_all_sessions=True)`
//! does (frappe:frappe/sessions.py:30-128), the Activity Log row each logout writes
//! (frappe:frappe/core/doctype/activity_log/feed.py, activity_log.py) and `set_timeline_doc`
//! (frappe:frappe/core/utils.py:11-41), which that row's validation calls. The request's own
//! session is `rust:serve`. A function stock calls by its module-level name is looked up on the
//! Python module.

use crate::desk_assign::{bold, db, mattr, none, o, session_user, tr};
use crate::qb::RunQuery;
use crate::utils::{frappe, kw, local, s, R};
use pyo3::basic::CompareOp;
use pyo3::prelude::*;
use pyo3::types::PyDict;

const SESSIONS: &str = "frappe.sessions";
const ACTIVITY_LOG: &str = "frappe.core.doctype.activity_log.activity_log";

/// `hash_sid` (sessions.py:30-41): the stored form of a session id.
#[pyfunction]
fn sessions_hash_sid<'py>(py: Python<'py>, sid: Bound<'py, PyAny>) -> R<'py> {
    if !sid.is_truthy()? || sid.eq("Guest")? {
        return Ok(sid);
    }
    mattr(py, "frappe.utils.data", "sha256_hash")?.call1((sid,))
}

/// `clear_sessions` (sessions.py:52-65).
#[pyfunction]
fn sessions_clear_sessions<'py>(
    py: Python<'py>,
    user: Bound<'py, PyAny>,
    keep_current: Bound<'py, PyAny>,
    force: Bound<'py, PyAny>,
) -> PyResult<()> {
    let reason = if force.is_truthy()? {
        "Force Logged out by the user"
    } else {
        "Logged In From Another Session"
    };
    let ids = mattr(py, SESSIONS, "get_sessions_to_clear")?.call1((user, keep_current, force))?;
    let delete = mattr(py, SESSIONS, "delete_session")?;
    for sid_hash in ids.try_iter()? {
        delete.call(
            (),
            Some(&kw(
                py,
                &[("sid_hash", sid_hash?), ("reason", s(py, reason))],
            )?),
        )?;
    }
    Ok(())
}

/// `get_sessions_to_clear` (sessions.py:68-93): stored ids, newest first.
#[pyfunction]
fn sessions_get_sessions_to_clear<'py>(
    py: Python<'py>,
    user: Bound<'py, PyAny>,
    keep_current: Bound<'py, PyAny>,
    force: Bound<'py, PyAny>,
) -> R<'py> {
    let me = session_user(py)?;
    let user = if user.is_truthy()? { user } else { me.clone() };
    let force = force.is_truthy()?;
    let mut offset = o(py, 0)?;
    if !force && user.eq(&me)? {
        let allowed =
            db(py)?.call_method1("get_value", ("User", &user, "simultaneous_sessions"))?;
        offset = if allowed.is_truthy()? {
            allowed
        } else {
            o(py, 1)?
        };
    }
    let qb = frappe(py)?.getattr("qb")?;
    let table = qb.call_method1("DocType", ("Sessions",))?;
    let mut query = qb.call_method1("from_", (&table,))?.call_method1(
        "where",
        (table.getattr("user")?.rich_compare(user, CompareOp::Eq)?,),
    )?;
    if keep_current.is_truthy()? {
        if !force {
            let less = offset.sub(1)?;
            offset = if less.gt(0)? { less } else { o(py, 0)? };
        }
        let sid = local(py)?.getattr("session")?.getattr("sid")?;
        let mine = mattr(py, SESSIONS, "hash_sid")?.call1((sid,))?;
        query = query.call_method1(
            "where",
            (table.getattr("sid")?.rich_compare(mine, CompareOp::Ne)?,),
        )?;
    }
    let desc = mattr(py, "frappe.query_builder", "Order")?.getattr("desc")?;
    query
        .call_method1("select", (table.getattr("sid")?,))?
        .call_method(
            "orderby",
            (table.getattr("lastupdate")?,),
            Some(&kw(py, &[("order", desc)])?),
        )?
        .run_query_with(Some(&kw(py, &[("pluck", o(py, true)?)])?))?
        .get_item(pyo3::types::PySlice::new(
            py,
            offset.extract::<isize>()?,
            isize::MAX,
            1,
        ))
}

/// `delete_session` (sessions.py:96-128): the logout's Activity Log row, the session row and a
/// COMMIT, for each session.
#[pyfunction]
fn sessions_delete_session<'py>(
    py: Python<'py>,
    sid: Bound<'py, PyAny>,
    user: Bound<'py, PyAny>,
    reason: Bound<'py, PyAny>,
    sid_hash: Bound<'py, PyAny>,
) -> PyResult<()> {
    let f = frappe(py)?;
    if f.getattr("flags")?.getattr("read_only")?.is_truthy()? {
        return Ok(());
    }
    let sid_hash = if sid_hash.is_truthy()? {
        sid_hash
    } else {
        mattr(py, SESSIONS, "hash_sid")?.call1((sid,))?
    };
    if !sid_hash.is_truthy()? {
        return Ok(());
    }
    let mut user = user;
    if !user.is_truthy()? {
        let qb = f.getattr("qb")?;
        let table = qb.call_method1("DocType", ("Sessions",))?;
        let rows = qb
            .call_method1("from_", (&table,))?
            .call_method1(
                "where",
                (table
                    .getattr("sid")?
                    .rich_compare(&sid_hash, CompareOp::Eq)?,),
            )?
            .call_method1("select", (table.getattr("user")?,))?
            .run_query_with(Some(&kw(py, &[("as_dict", o(py, true)?)])?))?;
        if rows.is_truthy()? {
            user = rows.get_item(0)?.call_method1("get", ("user",))?;
        }
    }
    mattr(py, "frappe.core.doctype.activity_log.feed", "logout_feed")?.call1((user, reason))?;
    let db = db(py)?;
    db.call_method1(
        "delete",
        ("Sessions", kw(py, &[("sid", sid_hash.clone())])?),
    )?;
    db.call_method("commit", (), Some(&kw(py, &[("chain", o(py, true)?)])?))?;
    f.getattr("cache")?
        .call_method1("hdel", ("session", sid_hash))?;
    Ok(())
}

// ---- Activity Log --------------------------------------------------------------------------------

/// `login_feed` / `logout_feed` (activity_log/feed.py:11-20). A logout without a reason is still a
/// logout: its row says "logged out: None".
#[pyfunction]
fn activity_feed<'py>(
    py: Python<'py>,
    user: Bound<'py, PyAny>,
    reason: Bound<'py, PyAny>,
    logout: bool,
) -> PyResult<()> {
    if user.eq("Guest")? || (logout && !user.is_truthy()?) {
        return Ok(());
    }
    let name = mattr(py, "frappe.utils", "get_fullname")?.call1((&user,))?;
    let add = mattr(
        py,
        "frappe.core.doctype.activity_log.feed",
        "add_authentication_log",
    )?;
    if logout {
        let subject =
            tr(py, "{0} logged out: {1}")?.call_method1("format", (name, bold(py, &reason)?))?;
        add.call(
            (subject, user),
            Some(&kw(py, &[("operation", s(py, "Logout"))])?),
        )?;
    } else {
        let subject = tr(py, "{0} logged in")?.call_method1("format", (name,))?;
        add.call1((subject, user))?;
    }
    Ok(())
}

/// `add_authentication_log` (activity_log.py:72-81).
#[pyfunction]
fn activity_add_authentication_log<'py>(
    py: Python<'py>,
    subject: Bound<'py, PyAny>,
    user: Bound<'py, PyAny>,
    operation: Bound<'py, PyAny>,
    status: Bound<'py, PyAny>,
) -> PyResult<()> {
    let row = PyDict::new(py);
    row.set_item("doctype", "Activity Log")?;
    row.set_item("user", user)?;
    row.set_item("status", status)?;
    row.set_item("subject", subject)?;
    row.set_item("operation", operation)?;
    let yes = o(py, true)?;
    frappe(py)?.getattr("get_doc")?.call1((row,))?.call_method(
        "insert",
        (),
        Some(&kw(
            py,
            &[("ignore_permissions", yes.clone()), ("ignore_links", yes)],
        )?),
    )?;
    Ok(())
}

/// `ActivityLog.before_insert` (activity_log.py:38-40).
#[pyfunction]
fn activity_before_insert(py: Python<'_>, doc: Bound<'_, PyAny>) -> PyResult<()> {
    let name = mattr(py, ACTIVITY_LOG, "get_fullname")?.call1((doc.getattr("user")?,))?;
    doc.setattr(
        "full_name",
        mattr(py, ACTIVITY_LOG, "strip_html")?.call1((name,))?,
    )?;
    doc.setattr("date", mattr(py, ACTIVITY_LOG, "now")?.call0()?)
}

/// `ActivityLog.set_status` (activity_log.py:47-52).
#[pyfunction]
fn activity_set_status(doc: Bound<'_, PyAny>) -> PyResult<()> {
    if doc.call_method0("is_new")?.is_truthy()?
        && doc.getattr("reference_doctype")?.is_truthy()?
        && doc.getattr("reference_name")?.is_truthy()?
    {
        doc.setattr("status", "Linked")?;
    }
    Ok(())
}

/// `ActivityLog.set_ip_address` (activity_log.py:54-56).
#[pyfunction]
fn activity_set_ip_address(py: Python<'_>, doc: Bound<'_, PyAny>) -> PyResult<()> {
    let operation = doc.getattr("operation")?;
    if operation.eq("Login")? || operation.eq("Logout")? {
        doc.setattr("ip_address", local(py)?.getattr("request_ip")?)?;
    }
    Ok(())
}

// ---- frappe.core.utils ---------------------------------------------------------------------------

/// `get_parent_doc` (core/utils.py:11-18).
#[pyfunction]
fn core_get_parent_doc<'py>(py: Python<'py>, doc: Bound<'py, PyAny>) -> R<'py> {
    let kept = doc.getattr_opt("parent_doc")?;
    if !kept.is_some_and(|d| d.is_truthy().unwrap_or(false)) {
        let (dt, dn) = (
            doc.getattr("reference_doctype")?,
            doc.getattr("reference_name")?,
        );
        let parent = if dt.is_truthy()? && dn.is_truthy()? {
            frappe(py)?.getattr("get_doc")?.call1((dt, dn))?
        } else {
            none(py)
        };
        doc.setattr("parent_doc", parent)?;
    }
    doc.getattr("parent_doc")
}

/// `set_timeline_doc` (core/utils.py:21-41).
#[pyfunction]
fn core_set_timeline_doc(py: Python<'_>, doc: Bound<'_, PyAny>) -> PyResult<()> {
    let parent = mattr(py, "frappe.core.utils", "get_parent_doc")?.call1((&doc,))?;
    if (doc.getattr("timeline_doctype")?.is_truthy()?
        && doc.getattr("timeline_name")?.is_truthy()?)
        || !parent.is_truthy()?
    {
        return Ok(());
    }
    let meta = parent.getattr("meta")?;
    let field = meta.getattr("timeline_field")?;
    if !field.is_truthy()? {
        return Ok(());
    }
    let doctype = meta.call_method1("get_link_doctype", (&field,))?;
    let name = parent.call_method1("get", (field,))?;
    if doctype.is_truthy()? && name.is_truthy()? {
        doc.setattr("timeline_doctype", doctype)?;
        doc.setattr("timeline_name", name)?;
    }
    Ok(())
}

/// `html2text` (core/utils.py): markdownify with stock's options.
#[pyfunction]
fn core_html2text<'py>(
    py: Python<'py>,
    html: Bound<'py, PyAny>,
    strip_links: Bound<'py, PyAny>,
    wrap: Bound<'py, PyAny>,
) -> R<'py> {
    let strip = if strip_links.is_truthy()? {
        pyo3::types::PyList::new(py, ["a"])?.into_any()
    } else {
        none(py)
    };
    mattr(py, "markdownify", "markdownify")?.call(
        (html,),
        Some(&kw(
            py,
            &[
                ("heading_style", s(py, "ATX")),
                ("strip", strip),
                ("wrap", wrap),
            ],
        )?),
    )
}

pub(crate) fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(sessions_hash_sid, m)?)?;
    m.add_function(wrap_pyfunction!(sessions_clear_sessions, m)?)?;
    m.add_function(wrap_pyfunction!(sessions_get_sessions_to_clear, m)?)?;
    m.add_function(wrap_pyfunction!(sessions_delete_session, m)?)?;
    m.add_function(wrap_pyfunction!(activity_feed, m)?)?;
    m.add_function(wrap_pyfunction!(activity_add_authentication_log, m)?)?;
    m.add_function(wrap_pyfunction!(activity_before_insert, m)?)?;
    m.add_function(wrap_pyfunction!(activity_set_status, m)?)?;
    m.add_function(wrap_pyfunction!(activity_set_ip_address, m)?)?;
    m.add_function(wrap_pyfunction!(core_get_parent_doc, m)?)?;
    m.add_function(wrap_pyfunction!(core_set_timeline_doc, m)?)?;
    m.add_function(wrap_pyfunction!(core_html2text, m)?)?;
    Ok(())
}
