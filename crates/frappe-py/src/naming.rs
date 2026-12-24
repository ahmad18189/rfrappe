//! `frappe.model.naming` (BOT-03 batch 4a): naming series, `make_autoname`, the autoname options
//! and the series counter, rebuilt in Rust (ARC-01: Rust owns naming).
//!
//! Stock sources are `frappe:frappe/model/naming.py`, cited per function. The counter statements
//! go through `frappe.qb` (Frappe's PyPika fork renders them, decision 0006) and `frappe.db.sql`
//! with stock's text, so the database sees what stock sends. Python's `re` is used where stock
//! matches a Python regular expression, so the character classes are Python's.

use crate::imports::Modules;
use crate::qb::RunQuery;
use crate::utils::{frappe, kw, raise, s, tr};
use frappe_core::naming as core;
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;
use pyo3::types::{PyCFunction, PyDict, PyList, PyString, PyTuple};
use std::sync::{Arc, Mutex};

type R<'py> = PyResult<Bound<'py, PyAny>>;

const NAMING_SERIES_PATTERN: &str = r"^[\w\- \/.#{}]+$";
const BRACED_PARAMS_PATTERN: &str = r"(\{[\w | #]+\})";

/// `_(template).format(*args)`.
fn tr_format<'py>(py: Python<'py>, template: &str, args: &[Bound<'py, PyAny>]) -> R<'py> {
    tr(py, &s(py, template))?.call_method1("format", PyTuple::new(py, args)?)
}

/// `frappe.throw(msg, exc)`: always an error.
fn throw(py: Python<'_>, msg: &Bound<'_, PyAny>, exc: Option<Bound<'_, PyAny>>) -> PyErr {
    let call = || -> PyResult<()> {
        let throw = frappe(py)?.getattr("throw")?;
        match exc {
            Some(exc) => throw.call((msg,), Some(&kw(py, &[("exc", exc)])?))?,
            None => throw.call1((msg,))?,
        };
        Ok(())
    };
    match call() {
        Ok(()) => PyValueError::new_err("frappe.throw returned"),
        Err(e) => e,
    }
}

fn invalid_series_error(py: Python<'_>) -> R<'_> {
    py.module("frappe.model.naming")?
        .getattr("InvalidNamingSeriesError")
}

fn bold<'py>(py: Python<'py>, text: &str) -> R<'py> {
    frappe(py)?.getattr("bold")?.call1((text,))
}

fn cint(py: Python<'_>, v: &Bound<'_, PyAny>) -> PyResult<i64> {
    frappe(py)?
        .getattr("utils")?
        .getattr("cint")?
        .call1((v,))?
        .extract()
}

/// `cstr(v).strip()`, with Python's `str.strip`.
fn cstr_strip(py: Python<'_>, v: &Bound<'_, PyAny>) -> PyResult<String> {
    frappe(py)?
        .getattr("utils")?
        .getattr("cstr")?
        .call1((v,))?
        .call_method0("strip")?
        .extract()
}

fn re_match(py: Python<'_>, pattern: &str, text: &str) -> PyResult<bool> {
    Ok(!py
        .module("re")?
        .call_method1("match", (pattern, text))?
        .is_none())
}

fn db(py: Python<'_>) -> R<'_> {
    frappe(py)?.getattr("db")
}

/// `frappe.query_builder.DocType("Series")`.
fn series_table(py: Python<'_>) -> R<'_> {
    py.module("frappe.query_builder")?
        .getattr("DocType")?
        .call1(("Series",))
}

/// `frappe.qb.from_(series).where(series.name == key).for_update().select("current").run()`
/// (getseries and revert_series_if_last, naming.py:419, 480).
fn locked_current<'py>(py: Python<'py>, key: &Bound<'py, PyAny>) -> R<'py> {
    let series = series_table(py)?;
    frappe(py)?
        .getattr("qb")?
        .call_method1("from_", (&series,))?
        .call_method1(
            "where",
            (series.getattr("name")?.call_method1("__eq__", (key,))?,),
        )?
        .call_method0("for_update")?
        .call_method1("select", ("current",))?
        .run_query()
}

/// The first value of the first row, or None.
fn first_value<'py>(rows: &Bound<'py, PyAny>) -> PyResult<Option<Bound<'py, PyAny>>> {
    if !rows.is_truthy()? {
        return Ok(None);
    }
    let v = rows.get_item(0)?.get_item(0)?;
    Ok((!v.is_none()).then_some(v))
}

