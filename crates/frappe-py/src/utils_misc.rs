//! BOT-03 batch 1b: the small modules of `frappe.utils` the apps call: `modules`
//! (frappe:frappe/utils/modules.py), `make_random` (make_random.py), `dashboard` (dashboard.py)
//! and `telemetry` (telemetry/__init__.py, telemetry/pulse/client.py). A function stock calls by
//! its module-level name is looked up on the Python module.

use crate::desk_assign::{db, mattr, none, o, session_user, throw, tr};
use crate::utils::{frappe, kw, local, not_built, pystr, s, R};
use pyo3::exceptions::PyTypeError;
use pyo3::prelude::*;
use pyo3::types::{PyDict, PyList};

// ---- modules ---------------------------------------------------------------------------------

const MODULES: &str = "frappe.utils.modules";

/// `get_blocked_modules` (modules.py:26-42): the user's own list, never Administrator's too.
#[pyfunction]
fn modules_get_blocked_modules<'py>(py: Python<'py>, user: Bound<'py, PyAny>) -> R<'py> {
    let user = if user.is_truthy()? {
        user
    } else {
        session_user(py)?
    };
    frappe(py)?
        .getattr("get_cached_doc")?
        .call1(("User", user))?
        .call_method0("get_blocked_modules")
}

/// `User.get_blocked_modules` (frappe:frappe/core/doctype/user/user.py:947-949).
#[pyfunction]
fn user_get_blocked_modules<'py>(doc: Bound<'py, PyAny>) -> R<'py> {
    let out = PyList::empty(doc.py());
    let rows = doc.getattr("block_modules")?;
    if rows.is_truthy()? {
        for row in rows.try_iter()? {
            out.append(row?.getattr("module")?)?;
        }
    }
    Ok(out.into_any())
}

/// `get_visible_modules` (modules.py:60-64).
#[pyfunction]
fn modules_get_visible_modules<'py>(
    py: Python<'py>,
    modules: Bound<'py, PyAny>,
    user: Bound<'py, PyAny>,
) -> R<'py> {
    let blocked = mattr(py, MODULES, "get_blocked_modules")?.call1((user,))?;
    let blocked = mattr(py, "builtins", "set")?.call1((blocked,))?;
    let out = PyList::empty(py);
    for module in modules.try_iter()? {
        let module = module?;
        if !blocked.contains(&module)? {
            out.append(module)?;
        }
    }
    Ok(out.into_any())
}

/// `get_modules_from_all_apps_for_user` (modules.py:120-125).
#[pyfunction]
fn modules_from_all_apps_for_user<'py>(py: Python<'py>, user: Bound<'py, PyAny>) -> R<'py> {
    let user = if user.is_truthy()? {
        user
    } else {
        session_user(py)?
    };
    let all = mattr(py, MODULES, "get_modules_from_all_apps")?.call0()?;
    let name = |m: &Bound<'py, PyAny>| m.call_method1("get", ("module_name",));
    let names = PyList::empty(py);
    for module in all.try_iter()? {
        names.append(name(&module?)?)?;
    }
    let visible = mattr(py, MODULES, "get_visible_modules")?.call1((names, user))?;
    let visible = mattr(py, "builtins", "set")?.call1((visible,))?;
    let out = PyList::empty(py);
    for module in all.try_iter()? {
        let module = module?;
        if visible.contains(name(&module)?)? {
            out.append(module)?;
        }
    }
    Ok(out.into_any())
}

