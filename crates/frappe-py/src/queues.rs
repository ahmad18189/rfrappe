//! BOT-03 batch 1b: the parts of `frappe.utils.background_jobs` that name, open and read the job
//! queues (frappe:frappe/utils/background_jobs.py:101-121, 594-763, 777-862). Jobs, queues,
//! workers and their states are the stock RQ library's; this decides which of them, under which
//! names. A function stock calls by its module-level name is looked up on the Python module, so a
//! replaced attribute is called as in stock.
//!
//! Not built, and failing visibly: RQ authentication (`use_rq_auth`, `RQ_ADMIN_PASSWORD`) and a
//! Redis Sentinel queue (`redis_queue_sentinel_enabled`).

use crate::desk_assign::{mattr, none, o, throw};
use crate::imports::Modules;
use crate::utils::{frappe, kw, local, not_built, pystr, s, R};
use pyo3::prelude::*;
use pyo3::types::{PyDict, PyList, PyString, PyTuple};

pub(crate) const JOBS: &str = "frappe.utils.background_jobs";

/// A function of the Python module, called by name.
pub(crate) fn sibling<'py>(py: Python<'py>, name: &str) -> R<'py> {
    mattr(py, JOBS, name)
}

fn is_error(py: Python<'_>, e: &PyErr, module: &str, class: &str) -> PyResult<bool> {
    Ok(e.is_instance(py, &mattr(py, module, class)?))
}

fn conf(py: Python<'_>) -> R<'_> {
    frappe(py)?.getattr("get_conf")?.call0()
}

fn conf_get<'py>(py: Python<'py>, key: &str) -> R<'py> {
    conf(py)?.call_method1("get", (key,))
}

/// `get_bench_path` (frappe:frappe/utils/__init__.py:656-659).
#[pyfunction]
pub(crate) fn utils_get_bench_path(py: Python<'_>) -> PyResult<String> {
    if let Some(root) = std::env::var("FRAPPE_BENCH_ROOT")
        .ok()
        .filter(|r| !r.is_empty())
    {
        return Ok(root);
    }
    let os_path = py.module("os.path")?;
    let file = frappe(py)?.getattr("__file__")?;
    let joined = os_path.call_method1(
        "join",
        (os_path.call_method1("dirname", (file,))?, "..", "..", ".."),
    )?;
    os_path.call_method1("realpath", (joined,))?.extract()
}

/// `get_bench_id` (frappe:frappe/utils/__init__.py:662-663).
#[pyfunction]
pub(crate) fn utils_get_bench_id(py: Python<'_>) -> R<'_> {
    let path = mattr(py, "frappe.utils", "get_bench_path")?.call0()?;
    let default = path
        .call_method1("strip", ("/",))?
        .call_method1("replace", ("/", "-"))?;
    conf(py)?.call_method1("get", ("bench_id", default))
}

/// `get_queues_timeout` (background_jobs.py:101-121): RQ serves the queues in this order. The
/// `@lru_cache` is the Python adapter's.
#[pyfunction]
fn jobs_get_queues_timeout(py: Python<'_>) -> PyResult<Bound<'_, PyDict>> {
    let custom = conf(py)?.call_method1("get", ("workers", PyDict::new(py)))?;
    let queues = PyDict::new(py);
    for (name, timeout) in frappe_core::serve::queues_timeout(&[]) {
        queues.set_item(name, timeout)?;
    }
    for item in custom.call_method0("items")?.try_iter()? {
        let item = item?;
        let timeout = item.get_item(1)?.call_method1("get", ("timeout", 300))?;
        queues.set_item(item.get_item(0)?, timeout)?;
    }
    Ok(queues)
}

/// `generate_qname` (background_jobs.py:750-757).
#[pyfunction]
fn jobs_generate_qname(py: Python<'_>, qtype: Bound<'_, PyAny>) -> PyResult<String> {
    let qtype = if qtype.is_instance_of::<PyList>() {
        s(py, ",").call_method1("join", (qtype,))?
    } else {
        qtype
    };
    let bench = mattr(py, JOBS, "get_bench_id")?.call0()?;
    Ok(format!("{}:{}", pystr(&bench)?, pystr(&qtype)?))
}

fn queue_names<'py>(py: Python<'py>) -> PyResult<Bound<'py, PyList>> {
    sibling(py, "get_queues_timeout")?
        .call0()?
        .try_iter()?
        .try_fold(PyList::empty(py), |list, name| {
            list.append(name?)?;
            Ok(list)
        })
}

