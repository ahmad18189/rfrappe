//! Frappe's layer over its PyPika fork (decision 0006): the rules of `frappe.query_builder`
//! (frappe:frappe/query_builder/{builder,terms,custom,functions,utils}.py) and
//! `frappe.database.operator_map`. PyPika renders every statement; these functions decide what
//! it is given and how `run`/`walk` hand the result to `frappe.db.sql`.
//!
//! The Python classes that subclass PyPika call these with `self` and, where stock calls
//! `super()`, the bound base method, so the MRO stays Python's.

use crate::db::{frappe, not_built};
use crate::imports::Modules;
use pyo3::exceptions::{PyException, PyValueError};
use pyo3::prelude::*;
use pyo3::types::{PyDict, PyList, PySlice, PyString, PyTuple};
use std::cell::RefCell;

type R<'py> = PyResult<Bound<'py, PyAny>>;

fn kwargs_copy<'py>(py: Python<'py>, kwargs: &Bound<'py, PyDict>) -> PyResult<Bound<'py, PyDict>> {
    let d = PyDict::new(py);
    d.update(kwargs.as_mapping())?;
    Ok(d)
}

fn format_alias_sql<'py>(
    py: Python<'py>,
    sql: &Bound<'py, PyAny>,
    alias: &Bound<'py, PyAny>,
    kwargs: &Bound<'py, PyDict>,
) -> R<'py> {
    py.module("pypika.utils")?
        .getattr("format_alias_sql")?
        .call((sql, alias), Some(kwargs))
}

fn db_type(py: Python<'_>) -> PyResult<Option<String>> {
    frappe(py)?.getattr("db")?.getattr("db_type")?.extract()
}

fn conf_db_type(py: Python<'_>) -> PyResult<Option<String>> {
    frappe(py)?
        .getattr("local")?
        .getattr("conf")?
        .call_method1("get", ("db_type",))?
        .extract()
}

/// `NamedParameterWrapper` (terms.py:14-37): each value becomes `%(paramN)s`, numbered in the
/// order PyPika renders them.
#[pyclass(module = "frappe.query_builder.terms", name = "NamedParameterWrapper")]
pub(crate) struct NamedParameterWrapper {
    #[pyo3(get)]
    parameters: Py<PyDict>,
}

#[pymethods]
impl NamedParameterWrapper {
    #[new]
    fn new(py: Python<'_>) -> Self {
        Self {
            parameters: PyDict::new(py).unbind(),
        }
    }

    #[pyo3(signature = (param_value, **_kwargs))]
    fn get_sql(
        &self,
        py: Python<'_>,
        param_value: Bound<'_, PyAny>,
        _kwargs: Option<&Bound<'_, PyDict>>,
    ) -> PyResult<String> {
        let params = self.parameters.bind(py);
        let key = format!("param{}", params.len() + 1);
        params.set_item(&key, param_value)?;
        Ok(format!("%({key})s"))
    }

    fn get_parameters(&self, py: Python<'_>) -> Py<PyDict> {
        self.parameters.clone_ref(py)
    }
}

/// `EscapedValueWrapper` (terms.py:40-44).
#[pyclass(module = "frappe.query_builder.terms", name = "EscapedValueWrapper")]
pub(crate) struct EscapedValueWrapper;

#[pymethods]
impl EscapedValueWrapper {
    #[new]
    fn new() -> Self {
        Self
    }

    #[pyo3(signature = (param_value, **_kwargs))]
    fn get_sql<'py>(
        &self,
        py: Python<'py>,
        param_value: Bound<'py, PyAny>,
        _kwargs: Option<&Bound<'py, PyDict>>,
    ) -> R<'py> {
        let kwargs = PyDict::new(py);
        kwargs.set_item("percent", false)?;
        frappe(py)?
            .getattr("db")?
            .getattr("escape")?
            .call((param_value,), Some(&kwargs))
    }
}

/// `ImportMapper` (utils.py:51-57): the function for the site's `db_type`. Only MariaDB's are
/// built; another db_type fails visibly.
#[pyclass(module = "frappe.query_builder.utils", name = "ImportMapper")]
pub(crate) struct ImportMapper {
    #[pyo3(get)]
    func_map: Py<PyAny>,
}

#[pymethods]
impl ImportMapper {
    #[new]
    fn new(func_map: Py<PyAny>) -> Self {
        Self { func_map }
    }

    #[pyo3(signature = (*args, **kwds))]
    fn __call__<'py>(
        &self,
        py: Python<'py>,
        args: &Bound<'py, PyTuple>,
        kwds: Option<&Bound<'py, PyDict>>,
    ) -> R<'py> {
        let conf_type = frappe(py)?.getattr("conf")?.getattr("db_type")?;
        let db = py
            .module("frappe.query_builder.utils")?
            .getattr("db_type_is")?
            .call1((&conf_type,))?;
        let map = self.func_map.bind(py);
        if !map.contains(&db)? {
            return Err(not_built(&format!(
                "frappe.query_builder functions for db_type {}",
                conf_type.repr()?
            )));
        }
        map.get_item(&db)?.call(args, kwds)
    }
}

/// `_flatten(module)` (builder.py:20-29).
#[pyfunction]
fn qb_flatten<'py>(py: Python<'py>, module: Bound<'py, PyAny>) -> R<'py> {
    let inspect = py.module("inspect")?;
    let out = frappe(py)?.getattr("types")?.getattr("_dict")?.call0()?;
    for item in inspect
        .getattr("getmembers")?
        .call1((&module,))?
        .try_iter()?
    {
        let item = item?;
        let (name, obj) = (item.get_item(0)?, item.get_item(1)?);
        if inspect.getattr("ismodule")?.call1((&obj,))?.is_truthy()? {
            continue;
        }
        if !name.extract::<String>()?.starts_with('_') {
            out.set_item(name, obj)?;
        }
    }
    Ok(out)
}

/// `Base.validate_doctype` (builder.py:69-73, TABLE_NAME_PATTERN :17).
#[pyfunction]
fn qb_validate_doctype(py: Python<'_>, doctype: Bound<'_, PyAny>) -> PyResult<()> {
    let re = py.module("re")?;
    let m = re
        .getattr("match")?
        .call1((r"^[\w -]*$", &doctype, re.getattr("ASCII")?))?;
    if m.is_none() {
        let msg = frappe(py)?
            .getattr("_")?
            .call1(("Invalid DocType: {0}",))?
            .call_method1("format", (&doctype,))?;
        frappe(py)?.getattr("throw")?.call1((msg,))?;
    }
    Ok(())
}

