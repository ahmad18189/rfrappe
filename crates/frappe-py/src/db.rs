//! `frappe.db`'s statement path and its helpers (BOT-03 batch 2a, decision 0006).
//!
//! `sql` is stock's `Database.sql` (frappe:frappe/database/database.py:202-371) step for step:
//! the text the driver receives is the caller's text, stripped, with `ifnull(` written as
//! `coalesce(`, and the values go unchanged to the driver's `cursor.execute`, which interpolates
//! them (decision 0001 item 7, 0006 item 4). The helpers that stock builds with `frappe.qb` build
//! the same PyPika objects here and run them through `QueryBuilder.run`, so PyPika renders their
//! text (0006 item 1); the ones stock writes as literals keep stock's literal text, whitespace
//! included (frappe:frappe/database/mariadb/mysqlclient.py).
//!
//! Python's `re` and `str` methods are used where stock uses them, so case folding and
//! whitespace follow Python's rules, not Rust's.

use crate::imports::Modules;
use crate::qb::RunQuery;
use crate::{frappe_exception, Database};
use frappe_core::txn;
use pyo3::exceptions::{PyNotImplementedError, PyTypeError};
use pyo3::prelude::*;
use pyo3::types::{PyDict, PyList, PyString, PyTuple};
use std::collections::VecDeque;
use std::sync::Mutex;

type R<'py> = PyResult<Bound<'py, PyAny>>;

/// `SQL_ITERATOR_BATCH_SIZE` (database.py:78).
const SQL_ITERATOR_BATCH_SIZE: usize = 1000;

/// `DefaultOrderBy` (frappe:frappe/database/utils.py:20).
pub(crate) const DEFAULT_ORDER_BY: &str = "KEEP_DEFAULT_ORDERING";

pub(crate) fn not_built(what: &str) -> PyErr {
    PyNotImplementedError::new_err(format!("{what} is not implemented in RFrappe yet"))
}

pub(crate) fn frappe(py: Python<'_>) -> PyResult<Bound<'_, PyModule>> {
    py.module("frappe")
}

fn local(py: Python<'_>) -> R<'_> {
    frappe(py)?.getattr("local")
}

fn conf_get<'py>(py: Python<'py>, key: &str) -> R<'py> {
    local(py)?.getattr("conf")?.call_method1("get", (key,))
}

fn flag<'py>(py: Python<'py>, key: &str) -> PyResult<bool> {
    match local(py)?.getattr_opt("flags")? {
        Some(flags) if !flags.is_none() => flags.call_method1("get", (key,))?.is_truthy(),
        _ => Ok(false),
    }
}

/// `frappe.log(msg)` (frappe:frappe/__init__.py:373-378): stderr, and `frappe.local.debug_log`.
#[pyfunction]
pub(crate) fn frappe_log(py: Python<'_>, msg: Bound<'_, PyAny>) -> PyResult<()> {
    let sys = py.module("sys")?;
    let kwargs = PyDict::new(py);
    kwargs.set_item("file", sys.getattr("stderr")?)?;
    py.module("builtins")?
        .getattr("print")?
        .call((&msg,), Some(&kwargs))?;
    let text = py
        .module("frappe.utils.data")?
        .getattr("as_unicode")?
        .call1((&msg,))?;
    if let Some(log) = local(py)?.getattr_opt("debug_log")? {
        log.call_method1("append", (text,))?;
    }
    Ok(())
}

fn log_str(py: Python<'_>, msg: &str) -> PyResult<()> {
    frappe_log(py, PyString::new(py, msg).into_any())
}

/// `_(text)`, Rust's translation (crate::translate).
fn tr(py: Python<'_>, text: &str) -> PyResult<String> {
    frappe(py)?.getattr("_")?.call1((text,))?.extract()
}

/// The values `sql` was called with: `EmptyQueryValues` (none given) or what the caller gave.
pub(crate) struct Opts<'py> {
    pub values: Option<Bound<'py, PyAny>>,
    pub as_dict: bool,
    pub as_list: bool,
    pub debug: bool,
    pub ignore_ddl: bool,
    pub auto_commit: bool,
    pub update: Option<Bound<'py, PyAny>>,
    pub explain: bool,
    pub run: bool,
    pub pluck: bool,
    pub as_iterator: bool,
}

impl<'py> Opts<'py> {
    pub(crate) fn new() -> Self {
        Opts {
            values: None,
            as_dict: false,
            as_list: false,
            debug: false,
            ignore_ddl: false,
            auto_commit: false,
            update: None,
            explain: false,
            run: true,
            pluck: false,
            as_iterator: false,
        }
    }

    /// `sql(query, values=EmptyQueryValues, *, as_dict=0, ...)` (database.py:202-217), read
    /// from the call's arguments so an explicit `values=None` stays apart from no values.
    pub(crate) fn parse(
        py: Python<'py>,
        args: &Bound<'py, PyTuple>,
        kwargs: Option<&Bound<'py, PyDict>>,
    ) -> PyResult<Self> {
        let mut o = Opts::new();
        let empty = empty_query_values(py)?;
        match args.len() {
            0 => {}
            1 => o.values = Some(args.get_item(0)?),
            n => {
                return Err(PyTypeError::new_err(format!(
                    "Database.sql() takes from 2 to 3 positional arguments but {} were given",
                    n + 2
                )))
            }
        }
        if let Some(kw) = kwargs {
            for (k, v) in kw.iter() {
                let key: String = k.extract()?;
                match key.as_str() {
                    "values" => {
                        if o.values.is_some() {
                            return Err(PyTypeError::new_err(
                                "Database.sql() got multiple values for argument 'values'",
                            ));
                        }
                        o.values = Some(v);
                    }
                    "as_dict" => o.as_dict = v.is_truthy()?,
                    "as_list" => o.as_list = v.is_truthy()?,
                    "debug" => o.debug = v.is_truthy()?,
                    "ignore_ddl" => o.ignore_ddl = v.is_truthy()?,
                    "auto_commit" => o.auto_commit = v.is_truthy()?,
                    "update" => o.update = Some(v).filter(|u| !u.is_none()),
                    "explain" => o.explain = v.is_truthy()?,
                    "run" => o.run = v.is_truthy()?,
                    "pluck" => o.pluck = v.is_truthy()?,
                    "as_iterator" => o.as_iterator = v.is_truthy()?,
                    other => {
                        return Err(PyTypeError::new_err(format!(
                            "Database.sql() got an unexpected keyword argument '{other}'"
                        )))
                    }
                }
            }
        }
        if o.values.as_ref().is_some_and(|v| v.is(&empty)) {
            o.values = None;
        }
        Ok(o)
    }
}

/// `EmptyQueryValues` (frappe:frappe/database/utils.py:20): one object for the process.
pub(crate) fn empty_query_values(py: Python<'_>) -> R<'_> {
    static EMPTY: pyo3::sync::PyOnceLock<Py<PyAny>> = pyo3::sync::PyOnceLock::new();
    let v = EMPTY.get_or_try_init(py, || -> PyResult<Py<PyAny>> {
        Ok(py.module("builtins")?.getattr("object")?.call0()?.unbind())
    })?;
    Ok(v.bind(py).clone())
}

/// `get_query_type(query)` (frappe:frappe/database/utils.py:88-89).
pub(crate) fn query_type(query: &str) -> String {
    txn::query_type(query)
}

/// Python's `str.strip()`.
fn py_strip<'py>(s: &Bound<'py, PyAny>) -> R<'py> {
    s.call_method0("strip")
}

fn re_sub<'py>(
    py: Python<'py>,
    pattern: &str,
    repl: &str,
    s: &Bound<'py, PyAny>,
    ignorecase: bool,
) -> R<'py> {
    let re = py.module("re")?;
    let kwargs = PyDict::new(py);
    if ignorecase {
        kwargs.set_item("flags", re.getattr("IGNORECASE")?)?;
    }
    re.getattr("sub")?.call((pattern, repl, s), Some(&kwargs))
}