/// `get_modules_from_all_apps` (modules.py:128-132).
#[pyfunction]
fn modules_from_all_apps(py: Python<'_>) -> R<'_> {
    let out = PyList::empty(py);
    let of_app = mattr(py, MODULES, "get_modules_from_app")?;
    let apps = frappe(py)?.getattr("get_installed_apps")?.call0()?;
    for app in apps.try_iter()? {
        out.call_method1("extend", (of_app.call1((app?,))?,))?;
    }
    Ok(out.into_any())
}

/// `get_modules_from_app` (modules.py:147-149), under stock's `@redis_cache` in Python.
#[pyfunction]
fn modules_from_app<'py>(py: Python<'py>, app: Bound<'py, PyAny>) -> R<'py> {
    let filters = kw(py, &[("app_name", app)])?.into_any();
    let fields = PyList::new(py, ["module_name", "app_name as app"])?.into_any();
    frappe(py)?.getattr("get_all")?.call(
        ("Module Def",),
        Some(&kw(py, &[("filters", filters), ("fields", fields)])?),
    )
}

// ---- make_random -------------------------------------------------------------------------------

/// `get_random` (make_random.py:36-53). The filter values go into the SQL as they are, as in
/// stock, whose escape replaces a quote with a quote (:39): never for request data.
#[pyfunction]
fn random_get_random<'py>(
    py: Python<'py>,
    doctype: Bound<'py, PyAny>,
    filters: Bound<'py, PyAny>,
    doc: Bound<'py, PyAny>,
) -> R<'py> {
    let mut conditions = Vec::new();
    if filters.is_truthy()? {
        for pair in filters.call_method0("items")?.try_iter()? {
            let (key, value): (Bound<'py, PyAny>, Bound<'py, PyAny>) = pair?.extract()?;
            conditions.push(format!("{}='{}'", pystr(&key)?, pystr(&value)?));
        }
    }
    let condition = if conditions.is_empty() {
        String::new()
    } else {
        format!(" where {}", conditions.join(" and "))
    };
    let select = format!(
        "select name from `tab{}` {condition} order by",
        pystr(&doctype)?
    );
    let texts = PyDict::new(py);
    texts.set_item("mariadb", format!("{select} RAND() limit 1 offset 0"))?;
    texts.set_item("*", format!("{select} RANDOM() limit 1 offset 0"))?;
    let rows = db(py)?.call_method1("multisql", (texts,))?;
    if !rows.is_truthy()? {
        return Ok(none(py));
    }
    let name = rows.get_item(0)?.get_item(0)?;
    if !name.is_truthy()? {
        return Ok(none(py));
    }
    if doc.is_truthy()? {
        return frappe(py)?.getattr("get_doc")?.call1((doctype, name));
    }
    Ok(name)
}

// ---- dashboard ---------------------------------------------------------------------------------

const DASHBOARD: &str = "frappe.utils.dashboard";

/// The body of `cache_source`'s wrapper (dashboard.py:16-34). Stock reads `chart-data:<name>` and
/// never writes it, so what is found there was put there by someone else.
#[pyfunction]
fn dashboard_cached_source<'py>(
    py: Python<'py>,
    function: Bound<'py, PyAny>,
    kwargs: Bound<'py, PyAny>,
) -> R<'py> {
    let f = frappe(py)?;
    let arg = |name: &str| kwargs.call_method1("get", (name,));
    let chart_name = arg("chart_name")?;
    let chart = if chart_name.is_truthy()? {
        f.getattr("get_doc")?
            .call1(("Dashboard Chart", chart_name))?
    } else {
        arg("chart")?
    };
    let no_cache = arg("no_cache")?;
    if no_cache.is_truthy()? {
        return function.call(
            (),
            Some(&kw(py, &[("chart", chart), ("no_cache", no_cache)])?),
        );
    }
    let name = f.getattr("parse_json")?.call1((&chart,))?.getattr("name")?;
    let key = s(py, &format!("chart-data:{}", pystr(&name)?));
    let refresh = mattr(py, DASHBOARD, "cint")?.call1((arg("refresh")?,))?;
    if !refresh.is_truthy()? {
        let kept = f.getattr("cache")?.call_method1("get_value", (&key,))?;
        if kept.is_truthy()? {
            let text = f.getattr("safe_decode")?.call1((kept,))?;
            return f.getattr("parse_json")?.call1((text,));
        }
    }
    mattr(py, DASHBOARD, "generate_and_cache_results")?.call1((kwargs, function, key, chart))
}

/// `generate_and_cache_results` (dashboard.py:39-77).
#[pyfunction]
fn dashboard_generate_results<'py>(
    py: Python<'py>,
    args: Bound<'py, PyAny>,
    function: Bound<'py, PyAny>,
    chart: Bound<'py, PyAny>,
) -> R<'py> {
    let f = frappe(py)?;
    let args = f.getattr("_dict")?.call1((args,))?;
    let given = kw(py, &[("chart_name", args.getattr("chart_name")?)])?;
    for name in [
        "filters",
        "from_date",
        "to_date",
        "time_interval",
        "timespan",
        "heatmap_year",
    ] {
        let value = args.getattr(name)?;
        given.set_item(name, if value.is_truthy()? { value } else { none(py) })?;
    }
    let results = match function.call((), Some(&given)) {
        Ok(r) => r,
        Err(e)
            if e.is_instance_of::<PyTypeError>(py)
                && pystr(e.value(py))? == "'NoneType' object is not iterable" =>
        {
            // Probably an invalid link filter.
            let link = mattr(py, DASHBOARD, "get_link_to_form")?
                .call1((chart.getattr("doctype")?, chart.getattr("name")?))?;
            let msg = tr(
                py,
                "Please check the filter values set for Dashboard Chart: {}",
            )?
            .call_method1("format", (link,))?;
            let title = tr(py, "Invalid Filter Value")?;
            return Err(throw(py, &msg, None, Some(title)));
        }
        Err(e) => return Err(e),
    };
    if !f.getattr("flags")?.getattr("read_only")?.is_truthy()? {
        let chart_name = args.getattr("chart_name")?;
        let job_id = format!(
            "chart-last-synced:{}:{}",
            pystr(&local(py)?.getattr("site")?)?,
            pystr(&chart_name)?
        );
        let now = mattr(py, "frappe.utils", "now")?.call0()?;
        f.getattr("enqueue")?.call(
            ("frappe.utils.dashboard.update_last_synced_on",),
            Some(&kw(
                py,
                &[
                    ("queue", s(py, "short")),
                    ("chart_name", chart_name),
                    ("synced_on", now),
                    ("job_id", s(py, &job_id)),
                    ("deduplicate", o(py, true)?),
                ],
            )?),
        )?;
    }
    Ok(results)
}

