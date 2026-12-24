//! The Python surface of `frappe_core::context` (BOT-05, ARC-02, decision 0004).
//!
//! Python calls these from `frappe.init`, `frappe.config` and the entry points, and fills
//! `frappe.local` from what they return. Where stock's own exception would carry details only
//! Python produces (a `json` or `OSError` message), Rust raises `FileReadError` and the Python
//! layer repeats stock's operation on that file to raise stock's exception.

use crate::imports::Modules;
use frappe_core::context::{
    self as ctx, CommandSites, ConfigError, FileError, SiteBinding, SiteCache,
};
use pyo3::create_exception;
use pyo3::exceptions::{PyAttributeError, PyKeyError, PyNotImplementedError, PyRuntimeError};
use pyo3::prelude::*;
use pyo3::types::{PyDict, PyList};
use serde_json::{Map, Value};
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

create_exception!(
    _core,
    FileReadError,
    pyo3::exceptions::PyException,
    "A file Rust could not read; args are (which, path, detail). The Python layer reads it again \
     to raise stock's own exception."
);
create_exception!(
    _core,
    DuplicateProviderError,
    PyRuntimeError,
    "More than one provider of the frappe package is installed (ARC-02). Not an ImportError, so \
     code that treats ImportError as `frappe is not installed` fails visibly instead."
);

type Shared = Arc<Py<PyAny>>;
type SiteKey = (String, String, String);
type CommonKey = (String, String);

/// Stock's two `site_cache(ttl=60, maxsize=16)` functions (frappe:frappe/config.py:149-150).
static SITE_CONFIG_CACHE: LazyLock<Mutex<SiteCache<SiteKey, Shared>>> =
    LazyLock::new(|| Mutex::new(SiteCache::new(Duration::from_secs(60), 16, Instant::now())));
static COMMON_CONFIG_CACHE: LazyLock<Mutex<SiteCache<CommonKey, Shared>>> =
    LazyLock::new(|| Mutex::new(SiteCache::new(Duration::from_secs(60), 16, Instant::now())));

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|poison| poison.into_inner())
}

/// A JSON value as Python's `json` builds it; the top-level object as a `frappe._dict`.
fn to_py<'py>(py: Python<'py>, value: &Value) -> PyResult<Bound<'py, PyAny>> {
    let _level = crate::recursion::enter(py)?;
    Ok(match value {
        Value::Null => py.None().into_bound(py),
        Value::Bool(b) => b.into_pyobject(py)?.to_owned().into_any(),
        Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                i.into_pyobject(py)?.into_any()
            } else if let Some(u) = n.as_u64() {
                u.into_pyobject(py)?.into_any()
            } else {
                n.as_f64().unwrap_or(f64::NAN).into_pyobject(py)?.into_any()
            }
        }
        Value::String(s) => s.into_pyobject(py)?.into_any(),
        Value::Array(items) => {
            let list = PyList::empty(py);
            for item in items {
                list.append(to_py(py, item)?)?;
            }
            list.into_any()
        }
        Value::Object(map) => {
            let dict = PyDict::new(py);
            for (k, v) in map {
                dict.set_item(k, to_py(py, v)?)?;
            }
            dict.into_any()
        }
    })
}

fn to_frappe_dict<'py>(py: Python<'py>, map: &Map<String, Value>) -> PyResult<Bound<'py, PyAny>> {
    let dict = py.module("frappe")?.getattr("_dict")?.call0()?;
    for (k, v) in map {
        dict.set_item(k, to_py(py, v)?)?;
    }
    Ok(dict)
}

fn file_error(which: &str, err: FileError) -> PyErr {
    match err {
        FileError::Unreadable(path) => FileReadError::new_err((
            which.to_string(),
            path.display().to_string(),
            None::<String>,
        )),
        FileError::Unsupported(path, why) => {
            FileReadError::new_err((which.to_string(), path.display().to_string(), Some(why)))
        }
    }
}

