//! What a form load writes after its response (BOT-03 batch 5c; decision 0007, C): stock's
//! `commit_after_response` (frappe:frappe/database/utils.py:198-239), the View Log and `_seen`
//! writes that use it (frappe:frappe/model/document.py:2097-2140), and `deferred_insert`
//! (frappe:frappe/deferred_insert.py:16-27) for a read-only request.
//!
//! Order on the wire: the request's own commit or rollback, the body, this manager, then
//! `session.update` and `frappe.destroy` (`serve::sync_database`, `frappe.app`). Each function runs
//! with no Rust lock held (ARC-04), so one that adds another is drained too.

use crate::desk_assign::{b, db, mattr, none, session_user};
use crate::imports::Modules;
use crate::serve::CallbackManager;
use crate::utils::{frappe, kw, local, s, R};
use pyo3::exceptions::PyException;
use pyo3::prelude::*;
use pyo3::types::{PyCFunction, PyDict, PyList};

const DOCUMENT: &str = "frappe.model.document";
const DB_UTILS: &str = "frappe.database.utils";
const SAVEPOINT: &str = "commit_after_response";

/// `CommitAfterResponseManager` (utils.py:196-217).
#[pyclass(frozen, extends = CallbackManager, module = "frappe._core")]
pub(crate) struct CommitAfterResponseManager;

#[pymethods]
impl CommitAfterResponseManager {
    #[new]
    fn new() -> PyClassInitializer<Self> {
        PyClassInitializer::from(CallbackManager::new()).add_subclass(Self)
    }

    /// Every function under one savepoint; an `Exception` rolls back to it, is written to the
    /// Error Log, and the next function runs. One commit at the end.
    fn run(slf: &Bound<'_, Self>) -> PyResult<()> {
        let py = slf.py();
        let f = frappe(py)?;
        let connected = match local(py)?.getattr_opt("db")? {
            Some(db) => db.is_truthy()?,
            None => false,
        };
        if !connected {
            f.getattr("connect")?
                .call((), Some(&kw(py, &[("set_admin_as_user", b(py, false))])?))?;
        }
        let db = local(py)?.getattr("db")?;
        while let Some(func) = slf.as_super().get().pop() {
            let one = || -> PyResult<()> {
                db.call_method1("savepoint", (SAVEPOINT,))?;
                func.call0(py)?;
                Ok(())
            };
            if let Err(e) = one() {
                if !e.is_instance_of::<PyException>(py) {
                    return Err(e);
                }
                db.call_method(
                    "rollback",
                    (),
                    Some(&kw(py, &[("save_point", s(py, SAVEPOINT))])?),
                )?;
                crate::jobs::log_error_for(
                    py,
                    "Error executing commit_after_response callback",
                    &e,
                )?;
            }
        }
        db.call_method0("commit")?;
        Ok(())
    }
}

/// `commit_after_response(func)` (utils.py:220-239): at once without a request and in tests.
#[pyfunction]
fn db_commit_after_response(py: Python<'_>, func: Bound<'_, PyAny>) -> PyResult<()> {
    let request = local(py)?
        .getattr_opt("request")?
        .filter(|r| r.is_truthy().unwrap_or(false));
    let request = match request {
        Some(r) if !frappe(py)?.getattr("in_test")?.is_truthy()? => r,
        _ => {
            func.call0()?;
            return Ok(());
        }
    };
    let manager = match request.getattr_opt(SAVEPOINT)?.filter(|m| !m.is_none()) {
        Some(m) => m,
        None => {
            let manager = mattr(py, DB_UTILS, "CommitAfterResponseManager")?.call0()?;
            request.setattr(SAVEPOINT, &manager)?;
            request
                .getattr("after_response")?
                .call_method1("add", (manager.getattr("run")?,))?;
            manager
        }
    };
    manager.call_method1("add", (func,))?;
    Ok(())
}

/// `lambda: ...`, handed to `commit_after_response`.
fn later<'py>(
    py: Python<'py>,
    f: impl Fn(Python<'_>) -> PyResult<()> + Send + Sync + 'static,
) -> PyResult<()> {
    let func = PyCFunction::new_closure(py, None, None, move |args, _| f(args.py()))?;
    mattr(py, DOCUMENT, "commit_after_response")?.call1((func,))?;
    Ok(())
}

fn read_only(py: Python<'_>) -> PyResult<bool> {
    frappe(py)?
        .getattr("flags")?
        .call_method1("get", ("read_only",))?
        .is_truthy()
}

/// `add_seen(self, user=None)` (document.py:2097-2112): `_seen` gains the user, without
/// `modified`; nothing in a read-only request.
#[pyfunction]
fn doc_add_seen<'py>(
    py: Python<'py>,
    doc: Bound<'py, PyAny>,
    user: Bound<'py, PyAny>,
) -> PyResult<()> {
    let user = if user.is_truthy()? {
        user
    } else {
        session_user(py)?
    };
    let meta = doc.getattr("meta")?;
    if !meta.getattr("track_seen")?.is_truthy()?
        || read_only(py)?
        || meta.getattr("issingle")?.is_truthy()?
    {
        return Ok(());
    }
    let seen = doc.call_method1("get", ("_seen",))?;
    let seen = if seen.is_truthy()? {
        seen
    } else {
        PyList::empty(py).into_any()
    };
    let seen = frappe(py)?.getattr("parse_json")?.call1((seen,))?;
    if seen.contains(&user)? {
        return Ok(());
    }
    seen.call_method1("append", (user,))?;
    let (doc, seen) = (doc.unbind(), seen.unbind());
    later(py, move |py| {
        let doc = doc.bind(py);
        let value = py.module("json")?.call_method1("dumps", (&seen,))?;
        db(py)?.call_method(
            "set_value",
            (
                doc.getattr("doctype")?,
                doc.getattr("name")?,
                "_seen",
                value,
            ),
            Some(&kw(py, &[("update_modified", b(py, false))])?),
        )?;
        Ok(())
    })
}