/// The error number of a driver error (`e.args[0]`), if it has one.
pub(crate) fn err_code(py: Python<'_>, err: &PyErr) -> Option<i64> {
    err.value(py)
        .getattr("args")
        .and_then(|a| a.get_item(0))
        .and_then(|c| c.extract::<i64>())
        .ok()
}

// MariaDB error numbers (MySQLdb.constants.ER, pymysql.constants.ER).
pub(crate) const ER_LOCK_DEADLOCK: i64 = 1213;
pub(crate) const ER_CHECKREAD: i64 = 1020;
pub(crate) const ER_LOCK_WAIT_TIMEOUT: i64 = 1205;
pub(crate) const ER_CANT_EXECUTE_IN_READ_ONLY_TRANSACTION: i64 = 1792;
pub(crate) const ER_NO_SUCH_TABLE: i64 = 1146;
pub(crate) const ER_BAD_FIELD_ERROR: i64 = 1054;
pub(crate) const ER_DUP_FIELDNAME: i64 = 1060;
pub(crate) const ER_DUP_ENTRY: i64 = 1062;
pub(crate) const ER_ACCESS_DENIED_ERROR: i64 = 1045;
pub(crate) const ER_CANT_DROP_FIELD_OR_KEY: i64 = 1091;
pub(crate) const ER_PARSE_ERROR: i64 = 1064;
pub(crate) const ER_STATEMENT_TIMEOUT: i64 = 1969;
pub(crate) const ER_DATA_TOO_LONG: i64 = 1406;
pub(crate) const ER_TRUNCATED_WRONG_VALUE: i64 = 1292;
pub(crate) const ER_TOO_BIG_ROWSIZE: i64 = 1118;

/// `e.args and e.args[0] in codes` (mysqlclient.py:16-110): the empty args tuple when there are
/// none, else a bool.
pub(crate) fn args_match<'py>(py: Python<'py>, e: &Bound<'py, PyAny>, codes: &[i64]) -> R<'py> {
    let args = e.getattr("args")?;
    if !args.is_truthy()? {
        return Ok(args);
    }
    let first = args.get_item(0)?;
    let hit = codes.iter().any(|c| first.eq(*c).unwrap_or(false));
    Ok(pyo3::types::PyBool::new(py, hit).to_owned().into_any())
}

fn code_is(py: Python<'_>, err: &PyErr, codes: &[i64]) -> bool {
    err_code(py, err).is_some_and(|c| codes.contains(&c))
}

/// Credentials masked before a statement is logged (frappe:frappe/database/utils.py:31-44,
/// 96-100), with stock's patterns through Python's `re`.
fn redact_credentials<'py>(py: Python<'py>, query: &Bound<'py, PyAny>) -> R<'py> {
    let re = py.module("re")?;
    let ic = re.getattr("IGNORECASE")?;
    let statement = re.getattr("compile")?.call1((
        r"\s*(?:(?:CREATE|ALTER)\s+(?:USER|ROLE)|SET\s+PASSWORD|GRANT)\b",
        &ic,
    ))?;
    if statement.call_method1("match", (query,))?.is_none() {
        return Ok(query.clone());
    }
    let pattern = re.getattr("compile")?.call1((
        r#"(?<![\w'"`])((?:IDENTIFIED\s+BY(?:\s+PASSWORD)?|PASSWORD)\s*\(?\s*)'(?:[^'\\]|\\.|'')*'"#,
        &ic,
    ))?;
    pattern.call_method1("sub", (r"\1'********'", query))
}

const DDL_QUERY_TYPES: [&str; 5] = ["alter", "drop", "create", "truncate", "rename"];
const QUERY_TYPES_FOR_LOG_TOUCHED_TABLES: [&str; 6] =
    ["insert", "delete", "update", "alter", "drop", "rename"];

/// `log_touched_tables` (database.py:1501-1528).
fn log_touched_tables(py: Python<'_>, query: &Bound<'_, PyAny>, query_type: &str) -> PyResult<()> {
    if !QUERY_TYPES_FOR_LOG_TOUCHED_TABLES.contains(&query_type) {
        return Ok(());
    }
    let re = py.module("re")?;
    let tables = PyList::empty(py);
    for pattern in [
        r#"([`"]?)(tab([A-Z]\w+))\1"#,
        r#"([`"])(tab([A-Z]\w+)( [A-Z]\w+)+)\1"#,
    ] {
        for groups in re.getattr("findall")?.call1((pattern, query))?.try_iter()? {
            tables.append(groups?.get_item(1)?)?;
        }
    }
    let flags = local(py)?.getattr("flags")?;
    let mut touched = flags.getattr("touched_tables")?;
    if touched.is_none() {
        touched = py.module("builtins")?.getattr("set")?.call0()?;
        flags.setattr("touched_tables", &touched)?;
    }
    touched.call_method1("update", (tables,))?;
    Ok(())
}

/// `get_print_sql_flag()` (database.py:1693-1699).
fn print_sql_flag(py: Python<'_>) -> PyResult<bool> {
    match crate::cache::get_shared(py, "flag_print_sql")? {
        Some(v) => v.is_truthy(),
        None => {
            crate::cache::set_shared(py, "flag_print_sql", &pyo3::types::PyBool::new(py, false))?;
            Ok(false)
        }
    }
}

/// `_log_query` (database.py:395-424).
fn log_query<'py>(
    py: Python<'py>,
    mogrified: &Bound<'py, PyAny>,
    query_type: &str,
    debug: bool,
) -> PyResult<()> {
    let conf = local(py)?.getattr("conf")?;
    let mut redacted: Option<Bound<'py, PyAny>> = None;
    let text = |redacted: &mut Option<Bound<'py, PyAny>>| -> R<'py> {
        if let Some(r) = redacted {
            return Ok(r.clone());
        }
        let r = redact_credentials(py, &mogrified.str()?.into_any())?;
        *redacted = Some(r.clone());
        Ok(r)
    };
    if conf.call_method1("get", ("allow_tests",))?.is_truthy()? && print_sql_flag(py)? {
        let q = text(&mut redacted)?;
        py.module("builtins")?.getattr("print")?.call1((q,))?;
    }
    if debug {
        let q = text(&mut redacted)?;
        frappe_log(py, q)?;
    }
    if conf.call_method1("get", ("logging",))?.eq(2)? {
        let q = text(&mut redacted)?;
        log_str(py, &format!("#### query\n{}\n####", q.str()?.to_cow()?))?;
    }
    if DDL_QUERY_TYPES.contains(&query_type) {
        let q = text(&mut redacted)?;
        database_logger(py)?.call_method1(
            "warning",
            (format!("DDL Query made to DB:\n{}", q.str()?.to_cow()?),),
        )?;
    }
    if flag(py, "in_migrate")? {
        let q = text(&mut redacted)?;
        log_touched_tables(py, &q, query_type)?;
    }
    Ok(())
}