/// `Base.DocType(table_name, *args, **kwargs)` (builder.py:51-54).
#[pyfunction]
fn qb_doctype<'py>(
    py: Python<'py>,
    table_name: Bound<'py, PyAny>,
    args: Bound<'py, PyTuple>,
    kwargs: Bound<'py, PyDict>,
) -> R<'py> {
    qb_validate_doctype(py, table_name.clone())?;
    let name = py
        .module("frappe.utils")?
        .getattr("get_table_name")?
        .call1((&table_name,))?;
    let mut all = vec![name];
    all.extend(args.iter());
    py.module("pypika.queries")?
        .getattr("Table")?
        .call(PyTuple::new(py, all)?, Some(&kwargs))
}

/// `Base.into`, `Base.update` and `MariaDB.from_` (builder.py:57-66, 86-90): a `str` table is
/// a DocType.
#[pyfunction]
fn qb_with_table<'py>(
    py: Python<'py>,
    cls: Bound<'py, PyAny>,
    method: Bound<'py, PyAny>,
    table: Bound<'py, PyAny>,
    args: Bound<'py, PyTuple>,
    kwargs: Bound<'py, PyDict>,
) -> R<'py> {
    let table = if table.is_instance_of::<PyString>() {
        cls.getattr("DocType")?.call1((table,))?
    } else {
        table
    };
    let mut all = vec![table];
    all.extend(args.iter());
    method.call(PyTuple::new(py, all)?, Some(&kwargs))
}

/// `get_query_builder(type_of_db)` (utils.py:65-71). Only MariaDB is built.
#[pyfunction]
fn qb_get_query_builder<'py>(py: Python<'py>, type_of_db: Bound<'py, PyAny>) -> R<'py> {
    let utils = py.module("frappe.query_builder.utils")?;
    let db = utils.getattr("db_type_is")?.call1((&type_of_db,))?;
    match utils.getattr("DB_TYPE_MAP")?.call_method1("get", (&db,))? {
        b if b.is_none() => Err(not_built(&format!(
            "frappe.qb for {}",
            type_of_db.str()?.to_cow()?
        ))),
        b => Ok(b),
    }
}

/// `format_timedelta(o)` (frappe:frappe/utils/data.py:2862-2879), with Python's float
/// arithmetic and formatting.
fn format_timedelta<'py>(py: Python<'py>, o: &Bound<'py, PyAny>) -> R<'py> {
    let b = py.module("builtins")?;
    let total = o.call_method0("total_seconds")?;
    let hm = b.getattr("divmod")?.call1((total, 3600))?;
    let (hours, rem) = (hm.get_item(0)?, hm.get_item(1)?);
    let ms = b.getattr("divmod")?.call1((rem, 60))?;
    let (minutes, seconds) = (ms.get_item(0)?, ms.get_item(1)?);
    let rounded = b.getattr("round")?.call1((&seconds, 6))?;
    let int_seconds = b.getattr("int")?.call1((&seconds,))?;
    let seconds = if rounded.eq(&int_seconds)? {
        int_seconds
    } else {
        rounded
    };
    let int = b.getattr("int")?;
    let fmt = b.getattr("format")?;
    let h: String = fmt.call1((int.call1((hours,))?, "01"))?.extract()?;
    let m: String = fmt.call1((int.call1((minutes,))?, "02"))?.extract()?;
    let s: String = fmt.call1((seconds, "02"))?.extract()?;
    Ok(PyString::new(py, &format!("{h}:{m}:{s}")).into_any())
}

/// `ParameterizedValueWrapper.get_sql` (terms.py:54-80).
#[pyfunction]
fn qb_value_wrapper_sql<'py>(
    py: Python<'py>,
    slf: Bound<'py, PyAny>,
    quote_char: Bound<'py, PyAny>,
    secondary_quote_char: Bound<'py, PyAny>,
    param_wrapper: Bound<'py, PyAny>,
    kwargs: Bound<'py, PyDict>,
) -> R<'py> {
    let value = slf.getattr("value")?;
    let sql = if param_wrapper.is_truthy()? && value.is_instance_of::<PyString>() {
        let kw = kwargs_copy(py, &kwargs)?;
        kw.set_item("quote_char", &quote_char)?;
        let value_sql = slf.call_method("get_value_sql", (), Some(&kw))?;
        let kw = kwargs_copy(py, &kwargs)?;
        kw.set_item("param_value", value_sql)?;
        param_wrapper.call_method("get_sql", (), Some(&kw))?
    } else {
        let dt = py.module("datetime")?;
        if value.is_instance(&dt.getattr("timedelta")?)? {
            slf.setattr("value", format_timedelta(py, &value)?)?;
        } else if value.is_instance(&dt.getattr("time")?)? {
            let formatted = py
                .module("frappe.utils.data")?
                .getattr("format_time")?
                .call1((&value,))?;
            slf.setattr("value", formatted)?;
        } else if value.is_instance(&dt.getattr("datetime")?)? {
            let formatted = frappe(py)?
                .getattr("db")?
                .call_method1("format_datetime", (&value,))?;
            slf.setattr("value", formatted)?;
        }
        let kw = kwargs_copy(py, &kwargs)?;
        kw.set_item("quote_char", &quote_char)?;
        kw.set_item("secondary_quote_char", &secondary_quote_char)?;
        kw.set_item("param_wrapper", &param_wrapper)?;
        slf.call_method("get_value_sql", (), Some(&kw))?
    };
    let kw = kwargs_copy(py, &kwargs)?;
    kw.set_item("quote_char", &quote_char)?;
    format_alias_sql(py, &sql, &slf.getattr("alias")?, &kw)
}

