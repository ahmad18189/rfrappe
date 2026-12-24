//! The parts of `frappe.cache` (`RedisWrapper`, frappe:frappe/utils/redis_wrapper.py) that the
//! request cycle uses, on stock's key format `"{db_name}|{key}"` (:60-70) and pickle protocol 5
//! (:22), against the bench's `redis_cache` server. The client is `frappe.cache` itself, a
//! RedisWrapper (`redis_wrapper`); these functions call its underlying redis-py commands with full
//! key names. Python's `pickle` serialises values so either implementation can read them, of the
//! types both share only (`shared_value`).

use crate::imports::Modules;
use crate::redis_wrapper::base;
use crate::shared_value::{dumps, loads};
use crate::utils::attr;
use pyo3::exceptions::{
    PyArithmeticError, PyAttributeError, PyEOFError, PyImportError, PyLookupError, PyMemoryError,
    PyNotImplementedError, PyTypeError, PyValueError,
};
use pyo3::prelude::*;
use pyo3::types::{PyBytes, PyDict, PyTuple};

/// `make_key(key)` for a site key (no user, not shared).
pub(crate) fn make_key(py: Python<'_>, key: &str) -> PyResult<Vec<u8>> {
    let db: Option<String> = py
        .module("frappe")?
        .getattr("local")?
        .getattr("conf")?
        .call_method1("get", ("db_name",))?
        .extract()?;
    let db = db.map(|d| d.to_string()).unwrap_or_else(|| "None".into());
    Ok(format!("{db}|{key}").into_bytes())
}

fn client(py: Python<'_>) -> PyResult<Bound<'_, PyAny>> {
    let cache = py.module("frappe")?.getattr("cache")?;
    if cache.is_none() {
        return Err(crate::serve::not_built(
            "frappe.cache without redis_cache in the config",
        ));
    }
    Ok(cache)
}

/// `frappe.cache`, or None when the site has no `redis_cache`: then there is no shared tier to
/// read, write or clear.
pub(crate) fn shared_client(py: Python<'_>) -> PyResult<Option<Bound<'_, PyAny>>> {
    let cache = py.module("frappe")?.getattr("cache")?;
    Ok((!cache.is_none()).then_some(cache))
}

/// `frappe.cache.lpush(key, value)` (redis_wrapper.py:196-197): a site key. A connection error
/// is raised as Python's ConnectionError, for the caller's fallback.
pub(crate) fn lpush(py: Python<'_>, key: &str, value: &Bound<'_, PyAny>) -> PyResult<()> {
    let Some(client) = shared_client(py)? else {
        return Err(pyo3::exceptions::PyConnectionError::new_err(
            "no redis_cache",
        ));
    };
    let name = PyBytes::new(py, &make_key(py, key)?);
    match base(&client, "lpush", [name.into_any(), value.clone()], None) {
        Ok(_) => Ok(()),
        Err(e) if connection_error(py, &e) => {
            Err(pyo3::exceptions::PyConnectionError::new_err(e.to_string()))
        }
        Err(e) => Err(e),
    }
}

fn local_cache(py: Python<'_>) -> PyResult<Bound<'_, PyDict>> {
    Ok(py
        .module("frappe")?
        .getattr("local")?
        .getattr("cache")?
        .cast_into::<PyDict>()?)
}

pub(crate) fn connection_error(py: Python<'_>, err: &PyErr) -> bool {
    py.module("redis.exceptions")
        .and_then(|m| m.getattr("ConnectionError"))
        .is_ok_and(|cls| err.is_instance(py, &cls))
}

/// `get_value(key)` (redis_wrapper.py:92-150), without a generator: `frappe.local.cache`, then
/// Redis. A connection error reads as a miss, as in stock.
pub(crate) fn get_value<'py>(py: Python<'py>, key: &str) -> PyResult<Option<Bound<'py, PyAny>>> {
    let name = PyBytes::new(py, &make_key(py, key)?);
    let local = local_cache(py)?;
    if let Some(v) = local.get_item(&name)? {
        return Ok(Some(v));
    }
    let raw = match client(py)?.call_method1("get", (&name,)) {
        Ok(v) => v,
        Err(e) if connection_error(py, &e) => return Ok(None),
        Err(e) => return Err(e),
    };
    if raw.is_none() {
        return Ok(None);
    }
    let value = loads(key, &raw)?;
    local.set_item(&name, &value)?;
    Ok(Some(value))
}

/// `get_value(key)` for a caller that may run without `redis_cache` (then a miss).
pub(crate) fn get_value_opt<'py>(
    py: Python<'py>,
    key: &str,
) -> PyResult<Option<Bound<'py, PyAny>>> {
    if shared_client(py)?.is_none() {
        return Ok(None);
    }
    get_value(py, key)
}