/// `frappe.logger("database")` as `Database.__init__` sets it up (database.py:128-129), built as
/// `get_logger` builds it (frappe:frappe/utils/logger.py): one logger per site, not propagated,
/// with a rotating file handler on `logs/database.log` of the bench and of the site (100_000
/// bytes, 20 files), formatted `%(asctime)s %(levelname)s database %(message)s`, level WARNING.
/// The JSON format (`FRAPPE_LOG_FORMAT=json`) is not built and fails visibly.
fn database_logger(py: Python<'_>) -> R<'_> {
    let os = py.module("os")?;
    let environ = os.getattr("environ")?;
    if environ
        .call_method1("get", ("FRAPPE_LOG_FORMAT",))?
        .eq("json")?
    {
        return Err(not_built(
            "JSON log lines of frappe.utils.logger (FRAPPE_LOG_FORMAT=json)",
        ));
    }
    let logging = py.module("logging")?;
    let site = local(py)?
        .getattr_opt("site")?
        .filter(|s| s.is_truthy().unwrap_or(false));
    let site_name = match &site {
        Some(s) => s.str()?.to_cow()?.into_owned(),
        None => "all".to_string(),
    };
    let logger = logging
        .getattr("getLogger")?
        .call1((format!("database-{site_name}"),))?;
    if logger.getattr("handlers")?.is_truthy()? {
        return Ok(logger);
    }
    logger.call_method1("setLevel", ("WARNING",))?;
    logger.setattr("propagate", false)?;
    let formatter = logging
        .getattr("Formatter")?
        .call1(("%(asctime)s %(levelname)s database %(message)s",))?;
    let sites_path = match local(py)?.getattr_opt("sites_path")? {
        Some(p) if p.is_truthy()? => p,
        _ => PyString::new(py, ".").into_any(),
    };
    let join = os.getattr("path")?.getattr("join")?;
    let rotating = py
        .module("logging.handlers")?
        .getattr("RotatingFileHandler")?;
    let file_handler = |path: Bound<'_, PyAny>| -> PyResult<()> {
        let kw = PyDict::new(py);
        kw.set_item("maxBytes", 100_000)?;
        kw.set_item("backupCount", 20)?;
        let handler = if environ
            .call_method1("get", ("FRAPPE_STREAM_LOGGING",))?
            .is_truthy()?
        {
            logging.getattr("StreamHandler")?.call0()?
        } else {
            rotating.call((path,), Some(&kw))?
        };
        handler.call_method1("setFormatter", (&formatter,))?;
        logger.call_method1("addHandler", (handler,))?;
        Ok(())
    };
    file_handler(join.call1((&sites_path, "..", "logs", "database.log"))?)?;
    if let Some(site) = site {
        if !environ
            .call_method1("get", ("FRAPPE_STREAM_LOGGING",))?
            .is_truthy()?
        {
            file_handler(join.call1((&sites_path, site, "logs", "database.log"))?)?;
        }
    }
    Ok(logger)
}

/// How the rows of one statement come back.
#[derive(Clone, Copy)]
enum Shape {
    Pluck,
    Dict,
    List,
    Plain,
}

impl Shape {
    fn of(o: &Opts<'_>) -> Self {
        if o.pluck {
            Shape::Pluck
        } else if o.as_dict {
            Shape::Dict
        } else if o.as_list {
            Shape::List
        } else {
            Shape::Plain
        }
    }
}

fn column_names<'py>(
    py: Python<'py>,
    description: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyList>> {
    let names = PyList::empty(py);
    for column in description.try_iter()? {
        names.append(column?.get_item(0)?)?;
    }
    Ok(names)
}

fn make_dict<'py>(
    py: Python<'py>,
    names: &Bound<'py, PyList>,
    row: &Bound<'py, PyAny>,
    update: Option<&Bound<'py, PyAny>>,
) -> R<'py> {
    let zipped = py.module("builtins")?.getattr("zip")?.call1((names, row))?;
    let d = frappe(py)?.getattr("_dict")?.call1((zipped,))?;
    if let Some(u) = update {
        d.call_method1("update", (u,))?;
    }
    Ok(d)
}

/// `sql(...)` (database.py:202-371). `slf` is the Python `Database` when the call came from
/// Python (for `self.debug`), None for Rust's own statements.
pub(crate) fn sql<'py>(
    db: &Database,
    slf: Option<&Bound<'py, PyAny>>,
    py: Python<'py>,
    query: &Bound<'py, PyAny>,
    o: Opts<'py>,
) -> R<'py> {
    if query.is_instance(&py.module("pypika.queries")?.getattr("QueryBuilder")?)? {
        log_str(
            py,
            "Use run method to execute SQL queries generated by Query Builder",
        )?;
    }
    let debug = o.debug
        || match slf {
            Some(s) => match s.getattr_opt("debug")? {
                Some(d) => d.is_truthy()?,
                None => false,
            },
            None => false,
        };
    let text = query.str()?.into_any();
    if !o.run {
        return Ok(text);
    }
    let qtype = query_type(&text.str()?.to_cow()?);

    if o.explain {
        if debug && qtype == "select" {
            explain_query(db, py, &text, o.values.as_ref())?;
        }
        return Ok(py.None().into_bound(py));
    }

    let text = re_sub(py, r"ifnull\(", "coalesce(", &py_strip(&text)?, true)?;
    let link = db.link(py)?;
    db.check_transaction_status(py, &qtype, &text)?;
    if qtype == "create" || qtype == "drop" {
        crate::cache::delete_shared(py, "db_tables")?;
    }
    if o.auto_commit {
        db.commit(py, false)?;
    }
    let started = debug.then(std::time::Instant::now);

    let values = match &o.values {
        None => None,
        Some(v)
            if v.is_instance_of::<PyTuple>()
                || v.is_instance_of::<PyList>()
                || v.is_instance_of::<PyDict>() =>
        {
            Some(v.clone())
        }
        Some(v) => Some(PyTuple::new(py, [v.clone()])?.into_any()),
    };

    // database.py:287-288.
    let mut text = text;
    let trace = crate::report::monitor_get_trace_id(py)?;
    if trace.is_truthy()? {
        let pattern = crate::desk_assign::mattr(py, "frappe.monitor", "TRACE_ID_PATTERN")?;
        if pattern.call_method1("fullmatch", (&trace,))?.is_truthy()? {
            text = text.add(format!(" /* FRAPPE_TRACE_ID: {} */", trace.str()?))?;
        }
    }

    let cursor = db.cursor(py, &link)?;
    send(
        db,
        py,
        &cursor,
        &text,
        values.as_ref(),
        &qtype,
        debug,
        o.ignore_ddl,
    )?;
    if let Some(t) = started {
        log_str(
            py,
            &format!(
                "Execution time: {:.3} ms",
                t.elapsed().as_secs_f64() * 1000.0
            ),
        )?;
    }
    if o.auto_commit {
        db.commit(py, false)?;
    }

    let description = cursor.getattr("description")?;
    if !description.is_truthy()? {
        db.close_cursor(py, &cursor, false)?;
        return Ok(PyTuple::empty(py).into_any());
    }

    let shape = Shape::of(&o);
    if o.as_iterator {
        let names = column_names(py, &description)?;
        db.keep_cursor(py, &cursor);
        let it = SqlIterator {
            cursor: Mutex::new(Some(cursor.unbind())),
            names: names.unbind(),
            update: o.update.map(|u| u.unbind()),
            shape,
            batch: Mutex::new(VecDeque::new()),
        };
        return Ok(Py::new(py, it)?.into_bound(py).into_any());
    }

    let rows = cursor.call_method0("fetchall")?;
    let out = match shape {
        Shape::Pluck => {
            let out = PyList::empty(py);
            for r in rows.try_iter()? {
                out.append(r?.get_item(0)?)?;
            }
            out.into_any()
        }
        Shape::Dict => {
            let out = PyList::empty(py);
            if rows.is_truthy()? {
                let names = column_names(py, &description)?;
                for r in rows.try_iter()? {
                    out.append(make_dict(py, &names, &r?, o.update.as_ref())?)?;
                }
            }
            out.into_any()
        }
        Shape::List => {
            let out = PyList::empty(py);
            for r in rows.try_iter()? {
                out.append(PyList::new(
                    py,
                    r?.try_iter()?.collect::<PyResult<Vec<_>>>()?,
                )?)?;
            }
            out.into_any()
        }
        Shape::Plain => rows,
    };
    db.close_cursor(py, &cursor, false)?;
    Ok(out)
}