/// `getseries(key, digits)` (naming.py:408-432), MariaDB branch.
#[pyfunction]
pub(crate) fn getseries(py: Python<'_>, key: &Bound<'_, PyAny>, digits: i64) -> PyResult<String> {
    let current = match first_value(&locked_current(py, key)?)? {
        Some(current) => {
            db(py)?.call_method1(
                "sql",
                (
                    "UPDATE `tabSeries` SET `current` = `current` + 1 WHERE `name`=%s",
                    PyTuple::new(py, [key])?,
                ),
            )?;
            cint(py, &current)? + 1
        }
        None => {
            db(py)?.call_method1(
                "sql",
                (
                    "INSERT INTO `tabSeries` (`name`, `current`) VALUES (%s, 1)",
                    PyTuple::new(py, [key])?,
                ),
            )?;
            1
        }
    };
    core::zero_pad(current, digits).map_err(|e| raise(py, e))
}

/// `has_custom_parser(e)` (naming.py:390-392).
#[pyfunction]
pub(crate) fn has_custom_parser<'py>(py: Python<'py>, e: &Bound<'py, PyAny>) -> R<'py> {
    frappe(py)?
        .getattr("get_hooks")?
        .call1(("naming_series_variables", PyDict::new(py)))?
        .call_method1("get", (e,))
}

/// `determine_consecutive_week_number(datetime)` (naming.py:395-405).
#[pyfunction]
pub(crate) fn determine_consecutive_week_number(datetime: &Bound<'_, PyAny>) -> PyResult<String> {
    let month: u32 = datetime.getattr("month")?.extract()?;
    let w: String = crate::utils_date::strftime(datetime, "%V")?.extract()?;
    Ok(core::consecutive_week(month, &w))
}