/// `ParameterizedFunction.get_sql` (terms.py:94-117).
#[pyfunction]
fn qb_function_sql<'py>(
    py: Python<'py>,
    slf: Bound<'py, PyAny>,
    kwargs: Bound<'py, PyDict>,
) -> R<'py> {
    let none = || py.None().into_bound(py);
    let pop = |k: &str, default: Bound<'py, PyAny>| -> R<'py> {
        match kwargs.get_item(k)? {
            Some(v) => {
                kwargs.del_item(k)?;
                Ok(v)
            }
            None => Ok(default),
        }
    };
    let falsy = pyo3::types::PyBool::new(py, false).to_owned().into_any();
    let with_alias = pop("with_alias", falsy.clone())?;
    let with_namespace = pop("with_namespace", falsy)?;
    let quote_char = pop("quote_char", none())?;
    let dialect = pop("dialect", none())?;
    let param_wrapper = pop("param_wrapper", none())?;

    let kw = PyDict::new(py);
    kw.set_item("with_namespace", &with_namespace)?;
    kw.set_item("quote_char", &quote_char)?;
    kw.set_item("param_wrapper", &param_wrapper)?;
    kw.set_item("dialect", &dialect)?;
    let mut function_sql = slf.call_method("get_function_sql", (), Some(&kw))?;

    let schema = slf.getattr("schema")?;
    if !schema.is_none() {
        let kw = kwargs_copy(py, &kwargs)?;
        kw.set_item("quote_char", &quote_char)?;
        kw.set_item("dialect", &dialect)?;
        let schema_sql = schema.call_method("get_sql", (), Some(&kw))?;
        function_sql = PyString::new(
            py,
            &format!(
                "{}.{}",
                schema_sql.str()?.to_cow()?,
                function_sql.str()?.to_cow()?
            ),
        )
        .into_any();
    }
    if with_alias.is_truthy()? {
        let kw = kwargs_copy(py, &kwargs)?;
        kw.set_item("quote_char", &quote_char)?;
        return format_alias_sql(py, &function_sql, &slf.getattr("alias")?, &kw);
    }
    Ok(function_sql)
}

/// `SubQuery.__init__` (terms.py:121-127).
#[pyfunction]
fn qb_subquery_init(
    slf: Bound<'_, PyAny>,
    sup: Bound<'_, PyAny>,
    subq: Bound<'_, PyAny>,
    alias: Bound<'_, PyAny>,
) -> PyResult<()> {
    sup.call_method1("__init__", (alias,))?;
    slf.setattr("subq", subq)
}

/// `SubQuery.get_sql` (terms.py:129-131).
#[pyfunction]
fn qb_subquery_sql<'py>(slf: Bound<'py, PyAny>, kwg: Bound<'py, PyDict>) -> R<'py> {
    kwg.set_item("subquery", true)?;
    slf.getattr("subq")?.call_method("get_sql", (), Some(&kwg))
}

/// `renders_for_sqlite(dialect)` (terms.py:153-156).
fn renders_for_sqlite(py: Python<'_>, dialect: Option<Bound<'_, PyAny>>) -> PyResult<bool> {
    if let Some(d) = dialect.filter(|d| d.is_truthy().unwrap_or(false)) {
        let sqlite = py
            .module("pypika.enums")?
            .getattr("Dialects")?
            .getattr("SQLLITE")?;
        return d.eq(sqlite);
    }
    let local = frappe(py)?.getattr("local")?;
    match local.getattr_opt("db")? {
        Some(db) if db.is_truthy()? => Ok(db_type(py)?.as_deref() == Some("sqlite")),
        _ => Ok(false),
    }
}

/// `LikeCriterion.get_sql` (terms.py:140-150): the SQLite escape clause is not built.
#[pyfunction]
fn qb_like_sql<'py>(
    py: Python<'py>,
    slf: Bound<'py, PyAny>,
    base_get_sql: Bound<'py, PyAny>,
    kwargs: Bound<'py, PyDict>,
) -> R<'py> {
    let _ = slf;
    let sql = base_get_sql.call((), Some(&kwargs))?;
    if renders_for_sqlite(py, kwargs.get_item("dialect")?)? {
        return Err(not_built("LIKE ... ESCAPE for SQLite (terms.py:143-150)"));
    }
    Ok(sql)
}

/// `Term.like` / `Term.not_like` as `patch_like_operators` sets them (utils.py:287-298).
#[pyfunction]
fn qb_like<'py>(
    py: Python<'py>,
    cls: Bound<'py, PyAny>,
    term: Bound<'py, PyAny>,
    expr: Bound<'py, PyAny>,
    negate: bool,
) -> R<'py> {
    let matching = py.module("pypika.enums")?.getattr("Matching")?;
    let kind = matching.getattr(if negate { "not_like" } else { "like" })?;
    let right = term.call_method1("wrap_constant", (expr,))?;
    cls.call1((kind, &term, right))
}

/// `PseudoColumnMapper.get_sql` (utils.py:28-35).
#[pyfunction]
fn qb_pseudo_column_sql<'py>(py: Python<'py>, slf: Bound<'py, PyAny>) -> R<'py> {
    if db_type(py)?.as_deref() == Some("postgres") {
        return Err(not_built("PseudoColumnMapper on postgres"));
    }
    slf.getattr("name")
}

/// `render_criterion` (utils.py:217-226).
#[pyfunction]
fn qb_render_criterion<'py>(py: Python<'py>, criterion: Bound<'py, PyAny>) -> R<'py> {
    render_criterion(py, &criterion)
}

pub(crate) fn render_criterion<'py>(py: Python<'py>, criterion: &Bound<'py, PyAny>) -> R<'py> {
    let quote = if db_type(py)?.as_deref() == Some("mariadb") {
        "`"
    } else {
        "\""
    };
    let kw = PyDict::new(py);
    kw.set_item("with_namespace", true)?;
    kw.set_item("quote_char", quote)?;
    kw.set_item("param_wrapper", Py::new(py, EscapedValueWrapper)?)?;
    kw.set_item("subquery", true)?;
    criterion.call_method("get_sql", (), Some(&kw))
}

/// `check_safe_sql_query(query, throw)` (frappe:frappe/utils/safe_exec.py:872-901).
pub(crate) fn check_safe_sql_query(
    py: Python<'_>,
    query: &Bound<'_, PyAny>,
    throw: bool,
) -> PyResult<bool> {
    let q = query.call_method0("strip")?.call_method0("lower")?;
    let text: String = q.extract()?;
    let into_file = !py
        .module("re")?
        .getattr("search")?
        .call1((r"\binto\s+(outfile|dumpfile)\b", &q))?
        .is_none();
    let allowed = text.starts_with("select")
        || text.starts_with("explain")
        || (text.starts_with("with") && db_type(py)?.as_deref() == Some("mariadb"));
    let reject = |message: &str| -> PyResult<bool> {
        if throw {
            let f = frappe(py)?;
            let kw = PyDict::new(py);
            kw.set_item("title", f.getattr("_")?.call1(("Unsafe SQL query",))?)?;
            kw.set_item("exc", f.getattr("PermissionError")?)?;
            f.getattr("throw")?
                .call((f.getattr("_")?.call1((message,))?,), Some(&kw))?;
        }
        Ok(false)
    };
    if into_file || !allowed {
        return reject("Read-Only queries are allowed");
    }
    if text.contains("__auth") {
        return reject("Reading passwords is not allowed");
    }
    Ok(true)
}