fn config_error(py: Python<'_>, err: ConfigError, listing: &Path) -> PyErr {
    match err {
        ConfigError::Common(e) => file_error("common", e),
        ConfigError::Site(e) => file_error("site", e),
        ConfigError::NotFound(message) => {
            match py
                .module("frappe.exceptions")
                .and_then(|m| m.getattr("IncorrectSitePath"))
                .and_then(|class| class.call1((message,)))
            {
                Ok(value) => PyErr::from_value(value),
                Err(err) => err,
            }
        }
        ConfigError::Unbound(name) => PyAttributeError::new_err(name),
        ConfigError::MissingKey(key) => PyKeyError::new_err(key),
        ConfigError::Port(value) => {
            let converted =
                to_py(py, &value).and_then(|v| py.module("builtins")?.getattr("int")?.call1((v,)));
            match converted {
                Err(err) => err,
                Ok(_) => PyNotImplementedError::new_err(format!(
                    "db_port {value} does not fit in 64 bits"
                )),
            }
        }
        ConfigError::Io(_) => FileReadError::new_err((
            "listing".to_string(),
            listing.display().to_string(),
            None::<String>,
        )),
    }
}

/// `os.environ.get`, read through Python so changes made from Python are seen.
fn python_env(py: Python<'_>) -> PyResult<impl Fn(&str) -> Option<String> + '_> {
    let environ = py.module("os")?.getattr("environ")?;
    Ok(move |name: &str| {
        environ
            .call_method1("get", (name,))
            .ok()
            .and_then(|v| v.extract::<Option<String>>().ok().flatten())
    })
}

/// Run the cache protocol of `site_cache_wrapper` (frappe:frappe/utils/caching.py:126-160) and
/// return a shallow copy of the value, as `get_site_config(cached=True)` does
/// (frappe:frappe/config.py:27-28). Without a site nothing is cached.
fn through_cache<'py, K: PartialEq + Clone>(
    py: Python<'py>,
    cache: &Mutex<SiteCache<K, Shared>>,
    key: Option<K>,
    compute: impl FnOnce() -> PyResult<Bound<'py, PyAny>>,
) -> PyResult<Bound<'py, PyAny>> {
    let Some(key) = key else {
        return compute()?.call_method0("copy");
    };
    let (hit, dropped, evicted) = {
        let mut guard = lock(cache);
        let dropped = guard.expire(Instant::now());
        let hit = guard.get(&key);
        let evicted = if hit.is_none() {
            guard.make_room()
        } else {
            None
        };
        (hit, dropped, evicted)
    };
    // Python objects are released only once the lock is free.
    drop(dropped);
    drop(evicted);
    if let Some(value) = hit {
        return value.bind(py).call_method0("copy");
    }
    let value = compute()?;
    lock(cache).insert(key, Arc::new(value.clone().unbind()));
    value.call_method0("copy")
}

/// `get_site_config` (frappe:frappe/config.py:19-106). `site` and `new_site` are
/// `frappe.local.site` and `frappe.local.flags.new_site`, `None` when not set; `listing_path` is
/// where `get_sites()` would look. `run_extra(config)` runs the `extra_config` hooks in Python.
#[pyfunction]
#[pyo3(signature = (sites_path, common_dir, site_path, *, site, new_site, listing_path, cached, run_extra))]
#[allow(clippy::too_many_arguments)]
fn get_site_config<'py>(
    py: Python<'py>,
    sites_path: &str,
    common_dir: &str,
    site_path: &str,
    site: Option<&str>,
    new_site: Option<bool>,
    listing_path: &str,
    cached: bool,
    run_extra: Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyAny>> {
    let listing = PathBuf::from(listing_path);
    let compute = || -> PyResult<Bound<'py, PyAny>> {
        let env = python_env(py)?;
        let binding = SiteBinding {
            site,
            new_site,
            listing_path: &listing,
        };
        let map = ctx::site_config(sites_path, Path::new(common_dir), site_path, &binding, &env)
            .map_err(|e| config_error(py, e, &listing))?;
        let config = to_frappe_dict(py, &map)?;
        if map.get("extra_config").is_some_and(ctx::truthy) {
            return run_extra.call1((config,));
        }
        Ok(config)
    };
    if !cached {
        return compute();
    }
    let key = site
        .filter(|s| !s.is_empty())
        .map(|s| (s.to_string(), sites_path.to_string(), site_path.to_string()));
    through_cache(py, &SITE_CONFIG_CACHE, key, compute)
}