/// `parse_naming_series(parts, doctype=None, doc=None, number_generator=None)` (naming.py:326-387).
#[pyfunction]
#[pyo3(signature = (parts, doctype=None, doc=None, number_generator=None))]
pub(crate) fn parse_naming_series<'py>(
    py: Python<'py>,
    parts: &Bound<'py, PyAny>,
    doctype: Option<Bound<'py, PyAny>>,
    doc: Option<Bound<'py, PyAny>>,
    number_generator: Option<Bound<'py, PyAny>>,
) -> PyResult<String> {
    let _ = doctype;
    let parts: Vec<Bound<'py, PyAny>> = if parts.is_instance_of::<PyString>() {
        parts
            .call_method1("split", (".",))?
            .try_iter()?
            .collect::<PyResult<_>>()?
    } else {
        parts.try_iter()?.collect::<PyResult<_>>()?
    };
    let doc = doc.filter(|d| !d.is_none());
    let sentinel = py.module("builtins")?.getattr("object")?.call0()?;
    let today = frappe(py)?
        .getattr("utils")?
        .getattr("now_datetime")?
        .call0()?;
    let dt = py.module("datetime")?;
    let part_types = PyTuple::new(
        py,
        [
            py.module("builtins")?.getattr("int")?,
            py.module("builtins")?.getattr("str")?,
            dt.getattr("datetime")?,
            dt.getattr("date")?,
            dt.getattr("time")?,
            dt.getattr("timedelta")?,
        ],
    )?;
    let mut name = String::new();
    let mut series_set = false;
    for e in parts {
        if !e.is_truthy()? {
            continue;
        }
        let text: String = e.extract()?;
        let strftime = |f: &str| crate::utils_date::strftime(&today, f);
        let part: Bound<'py, PyAny> = if text.starts_with('#') {
            if series_set {
                s(py, "")
            } else {
                let digits = text.chars().count();
                series_set = true;
                match &number_generator {
                    Some(generator) if !generator.is_none() => {
                        generator.call1((name.as_str(), digits))?
                    }
                    _ => s(py, &getseries(py, &s(py, &name), digits as i64)?),
                }
            }
        } else if let Some(method) =
            Some(has_custom_parser(py, &e)?).filter(|m| m.is_truthy().unwrap_or(false))
        {
            let doc_arg = doc.clone().unwrap_or_else(|| py.None().into_bound(py));
            frappe(py)?
                .getattr("get_attr")?
                .call1((method.get_item(0)?,))?
                .call1((doc_arg, &e))?
        } else {
            match text.as_str() {
                "YY" => strftime("%y")?,
                "MM" => strftime("%m")?,
                "DD" => strftime("%d")?,
                "YYYY" => strftime("%Y")?,
                "JJJ" => strftime("%j")?,
                "WW" => s(py, &determine_consecutive_week_number(&today)?),
                "timestamp" => today.str()?.into_any(),
                _ => {
                    let from_doc = match &doc {
                        Some(d) if d.is_truthy()? => {
                            text.starts_with('{')
                                || !d.call_method1("get", (&e, &sentinel))?.is(&sentinel)
                        }
                        _ => false,
                    };
                    match (&doc, from_doc) {
                        (Some(d), true) => {
                            let field = text.replace(['{', '}'], "");
                            d.call_method1("get", (field,))?
                        }
                        _ => e.clone(),
                    }
                }
            }
        };
        if part.is_instance_of::<PyString>() {
            name.push_str(&part.extract::<String>()?);
        } else if part.is_instance(&part_types)? {
            name.push_str(&cstr_strip(py, &part)?);
        }
    }
    Ok(name)
}

/// `NamingSeries` (naming.py:47-138). `register` reassigns `__name__` so that the type's C name,
/// which CPython puts in attribute errors (`'NamingSeries' object has no attribute ...`), is the
/// bare class name, as for stock's Python class, rather than PyO3's dotted spec name.
#[pyclass(module = "frappe.model.naming", name = "NamingSeries", subclass)]
pub(crate) struct NamingSeries {
    #[pyo3(get, set)]
    series: String,
}

impl NamingSeries {
    /// `parse_naming_series(self.series, doc=doc, number_generator=generator)`.
    fn parse_with<'py>(
        &self,
        py: Python<'py>,
        doc: Option<Bound<'py, PyAny>>,
        generator: Bound<'py, PyAny>,
    ) -> PyResult<String> {
        parse_naming_series(py, &s(py, &self.series), None, doc, Some(generator))
    }
}

#[pymethods]
impl NamingSeries {
    #[new]
    fn new(series: String) -> Self {
        NamingSeries {
            series: core::series_with_number(&series),
        }
    }

    /// `validate` (naming.py:57-78).
    fn validate(&self, py: Python<'_>) -> PyResult<()> {
        let b = bold(py, &self.series)?;
        if !core::series_has_dot(&self.series) {
            let msg = tr_format(py, "Invalid naming series {}: dot (.) missing", &[b])?;
            return Err(throw(py, &msg, Some(invalid_series_error(py)?)));
        }
        if !re_match(py, NAMING_SERIES_PATTERN, &self.series)? {
            let msg = tr_format(
                py,
                "Special Characters except '-', '#', '.', '/', '{{' and '}}' not allowed in naming series {0}",
                &[b],
            )?;
            return Err(throw(py, &msg, Some(invalid_series_error(py)?)));
        }
        if !core::series_hash_has_dot(&self.series) {
            let msg = tr_format(
                py,
                "Invalid naming series {}: dot (.) missing before the numeric placeholders. Kindly use a format like <b>ABCD.#####</b>.",
                &[b],
            )?;
            return Err(throw(py, &msg, Some(invalid_series_error(py)?)));
        }
        Ok(())
    }