/// `set_value(key, val, expires_in_sec=...)` (redis_wrapper.py:72-90): `frappe.local.cache`,
/// then Redis with the expiry, for a value of plain builtins (decision 0005).
pub(crate) fn set_value_ex(
    py: Python<'_>,
    key: &str,
    value: &Bound<'_, PyAny>,
    expires_in_sec: u64,
) -> PyResult<()> {
    let data = dumps(key, value)?;
    let name = PyBytes::new(py, &make_key(py, key)?);
    local_cache(py)?.set_item(&name, value)?;
    let Some(client) = shared_client(py)? else {
        return Ok(());
    };
    let kwargs = PyDict::new(py);
    kwargs.set_item("name", &name)?;
    kwargs.set_item("value", data)?;
    kwargs.set_item("ex", expires_in_sec)?;
    match client.call_method("set", (), Some(&kwargs)) {
        Ok(_) => Ok(()),
        Err(e) if connection_error(py, &e) => Ok(()),
        Err(e) => Err(e),
    }
}

/// `set_value(key, val)` with no expiry (redis_wrapper.py:72-90): `frappe.local.cache`, then a
/// plain Redis SET, for a value of plain builtins (decision 0005).
pub(crate) fn set_value(py: Python<'_>, key: &str, value: &Bound<'_, PyAny>) -> PyResult<()> {
    let data = dumps(key, value)?;
    let name = PyBytes::new(py, &make_key(py, key)?);
    local_cache(py)?.set_item(&name, value)?;
    let Some(client) = shared_client(py)? else {
        return Ok(());
    };
    match client.call_method1("set", (&name, data)) {
        Ok(_) => Ok(()),
        Err(e) if connection_error(py, &e) => Ok(()),
        Err(e) => Err(e),
    }
}

/// `get_value(key, generator)` (redis_wrapper.py:92-150): the cached value, else the
/// generator's, stored with `set_value` (no expiry).
pub(crate) fn get_value_or<'py>(
    py: Python<'py>,
    key: &str,
    generator: impl FnOnce() -> PyResult<Bound<'py, PyAny>>,
) -> PyResult<Bound<'py, PyAny>> {
    if let Some(v) = get_value(py, key)? {
        return Ok(v);
    }
    let v = generator()?;
    set_value(py, key, &v)?;
    Ok(v)
}

/// `delete_value([keys])` (redis_wrapper.py:176-194): each site key dropped from
/// `frappe.local.cache`, then one UNLINK of them all.
pub(crate) fn delete_values(py: Python<'_>, keys: &[String]) -> PyResult<()> {
    if keys.is_empty() {
        return Ok(());
    }
    let mut names = Vec::with_capacity(keys.len());
    for k in keys {
        names.push(PyBytes::new(py, &make_key(py, k)?).into_any());
    }
    let local = local_cache(py)?;
    for n in &names {
        if local.contains(n)? {
            local.del_item(n)?;
        }
    }
    match client(py)?.call_method1("unlink", PyTuple::new(py, &names)?) {
        Ok(_) => Ok(()),
        Err(e) if connection_error(py, &e) => Ok(()),
        Err(e) => Err(e),
    }
}

/// `hdel_names(names, key)` (redis_wrapper.py:340-352): HDEL of one field from several hashes in
/// one pipeline, each dropped from `frappe.local.cache` first (`hdel`, :291-318).
pub(crate) fn hdel_names(py: Python<'_>, names: &[String], key: &str) -> PyResult<()> {
    let pipeline = client(py)?.call_method0("pipeline")?;
    let local = local_cache(py)?;
    for name in names {
        let full = PyBytes::new(py, &make_key(py, name)?);
        if let Some(slot) = local.get_item(&full)? {
            let slot = slot.cast_into::<PyDict>()?;
            if slot.contains(key)? {
                slot.del_item(key)?;
            }
        }
        pipeline.call_method1("hdel", (&full, key))?;
    }
    match pipeline.call_method0("execute") {
        Ok(_) => Ok(()),
        Err(e) if connection_error(py, &e) => Ok(()),
        Err(e) => Err(e),
    }
}

