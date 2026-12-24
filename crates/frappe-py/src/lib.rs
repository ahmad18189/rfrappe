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

use crate::imports::Modules;
use frappe_core::txn::{QueryKind, TxnError, TxnState};
use pyo3::create_exception;
use pyo3::exceptions::{PyAttributeError, PyRuntimeError, PyValueError};
use pyo3::prelude::*;
use pyo3::types::{PyBool, PyDict, PyList, PyTuple, PyType};
use pyo3::IntoPyObjectExt;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex};

mod address;
mod after_response;
mod attach;
mod bulk_update;
mod cache;
mod cache_manager;
mod client;
mod comment;
mod contact;
mod context;
mod db;
mod defaults;
mod delete;
mod desk;
mod desk_assign;
mod desk_counts;
mod desk_event;
mod desk_form;
mod desk_linked;
mod desk_load;
mod desk_search;
mod desk_user;
mod doc;
mod doc_db_set;
mod doc_method;
mod doc_print;
mod doctype_cache;
mod engine;
mod engine_perm;
mod fieldlevel;
mod file_doc;
mod files;
mod filters;
mod form_meta;
mod formatters;
mod global_search;
mod goal;
mod imports;
mod jobs;
mod kanban_board;
mod links;
mod mapper;
mod meta_cache;
mod model;
mod model_utils;
mod naming;
mod nestedset;
mod notifications;
mod oauth;
mod password;
mod pdf;
mod permission_log;
mod permissions;
mod prepared_report;
mod pyval;
mod qb;
mod queues;
mod recursion;
mod redis_wrapper;
mod rename;
mod report;
mod report_doc;
mod report_export;
mod safe_exec;
mod scheduler;
mod serve;
mod sessions;
mod setup_records;
mod setup_wizard;
mod share;
mod shared_value;
mod site;
mod stock_attributes;
mod sync;
mod templates;
mod trace;
mod translate;
mod typing_validations;
mod user_doc;
mod user_permission;
mod user_utils;
mod utils;
mod utils_data;
mod utils_date;
mod utils_misc;
mod version;
mod workflow;
mod xlsx;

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
        .module("frappe.exceptions")
        .and_then(|module| module.getattr(name))
        .and_then(|class| class.call1(args));
    match built {
        Ok(value) => PyErr::from_value(value),
        Err(err) => err,
    }
}

/// Whether an error that stock drops with `except Exception` may be dropped here. Everything but
/// NotImplementedError: a part RFrappe has not built must never look like an empty answer.
pub(crate) fn may_swallow(py: Python<'_>, err: &PyErr) -> bool {
    err.is_instance_of::<pyo3::exceptions::PyException>(py)
        && !err.is_instance_of::<pyo3::exceptions::PyNotImplementedError>(py)
}

pub(crate) fn quote_identifier(name: &str) -> PyResult<String> {
    if name.is_empty() || name.contains(['`', '\0']) {
        return Err(PyValueError::new_err(format!(
            "invalid identifier {name:?}"
        )));
    }
    Ok(format!("`{name}`"))
}

/// An open driver connection, the process that opened it and its server-side id.
pub(crate) struct Link {
    pub(crate) handle: Py<PyAny>,
    pid: u32,
    id: u64,
}

/// The arguments stock's `Database.__init__` keeps (frappe:frappe/database/database.py:105-122).
struct Settings {
    socket: Py<PyAny>,
    host: Py<PyAny>,
    user: Py<PyAny>,
    password: Py<PyAny>,
    port: Py<PyAny>,
    cur_db_name: Py<PyAny>,
}

/// The `unbuffered_cursor()` block in force: the driver's `SSCursor` and the cursors opened in it.
struct Unbuffered {
    class: Py<PyAny>,
    cursors: Vec<Py<PyAny>>,
}

/// One database connection and its transaction. `frappe.local.db` holds one of
/// these per context; a context may create a second one and rebind it.
///
/// Made from a connector, or from stock's connection arguments, it opens no socket until the
/// first query, as stock's `Database` connects on first use
/// (frappe:frappe/database/database.py:106-154, :267). The Python classes of
/// `frappe.database.mariadb` subclass it (stock's class layout, decision 0006).
#[pyclass(frozen, subclass, module = "frappe._core")]
pub(crate) struct Database {
    link: Mutex<Option<Arc<Link>>>,
    connector: Option<Py<PyAny>>,
    /// The Python class it was made as: its `_connect`, `_driver` and `CONVERSION_MAP`.
    cls: Py<PyType>,
    settings: Settings,
    state: Mutex<TxnState>,
    /// `_disable_transaction_control` (frappe:frappe/database/database.py:138): raised around
    /// doc_events handlers; while above 0, commit and rollback are refused with a warning.
    txn_control: AtomicI64,
    after_commit_errors: Mutex<Vec<String>>,
    /// `before_commit`, `after_commit`, `before_rollback`, `after_rollback`
    /// (frappe:frappe/database/database.py:131-134): app callbacks, run by `commit`/`rollback`.
    callbacks: [Py<serve::CallbackManager>; 4],
    /// `value_cache` (frappe:frappe/database/database.py:127), a `recursive_defaultdict`.
    value_cache: Py<PyDict>,
    /// `auto_commit_on_many_writes` (database.py:124), as the caller set it.
    auto_commit_on_many_writes: Mutex<Py<PyAny>>,
    /// `last_query` (mysqlclient.py:234-238): the driver's text of the last statement.
    last_query: Mutex<Option<String>>,
    /// `_cursor.description` (database.py:525-527): the columns of the last statement.
    description: Mutex<Option<Py<PyAny>>>,
    unbuffered: Mutex<Option<Unbuffered>>,
    type_map: Py<PyDict>,
    /// What this connection's transaction knows about metadata (decision 0007, B1).
    meta_txn: Mutex<site::MetaTxn>,
}

/// The driver's connection id, from its handshake (no statement is sent).
fn handshake_thread_id(handle: &Bound<'_, PyAny>) -> PyResult<u64> {
    handle.call_method0("thread_id")?.extract()
}

/// `setup_type_map` (mysqlclient.py:209-246; PyMySQL's database.py:182-219 has `"4"` as 4).
fn type_map<'py>(py: Python<'py>, pymysql: bool) -> PyResult<Bound<'py, PyDict>> {
    let d = PyDict::new(py);
    let varchar = 140i64;
    let pairs: [(&str, &str, Option<&str>, Option<i64>); 36] = [
        ("Currency", "decimal", Some("21,9"), None),
        ("Int", "int", Some("11"), None),
        ("Long Int", "bigint", Some("20"), None),
        ("Float", "decimal", Some("21,9"), None),
        ("Percent", "decimal", Some("21,9"), None),
        ("Check", "tinyint", Some("4"), None),
        ("Small Text", "text", Some(""), None),
        ("Long Text", "longtext", Some(""), None),
        ("Code", "longtext", Some(""), None),
        ("Text Editor", "longtext", Some(""), None),
        ("Markdown Editor", "longtext", Some(""), None),
        ("HTML Editor", "longtext", Some(""), None),
        ("Date", "date", Some(""), None),
        ("Datetime", "datetime", Some("6"), None),
        ("Time", "time", Some("6"), None),
        ("Text", "text", Some(""), None),
        ("Data", "varchar", None, Some(varchar)),
        ("Link", "varchar", None, Some(varchar)),
        ("Dynamic Link", "varchar", None, Some(varchar)),
        ("Password", "text", Some(""), None),
        ("Select", "varchar", None, Some(varchar)),
        ("Rating", "decimal", Some("3,2"), None),
        ("Read Only", "varchar", None, Some(varchar)),
        ("Attach", "text", Some(""), None),
        ("Attach Image", "text", Some(""), None),
        ("Signature", "longtext", Some(""), None),
        ("Color", "varchar", None, Some(varchar)),
        ("Barcode", "longtext", Some(""), None),
        ("Geolocation", "longtext", Some(""), None),
        ("Duration", "decimal", Some("21,9"), None),
        ("Icon", "varchar", None, Some(varchar)),
        ("Phone", "varchar", None, Some(varchar)),
        ("Autocomplete", "varchar", None, Some(varchar)),
        ("JSON", "json", Some(""), None),
        ("", "", None, None),
        ("", "", None, None),
    ];
    for (fieldtype, coltype, size, n) in pairs {
        if fieldtype.is_empty() {
            continue;
        }
        let size = match (size, n) {
            (Some("4"), _) if pymysql && fieldtype == "Check" => 4i64.into_bound_py_any(py)?,
            (Some(s), _) => s.into_bound_py_any(py)?,
            (None, Some(n)) => n.into_bound_py_any(py)?,
            (None, None) => py.None().into_bound(py),
        };
        d.set_item(
            fieldtype,
            PyTuple::new(py, [coltype.into_bound_py_any(py)?, size])?,
        )?;
    }
    Ok(d)
}

impl Database {
    /// The metadata state of this connection's transaction; no Python runs under its lock.
    pub(crate) fn meta_txn<T>(&self, f: impl FnOnce(&mut site::MetaTxn) -> T) -> T {
        f(&mut self
            .meta_txn
            .lock()
            .unwrap_or_else(|poison| poison.into_inner()))
    }

