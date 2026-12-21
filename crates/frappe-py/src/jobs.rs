//! Background jobs (piece 3): `frappe.enqueue` and `execute_job`
//! (frappe:frappe/utils/background_jobs.py:124-406), `start_worker` (:409-450),
//! `truncate_failed_registry` (:830-842) and `frappe.log_error` (frappe:frappe/utils/error.py:39-100),
//! run by Rust. Jobs go through the stock RQ library to the bench's `redis_queue`, with stock's
//! job id, queue name, kwargs, timeouts and ttls, so either implementation's worker runs the
//! other's payload (rq:rq/job.py:161,569-570).

use crate::serve::{not_built, run_hook, CallbackManager};
use crate::site::Ctx;
use frappe_core::serve as core;
use pyo3::prelude::*;
use pyo3::types::{IntoPyDict, PyCFunction, PyDict, PyTuple};

fn frappe(py: Python<'_>) -> PyResult<Bound<'_, PyModule>> {
    py.import("frappe")
}

fn conf<'py>(py: Python<'py>, key: &str) -> PyResult<Bound<'py, PyAny>> {
    frappe(py)?
        .getattr("local")?
        .getattr("conf")?
        .call_method1("get", (key,))
}

fn throw(py: Python<'_>, msg: &str) -> PyErr {
    match frappe(py).and_then(|f| f.getattr("throw")?.call1((msg,))) {
        Ok(_) => pyo3::exceptions::PyRuntimeError::new_err("frappe.throw returned"),
        Err(e) => e,
    }
}

/// `get_bench_path` (frappe:frappe/utils/__init__.py:656-659).
fn bench_path(py: Python<'_>) -> PyResult<String> {
    if let Ok(root) = std::env::var("FRAPPE_BENCH_ROOT") {
        return Ok(root);
    }
    let file: String = frappe(py)?.getattr("__file__")?.extract()?;
    let os_path = py.import("os.path")?;
    let joined = os_path.call_method1(
        "join",
        (os_path.call_method1("dirname", (file,))?, "..", "..", ".."),
    )?;
    os_path.call_method1("realpath", (joined,))?.extract()
}

fn bench_id(py: Python<'_>) -> PyResult<String> {
    let id: Option<String> = conf(py, "bench_id")?.extract()?;
    Ok(core::bench_id(id.as_deref(), &bench_path(py)?))
}

fn queues(py: Python<'_>) -> PyResult<Vec<(String, i64)>> {
    let workers = conf(py, "workers")?;
    let mut custom = Vec::new();
    if workers.is_truthy()? {
        for item in workers.call_method0("items")?.try_iter()? {
            let (name, cfg): (String, Bound<'_, PyAny>) = item?.extract()?;
            custom.push((name, cfg.call_method1("get", ("timeout",))?.extract()?));
        }
    }
    Ok(core::queues_timeout(&custom))
}

/// `get_redis_conn` (background_jobs.py:696-733) without RQ auth: one client per process.
pub(crate) fn redis_conn(py: Python<'_>) -> PyResult<Bound<'_, PyAny>> {
    let url: Option<String> = conf(py, "redis_queue")?.extract()?;
    let Some(url) = url else {
        return Err(pyo3::exceptions::PyException::new_err(
            "redis_queue missing in common_site_config.json",
        ));
    };
    if conf(py, "use_rq_auth")?.is_truthy()? {
        return Err(not_built("RQ authentication (use_rq_auth)"));
    }
    let module = py.import("frappe.utils.background_jobs")?;
    let existing = module.getattr("_redis_queue_conn")?;
    if !existing.is_none() {
        return Ok(existing);
    }
    let conn = py
        .import("redis")?
        .getattr("Redis")?
        .call_method1("from_url", (url,))?;
    module.setattr("_redis_queue_conn", &conn)?;
    Ok(conn)
}

/// `get_queue` (background_jobs.py:663-672).
fn get_queue<'py>(py: Python<'py>, qtype: &str, is_async: bool) -> PyResult<Bound<'py, PyAny>> {
    if let Err(msg) = core::validate_queue(qtype, &queues(py)?) {
        return Err(throw(py, &msg));
    }
    let kw = PyDict::new(py);
    kw.set_item("connection", redis_conn(py)?)?;
    kw.set_item("is_async", is_async)?;
    py.import("rq")?
        .getattr("Queue")?
        .call((core::queue_name(&bench_id(py)?, qtype),), Some(&kw))
}

