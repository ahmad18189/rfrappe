//! `frappe._core`: the Rust core inside a CPython worker.
//!
//! A `Database` object that owns one connection's lease and transaction state (decision 0001,
//! ARC-01, ARC-04, DBQ-01), and the document lifecycle (decision 0002, M5) in `doc`, `delete`
//! and `site`.
//!
//! Rules this module keeps:
//! - Importing it does nothing but register types: no socket, thread or runtime.
//! - No lock is held while Python runs. State is touched in short critical
//!   sections that end before any call into the driver or a controller.
//! - The transitional Python driver does the wire I/O; Rust decides what may be sent.

use frappe_core::txn::{classify, QueryKind, TxnError, TxnState};
use pyo3::create_exception;
use pyo3::exceptions::{PyNotImplementedError, PyRuntimeError, PyValueError};
use pyo3::prelude::*;
use pyo3::types::{PyDict, PyList, PyTuple};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::{Arc, Mutex};

mod context;
mod delete;
mod doc;
mod pyval;
mod query;
mod site;

/// `TRANSACTION_DISABLED_MSG` (frappe:frappe/database/database.py:81-83).
const TRANSACTION_DISABLED_MSG: &str =
    "Commit/rollback are disabled during certain events. This command will
be ignored. Commit/Rollback from here WILL CAUSE very hard to debug problems with atomicity and
concurrent data update bugs.";

/// Work queued to run after the transaction commits (`frappe.db.after_commit`,
/// frappe:frappe/database/database.py:132,1245).
pub(crate) enum AfterCommit {
    /// `delete_dynamic_links(doctype, name)`: stock enqueues it as a job after the commit
    /// (frappe:frappe/model/delete_doc.py:209-224). RFrappe has no job queue yet and runs the
    /// same statements in-process, then commits as the job would
    /// (frappe:frappe/utils/background_jobs.py:393). The known difference of M5.
    DeleteDynamicLinks { doctype: String, name: String },
}

create_exception!(
    _core,
    InheritedConnectionError,
    PyRuntimeError,
    "A connection opened before fork() was used in the child process."
);
create_exception!(
    _core,
    ClosedConnectionError,
    PyRuntimeError,
    "The Database object has been closed."
);

/// Raise an exception class that lives in `frappe.exceptions`, so app code
/// catches the same class object it imported.
pub(crate) fn frappe_exception<'py, A>(py: Python<'py>, name: &str, args: A) -> PyErr
where
    A: pyo3::call::PyCallArgs<'py>,
{
    let built = py
        .import("frappe.exceptions")
        .and_then(|module| module.getattr(name))
        .and_then(|class| class.call1(args));
    match built {
        Ok(value) => PyErr::from_value(value),
        Err(err) => err,
    }
}

pub(crate) fn quote_identifier(name: &str) -> PyResult<String> {
    if name.is_empty() || name.contains(['`', '\0']) {
        return Err(PyValueError::new_err(format!(
            "invalid identifier {name:?}"
        )));
    }
    Ok(format!("`{name}`"))
}

fn check_savepoint(name: &str) -> PyResult<()> {
    if !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        Ok(())
    } else {
        Err(PyValueError::new_err(format!("invalid savepoint {name:?}")))
    }
}

/// An open driver connection, the process that opened it and its server-side id.
struct Link {
    handle: Py<PyAny>,
    pid: u32,
    id: u64,
}

/// One database connection and its transaction. `frappe.local.db` holds one of
/// these per context; a context may create a second one and rebind it.
///
/// Made from a connector, it opens no socket until the first query, as stock's `Database`
/// connects on first use (frappe:frappe/database/database.py:106-154, :267).
#[pyclass(frozen, module = "frappe._core")]
pub(crate) struct Database {
    link: Mutex<Option<Arc<Link>>>,
    connector: Option<Py<PyAny>>,
    state: Mutex<TxnState>,
    trace: Mutex<Vec<String>>,
    trace_on: AtomicBool,
    /// `_disable_transaction_control` (frappe:frappe/database/database.py:138): raised around
    /// doc_events handlers; while above 0, commit and rollback are refused with a warning.
    txn_control: AtomicI64,
    after_commit: Mutex<VecDeque<AfterCommit>>,
    after_commit_errors: Mutex<Vec<String>>,
}