    /// RFrappe's own `clear_cache`: metadata is checked again.
    pub(crate) fn forget_meta_txn(&self) {
        drop(self.meta_txn(|t| {
            let uncached = std::mem::take(&mut t.uncached);
            let old = std::mem::take(t);
            t.uncached = uncached;
            old
        }));
    }

    /// The transaction ended: metadata is checked again, and what it read uncached gets a new
    /// token for every worker (decision 0007, B1).
    fn end_meta_txn(&self, py: Python<'_>) -> PyResult<()> {
        let ended = self.meta_txn(std::mem::take);
        crate::meta_cache::renew(py, &ended.uncached)
    }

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

    fn driver(&self, py: Python<'_>) -> PyResult<String> {
        match self.cls.bind(py).getattr_opt("_driver")? {
            Some(d) => d.extract(),
            None => Ok("mysqlclient".into()),
        }
    }

    pub(crate) fn is_pymysql(&self, py: Python<'_>) -> PyResult<bool> {
        Ok(self.driver(py)? == "pymysql")
    }

    pub(crate) fn cur_db_name<'py>(&self, py: Python<'py>) -> Bound<'py, PyAny> {
        self.settings.cur_db_name.bind(py).clone()
    }

    /// `get_connection_settings` (mysqlclient.py:126-165; PyMySQL's database.py:132-168).
    fn connection_settings<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyDict>> {
        let s = &self.settings;
        let pymysql = self.is_pymysql(py)?;
        let d = PyDict::new(py);
        d.set_item("user", s.user.bind(py))?;
        d.set_item("conv", self.cls.bind(py).getattr("CONVERSION_MAP")?)?;
        d.set_item("charset", "utf8mb4")?;
        if pymysql {
            d.set_item("collation", "utf8mb4_unicode_ci")?;
        }
        d.set_item("use_unicode", true)?;
        d.set_item("local_infile", false)?;
        if !pymysql {
            d.set_item("multi_statements", false)?;
        }
        if s.cur_db_name.bind(py).is_truthy()? {
            d.set_item("database", s.cur_db_name.bind(py))?;
        }
        if s.socket.bind(py).is_truthy()? {
            d.set_item("unix_socket", s.socket.bind(py))?;
        } else {
            d.set_item("host", s.host.bind(py))?;
            if s.port.bind(py).is_truthy()? {
                let int = py.module("builtins")?.getattr("int")?;
                d.set_item("port", int.call1((s.port.bind(py),))?)?;
            }
        }
        if s.password.bind(py).is_truthy()? {
            d.set_item("password", s.password.bind(py))?;
        }
        let conf = py.module("frappe")?.getattr("conf")?;
        let ca = conf.getattr("db_ssl_ca")?;
        if ca.is_truthy()? {
            let ssl = PyDict::new(py);
            ssl.set_item("ca", ca)?;
            ssl.set_item("check_hostname", conf.getattr("db_ssl_check_hostname")?)?;
            let (cert, key) = (conf.getattr("db_ssl_cert")?, conf.getattr("db_ssl_key")?);
            if cert.is_truthy()? && key.is_truthy()? {
                ssl.set_item("cert", cert)?;
                ssl.set_item("key", key)?;
            }
            d.set_item("ssl", ssl)?;
        }
        Ok(d)
    }

    /// The open connection, opening it on first use: through the connector, or as stock's
    /// `connect` does (database.py:141-154): the driver's connection with `auto_reconnect` set,
    /// then the statement timeout when the site enables it. No lock is held while Python runs;
    /// if two threads race, the first link stored wins and the other connection is closed.
    pub(crate) fn link(&self, py: Python<'_>) -> PyResult<Arc<Link>> {
        if let Some(link) = self.current_link() {
            return Ok(link);
        }
        if self.with_state(|state| state.is_closed()) {
            return Err(ClosedConnectionError::new_err(TxnError::Closed.to_string()));
        }
        let handle = match &self.connector {
            Some(connector) => connector.bind(py).call0()?,
            None => {
                let settings = self.connection_settings(py)?;
                let handle = self.cls.bind(py).getattr("_connect")?.call1((settings,))?;
                handle.setattr("auto_reconnect", true)?;
                handle
            }
        };
        let id = handshake_thread_id(&handle)?;
        let link = Arc::new(Link {
            handle: handle.unbind(),
            pid: std::process::id(),
            id,
        });
        {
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
        }
        self.set_execution_timeout_on_connect(py)?;
        Ok(link)
    }

    /// `get_query_execution_timeout` (database.py:1676-1698) and `set_execution_timeout`
    /// (mysqlclient.py:120-121), as `connect` applies them; a failure is not raised, as in
    /// stock (stock logs it on its `database` logger, which RFrappe has not built).
    fn set_execution_timeout_on_connect(&self, py: Python<'_>) -> PyResult<()> {
        let frappe = py.module("frappe")?;
        let conf = frappe.getattr("conf")?;
        if !conf
            .call_method1("get", ("enable_db_statement_timeout",))?
            .is_truthy()?
        {
            return Ok(());
        }
        let local = frappe.getattr("local")?;
        let mut timeout = 0i64.into_bound_py_any(py)?;
        if local
            .getattr_opt("request")?
            .is_some_and(|r| r.is_truthy().unwrap_or(false))
        {
            let t = conf.getattr("http_timeout")?;
            timeout = if t.is_truthy()? {
                t
            } else {
                300i64.into_bound_py_any(py)?
            };
        } else if let Ok(job) = py.module("rq")?.getattr("get_current_job")?.call0() {
            if !job.is_none() {
                timeout = job.getattr("timeout")?;
            }
        }
        let cint = py.module("frappe.utils.data")?.getattr("cint")?;
        let seconds = (cint.call1((timeout,))?.extract::<i64>()? as f64 * 1.5) as i64;
        if seconds == 0 {
            return Ok(());
        }
        let mut o = db::Opts::new();
        o.values = Some(PyTuple::new(py, [(seconds as f64).into_bound_py_any(py)?])?.into_any());
        let q = pyo3::types::PyString::new(py, "set session max_statement_time = %s").into_any();
        let _ = db::sql(self, None, py, &q, o);
        Ok(())
    }

    /// A cursor for one statement: the driver's default, or `SSCursor` inside
    /// `unbuffered_cursor()`.
    pub(crate) fn cursor<'py>(&self, py: Python<'py>, link: &Link) -> PyResult<Bound<'py, PyAny>> {
        if std::process::id() != link.pid {
            return Err(InheritedConnectionError::new_err(format!(
                "connection {} belongs to process {}",
                link.id, link.pid
            )));
        }
        let class = self
            .unbuffered
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .as_ref()
            .map(|u| u.class.clone_ref(py));
        match class {
            Some(c) => link.handle.bind(py).call_method1("cursor", (c,)),
            None => link.handle.bind(py).call_method0("cursor"),
        }
    }

    /// Close a statement's cursor, unless an `unbuffered_cursor()` block or an iterator keeps it.
    pub(crate) fn close_cursor(
        &self,
        _py: Python<'_>,
        cursor: &Bound<'_, PyAny>,
        _kept: bool,
    ) -> PyResult<()> {
        cursor.call_method0("close")?;
        Ok(())
    }

    /// An iterator's cursor stays open; inside `unbuffered_cursor()` it is closed when the
    /// block ends, as stock closes its `SSCursor` there.
    pub(crate) fn keep_cursor(&self, py: Python<'_>, cursor: &Bound<'_, PyAny>) {
        if let Some(u) = self
            .unbuffered
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .as_mut()
        {
            u.cursors.push(cursor.clone().unbind());
        }
        let _ = py;
    }

    pub(crate) fn begin_unbuffered(&self, class: Py<PyAny>) {
        *self.unbuffered.lock().unwrap_or_else(|p| p.into_inner()) = Some(Unbuffered {
            class,
            cursors: Vec::new(),
        });
    }

    pub(crate) fn end_unbuffered(&self, py: Python<'_>) -> PyResult<()> {
        let ended = self
            .unbuffered
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .take();
        if let Some(u) = ended {
            for c in u.cursors {
                c.bind(py).call_method0("close")?;
            }
        }
        Ok(())
    }

    pub(crate) fn set_last_query(&self, q: String) {
        *self.last_query.lock().unwrap_or_else(|p| p.into_inner()) = Some(q);
    }

    pub(crate) fn set_description(&self, d: Bound<'_, PyAny>) {
        let old = self
            .description
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .replace(d.unbind());
        drop(old); // outside the lock
    }

    pub(crate) fn is_programming_error(&self, py: Python<'_>, err: &PyErr) -> bool {
        let Some(link) = self.current_link() else {
            return false;
        };
        link.handle
            .bind(py)
            .getattr("ProgrammingError")
            .is_ok_and(|cls| err.is_instance(py, &cls))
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

    /// `check_transaction_status` (database.py:481-510) for a statement of `query_type`:
    /// refused when it would commit implicitly with writes pending; a write past
    /// `MAX_WRITES_PER_TRANSACTION` commits when `auto_commit_on_many_writes` is set, else
    /// raises `TooManyWritesError`.
    pub(crate) fn check_transaction_status(
        &self,
        py: Python<'_>,
        query_type: &str,
        query: &Bound<'_, PyAny>,
    ) -> PyResult<()> {
        let kind = frappe_core::txn::kind_of_type(query_type);
        if matches!(kind, QueryKind::Write) {
            let conf = py.module("frappe")?.getattr("conf")?;
            let max = conf.call_method1("get", ("max_writes_per_transaction",))?;
            if max.is_truthy()? {
                let cint = py.module("frappe.utils.data")?.getattr("cint")?;
                let max: i64 = cint.call1((max,))?.extract()?;
                self.with_state(|state| state.set_max_writes(max.max(0) as u64));
            }
        }
        if !matches!(kind, QueryKind::Other) {
            let pending = self.with_state(|state| state.writes());
            self.note(|| {
                let state = match kind {
                    QueryKind::Write if pending == 0 => {
                        "first write: the transaction now has pending writes".to_string()
                    }
                    QueryKind::Write => format!("write {} of the transaction", pending + 1),
                    QueryKind::Commit => format!("ends the transaction, {pending} write(s) kept"),
                    QueryKind::Rollback => {
                        format!(
                            "ends the transaction, {pending} write(s) discarded or partly undone"
                        )
                    }
                    _ if query_type == "start" || query_type == "begin" => {
                        "begins the next transaction".to_string()
                    }
                    _ => "implicit-commit statement".to_string(),
                };
                format!("[txn] rust:Database::execute {query_type}: {state}")
            });
        }
        match self.with_state(|state| state.before_query(kind)) {
            Ok(()) => Ok(()),
            Err(TxnError::ImplicitCommit) => Err(frappe_exception(
                py,
                "ImplicitCommitError",
                ("This statement can cause implicit commit", query),
            )),
            Err(TxnError::TooManyWrites) => {
                let auto = self
                    .auto_commit_on_many_writes
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .clone_ref(py);
                if auto.bind(py).is_truthy()? {
                    return self.commit(py, false);
                }
                let tr = |t: &str| -> PyResult<String> {
                    py.module("frappe")?.getattr("_")?.call1((t,))?.extract()
                };
                let msg = format!(
                    "<br><br>{}<br>{}<br>",
                    tr("Too many changes to database in single action.")?,
                    tr("The changes have been reverted.")?
                );
                Err(frappe_exception(py, "TooManyWritesError", (msg,)))
            }
            Err(TxnError::Closed) => {
                Err(ClosedConnectionError::new_err(TxnError::Closed.to_string()))
            }
        }
    }

    /// The raw path for Rust's own statements (the lifecycle's): process identity and
    /// transaction state are checked first; an error from either means nothing was sent.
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
        let cursor = self.cursor(py, &link)?;
        let text = pyo3::types::PyString::new(py, query).into_any();
        let qtype = db::query_type(query);
        let check = self.check_transaction_status(py, &qtype, &text);
        if let Err(e) = check {
            cursor.call_method0("close")?;
            return Err(e);
        }
        let result = db::send(self, py, &cursor, &text, values, &qtype, false, false)
            .and_then(|()| fetch(py, &cursor, as_dict));
        let closed = cursor.call_method0("close");
        let rows = result?;
        closed?;
        Ok(rows)
    }

    /// A statement through `sql` (database.py:202-371), from Rust.
    pub(crate) fn sql_text(&self, py: Python<'_>, query: &str) -> PyResult<()> {
        let q = pyo3::types::PyString::new(py, query).into_any();
        db::sql(self, None, py, &q, db::Opts::new())?;
        Ok(())
    }

    /// `begin(read_only=False)` (database.py:1189-1192).
    fn begin_txn(&self, py: Python<'_>, read_only: bool) -> PyResult<()> {
        let read_only = read_only
            || py
                .module("frappe")?
                .getattr("flags")?
                .getattr("read_only")?
                .is_truthy()?;
        let mode = if read_only { "READ ONLY" } else { "" };
        self.sql_text(py, &format!("START TRANSACTION {mode}"))
    }

    fn callback(&self, py: Python<'_>, which: usize) -> Py<serve::CallbackManager> {
        self.callbacks[which].clone_ref(py)
    }

    /// `run_after_transaction_callbacks` (database.py:1247-1259): each failure is contained and put aside as an Error
    /// Log row. Its text is also kept in `after_commit_errors`. Where that row cannot be put aside either, stock
    /// raises out of a commit that has happened; here the failure goes to the `frappe` logger.
    fn run_after_transaction_callbacks(&self, py: Python<'_>, which: usize) -> PyResult<()> {
        const TITLE: &str = "Failed to run after transaction callback";
        let manager = self.callback(py, which);
        while let Some(func) = manager.get().pop() {
            let Err(err) = qb::call_back(py, func.bind(py)) else {
                continue;
            };
            if !err.is_instance_of::<pyo3::exceptions::PyException>(py) {
                return Err(err);
            }
            self.after_commit_errors
                .lock()
                .unwrap_or_else(|poison| poison.into_inner())
                .push(format!("{TITLE}: {}", err.value(py).repr()?));
            match jobs::log_error_deferred(py, TITLE, &err) {
                Err(e) if e.is_instance_of::<pyo3::exceptions::PyException>(py) => {
                    let kwargs = PyDict::new(py);
                    kwargs.set_item("exc_info", err.value(py))?;
                    py.module("logging")?
                        .call_method1("getLogger", ("frappe",))?
                        .call_method("error", (TITLE,), Some(&kwargs))?;
                }
                other => other?,
            }
        }
        Ok(())
    }

    /// `get_table_columns(doctype)` (database.py:1417-1422).
    fn table_columns<'py>(
        &self,
        slf: &Bound<'py, Self>,
        doctype: &Bound<'py, PyAny>,
    ) -> PyResult<Bound<'py, PyAny>> {
        let py = slf.py();
        let table = format!("tab{}", doctype.str()?.to_cow()?);
        let columns = db::get_db_table_columns(py, self, &table)?;
        if !columns.is_truthy()? {
            let err = slf
                .getattr("TableMissingError")?
                .call1(("DocType", doctype))?;
            return Err(PyErr::from_value(err));
        }
        Ok(columns)
    }

    /// `has_index` (mysqlclient.py:416-420): stock's literal text.
    fn index_rows<'py>(
        &self,
        py: Python<'py>,
        table_name: &str,
        index_name: &str,
    ) -> PyResult<Bound<'py, PyAny>> {
        let q = format!("SHOW INDEX FROM `{table_name}`\n\t\t\tWHERE Key_name='{index_name}'");
        db::sql(
            self,
            None,
            py,
            &pyo3::types::PyString::new(py, &q).into_any(),
            db::Opts::new(),
        )
    }

    /// `sql_ddl(query, debug)` (database.py:472-479).
    fn ddl(&self, py: Python<'_>, query: &Bound<'_, PyAny>, debug: bool) -> PyResult<()> {
        let saved = self.txn_control.swap(0, Ordering::SeqCst);
        self.commit(py, false)?;
        let mut o = db::Opts::new();
        o.debug = debug;
        db::sql(self, None, py, query, o)?;
        self.txn_control.store(saved, Ordering::SeqCst);
        Ok(())
    }
}