/// Who sends a query, for the check on server scripts.
#[derive(Clone, Copy)]
pub(crate) enum Caller {
    /// Python called `run` or `walk`: the index of that frame in `inspect.stack()`. Stock's stack has
    /// `prepare_query` and `execute_query` above it, RFrappe's only the Python wrapper.
    Frame(usize),
    /// Frappe's own code did. In stock that is a Python frame of the framework; in Rust there is none.
    Framework,
}

/// Stock's checks on what the query builder sends (utils.py:232-254), for a query it built and for a
/// statement RFrappe writes as text where stock's builder sends it (`Ctx::builder_sql`): decision 0008.
pub(crate) fn check_builder_sql(
    py: Python<'_>,
    text: &Bound<'_, PyAny>,
    caller: Caller,
) -> PyResult<()> {
    let flags = frappe(py)?.getattr("local")?.getattr("flags")?;
    let on =
        |flag: &str| -> PyResult<bool> { flags.call_method1("get", (flag, false))?.is_truthy() };
    if let Caller::Frame(index) = caller {
        if on("in_safe_exec")?
            && !check_safe_sql_query(py, text, false)?
            && script_frame(py, index)?
        {
            return Err(crate::frappe_exception(
                py,
                "PermissionError",
                ("Only SELECT SQL allowed in scripting",),
            ));
        }
    }
    if on("in_render_safe_exec")? {
        check_safe_sql_query(py, text, true)?;
    }
    Ok(())
}

thread_local! {
    /// The Python frames from which a server script is running callbacks (`call_back`), innermost last.
    static CALLING_BACK: RefCell<Vec<Py<PyAny>>> = const { RefCell::new(Vec::new()) };
}

/// Calls a function a CallbackManager holds. In stock its caller is the Python frame of
/// `CallbackManager.run`; in RFrappe that is Rust, and the nearest Python frame is the one that asked for
/// the commit or the rollback. `script_frame` is told here that this is a callback's call.
pub(crate) fn call_back<'py>(py: Python<'py>, function: &Bound<'py, PyAny>) -> R<'py> {
    let in_script = match crate::utils::local_opt(py, "flags")? {
        Some(flags) => flags.call_method1("get", ("in_safe_exec",))?.is_truthy()?,
        None => false,
    };
    if !in_script {
        return function.call0();
    }
    struct Left;
    impl Drop for Left {
        fn drop(&mut self) {
            CALLING_BACK.with_borrow_mut(|frames| frames.pop());
        }
    }
    let frame = py.module("sys")?.call_method0("_getframe")?;
    CALLING_BACK.with_borrow_mut(|frames| frames.push(frame.unbind()));
    let _left = Left;
    function.call0()
}

/// Whether frame `index` of the Python stack is a server script's (`SERVER_SCRIPT_FILE_PREFIX`,
/// frappe:frappe/utils/safe_exec.py:52). Where a callback is being run, stock has two frames of its own
/// above the script's, `CallbackManager.run` and the Database method, so `index` is one of them.
fn script_frame(py: Python<'_>, index: usize) -> PyResult<bool> {
    let stack = py.module("inspect")?.call_method0("stack")?;
    if stack.len()? <= index {
        return Ok(false);
    }
    let waiting = CALLING_BACK.with_borrow(|frames| frames.last().map(|f| f.clone_ref(py)));
    if let Some(waiting) = waiting {
        for at in 0..=index {
            if stack.get_item(at)?.getattr("frame")?.is(&waiting) {
                return Ok(false);
            }
        }
    }
    let filename: String = stack.get_item(index)?.getattr("filename")?.extract()?;
    Ok(filename.contains("<serverscript>"))
}

/// `run` for Rust, which is Frappe's own code (`Caller::Framework`).
pub(crate) trait RunQuery<'py> {
    fn run_query(&self) -> R<'py>;
    fn run_query_with(&self, kwargs: Option<&Bound<'py, PyDict>>) -> R<'py>;
}

impl<'py> RunQuery<'py> for Bound<'py, PyAny> {
    fn run_query(&self) -> R<'py> {
        self.run_query_with(None)
    }

    fn run_query_with(&self, kwargs: Option<&Bound<'py, PyDict>>) -> R<'py> {
        let py = self.py();
        let none = PyDict::new(py);
        execute(
            py,
            self,
            &PyTuple::empty(py),
            kwargs.unwrap_or(&none),
            Caller::Framework,
        )
    }
}

/// `prepare_query(query)` (utils.py:229-256).
fn prepare<'py>(
    py: Python<'py>,
    query: &Bound<'py, PyAny>,
    caller: Caller,
) -> PyResult<(Bound<'py, PyAny>, Bound<'py, PyAny>)> {
    let collector = Py::new(py, NamedParameterWrapper::new(py))?;
    let kw = PyDict::new(py);
    kw.set_item("param_wrapper", &collector)?;
    let text = query.call_method("get_sql", (), Some(&kw))?;
    check_builder_sql(py, &text, caller)?;
    let params = collector
        .bind(py)
        .borrow()
        .parameters
        .clone_ref(py)
        .into_bound(py);
    Ok((text, params.into_any()))
}

/// `QueryBuilder.walk` (utils.py:229-256).
#[pyfunction]
fn qb_prepare_query<'py>(
    py: Python<'py>,
    query: Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyTuple>> {
    let (text, params) = prepare(py, &query, Caller::Frame(2))?;
    PyTuple::new(py, [text, params])
}

fn dict_get<'py>(d: &Bound<'py, PyAny>, key: &str) -> PyResult<Option<Bound<'py, PyAny>>> {
    let v = d.call_method1("get", (key,))?;
    Ok((!v.is_none()).then_some(v))
}

/// `CORE_DOCTYPES` of frappe:frappe/database/query.py:37-48, which the masking skips.
fn query_core_doctype(py: Python<'_>, doctype: &str) -> PyResult<bool> {
    py.module("frappe.database.query")?
        .getattr("CORE_DOCTYPES")?
        .contains(doctype)
}