/// The one place RFrappe hands a statement to the driver, for `sql` and for the raw path of
/// `Database::execute`: the error handling, `last_query` and the query log are the
/// same whichever way a statement comes.
#[allow(clippy::too_many_arguments)]
pub(crate) fn send<'py>(
    db: &Database,
    py: Python<'py>,
    cursor: &Bound<'py, PyAny>,
    text: &Bound<'py, PyAny>,
    values: Option<&Bound<'py, PyAny>>,
    qtype: &str,
    debug: bool,
    ignore_ddl: bool,
) -> PyResult<()> {
    if let Err(e) = cursor.call_method1("execute", (text, values)) {
        let _ = db.close_cursor(py, cursor, false);
        handle_error(db, py, e, text, values, ignore_ddl)?;
    }
    let executed = cursor.getattr("_executed")?;
    let mogrified = if executed.is_instance_of::<pyo3::types::PyBytes>() {
        executed.call_method0("decode")?
    } else {
        executed
    };
    db.set_last_query(mogrified.str()?.to_cow()?.into_owned());
    db.set_description(cursor.getattr("description")?);
    log_query(py, &mogrified, qtype, debug)
}

/// The error branches of `sql` (database.py:286-327).
fn handle_error<'py>(
    db: &Database,
    py: Python<'py>,
    e: PyErr,
    query: &Bound<'py, PyAny>,
    values: Option<&Bound<'py, PyAny>>,
    ignore_ddl: bool,
) -> PyResult<()> {
    if code_is(py, &e, &[ER_PARSE_ERROR]) {
        let vals = match values {
            Some(v) if v.is_truthy()? => v.str()?.to_cow()?.into_owned(),
            _ => String::new(),
        };
        log_str(
            py,
            &format!("Syntax error in query:\n{} {vals}", query.str()?.to_cow()?),
        )?;
    } else if code_is(py, &e, &[ER_LOCK_DEADLOCK, ER_CHECKREAD]) {
        let err = frappe_exception(py, "QueryDeadlockError", (e.value(py),));
        err.set_cause(py, Some(e));
        return Err(err);
    } else if code_is(py, &e, &[ER_LOCK_WAIT_TIMEOUT]) {
        let err = frappe_exception(py, "QueryTimeoutError", (e.value(py),));
        err.set_cause(py, Some(e));
        return Err(err);
    } else if code_is(py, &e, &[ER_CANT_EXECUTE_IN_READ_ONLY_TRANSACTION]) {
        let message = tr(py, "Site is running in read only mode for maintenance or site update, this action can not be performed right now. Please try again later.")?;
        let kwargs = PyDict::new(py);
        kwargs.set_item("title", tr(py, "In Read Only Mode")?)?;
        kwargs.set_item("exc", frappe(py)?.getattr("InReadOnlyMode")?)?;
        frappe(py)?
            .getattr("throw")?
            .call((message,), Some(&kwargs))?;
        return Err(e);
    } else if db.is_programming_error(py, &e) {
        if conf_get(py, "developer_mode")?.is_truthy()? {
            py.module("traceback")?.call_method0("print_stack")?;
            let pair = PyTuple::new(
                py,
                [
                    query.clone(),
                    values.cloned().unwrap_or_else(|| py.None().into_bound(py)),
                ],
            )?;
            log_str(py, &format!("Error in query:\n{}", pair.str()?.to_cow()?))?;
        }
        return Err(e);
    }
    if !(ignore_ddl
        && code_is(
            py,
            &e,
            &[
                ER_BAD_FIELD_ERROR,
                ER_NO_SUCH_TABLE,
                ER_CANT_DROP_FIELD_OR_KEY,
            ],
        ))
    {
        return Err(e);
    }
    Ok(())
}

/// `explain_query` (database.py:451-461).
fn explain_query<'py>(
    db: &Database,
    py: Python<'py>,
    query: &Bound<'py, PyAny>,
    values: Option<&Bound<'py, PyAny>>,
) -> PyResult<()> {
    log_str(py, "--- query explain ---")?;
    let mut o = Opts::new();
    o.values = values.cloned();
    o.as_dict = true;
    let q = PyString::new(py, &format!("EXPLAIN {}", query.str()?.to_cow()?)).into_any();
    match sql(db, None, py, &q, o) {
        Err(e) => log_str(
            py,
            &format!("error in query explain: {}", e.value(py).str()?.to_cow()?),
        )?,
        Ok(results) => {
            let kwargs = PyDict::new(py);
            kwargs.set_item("indent", 1)?;
            let dumped = py
                .module("json")?
                .getattr("dumps")?
                .call((results,), Some(&kwargs))?;
            frappe_log(py, dumped)?;
            log_str(py, "--- query explain end ---")?;
        }
    }
    Ok(())
}

/// `_return_as_iterator` (database.py:347-368): rows in batches of `SQL_ITERATOR_BATCH_SIZE`.
#[pyclass(frozen, module = "frappe._core")]
pub(crate) struct SqlIterator {
    cursor: Mutex<Option<Py<PyAny>>>,
    names: Py<PyList>,
    update: Option<Py<PyAny>>,
    shape: Shape,
    batch: Mutex<VecDeque<Py<PyAny>>>,
}

#[pymethods]
impl SqlIterator {
    fn __iter__(slf: Py<Self>) -> Py<Self> {
        slf
    }

    fn __next__<'py>(&self, py: Python<'py>) -> PyResult<Option<Bound<'py, PyAny>>> {
        loop {
            let next = self
                .batch
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .pop_front();
            if let Some(row) = next {
                let row = row.into_bound(py);
                return Ok(Some(match self.shape {
                    Shape::Pluck => row.get_item(0)?,
                    Shape::Dict => make_dict(
                        py,
                        self.names.bind(py),
                        &row,
                        self.update.as_ref().map(|u| u.bind(py)),
                    )?,
                    Shape::List => {
                        PyList::new(py, row.try_iter()?.collect::<PyResult<Vec<_>>>()?)?.into_any()
                    }
                    Shape::Plain => {
                        let msg = tr(
                            py,
                            "`as_iterator` only works with `as_list=True` or `as_dict=True`",
                        )?;
                        frappe(py)?.getattr("throw")?.call1((msg,))?;
                        return Ok(None);
                    }
                }));
            }
            let cursor = self
                .cursor
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .as_ref()
                .map(|c| c.clone_ref(py));
            let Some(cursor) = cursor else {
                return Ok(None);
            };
            let rows = cursor
                .bind(py)
                .call_method1("fetchmany", (SQL_ITERATOR_BATCH_SIZE,))?;
            if !rows.is_truthy()? {
                *self.cursor.lock().unwrap_or_else(|p| p.into_inner()) = None;
                return Ok(None);
            }
            let mut batch = self.batch.lock().unwrap_or_else(|p| p.into_inner());
            for r in rows.try_iter()? {
                batch.push_back(r?.unbind());
            }
        }
    }
}

/// `unbuffered_cursor()` (mysqlclient.py:557-570): statements in the block use the driver's
/// `SSCursor`; the cursors are closed when the block ends.
#[pyclass(frozen, module = "frappe._core")]
pub(crate) struct UnbufferedCursor {
    db: Py<PyAny>,
}

#[pymethods]
impl UnbufferedCursor {
    fn __enter__(&self, py: Python<'_>) -> PyResult<()> {
        let db = self.db.bind(py).cast::<Database>()?.get();
        let link = db.link(py)?;
        let handle = link.handle.bind(py);
        let module: String = handle.get_type().getattr("__module__")?.extract()?;
        let cursors = if module.starts_with("MySQLdb") {
            "MySQLdb.cursors"
        } else {
            "pymysql.cursors"
        };
        let class = py.module(cursors)?.getattr("SSCursor")?;
        db.begin_unbuffered(class.unbind());
        Ok(())
    }

