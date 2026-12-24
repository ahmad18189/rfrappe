//! BOT-03 batch 1b: `RedisWrapper` (frappe:frappe/utils/redis_wrapper.py:39-397), the class of
//! `frappe.cache`. It stays a Python subclass of redis-py's client; each of stock's methods is one
//! call into a function here, which calls the client's own commands (`redis.Redis.<command>`, as
//! stock's `super()`) and the methods stock calls on `self`. Values go through `shared_value`
//! (decision 0005).

use crate::cache::connection_error;
use crate::desk_assign::{mattr, none, o};
use crate::shared_value::{dumps, loads};
use crate::utils::{frappe, kw, local, pystr, truthy_or, R};
use pyo3::prelude::*;
use pyo3::types::{PyDict, PyList, PyTuple};

type Opt<'py> = Option<Bound<'py, PyAny>>;

/// `redis.Redis.<command>(cache, *args, **kwargs)`: the client's own command, whatever the
/// wrapper overrides.
pub(crate) fn base<'py>(
    cache: &Bound<'py, PyAny>,
    command: &str,
    args: impl IntoIterator<Item = Bound<'py, PyAny>>,
    kwargs: Option<&Bound<'py, PyDict>>,
) -> R<'py> {
    let py = cache.py();
    let mut all = vec![cache.clone()];
    all.extend(args);
    mattr(py, "redis", "Redis")?
        .getattr(command)?
        .call(PyTuple::new(py, all)?, kwargs)
}

/// `with suppress(redis.exceptions.ConnectionError)`: None when Redis cannot be reached.
fn reachable<'py>(py: Python<'py>, result: R<'py>) -> PyResult<Opt<'py>> {
    match result {
        Ok(v) => Ok(Some(v)),
        Err(e) if connection_error(py, &e) => Ok(None),
        Err(e) => Err(e),
    }
}

fn local_cache(py: Python<'_>) -> R<'_> {
    local(py)?.getattr("cache")
}

/// `self.make_key(key, user, shared)`.
fn name<'py>(
    cache: &Bound<'py, PyAny>,
    key: &Bound<'py, PyAny>,
    user: &Opt<'py>,
    shared: &Opt<'py>,
) -> R<'py> {
    let py = cache.py();
    let or = |v: &Opt<'py>, default: Bound<'py, PyAny>| v.clone().unwrap_or(default);
    let kwargs = kw(
        py,
        &[
            ("user", or(user, none(py))),
            ("shared", or(shared, o(py, false)?)),
        ],
    )?;
    cache.call_method("make_key", (key,), Some(&kwargs))
}

/// `make_key` (redis_wrapper.py:60-70).
#[pyfunction]
#[pyo3(signature = (key, user=None, shared=None))]
fn cache_make_key<'py>(
    py: Python<'py>,
    key: Bound<'py, PyAny>,
    user: Opt<'py>,
    shared: Opt<'py>,
) -> R<'py> {
    if truthy_or(&shared, false)? {
        return Ok(key);
    }
    let local = local(py)?;
    let mut text = pystr(&key)?;
    if let Some(user) = user.filter(|u| u.is_truthy().unwrap_or(true)) {
        let user = if user.is(o(py, true)?) {
            local.getattr("session")?.call_method1("get", ("user",))?
        } else {
            user
        };
        text = format!("user:{}:{text}", pystr(&user)?);
    }
    let db = local.getattr("conf")?.call_method1("get", ("db_name",))?;
    let text = crate::utils::s(py, &format!("{}|{text}", pystr(&db)?));
    text.call_method0("encode")
}