/// `mask_fields` (frappe:frappe/query_builder/utils.py:94-141).
fn mask_fields<'py>(
    py: Python<'py>,
    doctype: &str,
    fields: &Bound<'py, PyAny>,
    result: &Bound<'py, PyAny>,
    as_dict: bool,
    pluck: bool,
    parent_doctype: Option<&str>,
) -> R<'py> {
    if query_core_doctype(py, doctype)? {
        return Ok(result.clone());
    }
    let ctx = crate::site::Ctx::new(py)?;
    let loaded = ctx.meta(doctype)?;
    let masked = crate::permissions::masked_fields(&ctx, &loaded, parent_doctype)?;
    if masked.is_empty() {
        return Ok(result.clone());
    }
    if pluck {
        return crate::permissions::mask_pluck_results(py, result, &masked, fields);
    }
    if !as_dict {
        let mut index: Vec<(String, usize)> = Vec::new();
        for (idx, field) in fields.try_iter()?.enumerate() {
            let field = field?;
            let name_of = |attr: &str| -> PyResult<Option<String>> {
                match field.getattr_opt(attr)? {
                    Some(v) if v.is_truthy()? => Ok(Some(v.str()?.to_string())),
                    _ => Ok(None),
                }
            };
            if let Some(alias) = name_of("alias")? {
                index.push((alias, idx));
            } else if let Some(name) = name_of("name")? {
                index.push((name, idx));
            }
        }
        return crate::permissions::mask_list_results(py, result, &masked, &index);
    }
    crate::permissions::mask_dict_results(py, result, &masked)
}

/// `mask_child_query_fields` (frappe:frappe/query_builder/utils.py:180-197).
fn mask_child_query_fields<'py>(
    py: Python<'py>,
    child_queries: &Bound<'py, PyAny>,
    result: &Bound<'py, PyAny>,
) -> PyResult<()> {
    if !result.get_item(0)?.is_instance_of::<PyDict>() {
        return Ok(());
    }
    let ctx = crate::site::Ctx::new(py)?;
    for cq in child_queries.try_iter()? {
        let cq = cq?;
        let doctype: String = cq.getattr("doctype")?.extract()?;
        if query_core_doctype(py, &doctype)? {
            continue;
        }
        let parent: String = cq.getattr("parent_doctype")?.extract()?;
        let loaded = ctx.meta(&doctype)?;
        let masked = crate::permissions::masked_fields(&ctx, &loaded, Some(&parent))?;
        if masked.is_empty() {
            continue;
        }
        let fieldname: String = cq.getattr("fieldname")?.extract()?;
        for row in result.try_iter()? {
            let rows = row?.call_method1("get", (&fieldname,))?;
            let rows = if rows.is_truthy()? {
                rows
            } else {
                PyList::empty(py).into_any()
            };
            crate::permissions::mask_dict_results(py, &rows, &masked)?;
        }
    }
    Ok(())
}

/// `QueryBuilder.run` (utils.py:145-178).
#[pyfunction]
fn qb_execute_query<'py>(
    py: Python<'py>,
    query: Bound<'py, PyAny>,
    args: Bound<'py, PyTuple>,
    kwargs: Bound<'py, PyDict>,
) -> R<'py> {
    execute(py, &query, &args, &kwargs, Caller::Frame(1))
}

fn execute<'py>(
    py: Python<'py>,
    query: &Bound<'py, PyAny>,
    args: &Bound<'py, PyTuple>,
    kwargs: &Bound<'py, PyDict>,
    caller: Caller,
) -> R<'py> {
    let attrs = query.getattr("__dict__")?;
    let dt = dict_get(&attrs, "_doctype")?;
    let fields = dict_get(&attrs, "_fields_list")?;
    let child_queries = query.getattr("_child_queries")?;
    let name_field_injected = dict_get(&attrs, "_name_field_injected")?
        .map(|v| v.is_truthy())
        .transpose()?
        .unwrap_or(false);
    let (text, params) = prepare(py, query, caller)?;
    if conf_db_type(py)?.as_deref() == Some("sqlite") {
        return Err(not_built("frappe.qb on SQLite"));
    }
    let mut all = vec![text, params];
    all.extend(args.iter());
    let result = frappe(py)?
        .getattr("local")?
        .getattr("db")?
        .getattr("sql")?
        .call(PyTuple::new(py, all)?, Some(kwargs))?;

    if child_queries.is_truthy()?
        && child_queries.is_instance_of::<PyList>()
        && result.is_truthy()?
    {
        crate::engine::execute_child_queries(py, &child_queries, &result)?;
        if dt.as_ref().is_some_and(|d| d.is_truthy().unwrap_or(false)) {
            mask_child_query_fields(py, &child_queries, &result)?;
        }
    }
    let has_fields = match &fields {
        Some(f) => f.is_truthy()?,
        None => false,
    };
    let pluck = match kwargs.get_item("pluck")? {
        Some(p) => p.is_truthy()?,
        None => false,
    };
    let mut result = result;
    if result.is_truthy()?
        && dt.as_ref().is_some_and(|d| d.is_truthy().unwrap_or(false))
        && has_fields
    {
        // utils.py:162-166.
        let as_list = match kwargs.get_item("as_list")? {
            Some(v) => v.is_truthy()?,
            None => false,
        };
        let as_dict = match kwargs.get_item("as_dict")? {
            Some(v) => v.is_truthy()?,
            None => !as_list,
        };
        let pluck_value = match kwargs.get_item("pluck")? {
            Some(p) => p,
            None => false.into_pyobject(py)?.to_owned().into_any(),
        };
        let parent = dict_get(&attrs, "_parent_doctype")?;
        result = mask_fields(
            py,
            &dt.expect("checked").extract::<String>()?,
            &fields.expect("checked"),
            &result,
            as_dict,
            pluck_value.is_truthy()?,
            parent
                .map(|p| p.extract::<String>())
                .transpose()?
                .as_deref(),
        )?;
    }
    if name_field_injected && result.is_truthy()? && !pluck {
        let first = result.get_item(0)?;
        if first.is_instance_of::<PyDict>() {
            for row in result.try_iter()? {
                row?.call_method1("pop", ("name", py.None()))?;
            }
        } else {
            let rows = PyList::empty(py);
            let cut = PySlice::new(py, 0, -1, 1);
            for row in result.try_iter()? {
                rows.append(row?.get_item(&cut)?)?;
            }
            return Ok(if result.is_instance_of::<PyTuple>() {
                PyTuple::new(py, rows.iter())?.into_any()
            } else {
                rows.into_any()
            });
        }
    }
    Ok(result)
}

/// `EscapedLikeCriterion.get_sql` (query.py:70-71).
#[pyfunction]
fn qb_escaped_like_sql<'py>(
    py: Python<'py>,
    criterion: Bound<'py, PyAny>,
    kwargs: Bound<'py, PyDict>,
) -> PyResult<String> {
    let _ = py;
    let sql: String = criterion
        .call_method("get_sql", (), Some(&kwargs))?
        .extract()?;
    Ok(format!("{sql} ESCAPE '!'"))
}