/// `validate_queue` (background_jobs.py:675-687).
#[pyfunction]
#[pyo3(signature = (queue, default_queue_list=None))]
fn jobs_validate_queue<'py>(
    py: Python<'py>,
    queue: Bound<'py, PyAny>,
    default_queue_list: Option<Bound<'py, PyAny>>,
) -> PyResult<()> {
    let known = match default_queue_list {
        Some(l) if l.is_truthy()? => l,
        _ => queue_names(py)?.into_any(),
    };
    if known.contains(&queue)? {
        return Ok(());
    }
    let msg = crate::desk_assign::tr(py, "Queue should be one of {0}")?
        .call_method1("format", (s(py, ", ").call_method1("join", (known,))?,))?;
    Err(throw(py, &msg, None, None))
}

/// `get_queue_list` (background_jobs.py:622-633).
#[pyfunction]
#[pyo3(signature = (queue_list=None, build_queue_name=None))]
fn jobs_get_queue_list<'py>(
    py: Python<'py>,
    queue_list: Option<Bound<'py, PyAny>>,
    build_queue_name: Option<Bound<'py, PyAny>>,
) -> R<'py> {
    let default = queue_names(py)?;
    let list = match queue_list {
        Some(l) if l.is_truthy()? => {
            let l = if l.is_instance_of::<PyString>() {
                PyList::new(py, [l])?.into_any()
            } else {
                l
            };
            for queue in l.try_iter()? {
                sibling(py, "validate_queue")?.call1((queue?, &default))?;
            }
            l
        }
        _ => default.into_any(),
    };
    if !crate::utils::truthy_or(&build_queue_name, false)? {
        return Ok(list);
    }
    let names = PyList::empty(py);
    for qtype in list.try_iter()? {
        names.append(sibling(py, "generate_qname")?.call1((qtype?,))?)?;
    }
    Ok(names.into_any())
}