/// `set_value` (redis_wrapper.py:72-90): the size of the pickle.
#[pyfunction]
#[pyo3(signature = (cache, key, val, user=None, expires_in_sec=None, shared=None))]
fn cache_set_value<'py>(
    py: Python<'py>,
    cache: Bound<'py, PyAny>,
    key: Bound<'py, PyAny>,
    val: Bound<'py, PyAny>,
    user: Opt<'py>,
    expires_in_sec: Opt<'py>,
    shared: Opt<'py>,
) -> PyResult<usize> {
    let name = name(&cache, &key, &user, &shared)?;
    let raw = dumps(&pystr(&key)?, &val)?;
    local_cache(py)?.set_item(&name, val)?;
    let kwargs = kw(
        py,
        &[
            ("name", name),
            ("value", raw.clone()),
            ("ex", expires_in_sec.unwrap_or_else(|| none(py))),
        ],
    )?;
    reachable(py, cache.call_method("set", (), Some(&kwargs)))?;
    raw.len()
}

/// `_get_value_with_size` (redis_wrapper.py:109-143).
#[pyfunction]
#[pyo3(signature = (cache, key, generator=None, user=None, expires=None, shared=None, use_local_cache=None))]
#[allow(clippy::too_many_arguments)]
fn cache_get_value_with_size<'py>(
    py: Python<'py>,
    cache: Bound<'py, PyAny>,
    key: Bound<'py, PyAny>,
    generator: Opt<'py>,
    user: Opt<'py>,
    expires: Opt<'py>,
    shared: Opt<'py>,
    use_local_cache: Opt<'py>,
) -> PyResult<(Bound<'py, PyAny>, Bound<'py, PyAny>)> {
    let name = name(&cache, &key, &user, &shared)?;
    let use_local = truthy_or(&use_local_cache, true)?;
    let local_cache = local_cache(py)?;
    if local_cache.contains(&name)? && use_local {
        return Ok((local_cache.get_item(name)?, o(py, 0)?));
    }
    let mut size = o(py, 0)?;
    let mut val = reachable(py, cache.call_method1("get", (&name,)))?.unwrap_or_else(|| none(py));
    if !val.is_none() {
        size = o(py, val.len()?)?;
        val = loads(&pystr(&key)?, &val)?;
    }
    if !truthy_or(&expires, false)? {
        match generator {
            Some(g) if val.is_none() && g.is_truthy()? => {
                val = g.call0()?;
                let kwargs = PyDict::new(py);
                kwargs.set_item("user", user)?;
                kwargs.set_item("shared", shared.unwrap_or(o(py, false)?))?;
                size = cache.call_method("set_value", (key, &val), Some(&kwargs))?;
            }
            _ if use_local => local_cache.set_item(name, &val)?,
            _ => {}
        }
    }
    Ok((val, size))
}

/// `expire_key` (redis_wrapper.py:145-150).
#[pyfunction]
#[pyo3(signature = (cache, key, time, user=None, shared=None))]
fn cache_expire_key<'py>(
    py: Python<'py>,
    cache: Bound<'py, PyAny>,
    key: Bound<'py, PyAny>,
    time: Bound<'py, PyAny>,
    user: Opt<'py>,
    shared: Opt<'py>,
) -> PyResult<Opt<'py>> {
    let name = name(&cache, &key, &user, &shared)?;
    reachable(py, cache.call_method1("expire", (name, time)))
}

/// `get_keys` (redis_wrapper.py:159-167): the keys starting with `key`; without Redis, those of
/// the request's own cache.
#[pyfunction]
#[pyo3(signature = (cache, key, user=None, shared=None))]
fn cache_get_keys<'py>(
    py: Python<'py>,
    cache: Bound<'py, PyAny>,
    key: Bound<'py, PyAny>,
    user: Opt<'py>,
    shared: Opt<'py>,
) -> R<'py> {
    let pattern = name(&cache, &key.add("*")?, &user, &shared)?;
    if let Some(keys) = reachable(py, cache.call_method1("keys", (&pattern,)))? {
        return Ok(keys);
    }
    let cstr = mattr(py, "frappe.utils", "cstr")?;
    let regex = cstr
        .call1((pattern,))?
        .call_method1("replace", ("|", r"\|"))?
        .call_method1("replace", ("*", r"[\w]*"))?;
    let regex = mattr(py, "re", "compile")?.call1((regex,))?;
    let found = PyList::empty(py);
    for k in PyList::new(
        py,
        local_cache(py)?.try_iter()?.collect::<PyResult<Vec<_>>>()?,
    )?
    .iter()
    {
        if !regex
            .call_method1("match", (cstr.call1((&k,))?,))?
            .is_none()
        {
            found.append(k)?;
        }
    }
    Ok(found.into_any())
}