/// `_aggregate` (functions.py:389-395): through the query engine (batch 2b).
#[pyfunction]
fn qb_aggregate<'py>(
    py: Python<'py>,
    function: Bound<'py, PyAny>,
    dt: Bound<'py, PyAny>,
    fieldname: Bound<'py, PyAny>,
    filters: Bound<'py, PyAny>,
    kwargs: Bound<'py, PyDict>,
) -> R<'py> {
    let pseudo = py
        .module("pypika.terms")?
        .getattr("PseudoColumn")?
        .call1((fieldname,))?;
    let fields = PyList::new(py, [function.call1((pseudo,))?])?;
    let kw = PyDict::new(py);
    kw.set_item("filters", filters)?;
    kw.set_item("fields", fields)?;
    let query = frappe(py)?
        .getattr("qb")?
        .getattr("get_query")?
        .call((dt,), Some(&kw))?;
    let v = query
        .run_query_with(Some(&kwargs))?
        .get_item(0)?
        .get_item(0)?;
    if v.is_truthy()? {
        Ok(v)
    } else {
        Ok(0i64.into_pyobject(py)?.into_any())
    }
}

/// `GROUP_CONCAT.__init__` (custom.py:12-19).
#[pyfunction]
fn qb_group_concat_init(
    py: Python<'_>,
    slf: Bound<'_, PyAny>,
    sup: Bound<'_, PyAny>,
    column: Bound<'_, PyAny>,
    alias: Bound<'_, PyAny>,
) -> PyResult<()> {
    let kw = PyDict::new(py);
    kw.set_item("alias", alias)?;
    sup.call_method("__init__", ("GROUP_CONCAT", column), Some(&kw))?;
    slf.setattr("_separator", ",")
}

/// `GROUP_CONCAT.get_sql` (custom.py:29-48).
#[pyfunction]
fn qb_group_concat_sql<'py>(
    py: Python<'py>,
    slf: Bound<'py, PyAny>,
    base_get_sql: Bound<'py, PyAny>,
    kwargs: Bound<'py, PyDict>,
) -> R<'py> {
    let query_alias = slf.getattr("alias")?;
    slf.setattr("alias", py.None())?;
    let sql = base_get_sql.call((), Some(&kwargs));
    slf.setattr("alias", &query_alias)?;
    let mut sql = sql?;
    let separator = slf.getattr("_separator")?;
    if separator.is_truthy()? {
        let escaped = frappe(py)?
            .getattr("db")?
            .call_method1("escape", (&separator,))?;
        let text: String = sql.extract()?;
        let mut chars = text.chars();
        chars.next_back();
        sql = PyString::new(
            py,
            &format!("{} SEPARATOR {})", chars.as_str(), escaped.str()?.to_cow()?),
        )
        .into_any();
    }
    if let Some(w) = kwargs.get_item("with_alias")? {
        if w.is_truthy()? {
            return format_alias_sql(py, &sql, &query_alias, &kwargs);
        }
    }
    Ok(sql)
}

/// `MATCH.__init__` (custom.py:88-96).
#[pyfunction]
fn qb_match_init(
    py: Python<'_>,
    slf: Bound<'_, PyAny>,
    sup: Bound<'_, PyAny>,
    column: Bound<'_, PyAny>,
    args: Bound<'_, PyTuple>,
    kwargs: Bound<'_, PyDict>,
) -> PyResult<()> {
    let alias = kwargs
        .get_item("alias")?
        .unwrap_or_else(|| py.None().into_bound(py));
    let mut all = vec![PyString::new(py, " MATCH").into_any(), column];
    all.extend(args.iter());
    let kw = PyDict::new(py);
    kw.set_item("alias", alias)?;
    sup.getattr("__init__")?
        .call(PyTuple::new(py, all)?, Some(&kw))?;
    slf.setattr("_Against", false)
}

/// `MATCH.get_function_sql` (custom.py:98-103).
#[pyfunction]
fn qb_match_sql<'py>(
    py: Python<'py>,
    slf: Bound<'py, PyAny>,
    base: Bound<'py, PyAny>,
    kwargs: Bound<'py, PyDict>,
) -> R<'py> {
    let s = base.call((), Some(&kwargs))?;
    let against = slf.getattr("_Against")?;
    if against.is_truthy()? {
        let text = format!("+{}*", against.str()?.to_cow()?);
        let escaped = frappe(py)?.getattr("db")?.call_method1("escape", (text,))?;
        return Ok(PyString::new(
            py,
            &format!(
                "{} AGAINST ({} IN BOOLEAN MODE)",
                s.str()?.to_cow()?,
                escaped.str()?.to_cow()?
            ),
        )
        .into_any());
    }
    Err(PyException::new_err(
        "Chain the `Against()` method with match to complete the query",
    ))
}

/// `ConstantColumn.get_sql` (custom.py:191-197).
#[pyfunction]
fn qb_constant_column_sql<'py>(
    py: Python<'py>,
    slf: Bound<'py, PyAny>,
    quote_char: Bound<'py, PyAny>,
    kwargs: Bound<'py, PyDict>,
) -> R<'py> {
    let secondary = match kwargs.get_item("secondary_quote_char")? {
        Some(s) if s.is_truthy()? => s,
        _ => PyString::new(py, "").into_any(),
    };
    let value = slf.getattr("value")?;
    let quoted = py
        .module("pypika.utils")?
        .getattr("format_quotes")?
        .call1((&value, secondary))?;
    let alias = slf.getattr("alias")?;
    let alias = if alias.is_truthy()? { alias } else { value };
    let kw = kwargs_copy(py, &kwargs)?;
    kw.set_item("quote_char", quote_char)?;
    format_alias_sql(py, &quoted, &alias, &kw)
}

fn refuse_sqlite(py: Python<'_>) -> PyResult<()> {
    if conf_db_type(py)?.as_deref() == Some("sqlite") {
        return Err(not_built(
            "the SQLite date functions of frappe.query_builder.custom",
        ));
    }
    Ok(())
}

/// `MonthName`, `Quarter`, `Month`, `Year` constructors (custom.py:243-285).
#[pyfunction]
fn qb_date_part_init(
    py: Python<'_>,
    slf: Bound<'_, PyAny>,
    sup: Bound<'_, PyAny>,
    name: &str,
    date_part: Option<&str>,
    field: Bound<'_, PyAny>,
    alias: Bound<'_, PyAny>,
) -> PyResult<()> {
    refuse_sqlite(py)?;
    slf.setattr("_sqlite", false)?;
    if let Some(part) = date_part {
        slf.setattr("_date_part", part)?;
    }
    let kw = PyDict::new(py);
    kw.set_item("alias", alias)?;
    sup.call_method("__init__", (name, field), Some(&kw))?;
    Ok(())
}

