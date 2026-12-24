//! BOT-03 batch 5e: `frappe.clear_cache(doctype=...)`, stock's `clear_doctype_cache(doctype)`
//! (frappe:frappe/cache_manager.py:132-216), and the two client cache methods it uses
//! (frappe:frappe/utils/redis_wrapper.py:655-660, 676-690). It deletes every shared key stock deletes
//! (decision 0005): the wildcard `*{doctype}*` also takes RFrappe's own keys of the DocType (decision
//! 0007), and what this process keeps under a key that the wildcard matches goes with it.

use crate::desk_assign::{b, db, is_exc, mattr};
use crate::utils::{frappe, kw, local, pystr, s, R};
use pyo3::prelude::*;
use pyo3::types::{PyCFunction, PyDict, PyList, PyTuple};

const CACHE_MANAGER: &str = "frappe.cache_manager";

/// `site or frappe.local.site`.
fn site_or<'py>(py: Python<'py>, site: Option<Bound<'py, PyAny>>) -> R<'py> {
    match site {
        Some(v) if v.is_truthy()? => Ok(v),
        _ => local(py)?.getattr("site"),
    }
}

/// `clear_controller_cache(doctype=None, *, site=None)` (cache_manager.py:202-212).
#[pyfunction]
#[pyo3(signature = (doctype=None, site=None))]
fn cache_clear_controller_cache<'py>(
    py: Python<'py>,
    doctype: Option<Bound<'py, PyAny>>,
    site: Option<Bound<'py, PyAny>>,
) -> PyResult<()> {
    let site = site_or(py, site)?;
    let doctype = match doctype {
        Some(d) if d.is_truthy()? => Some(d),
        _ => None,
    };
    for name in ["controllers", "lazy_controllers"] {
        let by_site = frappe(py)?.getattr(name)?;
        let Some(doctype) = &doctype else {
            by_site.call_method1("pop", (&site, py.None()))?;
            continue;
        };
        let classes = by_site.call_method1("get", (&site,))?;
        if classes.is_truthy()? {
            classes.call_method1("pop", (doctype, py.None()))?;
        }
    }
    Ok(())
}

/// `ClientCache.erase_persistent_caches(doctype=None)` (redis_wrapper.py:676-690): stock's processes
/// drop their controller classes when they read this message.
#[pyfunction]
fn client_cache_erase_persistent_caches<'py>(
    py: Python<'py>,
    doctype: Bound<'py, PyAny>,
) -> PyResult<()> {
    let message = kw(
        py,
        &[("doctype", doctype), ("site", local(py)?.getattr("site")?)],
    )?;
    let text = mattr(py, "json", "dumps")?.call1((message,))?;
    let sent = frappe(py)?
        .getattr("cache")?
        .call_method1("publish", ("clear_persistent_cache", text));
    match sent {
        Err(e) if crate::cache::connection_error(py, &e) => Ok(()),
        other => other.map(|_| ()),
    }
}

/// `ClientCache.delete_keys(pattern)` (redis_wrapper.py:655-660): the keys that start with the
/// pattern, in Redis and in what this process keeps for stock's local tier: the request's documents
/// and rows (`document_cache::*`) and the metadata (`doctype_meta::*`).
#[pyfunction]
fn client_cache_delete_keys(py: Python<'_>, pattern: &str) -> PyResult<()> {
    frappe(py)?
        .getattr("cache")?
        .call_method1("delete_keys", (pattern,))?;
    let matches = mattr(py, "fnmatch", "fnmatchcase")?;
    let pattern = format!("{pattern}*");
    let hit = |key: &str| -> PyResult<bool> { matches.call1((key, &pattern))?.is_truthy() };
    let local = local(py)?;
    for attr in [
        crate::model::DOC_CACHE,
        crate::model::CLIENT_DOC_CACHE,
        crate::utils::DOC_ROWS,
    ] {
        let Some(kept) = local.getattr_opt(attr)? else {
            continue;
        };
        let kept = kept.cast_into::<PyDict>()?;
        for key in kept.keys() {
            let name = if key.is_instance_of::<PyTuple>() {
                crate::cache::document_cache_key(
                    &pystr(&key.get_item(0)?)?,
                    &pystr(&key.get_item(1)?)?,
                )
            } else {
                pystr(&key)?
            };
            if hit(&name)? {
                kept.del_item(key)?;
            }
        }
    }
    let mut metas = Vec::new();
    for doctype in crate::site::kept_metas(py)? {
        if hit(&format!("doctype_meta::{doctype}"))? {
            metas.push(doctype);
        }
    }
    crate::site::forget_metas(py, &metas)
}