/// `delete_value` (redis_wrapper.py:176-194): one key or a list of them, from the request's cache
/// and Redis.
#[pyfunction]
#[pyo3(signature = (cache, keys, user=None, make_keys=None, shared=None))]
fn cache_delete_value<'py>(
    py: Python<'py>,
    cache: Bound<'py, PyAny>,
    keys: Bound<'py, PyAny>,
    user: Opt<'py>,
    make_keys: Opt<'py>,
    shared: Opt<'py>,
) -> PyResult<()> {
    if !keys.is_truthy()? {
        return Ok(());
    }
    let many = keys.is_instance_of::<PyList>() || keys.is_instance_of::<PyTuple>();
    let mut names = if many {
        keys.try_iter()?.collect::<PyResult<Vec<_>>>()?
    } else {
        vec![keys]
    };
    if truthy_or(&make_keys, true)? {
        names = names
            .iter()
            .map(|k| name(&cache, k, &user, &shared))
            .collect::<PyResult<_>>()?;
    }
    let local_cache = local_cache(py)?;
    for n in &names {
        local_cache.call_method1("pop", (n, none(py)))?;
    }
    reachable(py, cache.call_method1("unlink", PyTuple::new(py, names)?))?;
    Ok(())
}

/// The list and set commands stock wraps with nothing but the key's prefix
/// (redis_wrapper.py:196-218, 372-394).
#[pyfunction]
#[pyo3(signature = (cache, command, key, args, user=None, shared=None, kwargs=None))]
fn cache_command<'py>(
    cache: Bound<'py, PyAny>,
    command: &str,
    key: Bound<'py, PyAny>,
    args: Bound<'py, PyTuple>,
    user: Opt<'py>,
    shared: Opt<'py>,
    kwargs: Option<Bound<'py, PyDict>>,
) -> R<'py> {
    let name = name(&cache, &key, &user, &shared)?;
    let args = std::iter::once(name).chain(args.iter());
    base(&cache, command, args, kwargs.as_ref())
}

/// `hset` (redis_wrapper.py:220-241).
#[pyfunction]
#[pyo3(signature = (cache, hash, key, value, shared, args, kwargs))]
#[allow(clippy::too_many_arguments)]
fn cache_hset<'py>(
    py: Python<'py>,
    cache: Bound<'py, PyAny>,
    hash: Bound<'py, PyAny>,
    key: Bound<'py, PyAny>,
    value: Bound<'py, PyAny>,
    shared: Bound<'py, PyAny>,
    args: Bound<'py, PyTuple>,
    kwargs: Bound<'py, PyDict>,
) -> PyResult<()> {
    if key.is_none() {
        return Ok(());
    }
    let full = name(&cache, &hash, &None, &Some(shared))?;
    let label = format!("{}[{}]", pystr(&hash)?, pystr(&key)?);
    let raw = dumps(&label, &value)?;
    local_cache(py)?
        .call_method1("setdefault", (&full, PyDict::new(py)))?
        .set_item(&key, &value)?;
    let args = [full, key, raw].into_iter().chain(args.iter());
    reachable(py, base(&cache, "hset", args, Some(&kwargs)))?;
    Ok(())
}

/// `hexists` (redis_wrapper.py:243-250).
#[pyfunction]
fn cache_hexists<'py>(
    py: Python<'py>,
    cache: Bound<'py, PyAny>,
    hash: Bound<'py, PyAny>,
    key: Bound<'py, PyAny>,
    shared: Bound<'py, PyAny>,
) -> R<'py> {
    if key.is_none() {
        return o(py, false);
    }
    let full = name(&cache, &hash, &None, &Some(shared))?;
    match reachable(py, base(&cache, "hexists", [full, key], None))? {
        Some(found) => Ok(found),
        None => o(py, false),
    }
}