/// The rows of the raw path's statement.
fn fetch<'py>(py: Python<'py>, cursor: &Bound<'py, PyAny>, as_dict: bool) -> PyResult<Py<PyAny>> {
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

/// `recursive_defaultdict()` (frappe:frappe/utils/__init__.py): a `defaultdict` of itself.
#[pyfunction]
fn recursive_defaultdict(py: Python<'_>) -> PyResult<Bound<'_, PyAny>> {
    let me = py
        .module("frappe._core")?
        .getattr("recursive_defaultdict")?;
    py.module("collections")?
        .getattr("defaultdict")?
        .call1((me,))
}

#[pymethods]
impl Database {
    /// stock's `Database(socket, host, user, password, port, cur_db_name)`
    /// (database.py:105-122); RFrappe's own callers may give an open connection or a connector.
    #[new]
    #[classmethod]
    #[pyo3(signature = (socket=None, host=None, user=None, password=None, port=None, cur_db_name=None, *, conn=None, connector=None))]
    #[allow(clippy::too_many_arguments)]
    fn new(
        cls: &Bound<'_, PyType>,
        socket: Option<Py<PyAny>>,
        host: Option<Py<PyAny>>,
        user: Option<Py<PyAny>>,
        password: Option<Py<PyAny>>,
        port: Option<Py<PyAny>>,
        cur_db_name: Option<Py<PyAny>>,
        conn: Option<Py<PyAny>>,
        connector: Option<Py<PyAny>>,
    ) -> PyResult<Self> {
        let py = cls.py();
        let link = match conn {
            Some(handle) => {
                let id = handshake_thread_id(handle.bind(py))?;
                Some(Arc::new(Link {
                    handle,
                    pid: std::process::id(),
                    id,
                }))
            }
            None => None,
        };
        let none = || py.None();
        let pymysql = cls
            .getattr_opt("_driver")?
            .map(|d| d.extract::<String>())
            .transpose()?
            .is_some_and(|d| d == "pymysql");
        if link.is_none() && connector.is_none() && cls.getattr_opt("_connect")?.is_none() {
            return Err(PyValueError::new_err("give a connection or a connector"));
        }
        let value_cache = recursive_defaultdict(py)?.cast_into::<PyDict>()?.unbind();
        Ok(Self {
            link: Mutex::new(link),
            connector,
            cls: cls.clone().unbind(),
            settings: Settings {
                socket: socket.unwrap_or_else(none),
                host: host.unwrap_or_else(none),
                user: user.unwrap_or_else(none),
                password: password.unwrap_or_else(none),
                port: port.unwrap_or_else(none),
                cur_db_name: cur_db_name.unwrap_or_else(none),
            },
            state: Mutex::new(TxnState::default()),
            txn_control: AtomicI64::new(0),
            after_commit_errors: Mutex::new(Vec::new()),
            callbacks: [
                Py::new(py, serve::CallbackManager::new())?,
                Py::new(py, serve::CallbackManager::new())?,
                Py::new(py, serve::CallbackManager::new())?,
                Py::new(py, serve::CallbackManager::new())?,
            ],
            value_cache,
            auto_commit_on_many_writes: Mutex::new(0i64.into_bound_py_any(py)?.unbind()),
            last_query: Mutex::new(None),
            description: Mutex::new(None),
            unbuffered: Mutex::new(None),
            type_map: type_map(py, pymysql)?.unbind(),
            meta_txn: Mutex::default(),
        })
    }

    /// `value_cache` (database.py:127).
    #[getter]
    fn value_cache(&self, py: Python<'_>) -> Py<PyDict> {
        self.value_cache.clone_ref(py)
    }

    /// `db_type` (mysqlclient.py:210).
    #[getter]
    fn db_type(&self) -> &'static str {
        "mariadb"
    }

    #[getter]
    fn type_map(&self, py: Python<'_>) -> Py<PyDict> {
        self.type_map.clone_ref(py)
    }

    #[getter(cur_db_name)]
    fn get_cur_db_name(&self, py: Python<'_>) -> Py<PyAny> {
        self.settings.cur_db_name.clone_ref(py)
    }

    #[getter]
    fn host(&self, py: Python<'_>) -> Py<PyAny> {
        self.settings.host.clone_ref(py)
    }

    #[getter]
    fn port(&self, py: Python<'_>) -> Py<PyAny> {
        self.settings.port.clone_ref(py)
    }

    #[getter]
    fn user(&self, py: Python<'_>) -> Py<PyAny> {
        self.settings.user.clone_ref(py)
    }

    #[getter]
    fn socket(&self, py: Python<'_>) -> Py<PyAny> {
        self.settings.socket.clone_ref(py)
    }

    fn get_connection_settings<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyDict>> {
        self.connection_settings(py)
    }

    /// Whether a connection has been opened yet.
    #[getter]
    fn connected(&self) -> bool {
        self.current_link().is_some()
    }

    /// `get_description()` (database.py:525-527).
    fn get_description(&self, py: Python<'_>) -> Option<Py<PyAny>> {
        let kept = self.description.lock().unwrap_or_else(|p| p.into_inner());
        kept.as_ref().map(|d| d.clone_ref(py))
    }

    /// `last_query` (mysqlclient.py:234-238); None before the first statement, where stock has
    /// no attribute yet.
    #[getter]
    fn last_query(&self) -> Option<String> {
        self.last_query
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
    }

    /// `sql(query, values=EmptyQueryValues, *, as_dict=0, as_list=0, debug=0, ignore_ddl=0,
    /// auto_commit=0, update=None, explain=False, run=True, pluck=False, as_iterator=False)`.
    #[pyo3(signature = (query, *args, **kwargs))]
    fn sql<'py>(
        slf: &Bound<'py, Self>,
        query: Bound<'py, PyAny>,
        args: &Bound<'py, PyTuple>,
        kwargs: Option<&Bound<'py, PyDict>>,
    ) -> PyResult<Bound<'py, PyAny>> {
        let py = slf.py();
        let o = db::Opts::parse(py, args, kwargs)?;
        db::sql(slf.get(), Some(slf.as_any()), py, &query, o)
    }

    /// `sql_list(query, values=(), debug=False, **kwargs)` (database.py:463-470).
    #[pyo3(signature = (query, values=None, debug=false, **kwargs))]
    fn sql_list<'py>(
        slf: &Bound<'py, Self>,
        query: Bound<'py, PyAny>,
        values: Option<Bound<'py, PyAny>>,
        debug: bool,
        kwargs: Option<&Bound<'py, PyDict>>,
    ) -> PyResult<Bound<'py, PyAny>> {
        let py = slf.py();
        let values = values.unwrap_or_else(|| PyTuple::empty(py).into_any());
        let kw = PyDict::new(py);
        if let Some(k) = kwargs {
            for key in ["debug", "pluck"] {
                if k.contains(key)? {
                    return Err(pyo3::exceptions::PyTypeError::new_err(format!(
                        "Database.sql() got multiple values for keyword argument '{key}'"
                    )));
                }
            }
            kw.update(k.as_mapping())?;
        }
        kw.set_item("debug", debug)?;
        kw.set_item("pluck", true)?;
        let args = PyTuple::new(py, [values])?;
        let o = db::Opts::parse(py, &args, Some(&kw))?;
        db::sql(slf.get(), Some(slf.as_any()), py, &query, o)
    }

    /// `sql_ddl(query, debug=False)` (database.py:472-479).
    #[pyo3(signature = (query, debug=false))]
    fn sql_ddl(&self, py: Python<'_>, query: Bound<'_, PyAny>, debug: bool) -> PyResult<()> {
        self.ddl(py, &query, debug)
    }

    /// `multisql(sql_dict, values=(), **kwargs)` (database.py:1456-1462).
    #[pyo3(signature = (sql_dict, values=None, **kwargs))]
    fn multisql<'py>(
        slf: &Bound<'py, Self>,
        sql_dict: Bound<'py, PyAny>,
        values: Option<Bound<'py, PyAny>>,
        kwargs: Option<&Bound<'py, PyDict>>,
    ) -> PyResult<Bound<'py, PyAny>> {
        let py = slf.py();
        let mut query = sql_dict.call_method1("get", ("mariadb",))?;
        if !query.is_truthy()? {
            query = sql_dict.call_method1("get", ("*",))?;
        }
        let values = values.unwrap_or_else(|| PyTuple::empty(py).into_any());
        let args = PyTuple::new(py, [values])?;
        let o = db::Opts::parse(py, &args, kwargs)?;
        db::sql(slf.get(), Some(slf.as_any()), py, &query, o)
    }

    /// `escape(s, percent=True)` (mysqlclient.py:241-255).
    #[staticmethod]
    #[pyo3(signature = (s, percent=true))]
    fn escape(py: Python<'_>, s: Bound<'_, PyAny>, percent: bool) -> PyResult<String> {
        db::escape_mysqlclient(py, &s, percent)
    }

    /// `format_date(date)` (database.py:1383-1385).
    #[staticmethod]
    fn format_date<'py>(py: Python<'py>, date: Bound<'py, PyAny>) -> PyResult<Bound<'py, PyAny>> {
        let date = py
            .module("frappe.utils")?
            .getattr("getdate")?
            .call1((date,))?;
        utils_date::strftime(&date, "%Y-%m-%d")
    }

    /// `format_datetime(datetime)` (database.py:1387-1392).
    #[staticmethod]
    fn format_datetime<'py>(
        py: Python<'py>,
        datetime: Bound<'py, PyAny>,
    ) -> PyResult<Bound<'py, PyAny>> {
        if !datetime.is_truthy()? {
            return Ok(pyo3::types::PyString::new(py, "0001-01-01 00:00:00.000000").into_any());
        }
        let datetime = py
            .module("frappe.utils")?
            .getattr("get_datetime")?
            .call1((datetime,))?;
        utils_date::strftime(&datetime, "%Y-%m-%d %H:%M:%S.%f")
    }

    /// `begin(*, read_only=False)` (database.py:1189-1192).
    #[pyo3(signature = (*, read_only=false))]
    fn begin(&self, py: Python<'_>, read_only: bool) -> PyResult<()> {
        self.begin_txn(py, read_only)
    }

    /// `commit(*, chain=False)` (database.py:1225-1245): `COMMIT`, the next transaction, then the
    /// work queued for after the commit. Refused with stock's warning while the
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
            self.sql_text(py, "commit and chain")?;
        } else {
            self.sql_text(py, "commit")?;
            self.begin_txn(py, false)?;
        }
        self.end_meta_txn(py)?;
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

    /// `savepoint(save_point)` (database.py:1282-1290).
    pub(crate) fn savepoint(&self, py: Python<'_>, save_point: &str) -> PyResult<()> {
        self.sql_text(py, &format!("savepoint {save_point}"))
    }

    /// `release_savepoint(save_point)` (database.py:1292-1293).
    pub(crate) fn release_savepoint(&self, py: Python<'_>, save_point: &str) -> PyResult<()> {
        self.sql_text(py, &format!("release savepoint {save_point}"))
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

    /// `rollback(*, save_point=None, chain=False)` (database.py:1261-1280).
    #[pyo3(signature = (*, save_point=None, chain=false))]
    pub(crate) fn rollback(
        &self,
        py: Python<'_>,
        save_point: Option<&str>,
        chain: bool,
    ) -> PyResult<()> {
        match save_point.filter(|s| !s.is_empty()) {
            Some(name) => {
                self.sql_text(py, &format!("rollback to savepoint {name}"))?;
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
                    self.sql_text(py, "rollback and chain")?;
                } else {
                    self.sql_text(py, "rollback")?;
                    self.begin_txn(py, false)?;
                }
                self.end_meta_txn(py)?;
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

    /// `get_descendants(doctype, name)` (database.py:1479-1487): the nodes under a tree's node
    /// whatever the user's permissions; an empty list when the node does not exist (or on any
    /// other error, as stock).
    fn get_descendants<'py>(
        &self,
        py: Python<'py>,
        doctype: Bound<'py, PyAny>,
        name: Bound<'py, PyAny>,
    ) -> PyResult<Bound<'py, PyAny>> {
        let all = utils::kw(
            py,
            &[(
                "ignore_permissions",
                PyBool::new(py, true).to_owned().into_any(),
            )],
        )?;
        let found = py.module("frappe.utils.nestedset")?.call_method(
            "get_descendants_of",
            (doctype, name),
            Some(&all),
        );
        match found {
            Err(e) if may_swallow(py, &e) => Ok(PyList::empty(py).into_any()),
            other => other,
        }
    }

    /// `exists(dt, dn=None, cache=False, *, debug=False)` (database.py:1315-1348).
    #[pyo3(signature = (dt, dn=None, cache=false, *, debug=false))]
    fn exists<'py>(
        &self,
        py: Python<'py>,
        dt: Bound<'py, PyAny>,
        dn: Option<Bound<'py, PyAny>>,
        cache: bool,
        debug: bool,
    ) -> PyResult<Bound<'py, PyAny>> {
        engine::exists(py, &dt, dn, cache, debug)
    }

    /// `get_value` (database.py:538-614), through the query engine.
    #[pyo3(signature = (doctype, filters=None, fieldname=None, ignore=engine::Truth(false), as_dict=engine::Truth(false), debug=engine::Truth(false),
        order_by=engine::OrderArg::Default, cache=engine::Truth(false), for_update=engine::Truth(false), *, run=engine::Truth(true), pluck=engine::Truth(false), distinct=engine::Truth(false),
        skip_locked=engine::Truth(false), wait=engine::Truth(true)))]
    #[allow(clippy::too_many_arguments)]
    fn get_value<'py>(
        &self,
        py: Python<'py>,
        doctype: engine::TableArg<'py>,
        filters: Option<Bound<'py, PyAny>>,
        fieldname: Option<Bound<'py, PyAny>>,
        ignore: engine::Truth,
        as_dict: engine::Truth,
        debug: engine::Truth,
        order_by: engine::OrderArg,
        cache: engine::Truth,
        for_update: engine::Truth,
        run: engine::Truth,
        pluck: engine::Truth,
        distinct: engine::Truth,
        skip_locked: engine::Truth,
        wait: engine::Truth,
    ) -> PyResult<Bound<'py, PyAny>> {
        let v = values_args(
            py,
            doctype,
            filters,
            fieldname,
            ignore,
            as_dict,
            debug,
            order_by,
            None,
            cache,
            for_update,
            run,
            pluck,
            distinct,
            None,
            skip_locked,
            wait,
        )?;
        engine::get_value(py, v)
    }

    /// `get_values` (database.py:616-729), through the query engine.
    #[pyo3(signature = (doctype, filters=None, fieldname=None, ignore=engine::Truth(false), as_dict=engine::Truth(false), debug=engine::Truth(false),
        order_by=engine::OrderArg::Default, update=None, cache=engine::Truth(false), for_update=engine::Truth(false), *, run=engine::Truth(true), pluck=engine::Truth(false),
        distinct=engine::Truth(false), limit=None, skip_locked=engine::Truth(false), wait=engine::Truth(true)))]
    #[allow(clippy::too_many_arguments)]
    fn get_values<'py>(
        &self,
        py: Python<'py>,
        doctype: engine::TableArg<'py>,
        filters: Option<Bound<'py, PyAny>>,
        fieldname: Option<Bound<'py, PyAny>>,
        ignore: engine::Truth,
        as_dict: engine::Truth,
        debug: engine::Truth,
        order_by: engine::OrderArg,
        update: Option<Bound<'py, PyAny>>,
        cache: engine::Truth,
        for_update: engine::Truth,
        run: engine::Truth,
        pluck: engine::Truth,
        distinct: engine::Truth,
        limit: Option<Bound<'py, PyAny>>,
        skip_locked: engine::Truth,
        wait: engine::Truth,
    ) -> PyResult<Bound<'py, PyAny>> {
        let v = values_args(
            py,
            doctype,
            filters,
            fieldname,
            ignore,
            as_dict,
            debug,
            order_by,
            update,
            cache,
            for_update,
            run,
            pluck,
            distinct,
            limit,
            skip_locked,
            wait,
        )?;
        engine::get_values(py, v)
    }

    /// `get_singles_dict` (database.py:801-839).
    #[pyo3(signature = (doctype, debug=false, *, for_update=false, cast=false))]
    fn get_singles_dict<'py>(
        &self,
        py: Python<'py>,
        doctype: &str,
        debug: bool,
        for_update: bool,
        cast: bool,
    ) -> PyResult<Bound<'py, PyAny>> {
        engine::get_singles_dict(py, doctype, debug, for_update, cast)
    }

    /// `get_single_value` (database.py:897-947).
    #[pyo3(signature = (doctype, fieldname, cache=true, *, debug=false, for_update=false, run=true))]
    #[allow(clippy::too_many_arguments)]
    fn get_single_value<'py>(
        &self,
        py: Python<'py>,
        doctype: &str,
        fieldname: &str,
        cache: bool,
        debug: bool,
        for_update: bool,
        run: bool,
    ) -> PyResult<Bound<'py, PyAny>> {
        engine::get_single_value(py, doctype, fieldname, cache, debug, for_update, run)
    }

    /// `get_singles_value` (database.py:949-951): `get_single_value`.
    #[pyo3(signature = (*args, **kwargs))]
    fn get_singles_value<'py>(
        slf: &Bound<'py, Self>,
        args: Bound<'py, PyTuple>,
        kwargs: Option<Bound<'py, PyDict>>,
    ) -> PyResult<Bound<'py, PyAny>> {
        slf.getattr("get_single_value")?.call(args, kwargs.as_ref())
    }

    /// `set_single_value` (database.py:862-895).
    #[pyo3(signature = (doctype, fieldname, value=None, *, modified=None, modified_by=None,
        update_modified=true, debug=false))]
    #[allow(clippy::too_many_arguments)]
    fn set_single_value<'py>(
        &self,
        py: Python<'py>,
        doctype: &str,
        fieldname: Bound<'py, PyAny>,
        value: Option<Bound<'py, PyAny>>,
        modified: Option<Bound<'py, PyAny>>,
        modified_by: Option<Bound<'py, PyAny>>,
        update_modified: bool,
        debug: bool,
    ) -> PyResult<()> {
        let value = value.unwrap_or_else(|| py.None().into_bound(py));
        engine::set_single_value(
            py,
            doctype,
            &fieldname,
            &value,
            modified.as_ref(),
            modified_by.as_ref(),
            update_modified,
            debug,
        )
    }

    /// `set_value` (database.py:953-1011).
    #[pyo3(signature = (dt, dn, field, val=None, modified=None, modified_by=None,
        update_modified=true, debug=false))]
    #[allow(clippy::too_many_arguments)]
    fn set_value<'py>(
        &self,
        py: Python<'py>,
        dt: &str,
        dn: Option<Bound<'py, PyAny>>,
        field: Bound<'py, PyAny>,
        val: Option<Bound<'py, PyAny>>,
        modified: Option<Bound<'py, PyAny>>,
        modified_by: Option<Bound<'py, PyAny>>,
        update_modified: bool,
        debug: bool,
    ) -> PyResult<()> {
        let val = val.unwrap_or_else(|| py.None().into_bound(py));
        engine::set_value(
            py,
            dt,
            dn.as_ref(),
            &field,
            &val,
            modified.as_ref(),
            modified_by.as_ref(),
            update_modified,
            debug,
        )
    }

    /// `count` (database.py:1350-1365).
    #[pyo3(signature = (dt, filters=None, debug=false, cache=false, distinct=true))]
    fn count<'py>(
        &self,
        py: Python<'py>,
        dt: Bound<'py, PyAny>,
        filters: Option<Bound<'py, PyAny>>,
        debug: bool,
        cache: bool,
        distinct: bool,
    ) -> PyResult<Bound<'py, PyAny>> {
        engine::count(py, &dt, filters, debug, cache, distinct)
    }

    /// `delete` (database.py:1500-1515).
    #[pyo3(signature = (doctype, filters=None, debug=false, **kwargs))]
    fn delete<'py>(
        &self,
        py: Python<'py>,
        doctype: &str,
        filters: Option<Bound<'py, PyAny>>,
        debug: bool,
        kwargs: Option<Bound<'py, PyDict>>,
    ) -> PyResult<Bound<'py, PyAny>> {
        engine::delete(py, doctype, filters, debug, kwargs.as_ref())
    }

    /// `get_all` (database.py:840-842): `frappe.get_all`.
    #[staticmethod]
    #[pyo3(signature = (*args, **kwargs))]
    fn get_all<'py>(
        py: Python<'py>,
        args: Bound<'py, PyTuple>,
        kwargs: Option<Bound<'py, PyDict>>,
    ) -> PyResult<Bound<'py, PyAny>> {
        py.module("frappe")?
            .getattr("get_all")?
            .call(args, kwargs.as_ref())
    }

    /// `get_list` (database.py:844-846): `frappe.get_list`.
    #[staticmethod]
    #[pyo3(signature = (*args, **kwargs))]
    fn get_list<'py>(
        py: Python<'py>,
        args: Bound<'py, PyTuple>,
        kwargs: Option<Bound<'py, PyDict>>,
    ) -> PyResult<Bound<'py, PyAny>> {
        py.module("frappe")?
            .getattr("get_list")?
            .call(args, kwargs.as_ref())
    }

    /// `field_exists` (database.py:1297-1299).
    fn field_exists<'py>(
        slf: &Bound<'py, Self>,
        py: Python<'py>,
        dt: Bound<'py, PyAny>,
        fn_: Bound<'py, PyAny>,
    ) -> PyResult<Bound<'py, PyAny>> {
        let filters = PyDict::new(py);
        filters.set_item("fieldname", fn_)?;
        filters.set_item("parent", dt)?;
        slf.call_method1("exists", ("DocField", filters))
    }

    /// `a_row_exists` (database.py:1311-1313).
    fn a_row_exists<'py>(&self, py: Python<'py>, doctype: &str) -> PyResult<Bound<'py, PyAny>> {
        let kwargs = PyDict::new(py);
        kwargs.set_item("limit", 1)?;
        kwargs.set_item("order_by", py.None())?;
        kwargs.set_item("as_list", true)?;
        py.module("frappe")?
            .getattr("get_all")?
            .call((doctype,), Some(&kwargs))
    }

    /// `get_tables(cached=True)` (mysqlclient.py:497-515).
    #[pyo3(signature = (cached=true))]
    fn get_tables<'py>(&self, py: Python<'py>, cached: bool) -> PyResult<Bound<'py, PyAny>> {
        db::get_tables(py, cached)
    }

    /// `table_exists(doctype, cached=True)` (database.py:1300-1302).
    #[pyo3(signature = (doctype, cached=true))]
    fn table_exists(
        &self,
        py: Python<'_>,
        doctype: Bound<'_, PyAny>,
        cached: bool,
    ) -> PyResult<bool> {
        let name = format!("tab{}", doctype.str()?.to_cow()?);
        db::get_tables(py, cached)?.contains(name)
    }

    /// `has_table(doctype)` (database.py:1304-1305).
    fn has_table(&self, py: Python<'_>, doctype: Bound<'_, PyAny>) -> PyResult<bool> {
        self.table_exists(py, doctype, true)
    }

    /// `get_db_table_columns(table)` (database.py:1395-1415).
    fn get_db_table_columns<'py>(
        &self,
        py: Python<'py>,
        table: &str,
    ) -> PyResult<Bound<'py, PyAny>> {
        db::get_db_table_columns(py, self, table)
    }

    /// `get_table_columns(doctype)` (database.py:1417-1422).
    fn get_table_columns<'py>(
        slf: &Bound<'py, Self>,
        doctype: Bound<'py, PyAny>,
    ) -> PyResult<Bound<'py, PyAny>> {
        slf.get().table_columns(slf, &doctype)
    }

    /// `has_column(doctype, column)` (database.py:1424-1426).
    fn has_column<'py>(
        slf: &Bound<'py, Self>,
        doctype: Bound<'py, PyAny>,
        column: Bound<'py, PyAny>,
    ) -> PyResult<bool> {
        slf.get().table_columns(slf, &doctype)?.contains(column)
    }

    /// `get_column_type(doctype, column)` (mysqlclient.py:400-414).
    fn get_column_type<'py>(
        &self,
        py: Python<'py>,
        doctype: Bound<'py, PyAny>,
        column: Bound<'py, PyAny>,
    ) -> PyResult<Bound<'py, PyAny>> {
        db::get_column_type(py, self, &doctype, &column)
    }

    /// `has_index(table_name, index_name)` (mysqlclient.py:416-420).
    fn has_index<'py>(
        &self,
        py: Python<'py>,
        table_name: Bound<'py, PyAny>,
        index_name: Bound<'py, PyAny>,
    ) -> PyResult<Bound<'py, PyAny>> {
        self.index_rows(
            py,
            &table_name.str()?.to_cow()?,
            &index_name.str()?.to_cow()?,
        )
    }

    /// `get_column_index(table_name, fieldname, unique=False)` (mysqlclient.py:422-454).
    #[pyo3(signature = (table_name, fieldname, unique=false))]
    fn get_column_index<'py>(
        &self,
        py: Python<'py>,
        table_name: Bound<'py, PyAny>,
        fieldname: Bound<'py, PyAny>,
        unique: bool,
    ) -> PyResult<Bound<'py, PyAny>> {
        let t = table_name.str()?.to_cow()?.into_owned();
        let q = format!(
            "SHOW INDEX FROM `{t}`\n\t\t\t\tWHERE Column_name = BINARY \"{}\"\n\t\t\t\t\tAND Seq_in_index = 1\n\t\t\t\t\tAND Non_unique={}\n\t\t\t\t\tAND Index_type != 'FULLTEXT'\n\t\t\t\t",
            fieldname.str()?.to_cow()?,
            i64::from(!unique)
        );
        let mut o = db::Opts::new();
        o.as_dict = true;
        let indexes = db::sql(
            self,
            None,
            py,
            &pyo3::types::PyString::new(py, &q).into_any(),
            o,
        )?;
        for index in indexes.try_iter()? {
            let index = index?;
            let q = format!(
                "SHOW INDEX FROM `{t}`\n\t\t\t\t\tWHERE Key_name = \"{}\"\n\t\t\t\t\t\tAND Seq_in_index = 2\n\t\t\t\t\t",
                index.getattr("Key_name")?.str()?.to_cow()?
            );
            let mut o = db::Opts::new();
            o.as_dict = true;
            let clustered = db::sql(
                self,
                None,
                py,
                &pyo3::types::PyString::new(py, &q).into_any(),
                o,
            )?;
            if !clustered.is_truthy()? {
                return Ok(index);
            }
        }
        Ok(py.None().into_bound(py))
    }

    /// `get_index_name(fields)` (database.py:1440-1444).
    #[staticmethod]
    fn get_index_name<'py>(
        py: Python<'py>,
        fields: Bound<'py, PyAny>,
    ) -> PyResult<Bound<'py, PyAny>> {
        db::get_index_name(py, &fields)
    }

    /// `add_index(doctype, fields, index_name=None)` (mysqlclient.py:456-480). The Property
    /// Setter stock makes for a one-field index outside install and migrate is not built: that
    /// case fails before anything is sent.
    #[pyo3(signature = (doctype, fields, index_name=None))]
    fn add_index(
        &self,
        py: Python<'_>,
        doctype: Bound<'_, PyAny>,
        fields: Bound<'_, PyAny>,
        index_name: Option<Bound<'_, PyAny>>,
    ) -> PyResult<()> {
        let index_name = match index_name.filter(|i| i.is_truthy().unwrap_or(false)) {
            Some(i) => i,
            None => db::get_index_name(py, &fields)?,
        };
        let table = py
            .module("frappe.utils")?
            .getattr("get_table_name")?
            .call1((&doctype,))?;
        let (t, i) = (
            table.str()?.to_cow()?.into_owned(),
            index_name.str()?.to_cow()?.into_owned(),
        );
        if self.index_rows(py, &t, &i)?.is_truthy()? {
            return Ok(());
        }
        let flags = py.module("frappe")?.getattr("flags")?;
        if fields.len()? == 1
            && !(flags.getattr("in_install")?.is_truthy()?
                || flags.getattr("in_migrate")?.is_truthy()?)
        {
            return Err(db::not_built(
                "add_index on one field outside install and migrate (its Property Setter, mysqlclient.py:472-480)",
            ));
        }
        self.commit(py, false)?;
        let cols = db::index_columns(py, &fields, self.is_pymysql(py)?)?;
        self.sql_text(
            py,
            &format!("ALTER TABLE `{t}`\n\t\t\t\tADD INDEX IF NOT EXISTS `{i}`({cols})"),
        )
    }

    /// `add_unique(doctype, fields, constraint_name=None)` (mysqlclient.py:482-497).
    #[pyo3(signature = (doctype, fields, constraint_name=None))]
    fn add_unique(
        &self,
        py: Python<'_>,
        doctype: Bound<'_, PyAny>,
        fields: Bound<'_, PyAny>,
        constraint_name: Option<Bound<'_, PyAny>>,
    ) -> PyResult<()> {
        let fields = if fields.is_instance_of::<pyo3::types::PyString>() {
            PyList::new(py, [fields])?.into_any()
        } else {
            fields
        };
        let constraint = match constraint_name.filter(|c| c.is_truthy().unwrap_or(false)) {
            Some(c) => c.str()?.to_cow()?.into_owned(),
            None => format!(
                "unique_{}",
                pyo3::types::PyString::new(py, "_")
                    .call_method1("join", (&fields,))?
                    .str()?
                    .to_cow()?
            ),
        };
        let dt = doctype.str()?.to_cow()?.into_owned();
        let mut o = db::Opts::new();
        o.values = Some(PyTuple::new(py, [format!("tab{dt}"), constraint.clone()])?.into_any());
        let q = pyo3::types::PyString::new(
            py,
            "select CONSTRAINT_NAME from information_schema.TABLE_CONSTRAINTS\n\t\t\twhere table_name=%s and constraint_type='UNIQUE' and CONSTRAINT_NAME=%s",
        )
        .into_any();
        if db::sql(self, None, py, &q, o)?.is_truthy()? {
            return Ok(());
        }
        self.commit(py, false)?;
        let cols = db::index_columns(py, &fields, self.is_pymysql(py)?)?;
        self.sql_text(
            py,
            &format!("alter table `tab{dt}`\n\t\t\t\t\tadd unique `{constraint}`({cols})"),
        )
    }

    /// `change_column_type(doctype, column, type, nullable=False)` (mysqlclient.py:283-288).
    #[pyo3(signature = (doctype, column, r#type, nullable=false))]
    fn change_column_type(
        &self,
        py: Python<'_>,
        doctype: Bound<'_, PyAny>,
        column: Bound<'_, PyAny>,
        r#type: Bound<'_, PyAny>,
        nullable: bool,
    ) -> PyResult<()> {
        let table = py
            .module("frappe.utils")?
            .getattr("get_table_name")?
            .call1((&doctype,))?;
        let null = if nullable { "" } else { "NOT NULL" };
        let q = format!(
            "ALTER TABLE `{}` MODIFY `{}` {} {null}",
            table.str()?.to_cow()?,
            column.str()?.to_cow()?,
            r#type.str()?.to_cow()?
        );
        self.ddl(py, &pyo3::types::PyString::new(py, &q).into_any(), false)
    }

    /// `truncate(doctype)` (database.py:1478-1484).
    fn truncate(&self, py: Python<'_>, doctype: Bound<'_, PyAny>) -> PyResult<()> {
        let table = py
            .module("frappe.utils")?
            .getattr("get_table_name")?
            .call1((&doctype,))?;
        let q = format!("truncate `{}`", table.str()?.to_cow()?);
        self.ddl(py, &pyo3::types::PyString::new(py, &q).into_any(), false)
    }

    /// `bulk_insert(doctype, fields, values, ignore_duplicates=False, *, chunk_size=1000)`.
    #[pyo3(signature = (doctype, fields, values, ignore_duplicates=false, *, chunk_size=1000))]
    fn bulk_insert(
        &self,
        py: Python<'_>,
        doctype: Bound<'_, PyAny>,
        fields: Bound<'_, PyAny>,
        values: Bound<'_, PyAny>,
        ignore_duplicates: bool,
        chunk_size: usize,
    ) -> PyResult<()> {
        db::bulk_insert(
            py,
            &doctype,
            &fields,
            &values,
            ignore_duplicates,
            chunk_size,
        )
    }

    /// `bulk_update(doctype, doc_updates, *, chunk_size=100, modified=None, modified_by=None,
    /// update_modified=True, debug=False)`.
    #[pyo3(signature = (doctype, doc_updates, *, chunk_size=100, modified=None, modified_by=None, update_modified=true, debug=false))]
    #[allow(clippy::too_many_arguments)]
    fn bulk_update(
        &self,
        py: Python<'_>,
        doctype: Bound<'_, PyAny>,
        doc_updates: Bound<'_, PyAny>,
        chunk_size: usize,
        modified: Option<Bound<'_, PyAny>>,
        modified_by: Option<Bound<'_, PyAny>>,
        update_modified: bool,
        debug: bool,
    ) -> PyResult<()> {
        db::bulk_update(
            py,
            &doctype,
            &doc_updates,
            chunk_size,
            modified,
            modified_by,
            update_modified,
            debug,
        )
    }

    /// `estimate_count(doctype)` (database.py:1369-1381).
    fn estimate_count<'py>(
        &self,
        py: Python<'py>,
        doctype: Bound<'py, PyAny>,
    ) -> PyResult<Bound<'py, PyAny>> {
        db::estimate_count(py, self, &doctype)
    }

    /// `unbuffered_cursor()` (mysqlclient.py:557-570).
    fn unbuffered_cursor(slf: &Bound<'_, Self>) -> db::UnbufferedCursor {
        db::unbuffered(slf.clone().into_any().unbind())
    }

    /// `get_default(key, parent="__default")` (database.py:1135-1138).
    #[pyo3(signature = (key, parent="__default"))]
    fn get_default<'py>(
        &self,
        py: Python<'py>,
        key: Bound<'py, PyAny>,
        parent: &str,
    ) -> PyResult<Bound<'py, PyAny>> {
        db::get_default(py, &key, parent)
    }

    /// `set_global(key, val, user="__global")` (database.py:1153-1155).
    #[pyo3(signature = (key, val, user=None))]
    fn set_global<'py>(
        slf: &Bound<'py, Self>,
        key: Bound<'py, PyAny>,
        val: Bound<'py, PyAny>,
        user: Option<Bound<'py, PyAny>>,
    ) -> PyResult<()> {
        let user = user.unwrap_or_else(|| utils::s(slf.py(), "__global"));
        slf.call_method1("set_default", (key, val, user))?;
        Ok(())
    }

    /// `set_default(key, val, parent="__default", parenttype=None)` (database.py:1166-1169).
    #[staticmethod]
    #[pyo3(signature = (key, val, parent=defaults::Parent::Default, parenttype=None))]
    fn set_default<'py>(
        py: Python<'py>,
        key: Bound<'py, PyAny>,
        val: Bound<'py, PyAny>,
        parent: defaults::Parent<'py>,
        parenttype: Option<Bound<'py, PyAny>>,
    ) -> PyResult<()> {
        defaults::through_db(py, "set_default", key, val, parent, parenttype)
    }

    /// `add_default(key, val, parent="__default", parenttype=None)` (database.py:1171-1174).
    #[staticmethod]
    #[pyo3(signature = (key, val, parent=defaults::Parent::Default, parenttype=None))]
    fn add_default<'py>(
        py: Python<'py>,
        key: Bound<'py, PyAny>,
        val: Bound<'py, PyAny>,
        parent: defaults::Parent<'py>,
        parenttype: Option<Bound<'py, PyAny>>,
    ) -> PyResult<()> {
        defaults::through_db(py, "add_default", key, val, parent, parenttype)
    }

    /// `get_global(key, user="__global")` (database.py:1157-1159).
    #[pyo3(signature = (key, user="__global"))]
    fn get_global<'py>(
        &self,
        py: Python<'py>,
        key: Bound<'py, PyAny>,
        user: &str,
    ) -> PyResult<Bound<'py, PyAny>> {
        db::get_default(py, &key, user)
    }

    /// `get_defaults(key=None, parent="__default")` (database.py:1176-1186).
    #[staticmethod]
    #[pyo3(signature = (key=None, parent="__default"))]
    fn get_defaults<'py>(
        py: Python<'py>,
        key: Option<Bound<'py, PyAny>>,
        parent: &str,
    ) -> PyResult<Bound<'py, PyAny>> {
        db::get_defaults(py, key.as_ref(), parent)
    }

    #[getter]
    fn transaction_writes(&self) -> u64 {
        self.with_state(|state| state.writes())
    }

    #[setter]
    fn set_transaction_writes(&self, value: u64) {
        self.with_state(|state| state.set_writes(value))
    }

    /// `MAX_WRITES_PER_TRANSACTION` (database.py:101, :498-499).
    #[getter(MAX_WRITES_PER_TRANSACTION)]
    fn get_max_writes(&self) -> u64 {
        self.with_state(|state| state.max_writes())
    }

    #[setter(MAX_WRITES_PER_TRANSACTION)]
    fn set_max_writes(&self, value: u64) {
        self.with_state(|state| state.set_max_writes(value))
    }

    #[getter(auto_commit_on_many_writes)]
    fn get_auto_commit(&self, py: Python<'_>) -> Py<PyAny> {
        self.auto_commit_on_many_writes
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone_ref(py)
    }

    #[setter(auto_commit_on_many_writes)]
    fn set_auto_commit(&self, value: Py<PyAny>) {
        *self
            .auto_commit_on_many_writes
            .lock()
            .unwrap_or_else(|p| p.into_inner()) = value;
    }

    // The error checks of `MariaDBExceptionUtil` (mysqlclient.py:16-109).

    #[staticmethod]
    fn is_deadlocked<'py>(e: Bound<'py, PyAny>) -> PyResult<Bound<'py, PyAny>> {
        db::args_match(e.py(), &e, &[db::ER_LOCK_DEADLOCK, db::ER_CHECKREAD])
    }

    #[staticmethod]
    fn is_timedout<'py>(e: Bound<'py, PyAny>) -> PyResult<Bound<'py, PyAny>> {
        db::args_match(e.py(), &e, &[db::ER_LOCK_WAIT_TIMEOUT])
    }

    #[staticmethod]
    fn is_read_only_mode_error<'py>(e: Bound<'py, PyAny>) -> PyResult<Bound<'py, PyAny>> {
        db::args_match(e.py(), &e, &[db::ER_CANT_EXECUTE_IN_READ_ONLY_TRANSACTION])
    }

    #[staticmethod]
    fn is_table_missing<'py>(e: Bound<'py, PyAny>) -> PyResult<Bound<'py, PyAny>> {
        db::args_match(e.py(), &e, &[db::ER_NO_SUCH_TABLE])
    }

    #[staticmethod]
    fn is_missing_table<'py>(e: Bound<'py, PyAny>) -> PyResult<Bound<'py, PyAny>> {
        db::args_match(e.py(), &e, &[db::ER_NO_SUCH_TABLE])
    }

    #[staticmethod]
    fn is_missing_column<'py>(e: Bound<'py, PyAny>) -> PyResult<Bound<'py, PyAny>> {
        db::args_match(e.py(), &e, &[db::ER_BAD_FIELD_ERROR])
    }

    #[staticmethod]
    fn is_duplicate_fieldname<'py>(e: Bound<'py, PyAny>) -> PyResult<Bound<'py, PyAny>> {
        db::args_match(e.py(), &e, &[db::ER_DUP_FIELDNAME])
    }

    #[staticmethod]
    fn is_duplicate_entry<'py>(e: Bound<'py, PyAny>) -> PyResult<Bound<'py, PyAny>> {
        db::args_match(e.py(), &e, &[db::ER_DUP_ENTRY])
    }

    #[staticmethod]
    fn is_access_denied<'py>(e: Bound<'py, PyAny>) -> PyResult<Bound<'py, PyAny>> {
        db::args_match(e.py(), &e, &[db::ER_ACCESS_DENIED_ERROR])
    }

    #[staticmethod]
    fn cant_drop_field_or_key<'py>(e: Bound<'py, PyAny>) -> PyResult<Bound<'py, PyAny>> {
        db::args_match(e.py(), &e, &[db::ER_CANT_DROP_FIELD_OR_KEY])
    }

    #[staticmethod]
    fn is_syntax_error<'py>(e: Bound<'py, PyAny>) -> PyResult<Bound<'py, PyAny>> {
        db::args_match(e.py(), &e, &[db::ER_PARSE_ERROR])
    }

    #[staticmethod]
    fn is_statement_timeout<'py>(e: Bound<'py, PyAny>) -> PyResult<Bound<'py, PyAny>> {
        db::args_match(e.py(), &e, &[db::ER_STATEMENT_TIMEOUT])
    }

    #[staticmethod]
    fn is_data_too_long<'py>(e: Bound<'py, PyAny>) -> PyResult<Bound<'py, PyAny>> {
        db::args_match(e.py(), &e, &[db::ER_DATA_TOO_LONG])
    }

    #[staticmethod]
    fn is_data_truncated<'py>(e: Bound<'py, PyAny>) -> PyResult<Bound<'py, PyAny>> {
        db::args_match(e.py(), &e, &[db::ER_TRUNCATED_WRONG_VALUE])
    }

    #[staticmethod]
    fn is_db_table_size_limit<'py>(e: Bound<'py, PyAny>) -> PyResult<Bound<'py, PyAny>> {
        db::args_match(e.py(), &e, &[db::ER_TOO_BIG_ROWSIZE])
    }

    /// `is_missing_table_or_column(e)` (database.py:1452-1453).
    fn is_missing_table_or_column<'py>(&self, e: Bound<'py, PyAny>) -> PyResult<Bound<'py, PyAny>> {
        let column = db::args_match(e.py(), &e, &[db::ER_BAD_FIELD_ERROR])?;
        if column.is_truthy()? {
            return Ok(column);
        }
        db::args_match(e.py(), &e, &[db::ER_NO_SUCH_TABLE])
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
                // the server rolls an open transaction back
                self.end_meta_txn(py)?;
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
/// `get_values`' arguments from a Python call (database.py:538-640).
#[allow(clippy::too_many_arguments)]
fn values_args<'py>(
    py: Python<'py>,
    doctype: engine::TableArg<'py>,
    filters: Option<Bound<'py, PyAny>>,
    fieldname: Option<Bound<'py, PyAny>>,
    ignore: engine::Truth,
    as_dict: engine::Truth,
    debug: engine::Truth,
    order_by: engine::OrderArg,
    update: Option<Bound<'py, PyAny>>,
    cache: engine::Truth,
    for_update: engine::Truth,
    run: engine::Truth,
    pluck: engine::Truth,
    distinct: engine::Truth,
    limit: Option<Bound<'py, PyAny>>,
    skip_locked: engine::Truth,
    wait: engine::Truth,
) -> PyResult<engine::Values<'py>> {
    let mut v = engine::Values::default_for(py);
    v.doctype = doctype.name;
    v.table = doctype.table;
    v.filters = filters;
    if let Some(f) = fieldname {
        v.fieldname = f;
    }
    v.ignore = ignore.0;
    v.as_dict = as_dict.0;
    v.debug = debug.0;
    v.order_by = order_by.resolve(py);
    v.update = update;
    v.cache = cache.0;
    v.for_update = for_update.0;
    v.run = run.0;
    v.pluck = pluck.0;
    v.distinct = distinct.0;
    v.limit = limit;
    v.skip_locked = skip_locked.0;
    v.wait = wait.0;
    Ok(v)
}