/// `select connection_id()` on a raw driver connection, outside the transaction rules.
fn server_connection_id(py: Python<'_>, handle: &Bound<'_, PyAny>) -> PyResult<u64> {
    let cursor = handle.call_method0("cursor")?;
    let rows = fetch(py, &cursor, "select connection_id()", None, false);
    let closed = cursor.call_method0("close");
    let rows = rows?;
    closed?;
    rows.bind(py).get_item(0)?.get_item(0)?.extract()
}

impl Database {
    fn with_state<T>(&self, f: impl FnOnce(&mut TxnState) -> T) -> T {
        let mut guard = self
            .state
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        f(&mut guard)
    }

    fn current_link(&self) -> Option<Arc<Link>> {
        self.link
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .clone()
    }

    /// The open connection, opening it through the connector on first use. No lock is held
    /// while the connector runs; if two threads race, the first link stored wins and the other
    /// connection is closed.
    fn link(&self, py: Python<'_>) -> PyResult<Arc<Link>> {
        if let Some(link) = self.current_link() {
            return Ok(link);
        }
        if self.with_state(|state| state.is_closed()) {
            return Err(ClosedConnectionError::new_err(TxnError::Closed.to_string()));
        }
        let connector = self.connector.as_ref().ok_or_else(|| {
            PyRuntimeError::new_err("Database has neither a connection nor a connector")
        })?;
        let handle = connector.bind(py).call0()?;
        let id = server_connection_id(py, &handle)?;
        let link = Arc::new(Link {
            handle: handle.unbind(),
            pid: std::process::id(),
            id,
        });
        let mut slot = self
            .link
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        if let Some(existing) = slot.clone() {
            drop(slot);
            link.handle.bind(py).call_method0("close")?;
            return Ok(existing);
        }
        *slot = Some(link.clone());
        Ok(link)
    }

    /// Record one step of the ARC-01 trace, when tracing is on.
    pub(crate) fn note(&self, event: impl FnOnce() -> String) {
        if self.trace_on.load(Ordering::Relaxed) {
            let event = event();
            self.trace
                .lock()
                .unwrap_or_else(|poison| poison.into_inner())
                .push(event);
        }
    }

    pub(crate) fn add_after_commit(&self, work: AfterCommit) {
        self.after_commit
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .push_back(work);
    }

    fn next_after_commit(&self) -> Option<AfterCommit> {
        self.after_commit
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .pop_front()
    }

    pub(crate) fn raise_txn_control(&self) {
        let before = self.txn_control.fetch_add(1, Ordering::SeqCst);
        self.note(|| {
            format!(
                "[txn] rust:Database::raise_txn_control depth {before} -> {}: commit/rollback ignored",
                before + 1
            )
        });
    }

    pub(crate) fn lower_txn_control(&self) {
        let before = self.txn_control.fetch_sub(1, Ordering::SeqCst);
        self.note(|| {
            format!(
                "[txn] rust:Database::lower_txn_control depth {before} -> {}",
                before - 1
            )
        });
    }

    fn txn_control_raised(&self) -> bool {
        frappe_core::txn::transaction_control_disabled(self.txn_control.load(Ordering::SeqCst))
    }

    fn warn_disabled(py: Python<'_>) -> PyResult<()> {
        let category = py.get_type::<pyo3::exceptions::PyUserWarning>();
        PyErr::warn(
            py,
            &category,
            &std::ffi::CString::new(TRANSACTION_DISABLED_MSG)?,
            2,
        )
    }