/// `exists` (redis_wrapper.py:252-258).
#[pyfunction]
fn cache_exists<'py>(
    py: Python<'py>,
    cache: Bound<'py, PyAny>,
    names: Bound<'py, PyTuple>,
    user: Opt<'py>,
    shared: Opt<'py>,
) -> R<'py> {
    let shared = Some(shared.unwrap_or_else(|| none(py)));
    let names = names
        .iter()
        .map(|n| name(&cache, &n, &user, &shared))
        .collect::<PyResult<Vec<_>>>()?;
    match reachable(py, base(&cache, "exists", names, None))? {
        Some(found) => Ok(found),
        None => o(py, false),
    }
}

/// `hgetall` (redis_wrapper.py:260-262).
#[pyfunction]
fn cache_hgetall<'py>(
    py: Python<'py>,
    cache: Bound<'py, PyAny>,
    hash: Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyDict>> {
    let full = name(&cache, &hash, &None, &None)?;
    let stored = base(&cache, "hgetall", [full], None)?;
    let label = pystr(&hash)?;
    let out = PyDict::new(py);
    for item in stored.call_method0("items")?.try_iter()? {
        let item = item?;
        out.set_item(item.get_item(0)?, loads(&label, &item.get_item(1)?)?)?;
    }
    Ok(out)
}

/// `hget` (redis_wrapper.py:264-289).
#[pyfunction]
#[pyo3(signature = (cache, hash, key, generator=None, shared=None))]
fn cache_hget<'py>(
    py: Python<'py>,
    cache: Bound<'py, PyAny>,
    hash: Bound<'py, PyAny>,
    key: Bound<'py, PyAny>,
    generator: Opt<'py>,
    shared: Opt<'py>,
) -> R<'py> {
    let full = name(&cache, &hash, &None, &shared)?;
    let local_cache = local_cache(py)?;
    if !local_cache.contains(&full)? {
        local_cache.set_item(&full, PyDict::new(py))?;
    }
    if !key.is_truthy()? {
        return Ok(none(py));
    }
    let slot = local_cache.get_item(&full)?;
    if slot.contains(&key)? {
        return slot.get_item(key);
    }
    let raw = reachable(py, base(&cache, "hget", [full.clone(), key.clone()], None))?;
    if let Some(raw) = raw.filter(|r| !r.is_none()) {
        let value = loads(&format!("{}[{}]", pystr(&hash)?, pystr(&key)?), &raw)?;
        local_cache.get_item(full)?.set_item(key, &value)?;
        return Ok(value);
    }
    match generator {
        Some(g) if g.is_truthy()? => {
            let value = g.call0()?;
            let shared = shared.unwrap_or(o(py, false)?);
            cache.call_method(
                "hset",
                (hash, key, &value),
                Some(&kw(py, &[("shared", shared)])?),
            )?;
            Ok(value)
        }
        _ => Ok(none(py)),
    }
}

/// `hdel` (redis_wrapper.py:291-338).
#[pyfunction]
fn cache_hdel<'py>(
    py: Python<'py>,
    cache: Bound<'py, PyAny>,
    hash: Bound<'py, PyAny>,
    keys: Bound<'py, PyAny>,
    shared: Bound<'py, PyAny>,
    pipeline: Bound<'py, PyAny>,
) -> PyResult<()> {
    let full = name(&cache, &hash, &None, &Some(shared))?;
    let local_cache = local_cache(py)?;
    let forget = |key: &Bound<'py, PyAny>| -> PyResult<()> {
        if local_cache.contains(&full)? {
            let slot = local_cache.get_item(&full)?;
            if slot.contains(key)? {
                slot.del_item(key)?;
            }
        }
        Ok(())
    };
    if !keys.is_instance_of::<PyList>() && !keys.is_instance_of::<PyTuple>() {
        forget(&keys)?;
        // An empty redis-py Pipeline is false-like only by its length, as in stock.
        if pipeline.is_truthy()? {
            pipeline.call_method1("hdel", (&full, keys))?;
        } else {
            reachable(py, base(&cache, "hdel", [full.clone(), keys], None))?;
        }
        return Ok(());
    }
    let own = pipeline.is_none();
    let pipeline = if own {
        cache.call_method0("pipeline")?
    } else {
        pipeline
    };
    for key in keys.try_iter()? {
        let key = key?;
        forget(&key)?;
        pipeline.call_method1("hdel", (&full, key))?;
    }
    if own {
        reachable(py, pipeline.call_method0("execute"))?;
    }
    Ok(())
}