    #[pyo3(signature = (*_args))]
    fn __exit__(&self, py: Python<'_>, _args: &Bound<'_, PyTuple>) -> PyResult<bool> {
        let db = self.db.bind(py).cast::<Database>()?.get();
        db.end_unbuffered(py)?;
        Ok(false)
    }
}

pub(crate) fn unbuffered(db: Py<PyAny>) -> UnbufferedCursor {
    UnbufferedCursor { db }
}

// ---- escaping -----------------------------------------------------------------------------

/// `escape(s, percent=True)` of the mysqlclient database (mysqlclient.py:241-255).
pub(crate) fn escape_mysqlclient<'py>(
    py: Python<'py>,
    s: &Bound<'py, PyAny>,
    percent: bool,
) -> PyResult<String> {
    let mut out = if s.is_truthy()? {
        let raw = py
            .module("MySQLdb._mysql")?
            .getattr("escape_string")?
            .call1((s,))?;
        let text: String = py
            .module("frappe.utils.data")?
            .getattr("as_unicode")?
            .call1((raw,))?
            .extract()?;
        text.replace('`', "\\`")
    } else {
        String::new()
    };
    if percent {
        out = out.replace('%', "%%");
    }
    Ok(format!("'{out}'"))
}

/// `escape(s, percent=True)` of the PyMySQL database (frappe:frappe/database/mariadb/database.py:249-268).
#[pyfunction]
#[pyo3(signature = (s, percent=true))]
pub(crate) fn escape_pymysql(
    py: Python<'_>,
    s: Bound<'_, PyAny>,
    percent: bool,
) -> PyResult<String> {
    let as_unicode = py.module("frappe.utils.data")?.getattr("as_unicode")?;
    let raw = py
        .module("pymysql.converters")?
        .getattr("escape_string")?
        .call1((as_unicode.call1((&s,))?,))?;
    let mut out: String = as_unicode.call1((raw, "utf-8"))?.extract()?;
    out = out.replace('`', "\\`");
    if percent {
        out = out.replace('%', "%%");
    }
    Ok(format!("'{out}'"))
}

/// Converters of `CONVERSION_MAP` (mysqlclient.py:172-196).
#[pyfunction]
#[pyo3(signature = (obj, mapping=None))]
pub(crate) fn escape_frozenset<'py>(
    py: Python<'py>,
    obj: Bound<'py, PyAny>,
    mapping: Option<Bound<'py, PyAny>>,
) -> R<'py> {
    let _ = mapping;
    let db = crate::current_db(py)?;
    let link = db.get().link(py)?;
    let t = py.module("builtins")?.getattr("tuple")?.call1((obj,))?;
    link.handle.bind(py).call_method1("literal", (t,))
}

#[pyfunction]
#[pyo3(signature = (obj, mapping=None))]
pub(crate) fn escape_timedelta(
    obj: Bound<'_, PyAny>,
    mapping: Option<Bound<'_, PyAny>>,
) -> PyResult<String> {
    let _ = mapping;
    let seconds: i64 = obj.getattr("seconds")?.extract()?;
    let days: i64 = obj.getattr("days")?.extract()?;
    let micro: i64 = obj.getattr("microseconds")?.extract()?;
    let hours = (seconds / 3600) % 24 + days * 24;
    let minutes = (seconds / 60) % 60;
    let secs = seconds % 60;
    Ok(if micro != 0 {
        format!("'{hours:02}:{minutes:02}:{secs:02}.{micro:06}'")
    } else {
        format!("'{hours:02}:{minutes:02}:{secs:02}'")
    })
}

#[pyfunction]
#[pyo3(signature = (obj, mapping=None))]
pub(crate) fn escape_dict(
    obj: Bound<'_, PyAny>,
    mapping: Option<Bound<'_, PyAny>>,
) -> PyResult<()> {
    let _ = (obj, mapping);
    Err(PyTypeError::new_err("dict can not be used as parameter"))
}

// ---- helpers stock builds with frappe.qb -------------------------------------------------

fn qb(py: Python<'_>) -> R<'_> {
    frappe(py)?.getattr("qb")
}

fn kw<'py>(py: Python<'py>, pairs: &[(&str, Bound<'py, PyAny>)]) -> PyResult<Bound<'py, PyDict>> {
    let d = PyDict::new(py);
    for (k, v) in pairs {
        d.set_item(k, v)?;
    }
    Ok(d)
}

fn truthy<'py>(py: Python<'py>) -> Bound<'py, PyAny> {
    pyo3::types::PyBool::new(py, true).to_owned().into_any()
}

fn run_pluck<'py>(py: Python<'py>, query: &Bound<'py, PyAny>) -> R<'py> {
    query.run_query_with(Some(&kw(py, &[("pluck", truthy(py))])?))
}

fn eq<'py>(a: &Bound<'py, PyAny>, b: impl IntoPyObject<'py>) -> R<'py> {
    a.rich_compare(b, pyo3::basic::CompareOp::Eq)
}

/// `get_table_name(doctype)` (frappe:frappe/utils/__init__.py).
fn table_name(py: Python<'_>, doctype: &Bound<'_, PyAny>) -> PyResult<String> {
    py.module("frappe.utils")?
        .getattr("get_table_name")?
        .call1((doctype,))?
        .extract()
}

/// `get_tables(cached=True)` (mysqlclient.py:497-515).
pub(crate) fn get_tables<'py>(py: Python<'py>, cached: bool) -> R<'py> {
    let mut tables = py.None().into_bound(py);
    let mut to_query = !cached;
    if cached {
        tables =
            crate::cache::get_shared(py, "db_tables")?.unwrap_or_else(|| py.None().into_bound(py));
        to_query = !tables.is_truthy()?;
    }
    if to_query {
        let qb = qb(py)?;
        let info = qb.getattr("Schema")?.call1(("information_schema",))?;
        let t = info.getattr("tables")?;
        let cur_db_name = frappe(py)?.getattr("db")?.getattr("cur_db_name")?;
        let query = qb
            .call_method1("from_", (&t,))?
            .call_method1("select", (t.getattr("table_name")?,))?
            .call_method1("where", (eq(&t.getattr("table_schema")?, cur_db_name)?,))?;
        tables = run_pluck(py, &query)?;
        crate::cache::set_shared(py, "db_tables", &tables)?;
    }
    Ok(tables)
}

/// `get_db_table_columns(table)` (database.py:1395-1415).
pub(crate) fn get_db_table_columns<'py>(py: Python<'py>, db: &Database, table: &str) -> R<'py> {
    let key = format!("table_columns::{table}");
    let mut columns =
        crate::cache::get_shared(py, &key)?.unwrap_or_else(|| py.None().into_bound(py));
    if columns.is_none() {
        let qb = qb(py)?;
        let info = qb.getattr("Schema")?.call1(("information_schema",))?;
        let c = info.getattr("columns")?;
        let cond = eq(&c.getattr("table_name")?, table)?
            .bitand(eq(&c.getattr("table_schema")?, db.cur_db_name(py))?)?;
        let query = qb
            .call_method1("from_", (&c,))?
            .call_method1("select", (c.getattr("column_name")?,))?
            .call_method1("where", (cond,))?;
        columns = run_pluck(py, &query)?;
        if columns.is_truthy()? {
            crate::cache::set_shared(py, &key, &columns)?;
        }
    }
    Ok(columns)
}