/// `client_cache.delete_value(key)` (redis_wrapper.py:649-653) with no local tier: through
/// `RedisWrapper.delete_value` (:176-194), which also drops the key from `frappe.local.cache`.
pub(crate) fn delete_shared(py: Python<'_>, key: &str) -> PyResult<()> {
    let name = PyBytes::new(py, &make_key(py, key)?);
    let local = local_cache(py)?;
    if local.contains(&name)? {
        local.del_item(&name)?;
    }
    let Some(client) = shared_client(py)? else {
        return Ok(());
    };
    match client.call_method1("unlink", (&name,)) {
        Ok(_) => Ok(()),
        Err(e) if connection_error(py, &e) => Ok(()),
        Err(e) => Err(e),
    }
}

/// `hget(name, key)` (redis_wrapper.py:242-266) without a generator: `frappe.local.cache`, then
/// Redis. A connection error reads as a miss, as in stock.
pub(crate) fn hget<'py>(
    py: Python<'py>,
    name: &str,
    key: &str,
) -> PyResult<Option<Bound<'py, PyAny>>> {
    let full = PyBytes::new(py, &make_key(py, name)?);
    let local = local_cache(py)?;
    if let Some(slot) = local.get_item(&full)? {
        if let Some(v) = slot.cast::<PyDict>()?.get_item(key)? {
            return Ok(Some(v));
        }
    }
    let Some(client) = shared_client(py)? else {
        return Ok(None);
    };
    let field = crate::utils::s(py, key);
    let raw = match base(&client, "hget", [full.clone().into_any(), field], None) {
        Ok(v) => v,
        Err(e) if connection_error(py, &e) => return Ok(None),
        Err(e) => return Err(e),
    };
    if raw.is_none() {
        return Ok(None);
    }
    let value = loads(&format!("{name}[{key}]"), &raw)?;
    let slot = match local.get_item(&full)? {
        Some(d) => d,
        None => {
            let d = PyDict::new(py).into_any();
            local.set_item(&full, &d)?;
            d
        }
    };
    slot.set_item(key, &value)?;
    Ok(Some(value))
}

/// `hset(name, key, value)` (redis_wrapper.py:220-240).
pub(crate) fn hset(
    py: Python<'_>,
    name: &str,
    key: &str,
    value: &Bound<'_, PyAny>,
) -> PyResult<()> {
    let data = dumps(&format!("{name}[{key}]"), value)?;
    let full = PyBytes::new(py, &make_key(py, name)?);
    let local = local_cache(py)?;
    let slot = match local.get_item(&full)? {
        Some(d) => d,
        None => {
            let d = PyDict::new(py).into_any();
            local.set_item(&full, &d)?;
            d
        }
    };
    slot.set_item(key, value)?;
    let field = crate::utils::s(py, key);
    match base(&client(py)?, "hset", [full.into_any(), field, data], None) {
        Ok(_) => Ok(()),
        Err(e) if connection_error(py, &e) => Ok(()),
        Err(e) => Err(e),
    }
}

/// `hgetall(name)` (redis_wrapper.py:260-262): every field of the hash, each value through
/// `pickle.loads`, keys as Redis returns them (bytes). Stock catches no connection error here.
pub(crate) fn hgetall<'py>(py: Python<'py>, name: &str) -> PyResult<Bound<'py, PyDict>> {
    let full = PyBytes::new(py, &make_key(py, name)?);
    let raw = base(&client(py)?, "hgetall", [full.into_any()], None)?;
    let out = PyDict::new(py);
    for item in raw.call_method0("items")?.try_iter()? {
        let item = item?;
        out.set_item(item.get_item(0)?, loads(name, &item.get_item(1)?)?)?;
    }
    Ok(out)
}