/// `get_common_site_config` (frappe:frappe/config.py:109-144).
#[pyfunction]
#[pyo3(signature = (sites_path, *, site, cached))]
fn get_common_site_config<'py>(
    py: Python<'py>,
    sites_path: &str,
    site: Option<&str>,
    cached: bool,
) -> PyResult<Bound<'py, PyAny>> {
    let compute = || -> PyResult<Bound<'py, PyAny>> {
        let env = python_env(py)?;
        let map = ctx::common_site_config(Path::new(sites_path), &env)
            .map_err(|e| config_error(py, e, Path::new(sites_path)))?;
        to_frappe_dict(py, &map)
    };
    if !cached {
        return compute();
    }
    let key = site
        .filter(|s| !s.is_empty())
        .map(|s| (s.to_string(), sites_path.to_string()));
    through_cache(py, &COMMON_CONFIG_CACHE, key, compute)
}

/// `clear_site_config_cache` (frappe:frappe/config.py:153-155).
#[pyfunction]
fn clear_site_config_cache() {
    let dropped = (
        lock(&COMMON_CONFIG_CACHE).clear(),
        lock(&SITE_CONFIG_CACHE).clear(),
    );
    drop(dropped);
}

#[pyfunction]
fn is_valid_site_name(site: &str) -> bool {
    ctx::is_valid_site_name(site)
}

#[pyfunction]
fn get_sites(sites_path: &str) -> PyResult<Vec<String>> {
    ctx::get_sites(Path::new(sites_path)).map_err(|_| {
        FileReadError::new_err((
            "listing".to_string(),
            sites_path.to_string(),
            None::<String>,
        ))
    })
}

#[pyfunction]
#[pyo3(signature = (fixed, header, host))]
fn request_site(fixed: Option<&str>, header: Option<&str>, host: Option<&str>) -> String {
    ctx::request_site(fixed, header, host)
}

/// `("all", None)`, `("one", site)` or `("none", currentsite.txt or None)`.
#[pyfunction]
#[pyo3(signature = (arg, env_site, default_site, currentsite))]
fn command_sites(
    arg: Option<&str>,
    env_site: Option<&str>,
    default_site: Option<&str>,
    currentsite: Option<&str>,
) -> (&'static str, Option<String>) {
    match ctx::command_sites(arg, env_site, default_site, currentsite) {
        CommandSites::All => ("all", None),
        CommandSites::One(site) => ("one", Some(site)),
        CommandSites::None { warn_currentsite } => ("none", warn_currentsite),
    }
}

/// `get_all_apps` (frappe:frappe/__init__.py:925-941); `None` when `sites/apps.txt` is missing.
#[pyfunction]
fn all_apps(
    sites_path: &str,
    site_path: &str,
    with_internal_apps: bool,
) -> PyResult<Option<Vec<String>>> {
    ctx::all_apps(
        Path::new(sites_path),
        Path::new(site_path),
        with_internal_apps,
    )
    .map_err(|e| file_error("text", e))
}

type ModuleMapResult<'py> = (
    Bound<'py, PyDict>,
    Bound<'py, PyDict>,
    Vec<(String, String, String)>,
);

/// The module map (frappe:frappe/__init__.py:1060-1103) for `[(app, modules.txt path)]`:
/// `(app_modules, module_app, clashes)`.
#[pyfunction]
fn module_map<'py>(py: Python<'py>, apps: Vec<(String, String)>) -> PyResult<ModuleMapResult<'py>> {
    let apps: Vec<(String, PathBuf)> = apps.into_iter().map(|(a, p)| (a, p.into())).collect();
    let map = ctx::module_map(&apps).map_err(|e| file_error("text", e))?;
    let app_modules = PyDict::new(py);
    for (app, modules) in &map.app_modules {
        app_modules.set_item(app, PyList::new(py, modules)?)?;
    }
    let module_app = PyDict::new(py);
    for (module, app) in &map.module_app {
        module_app.set_item(module, app)?;
    }
    Ok((app_modules, module_app, map.clashes))
}