    /// The only path to the wire. Checks process identity and transaction
    /// state first; an error from either means nothing was sent.
    pub(crate) fn execute<'py>(
        &self,
        py: Python<'py>,
        query: &str,
        values: Option<&Bound<'py, PyAny>>,
        as_dict: bool,
    ) -> PyResult<Py<PyAny>> {
        if self.with_state(|state| state.is_closed()) {
            return Err(ClosedConnectionError::new_err(TxnError::Closed.to_string()));
        }
        let link = self.link(py)?;
        if std::process::id() != link.pid {
            return Err(InheritedConnectionError::new_err(format!(
                "connection {} belongs to process {}",
                link.id, link.pid
            )));
        }
        let kind = classify(query);
        if !matches!(kind, QueryKind::Other) {
            let pending = self.with_state(|state| state.writes());
            self.note(|| {
                let head: String = query
                    .split_whitespace()
                    .take(4)
                    .collect::<Vec<_>>()
                    .join(" ");
                let state = match kind {
                    QueryKind::Write if pending == 0 => {
                        "first write: the transaction now has pending writes".to_string()
                    }
                    QueryKind::Write => format!("write {} of the transaction", pending + 1),
                    QueryKind::Commit => format!("ends the transaction, {pending} write(s) kept"),
                    QueryKind::Rollback if head.to_ascii_lowercase().starts_with("rollback to") => {
                        "partial rollback to a savepoint".to_string()
                    }
                    QueryKind::Rollback => {
                        format!("ends the transaction, {pending} write(s) discarded")
                    }
                    _ if head.to_ascii_lowercase().starts_with("start transaction") => {
                        "begins the next transaction".to_string()
                    }
                    _ => "implicit-commit statement".to_string(),
                };
                format!("[txn] rust:Database::execute {head}: {state}")
            });
        }
        self.with_state(|state| state.before_query(kind))
            .map_err(|err| match err {
                TxnError::ImplicitCommit => {
                    frappe_exception(py, "ImplicitCommitError", (err.to_string(), query))
                }
                TxnError::TooManyWrites => {
                    frappe_exception(py, "TooManyWritesError", (err.to_string(),))
                }
                TxnError::Closed => ClosedConnectionError::new_err(err.to_string()),
            })?;

        let cursor = link.handle.bind(py).call_method0("cursor")?;
        let result = fetch(py, &cursor, query, values, as_dict);
        let closed = cursor.call_method0("close");
        let rows = result?;
        closed?;
        Ok(rows)
    }

    fn commit_now(&self, py: Python<'_>) -> PyResult<()> {
        self.execute(py, "commit", None, false)?;
        self.execute(py, "start transaction", None, false)?;
        Ok(())
    }

    /// A failed after-commit job does not fail the caller's commit, which has already happened.
    /// Stock runs the job in a worker: on failure it rolls back, writes an Error Log and marks
    /// the job failed (frappe:frappe/utils/background_jobs.py:338-378), and retries a deadlock
    /// or lock timeout up to five times. RFrappe rolls the job's transaction back, logs the
    /// error with its traceback on the `frappe` Python logger at ERROR, and keeps it in
    /// `Database.after_commit_errors`. It writes no Error Log and does not retry.
    fn contain_after_commit_error(
        &self,
        py: Python<'_>,
        doctype: &str,
        name: &str,
        err: PyErr,
    ) -> PyResult<()> {
        self.execute(py, "rollback", None, false)?;
        self.execute(py, "start transaction", None, false)?;
        let message = format!("after-commit delete_dynamic_links for {doctype} {name} failed");
        self.note(|| format!("[txn] rust:Database::contain_after_commit_error {message}: {err}"));
        let kwargs = pyo3::types::PyDict::new(py);
        kwargs.set_item("exc_info", err.value(py))?;
        py.import("logging")?
            .call_method1("getLogger", ("frappe",))?
            .call_method("error", (message.as_str(),), Some(&kwargs))?;
        self.after_commit_errors
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .push(format!("{message}: {}", err.value(py).repr()?));
        Ok(())
    }
}

