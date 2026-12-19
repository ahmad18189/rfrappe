//! `frappe._core`: prototype of the Rust core inside a CPython worker.
//!
//! Scope is the G1 proof (SRS p.31) under decision 0001: a `Database` object
//! that owns one connection's lease and transaction state, and a document
//! insert sequenced in Rust that calls Python controller hooks which may
//! re-enter `frappe` (ARC-01, ARC-04, DBQ-01).
//!
//! Rules this module keeps:
//! - Importing it does nothing but register types: no socket, thread or runtime.
//! - No lock is held while Python runs. State is touched in short critical
//!   sections that end before any call into the driver or a controller.
//! - The transitional Python driver does the wire I/O; Rust decides what may be sent.

use frappe_core::txn::{classify, TxnError, TxnState};
use pyo3::create_exception;
use pyo3::exceptions::{PyRuntimeError, PyValueError};
use pyo3::prelude::*;
use pyo3::types::{PyDict, PyList, PyTuple};
use std::sync::Mutex;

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
fn frappe_exception<'py, A>(py: Python<'py>, name: &str, args: A) -> PyErr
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

fn quote_identifier(name: &str) -> PyResult<String> {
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

/// One database connection and its transaction. `frappe.local.db` holds one of
/// these per context; a context may create a second one and rebind it.
#[pyclass(frozen, module = "frappe._core")]
struct Database {
    conn: Py<PyAny>,
    state: Mutex<TxnState>,
    trace: Mutex<Vec<String>>,
    pid: u32,
    connection_id: u64,
}

impl Database {
    fn with_state<T>(&self, f: impl FnOnce(&mut TxnState) -> T) -> T {
        let mut guard = self
            .state
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        f(&mut guard)
    }

    fn note(&self, event: String) {
        self.trace
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .push(event);
    }

    /// The only path to the wire. Checks process identity and transaction
    /// state first; an error from either means nothing was sent.
    fn execute<'py>(
        &self,
        py: Python<'py>,
        query: &str,
        values: Option<&Bound<'py, PyAny>>,
        as_dict: bool,
    ) -> PyResult<Py<PyAny>> {
        if std::process::id() != self.pid {
            return Err(InheritedConnectionError::new_err(format!(
                "connection {} belongs to process {}",
                self.connection_id, self.pid
            )));
        }
        self.with_state(|state| state.before_query(classify(query)))
            .map_err(|err| match err {
                TxnError::ImplicitCommit => {
                    frappe_exception(py, "ImplicitCommitError", (err.to_string(), query))
                }
                TxnError::TooManyWrites => {
                    frappe_exception(py, "TooManyWritesError", (err.to_string(),))
                }
                TxnError::Closed => ClosedConnectionError::new_err(err.to_string()),
            })?;

        let cursor = self.conn.bind(py).call_method0("cursor")?;
        let result = fetch(py, &cursor, query, values, as_dict);
        let closed = cursor.call_method0("close");
        let rows = result?;
        closed?;
        Ok(rows)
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
    /// Take ownership of an open driver connection.
    #[new]
    fn new(py: Python<'_>, conn: Py<PyAny>) -> PyResult<Self> {
        let db = Self {
            conn,
            state: Mutex::new(TxnState::default()),
            trace: Mutex::new(Vec::new()),
            pid: std::process::id(),
            connection_id: 0,
        };
        let connection_id = db.rust_connection_id(py)?;
        Ok(Self {
            connection_id,
            ..db
        })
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

    /// `COMMIT`, then open the next transaction (database.py:1225-1245, non-chained form).
    fn commit(&self, py: Python<'_>) -> PyResult<()> {
        self.execute(py, "commit", None, false)?;
        self.execute(py, "start transaction", None, false)?;
        Ok(())
    }

    #[pyo3(signature = (*, save_point=None))]
    fn rollback(&self, py: Python<'_>, save_point: Option<&str>) -> PyResult<()> {
        match save_point {
            Some(name) => {
                check_savepoint(name)?;
                self.execute(py, &format!("rollback to savepoint {name}"), None, false)?;
            }
            None => {
                self.execute(py, "rollback", None, false)?;
                self.execute(py, "start transaction", None, false)?;
            }
        }
        Ok(())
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
        if !was_closed && std::process::id() == self.pid {
            self.conn.bind(py).call_method0("close")?;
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
    fn connection_id(&self) -> u64 {
        self.connection_id
    }

    #[getter]
    fn pid(&self) -> u32 {
        self.pid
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
}

/// The `Database` bound to the current Python context (`frappe.local.db`).
fn current_db<'py>(py: Python<'py>) -> PyResult<Bound<'py, Database>> {
    let not_connected =
        || PyRuntimeError::new_err("no database in this context; call frappe.connect() first");
    py.import("frappe")?
        .getattr("local")?
        .getattr("db")
        .map_err(|_| not_connected())?
        .cast_into::<Database>()
        .map_err(|_| not_connected())
}

fn run_hook(db: &Database, doc: &Bound<'_, PyAny>, doctype: &str, hook: &str) -> PyResult<()> {
    if doc.hasattr(hook)? {
        db.note(format!("py:{doctype}.{hook}"));
        doc.call_method0(hook)?;
    }
    Ok(())
}

/// Whether `err` is MariaDB's duplicate-key error (ER_DUP_ENTRY, 1062) from either driver.
///
/// mysqlclient and PyMySQL both expose their `IntegrityError` on the connection (the DB-API
/// optional extension), so the class is read from the connection in use rather than from a
/// named driver.
fn is_duplicate_entry(py: Python<'_>, db: &Database, err: &PyErr) -> bool {
    let integrity = db.conn.bind(py).getattr("IntegrityError");
    let Ok(integrity) = integrity else {
        return false;
    };
    err.is_instance(py, &integrity)
        && err
            .value(py)
            .getattr("args")
            .and_then(|args| args.get_item(0))
            .and_then(|code| code.extract::<i64>())
            .is_ok_and(|code| code == 1062)
}

fn db_insert(py: Python<'_>, db: &Database, doc: &Bound<'_, PyAny>, doctype: &str) -> PyResult<()> {
    let fields = doc
        .call_method0("as_dict")?
        .cast_into::<PyDict>()
        .map_err(|_| PyValueError::new_err("as_dict() must return a dict"))?;
    let mut columns = Vec::new();
    let mut values = Vec::new();
    for (key, value) in fields.iter() {
        let key: String = key.extract()?;
        if key == "doctype" {
            continue;
        }
        columns.push(quote_identifier(&key)?);
        values.push(value);
    }
    let placeholders = vec!["%s"; columns.len()].join(", ");
    let query = format!(
        "insert into {} ({}) values ({})",
        quote_identifier(&format!("tab{doctype}"))?,
        columns.join(", "),
        placeholders
    );
    let params = PyTuple::new(py, values)?;
    match db.execute(py, &query, Some(params.as_any()), false) {
        Ok(_) => Ok(()),
        Err(err) if is_duplicate_entry(py, db, &err) => {
            let name = doc.getattr("name")?;
            Err(frappe_exception(py, "DuplicateEntryError", (doctype, name)))
        }
        Err(err) => Err(err),
    }
}

/// Insert a document: Rust owns the order of steps, Python owns the hooks.
/// A hook may call back into `frappe`, including another insert; it sees the
/// same context and the same open transaction.
#[pyfunction]
fn insert_document(py: Python<'_>, doc: &Bound<'_, PyAny>) -> PyResult<()> {
    let database = current_db(py)?;
    let db = database.get();
    let doctype: String = doc.getattr("doctype")?.extract()?;

    db.note(format!("rust:insert_document {doctype}"));
    run_hook(db, doc, &doctype, "before_insert")?;
    run_hook(db, doc, &doctype, "validate")?;
    db.note(format!("rust:db_insert {doctype}"));
    db_insert(py, db, doc, &doctype)?;
    run_hook(db, doc, &doctype, "after_insert")?;
    db.note(format!("rust:insert_document:done {doctype}"));
    Ok(())
}

#[pymodule]
fn _core(module: &Bound<'_, PyModule>) -> PyResult<()> {
    let py = module.py();
    module.add_class::<Database>()?;
    module.add_function(wrap_pyfunction!(insert_document, module)?)?;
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
    Ok(())
}