/// `delete_value(key)` / `delete_key` (redis_wrapper.py:173-194) for one site key.
pub(crate) fn delete_value(py: Python<'_>, key: &str) -> PyResult<()> {
    let name = PyBytes::new(py, &make_key(py, key)?);
    let local = local_cache(py)?;
    if local.contains(&name)? {
        local.del_item(&name)?;
    }
    match client(py)?.call_method1("unlink", (&name,)) {
        Ok(_) => Ok(()),
        Err(e) if connection_error(py, &e) => Ok(()),
        Err(e) => Err(e),
    }
}

/// `client_cache.get_value(key)` with no local tier (decision 0005): Redis, then `pickle.loads`.
/// A connection error reads as a miss, as in stock (redis_wrapper.py:534-537).
pub(crate) fn get_shared<'py>(py: Python<'py>, key: &str) -> PyResult<Option<Bound<'py, PyAny>>> {
    match get_raw(py, key)? {
        Some(raw) => loads(key, &raw).map(Some),
        None => Ok(None),
    }
}

/// `get_shared` of a key that only RFrappe writes: a value that cannot be unpickled is a miss, and the
/// caller replaces it. Any other exception passes: a job's timeout can arrive in here too.
pub(crate) fn get_own<'py>(py: Python<'py>, key: &str) -> PyResult<Option<Bound<'py, PyAny>>> {
    let Some(raw) = get_raw(py, key)? else {
        return Ok(None);
    };
    match loads(key, &raw) {
        Ok(value) => Ok(Some(value)),
        Err(e) if unpickling_error(py, &e)? => Ok(None),
        Err(e) => Err(e),
    }
}

/// Whether `e` is what the unpickler raises for damaged data: its own class, and Python's for a value
/// it could not build. NotImplementedError is `_loads`' own, for a type that is not shared.
fn unpickling_error(py: Python<'_>, e: &PyErr) -> PyResult<bool> {
    Ok(e.is_instance(py, &attr(py, "pickle", "UnpicklingError")?)
        || e.is_instance_of::<PyValueError>(py)
        || e.is_instance_of::<PyTypeError>(py)
        || e.is_instance_of::<PyAttributeError>(py)
        || e.is_instance_of::<PyEOFError>(py)
        || e.is_instance_of::<PyImportError>(py)
        || e.is_instance_of::<PyLookupError>(py)
        || e.is_instance_of::<PyArithmeticError>(py)
        || e.is_instance_of::<PyMemoryError>(py)
        || e.is_instance_of::<PyNotImplementedError>(py))
}

fn get_raw<'py>(py: Python<'py>, key: &str) -> PyResult<Option<Bound<'py, PyAny>>> {
    let Some(client) = shared_client(py)? else {
        return Ok(None);
    };
    let name = PyBytes::new(py, &make_key(py, key)?);
    let raw = match client.call_method1("get", (&name,)) {
        Ok(v) => v,
        Err(e) if connection_error(py, &e) => return Ok(None),
        Err(e) => return Err(e),
    };
    Ok((!raw.is_none()).then_some(raw))
}

/// `client_cache.set_value(key, value)` (redis_wrapper.py:72-90, 612-620) for a value of plain
/// builtins only, pickled with stock's protocol and no expiry; anything else is refused and not
/// written, so a stock worker never meets a class it cannot load (decision 0005).
pub(crate) fn set_shared(py: Python<'_>, key: &str, value: &Bound<'_, PyAny>) -> PyResult<()> {
    let data = dumps(key, value)?;
    let Some(client) = shared_client(py)? else {
        return Ok(());
    };
    let name = PyBytes::new(py, &make_key(py, key)?);
    match client.call_method1("set", (&name, data)) {
        Ok(_) => Ok(()),
        Err(e) if connection_error(py, &e) => Ok(()),
        Err(e) => Err(e),
    }
}

/// `delete_value(keys, make_keys=False)` (redis_wrapper.py:176-194): full key names.
fn delete_names(py: Python<'_>, names: &[Bound<'_, PyAny>]) -> PyResult<()> {
    let Some(client) = shared_client(py)? else {
        return Ok(());
    };
    if names.is_empty() {
        return Ok(());
    }
    let local = local_cache(py)?;
    for n in names {
        if local.contains(n)? {
            local.del_item(n)?;
        }
    }
    match client.call_method1("unlink", PyTuple::new(py, names)?) {
        Ok(_) => Ok(()),
        Err(e) if connection_error(py, &e) => Ok(()),
        Err(e) => Err(e),
    }
}