fn fetch<'py>(
    py: Python<'py>,
    cursor: &Bound<'py, PyAny>,
    query: &str,
    values: Option<&Bound<'py, PyAny>>,
    as_dict: bool,
) -> PyResult<Py<PyAny>> {
    cursor.call_method1("execute", (query, values))?;
    let description = cursor.getattr("description")?;
    if description.is_none() {
        return Ok(PyTuple::empty(py).into_any().unbind());
    }
    let rows = cursor.call_method0("fetchall")?;
    if !as_dict {
        return Ok(rows.unbind());
    }
    let mut names = Vec::new();
    for column in description.try_iter()? {
        names.push(column?.get_item(0)?);
    }
    let out = PyList::empty(py);
    for row in rows.try_iter()? {
        let record = PyDict::new(py);
        for (name, value) in names.iter().zip(row?.try_iter()?) {
            record.set_item(name, value?)?;
        }
        out.append(record)?;
    }
    Ok(out.into_any().unbind())
}

#[pymethods]
impl Database {
    /// Take ownership of an open driver connection, or keep `connector`, a callable returning
    /// one, to open on the first query.
    #[new]
    #[pyo3(signature = (conn=None, *, connector=None))]
    fn new(
        py: Python<'_>,
        conn: Option<Py<PyAny>>,
        connector: Option<Py<PyAny>>,
    ) -> PyResult<Self> {
        let link = match conn {
            Some(handle) => {
                let id = server_connection_id(py, handle.bind(py))?;
                Some(Arc::new(Link {
                    handle,
                    pid: std::process::id(),
                    id,
                }))
            }
            None if connector.is_some() => None,
            None => return Err(PyValueError::new_err("give a connection or a connector")),
        };
        Ok(Self {
            link: Mutex::new(link),
            connector,
            state: Mutex::new(TxnState::default()),
            trace: Mutex::new(Vec::new()),
            trace_on: AtomicBool::new(false),
            txn_control: AtomicI64::new(0),
            after_commit: Mutex::new(VecDeque::new()),
            after_commit_errors: Mutex::new(Vec::new()),
        })
    }

    /// Whether a connection has been opened yet.
    #[getter]
    fn connected(&self) -> bool {
        self.current_link().is_some()
    }