/// `hdel_names` (redis_wrapper.py:340-353) and `hdel_keys` (:355-364): one field out of several
/// hashes, in one pipeline.
#[pyfunction]
fn cache_hdel_names<'py>(
    py: Python<'py>,
    cache: Bound<'py, PyAny>,
    names: Bound<'py, PyAny>,
    key: Bound<'py, PyAny>,
    full_names: bool,
) -> PyResult<()> {
    let pipeline = cache.call_method0("pipeline")?;
    let kwargs = kw(py, &[("pipeline", pipeline.clone())])?;
    for name in names.try_iter()? {
        let mut name = name?;
        if full_names {
            // Redis answers with bytes, which stock splits with a str: a TypeError (:359).
            name = name.call_method1("split", ("|", 1))?.get_item(1)?;
        }
        cache.call_method("hdel", (name, &key), Some(&kwargs))?;
    }
    reachable(py, pipeline.call_method0("execute"))?;
    Ok(())
}

/// `hkeys` (redis_wrapper.py:366-370).
#[pyfunction]
fn cache_hkeys<'py>(py: Python<'py>, cache: Bound<'py, PyAny>, hash: Bound<'py, PyAny>) -> R<'py> {
    let full = name(&cache, &hash, &None, &None)?;
    match reachable(py, base(&cache, "hkeys", [full], None))? {
        Some(keys) => Ok(keys),
        None => Ok(PyList::empty(py).into_any()),
    }
}

/// `setup_cache` (redis_wrapper.py:400-415).
#[pyfunction]
fn cache_setup<'py>(py: Python<'py>, wrapper: Bound<'py, PyAny>) -> R<'py> {
    let conf = frappe(py)?.getattr("conf")?;
    if conf.getattr("redis_cache_sentinel_enabled")?.is_truthy()? {
        return Err(crate::utils::not_built(
            "a Redis Sentinel cache (redis_cache_sentinel_enabled)",
            "frappe:frappe/utils/redis_wrapper.py:401-413",
        ));
    }
    wrapper.call_method1("from_url", (conf.call_method1("get", ("redis_cache",))?,))
}

pub(crate) fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(cache_make_key, m)?)?;
    m.add_function(wrap_pyfunction!(cache_set_value, m)?)?;
    m.add_function(wrap_pyfunction!(cache_get_value_with_size, m)?)?;
    m.add_function(wrap_pyfunction!(cache_expire_key, m)?)?;
    m.add_function(wrap_pyfunction!(cache_get_keys, m)?)?;
    m.add_function(wrap_pyfunction!(cache_delete_value, m)?)?;
    m.add_function(wrap_pyfunction!(cache_command, m)?)?;
    m.add_function(wrap_pyfunction!(cache_hset, m)?)?;
    m.add_function(wrap_pyfunction!(cache_hexists, m)?)?;
    m.add_function(wrap_pyfunction!(cache_exists, m)?)?;
    m.add_function(wrap_pyfunction!(cache_hgetall, m)?)?;
    m.add_function(wrap_pyfunction!(cache_hget, m)?)?;
    m.add_function(wrap_pyfunction!(cache_hdel, m)?)?;
    m.add_function(wrap_pyfunction!(cache_hdel_names, m)?)?;
    m.add_function(wrap_pyfunction!(cache_hkeys, m)?)?;
    m.add_function(wrap_pyfunction!(cache_setup, m)?)?;
    Ok(())
}