/// `get_column_type(doctype, column)` (mysqlclient.py:400-414).
pub(crate) fn get_column_type<'py>(
    py: Python<'py>,
    db: &Database,
    doctype: &Bound<'py, PyAny>,
    column: &Bound<'py, PyAny>,
) -> R<'py> {
    let qb = qb(py)?;
    let info = qb.getattr("Schema")?.call1(("information_schema",))?;
    let table = table_name(py, doctype)?;
    let c = info.getattr("columns")?;
    let cond = eq(&c.getattr("table_name")?, table)?
        .bitand(eq(&c.getattr("column_name")?, column)?)?
        .bitand(eq(&c.getattr("table_schema")?, db.cur_db_name(py))?)?;
    let query = qb
        .call_method1("from_", (&c,))?
        .call_method1("select", (c.getattr("column_type")?,))?
        .call_method1("where", (cond,))?;
    run_pluck(py, &query)?.get_item(0)
}

/// `get_index_name(fields)` (database.py:1440-1444).
pub(crate) fn get_index_name<'py>(py: Python<'py>, fields: &Bound<'py, PyAny>) -> R<'py> {
    let joined = PyString::new(py, "_").call_method1("join", (fields,))?;
    let name = PyString::new(py, &format!("{}_index", joined.str()?.to_cow()?)).into_any();
    re_sub(py, r"\s*\([^)]+\)\s*", "", &name, false)
}

/// `quote_index_columns(fields)` of the PyMySQL database (frappe:frappe/database/mariadb/database.py:14-15).
fn quote_index_columns<'py>(py: Python<'py>, fields: &Bound<'py, PyAny>) -> PyResult<String> {
    let re = py.module("re")?;
    let mut out = Vec::new();
    for f in fields.try_iter()? {
        let stripped = f?.call_method0("strip")?;
        let q: String = re
            .getattr("sub")?
            .call1((r"^`?(\w+)`?", r"`\1`", stripped))?
            .extract()?;
        out.push(q);
    }
    Ok(out.join(", "))
}

pub(crate) fn index_columns<'py>(
    py: Python<'py>,
    fields: &Bound<'py, PyAny>,
    pymysql: bool,
) -> PyResult<String> {
    if pymysql {
        quote_index_columns(py, fields)
    } else {
        PyString::new(py, ", ")
            .call_method1("join", (fields,))?
            .extract()
    }
}

/// `bulk_insert` (database.py:1530-1561).
pub(crate) fn bulk_insert<'py>(
    py: Python<'py>,
    doctype: &Bound<'py, PyAny>,
    fields: &Bound<'py, PyAny>,
    values: &Bound<'py, PyAny>,
    ignore_duplicates: bool,
    chunk_size: usize,
) -> PyResult<()> {
    let qb = qb(py)?;
    let table = qb.getattr("DocType")?.call1((doctype,))?;
    let mut query = qb
        .call_method1("into", (table,))?
        .call_method1("columns", (fields,))?;
    if ignore_duplicates {
        let db_type = conf_get(py, "db_type")?;
        if db_type.eq("mariadb")? || db_type.eq("sqlite")? {
            query = query.call_method0("ignore")?;
        } else if db_type.eq("postgres")? {
            query = query
                .call_method0("on_conflict")?
                .call_method0("do_nothing")?;
        }
    }
    let mut it = values.try_iter()?;
    loop {
        let mut chunk = Vec::with_capacity(chunk_size.min(1024));
        for _ in 0..chunk_size {
            match it.next() {
                Some(v) => chunk.push(v?),
                None => break,
            }
        }
        if chunk.is_empty() {
            return Ok(());
        }
        let chunk = PyTuple::new(py, chunk)?;
        query.call_method1("insert", chunk)?.run_query()?;
    }
}

/// `_get_update_dict` (database.py:829-840).
pub(crate) fn update_dict<'py>(
    py: Python<'py>,
    fieldname: &Bound<'py, PyAny>,
    value: &Bound<'py, PyAny>,
    modified: Option<Bound<'py, PyAny>>,
    modified_by: Option<Bound<'py, PyAny>>,
    update_modified: bool,
) -> R<'py> {
    let d = if fieldname.is_instance_of::<PyDict>() {
        fieldname.clone()
    } else {
        let d = PyDict::new(py);
        d.set_item(fieldname, value)?;
        d.into_any()
    };
    if update_modified {
        let modified = match modified.filter(|m| m.is_truthy().unwrap_or(false)) {
            Some(m) => m,
            None => py.module("frappe.utils")?.getattr("now")?.call0()?,
        };
        let modified_by = match modified_by.filter(|m| m.is_truthy().unwrap_or(false)) {
            Some(m) => m,
            None => frappe(py)?.getattr("session")?.getattr("user")?,
        };
        let u = PyDict::new(py);
        u.set_item("modified", modified)?;
        u.set_item("modified_by", modified_by)?;
        d.call_method1("update", (u,))?;
    }
    Ok(d)
}

/// `bulk_update` and `_build_and_run_bulk_update_query` (database.py:1007-1127).
#[allow(clippy::too_many_arguments)]
pub(crate) fn bulk_update<'py>(
    py: Python<'py>,
    doctype: &Bound<'py, PyAny>,
    doc_updates: &Bound<'py, PyAny>,
    chunk_size: usize,
    modified: Option<Bound<'py, PyAny>>,
    modified_by: Option<Bound<'py, PyAny>>,
    update_modified: bool,
    debug: bool,
) -> PyResult<()> {
    if !doc_updates.is_truthy()? {
        return Ok(());
    }
    let modified_dict = if update_modified {
        let empty = PyDict::new(py).into_any();
        Some(update_dict(
            py,
            &empty,
            &py.None().into_bound(py),
            modified,
            modified_by,
            true,
        )?)
    } else {
        None
    };
    let total = doc_updates.len()?;
    let mut items = doc_updates.call_method0("items")?.try_iter()?;
    let mut done = 0;
    while done < total {
        let chunk = PyDict::new(py);
        for _ in 0..chunk_size {
            match items.next() {
                Some(item) => {
                    let item = item?;
                    chunk.set_item(item.get_item(0)?, item.get_item(1)?)?;
                }
                None => break,
            }
        }
        done += chunk_size;
        build_and_run_bulk_update(py, doctype, &chunk, modified_dict.as_ref(), debug)?;
    }
    Ok(())
}

fn build_and_run_bulk_update<'py>(
    py: Python<'py>,
    doctype: &Bound<'py, PyAny>,
    doc_updates: &Bound<'py, PyDict>,
    modified_dict: Option<&Bound<'py, PyAny>>,
    debug: bool,
) -> PyResult<()> {
    if doc_updates.is_empty() {
        return Ok(());
    }
    let qb = qb(py)?;
    let dt = qb.getattr("DocType")?.call1((doctype,))?;
    let mut update_query = qb.call_method1("update", (&dt,))?;
    let case = py.module("frappe.query_builder")?.getattr("Case")?;
    let conditions = PyDict::new(py);
    let docnames = PyList::empty(py);
    for (docname, _) in doc_updates.iter() {
        docnames.append(docname)?;
    }
    for (docname, row) in doc_updates.iter() {
        for item in row.call_method0("items")?.try_iter()? {
            let item = item?;
            let (field, value) = (item.get_item(0)?, item.get_item(1)?);
            if !conditions.contains(&field)? {
                conditions.set_item(&field, case.call0()?)?;
            }
            let c = conditions.get_item(&field)?.expect("set above");
            c.call_method1("when", (eq(&dt.getattr("name")?, &docname)?, value))?;
        }
    }
    for (field, c) in conditions.iter() {
        let col = dt.get_item(&field)?;
        update_query =
            update_query.call_method1("set", (&col, c.call_method1("else_", (&col,))?))?;
    }
    if let Some(m) = modified_dict {
        for item in m.call_method0("items")?.try_iter()? {
            let item = item?;
            update_query = update_query
                .call_method1("set", (dt.get_item(item.get_item(0)?)?, item.get_item(1)?))?;
        }
    }
    update_query
        .call_method1(
            "where",
            (dt.getattr("name")?.call_method1("isin", (docnames,))?,),
        )?
        .run_query_with(Some(&kw(
            py,
            &[(
                "debug",
                pyo3::types::PyBool::new(py, debug).to_owned().into_any(),
            )],
        )?))?;
    Ok(())
}