/// The module map from a cached `installed_app_modules` value (decision 0005). The value must be
/// stock's shape, `dict[str, list[str]]`; anything else fails visibly.
#[pyfunction]
fn module_index<'py>(py: Python<'py>, cached: Bound<'py, PyAny>) -> PyResult<ModuleMapResult<'py>> {
    let dict = cached.cast::<PyDict>().map_err(|_| {
        pyo3::exceptions::PyTypeError::new_err(
            "installed_app_modules in Redis is not a dict of app -> [module]",
        )
    })?;
    let mut app_modules = Vec::new();
    for (app, modules) in dict.iter() {
        let app: String = app.extract()?;
        let modules: Vec<String> = modules.extract()?;
        app_modules.push((app, modules));
    }
    let map = ctx::index_modules(app_modules);
    let app_modules = PyDict::new(py);
    for (app, modules) in &map.app_modules {
        app_modules.set_item(app, PyList::new(py, modules)?)?;
    }
    let module_app = PyDict::new(py);
    for (module, app) in &map.module_app {
        module_app.set_item(module, app)?;
    }
    Ok((app_modules, module_app, map.clashes))
}

/// Refuse a second provider of the `frappe` package (ARC-02). `own` is the folder of the package
/// being imported; `cwd` stands for the empty `sys.path` entry.
#[pyfunction]
fn check_single_provider(own: &str, sys_path: Vec<String>, cwd: &str) -> PyResult<()> {
    let providers = ctx::find_providers(&sys_path, Path::new(cwd));
    ctx::check_single_provider(&providers, Path::new(own)).map_err(DuplicateProviderError::new_err)
}

/// Every `frappe` package and distribution on `sys_path`, for inspection.
#[pyfunction]
fn find_providers(sys_path: Vec<String>, cwd: &str) -> (Vec<String>, Vec<String>) {
    let found = ctx::find_providers(&sys_path, Path::new(cwd));
    let show = |v: Vec<PathBuf>| v.into_iter().map(|p| p.display().to_string()).collect();
    (show(found.packages), show(found.distributions))
}

/// The replacement build and its compatibility target, reported apart (ARC-02).
#[pyfunction]
fn build_info(py: Python<'_>) -> PyResult<Bound<'_, PyDict>> {
    let info = PyDict::new(py);
    info.set_item("implementation", "RFrappe")?;
    info.set_item("build", frappe_core::IMPLEMENTATION_VERSION)?;
    info.set_item("compatibility_target", frappe_core::compatibility_target())?;
    Ok(info)
}

pub fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    let py = module.py();
    LazyLock::force(&SITE_CONFIG_CACHE);
    LazyLock::force(&COMMON_CONFIG_CACHE);
    module.add("FileReadError", py.get_type::<FileReadError>())?;
    module.add(
        "DuplicateProviderError",
        py.get_type::<DuplicateProviderError>(),
    )?;
    module.add("COMPATIBILITY_TARGET", frappe_core::compatibility_target())?;
    for function in [
        wrap_pyfunction!(get_site_config, module)?,
        wrap_pyfunction!(get_common_site_config, module)?,
        wrap_pyfunction!(clear_site_config_cache, module)?,
        wrap_pyfunction!(is_valid_site_name, module)?,
        wrap_pyfunction!(get_sites, module)?,
        wrap_pyfunction!(request_site, module)?,
        wrap_pyfunction!(module_index, module)?,
        wrap_pyfunction!(command_sites, module)?,
        wrap_pyfunction!(all_apps, module)?,
        wrap_pyfunction!(module_map, module)?,
        wrap_pyfunction!(check_single_provider, module)?,
        wrap_pyfunction!(find_providers, module)?,
        wrap_pyfunction!(build_info, module)?,
    ] {
        module.add_function(function)?;
    }
    Ok(())
}