    #[pyo3(signature = (query, values=None, as_dict=false))]
    fn sql<'py>(
        &self,
        py: Python<'py>,
        query: &str,
        values: Option<&Bound<'py, PyAny>>,
        as_dict: bool,
    ) -> PyResult<Py<PyAny>> {
        self.execute(py, query, values, as_dict)
    }

    /// `COMMIT`, open the next transaction, then run the work queued for after the commit
    /// (database.py:1225-1245, non-chained form). Refused with stock's warning while the
    /// transaction-control depth is raised (:1229-1231).
    pub(crate) fn commit(&self, py: Python<'_>) -> PyResult<()> {
        if self.txn_control_raised() {
            self.note(|| {
                "[txn] rust:Database::commit ignored: transaction control is disabled".into()
            });
            return Self::warn_disabled(py);
        }
        self.commit_now(py)?;
        // The work queued for after the commit, one item at a time with no lock held while it
        // runs (ARC-04), each in a transaction of its own as stock's job is.
        while let Some(work) = self.next_after_commit() {
            match work {
                AfterCommit::DeleteDynamicLinks { doctype, name } => {
                    self.note(|| {
                        format!("[txn] rust:Database::commit runs after_commit delete_dynamic_links {doctype} {name}")
                    });
                    let done = delete::delete_dynamic_links(py, self, &doctype, &name)
                        .and_then(|()| self.commit_now(py));
                    if let Err(err) = done {
                        self.contain_after_commit_error(py, &doctype, &name, err)?;
                    }
                }
            }
        }
        Ok(())
    }

    /// The after-commit work that failed since this connection was made (see
    /// `contain_after_commit_error`).
    #[getter]
    fn after_commit_errors(&self) -> Vec<String> {
        self.after_commit_errors
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .clone()
    }

    #[pyo3(signature = (*, save_point=None))]
    pub(crate) fn rollback(&self, py: Python<'_>, save_point: Option<&str>) -> PyResult<()> {
        match save_point {
            Some(name) => {
                check_savepoint(name)?;
                self.execute(py, &format!("rollback to savepoint {name}"), None, false)?;
            }
            None if self.txn_control_raised() => {
                self.note(|| {
                    "[txn] rust:Database::rollback ignored: transaction control is disabled".into()
                });
                return Self::warn_disabled(py);
            }
            None => {
                self.after_commit
                    .lock()
                    .unwrap_or_else(|poison| poison.into_inner())
                    .clear();
                self.execute(py, "rollback", None, false)?;
                self.execute(py, "start transaction", None, false)?;
            }
        }
        Ok(())
    }

    #[getter(_disable_transaction_control)]
    fn get_txn_control(&self) -> i64 {
        self.txn_control.load(Ordering::SeqCst)
    }

    #[setter(_disable_transaction_control)]
    fn set_txn_control(&self, value: i64) {
        self.txn_control.store(value, Ordering::SeqCst);
    }

    /// `frappe.db.exists(doctype, name_or_filters)` (database.py:1180-1210): the name, or None.
    #[pyo3(signature = (doctype, dn=None, cache=false))]
    fn exists<'py>(
        &self,
        py: Python<'py>,
        doctype: &str,
        dn: Option<Bound<'py, PyAny>>,
        cache: bool,
    ) -> PyResult<Bound<'py, PyAny>> {
        let _ = cache;
        let ctx = site::Ctx::new(py)?;
        let filters = match dn {
            Some(f) => f,
            None => {
                return Err(PyNotImplementedError::new_err(
                    "frappe.db.exists for a Single DocType",
                ))
            }
        };
        let name = pyo3::types::PyString::new(py, "name").into_any();
        query::get_value(
            &ctx,
            doctype,
            Some(&filters),
            Some(&name),
            false,
            false,
            None,
        )
    }

    /// `frappe.db.get_value` for plain tables (database.py:465-560).
    #[pyo3(signature = (doctype, filters=None, fieldname=None, ignore=None, as_dict=false, debug=false,
        order_by=None, cache=false, for_update=false, *, run=true, pluck=false, distinct=false, skip_locked=false, wait=true))]
    #[allow(clippy::too_many_arguments)]
    fn get_value<'py>(
        &self,
        py: Python<'py>,
        doctype: &str,
        filters: Option<Bound<'py, PyAny>>,
        fieldname: Option<Bound<'py, PyAny>>,
        ignore: Option<Bound<'py, PyAny>>,
        as_dict: bool,
        debug: bool,
        order_by: Option<String>,
        cache: bool,
        for_update: bool,
        run: bool,
        pluck: bool,
        distinct: bool,
        skip_locked: bool,
        wait: bool,
    ) -> PyResult<Bound<'py, PyAny>> {
        let _ = (ignore, debug, cache);
        if !run || pluck || distinct || skip_locked || !wait {
            return Err(PyNotImplementedError::new_err(
                "frappe.db.get_value with run, pluck, distinct, skip_locked or wait is not built in RFrappe yet",
            ));
        }
        let ctx = site::Ctx::new(py)?;
        query::get_value(
            &ctx,
            doctype,
            filters.as_ref(),
            fieldname.as_ref(),
            as_dict,
            for_update,
            order_by.as_deref(),
        )
    }

    /// `frappe.db.table_exists(doctype)` (database.py:1270-1280).
    #[pyo3(signature = (doctype, cached=true))]
    fn table_exists(&self, py: Python<'_>, doctype: &str, cached: bool) -> PyResult<bool> {
        let _ = cached;
        let ctx = site::Ctx::new(py)?;
        let table = if doctype.starts_with("__") {
            doctype.to_string()
        } else {
            format!("tab{doctype}")
        };
        ctx.table_exists(&table)
    }

    fn savepoint(&self, py: Python<'_>, save_point: &str) -> PyResult<()> {
        check_savepoint(save_point)?;
        self.execute(py, &format!("savepoint {save_point}"), None, false)?;
        Ok(())
    }

    /// Close the driver connection. In a forked child the inherited socket is
    /// left alone, so the parent's session is not disturbed.
    fn close(&self, py: Python<'_>) -> PyResult<()> {
        let was_closed = self.with_state(|state| {
            let was_closed = state.is_closed();
            state.close();
            was_closed
        });
        if let Some(link) = self.current_link() {
            if !was_closed && std::process::id() == link.pid {
                link.handle.bind(py).call_method0("close")?;
            }
        }
        Ok(())
    }

    /// Ask the server for the connection id through the Rust path (DBQ-01 probe).
    fn rust_connection_id(&self, py: Python<'_>) -> PyResult<u64> {
        self.execute(py, "select connection_id()", None, false)?
            .bind(py)
            .get_item(0)?
            .get_item(0)?
            .extract()
    }

    #[getter]
    fn connection_id(&self, py: Python<'_>) -> PyResult<u64> {
        Ok(self.link(py)?.id)
    }

    #[getter]
    fn pid(&self, py: Python<'_>) -> PyResult<u32> {
        Ok(self.link(py)?.pid)
    }

    #[getter]
    fn transaction_writes(&self) -> u64 {
        self.with_state(|state| state.writes())
    }

    #[getter]
    fn commits(&self) -> u64 {
        self.with_state(|state| state.commits())
    }

    #[getter]
    fn rollbacks(&self) -> u64 {
        self.with_state(|state| state.rollbacks())
    }

    /// Ordered record of Rust steps and Python callbacks (ARC-01 trace).
    fn trace(&self) -> Vec<String> {
        self.trace
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .clone()
    }

    fn clear_trace(&self) {
        self.trace
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .clear();
    }

    /// Turn the ARC-01 trace on or off; it starts off, so a long run does not grow it.
    fn set_trace(&self, on: bool) {
        self.trace_on.store(on, Ordering::Relaxed);
    }
}

