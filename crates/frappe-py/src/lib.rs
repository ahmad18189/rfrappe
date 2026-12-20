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
use pyo3::IntoPyObjectExt;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex};

mod cache;
mod context;
mod delete;
mod doc;
mod jobs;
mod pyval;
mod query;
mod serve;
mod site;
mod trace;
mod translate;
mod utils;
mod utils_date;

/// `TRANSACTION_DISABLED_MSG` (frappe:frappe/database/database.py:81-83).
const TRANSACTION_DISABLED_MSG: &str =
    "Commit/rollback are disabled during certain events. This command will
be ignored. Commit/Rollback from here WILL CAUSE very hard to debug problems with atomicity and
concurrent data update bugs.";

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
    /// `_disable_transaction_control` (frappe:frappe/database/database.py:138): raised around
    /// doc_events handlers; while above 0, commit and rollback are refused with a warning.
    txn_control: AtomicI64,
    after_commit_errors: Mutex<Vec<String>>,
    /// `before_commit`, `after_commit`, `before_rollback`, `after_rollback`
    /// (frappe:frappe/database/database.py:131-134): app callbacks, run by `commit`/`rollback`.
    callbacks: [Py<serve::CallbackManager>; 4],
    /// `value_cache` (frappe:frappe/database/database.py:127): `get_value(..., cache=True)`
    /// results of this transaction, keyed by (doctype, name, fieldname, as_dict); emptied by
    /// commit and rollback (:1244, 1265, 1274, 1279).
    value_cache: Py<PyDict>,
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

    /// Record one step of the ARC-01 trace (`trace`), when this thread is recording.
    pub(crate) fn note(&self, event: impl FnOnce() -> String) {
        trace::note(event)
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

    /// `commit and chain` (frappe:frappe/database/database.py:1238-1239).
    fn commit_chained(&self, py: Python<'_>) -> PyResult<()> {
        self.execute(py, "commit and chain", None, false)?;
        Ok(())
    }

    fn callback(&self, py: Python<'_>, which: usize) -> Py<serve::CallbackManager> {
        self.callbacks[which].clone_ref(py)
    }

    /// `run_after_transaction_callbacks` (database.py:1247-1259): each failure is contained,
    /// as stock does; stock writes a deferred Error Log, RFrappe logs it on the `frappe` logger
    /// and keeps it in `after_commit_errors` (no deferred insert yet).
    fn run_after_transaction_callbacks(&self, py: Python<'_>, which: usize) -> PyResult<()> {
        let manager = self.callback(py, which);
        while let Some(func) = manager.get().pop() {
            if let Err(err) = func.call0(py) {
                let message = "Failed to run after transaction callback";
                let kwargs = PyDict::new(py);
                kwargs.set_item("exc_info", err.value(py))?;
                py.import("logging")?
                    .call_method1("getLogger", ("frappe",))?
                    .call_method("error", (message,), Some(&kwargs))?;
                self.after_commit_errors
                    .lock()
                    .unwrap_or_else(|poison| poison.into_inner())
                    .push(format!("{message}: {}", err.value(py).repr()?));
            }
        }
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
            txn_control: AtomicI64::new(0),
            after_commit_errors: Mutex::new(Vec::new()),
            callbacks: [
                Py::new(py, serve::CallbackManager::new())?,
                Py::new(py, serve::CallbackManager::new())?,
                Py::new(py, serve::CallbackManager::new())?,
                Py::new(py, serve::CallbackManager::new())?,
            ],
            value_cache: PyDict::new(py).unbind(),
        })
    }

    /// `value_cache` (database.py:127).
    #[getter]
    fn value_cache(&self, py: Python<'_>) -> Py<PyDict> {
        self.value_cache.clone_ref(py)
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
    #[pyo3(signature = (*, chain=false))]
    pub(crate) fn commit(&self, py: Python<'_>, chain: bool) -> PyResult<()> {
        if self.txn_control_raised() {
            self.note(|| {
                "[txn] rust:Database::commit ignored: transaction control is disabled".into()
            });
            return Self::warn_disabled(py);
        }
        self.callbacks[2].get().reset();
        self.callbacks[3].get().reset();
        self.callback(py, 0).get().run(py)?;
        if chain {
            self.commit_chained(py)?;
        } else {
            self.commit_now(py)?;
        }
        self.value_cache.bind(py).clear();
        self.run_after_transaction_callbacks(py, 1)
    }

    #[getter]
    fn before_commit(&self, py: Python<'_>) -> Py<serve::CallbackManager> {
        self.callback(py, 0)
    }

    #[getter]
    fn after_commit(&self, py: Python<'_>) -> Py<serve::CallbackManager> {
        self.callback(py, 1)
    }

    #[getter]
    fn before_rollback(&self, py: Python<'_>) -> Py<serve::CallbackManager> {
        self.callback(py, 2)
    }

    #[getter]
    fn after_rollback(&self, py: Python<'_>) -> Py<serve::CallbackManager> {
        self.callback(py, 3)
    }

    fn release_savepoint(&self, py: Python<'_>, save_point: &str) -> PyResult<()> {
        check_savepoint(save_point)?;
        self.execute(py, &format!("release savepoint {save_point}"), None, false)?;
        Ok(())
    }

    /// The after-commit callbacks that failed since this connection was made (see
    /// `run_after_transaction_callbacks`).
    #[getter]
    fn after_commit_errors(&self) -> Vec<String> {
        self.after_commit_errors
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .clone()
    }

    /// `ROLLBACK` (database.py:1261-1280): to a savepoint, or the transaction, dropping the
    /// commit callbacks and running the rollback ones.
    #[pyo3(signature = (*, save_point=None, chain=false))]
    pub(crate) fn rollback(
        &self,
        py: Python<'_>,
        save_point: Option<&str>,
        chain: bool,
    ) -> PyResult<()> {
        match save_point {
            Some(name) => {
                check_savepoint(name)?;
                self.execute(py, &format!("rollback to savepoint {name}"), None, false)?;
                self.value_cache.bind(py).clear();
            }
            None if self.txn_control_raised() => {
                self.note(|| {
                    "[txn] rust:Database::rollback ignored: transaction control is disabled".into()
                });
                return Self::warn_disabled(py);
            }
            None => {
                self.callbacks[0].get().reset();
                self.callbacks[1].get().reset();
                self.callback(py, 2).get().run(py)?;
                if chain {
                    self.execute(py, "rollback and chain", None, false)?;
                } else {
                    self.execute(py, "rollback", None, false)?;
                    self.execute(py, "start transaction", None, false)?;
                }
                self.value_cache.bind(py).clear();
                self.run_after_transaction_callbacks(py, 3)?;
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
        let _ = (ignore, debug);
        if !run || pluck || distinct || skip_locked || !wait {
            return Err(PyNotImplementedError::new_err(
                "frappe.db.get_value with run, pluck, distinct, skip_locked or wait is not built in RFrappe yet",
            ));
        }
        // The value cache (database.py:660-661, 726-727): a name given as a string only.
        let key = match &filters {
            Some(f) if cache && f.is_instance_of::<pyo3::types::PyString>() => {
                let field = fieldname
                    .clone()
                    .unwrap_or_else(|| "name".into_bound_py_any(py).expect("str"));
                let key = PyTuple::new(
                    py,
                    [
                        doctype.into_bound_py_any(py)?,
                        f.clone(),
                        field,
                        as_dict.into_bound_py_any(py)?,
                    ],
                )?;
                if let Some(hit) = self.value_cache.bind(py).get_item(&key)? {
                    return Ok(hit);
                }
                Some(key)
            }
            _ => None,
        };
        let ctx = site::Ctx::new(py)?;
        let out = query::get_value(
            &ctx,
            doctype,
            filters.as_ref(),
            fieldname.as_ref(),
            as_dict,
            for_update,
            order_by.as_deref(),
        )?;
        if let Some(key) = key {
            self.value_cache.bind(py).set_item(key, &out)?;
        }
        Ok(out)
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

    /// This thread's ARC-01 record (`_core.trace`); kept here for callers that hold a Database.
    fn trace(&self) -> Vec<String> {
        frappe_core::trace::snapshot()
    }

    fn clear_trace(&self) {
        frappe_core::trace::clear()
    }

    /// Start or stop this thread's ARC-01 record (`_core.set_trace`).
    fn set_trace(&self, on: bool) {
        frappe_core::trace::set(on)
    }
}

/// The `Database` bound to the current Python context (`frappe.local.db`).
/// `frappe.local.db` when it is a Database, else None.
pub(crate) fn current_db_opt<'py>(py: Python<'py>) -> PyResult<Option<Bound<'py, Database>>> {
    let db = py.import("frappe")?.getattr("local")?.getattr_opt("db")?;
    Ok(db.and_then(|d| d.cast_into::<Database>().ok()))
}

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
    serve::register(module)?;
    jobs::register(module)?;
    trace::register(module)?;
    cache::register(module)?;
    let utils = PyModule::new(py, "utils")?;
    utils::register_utils(&utils)?;
    utils_date::register_dates(&utils)?;
    module.add_submodule(&utils)?;
    translate::register(module)?;
    Ok(())
}