/// `get_keys(prefix)` (redis_wrapper.py:159-167): `KEYS {db}|prefix*`.
fn site_keys<'py>(py: Python<'py>, prefix: &str) -> PyResult<Vec<Bound<'py, PyAny>>> {
    let Some(client) = shared_client(py)? else {
        return Ok(Vec::new());
    };
    let pattern = PyBytes::new(py, &make_key(py, &format!("{prefix}*"))?);
    match client.call_method1("keys", (pattern,)) {
        Ok(keys) => keys.try_iter()?.collect(),
        Err(e) if connection_error(py, &e) => Ok(Vec::new()),
        Err(e) => Err(e),
    }
}

/// `client_cache.delete_keys(pattern)` (redis_wrapper.py:655-660) with no local tier.
pub(crate) fn delete_shared_keys(py: Python<'_>, pattern: &str) -> PyResult<()> {
    delete_names(py, &site_keys(py, pattern)?)
}

/// `get_document_cache_key` (frappe:frappe/model/document.py:4058-4059).
pub(crate) fn document_cache_key(doctype: &str, name: &str) -> String {
    format!("document_cache::{doctype}::{name}")
}

/// The Redis half of `clear_document_cache` (frappe:frappe/model/document.py:4062-4074): the
/// document's key, or every key of the doctype when `name` is None.
pub(crate) fn clear_document_in_redis(
    py: Python<'_>,
    doctype: &str,
    name: Option<&str>,
) -> PyResult<()> {
    // The request's cached documents (get_cached_doc, client_cache.get_doc), which stand in for
    // stock's `frappe.local.cache` entries of these keys: `delete_value` pops those too
    // (redis_wrapper.py:187-190), now and after commit or rollback.
    crate::model::forget_documents(py, doctype, name)?;
    match name {
        Some(n) => delete_names(
            py,
            &[PyBytes::new(py, &make_key(py, &document_cache_key(doctype, n))?).into_any()],
        ),
        None => {
            let keys = site_keys(py, &document_cache_key(doctype, ""))?;
            delete_names(py, &keys)
        }
    }
}

/// Take away the document kept under `key` (a `document_cache_key`), without the rest of what
/// `clear_document_cache` does (decision 0007, A). True when there was one.
pub(crate) fn unlink_document(py: Python<'_>, key: &str) -> PyResult<bool> {
    let Some(client) = shared_client(py)? else {
        return Ok(false);
    };
    let name = PyBytes::new(py, &make_key(py, key)?);
    match client.call_method1("unlink", (name,)) {
        Ok(n) => n.is_truthy(),
        Err(e) if connection_error(py, &e) => Ok(false),
        Err(e) => Err(e),
    }
}

/// `clear_system_settings_cache` (frappe:frappe/core/doctype/system_settings/system_settings.py:
/// 293-296).
#[pyfunction]
pub(crate) fn clear_system_settings_cache(py: Python<'_>) -> PyResult<()> {
    let names = [
        document_cache_key("System Settings", "System Settings"),
        "system_settings".into(),
        "time_zone".into(),
    ];
    for n in names {
        delete_names(py, &[PyBytes::new(py, &make_key(py, &n)?).into_any()])?;
    }
    Ok(())
}

/// The Redis part of `frappe.clear_cache()` with no user or doctype
/// (frappe:frappe/cache_manager.py:310-317, 342-345): every key of this site except the
/// `persistent_cache_keys` hooks, the bench's shared keys, then a new `metadata_version`.
#[pyfunction]
pub(crate) fn clear_site_cache(py: Python<'_>) -> PyResult<()> {
    let mut delete = site_keys(py, "")?;
    let persistent = crate::site::Ctx::new(py)?.hook_strings("persistent_cache_keys")?;
    let mut keep: Vec<Vec<u8>> = Vec::new();
    for pattern in persistent {
        for k in site_keys(py, &pattern)? {
            keep.push(k.extract()?);
        }
    }
    let mut kept = Vec::new();
    for k in delete.drain(..) {
        let bytes: Vec<u8> = k.extract()?;
        if !keep.contains(&bytes) {
            kept.push(k);
        }
    }
    delete_names(py, &kept)?;
    // bench_cache_keys, shared (cache_manager.py:21, 317).
    delete_names(py, &[PyBytes::new(py, b"assets_json").into_any()])?;
    // reset_metadata_version (cache_manager.py:342-345).
    let hash = py.module("frappe")?.getattr("generate_hash")?.call0()?;
    set_shared(py, "metadata_version", &hash)
}