/// `frappe.enqueue` (background_jobs.py:124-258).
#[pyfunction]
#[pyo3(signature = (method, queue="default", timeout=None, event=None, is_async=true, job_name=None,
    now=None, enqueue_after_commit=false, *, on_success=None, on_failure=None, at_front=false,
    job_id=None, deduplicate=false, at_front_when_starved=false, **kwargs))]
#[allow(clippy::too_many_arguments)]
fn enqueue<'py>(
    py: Python<'py>,
    method: Bound<'py, PyAny>,
    queue: &str,
    timeout: Option<i64>,
    event: Option<Bound<'py, PyAny>>,
    is_async: bool,
    job_name: Option<String>,
    now: Option<Bound<'py, PyAny>>,
    enqueue_after_commit: bool,
    on_success: Option<Bound<'py, PyAny>>,
    on_failure: Option<Bound<'py, PyAny>>,
    at_front: bool,
    job_id: Option<String>,
    deduplicate: bool,
    at_front_when_starved: bool,
    kwargs: Option<Bound<'py, PyDict>>,
) -> PyResult<Bound<'py, PyAny>> {
    let f = frappe(py)?;
    // `now` is tested for truth (background_jobs.py:200), as callers pass `frappe.flags` values.
    let now = match now {
        Some(v) => v.is_truthy()?,
        None => false,
    };
    let kwargs = kwargs.unwrap_or_else(|| PyDict::new(py));
    let is_async = match kwargs.get_item("async")? {
        Some(v) => {
            kwargs.del_item("async")?;
            v.is_truthy()?
        }
        None => is_async,
    };
    if deduplicate {
        return Err(not_built("enqueue(deduplicate=True)"));
    }
    let site: String = f.getattr("local")?.getattr("site")?.extract()?;
    let uuid: String = py.import("uuid")?.call_method0("uuid4")?.str()?.extract()?;
    let job_id = core::job_id(&site, job_id.as_deref(), &uuid);
    let warn = py
        .import("frappe.deprecation_dumpster")?
        .getattr("deprecation_warning")?;
    if job_name.is_some() {
        warn.call1((
            "unknown",
            "v17",
            "Using enqueue with `job_name` is deprecated, use `job_id` instead.",
        ))?;
    }
    let in_test = f.getattr("in_test")?.is_truthy()?;
    if !is_async && !in_test {
        warn.call1(("unknown", "v17", "Using enqueue with is_async=False outside of tests is not recommended, use now=True instead."))?;
    }
    if now || (!is_async && !in_test) {
        return f.getattr("call")?.call((method,), Some(&kwargs));
    }
    let q = get_queue(py, queue, is_async)?;
    // _check_queue_size (background_jobs.py:845-860).
    let max = f
        .getattr("utils")?
        .getattr("cint")?
        .call1((conf(py, "max_queued_jobs")?,))?
        .extract::<i64>()?;
    let sites = py
        .import("frappe.utils")?
        .getattr("get_sites")?
        .call0()?
        .len()? as i64;
    let max = if max == 0 { core::MAX_QUEUED_JOBS } else { max } + sites * 50;
    let count: i64 = q.getattr("count")?.extract()?;
    if count >= max {
        return Err(not_built(
            "refusing an enqueue to an overloaded queue (QueueOverloaded)",
        ));
    }
    let timeout = match timeout.filter(|t| *t != 0) {
        Some(t) => t,
        None => queues(py)?
            .iter()
            .find(|(n, _)| n == queue)
            .map(|(_, t)| *t)
            .filter(|t| *t != 0)
            .unwrap_or(300),
    };
    let method_name: String =
        if method.is_callable() && !method.is_instance_of::<pyo3::types::PyString>() {
            format!(
                "{}.{}",
                method.getattr("__module__")?.str()?,
                method.getattr("__qualname__")?.str()?
            )
        } else {
            method.extract()?
        };
    let user: String = f
        .getattr("local")?
        .getattr("session")?
        .getattr("user")?
        .extract()?;
    let args = PyDict::new(py);
    args.set_item("site", &site)?;
    args.set_item("user", user)?;
    args.set_item("method", &method)?;
    args.set_item("event", event)?;
    args.set_item("job_name", job_name.unwrap_or(method_name))?;
    args.set_item("is_async", is_async)?;
    args.set_item("kwargs", &kwargs)?;
    let callback = py.import("rq")?.getattr("Callback")?;
    let on_failure = match on_failure {
        Some(f) => f,
        None => py
            .import("frappe.utils.background_jobs")?
            .getattr("truncate_failed_registry")?,
    };
    let at_front = at_front || (at_front_when_starved && count > 16);
    let call = PyDict::new(py);
    call.set_item(
        "on_success",
        match on_success {
            Some(s) => callback.call((), Some(&[("func", s)].into_py_dict(py)?))?,
            None => py.None().into_bound(py),
        },
    )?;
    call.set_item(
        "on_failure",
        callback.call((), Some(&[("func", on_failure)].into_py_dict(py)?))?,
    )?;
    call.set_item("timeout", timeout)?;
    call.set_item("kwargs", args)?;
    call.set_item("at_front", at_front)?;
    let ttl = |key: &str, default: i64| -> PyResult<i64> {
        let v = conf(py, key)?;
        Ok(if v.is_truthy()? {
            v.extract()?
        } else {
            default
        })
    };
    call.set_item(
        "failure_ttl",
        ttl("rq_job_failure_ttl", core::RQ_JOB_FAILURE_TTL)?,
    )?;
    call.set_item("result_ttl", ttl("rq_results_ttl", core::RQ_RESULTS_TTL)?)?;
    call.set_item("job_id", &job_id)?;
    let enqueue_call = q.getattr("enqueue_call")?;
    if enqueue_after_commit {
        let (ec, ck) = (enqueue_call.unbind(), call.unbind());
        let deferred = PyCFunction::new_closure(
            py,
            None,
            None,
            move |args: &Bound<'_, PyTuple>,
                  _kw: Option<&Bound<'_, PyDict>>|
                  -> PyResult<Py<PyAny>> {
                let py = args.py();
                Ok(ec
                    .bind(py)
                    .call(
                        ("frappe.utils.background_jobs.execute_job",),
                        Some(ck.bind(py)),
                    )?
                    .unbind())
            },
        )?;
        let local = f.getattr("local")?;
        let target = match local.getattr_opt("deferred_enqueue_after_commit")? {
            Some(c) if !c.is_none() => c,
            _ => local.getattr("db")?.getattr("after_commit")?,
        };
        target.call_method1("add", (deferred,))?;
        return Ok(py.None().into_bound(py));
    }
    enqueue_call.call(("frappe.utils.background_jobs.execute_job",), Some(&call))
}