/// `estimate_count(doctype)` (database.py:1369-1381) and `_estimate_count` (mysqlclient.py:572-581).
pub(crate) fn estimate_count<'py>(
    py: Python<'py>,
    db: &Database,
    doctype: &Bound<'py, PyAny>,
) -> R<'py> {
    let table = table_name(py, doctype)?;
    let key = format!("estimate_count::{table}");
    if let Some(count) = crate::cache::get_value_opt(py, &key)? {
        return Ok(count);
    }
    let mut o = Opts::new();
    let cur = frappe(py)?.getattr("db")?.getattr("cur_db_name")?;
    o.values = Some(PyTuple::new(py, [PyString::new(py, &table).into_any(), cur])?.into_any());
    let q = PyString::new(
        py,
        "select table_rows from information_schema.tables where table_name = %s and table_schema = %s",
    )
    .into_any();
    let rows = sql(db, None, py, &q, o)?;
    let count = if rows.is_truthy()? {
        py.module("frappe.utils.data")?
            .getattr("cint")?
            .call1((rows.get_item(0)?.get_item(0)?,))?
    } else {
        0i64.into_pyobject(py)?.into_any()
    };
    crate::cache::set_value_ex(py, &key, &count, 60 * 60)?;
    Ok(count)
}

/// `get_defaults_for(parent)` (frappe:frappe/defaults.py:241-273): the client-cache key
/// `defaults::{parent}`, else the rows of `tabDefaultValue` by creation, through `frappe.qb`.
pub(crate) fn defaults_for<'py>(py: Python<'py>, parent: &str) -> R<'py> {
    let key = format!("defaults::{parent}");
    if let Some(v) = crate::cache::get_shared(py, &key)? {
        return Ok(v);
    }
    let qb = qb(py)?;
    let table = py
        .module("frappe.query_builder")?
        .getattr("DocType")?
        .call1(("DefaultValue",))?;
    let res = qb
        .call_method1("from_", (&table,))?
        .call_method1("where", (eq(&table.getattr("parent")?, parent)?,))?
        .call_method1(
            "select",
            (table.getattr("defkey")?, table.getattr("defvalue")?),
        )?
        .call_method1("orderby", ("creation",))?
        .run_query_with(Some(&kw(py, &[("as_dict", truthy(py))])?))?;
    let defaults = frappe(py)?.getattr("_dict")?.call0()?;
    for d in res.try_iter()? {
        let d = d?;
        let k = d.get_item("defkey")?;
        let v = d.get_item("defvalue")?;
        if defaults.contains(&k)? {
            let current = defaults.get_item(&k)?;
            if !current.is_instance_of::<PyList>() && current.ne(&v)? {
                defaults.set_item(&k, PyList::new(py, [current])?)?;
            }
            let current = defaults.get_item(&k)?;
            if !current.contains(&v)? {
                current.call_method1("append", (&v,))?;
            }
        } else if !v.is_none() {
            defaults.set_item(&k, &v)?;
        }
    }
    crate::cache::set_shared(py, &key, &defaults)?;
    Ok(defaults)
}

/// `get_defaults(key=None, parent)` (database.py:1176-1186).
pub(crate) fn get_defaults<'py>(
    py: Python<'py>,
    key: Option<&Bound<'py, PyAny>>,
    parent: &str,
) -> R<'py> {
    let defaults = defaults_for(py, parent)?;
    match key.filter(|k| k.is_truthy().unwrap_or(false)) {
        None => Ok(defaults),
        Some(key) if defaults.contains(key)? => defaults.get_item(key),
        Some(key) => {
            let scrubbed = frappe(py)?.getattr("scrub")?.call1((key,))?;
            defaults.call_method1("get", (scrubbed,))
        }
    }
}

/// `get_default(key, parent)` (database.py:1161-1164): `(isinstance(d, list) and d[0]) or d`.
pub(crate) fn get_default<'py>(py: Python<'py>, key: &Bound<'py, PyAny>, parent: &str) -> R<'py> {
    let d = get_defaults(py, Some(key), parent)?;
    if d.is_instance_of::<PyList>() {
        let first = d.get_item(0)?;
        if first.is_truthy()? {
            return Ok(first);
        }
    }
    Ok(d)
}

/// `get_definition(fieldtype, precision=None, length=None, *, options=None)`
/// (frappe:frappe/database/schema.py:417-474), without the DuckDB map (batch 2c).
pub(crate) fn get_definition<'py>(
    py: Python<'py>,
    fieldtype: &Bound<'py, PyAny>,
    precision: Option<Bound<'py, PyAny>>,
    length: Option<Bound<'py, PyAny>>,
    options: Option<Bound<'py, PyAny>>,
) -> R<'py> {
    let type_map = frappe(py)?.getattr("db")?.getattr("type_map")?;
    let mut d = type_map.call_method1("get", (fieldtype,))?;
    if fieldtype.eq("Link")?
        && options
            .as_ref()
            .is_some_and(|o| o.is_truthy().unwrap_or(false))
    {
        return Err(not_built(
            "get_definition for a Link with options (frappe.db.exists through the query engine, batch 2b)",
        ));
    }
    if d.is_none() || !d.is_truthy()? {
        return Ok(py.None().into_bound(py));
    }
    let cint = py.module("frappe.utils.data")?.getattr("cint")?;
    let length_v = length.clone().unwrap_or_else(|| py.None().into_bound(py));
    if fieldtype.eq("Int")? && length_v.is_truthy()? && length_v.gt(11)? {
        d = type_map.call_method1("get", ("Long Int",))?;
    }
    let coltype: String = d.get_item(0)?.extract()?;
    let size1 = d.get_item(1)?;
    let mut size: Option<String> = if size1.is_truthy()? {
        Some(size1.str()?.to_cow()?.into_owned())
    } else {
        None
    };
    if size.is_some() {
        if ["Currency", "Float", "Percent"]
            .iter()
            .any(|t| fieldtype.eq(*t).unwrap_or(false))
        {
            let width = if length_v.is_truthy()? {
                length_v.clone()
            } else {
                21i64.into_pyobject(py)?.into_any()
            };
            let precision_v = precision.unwrap_or_else(|| py.None().into_bound(py));
            let precision_is_set = !(precision_v.is_none() || precision_v.eq("")?);
            let mut precision_v = if precision_is_set {
                precision_v
            } else {
                9i64.into_pyobject(py)?.into_any()
            };
            if !length_v.is_truthy()? {
                let p: i64 = cint.call1((&precision_v,))?.extract()?;
                precision_v = p.max(9).into_pyobject(py)?.into_any();
            }
            let w: i64 = cint.call1((&width,))?.extract()?;
            if cint.call1((&precision_v,))?.extract::<i64>()? > w {
                precision_v = width.clone();
            }
            let p: i64 = cint.call1((&precision_v,))?.extract()?;
            size = Some(format!("{w},{p}"));
        }
        if length_v.is_truthy()? {
            if coltype == "varchar" {
                let l: i64 = cint.call1((&length_v,))?.extract()?;
                size = Some(if l < 64 {
                    "64".to_string()
                } else {
                    length_v.str()?.to_cow()?.into_owned()
                });
            } else if coltype == "int" && length_v.lt(11)? {
                size = Some(length_v.str()?.to_cow()?.into_owned());
            }
        }
    }
    Ok(PyString::new(
        py,
        &match size {
            Some(s) => format!("{coltype}({s})"),
            None => coltype,
        },
    )
    .into_any())
}