/// `_IntegerDatePart.get_sql` (custom.py:229-240).
#[pyfunction]
fn qb_date_part_sql<'py>(
    py: Python<'py>,
    slf: Bound<'py, PyAny>,
    base: Bound<'py, PyAny>,
    kwargs: Bound<'py, PyDict>,
) -> R<'py> {
    if slf.getattr("_sqlite")?.is_truthy()? {
        refuse_sqlite(py)?;
        return Err(not_built(
            "the SQLite date functions of frappe.query_builder.custom",
        ));
    }
    base.call((), Some(&kwargs))
}

/// `MonthName.get_function_sql` (custom.py:251-255).
#[pyfunction]
fn qb_date_part_function_sql<'py>(
    py: Python<'py>,
    slf: Bound<'py, PyAny>,
    base: Bound<'py, PyAny>,
    kwargs: Bound<'py, PyDict>,
) -> R<'py> {
    qb_date_part_sql(py, slf, base, kwargs)
}

/// `_StandardTimestamp.__init__` (functions.py:115-120).
#[pyfunction]
fn qb_timestamp_init(
    py: Python<'_>,
    sup: Bound<'_, PyAny>,
    term: Bound<'_, PyAny>,
    time: Bound<'_, PyAny>,
    alias: Bound<'_, PyAny>,
) -> PyResult<()> {
    let kw = PyDict::new(py);
    kw.set_item("alias", alias)?;
    if time.is_none() {
        sup.call_method("__init__", ("TIMESTAMP", term), Some(&kw))?;
    } else {
        sup.call_method("__init__", ("TIMESTAMP", term, time), Some(&kw))?;
    }
    Ok(())
}

/// `_MariaDBJSONContains.__init__` (functions.py:284-289).
#[pyfunction]
fn qb_json_contains_init(
    py: Python<'_>,
    sup: Bound<'_, PyAny>,
    target: Bound<'_, PyAny>,
    candidate: Bound<'_, PyAny>,
    kwargs: Bound<'_, PyDict>,
) -> PyResult<()> {
    let terms = py.module("pypika.terms")?;
    let candidate = if candidate.is_instance(&terms.getattr("Term")?)? {
        candidate
    } else {
        terms.getattr("JSON")?.call1((candidate,))?
    };
    sup.call_method(
        "__init__",
        ("JSON_CONTAINS", target, candidate),
        Some(&kwargs),
    )?;
    Ok(())
}

/// `Cast_.__init__` (functions.py:363-377).
#[pyfunction]
fn qb_cast_init(
    py: Python<'_>,
    slf: Bound<'_, PyAny>,
    sup: Bound<'_, PyAny>,
    value: Bound<'_, PyAny>,
    as_type: Bound<'_, PyAny>,
    alias: Bound<'_, PyAny>,
) -> PyResult<()> {
    let varchar = db_type(py)?.as_deref() == Some("mariadb")
        && ((as_type.hasattr("get_sql")?
            && as_type
                .call_method0("get_sql")?
                .call_method0("lower")?
                .eq("varchar")?)
            || as_type.str()?.call_method0("lower")?.eq("varchar")?);
    let kw = PyDict::new(py);
    kw.set_item("alias", alias)?;
    if varchar {
        sup.call_method("__init__", ("CONCAT", value, ""), Some(&kw))?;
    } else {
        sup.call_method("__init__", ("CAST", value), Some(&kw))?;
        slf.setattr("as_type", as_type)?;
    }
    Ok(())
}

/// `Cast_.get_special_params_sql` (functions.py:379-386).
#[pyfunction]
fn qb_cast_special_params_sql<'py>(
    py: Python<'py>,
    slf: Bound<'py, PyAny>,
    kwargs: Bound<'py, PyDict>,
) -> PyResult<Option<String>> {
    let name: String = slf.getattr("name")?.extract()?;
    if name.to_lowercase() != "cast" {
        return Ok(None);
    }
    let as_type = slf.getattr("as_type")?;
    let type_sql: String = if as_type.hasattr("get_sql")? {
        as_type
            .call_method("get_sql", (), Some(&kwargs))?
            .str()?
            .extract()?
    } else {
        as_type.str()?.call_method0("upper")?.extract()?
    };
    let _ = py;
    Ok(Some(format!("AS {type_sql}")))
}

/// For the SQLite-only methods kept on MariaDB classes.
#[pyfunction]
fn qb_not_for_mariadb(what: &str) -> PyResult<()> {
    Err(not_built(&format!("{what} (SQLite only)")))
}

// ---- frappe.database.operator_map (operator_map.py:14-139) --------------------------------

#[pyfunction]
fn like<'py>(key: Bound<'py, PyAny>, value: Bound<'py, PyAny>) -> R<'py> {
    key.call_method1("like", (value,))
}

#[pyfunction]
fn ilike<'py>(key: Bound<'py, PyAny>, value: Bound<'py, PyAny>) -> R<'py> {
    key.call_method1("ilike", (value,))
}

fn split_str<'py>(value: Bound<'py, PyAny>) -> R<'py> {
    if value.is_instance_of::<PyString>() {
        value.call_method1("split", (",",))
    } else {
        Ok(value)
    }
}

#[pyfunction]
fn func_in<'py>(py: Python<'py>, key: Bound<'py, PyAny>, value: Bound<'py, PyAny>) -> R<'py> {
    let value = split_str(value)?;
    let list = PyList::empty(py);
    for v in value.try_iter()? {
        let v = v?;
        let v = if v.is_none() {
            PyString::new(py, "").into_any()
        } else {
            v
        };
        list.append(&v)?;
    }
    let has_empty = list.contains("")?;
    let isin = key.call_method1("isin", (&list,))?;
    if has_empty {
        isin.bitor(key.call_method0("isnull")?)
    } else {
        Ok(isin)
    }
}

#[pyfunction]
fn not_like<'py>(key: Bound<'py, PyAny>, value: Bound<'py, PyAny>) -> R<'py> {
    key.call_method1("not_like", (value,))
}

#[pyfunction]
fn func_not_in<'py>(key: Bound<'py, PyAny>, value: Bound<'py, PyAny>) -> R<'py> {
    key.call_method1("notin", (split_str(value)?,))
}