/// The MariaDB deadlock (1213) and lock-wait timeout (1205) of `is_deadlocked`/`is_timedout`.
fn deadlock_or_timeout(py: Python<'_>, err: &PyErr) -> PyResult<bool> {
    let f = frappe(py)?;
    for cls in [
        "QueryDeadlockError",
        "QueryTimeoutError",
        "RetryBackgroundJobError",
    ] {
        if err.is_instance(py, &f.getattr(cls)?) {
            return Ok(true);
        }
    }
    let db = crate::current_db(py)?;
    Ok(crate::is_db_error(py, db.get(), err, "Error", 1213)
        || crate::is_db_error(py, db.get(), err, "Error", 1205))
}

/// `execute_job` (background_jobs.py:283-300) and `_execute_job` (:303-406).
#[pyfunction]
#[pyo3(signature = (site, method, event, job_name, kwargs, user=None, is_async=true, retry=0))]
#[allow(clippy::too_many_arguments)]
fn execute_job<'py>(
    py: Python<'py>,
    site: &str,
    method: Bound<'py, PyAny>,
    event: Option<Bound<'py, PyAny>>,
    job_name: Option<Bound<'py, PyAny>>,
    kwargs: Bound<'py, PyDict>,
    user: Option<String>,
    is_async: bool,
    retry: i64,
) -> PyResult<Bound<'py, PyAny>> {
    let local = frappe(py)?.getattr("local")?;
    let previous = local.getattr_opt("job")?;
    if is_async && retry == 0 {
        // ARC-01: the trace starts before the site and user are bound (RFRAPPE_TRACE).
        crate::trace::begin_unit();
    }
    let result = run_job(
        py,
        site,
        &method,
        event.clone(),
        job_name.clone(),
        &kwargs,
        user.clone(),
        is_async,
        retry,
    );
    if !is_async {
        match previous {
            Some(p) if !p.is_none() => local.setattr("job", p)?,
            _ => {
                if local.getattr_opt("job")?.is_some() {
                    local.delattr("job")?;
                }
            }
        }
    }
    result
}