/// `clear_single` (cache_manager.py:155-162).
fn clear_single(py: Python<'_>, doctype: &Bound<'_, PyAny>) -> PyResult<()> {
    let f = frappe(py)?;
    f.getattr("clear_document_cache")?.call1((doctype,))?;
    let name = pystr(doctype)?;
    f.getattr("client_cache")?
        .call_method1("delete_keys", (format!("*{name}*"),))?;
    f.getattr("cache")?.call_method1(
        "hdel_names",
        (mattr(py, CACHE_MANAGER, "doctype_cache_keys")?, doctype),
    )?;
    // clear_meta_cache (frappe:frappe/model/meta.py:92-97)
    crate::cache::delete_shared(py, &format!("doctype_meta::{name}"))?;
    crate::site::forget_metas(py, &[name])
}

/// The DocTypes with a table field of `doctype`, among DocField's or Custom Field's rows.
fn parents<'py>(
    py: Python<'py>,
    of: &str,
    field: &str,
    doctype: &Bound<'py, PyAny>,
) -> PyResult<Vec<Bound<'py, PyAny>>> {
    let filters = PyDict::new(py);
    let tables = mattr(py, "frappe.model", "table_fields")?;
    filters.set_item("fieldtype", PyList::new(py, [s(py, "in"), tables])?)?;
    filters.set_item("options", doctype)?;
    let rows = frappe(py)?.getattr("get_all")?.call(
        (of, field, filters),
        Some(&kw(py, &[("ignore_ddl", b(py, true))])?),
    )?;
    rows.try_iter()?.map(|row| row?.getattr(field)).collect()
}

/// `_clear_doctype_cache_from_redis(doctype)` (cache_manager.py:147-199), of one DocType.
fn clear_from_redis<'py>(py: Python<'py>, doctype: &Bound<'py, PyAny>) -> PyResult<()> {
    clear_single(py, doctype)?;
    let of_parents = || -> PyResult<()> {
        for parent in parents(py, "DocField", "parent", doctype)? {
            clear_single(py, &parent)?;
        }
        let flags = frappe(py)?.getattr("flags")?;
        if !flags.call_method1("get", ("in_install",))?.is_truthy()? {
            for parent in parents(py, "Custom Field", "dt", doctype)? {
                clear_single(py, &parent)?;
            }
        }
        Ok(())
    };
    match of_parents() {
        Err(e) if is_exc(py, &e, "DoesNotExistError")? => {}
        other => other?,
    }
    // delete_notification_count_for (frappe:frappe/desk/notifications.py:161-162)
    let cache = frappe(py)?.getattr("cache")?;
    cache.call_method1(
        "delete_key",
        (format!("notification_count:{}", pystr(doctype)?),),
    )?;
    // clear_notification_cache (frappe:frappe/email/doctype/notification/notification.py:798-799)
    frappe(py)?
        .getattr("client_cache")?
        .call_method1("delete_keys", ("notifications::",))?;
    cache.call_method1(
        "delete_value",
        (PyList::new(py, ["is_table", "doctype_modules"])?,),
    )?;
    Ok(())
}