    /// `generate_next_name(doc, *, ignore_validate=False)` (naming.py:80-85).
    #[pyo3(signature = (doc, *, ignore_validate=false))]
    fn generate_next_name<'py>(
        &self,
        py: Python<'py>,
        doc: Bound<'py, PyAny>,
        ignore_validate: bool,
    ) -> PyResult<String> {
        if !ignore_validate {
            self.validate(py)?;
        }
        let parts = PyList::new(py, self.series.split('.'))?;
        parse_naming_series(py, parts.as_any(), None, Some(doc), None)
    }

    /// `get_prefix(doc=None)` (naming.py:87-109): the series up to its number part.
    #[pyo3(signature = (doc=None))]
    fn get_prefix<'py>(&self, py: Python<'py>, doc: Option<Bound<'py, PyAny>>) -> PyResult<String> {
        let seen: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
        let store = seen.clone();
        let fake = PyCFunction::new_closure(
            py,
            None,
            None,
            move |args: &Bound<'_, PyTuple>, _kw: Option<&Bound<'_, PyDict>>| -> PyResult<String> {
                let partial: String = args.get_item(0)?.extract()?;
                let digits: usize = args.get_item(1)?.extract()?;
                *store.lock().unwrap_or_else(|p| p.into_inner()) = Some(partial);
                Ok("#".repeat(digits))
            },
        )?;
        self.parse_with(py, doc, fake.into_any())?;
        let prefix = seen.lock().unwrap_or_else(|p| p.into_inner()).take();
        match prefix {
            Some(p) => Ok(p),
            None => {
                let msg = tr_format(py, "Invalid Naming Series: {}", &[s(py, &self.series)])?;
                Err(throw(py, &msg, None))
            }
        }
    }

    /// `get_preview(doc=None)` (naming.py:111-123).
    #[pyo3(signature = (doc=None))]
    fn get_preview<'py>(
        &self,
        py: Python<'py>,
        doc: Option<Bound<'py, PyAny>>,
    ) -> PyResult<Vec<String>> {
        let mut out = Vec::new();
        for count in 1..4i64 {
            let fake = PyCFunction::new_closure(
                py,
                None,
                None,
                move |args: &Bound<'_, PyTuple>,
                      _kw: Option<&Bound<'_, PyDict>>|
                      -> PyResult<String> {
                    let digits: i64 = args.get_item(1)?.extract()?;
                    core::zero_pad(count, digits).map_err(|e| raise(args.py(), e))
                },
            )?;
            out.push(self.parse_with(py, doc.clone(), fake.into_any())?);
        }
        Ok(out)
    }

    /// `update_counter(new_count, doc=None)` (naming.py:125-133).
    #[pyo3(signature = (new_count, doc=None))]
    fn update_counter<'py>(
        &self,
        py: Python<'py>,
        new_count: Bound<'py, PyAny>,
        doc: Option<Bound<'py, PyAny>>,
    ) -> PyResult<()> {
        let qb = frappe(py)?.getattr("qb")?;
        let series = qb.call_method1("DocType", ("Series",))?;
        let prefix = self.get_prefix(py, doc)?;
        let found = db(py)?.call_method(
            "get_value",
            ("Series", prefix.as_str(), "name"),
            Some(&kw(py, &[("order_by", s(py, "name"))])?),
        )?;
        if found.is_none() {
            qb.call_method1("into", (&series,))?
                .call_method1("insert", (prefix.as_str(), 0))?
                .call_method1("columns", ("name", "current"))?
                .run_query()?;
        }
        let count = cint(py, &new_count)?;
        qb.call_method1("update", (&series,))?
            .call_method1("set", (series.getattr("current")?, count))?
            .call_method1(
                "where",
                (series
                    .getattr("name")?
                    .call_method1("__eq__", (prefix.as_str(),))?,),
            )?
            .run_query()?;
        Ok(())
    }

    /// `get_current_value(doc=None)` (naming.py:135-138).
    #[pyo3(signature = (doc=None))]
    fn get_current_value<'py>(
        &self,
        py: Python<'py>,
        doc: Option<Bound<'py, PyAny>>,
    ) -> PyResult<i64> {
        let prefix = self.get_prefix(py, doc)?;
        let v = db(py)?.call_method(
            "get_value",
            ("Series", prefix.as_str(), "current"),
            Some(&kw(
                py,
                &[
                    ("order_by", s(py, "name")),
                    ("for_update", true.into_pyobject(py)?.to_owned().into_any()),
                ],
            )?),
        )?;
        cint(py, &v)
    }
}