#[allow(clippy::too_many_arguments)]
fn run_job<'py>(
    py: Python<'py>,
    site: &str,
    method: &Bound<'py, PyAny>,
    event: Option<Bound<'py, PyAny>>,
    job_name: Option<Bound<'py, PyAny>>,
    kwargs: &Bound<'py, PyDict>,
    user: Option<String>,
    is_async: bool,
    retry: i64,
) -> PyResult<Bound<'py, PyAny>> {
    let f = frappe(py)?;
    let local = f.getattr("local")?;
    if is_async {
        let kw = [("force", true), ("is_job", true)].into_py_dict(py)?;
        crate::trace::note(|| {
            format!(
                "[site] rust:jobs::run_job site={site} from the job payload -> py:frappe.init({site}, \
                 is_job=True): fills frappe.local (stock frappe:frappe/utils/background_jobs.py:308)"
            )
        });
        f.getattr("init")?.call((site,), Some(&kw))?;
        crate::trace::note(|| {
            "[site] rust:jobs::run_job -> py:frappe.connect(): a Database that connects on first \
             query, Administrator until set_user (stock frappe:frappe/utils/background_jobs.py:309)"
                .into()
        });
        f.getattr("connect")?.call0()?;
        if std::env::var_os("CI").is_some() {
            return Err(not_built("jobs under CI (toggle_test_mode)"));
        }
        if let Some(u) = &user {
            crate::trace::note(|| {
                format!(
                    "[site] rust:jobs::run_job user={u} from the job payload -> py:frappe.set_user \
                     (stock frappe:frappe/utils/background_jobs.py:316)"
                )
            });
            f.getattr("set_user")?.call1((u,))?;
        }
    }
    let (method_name, func) = if let Ok(name) = method.extract::<String>() {
        (name.clone(), f.getattr("get_attr")?.call1((name,))?)
    } else {
        (
            format!(
                "{}.{}",
                method.getattr("__module__")?.str()?,
                method.getattr("__qualname__")?.str()?
            ),
            method.clone(),
        )
    };
    let job = f.getattr("_dict")?.call0()?;
    job.set_item("site", site)?;
    job.set_item("method", &method_name)?;
    job.set_item("job_name", job_name.clone())?;
    job.set_item("kwargs", kwargs)?;
    job.set_item("user", user.clone())?;
    job.set_item("after_job", Bound::new(py, CallbackManager::new())?)?;
    local.setattr("job", &job)?;
    Ctx::new(py)?.note(|| {
        format!(
            "[site] rust:jobs::run_job frappe.local.job site={site} method={method_name} user={}; \
             no Python callback (stock frappe:frappe/utils/background_jobs.py:324-331)",
            user.as_deref().unwrap_or("")
        )
    });
    let hooks = Ctx::new(py)?.hook_strings("before_job")?;
    for hook in hooks {
        let kw = PyDict::new(py);
        kw.set_item("method", &method_name)?;
        kw.set_item("kwargs", kwargs)?;
        kw.set_item("transaction_type", "job")?;
        run_hook(py, &hook, &kw)?;
    }
    let mut retval = py.None().into_bound(py);
    let outcome: PyResult<Bound<'py, PyAny>> = match func.call((), Some(kwargs)) {
        Ok(v) => {
            retval = v.clone();
            crate::trace::note(|| {
                format!(
                    "[txn] rust:jobs::run_job terminal commit(chain=True) after {method_name} \
                     returned: the job's own commit; no Python callback besides the Database's \
                     before_commit/after_commit managers (stock frappe:frappe/utils/background_jobs.py:393)"
                )
            });
            crate::current_db(py)?.get().commit(py, true).map(|()| v)
        }
        Err(e) => {
            let db = crate::current_db(py)?;
            let internal = deadlock_or_timeout(py, &e)?;
            db.get().rollback(py, None, true)?;
            if let Some(sleep) = core::retry_job(retry, internal) {
                job.get_item("after_job")?.call_method0("reset")?;
                // Stock skips the after_job hooks of the attempt it retries (`retrying`).
                if is_async {
                    f.getattr("destroy")?.call0()?;
                }
                py.import("time")?.call_method1("sleep", (sleep,))?;
                let again = execute_job(
                    py,
                    site,
                    method.clone(),
                    event,
                    job_name,
                    kwargs.clone(),
                    user,
                    is_async,
                    retry + 1,
                );
                return again;
            }
            log_error_for(py, &method_name, &e)?;
            if !internal {
                crate::trace::note(|| {
                    format!(
                        "[txn] rust:jobs::run_job commit(chain=True) of the Error Log after {method_name} \
                         failed (stock frappe:frappe/utils/background_jobs.py:385)"
                    )
                });
                crate::current_db(py)?.get().commit(py, true)?;
            }
            if std::env::var_os("FRAPPE_LOG_FAILURE_RECORDS").is_some() {
                return Err(not_built("FRAPPE_LOG_FAILURE_RECORDS"));
            }
            if !internal {
                println!("{}", traceback_text(py, &e)?);
            }
            Err(e)
        }
    };
    {
        if local.getattr_opt("site")?.is_none() {
            f.getattr("init")?.call(
                (site,),
                Some(&[("force", true), ("is_job", true)].into_py_dict(py)?),
            )?;
            f.getattr("connect")?.call0()?;
        }
        for hook in Ctx::new(py)?.hook_strings("after_job")? {
            let kw = PyDict::new(py);
            kw.set_item("method", &method_name)?;
            kw.set_item("kwargs", kwargs)?;
            kw.set_item("result", &retval)?;
            run_hook(py, &hook, &kw)?;
        }
        local
            .getattr("job")?
            .get_item("after_job")?
            .call_method0("run")?;
        if is_async {
            f.getattr("destroy")?.call0()?;
        }
    }
    outcome
}