/// `RedisQueue.get_connection()` with no credentials (frappe:frappe/utils/redis_queue.py:18-37):
/// a new client of `redis_queue`, pinged.
fn connect(py: Python<'_>) -> R<'_> {
    let conf = mattr(py, "frappe.config", "get_site_config")?.call0()?;
    if conf
        .call_method1("get", ("redis_queue_sentinel_enabled",))?
        .is_truthy()?
    {
        return Err(not_built(
            "a Redis Sentinel queue (redis_queue_sentinel_enabled)",
            "frappe:frappe/utils/redis_queue.py:21-34",
        ));
    }
    let url = conf.call_method1("get", ("redis_queue",))?;
    let none = none(py);
    let conn = mattr(py, "redis", "from_url")?.call(
        (url,),
        Some(&kw(py, &[("username", none.clone()), ("password", none)])?),
    )?;
    conn.call_method0("ping")?;
    Ok(conn)
}

/// `get_redis_connection_without_auth` (background_jobs.py:736-741): one client per process.
#[pyfunction]
fn jobs_get_redis_connection_without_auth(py: Python<'_>) -> R<'_> {
    let module = py.module(JOBS)?;
    let existing = module.getattr("_redis_queue_conn")?;
    if !existing.is_none() {
        return Ok(existing);
    }
    let conn = connect(py)?;
    module.setattr("_redis_queue_conn", &conn)?;
    Ok(conn)
}

/// The body of `get_redis_conn` (background_jobs.py:696-733), one attempt.
fn redis_conn_once<'py>(py: Python<'py>) -> R<'py> {
    if !conf_get(py, "redis_queue")?.is_truthy()? {
        return Err(pyo3::exceptions::PyException::new_err(
            "redis_queue missing in common_site_config.json",
        ));
    }
    if conf_get(py, "use_rq_auth")?.is_truthy()? {
        return Err(not_built(
            "RQ authentication (use_rq_auth)",
            "frappe:frappe/utils/background_jobs.py:704-710",
        ));
    }
    if std::env::var("RQ_ADMIN_PASWORD").is_ok_and(|p| !p.is_empty()) {
        return Err(not_built(
            "the RQ admin password (RQ_ADMIN_PASWORD)",
            "frappe:frappe/utils/background_jobs.py:712-714",
        ));
    }
    sibling(py, "get_redis_connection_without_auth")?
        .call0()
        .inspect_err(|e| {
            // background_jobs.py:721-733: both messages go to stdout, in red.
            let text = || -> PyResult<String> {
                Ok(
                    if is_error(py, e, "redis.exceptions", "AuthenticationError")? {
                        "Wrong credentials used for default user. You can reset credentials using \
                     `bench create-rq-users` CLI and restart the server"
                            .into()
                    } else {
                        format!(
                            "Please make sure that Redis Queue runs @ {}. Redis reported error: {}",
                            pystr(&conf_get(py, "redis_queue")?)?,
                            pystr(e.value(py))?
                        )
                    },
                )
            };
            if let Ok(text) = text() {
                let _ = py
                    .module("builtins")
                    .and_then(|b| b.call_method1("print", (format!("\x1b[91m{text}\x1b[0m"),)));
            }
        })
}

/// `get_redis_conn` (background_jobs.py:690-733): five attempts, one second apart, while Redis
/// is loading or unreachable (stock's tenacity `@retry`), then the last error itself.
#[pyfunction]
#[pyo3(signature = (username=None, password=None))]
fn jobs_get_redis_conn<'py>(
    py: Python<'py>,
    username: Option<Bound<'py, PyAny>>,
    password: Option<Bound<'py, PyAny>>,
) -> R<'py> {
    // Used only with use_rq_auth, which is not built (:704-707).
    let _ = (username, password);
    let mut attempt = 1;
    loop {
        match redis_conn_once(py) {
            Ok(conn) => return Ok(conn),
            Err(e)
                if attempt < 5
                    && (is_error(py, &e, "redis.exceptions", "ConnectionError")?
                        || is_error(py, &e, "redis.exceptions", "BusyLoadingError")?) =>
            {
                attempt += 1;
                py.module("time")?.call_method1("sleep", (1,))?;
            }
            Err(e) => return Err(e),
        }
    }
}

/// `get_queue` (background_jobs.py:663-672).
#[pyfunction]
#[pyo3(signature = (qtype, is_async=None))]
fn jobs_get_queue<'py>(
    py: Python<'py>,
    qtype: Bound<'py, PyAny>,
    is_async: Option<Bound<'py, PyAny>>,
) -> R<'py> {
    sibling(py, "validate_queue")?.call1((&qtype,))?;
    let name = sibling(py, "generate_qname")?.call1((qtype,))?;
    let kwargs = PyDict::new(py);
    kwargs.set_item("connection", sibling(py, "get_redis_conn")?.call0()?)?;
    match is_async {
        Some(v) => kwargs.set_item("is_async", v)?,
        None => kwargs.set_item("is_async", true)?,
    }
    mattr(py, "rq", "Queue")?.call((name,), Some(&kwargs))
}