pub(crate) fn current_db_opt<'py>(py: Python<'py>) -> PyResult<Option<Bound<'py, Database>>> {
    let db = py.module("frappe")?.getattr("local")?.getattr_opt("db")?;
    Ok(db.and_then(|d| d.cast_into::<Database>().ok()))
}

pub(crate) fn current_db<'py>(py: Python<'py>) -> PyResult<Bound<'py, Database>> {
    let not_connected =
        || PyRuntimeError::new_err("no database in this context; call frappe.connect() first");
    py.module("frappe")?
        .getattr("local")?
        .getattr("db")
        .map_err(|e| {
            // RecursionError passes: it does not mean that there is no database.
            if e.is_instance_of::<PyAttributeError>(py) {
                not_connected()
            } else {
                e
            }
        })?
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
    imports::init(py)?;
    module.add_class::<Database>()?;
    module.add_function(wrap_pyfunction!(recursive_defaultdict, module)?)?;
    db::register(module)?;
    qb::register(module)?;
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
    engine::register(module)?;
    serve::register(module)?;
    jobs::register(module)?;
    queues::register(module)?;
    scheduler::register(module)?;
    nestedset::register(module)?;
    password::register(module)?;
    sessions::register(module)?;
    user_utils::register(module)?;
    formatters::register(module)?;
    trace::register(module)?;
    cache::register(module)?;
    cache_manager::register(module)?;
    utils_misc::register(module)?;
    global_search::register(module)?;
    goal::register(module)?;
    xlsx::register(module)?;
    doc_print::register(module)?;
    files::register(module)?;
    oauth::register(module)?;
    pdf::register(module)?;
    safe_exec::register(module)?;
    stock_attributes::register(module)?;
    templates::register(module)?;
    utils_data::register(module)?;
    filters::register(module)?;
    redis_wrapper::register(module)?;
    shared_value::register(module)?;
    permissions::register(module)?;
    model::register(module)?;
    links::register(module)?;
    mapper::register(module)?;
    model_utils::register(module)?;
    rename::register(module)?;
    workflow::register(module)?;
    sync::register(module)?;
    comment::register(module)?;
    naming::register(module)?;
    notifications::register(module)?;
    desk::register(module)?;
    desk_event::register(module)?;
    desk_search::register(module)?;
    desk_user::register(module)?;
    desk_assign::register(module)?;
    desk_form::register(module)?;
    desk_linked::register(module)?;
    desk_load::register(module)?;
    desk_counts::register(module)?;
    bulk_update::register(module)?;
    after_response::register(module)?;
    form_meta::register(module)?;
    fieldlevel::register(module)?;
    version::register(module)?;
    typing_validations::register(module)?;
    report::register(module)?;
    report_doc::register(module)?;
    doc_db_set::register(module)?;
    permission_log::register(module)?;
    share::register(module)?;
    user_permission::register(module)?;
    report_export::register(module)?;
    // Prepared reports and File insert (batch 5d, second part).
    prepared_report::register(module)?;
    file_doc::register(module)?;
    // BOT-03 batch 5e
    defaults::register(module)?;
    doctype_cache::register(module)?;
    kanban_board::register(module)?;
    setup_records::register(module)?;
    setup_wizard::register(module)?;
    user_doc::register(module)?;
    // BOT-03 batch 6b2
    client::register(module)?;
    doc_method::register(module)?;
    // BOT-03 batch 6b1
    attach::register(module)?;
    contact::register(module)?;
    address::register(module)?;
    let utils = PyModule::new(py, "utils")?;
    utils::register_utils(&utils)?;
    utils_date::register_dates(&utils)?;
    module.add_submodule(&utils)?;
    translate::register(module)?;
    Ok(())
}