#[pyfunction]
fn func_regex<'py>(key: Bound<'py, PyAny>, value: Bound<'py, PyAny>) -> R<'py> {
    key.call_method1("regex", (value,))
}

#[pyfunction]
fn func_between<'py>(py: Python<'py>, key: Bound<'py, PyAny>, value: Bound<'py, PyAny>) -> R<'py> {
    let args = PyTuple::new(py, value.try_iter()?.collect::<PyResult<Vec<_>>>()?)?;
    let slice = py.module("builtins")?.getattr("slice")?.call1(args)?;
    key.get_item(slice)
}

/// `func_is(key, value, empty_value="")` (operator_map.py:120-129): `empty_value` also counts as
/// not set; None means only NULL does.
#[pyfunction]
#[pyo3(signature = (key, value, *args, **kwargs))]
fn func_is<'py>(
    py: Python<'py>,
    key: Bound<'py, PyAny>,
    value: Bound<'py, PyAny>,
    args: Bound<'py, PyTuple>,
    kwargs: Option<Bound<'py, PyDict>>,
) -> R<'py> {
    let mut empty_value = PyString::new(py, "").into_any();
    if args.len() > 1 {
        return Err(pyo3::exceptions::PyTypeError::new_err(format!(
            "func_is() takes from 2 to 3 positional arguments but {} were given",
            args.len() + 2
        )));
    }
    if let Ok(v) = args.get_item(0) {
        empty_value = v;
    }
    if let Some(kw) = kwargs {
        for (k, v) in kw.iter() {
            let k: String = k.extract()?;
            if k != "empty_value" || !args.is_empty() {
                return Err(pyo3::exceptions::PyTypeError::new_err(format!(
                    "func_is() got an unexpected keyword argument '{k}'"
                )));
            }
            empty_value = v;
        }
    }
    let text: String = py
        .module("frappe.utils.data")?
        .getattr("cstr")?
        .call1((value,))?
        .call_method0("lower")?
        .extract()?;
    use pyo3::basic::CompareOp;
    match text.as_str() {
        "set" if empty_value.is_none() => key.call_method0("isnotnull"),
        "set" => key.rich_compare(empty_value, CompareOp::Ne),
        "not set" if empty_value.is_none() => key.call_method0("isnull"),
        "not set" => key
            .call_method0("isnull")?
            .bitor(key.rich_compare(empty_value, CompareOp::Eq)?),
        _ => Err(PyValueError::new_err(
            "`is` operator only supports `set` and `not set` as value",
        )),
    }
}

#[pyfunction]
fn func_timespan<'py>(py: Python<'py>, key: Bound<'py, PyAny>, value: Bound<'py, PyAny>) -> R<'py> {
    let range = py
        .module("frappe.utils.data")?
        .getattr("get_timespan_date_range")?
        .call1((value,))?;
    func_between(py, key, range)
}

pub(crate) fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    let py = module.py();
    module.add_class::<NamedParameterWrapper>()?;
    module.add_class::<EscapedValueWrapper>()?;
    module.add_class::<ImportMapper>()?;
    module.add_function(wrap_pyfunction!(qb_flatten, module)?)?;
    module.add_function(wrap_pyfunction!(qb_validate_doctype, module)?)?;
    module.add_function(wrap_pyfunction!(qb_doctype, module)?)?;
    module.add_function(wrap_pyfunction!(qb_with_table, module)?)?;
    module.add_function(wrap_pyfunction!(qb_get_query_builder, module)?)?;
    module.add_function(wrap_pyfunction!(qb_value_wrapper_sql, module)?)?;
    module.add_function(wrap_pyfunction!(qb_function_sql, module)?)?;
    module.add_function(wrap_pyfunction!(qb_subquery_init, module)?)?;
    module.add_function(wrap_pyfunction!(qb_subquery_sql, module)?)?;
    module.add_function(wrap_pyfunction!(qb_like_sql, module)?)?;
    module.add_function(wrap_pyfunction!(qb_like, module)?)?;
    module.add_function(wrap_pyfunction!(qb_pseudo_column_sql, module)?)?;
    module.add_function(wrap_pyfunction!(qb_render_criterion, module)?)?;
    module.add_function(wrap_pyfunction!(qb_prepare_query, module)?)?;
    module.add_function(wrap_pyfunction!(qb_execute_query, module)?)?;
    module.add_function(wrap_pyfunction!(qb_aggregate, module)?)?;
    module.add_function(wrap_pyfunction!(qb_group_concat_init, module)?)?;
    module.add_function(wrap_pyfunction!(qb_group_concat_sql, module)?)?;
    module.add_function(wrap_pyfunction!(qb_match_init, module)?)?;
    module.add_function(wrap_pyfunction!(qb_match_sql, module)?)?;
    module.add_function(wrap_pyfunction!(qb_constant_column_sql, module)?)?;
    module.add_function(wrap_pyfunction!(qb_date_part_init, module)?)?;
    module.add_function(wrap_pyfunction!(qb_date_part_sql, module)?)?;
    module.add_function(wrap_pyfunction!(qb_date_part_function_sql, module)?)?;
    module.add_function(wrap_pyfunction!(qb_timestamp_init, module)?)?;
    module.add_function(wrap_pyfunction!(qb_json_contains_init, module)?)?;
    module.add_function(wrap_pyfunction!(qb_cast_init, module)?)?;
    module.add_function(wrap_pyfunction!(qb_cast_special_params_sql, module)?)?;
    module.add_function(wrap_pyfunction!(qb_not_for_mariadb, module)?)?;
    module.add_function(wrap_pyfunction!(qb_escaped_like_sql, module)?)?;

    let ops = PyModule::new(py, "operator_map")?;
    ops.add_function(wrap_pyfunction!(like, &ops)?)?;
    ops.add_function(wrap_pyfunction!(ilike, &ops)?)?;
    ops.add_function(wrap_pyfunction!(func_in, &ops)?)?;
    ops.add_function(wrap_pyfunction!(not_like, &ops)?)?;
    ops.add_function(wrap_pyfunction!(func_not_in, &ops)?)?;
    ops.add_function(wrap_pyfunction!(func_regex, &ops)?)?;
    ops.add_function(wrap_pyfunction!(func_between, &ops)?)?;
    ops.add_function(wrap_pyfunction!(func_is, &ops)?)?;
    ops.add_function(wrap_pyfunction!(func_timespan, &ops)?)?;
    module.add_submodule(&ops)?;
    Ok(())
}