/// `get_queues` (background_jobs.py:744-747): the bench's own queues among all of RQ's.
#[pyfunction]
#[pyo3(signature = (connection=None))]
fn jobs_get_queues<'py>(
    py: Python<'py>,
    connection: Option<Bound<'py, PyAny>>,
) -> PyResult<Bound<'py, PyList>> {
    let connection = match connection {
        Some(c) if c.is_truthy()? => c,
        _ => sibling(py, "get_redis_conn")?.call0()?,
    };
    let all = mattr(py, "rq", "Queue")?.call_method(
        "all",
        (),
        Some(&kw(py, &[("connection", connection)])?),
    )?;
    let out = PyList::empty(py);
    for q in all.try_iter()? {
        let q = q?;
        if sibling(py, "is_queue_accessible")?
            .call1((&q,))?
            .is_truthy()?
        {
            out.append(q)?;
        }
    }
    Ok(out)
}

/// `is_queue_accessible` (background_jobs.py:760-763).
#[pyfunction]
fn jobs_is_queue_accessible(py: Python<'_>, qobj: Bound<'_, PyAny>) -> PyResult<bool> {
    let name = qobj.getattr("name")?;
    let mut found = false;
    for q in queue_names(py)?.iter() {
        found |= sibling(py, "generate_qname")?.call1((q,))?.eq(&name)?;
    }
    Ok(found)
}

/// `get_workers` (background_jobs.py:636-641).
#[pyfunction]
#[pyo3(signature = (queue=None))]
fn jobs_get_workers<'py>(py: Python<'py>, queue: Option<Bound<'py, PyAny>>) -> R<'py> {
    let worker = mattr(py, "rq", "Worker")?;
    match queue {
        // Queue defines no truth value, so any Queue is true.
        Some(q) if q.is_truthy()? => worker.call_method("all", (), Some(&kw(py, &[("queue", q)])?)),
        _ => worker.call_method1("all", (sibling(py, "get_redis_conn")?.call0()?,)),
    }
}

/// `get_running_jobs_in_queue` (background_jobs.py:644-652).
#[pyfunction]
fn jobs_get_running_jobs_in_queue<'py>(
    py: Python<'py>,
    queue: Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyList>> {
    let jobs = PyList::empty(py);
    for worker in sibling(py, "get_workers")?.call1((queue,))?.try_iter()? {
        let job = worker?.call_method0("get_current_job")?;
        if job.is_truthy()? {
            jobs.append(job)?;
        }
    }
    Ok(jobs)
}

/// `get_queue_args` (background_jobs.py:655-660): the arguments `enqueue` stored on the job.
#[pyfunction]
fn jobs_get_queue_args<'py>(py: Python<'py>, job: Bound<'py, PyAny>) -> R<'py> {
    match job.getattr("kwargs") {
        Err(e) if is_error(py, &e, "rq.exceptions", "DeserializationError")? => {
            Ok(PyDict::new(py).into_any())
        }
        other => other,
    }
}

/// `get_jobs` (background_jobs.py:594-619): the queued and running jobs' `key`, per site.
#[pyfunction]
#[pyo3(signature = (site, queue, key))]
fn jobs_get_jobs<'py>(
    py: Python<'py>,
    site: Bound<'py, PyAny>,
    queue: Bound<'py, PyAny>,
    key: Bound<'py, PyAny>,
) -> R<'py> {
    let per_site = mattr(py, "collections", "defaultdict")?.call1((py.get_type::<PyList>(),))?;
    for name in sibling(py, "get_queue_list")?.call1((queue,))?.try_iter()? {
        let q = sibling(py, "get_queue")?.call1((name?,))?;
        let running = sibling(py, "get_running_jobs_in_queue")?.call1((&q,))?;
        for job in q.getattr("jobs")?.add(running)?.try_iter()? {
            let job = job?;
            let args = sibling(py, "get_queue_args")?.call1((&job,))?;
            if !args.is_truthy()? {
                continue;
            }
            if !args.call_method1("get", ("site",))?.is_truthy()? {
                mattr(py, "builtins", "print")?
                    .call1(("No site found in job", job.getattr("__dict__")?))?;
                continue;
            }
            let args = job.getattr("kwargs")?;
            let job_site = args.get_item("site")?;
            if !(job_site.eq(&site)? || site.is_none()) {
                continue;
            }
            let value = if args.contains(&key)? {
                args.get_item(&key)?
            } else {
                // Optional keyword arguments are stored in the `kwargs` of `kwargs`.
                let inner = args.call_method1("get", ("kwargs", PyDict::new(py)))?;
                if !inner.contains(&key)? {
                    continue;
                }
                args.get_item("kwargs")?.get_item(&key)?
            };
            per_site
                .get_item(job_site)?
                .call_method1("append", (value,))?;
        }
    }
    Ok(per_site)
}