/// `get_traceback()` without context (frappe:frappe/utils/__init__.py:393-413, developer_mode 0).
fn traceback_text(py: Python<'_>, err: &PyErr) -> PyResult<String> {
    let lines = py
        .import("traceback")?
        .call_method1("format_exception", (err.value(py),))?;
    let text: String = pyo3::types::PyString::new(py, "")
        .call_method1("join", (lines,))?
        .extract()?;
    Ok(text.replace(&format!("{}/", bench_path(py)?), ""))
}

/// `frappe.log_error(title=...)` for an exception being handled (frappe:frappe/utils/error.py:39-100).
fn log_error_for(py: Python<'_>, title: &str, err: &PyErr) -> PyResult<()> {
    let traceback = traceback_text(py, err)?;
    insert_error_log(py, Some(title), &traceback, err)
}

fn insert_error_log(
    py: Python<'_>,
    title: Option<&str>,
    traceback: &str,
    err: &PyErr,
) -> PyResult<()> {
    let f = frappe(py)?;
    let title = match title {
        Some(t) => t.to_string(),
        None => traceback
            .lines()
            .last()
            .map(|l| l.chars().take(140).collect())
            .unwrap_or_else(|| "Error".into()),
    };
    if crate::current_db_opt(py)?.is_none() {
        println!("Failed to log error in db: {title}");
        return Ok(());
    }
    if Ctx::new(py)?.flag_on("read_only")? {
        return Err(not_built("deferred Error Log inserts (read-only)"));
    }
    let doc = PyDict::new(py);
    doc.set_item("doctype", "Error Log")?;
    doc.set_item("error", traceback)?;
    doc.set_item("method", &title)?;
    doc.set_item("reference_doctype", py.None())?;
    doc.set_item("reference_name", py.None())?;
    doc.set_item("trace_id", py.None())?;
    doc.set_item("metadata", error_metadata(py)?)?;
    doc.set_item("fingerprint", fingerprint(py, err)?)?;
    let log = f.getattr("get_doc")?.call1((doc,))?;
    log.call_method(
        "insert",
        (),
        Some(&[("ignore_permissions", true)].into_py_dict(py)?),
    )?;
    Ok(())
}