/// `_get_timestamp_prefix() + _generate_random_string(7)`, cut to 10 (naming.py:290-307): the
/// request part is the last character of `frappe.monitor.get_trace_id()` (frappe:frappe/
/// monitor.py:42-45), `frappe.local.monitor.data.uuid` when a monitor runs.
pub(crate) fn hash_name(py: Python<'_>) -> PyResult<String> {
    let trace_id = match crate::utils::local_opt(py, "monitor")? {
        Some(m) => m
            .getattr("data")?
            .getattr("uuid")?
            .extract::<Option<String>>()?,
        None => None,
    };
    let request_part: String = trace_id.unwrap_or_default().chars().rev().take(1).collect();
    let deciseconds = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| (d.as_secs_f64() * 10.0) as u64)
        .unwrap_or(0);
    let bytes = frappe_core::site::random_bytes(7).map_err(pyo3::exceptions::PyOSError::new_err)?;
    let mut random = [0u8; 7];
    random.copy_from_slice(&bytes);
    Ok(core::hash_name(deciseconds, &random, &request_part))
}

/// `_generate_random_string(length=10)` (naming.py:310-323).
#[pyfunction]
pub(crate) fn generate_random_string(length: Bound<'_, PyAny>) -> PyResult<String> {
    // Python's own function, as in stock: it refuses a negative length and one there is no memory for.
    let bytes: Vec<u8> = length
        .py()
        .module("secrets")?
        .call_method1("token_bytes", (&length,))?
        .extract()?;
    let mut text = core::b32hexencode(&bytes).to_lowercase();
    if !length.is_none() {
        text.truncate(bytes.len()); // `[:None]` is the whole text
    }
    Ok(text)
}

/// `make_autoname(key="", doctype="", doc="", *, ignore_validate=False)` (naming.py:271-293).
#[pyfunction]
#[pyo3(signature = (key=String::new(), doctype=None, doc=None, *, ignore_validate=false))]
pub(crate) fn make_autoname<'py>(
    py: Python<'py>,
    key: String,
    doctype: Option<Bound<'py, PyAny>>,
    doc: Option<Bound<'py, PyAny>>,
    ignore_validate: bool,
) -> PyResult<String> {
    let _ = doctype;
    if key == "hash" {
        return hash_name(py);
    }
    let series = NamingSeries::new(key);
    let doc = doc.unwrap_or_else(|| py.None().into_bound(py));
    series.generate_next_name(py, doc, ignore_validate)
}

/// `revert_series_if_last(key, name, doc=None)` (naming.py:435-487).
#[pyfunction]
#[pyo3(signature = (key, name, doc=None))]
pub(crate) fn revert_series_if_last<'py>(
    py: Python<'py>,
    key: String,
    name: String,
    doc: Option<Bound<'py, PyAny>>,
) -> PyResult<()> {
    let Some((prefix, name)) = core::revert_prefix(&key, &name) else {
        return Ok(());
    };
    let (prefix, count) = if prefix.contains('.') {
        let parts = PyList::new(py, prefix.split('.'))?;
        let resolved = parse_naming_series(py, parts.as_any(), None, doc, None)?;
        let (head, tail) = core::split_at_chars(&name, resolved.chars().count());
        (head, cint(py, &s(py, &tail))?)
    } else {
        let rest = name.replace(&prefix, "");
        (prefix, cint(py, &s(py, &rest))?)
    };
    let current = locked_current(py, &s(py, &prefix))?;
    if current.is_truthy()? && current.get_item(0)?.get_item(0)?.eq(count)? {
        db(py)?.call_method1(
            "sql",
            (
                "UPDATE `tabSeries` SET `current` = `current` - 1 WHERE `name`=%s",
                prefix.as_str(),
            ),
        )?;
    }
    Ok(())
}