/// `create_job_id` (background_jobs.py:777-789).
#[pyfunction]
#[pyo3(signature = (job_id=None))]
fn jobs_create_job_id<'py>(py: Python<'py>, job_id: Option<Bound<'py, PyAny>>) -> PyResult<String> {
    let id = match job_id {
        Some(j) if j.is_truthy()? => j.call_method1("replace", (":", "|"))?,
        _ => mattr(py, "uuid", "uuid4")?.call0()?.str()?.into_any(),
    };
    Ok(format!(
        "{}||{}",
        pystr(&local(py)?.getattr("site")?)?,
        pystr(&id)?
    ))
}

/// `get_job` (background_jobs.py:802-806).
#[pyfunction]
fn jobs_get_job<'py>(py: Python<'py>, job_id: Bound<'py, PyAny>) -> R<'py> {
    let fetch = || -> R<'py> {
        let id = sibling(py, "create_job_id")?.call1((job_id,))?;
        let conn = sibling(py, "get_redis_conn")?.call0()?;
        mattr(py, "rq.job", "Job")?.call_method(
            "fetch",
            (id,),
            Some(&kw(py, &[("connection", conn)])?),
        )
    };
    match fetch() {
        Err(e)
            if is_error(py, &e, "rq.exceptions", "NoSuchJobError")?
                || is_error(py, &e, "rq.exceptions", "InvalidJobOperation")? =>
        {
            Ok(none(py))
        }
        other => other,
    }
}

/// `job.get_status(refresh=False)`.
fn status<'py>(py: Python<'py>, job: &Bound<'py, PyAny>) -> R<'py> {
    job.call_method(
        "get_status",
        (),
        Some(&kw(py, &[("refresh", o(py, false)?)])?),
    )
}

/// Whether the status is one of a job still to finish: `(JobStatus.QUEUED, JobStatus.STARTED)`.
fn pending(py: Python<'_>, status: &Bound<'_, PyAny>) -> PyResult<bool> {
    let states = mattr(py, "rq.job", "JobStatus")?;
    PyTuple::new(py, [states.getattr("QUEUED")?, states.getattr("STARTED")?])?.contains(status)
}

/// `get_job_status` (background_jobs.py:796-799).
#[pyfunction]
fn jobs_get_job_status<'py>(py: Python<'py>, job_id: Bound<'py, PyAny>) -> R<'py> {
    let job = sibling(py, "get_job")?.call1((job_id,))?;
    if job.is_truthy()? {
        return status(py, &job);
    }
    Ok(none(py))
}

/// `is_job_enqueued` (background_jobs.py:792-793).
#[pyfunction]
fn jobs_is_job_enqueued(py: Python<'_>, job_id: Bound<'_, PyAny>) -> PyResult<bool> {
    let status = sibling(py, "get_job_status")?.call1((job_id,))?;
    pending(py, &status)
}

/// `enqueue(deduplicate=True)` (background_jobs.py:167-179): true when the job is already queued
/// or started, so it is not queued again; a finished or failed one is deleted first
/// (https://github.com/rq/rq/issues/793).
pub(crate) fn deduplicated(py: Python<'_>, job_id: &Bound<'_, PyAny>) -> PyResult<bool> {
    if !job_id.is_truthy()? {
        // stock's spelling
        let msg = crate::desk_assign::tr(py, "`job_id` paramater is required for deduplication.")?;
        return Err(throw(py, &msg, None, None));
    }
    let job = sibling(py, "get_job")?.call1((job_id,))?;
    if !job.is_truthy()? {
        return Ok(false);
    }
    if pending(py, &status(py, &job)?)? {
        let msg = format!(
            "Not queueing job {} because it is in queue already",
            pystr(&job.getattr("id")?)?
        );
        frappe(py)?
            .getattr("logger")?
            .call0()?
            .call_method1("error", (msg,))?;
        return Ok(true);
    }
    job.call_method0("delete")?;
    Ok(false)
}