/// `validate_column_name(n)` (frappe:frappe/database/schema.py:398-407).
#[pyfunction]
pub(crate) fn db_validate_column_name<'py>(py: Python<'py>, n: Bound<'py, PyAny>) -> R<'py> {
    let found = py.module("re")?.getattr("findall")?.call1((
        r"[\W]",
        &n,
        py.module("re")?.getattr("UNICODE")?,
    ))?;
    if found.is_truthy()? {
        let quoted: Vec<String> = found
            .try_iter()?
            .map(|c| Ok(format!("\"{}\"", c?.str()?.to_cow()?)))
            .collect::<PyResult<_>>()?;
        let f = frappe(py)?;
        let cstr = py.module("frappe.utils.data")?.getattr("cstr")?;
        let msg = f
            .getattr("_")?
            .call1(("Fieldname {0} cannot have special characters like {1}",))?
            .call_method1(
                "format",
                (
                    f.getattr("bold")?.call1((cstr.call1((&n,))?,))?,
                    quoted.join(", "),
                ),
            )?;
        let exc = f.getattr("db")?.getattr("InvalidColumnName")?;
        f.getattr("throw")?.call1((msg, exc))?;
    }
    Ok(n)
}

/// `validate_column_length(fieldname)` (schema.py:410-412).
#[pyfunction]
pub(crate) fn db_validate_column_length(
    py: Python<'_>,
    fieldname: Bound<'_, PyAny>,
) -> PyResult<()> {
    let f = frappe(py)?;
    let max = f.getattr("db")?.getattr("MAX_COLUMN_LENGTH")?;
    if fieldname.len()? > max.extract::<usize>()? {
        let msg = f
            .getattr("_")?
            .call1(("Fieldname is limited to 64 characters ({0})",))?
            .call_method1("format", (&fieldname,))?;
        f.getattr("throw")?.call1((msg,))?;
    }
    Ok(())
}

#[pyfunction]
#[pyo3(signature = (fieldtype, precision=None, length=None, options=None, duckdb=false))]
fn db_get_definition<'py>(
    py: Python<'py>,
    fieldtype: Bound<'py, PyAny>,
    precision: Option<Bound<'py, PyAny>>,
    length: Option<Bound<'py, PyAny>>,
    options: Option<Bound<'py, PyAny>>,
    duckdb: bool,
) -> R<'py> {
    if duckdb {
        return Err(not_built("get_definition for DuckDB (BOT-03 batch 2c)"));
    }
    get_definition(py, &fieldtype, precision, length, options)
}

/// `get_query_type(query)` (frappe:frappe/database/utils.py:88-89).
#[pyfunction]
fn db_query_type(query: &str) -> String {
    query_type(query)
}

/// `drop_index_if_exists(table, index)` (frappe:frappe/database/utils.py:242-261).
#[pyfunction]
fn db_drop_index_if_exists(py: Python<'_>, table: &str, index: &str) -> PyResult<()> {
    let f = frappe(py)?;
    let db = f.getattr("db")?;
    let click = py.module("click")?;
    if !db.call_method1("has_index", (table, index))?.is_truthy()? {
        click.call_method1(
            "echo",
            (format!(
                "- Skipped {index} index for {table} because it doesn't exist"
            ),),
        )?;
        return Ok(());
    }
    if let Err(e) = db.call_method1(
        "sql_ddl",
        (format!("ALTER TABLE `{table}` DROP INDEX `{index}`"),),
    ) {
        f.call_method1("log_error", ("Failed to drop index",))?;
        let kw = PyDict::new(py);
        kw.set_item("fg", "red")?;
        click.call_method(
            "secho",
            (format!(
                "x Failed to drop index {index} from {table}\n {}",
                e.value(py).str()?.to_cow()?
            ),),
            Some(&kw),
        )?;
        return Ok(());
    }
    click.call_method1(
        "echo",
        (format!("\u{2713} dropped {index} index from {table}"),),
    )?;
    Ok(())
}

/// `RawCriterion.__init__` (frappe:frappe/database/query.py:2392-2394).
#[pyfunction]
fn qb_raw_criterion_init(
    slf: Bound<'_, PyAny>,
    sup: Bound<'_, PyAny>,
    sql_string: Bound<'_, PyAny>,
) -> PyResult<()> {
    slf.setattr("sql_string", sql_string)?;
    sup.call_method0("__init__")?;
    Ok(())
}

/// `RawCriterion.__invert__` (query.py:2405-2406).
#[pyfunction]
fn qb_raw_criterion_invert<'py>(cls: Bound<'py, PyAny>, slf: Bound<'py, PyAny>) -> R<'py> {
    let text = format!("NOT ({})", slf.getattr("sql_string")?.str()?.to_cow()?);
    cls.call1((text,))
}

/// `CombinedRawCriterion.__init__` (query.py:2410-2414).
#[pyfunction]
fn qb_combined_raw_criterion_init(
    slf: Bound<'_, PyAny>,
    sup: Bound<'_, PyAny>,
    left: Bound<'_, PyAny>,
    right: Bound<'_, PyAny>,
    operator: Bound<'_, PyAny>,
) -> PyResult<()> {
    slf.setattr("left", left)?;
    slf.setattr("right", right)?;
    slf.setattr("operator", operator)?;
    sup.call_method0("__init__")?;
    Ok(())
}

/// `CombinedRawCriterion.get_sql` (query.py:2416-2420).
#[pyfunction]
fn qb_combined_raw_criterion_sql(
    slf: Bound<'_, PyAny>,
    kwargs: Bound<'_, PyDict>,
) -> PyResult<String> {
    let side = |term: Bound<'_, PyAny>| -> PyResult<String> {
        if term.hasattr("get_sql")? {
            Ok(term
                .call_method("get_sql", (), Some(&kwargs))?
                .str()?
                .to_cow()?
                .into_owned())
        } else {
            Ok(term.str()?.to_cow()?.into_owned())
        }
    };
    let left = side(slf.getattr("left")?)?;
    let right = side(slf.getattr("right")?)?;
    Ok(format!(
        "(({left}) {} ({right}))",
        slf.getattr("operator")?.str()?.to_cow()?
    ))
}

pub(crate) fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add("EmptyQueryValues", empty_query_values(module.py())?)?;
    module.add_class::<SqlIterator>()?;
    module.add_class::<UnbufferedCursor>()?;
    module.add_function(wrap_pyfunction!(frappe_log, module)?)?;
    module.add_function(wrap_pyfunction!(escape_pymysql, module)?)?;
    module.add_function(wrap_pyfunction!(escape_frozenset, module)?)?;
    module.add_function(wrap_pyfunction!(escape_timedelta, module)?)?;
    module.add_function(wrap_pyfunction!(escape_dict, module)?)?;
    module.add_function(wrap_pyfunction!(db_validate_column_name, module)?)?;
    module.add_function(wrap_pyfunction!(db_validate_column_length, module)?)?;
    module.add_function(wrap_pyfunction!(db_get_definition, module)?)?;
    module.add_function(wrap_pyfunction!(db_query_type, module)?)?;
    module.add_function(wrap_pyfunction!(db_drop_index_if_exists, module)?)?;
    module.add_function(wrap_pyfunction!(qb_raw_criterion_init, module)?)?;
    module.add_function(wrap_pyfunction!(qb_raw_criterion_invert, module)?)?;
    module.add_function(wrap_pyfunction!(qb_combined_raw_criterion_init, module)?)?;
    module.add_function(wrap_pyfunction!(qb_combined_raw_criterion_sql, module)?)?;
    Ok(())
}