/// `get_default_naming_series(doctype)` (naming.py:490-498).
#[pyfunction]
pub(crate) fn get_default_naming_series<'py>(
    py: Python<'py>,
    doctype: &Bound<'py, PyAny>,
) -> PyResult<Option<String>> {
    let meta = crate::site::Ctx::new(py)?.meta(&doctype.extract::<String>()?)?;
    Ok(meta.meta.field("naming_series").and_then(|f| {
        f.options
            .clone()
            .unwrap_or_default()
            .split('\n')
            .find(|o| !o.is_empty())
            .map(str::to_string)
    }))
}

/// `set_name_by_naming_series(doc)` (naming.py:260-268).
#[pyfunction]
pub(crate) fn set_name_by_naming_series<'py>(
    py: Python<'py>,
    doc: Bound<'py, PyAny>,
) -> PyResult<()> {
    if !doc.getattr("naming_series")?.is_truthy()? {
        let default = get_default_naming_series(py, &doc.getattr("doctype")?)?;
        doc.setattr("naming_series", default)?;
    }
    let series = doc.getattr("naming_series")?;
    if !series.is_truthy()? {
        let msg = tr(py, &s(py, "Naming Series mandatory"))?;
        return Err(throw(py, &msg, None));
    }
    let key = format!("{}.#####", series.str()?);
    let name = make_autoname(py, key, Some(s(py, "")), Some(doc.clone()), false)?;
    doc.setattr("name", name)
}

/// `_format_autoname(autoname, doc)` (naming.py:600-617).
fn format_autoname<'py>(
    py: Python<'py>,
    autoname: &str,
    doc: &Bound<'py, PyAny>,
) -> PyResult<String> {
    let value = match autoname.find(':') {
        Some(i) => &autoname[i + 1..],
        None => autoname,
    };
    let doc = doc.clone().unbind();
    let replace = PyCFunction::new_closure(
        py,
        None,
        None,
        move |args: &Bound<'_, PyTuple>, _kw: Option<&Bound<'_, PyDict>>| -> PyResult<String> {
            let py = args.py();
            let param: String = args.get_item(0)?.call_method0("group")?.extract()?;
            let inner: String = param
                .chars()
                .skip(1)
                .take(param.chars().count().saturating_sub(2))
                .collect();
            let parts = PyList::new(py, [inner])?;
            parse_naming_series(py, parts.as_any(), None, Some(doc.bind(py).clone()), None)
        },
    )?;
    py.module("re")?
        .call_method1("compile", (BRACED_PARAMS_PATTERN,))?
        .call_method1("sub", (replace, value))?
        .extract()
}

/// `set_name_from_naming_options(autoname, doc)` (naming.py:210-233).
#[pyfunction]
pub(crate) fn set_name_from_naming_options<'py>(
    py: Python<'py>,
    autoname: String,
    doc: Bound<'py, PyAny>,
) -> PyResult<()> {
    let lower = autoname.to_lowercase();
    if lower.starts_with("field:") {
        let fieldname: String = autoname.chars().skip(6).collect();
        let value = doc.call_method1("get", (fieldname.as_str(),))?;
        doc.setattr("name", cstr_strip(py, &value)?)?;
        if !doc.getattr("name")?.is_truthy()? {
            let label = doc
                .getattr("meta")?
                .call_method1("get_label", (fieldname,))?;
            let msg = tr_format(py, "{0} is required", &[label])?;
            return Err(throw(py, &msg, None));
        }
    } else if lower.starts_with("naming_series:") {
        set_name_by_naming_series(py, doc)?;
    } else if lower.starts_with("prompt") {
        if !doc.getattr("name")?.is_truthy()? {
            let msg = tr(py, &s(py, "Please set the document name"))?;
            return Err(throw(py, &msg, None));
        }
    } else if lower.starts_with("format:") {
        let name = format_autoname(py, &autoname, &doc)?;
        doc.setattr("name", name)?;
    } else if autoname.contains('#') {
        let name = make_autoname(py, autoname, None, Some(doc.clone()), false)?;
        doc.setattr("name", name)?;
    }
    Ok(())
}