/// `get_error_metadata` (frappe:frappe/utils/error.py:130-160).
fn error_metadata<'py>(py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
    let meta = PyDict::new(py);
    let f = frappe(py)?;
    let gathered = (|| -> PyResult<()> {
        let job = py.import("rq")?.call_method0("get_current_job")?;
        if !job.is_none() {
            meta.set_item("type", "background_job")?;
            meta.set_item("job_id", job.getattr("id")?)?;
            let kw = job.getattr("kwargs")?;
            meta.set_item(
                "job_name",
                f.getattr("utils")?
                    .getattr("cstr")?
                    .call1((kw.call_method1("get", ("method",))?,))?,
            )?;
            meta.set_item("queue", job.getattr("origin")?)?;
            meta.set_item("kwargs", sanitized(py, &kw)?)?;
            if meta
                .get_item("job_name")?
                .map(|n| n.str().map(|s| s.to_string()).unwrap_or_default())
                .unwrap_or_default()
                .contains("run_scheduled_job")
            {
                return Err(not_built("Error Log metadata of scheduled jobs"));
            }
        } else {
            meta.set_item("type", "http_request")?;
            let request = f.getattr("local")?.getattr("request")?;
            for key in ["method", "path", "referrer"] {
                meta.set_item(key, request.getattr(key)?)?;
            }
            meta.set_item(
                "form_dict",
                sanitized(py, &f.getattr("local")?.getattr("form_dict")?)?,
            )?;
        }
        let user = f
            .getattr("local")?
            .getattr("session")?
            .getattr_opt("user")?;
        meta.set_item(
            "user",
            user.map(|u| u.unbind()).unwrap_or_else(|| {
                "Unidentified"
                    .into_pyobject(py)
                    .unwrap()
                    .into_any()
                    .unbind()
            }),
        )?;
        Ok(())
    })();
    if let Err(e) = gathered {
        if e.is_instance_of::<pyo3::exceptions::PyNotImplementedError>(py) {
            return Err(e);
        }
    }
    f.getattr("as_json")?.call1((meta,))
}

/// `sanitized_dict` (frappe:frappe/utils/logger.py:163-182): values of keys naming a secret
/// are masked.
fn sanitized<'py>(py: Python<'py>, value: &Bound<'py, PyAny>) -> PyResult<Bound<'py, PyAny>> {
    if !value.is_instance_of::<PyDict>() {
        return Ok(value.clone());
    }
    let copy = py.import("copy")?.call_method1("deepcopy", (value,))?;
    let keys: Vec<Bound<'py, PyAny>> = copy
        .call_method0("keys")?
        .try_iter()?
        .collect::<PyResult<_>>()?;
    for k in keys {
        let name = k.str()?.to_string();
        if ["password", "passwd", "secret", "token", "key", "pwd"]
            .iter()
            .any(|s| name.contains(s))
        {
            copy.set_item(k, "********")?;
        }
    }
    Ok(copy)
}

