//! `frappe.desk.notifications` as document saves use it: `clear_doctype_notifications` over
//! `get_notification_config` (frappe:frappe/desk/notifications.py:161-231), through stock's
//! per-user `notification_config` hash and `notification_count:{doctype}` keys (decision 0005,
//! amendment of 2026-12-21, batch 4b, item 6).

use crate::utils::frappe;
use pyo3::prelude::*;
use pyo3::types::PyDict;

const FOR_KEYS: [&str; 4] = ["for_doctype", "for_module", "for_other", "targets"];

/// `get_subscribed_documents` (frappe:frappe/desk/doctype/notification_settings/
/// notification_settings.py:145-158).
fn get_subscribed_documents<'py>(py: Python<'py>) -> PyResult<Vec<Bound<'py, PyAny>>> {
    let fr = frappe(py)?;
    let user = fr.getattr("session")?.getattr("user")?;
    if !user.is_truthy()? {
        return Ok(Vec::new());
    }
    let exists = fr
        .getattr("db")?
        .call_method1("exists", ("Notification Settings", &user))?;
    if !exists.is_truthy()? {
        return Ok(Vec::new());
    }
    let doc = match fr
        .getattr("get_doc")?
        .call1(("Notification Settings", &user))
    {
        Ok(d) => d,
        Err(e) if e.is_instance_of::<pyo3::exceptions::PyImportError>(py) => {
            return Ok(Vec::new());
        }
        Err(e) => return Err(e),
    };
    let mut out = Vec::new();
    for item in doc.getattr("subscribed_documents")?.try_iter()? {
        out.push(item?.getattr("document")?);
    }
    Ok(out)
}

/// `get_notification_config` (frappe:frappe/desk/notifications.py:205-231): the session user's
/// entry of the `notification_config` hash, built from every app's `notification_config` hook
/// on a miss.
pub(crate) fn get_notification_config(py: Python<'_>) -> PyResult<Bound<'_, PyAny>> {
    let fr = frappe(py)?;
    let session_user = fr.getattr("session")?.getattr("user")?;
    let user: String = if session_user.is_truthy()? {
        session_user.extract()?
    } else {
        "Guest".into()
    };
    if let Some(v) = crate::cache::hget(py, "notification_config", &user)? {
        return Ok(v);
    }
    // _get (:208-229)
    let subscribed = get_subscribed_documents(py)?;
    let config = fr.getattr("_dict")?.call0()?;
    let ctx = crate::site::Ctx::new(py)?;
    for path in ctx.hook_strings("notification_config")? {
        let nc = fr.getattr("get_attr")?.call1((path.as_str(),))?.call0()?;
        for key in FOR_KEYS {
            config.call_method1("setdefault", (key, PyDict::new(py)))?;
            let slot = config.get_item(key)?;
            let part = nc.call_method1("get", (key, PyDict::new(py)))?;
            if key == "for_doctype" && !subscribed.is_empty() {
                let picked = fr.getattr("_dict")?.call0()?;
                for document in &subscribed {
                    let v = part.call_method1("get", (document,))?;
                    if v.is_truthy()? {
                        picked.set_item(document, &v)?;
                    }
                }
                slot.call_method1("update", (picked,))?;
            } else {
                slot.call_method1("update", (part,))?;
            }
        }
    }
    crate::cache::hset(py, "notification_config", &user, &config)?;
    Ok(config)
}

/// `clear_doctype_notifications(doc)` (frappe:frappe/desk/notifications.py:165-176): drops
/// `notification_count:{doctype}` when the DocType is in the config's `for_doctype`.
pub(crate) fn clear_doctype_notifications(py: Python<'_>, doctype: &str) -> PyResult<()> {
    let config = get_notification_config(py)?;
    if !config.is_truthy()? {
        return Ok(());
    }
    let for_doctype = config.call_method1("get", ("for_doctype",))?;
    if for_doctype.contains(doctype)? {
        crate::cache::delete_value(py, &format!("notification_count:{doctype}"))?;
    }
    Ok(())
}

/// For the Python layer: `frappe.desk.notifications.clear_doctype_notifications(doc, method)`.
#[pyfunction]
#[pyo3(signature = (doc, method=None, *_args, **_kwargs))]
fn py_clear_doctype_notifications(
    py: Python<'_>,
    doc: Bound<'_, PyAny>,
    method: Option<Bound<'_, PyAny>>,
    _args: Bound<'_, pyo3::types::PyTuple>,
    _kwargs: Option<Bound<'_, PyDict>>,
) -> PyResult<()> {
    let _ = method;
    let doctype: String = if doc.is_instance_of::<pyo3::types::PyString>() {
        doc.extract()?
    } else {
        doc.getattr("doctype")?.extract()?
    };
    clear_doctype_notifications(py, &doctype)
}

#[pyfunction]
fn py_get_subscribed_documents(py: Python<'_>) -> PyResult<Vec<Bound<'_, PyAny>>> {
    get_subscribed_documents(py)
}

#[pyfunction]
fn py_get_notification_config(py: Python<'_>) -> PyResult<Bound<'_, PyAny>> {
    get_notification_config(py)
}

pub(crate) fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add(
        "notifications_clear_doctype_notifications",
        wrap_pyfunction!(py_clear_doctype_notifications, module)?,
    )?;
    module.add(
        "notifications_get_subscribed_documents",
        wrap_pyfunction!(py_get_subscribed_documents, module)?,
    )?;
    module.add(
        "notifications_get_notification_config",
        wrap_pyfunction!(py_get_notification_config, module)?,
    )?;
    Ok(())
}