/// `_core.cache_get_shared(key)` / `_core.cache_set_shared(key, value)`: the two shared-tier
/// operations the module map uses (decision 0005).
#[pyfunction]
fn cache_get_shared<'py>(py: Python<'py>, key: &str) -> PyResult<Option<Bound<'py, PyAny>>> {
    get_shared(py, key)
}

#[pyfunction]
fn cache_set_shared(py: Python<'_>, key: &str, value: &Bound<'_, PyAny>) -> PyResult<()> {
    set_shared(py, key, value)
}

/// `_core.cache_delete_shared(key)`: drop a shared client-cache key (stock's
/// `client_cache.delete_value`, frappe:frappe/utils/redis_wrapper.py).
#[pyfunction]
fn cache_delete_shared(py: Python<'_>, key: &str) -> PyResult<()> {
    delete_shared(py, key)
}

/// `_core.clear_document_cache(doctype, name=None)`: the Redis half, now and after the
/// transaction ends either way, as stock does.
#[pyfunction]
#[pyo3(signature = (doctype, name=None))]
pub(crate) fn clear_document_cache(
    py: Python<'_>,
    doctype: &str,
    name: Option<String>,
) -> PyResult<()> {
    // `frappe.db.value_cache.pop(doctype, None)` (frappe:frappe/model/document.py:4063).
    if let Some(db) = crate::current_db_opt(py)? {
        let cache = db
            .into_any()
            .getattr("value_cache")?
            .cast_into::<PyDict>()?;
        if cache.contains(doctype)? {
            cache.del_item(doctype)?;
        }
    }
    clear_document_in_redis(py, doctype, name.as_deref())?;
    if let Some(db) = crate::current_db_opt(py)? {
        let (dt, n) = (doctype.to_string(), name.clone());
        let again = pyo3::types::PyCFunction::new_closure(
            py,
            None,
            None,
            move |args: &Bound<'_, PyTuple>, _kw: Option<&Bound<'_, PyDict>>| -> PyResult<()> {
                clear_document_in_redis(args.py(), &dt, n.as_deref())
            },
        )?;
        let db = db.into_any();
        db.getattr("after_commit")?.call_method1("add", (&again,))?;
        db.getattr("after_rollback")?
            .call_method1("add", (&again,))?;
    }
    let local = py.module("frappe")?.getattr("local")?;
    if let Some(rows) = local.getattr_opt(crate::utils::DOC_ROWS)? {
        let rows = rows.cast_into::<PyDict>()?;
        let stale: Vec<Bound<'_, PyAny>> = rows
            .keys()
            .iter()
            .filter(|k| {
                k.get_item(0).and_then(|d| d.eq(doctype)).unwrap_or(false)
                    && name
                        .as_ref()
                        .is_none_or(|n| k.get_item(1).and_then(|v| v.eq(n)).unwrap_or(false))
            })
            .collect();
        for k in stale {
            rows.del_item(k)?;
        }
    }
    for (dt, attr) in [
        ("System Settings", "system_settings"),
        ("Website Settings", "website_settings"),
    ] {
        if doctype == dt && local.hasattr(attr)? {
            local.delattr(attr)?;
        }
    }
    Ok(())
}

pub(crate) fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_function(wrap_pyfunction!(cache_get_shared, module)?)?;
    module.add_function(wrap_pyfunction!(cache_set_shared, module)?)?;
    module.add_function(wrap_pyfunction!(cache_delete_shared, module)?)?;
    module.add_function(wrap_pyfunction!(clear_document_cache, module)?)?;
    module.add_function(wrap_pyfunction!(clear_site_cache, module)?)?;
    module.add_function(wrap_pyfunction!(clear_system_settings_cache, module)?)?;
    Ok(())
}