/// `get_error_fingerprint` (frappe:frappe/utils/error.py:103-127).
fn fingerprint(py: Python<'_>, err: &PyErr) -> PyResult<Option<String>> {
    let bench = format!("{}/", bench_path(py)?);
    let mut parts = vec![err.get_type(py).name()?.to_string()];
    let walk = py
        .import("traceback")?
        .call_method1("walk_tb", (err.value(py).getattr("__traceback__")?,))?;
    for item in walk.try_iter()? {
        let (frame, lineno): (Bound<'_, PyAny>, i64) = item?.extract()?;
        let code = frame.getattr("f_code")?;
        let file: String = code.getattr("co_filename")?.extract()?;
        let name: String = code.getattr("co_name")?.extract()?;
        parts.push(format!("{}:{lineno}:{name}", file.replace(&bench, "")));
    }
    let hashlib = py.import("hashlib")?;
    let kw = [("usedforsecurity", false)].into_py_dict(py)?;
    let h = hashlib
        .getattr("sha1")?
        .call((parts.join("\n").into_bytes(),), Some(&kw))?;
    Ok(Some(h.call_method0("hexdigest")?.extract()?))
}

/// `frappe.log_error` called by app code (error.py:39-100), inside an `except` block.
#[pyfunction]
#[pyo3(signature = (title=None, message=None, reference_doctype=None, reference_name=None, *, defer_insert=false))]
fn log_error(
    py: Python<'_>,
    title: Option<String>,
    message: Option<String>,
    reference_doctype: Option<String>,
    reference_name: Option<String>,
    defer_insert: bool,
) -> PyResult<()> {
    if defer_insert {
        return Err(not_built("frappe.log_error(defer_insert=True)"));
    }
    if reference_doctype.is_some() || reference_name.is_some() {
        return Err(not_built("frappe.log_error with a reference document"));
    }
    let exc = py.import("sys")?.call_method0("exception")?;
    let err = if exc.is_none() {
        None
    } else {
        Some(PyErr::from_value(exc))
    };
    let (title, traceback) = match (title, message) {
        (Some(t), Some(m)) if t.contains('\n') => (Some(m), t),
        (t, Some(m)) => (t, m),
        (t, None) => (
            t,
            match &err {
                Some(e) => traceback_text(py, e)?,
                None => String::new(),
            },
        ),
    };
    match &err {
        Some(e) => insert_error_log(py, title.as_deref(), &traceback, e),
        None => Err(not_built("frappe.log_error outside an exception handler")),
    }
}

/// `start_worker` (background_jobs.py:409-450): a plain `rq.Worker` that forks a work-horse
/// per job, without the scheduler.
#[pyfunction]
#[pyo3(signature = (queue=None, quiet=false, burst=false))]
fn start_worker(py: Python<'_>, queue: Option<String>, quiet: bool, burst: bool) -> PyResult<()> {
    if std::env::var_os("FRAPPE_SENTRY_DSN").is_some() {
        return Err(not_built("Sentry in workers"));
    }
    let conn = redis_conn(py)?;
    let all = queues(py)?;
    let wanted: Vec<String> = match queue {
        Some(q) => q.split(',').map(|s| s.trim().to_string()).collect(),
        None => all.iter().map(|(n, _)| n.clone()).collect(),
    };
    let id = bench_id(py)?;
    let mut names = Vec::new();
    for q in &wanted {
        if let Err(msg) = core::validate_queue(q, &all) {
            return Err(throw(py, &msg));
        }
        names.push(core::queue_name(&id, q));
    }
    if std::env::var_os("CI").is_some() {
        return Err(not_built("workers under CI"));
    }
    // set_niceness (background_jobs.py:812-827).
    let nice = conf(py, "background_process_niceness")?;
    let inc: i64 = if nice.is_none() {
        10
    } else {
        frappe(py)?
            .getattr("utils")?
            .getattr("cint")?
            .call1((nice,))?
            .extract()?
    };
    py.import("os")?.call_method1("nice", (inc,))?;
    // json_logging (frappe:frappe/utils/logger.py:16).
    if std::env::var("FRAPPE_LOG_FORMAT").is_ok_and(|v| v == "json") {
        return Err(not_built("JSON logging of RQ"));
    }
    let rq = py.import("rq")?;
    let worker = rq
        .getattr("Worker")?
        .call((names,), Some(&[("connection", conn)].into_py_dict(py)?))?;
    let kw = PyDict::new(py);
    kw.set_item("logging_level", if quiet { "WARNING" } else { "INFO" })?;
    kw.set_item("burst", burst)?;
    kw.set_item("date_format", "%Y-%m-%d %H:%M:%S")?;
    kw.set_item("log_format", "%(asctime)s,%(msecs)03d %(message)s")?;
    kw.set_item(
        "dequeue_strategy",
        py.import("rq.worker")?
            .getattr("DequeueStrategy")?
            .getattr("DEFAULT")?,
    )?;
    kw.set_item("with_scheduler", false)?;
    worker.call_method("work", (), Some(&kw))?;
    Ok(())
}

/// `truncate_failed_registry` (background_jobs.py:830-842), RQ's failure callback.
#[pyfunction]
#[pyo3(signature = (job, connection, r#type=None, value=None, traceback=None))]
fn truncate_failed_registry(
    py: Python<'_>,
    job: Bound<'_, PyAny>,
    connection: Bound<'_, PyAny>,
    r#type: Option<Bound<'_, PyAny>>,
    value: Option<Bound<'_, PyAny>>,
    traceback: Option<Bound<'_, PyAny>>,
) -> PyResult<()> {
    let _ = (r#type, value, traceback);
    let f = frappe(py)?;
    let conf_obj = f
        .getattr("local")?
        .getattr_opt("conf")?
        .filter(|c| c.is_truthy().unwrap_or(false));
    let conf_obj = match conf_obj {
        Some(c) => c,
        None => {
            let site = job.getattr("kwargs")?.call_method1("get", ("site",))?;
            f.getattr("get_conf")?
                .call((), Some(&[("site", site)].into_py_dict(py)?))?
        }
    };
    let limit = conf_obj.call_method1("get", ("rq_failed_jobs_limit",))?;
    let limit: i64 = if limit.is_truthy()? {
        limit.extract()?
    } else {
        1000
    } - 1;
    let id = match conf_obj
        .call_method1("get", ("bench_id",))?
        .extract::<Option<String>>()?
    {
        Some(i) => i,
        None => core::bench_id(None, &bench_path(py)?),
    };
    let accessible: Vec<String> = queues(py)
        .unwrap_or_else(|_| core::queues_timeout(&[]))
        .iter()
        .map(|(n, _)| core::queue_name(&id, n))
        .collect();
    let rq = py.import("rq")?;
    let all = rq.getattr("Queue")?.call_method(
        "all",
        (),
        Some(&[("connection", &connection)].into_py_dict(py)?),
    )?;
    for q in all.try_iter()? {
        let q = q?;
        let name: String = q.getattr("name")?.extract()?;
        if !accessible.contains(&name) {
            continue;
        }
        let registry = q.getattr("failed_job_registry")?;
        let ids = registry.call_method0("get_job_ids")?;
        let over = ids.get_item(pyo3::types::PySlice::new(py, limit as isize, isize::MAX, 1))?;
        if !over.is_truthy()? {
            continue;
        }
        let kw = PyDict::new(py);
        kw.set_item("job_ids", &over)?;
        kw.set_item("connection", &connection)?;
        for j in rq
            .getattr("job")?
            .getattr("Job")?
            .call_method("fetch_many", (), Some(&kw))?
            .try_iter()?
        {
            let j = j?;
            if !j.is_none() {
                registry.call_method(
                    "remove",
                    (j,),
                    Some(&[("delete_job", true)].into_py_dict(py)?),
                )?;
            }
        }
    }
    Ok(())
}

pub fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_function(wrap_pyfunction!(enqueue, module)?)?;
    module.add_function(wrap_pyfunction!(execute_job, module)?)?;
    module.add_function(wrap_pyfunction!(log_error, module)?)?;
    module.add_function(wrap_pyfunction!(start_worker, module)?)?;
    module.add_function(wrap_pyfunction!(truncate_failed_registry, module)?)?;
    Ok(())
}