/// `append_number_if_name_exists(doctype, value, fieldname="name", separator="-", filters=None)`
/// (naming.py:531-558).
#[pyfunction]
#[pyo3(signature = (doctype, value, fieldname="name", separator="-", filters=None))]
pub(crate) fn append_number_if_name_exists<'py>(
    py: Python<'py>,
    doctype: &str,
    value: &Bound<'py, PyAny>,
    fieldname: &str,
    separator: &str,
    filters: Option<Bound<'py, PyAny>>,
) -> R<'py> {
    let filters = match filters.filter(|f| f.is_truthy().unwrap_or(false)) {
        Some(f) => f,
        None => PyDict::new(py).into_any(),
    };
    let update = PyDict::new(py);
    update.set_item(fieldname, value)?;
    filters.call_method1("update", (update,))?;
    let exists = db(py)?.call_method1("exists", (doctype, &filters))?;
    if !exists.is_truthy()? {
        return Ok(value.clone());
    }
    let value_text = value.str()?.to_string();
    let escaped: String = py
        .module("re")?
        .call_method1("escape", (value,))?
        .extract()?;
    let regex = format!("^{escaped}{separator}\\d+$");
    let regex_char: String = db(py)?.getattr("REGEX_CHARACTER")?.extract()?;
    let sql = format!(
        "SELECT `{fieldname}` FROM `tab{doctype}`\n\t\t\tWHERE `{fieldname}` {regex_char} %s\n\t\t\tORDER BY length({fieldname}) DESC,\n\t\t\t`{fieldname}` DESC LIMIT 1"
    );
    let last = db(py)?.call_method1("sql", (sql, regex))?;
    let mut count = if last.is_truthy()? {
        let text = last.get_item(0)?.get_item(0)?;
        let tail = text.call_method1("rsplit", (separator, 1))?.get_item(1)?;
        cint(py, &tail)? + 1
    } else {
        1
    };
    loop {
        let probe = PyDict::new(py);
        probe.set_item(fieldname, format!("{value_text}{separator}{count}"))?;
        if !db(py)?
            .call_method1("exists", (doctype, probe))?
            .is_truthy()?
        {
            break;
        }
        count += 1;
    }
    Ok(s(py, &format!("{value_text}{separator}{count}")))
}

pub(crate) fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_class::<NamingSeries>()?;
    // Setting `__name__` on a heap type also sets its `tp_name` (CPython's type_set_name); the
    // `__module__` stays "frappe.model.naming".
    module
        .getattr("NamingSeries")?
        .setattr("__name__", "NamingSeries")?;
    for f in [
        wrap_pyfunction!(getseries, module)?,
        wrap_pyfunction!(has_custom_parser, module)?,
        wrap_pyfunction!(determine_consecutive_week_number, module)?,
        wrap_pyfunction!(parse_naming_series, module)?,
        wrap_pyfunction!(generate_random_string, module)?,
        wrap_pyfunction!(make_autoname, module)?,
        wrap_pyfunction!(revert_series_if_last, module)?,
        wrap_pyfunction!(get_default_naming_series, module)?,
        wrap_pyfunction!(set_name_by_naming_series, module)?,
        wrap_pyfunction!(set_name_from_naming_options, module)?,
        wrap_pyfunction!(append_number_if_name_exists, module)?,
    ] {
        let name: String = f.getattr("__name__")?.extract()?;
        module.add(format!("naming_{name}"), f)?;
    }
    Ok(())
}