/// `add_viewed(self, user=None, force=False, unique_views=False)` (document.py:2114-2140).
#[pyfunction]
fn doc_add_viewed<'py>(
    py: Python<'py>,
    doc: Bound<'py, PyAny>,
    user: Bound<'py, PyAny>,
    force: Bound<'py, PyAny>,
    unique_views: Bound<'py, PyAny>,
) -> R<'py> {
    let tracked = match doc.getattr("meta")?.getattr_opt("track_views")? {
        Some(t) => t.is_truthy()?,
        None => false,
    };
    if !tracked && !force.is_truthy()? {
        return Ok(none(py));
    }
    let user = if user.is_truthy()? {
        user
    } else {
        session_user(py)?
    };
    let (doctype, name) = (doc.getattr("doctype")?, doc.getattr("name")?);
    if unique_views.is_truthy()? {
        let filters = PyDict::new(py);
        filters.set_item("reference_doctype", &doctype)?;
        filters.set_item("reference_name", &name)?;
        filters.set_item("viewed_by", &user)?;
        if db(py)?
            .call_method1("exists", ("View Log", filters))?
            .is_truthy()?
        {
            return Ok(none(py));
        }
    }
    let values = PyDict::new(py);
    values.set_item("doctype", "View Log")?;
    values.set_item("viewed_by", user)?;
    values.set_item("reference_doctype", doctype)?;
    values.set_item("reference_name", name)?;
    let view_log = frappe(py)?.getattr("get_doc")?.call1((values,))?;
    if read_only(py)? {
        view_log.call_method0("deferred_insert")?;
    } else {
        let log = view_log.clone().unbind();
        later(py, move |py| {
            log.bind(py).call_method(
                "insert",
                (),
                Some(&kw(py, &[("ignore_permissions", b(py, true))])?),
            )?;
            Ok(())
        })?;
    }
    Ok(view_log)
}

/// `Document.deferred_insert(self)` (document.py:2318-2333).
#[pyfunction]
fn doc_deferred_insert(py: Python<'_>, doc: Bound<'_, PyAny>) -> PyResult<()> {
    let (creation, owner) = (doc.getattr("creation")?, doc.getattr("owner")?);
    doc.call_method0("set_user_and_timestamp")?;
    let or = |v: Bound<'_, PyAny>, other: &str| -> PyResult<()> {
        let v = if v.is_truthy()? {
            v
        } else {
            doc.getattr(other)?
        };
        doc.setattr(
            if other == "modified" {
                "creation"
            } else {
                "owner"
            },
            v,
        )
    };
    or(creation, "modified")?;
    or(owner, "modified_by")?;
    let record = doc.call_method(
        "get_valid_dict",
        (),
        Some(&kw(
            py,
            &[
                ("convert_dates_to_str", b(py, true)),
                ("ignore_virtual", b(py, true)),
            ],
        )?),
    )?;
    mattr(py, "frappe.deferred_insert", "deferred_insert")?.call(
        (),
        Some(&kw(
            py,
            &[("doctype", doc.getattr("doctype")?), ("records", record)],
        )?),
    )?;
    Ok(())
}

/// `deferred_insert(doctype, records)` (frappe:frappe/deferred_insert.py:16-27): a record or a list
/// pushed to `insert_queue_for_{doctype}`, which stock's scheduled `save_to_db` empties.
#[pyfunction]
fn deferred_insert(
    py: Python<'_>,
    doctype: Bound<'_, PyAny>,
    records: Bound<'_, PyAny>,
) -> PyResult<()> {
    let text = if records.is_instance_of::<PyDict>() || records.is_instance_of::<PyList>() {
        py.module("json")?.call_method1("dumps", (&records,))?
    } else {
        records.clone()
    };
    let key = format!("insert_queue_for_{}", doctype.str()?);
    let name = pyo3::types::PyBytes::new(py, &crate::cache::make_key(py, &key)?);
    let pushed = match crate::cache::shared_client(py)? {
        // The client's own command: RedisWrapper's `rpush` would prefix the name again.
        Some(client) => {
            crate::redis_wrapper::base(&client, "rpush", [name.into_any(), text], None).map(|_| ())
        }
        None => {
            return Err(crate::serve::not_built(
                "deferred_insert without redis_cache",
            ))
        }
    };
    match pushed {
        Err(e) if crate::cache::connection_error(py, &e) => {
            for record in records.try_iter()? {
                mattr(py, "frappe.deferred_insert", "insert_record")?.call1((record?, &doctype))?;
            }
            Ok(())
        }
        other => other,
    }
}

pub(crate) fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_class::<CommitAfterResponseManager>()?;
    module.add_function(wrap_pyfunction!(db_commit_after_response, module)?)?;
    module.add_function(wrap_pyfunction!(doc_add_seen, module)?)?;
    module.add_function(wrap_pyfunction!(doc_add_viewed, module)?)?;
    module.add_function(wrap_pyfunction!(doc_deferred_insert, module)?)?;
    module.add_function(wrap_pyfunction!(deferred_insert, module)?)?;
    Ok(())
}