/// `clear_doctype_cache(doctype)` (cache_manager.py:132-144), of one DocType: at once, and again when
/// the transaction ends either way.
#[pyfunction]
fn cache_clear_doctype_cache<'py>(py: Python<'py>, doctype: Bound<'py, PyAny>) -> PyResult<()> {
    mattr(py, CACHE_MANAGER, "clear_controller_cache")?.call1((&doctype,))?;
    frappe(py)?
        .getattr("client_cache")?
        .getattr("erase_persistent_caches")?
        .call((), Some(&kw(py, &[("doctype", doctype.clone())])?))?;
    local(py)?
        .getattr("valid_columns")?
        .call_method1("pop", (&doctype, py.None()))?;
    clear_from_redis(py, &doctype)?;
    let db = db(py)?;
    if let Some(after_commit) = db.getattr_opt("after_commit")? {
        let doctype = doctype.unbind();
        for callbacks in [after_commit, db.getattr("after_rollback")?] {
            let doctype = doctype.clone_ref(py);
            let again = PyCFunction::new_closure(
                py,
                None,
                None,
                move |args: &Bound<'_, PyTuple>, _: Option<&Bound<'_, PyDict>>| {
                    let py = args.py();
                    clear_from_redis(py, doctype.bind(py))
                },
            )?;
            callbacks.call_method1("add", (again,))?;
        }
    }
    Ok(())
}

/// `reset_metadata_version` (cache_manager.py:342-346).
#[pyfunction]
fn cache_reset_metadata_version(py: Python<'_>) -> R<'_> {
    let version = frappe(py)?.getattr("generate_hash")?.call0()?;
    crate::cache::set_shared(py, "metadata_version", &version)?;
    Ok(version)
}

/// The DocType half of `clear_cache` (cache_manager.py:297-339), after `clear_doctype_cache` and
/// `reset_metadata_version`.
#[pyfunction]
fn cache_clear_cache_of_doctype<'py>(py: Python<'py>, doctype: Bound<'py, PyAny>) -> PyResult<()> {
    mattr(py, CACHE_MANAGER, "clear_doctype_cache")?.call1((&doctype,))?;
    mattr(py, CACHE_MANAGER, "reset_metadata_version")?.call0()?;
    let local = local(py)?;
    if doctype.eq("DocType")? {
        mattr(py, "frappe.utils.caching", "_SITE_CACHE")?.call_method0("clear")?;
        // `client_cache.clear_cache()`: the local tier only, of which RFrappe keeps the documents.
        if local.hasattr(crate::model::CLIENT_DOC_CACHE)? {
            local.delattr(crate::model::CLIENT_DOC_CACHE)?;
        }
    }
    local.setattr("role_permissions", PyDict::new(py))?;
    if let Some(cache) = local.getattr_opt("request_cache")? {
        cache.call_method0("clear")?;
    }
    for attr in ["system_settings", "website_settings"] {
        if local.hasattr(attr)? {
            local.delattr(attr)?;
        }
    }
    crate::cache_manager::cache_clear_routing_cache(py)
}

/// `clear_user_settings_cache(doctype)` (frappe:frappe/model/utils/user_settings.py:46-55): every
/// user's settings of the DocType, dropped from the shared hash.
#[pyfunction]
fn user_settings_clear_cache<'py>(py: Python<'py>, doctype: Bound<'py, PyAny>) -> PyResult<()> {
    let prefix = format!("{}::", pystr(&doctype)?);
    let cache = frappe(py)?.getattr("cache")?;
    let decode = frappe(py)?.getattr("safe_decode")?;
    let keys = PyList::empty(py);
    for key in cache
        .call_method1("hkeys", ("_user_settings",))?
        .try_iter()?
    {
        let key = decode.call1((key?,))?;
        if key.call_method1("startswith", (&prefix,))?.is_truthy()? {
            keys.append(key)?;
        }
    }
    if !keys.is_empty() {
        cache.call_method1("hdel", ("_user_settings", keys))?;
    }
    Ok(())
}

pub(crate) fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(cache_clear_controller_cache, m)?)?;
    m.add_function(wrap_pyfunction!(client_cache_erase_persistent_caches, m)?)?;
    m.add_function(wrap_pyfunction!(client_cache_delete_keys, m)?)?;
    m.add_function(wrap_pyfunction!(cache_clear_doctype_cache, m)?)?;
    m.add_function(wrap_pyfunction!(cache_reset_metadata_version, m)?)?;
    m.add_function(wrap_pyfunction!(cache_clear_cache_of_doctype, m)?)?;
    m.add_function(wrap_pyfunction!(user_settings_clear_cache, m)?)?;
    Ok(())
}