/// `update_last_synced_on` (dashboard.py:80-82), the job `cache_source` queues.
#[pyfunction]
fn dashboard_update_last_synced_on<'py>(
    py: Python<'py>,
    chart_name: Bound<'py, PyAny>,
    synced_on: Bound<'py, PyAny>,
) -> PyResult<()> {
    let done = db(py)?.call_method(
        "set_value",
        ("Dashboard Chart", chart_name, "last_synced_on", synced_on),
        Some(&kw(py, &[("update_modified", o(py, false)?)])?),
    );
    match done {
        Err(e)
            if e.value(py)
                .is_instance(&frappe(py)?.getattr("QueryDeadlockError")?)? =>
        {
            Ok(())
        }
        other => other.map(|_| ()),
    }
}

// ---- telemetry ---------------------------------------------------------------------------------

/// `pulse.client.is_enabled` (telemetry/pulse/client.py:10-20).
#[pyfunction]
fn pulse_is_enabled(py: Python<'_>) -> PyResult<bool> {
    let f = frappe(py)?;
    let conf = f.getattr("conf")?;
    let set = |key: &str| -> PyResult<bool> { conf.call_method1("get", (key,))?.is_truthy() };
    if !set("pulse_api_key")? {
        return Ok(false);
    }
    if set("pulse_force_enabled")? {
        return Ok(true);
    }
    Ok(!set("developer_mode")?
        && f.getattr("get_system_settings")?
            .call1(("enable_telemetry",))?
            .is_truthy()?)
}

/// `capture` (telemetry/__init__.py:29-31): nothing where telemetry is off, as in stock. Where the
/// site has turned it on, stock queues the event for Frappe's server; RFrappe sends and queues
/// nothing for anyone, and says so.
#[pyfunction]
fn telemetry_capture(py: Python<'_>) -> PyResult<()> {
    if mattr(py, "frappe.utils.telemetry", "is_pulse_enabled")?
        .call0()?
        .is_truthy()?
    {
        return Err(not_built(
            "queueing a telemetry event (this site has pulse_api_key set and telemetry on)",
            "frappe:frappe/utils/telemetry/pulse/client.py:77-116",
        ));
    }
    Ok(())
}

/// `site_age` (telemetry/__init__.py:47-53): the first day is 1; None when it cannot be read.
#[pyfunction]
fn telemetry_site_age(py: Python<'_>) -> R<'_> {
    let age = || -> R<'_> {
        let created = db(py)?.call_method1("get_value", ("User", "Administrator", "creation"))?;
        let getdate = mattr(py, "frappe.utils.telemetry", "getdate")?;
        getdate
            .call0()?
            .sub(getdate.call1((created,))?)?
            .getattr("days")?
            .add(1)
    };
    match age() {
        Err(e) if crate::may_swallow(py, &e) => Ok(none(py)),
        other => other,
    }
}

pub(crate) fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(modules_get_blocked_modules, m)?)?;
    m.add_function(wrap_pyfunction!(user_get_blocked_modules, m)?)?;
    m.add_function(wrap_pyfunction!(modules_get_visible_modules, m)?)?;
    m.add_function(wrap_pyfunction!(modules_from_all_apps_for_user, m)?)?;
    m.add_function(wrap_pyfunction!(modules_from_all_apps, m)?)?;
    m.add_function(wrap_pyfunction!(modules_from_app, m)?)?;
    m.add_function(wrap_pyfunction!(random_get_random, m)?)?;
    m.add_function(wrap_pyfunction!(dashboard_cached_source, m)?)?;
    m.add_function(wrap_pyfunction!(dashboard_generate_results, m)?)?;
    m.add_function(wrap_pyfunction!(dashboard_update_last_synced_on, m)?)?;
    m.add_function(wrap_pyfunction!(pulse_is_enabled, m)?)?;
    m.add_function(wrap_pyfunction!(telemetry_capture, m)?)?;
    m.add_function(wrap_pyfunction!(telemetry_site_age, m)?)?;
    Ok(())
}
