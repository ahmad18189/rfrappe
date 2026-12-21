//! The parts of `frappe.cache` (`RedisWrapper`, frappe:frappe/utils/redis_wrapper.py) that the
//! request cycle uses, on stock's key format `"{db_name}|{key}"` (:60-70) and pickle protocol 5
//! (:22), against the bench's `redis_cache` server. The Redis client is redis-py's, held as
//! `frappe.cache`; Python's `pickle` serialises values so either implementation can read them.

use pyo3::prelude::*;
use pyo3::types::{PyBytes, PyDict, PyTuple};

const PICKLE_PROTOCOL: i32 = 5;

/// `make_key(key)` for a site key (no user, not shared).
pub(crate) fn make_key(py: Python<'_>, key: &str) -> PyResult<Vec<u8>> {
    let db: Option<String> = py
        .import("frappe")?
        .getattr("local")?
        .getattr("conf")?
        .call_method1("get", ("db_name",))?
        .extract()?;
    let db = db.map(|d| d.to_string()).unwrap_or_else(|| "None".into());
    Ok(format!("{db}|{key}").into_bytes())
}

fn client(py: Python<'_>) -> PyResult<Bound<'_, PyAny>> {
    let cache = py.import("frappe")?.getattr("cache")?;
    if cache.is_none() {
        return Err(crate::serve::not_built(
            "frappe.cache without redis_cache in the config",
        ));
    }
    Ok(cache)
}

/// `frappe.cache`, or None when the site has no `redis_cache`: then there is no shared tier to
/// read, write or clear.
fn shared_client(py: Python<'_>) -> PyResult<Option<Bound<'_, PyAny>>> {
    let cache = py.import("frappe")?.getattr("cache")?;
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
    match client.call_method1("lpush", (name, value)) {
        Ok(_) => Ok(()),
        Err(e) if connection_error(py, &e) => {
            Err(pyo3::exceptions::PyConnectionError::new_err(e.to_string()))
        }
        Err(e) => Err(e),
    }
}

fn local_cache(py: Python<'_>) -> PyResult<Bound<'_, PyDict>> {
    Ok(py
        .import("frappe")?
        .getattr("local")?
        .getattr("cache")?
        .cast_into::<PyDict>()?)
}

fn connection_error(py: Python<'_>, err: &PyErr) -> bool {
    py.import("redis.exceptions")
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
    let value = py.import("pickle")?.call_method1("loads", (raw,))?;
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
    if !plain(py, value)? {
        return Err(pyo3::exceptions::PyTypeError::new_err(format!(
            "RFrappe writes only plain builtin values to the cache; {key} is a {}",
            value.get_type().name()?
        )));
    }
    let name = PyBytes::new(py, &make_key(py, key)?);
    local_cache(py)?.set_item(&name, value)?;
    let Some(client) = shared_client(py)? else {
        return Ok(());
    };
    let data = py
        .import("pickle")?
        .call_method1("dumps", (value, PICKLE_PROTOCOL))?;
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
    if !plain(py, value)? {
        return Err(pyo3::exceptions::PyTypeError::new_err(format!(
            "RFrappe writes only plain builtin values to the cache; {key} is a {}",
            value.get_type().name()?
        )));
    }
    let name = PyBytes::new(py, &make_key(py, key)?);
    local_cache(py)?.set_item(&name, value)?;
    let Some(client) = shared_client(py)? else {
        return Ok(());
    };
    let data = py
        .import("pickle")?
        .call_method1("dumps", (value, PICKLE_PROTOCOL))?;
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
    let raw = match client.call_method1("hget", (&full, key)) {
        Ok(v) => v,
        Err(e) if connection_error(py, &e) => return Ok(None),
        Err(e) => return Err(e),
    };
    if raw.is_none() {
        return Ok(None);
    }
    let value = py.import("pickle")?.call_method1("loads", (raw,))?;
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
    let data = py
        .import("pickle")?
        .call_method1("dumps", (value, PICKLE_PROTOCOL))?;
    match client(py)?.call_method1("hset", (&full, key, data)) {
        Ok(_) => Ok(()),
        Err(e) if connection_error(py, &e) => Ok(()),
        Err(e) => Err(e),
    }
}

/// `hgetall(name)` (redis_wrapper.py:260-262): every field of the hash, each value through
/// `pickle.loads`, keys as Redis returns them (bytes). Stock catches no connection error here.
pub(crate) fn hgetall<'py>(py: Python<'py>, name: &str) -> PyResult<Bound<'py, PyDict>> {
    let full = PyBytes::new(py, &make_key(py, name)?);
    let raw = client(py)?.call_method1("hgetall", (&full,))?;
    let out = PyDict::new(py);
    let loads = py.import("pickle")?.getattr("loads")?;
    for item in raw.call_method0("items")?.try_iter()? {
        let item = item?;
        out.set_item(item.get_item(0)?, loads.call1((item.get_item(1)?,))?)?;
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
    let Some(client) = shared_client(py)? else {
        return Ok(None);
    };
    let name = PyBytes::new(py, &make_key(py, key)?);
    let raw = match client.call_method1("get", (&name,)) {
        Ok(v) => v,
        Err(e) if connection_error(py, &e) => return Ok(None),
        Err(e) => return Err(e),
    };
    if raw.is_none() {
        return Ok(None);
    }
    Ok(Some(py.import("pickle")?.call_method1("loads", (raw,))?))
}

/// Whether `value` is plain data a stock process unpickles as stock wrote it: exact `dict`,
/// `list`, `tuple`, `str`, `int`, `float`, `bool`, `None` (decision 0005), and `frappe._dict`,
/// which both implementations define as `frappe.types.frappedict._dict`, a `dict` with
/// `__slots__ = ()` and `__getstate__`/`__setstate__` of the dict itself
/// (frappe:frappe/types/frappedict.py:14-28), so it pickles to the same bytes in both.
fn plain(py: Python<'_>, value: &Bound<'_, PyAny>) -> PyResult<bool> {
    let builtins = py.import("builtins")?;
    let ty = value.get_type();
    let is = |name: &str| -> PyResult<bool> { Ok(ty.is(&builtins.getattr(name)?)) };
    let frappe_dict = py.import("frappe.types.frappedict")?.getattr("_dict")?;
    if value.is_none() || is("str")? || is("int")? || is("float")? || is("bool")? {
        return Ok(true);
    }
    if is("list")? || is("tuple")? {
        for item in value.try_iter()? {
            if !plain(py, &item?)? {
                return Ok(false);
            }
        }
        return Ok(true);
    }
    if is("dict")? || ty.is(&frappe_dict) {
        for item in value.call_method0("items")?.try_iter()? {
            let item = item?;
            if !plain(py, &item.get_item(0)?)? || !plain(py, &item.get_item(1)?)? {
                return Ok(false);
            }
        }
        return Ok(true);
    }
    Ok(false)
}

/// `client_cache.set_value(key, value)` (redis_wrapper.py:72-90, 612-620) for a value of plain
/// builtins only, pickled with stock's protocol and no expiry; anything else is refused and not
/// written, so a stock worker never meets a class it cannot load (decision 0005).
pub(crate) fn set_shared(py: Python<'_>, key: &str, value: &Bound<'_, PyAny>) -> PyResult<()> {
    if !plain(py, value)? {
        return Err(pyo3::exceptions::PyTypeError::new_err(format!(
            "RFrappe writes only plain builtin values to the shared cache; {key} is a {}",
            value.get_type().name()?
        )));
    }
    let Some(client) = shared_client(py)? else {
        return Ok(());
    };
    let name = PyBytes::new(py, &make_key(py, key)?);
    let data = py
        .import("pickle")?
        .call_method1("dumps", (value, PICKLE_PROTOCOL))?;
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
    let hash = py.import("frappe")?.getattr("generate_hash")?.call0()?;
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
        let stale: Vec<Bound<'_, PyAny>> = cache
            .keys()
            .iter()
            .filter(|k| k.get_item(0).and_then(|d| d.eq(doctype)).unwrap_or(false))
            .collect();
        for k in stale {
            cache.del_item(k)?;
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
    let local = py.import("frappe")?.getattr("local")?;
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