/// The `Database` bound to the current Python context (`frappe.local.db`).
pub(crate) fn current_db<'py>(py: Python<'py>) -> PyResult<Bound<'py, Database>> {
    let not_connected =
        || PyRuntimeError::new_err("no database in this context; call frappe.connect() first");
    py.import("frappe")?
        .getattr("local")?
        .getattr("db")
        .map_err(|_| not_connected())?
        .cast_into::<Database>()
        .map_err(|_| not_connected())
}

/// Whether `err` is MariaDB's error `code` from either driver.
///
/// mysqlclient and PyMySQL both expose their error classes on the connection (the DB-API
/// optional extension), so the class is read from the connection in use rather than from a
/// named driver.
pub(crate) fn is_db_error(
    py: Python<'_>,
    db: &Database,
    err: &PyErr,
    class: &str,
    code: i64,
) -> bool {
    let Some(link) = db.current_link() else {
        return false;
    };
    let Ok(cls) = link.handle.bind(py).getattr(class) else {
        return false;
    };
    err.is_instance(py, &cls)
        && err
            .value(py)
            .getattr("args")
            .and_then(|args| args.get_item(0))
            .and_then(|c| c.extract::<i64>())
            .is_ok_and(|c| c == code)
}

#[pymodule]
fn _core(module: &Bound<'_, PyModule>) -> PyResult<()> {
    let py = module.py();
    module.add_class::<Database>()?;
    module.add(
        "InheritedConnectionError",
        py.get_type::<InheritedConnectionError>(),
    )?;
    module.add(
        "ClosedConnectionError",
        py.get_type::<ClosedConnectionError>(),
    )?;
    module.add(
        "IMPLEMENTATION_VERSION",
        frappe_core::IMPLEMENTATION_VERSION,
    )?;
    context::register(module)?;
    doc::register(module)?;
    site::register(module)?;
    delete::register(module)?;
    query::register(module)?;
    Ok(())
}