/// `_check_queue_size` (background_jobs.py:845-862).
#[pyfunction]
fn jobs_check_queue_size(py: Python<'_>, q: Bound<'_, PyAny>) -> PyResult<()> {
    let f = frappe(py)?;
    let cint = f.getattr("cint")?;
    let conf_max: i64 = cint
        .call1((f.getattr("conf")?.getattr("max_queued_jobs")?,))?
        .extract()?;
    let sites: i64 = sibling(py, "_site_count")?.call0()?.extract()?;
    let max = if conf_max == 0 {
        frappe_core::serve::MAX_QUEUED_JOBS
    } else {
        conf_max
    } + sites * 50;
    let count: i64 = cint.call1((q.getattr("count")?,))?.extract()?;
    if count < max {
        return Ok(());
    }
    let tr = |t: &str| crate::desk_assign::tr(py, t);
    let kwargs = PyDict::new(py);
    kwargs.set_item("title", tr("Queue Overloaded")?)?;
    kwargs.set_item("exc", f.getattr("QueueOverloaded")?)?;
    let may_read = f
        .getattr("has_permission")?
        .call1(("System Health Report",))?
        .is_truthy()?;
    let action = if may_read {
        let action = PyDict::new(py);
        action.set_item("label", "Monitor System Health")?;
        action.set_item("client_action", "frappe.set_route")?;
        action.set_item("args", ["Form", "System Health Report"])?;
        action.into_any()
    } else {
        none(py)
    };
    kwargs.set_item("primary_action", action)?;
    let msg = tr("Too many queued background jobs ({0}). Please retry after some time.")?
        .call_method1("format", (max,))?;
    f.getattr("throw")?.call((msg,), Some(&kwargs))?;
    Ok(())
}

pub(crate) fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(utils_get_bench_path, m)?)?;
    m.add_function(wrap_pyfunction!(utils_get_bench_id, m)?)?;
    m.add_function(wrap_pyfunction!(jobs_get_queues_timeout, m)?)?;
    m.add_function(wrap_pyfunction!(jobs_generate_qname, m)?)?;
    m.add_function(wrap_pyfunction!(jobs_validate_queue, m)?)?;
    m.add_function(wrap_pyfunction!(jobs_get_queue_list, m)?)?;
    m.add_function(wrap_pyfunction!(jobs_get_redis_connection_without_auth, m)?)?;
    m.add_function(wrap_pyfunction!(jobs_get_redis_conn, m)?)?;
    m.add_function(wrap_pyfunction!(jobs_get_queue, m)?)?;
    m.add_function(wrap_pyfunction!(jobs_get_queues, m)?)?;
    m.add_function(wrap_pyfunction!(jobs_is_queue_accessible, m)?)?;
    m.add_function(wrap_pyfunction!(jobs_get_workers, m)?)?;
    m.add_function(wrap_pyfunction!(jobs_get_running_jobs_in_queue, m)?)?;
    m.add_function(wrap_pyfunction!(jobs_get_queue_args, m)?)?;
    m.add_function(wrap_pyfunction!(jobs_get_jobs, m)?)?;
    m.add_function(wrap_pyfunction!(jobs_create_job_id, m)?)?;
    m.add_function(wrap_pyfunction!(jobs_get_job, m)?)?;
    m.add_function(wrap_pyfunction!(jobs_get_job_status, m)?)?;
    m.add_function(wrap_pyfunction!(jobs_is_job_enqueued, m)?)?;
    m.add_function(wrap_pyfunction!(jobs_check_queue_size, m)?)?;
    Ok(())
}
