//! `frappe._core.utils`: the helpers of `frappe.utils` (BOT-03 batch 1a) behind the thin Python
//! adapters in `python/frappe/utils/`.
//!
//! The logic is Frappe's, rebuilt here and in `frappe_core::utils`. Python's own types and
//! operators (`float()`, `int()`, `str.format`, date arithmetic, `strftime`), its standard library
//! (`email.utils`, `csv`, `json`, `urllib`, `re` for a caller's pattern) and the third-party
//! libraries stock calls (dateutil, babel, num2words, markdown2, nh3, orjson, requests, werkzeug)
//! are called at the points where stock calls them, so their results and errors are stock's.
//! Whatever is not built raises NotImplementedError naming the stock line.

use crate::imports::Modules;
use crate::site::Ctx;
use frappe_core::utils::num::{Num, PyErrSpec};
use frappe_core::utils::{allow, num, text};
use pyo3::exceptions::{
    PyKeyError, PyMemoryError, PyNotImplementedError, PyOverflowError, PyTypeError, PyValueError,
};
use pyo3::prelude::*;
use pyo3::types::{PyBool, PyDict, PyFloat, PyInt, PyList, PyModule, PySet, PyString, PyTuple};
use pyo3::IntoPyObjectExt;
use pyo3::PyTypeInfo;

pub(crate) type R<'py> = PyResult<Bound<'py, PyAny>>;

// ---- plumbing --------------------------------------------------------------------------------

pub(crate) fn attr<'py>(py: Python<'py>, module: &str, name: &str) -> R<'py> {
    py.module(module)?.getattr(name)
}

pub(crate) fn frappe(py: Python<'_>) -> PyResult<Bound<'_, PyModule>> {
    py.module("frappe")
}

pub(crate) fn local(py: Python<'_>) -> R<'_> {
    frappe(py)?.getattr("local")
}

/// `getattr(frappe.local, name, None)`.
pub(crate) fn local_opt<'py>(py: Python<'py>, name: &str) -> PyResult<Option<Bound<'py, PyAny>>> {
    Ok(local(py)?.getattr_opt(name)?.filter(|v| !v.is_none()))
}

pub(crate) fn builtin<'py>(py: Python<'py>, name: &str) -> R<'py> {
    attr(py, "builtins", name)
}

pub(crate) fn not_built(what: &str, line: &str) -> PyErr {
    PyNotImplementedError::new_err(format!("{what} ({line}) is not built in RFrappe yet"))
}

/// `a, b = value`, with Python's own errors. Only an exact list, tuple or dict says how many values it
/// has when there are too many (Python 3.14).
pub(crate) fn unpack2<'py>(
    value: &Bound<'py, PyAny>,
) -> PyResult<(Bound<'py, PyAny>, Bound<'py, PyAny>)> {
    let class = value.get_type();
    let mut items = value.try_iter().map_err(|e| {
        let iterable = ["__iter__", "__getitem__"].map(|name| class.hasattr(name).unwrap_or(false));
        match class.name() {
            Ok(name) if iterable == [false, false] => {
                PyTypeError::new_err(format!("cannot unpack non-iterable {name} object"))
            }
            _ => e,
        }
    })?;
    let few =
        |n| PyValueError::new_err(format!("not enough values to unpack (expected 2, got {n})"));
    let first = items.next().ok_or_else(|| few(0))??;
    let second = items.next().ok_or_else(|| few(1))??;
    if items.next().transpose()?.is_some() {
        let got = if value.is_exact_instance_of::<PyList>()
            || value.is_exact_instance_of::<PyTuple>()
            || value.is_exact_instance_of::<PyDict>()
        {
            format!(", got {}", value.len()?)
        } else {
            String::new()
        };
        return Err(PyValueError::new_err(format!(
            "too many values to unpack (expected 2{got})"
        )));
    }
    Ok((first, second))
}

/// A kernel's Python exception, raised as the builtin class it names.
pub(crate) fn raise(py: Python<'_>, spec: PyErrSpec) -> PyErr {
    let made = builtin(py, spec.class).and_then(|c| match spec.message.as_str() {
        "" => c.call0(),
        message => c.call1((message,)),
    });
    match made {
        Ok(v) => PyErr::from_value(v),
        Err(e) => e,
    }
}

pub(crate) fn kw<'py>(
    py: Python<'py>,
    pairs: &[(&str, Bound<'py, PyAny>)],
) -> PyResult<Bound<'py, PyDict>> {
    let d = PyDict::new(py);
    for (k, v) in pairs {
        d.set_item(*k, v)?;
    }
    Ok(d)
}

pub(crate) fn s<'py>(py: Python<'py>, text: &str) -> Bound<'py, PyAny> {
    PyString::new(py, text).into_any()
}

/// `frappe._(msg)`.
pub(crate) fn tr<'py>(py: Python<'py>, msg: &Bound<'py, PyAny>) -> R<'py> {
    frappe(py)?.getattr("_")?.call1((msg,))
}

pub(crate) fn tr_s(py: Python<'_>, msg: &str) -> PyResult<String> {
    tr(py, &s(py, msg))?.extract()
}

fn tr_ctx<'py>(py: Python<'py>, msg: &Bound<'py, PyAny>, context: &str) -> R<'py> {
    frappe(py)?
        .getattr("_")?
        .call((msg,), Some(&kw(py, &[("context", s(py, context))])?))
}

/// `frappe.throw(msg, exc, title=title)`; always an error.
pub(crate) fn throw(py: Python<'_>, msg: &str, exc: Option<&str>, title: Option<&str>) -> PyErr {
    let call = || -> PyResult<()> {
        let f = frappe(py)?;
        let kwargs = PyDict::new(py);
        if let Some(exc) = exc {
            kwargs.set_item("exc", f.getattr(exc)?)?;
        }
        if let Some(title) = title {
            kwargs.set_item("title", title)?;
        }
        f.getattr("throw")?.call((msg,), Some(&kwargs))?;
        Ok(())
    };
    match call() {
        Ok(()) => pyo3::exceptions::PyRuntimeError::new_err("frappe.throw returned"),
        Err(e) => e,
    }
}

/// `frappe.bold(text)` on `str(text)`.
fn bold(text: &str) -> String {
    frappe_core::value::bold(text)
}

pub(crate) fn pystr(o: &Bound<'_, PyAny>) -> PyResult<String> {
    Ok(o.str()?.to_string())
}

/// `cstr` (frappe:frappe/utils/data.py:1213-1215 via `as_unicode`, :2956-2965).
pub(crate) fn cstr_obj<'py>(py: Python<'py>, o: &Bound<'py, PyAny>) -> R<'py> {
    if o.is_instance_of::<PyString>() {
        Ok(o.clone())
    } else if o.is_none() {
        Ok(s(py, ""))
    } else if o.is_instance_of::<pyo3::types::PyBytes>() {
        builtin(py, "str")?.call1((o, "utf-8"))
    } else {
        Ok(o.str()?.into_any())
    }
}

fn cstr(py: Python<'_>, o: &Bound<'_, PyAny>) -> PyResult<String> {
    cstr_obj(py, o)?.extract()
}

/// A Python int or float as a kernel number; `None` for any other type.
pub(crate) fn to_num(o: &Bound<'_, PyAny>) -> PyResult<Option<Num>> {
    if o.is_instance_of::<PyBool>() || o.is_instance_of::<PyInt>() {
        return match o.extract::<i128>() {
            Ok(i) => Ok(Some(Num::Int(i))),
            Err(_) => Err(PyNotImplementedError::new_err(num::TOO_BIG)),
        };
    }
    if o.is_instance_of::<PyFloat>() {
        return Ok(Some(Num::Float(o.extract()?)));
    }
    Ok(None)
}

pub(crate) fn num_obj(py: Python<'_>, n: Num) -> R<'_> {
    match n {
        Num::Int(i) => i.into_bound_py_any(py),
        Num::Float(f) => f.into_bound_py_any(py),
    }
}

fn float_of<'py>(py: Python<'py>, o: &Bound<'py, PyAny>) -> PyResult<f64> {
    builtin(py, "float")?.call1((o,))?.extract()
}

fn int_of<'py>(py: Python<'py>, o: &Bound<'py, PyAny>) -> R<'py> {
    builtin(py, "int")?.call1((o,))
}

fn i64_of(o: &Bound<'_, PyAny>, what: &str) -> PyResult<i64> {
    o.extract::<i64>().map_err(|_| {
        not_built(
            &format!("{what} that is not an int of 64 bits"),
            "frappe:frappe/utils/data.py",
        )
    })
}

// ---- site values -------------------------------------------------------------------------------

/// `get_defaults_for(parent)` (frappe:frappe/defaults.py:241-273): one implementation, built
/// with `frappe.qb` as stock builds it (`crate::db::defaults_for`).
pub(crate) fn defaults_for<'py>(py: Python<'py>, parent: &str) -> R<'py> {
    crate::db::defaults_for(py, parent)
}

/// `frappe.db.get_default(key)` (frappe:frappe/database/database.py:1161-1186).
pub(crate) fn db_default<'py>(py: Python<'py>, key: &str) -> R<'py> {
    default_in(py, &defaults_for(py, "__default")?, key)
}

fn default_in<'py>(py: Python<'py>, defaults: &Bound<'py, PyAny>, key: &str) -> R<'py> {
    let d = if defaults.contains(key)? {
        defaults.get_item(key)?
    } else {
        let scrubbed = frappe(py)?.getattr("scrub")?.call1((key,))?;
        defaults.call_method1("get", (scrubbed,))?
    };
    first_if_list(&d)
}

/// `(isinstance(d, list) and d[0]) or d`.
fn first_if_list<'py>(d: &Bound<'py, PyAny>) -> R<'py> {
    if d.is_instance_of::<PyList>() || d.is_instance_of::<PyTuple>() {
        if let Ok(first) = d.get_item(0) {
            if first.is_truthy()? {
                return Ok(first);
            }
        }
    }
    Ok(d.clone())
}

pub(crate) fn session_user(py: Python<'_>) -> PyResult<Option<String>> {
    let session = local_opt(py, "session")?;
    match session {
        Some(sess) if sess.is_truthy()? => Ok(sess.getattr("user")?.extract().ok()),
        _ => Ok(None),
    }
}

/// `frappe.defaults.get_defaults(user)` (frappe:frappe/defaults.py:109-122).
pub(crate) fn get_defaults<'py>(py: Python<'py>, user: Option<String>) -> R<'py> {
    let global = defaults_for(py, "__default")?;
    let user = match user.filter(|u| !u.is_empty()) {
        Some(u) => Some(u),
        None => Some(session_user(py)?.unwrap_or_else(|| "Guest".into())),
    };
    let Some(user) = user.filter(|u| !u.is_empty()) else {
        return Ok(global);
    };
    let defaults = global.call_method0("copy")?;
    defaults.call_method1("update", (defaults_for(py, &user)?,))?;
    defaults.call_method(
        "update",
        (),
        Some(&kw(py, &[("user", s(py, &user)), ("owner", s(py, &user))])?),
    )?;
    Ok(defaults)
}

/// `get_user_permissions(user)` (frappe:frappe/core/doctype/user_permission/user_permission.py:
/// 95-152), built in `permissions`.
fn user_permissions<'py>(py: Python<'py>, user: &str) -> R<'py> {
    crate::permissions::get_user_permissions(py, Some(user))
}

/// `not_in_user_permission(key, value)` (frappe:frappe/defaults.py:86-97) for the session user.
fn not_in_user_permission(py: Python<'_>, key: &str, value: &Bound<'_, PyAny>) -> PyResult<bool> {
    let user = session_user(py)?.unwrap_or_default();
    let unscrubbed = frappe(py)?.getattr("unscrub")?.call1((key,))?;
    let perms = user_permissions(py, &user)?.call_method1("get", (unscrubbed,))?;
    if !perms.is_truthy()? {
        return Ok(false);
    }
    for perm in perms.try_iter()? {
        if perm?.call_method1("get", ("doc",))?.eq(value)? {
            return Ok(false);
        }
    }
    Ok(true)
}

/// `frappe.defaults.get_global_default(key)` (frappe:frappe/defaults.py:140-147).
pub(crate) fn global_default<'py>(py: Python<'py>, key: &str) -> R<'py> {
    let d = get_defaults(py, None)?.call_method1("get", (key,))?;
    let value = first_if_list(&d)?;
    if not_in_user_permission(py, key, &value)? {
        return Ok(py.None().into_bound(py));
    }
    Ok(value)
}

/// A document's row as stock's document cache serves it to `get_cached_value` and
/// `client_cache.get_doc` (frappe:frappe/__init__.py `get_cached_value`, frappe:frappe/locale.py:
/// 49). Stock keeps the pickled Document in Redis and its client cache; RFrappe never shares
/// those (decision 0005) and keeps the row on `frappe.local` for the rest of the request,
/// dropped by `clear_document_cache(doctype, name)` and `clear_cache()` as stock drops its copy.
/// None when there is no such document (not kept, as stock keeps nothing then).
pub(crate) fn cached_row<'py>(
    py: Python<'py>,
    doctype: &str,
    name: &Bound<'py, PyAny>,
) -> PyResult<Option<Bound<'py, PyAny>>> {
    let local = local(py)?;
    let store = match local.getattr_opt(DOC_ROWS)? {
        Some(d) if d.is_instance_of::<PyDict>() => d,
        _ => {
            let d = PyDict::new(py).into_any();
            local.setattr(DOC_ROWS, &d)?;
            d
        }
    };
    let key = PyTuple::new(py, [s(py, doctype), name.clone()])?;
    if let Some(row) = store.cast::<PyDict>()?.get_item(&key)? {
        return Ok(Some(row));
    }
    let ctx = Ctx::new(py)?;
    // Stock's text on a miss: Document.load_from_db's fast path
    // (frappe:frappe/model/document.py:514-517). Stock then loads the child tables; RFrappe keeps
    // only the parent row (batch-3-deviations.txt).
    let table = format!("tab{doctype}").replace('`', "``");
    let rows = ctx.sql_dicts(
        &format!("SELECT * FROM `{table}` WHERE `name` = %s "),
        vec![name.clone()],
    )?;
    let Some(row) = rows.into_iter().next() else {
        return Ok(None);
    };
    store.set_item(&key, &row)?;
    Ok(Some(row.into_any()))
}

/// The `frappe.local` attribute holding the request's document rows (see `cached_row`).
pub(crate) const DOC_ROWS: &str = "rfrappe_doc_rows";

/// `client_cache.get_doc("Language", lang)` (frappe:frappe/locale.py:49); a missing record raises
/// stock's `DoesNotExistError` ("{0} {1} not found", `Document.load_from_db`).
fn language_row<'py>(py: Python<'py>, lang: &Bound<'py, PyAny>) -> R<'py> {
    if let Some(row) = cached_row(py, "Language", lang)? {
        return Ok(row);
    }
    let msg = tr_s(py, "{0} {1} not found")?;
    let msg: String = s(py, &msg)
        .call_method1("format", (tr(py, &s(py, "Language"))?, lang))?
        .extract()?;
    Err(throw(py, &msg, Some("DoesNotExistError"), None))
}

/// `frappe.locale.get_locale_value(key)` (frappe:frappe/locale.py:42-51): the Language record of
/// `frappe.local.lang`, then the global default.
pub(crate) fn locale_value<'py>(py: Python<'py>, key: &str) -> R<'py> {
    locale_value_for(py, key, None)
}

/// `get_locale_value(key, language)`.
pub(crate) fn locale_value_for<'py>(
    py: Python<'py>,
    key: &str,
    language: Option<Bound<'py, PyAny>>,
) -> R<'py> {
    let lang = match language {
        Some(lang) => lang,
        None => local(py)?.getattr("lang")?,
    };
    if !lang.is_truthy()? {
        return Err(pyo3::exceptions::PyUnboundLocalError::new_err(
            "cannot access local variable 'value' where it is not associated with a value",
        ));
    }
    let value = language_row(py, &lang)?.call_method1("get", (key,))?;
    if value.is_truthy()? {
        return Ok(value);
    }
    db_default(py, key)
}

/// Several `get_locale_value(key) or default` with one read of the site's defaults, and none when the
/// Language record has them all.
pub(crate) fn locale_values<'py, const N: usize>(
    py: Python<'py>,
    keys: [(&str, &str); N],
) -> PyResult<[Bound<'py, PyAny>; N]> {
    let lang = local(py)?.getattr("lang")?;
    if !lang.is_truthy()? {
        // `value` is unbound in stock too (frappe:frappe/locale.py:48-52)
        locale_value(py, keys[0].0)?;
    }
    let row = language_row(py, &lang)?;
    let mut defaults = None;
    let mut out = keys.map(|(_, default)| s(py, default));
    for ((key, _), slot) in keys.iter().zip(&mut out) {
        let mut value = row.call_method1("get", (key,))?;
        if !value.is_truthy()? {
            if defaults.is_none() {
                defaults = Some(defaults_for(py, "__default")?);
            }
            if let Some(defaults) = &defaults {
                value = default_in(py, defaults, key)?;
            }
        }
        if value.is_truthy()? {
            *slot = value;
        }
    }
    Ok(out)
}

fn locale_str(py: Python<'_>, key: &str, default: &str) -> PyResult<String> {
    let v = locale_value(py, key)?;
    if v.is_truthy()? {
        v.extract()
    } else {
        Ok(default.into())
    }
}

/// `frappe.locale.get_number_format()` (frappe:frappe/locale.py:5-12).
pub(crate) fn number_format(py: Python<'_>) -> PyResult<num::NumberFormat> {
    let f = locale_str(py, "number_format", "#,###.##")?;
    num::NumberFormat::from_string(&f).ok_or_else(|| PyKeyError::new_err(f))
}

/// `get_currency_precision` (frappe:frappe/utils/data.py:1410-1413).
pub(crate) fn currency_precision(py: Python<'_>) -> PyResult<Option<i64>> {
    let v = db_default(py, "currency_precision")?;
    if v.is_none() || v.extract::<String>().is_ok_and(|s| s.is_empty()) {
        return Ok(None);
    }
    Ok(Some(i64_of(
        &cint_impl(py, &v, 0i64.into_bound_py_any(py)?)?,
        "currency precision",
    )?))
}

/// `frappe.db.get_value("Currency", currency, field, cache=True)`.
pub(crate) fn currency_value<'py>(
    py: Python<'py>,
    currency: &Bound<'py, PyAny>,
    field: &str,
) -> R<'py> {
    frappe(py)?.getattr("db")?.getattr("get_value")?.call(
        ("Currency", currency, field),
        Some(&kw(
            py,
            &[("cache", PyBool::new(py, true).to_owned().into_any())],
        )?),
    )
}

pub(crate) fn system_setting<'py>(py: Python<'py>, key: &str) -> R<'py> {
    frappe(py)?.getattr("get_system_settings")?.call1((key,))
}

// ---- numbers -------------------------------------------------------------------------------------

/// `cint` (frappe:frappe/utils/data.py:1166-1190).
pub(crate) fn cint_impl<'py>(
    py: Python<'py>,
    s: &Bound<'py, PyAny>,
    default: Bound<'py, PyAny>,
) -> R<'py> {
    if s.is_none() {
        return Ok(default);
    }
    if let Ok(i) = int_of(py, s) {
        return Ok(i);
    }
    match builtin(py, "float")?
        .call1((s,))
        .and_then(|f| int_of(py, &f))
    {
        Ok(i) => Ok(i),
        Err(_) => Ok(default),
    }
}

#[pyfunction]
#[pyo3(signature = (s, default))]
fn cint<'py>(py: Python<'py>, s: Bound<'py, PyAny>, default: Bound<'py, PyAny>) -> R<'py> {
    cint_impl(py, &s, default)
}

/// `rounded` (frappe:frappe/utils/data.py:1242-1260).
pub(crate) fn rounded_impl<'py>(
    py: Python<'py>,
    n: &Bound<'py, PyAny>,
    precision: &Bound<'py, PyAny>,
    method: Option<&Bound<'py, PyAny>>,
) -> R<'py> {
    let precision = cint_impl(py, precision, 0i64.into_bound_py_any(py)?)?;
    let method = match method.filter(|m| m.is_truthy().unwrap_or(false)) {
        Some(m) => m.clone(),
        None => {
            let setting = system_setting(py, "rounding_method")?;
            if setting.is_truthy()? {
                setting
            } else {
                s(py, "Banker's Rounding (legacy)")
            }
        }
    };
    let name: Option<String> = method.extract().ok();
    let known = name
        .as_deref()
        .filter(|m| num::ROUNDING_METHODS.contains(m));
    let Some(name) = known else {
        let msg = tr_s(py, "Unknown Rounding Method: {}")?;
        let msg: String = s(py, &msg).call_method1("format", (&method,))?.extract()?;
        return Err(throw(py, &msg, Some("InvalidRoundingMethod"), None));
    };
    let precision_obj = precision;
    let precision = i64_of(&precision_obj, "a precision")?;
    let Some(value) = to_num(n)? else {
        // Other operands: stock's first operation on them, so its TypeError is Python's
        // (frappe:frappe/utils/data.py:1266, :1299-1305, :1320-1325).
        if name == "Banker's Rounding (legacy)" {
            let scaled = if precision != 0 {
                n.mul(builtin(py, "pow")?.call1((10, &precision_obj))?)?
            } else {
                n.clone()
            };
            builtin(py, "round")?.call1((scaled, 8))?;
        } else if !n.eq(0)? {
            if name == "Banker's Rounding" {
                // `sign = -1 if num < 0 else 1` (:1320)
                n.lt(0)?;
            }
            builtin(py, "abs")?.call1((n,))?;
        }
        return Err(not_built(
            &format!("rounded() of a {}", n.get_type().name()?),
            "frappe:frappe/utils/data.py:1242",
        ));
    };
    if let (Num::Float(f), 0, "Banker's Rounding (legacy)") = (value, precision, name) {
        // The one result that is an int, past the kernel's 128 bits: `round(num)` of a float
        // without a fraction (data.py:1266-1277).
        if f.is_finite() && f.abs() >= 1e38 {
            return int_of(py, n);
        }
    }
    match num::rounded(value, precision, name).expect("known method") {
        Ok(v) => num_obj(py, v),
        Err(e) => Err(raise(py, e)),
    }
}

#[pyfunction]
#[pyo3(signature = (num, precision = None, rounding_method = None))]
fn rounded<'py>(
    py: Python<'py>,
    num: Bound<'py, PyAny>,
    precision: Option<Bound<'py, PyAny>>,
    rounding_method: Option<Bound<'py, PyAny>>,
) -> R<'py> {
    let precision = match precision {
        Some(p) => p,
        None => 0i64.into_bound_py_any(py)?,
    };
    rounded_impl(py, &num, &precision, rounding_method.as_ref())
}

/// `flt` (frappe:frappe/utils/data.py:1123-1163).
pub(crate) fn flt_impl<'py>(
    py: Python<'py>,
    s: &Bound<'py, PyAny>,
    precision: Option<&Bound<'py, PyAny>>,
    method: Option<&Bound<'py, PyAny>>,
) -> R<'py> {
    if s.is_none() {
        return 0.0f64.into_bound_py_any(py);
    }
    let value = if s.is_instance_of::<PyString>() {
        s.call_method1("replace", (",", ""))?
    } else {
        s.clone()
    };
    let Ok(f) = float_of(py, &value) else {
        return 0.0f64.into_bound_py_any(py);
    };
    let f = f.into_bound_py_any(py)?;
    match precision.filter(|p| !p.is_none()) {
        None => Ok(f),
        Some(p) => match rounded_impl(py, &f, p, method) {
            Ok(v) => Ok(v),
            Err(e) if e.is_instance(py, &frappe(py)?.getattr("InvalidRoundingMethod")?) => Err(e),
            Err(e) if e.is_instance_of::<PyNotImplementedError>(py) => Err(e),
            Err(_) => 0.0f64.into_bound_py_any(py),
        },
    }
}

#[pyfunction]
#[pyo3(signature = (s, precision = None, rounding_method = None))]
fn flt<'py>(
    py: Python<'py>,
    s: Bound<'py, PyAny>,
    precision: Option<Bound<'py, PyAny>>,
    rounding_method: Option<Bound<'py, PyAny>>,
) -> R<'py> {
    flt_impl(py, &s, precision.as_ref(), rounding_method.as_ref())
}

/// `floor` and `ceil` (frappe:frappe/utils/data.py:1195-1210).
fn floor_or_ceil<'py>(py: Python<'py>, s: &Bound<'py, PyAny>, which: &str) -> R<'py> {
    let f = flt_impl(py, s, None, None)?;
    match attr(py, "math", which)?.call1((f,)) {
        Ok(v) => cint_impl(py, &v, 0i64.into_bound_py_any(py)?),
        Err(_) => 0i64.into_bound_py_any(py),
    }
}

#[pyfunction]
fn floor<'py>(py: Python<'py>, s: Bound<'py, PyAny>) -> R<'py> {
    floor_or_ceil(py, &s, "floor")
}

#[pyfunction]
fn ceil<'py>(py: Python<'py>, s: Bound<'py, PyAny>) -> R<'py> {
    floor_or_ceil(py, &s, "ceil")
}

/// `sbool` (frappe:frappe/utils/data.py:1218-1239).
pub(crate) fn sbool_impl<'py>(py: Python<'py>, x: &Bound<'py, PyAny>) -> R<'py> {
    let Ok(val) = x.call_method0("lower") else {
        return Ok(x.clone());
    };
    let is = |t: &str| val.eq(t).unwrap_or(false);
    if is("true") || is("1") {
        return PyBool::new(py, true).to_owned().into_bound_py_any(py);
    }
    if is("false") || is("0") {
        return PyBool::new(py, false).to_owned().into_bound_py_any(py);
    }
    Ok(x.clone())
}

#[pyfunction]
fn sbool<'py>(py: Python<'py>, x: Bound<'py, PyAny>) -> R<'py> {
    sbool_impl(py, &x)
}

/// `safe_div` (frappe:frappe/utils/data.py:1353-1364).
#[pyfunction]
#[pyo3(signature = (numerator, denominator, precision))]
fn safe_div<'py>(
    py: Python<'py>,
    numerator: Bound<'py, PyAny>,
    denominator: Bound<'py, PyAny>,
    precision: Bound<'py, PyAny>,
) -> R<'py> {
    let precision = cint_impl(py, &precision, 0i64.into_bound_py_any(py)?)?;
    let res = if denominator.eq(0)? {
        0.0f64.into_bound_py_any(py)?
    } else {
        builtin(py, "float")?
            .call1((&numerator,))?
            .div(&denominator)?
    };
    flt_impl(py, &res, Some(&precision), None)
}

/// `remainder` (frappe:frappe/utils/data.py:1340-1350).
fn remainder<'py>(
    py: Python<'py>,
    n: &Bound<'py, PyAny>,
    d: &Bound<'py, PyAny>,
    precision: &Bound<'py, PyAny>,
) -> R<'py> {
    let precision = cint_impl(py, precision, 0i64.into_bound_py_any(py)?)?;
    let multiplier = 10i64.into_bound_py_any(py)?.pow(&precision, py.None())?;
    let r = if precision.is_truthy()? {
        n.mul(&multiplier)?
            .rem(d.mul(&multiplier)?)?
            .div(&multiplier)?
    } else {
        n.rem(d)?
    };
    flt_impl(py, &r, Some(&precision), None)
}

/// `round_based_on_smallest_currency_fraction` (frappe:frappe/utils/data.py:1367-1381).
#[pyfunction]
#[pyo3(signature = (value, currency, precision))]
fn round_based_on_smallest_currency_fraction<'py>(
    py: Python<'py>,
    value: Bound<'py, PyAny>,
    currency: Bound<'py, PyAny>,
    precision: Bound<'py, PyAny>,
) -> R<'py> {
    let fraction = currency_value(py, &currency, "smallest_currency_fraction_value")?;
    let sfv = flt_impl(py, &fraction, None, None)?;
    let mut value = value;
    if sfv.is_truthy()? {
        let rem = remainder(py, &value, &sfv, &precision)?;
        if rem.gt(sfv.div(2)?)? {
            value = value.add(sfv.sub(&rem)?)?;
        } else {
            value = value.sub(&rem)?;
        }
    } else {
        value = rounded_impl(py, &value, &0i64.into_bound_py_any(py)?, None)?;
    }
    flt_impl(py, &value, Some(&precision), None)
}

/// A number format's (decimal separator, thousands separator, precision).
type FormatInfo = (String, String, i64);

/// `NUMBER_FORMAT_MAP` as a list of (format, (decimal, thousands, precision)).
#[pyfunction]
fn number_format_map(py: Python<'_>) -> PyResult<Vec<(String, FormatInfo)>> {
    let _ = py;
    Ok(num::NUMBER_FORMAT_MAP
        .iter()
        .map(|(f, d, t, p)| (f.to_string(), (d.to_string(), t.to_string(), *p)))
        .collect())
}

/// `fmt_money` (frappe:frappe/utils/data.py:1416-1500).
#[pyfunction]
#[pyo3(signature = (amount, precision = None, currency = None, format = None))]
fn fmt_money<'py>(
    py: Python<'py>,
    amount: Bound<'py, PyAny>,
    precision: Option<Bound<'py, PyAny>>,
    currency: Option<Bound<'py, PyAny>>,
    format: Option<Bound<'py, PyAny>>,
) -> PyResult<String> {
    let nf = match format.as_ref().filter(|f| f.is_truthy().unwrap_or(false)) {
        Some(f) => {
            let key: Option<String> = f.extract().ok();
            key.as_deref()
                .and_then(num::NumberFormat::from_string)
                .ok_or_else(|| PyKeyError::new_err(f.clone().unbind()))?
        }
        None => number_format(py)?,
    };
    let precision = match precision.filter(|p| !p.is_none()) {
        Some(p) => i64_of(&p, "fmt_money precision")?,
        None => match currency_precision(py)? {
            Some(p) => p,
            None => nf.precision,
        },
    };
    let mut amount = amount;
    if amount.is_instance_of::<PyString>() {
        amount = flt_impl(py, &amount, Some(&precision.into_bound_py_any(py)?), None)?;
    }
    if amount.is_none() {
        amount = 0i64.into_bound_py_any(py)?;
    }
    // Other operand types (Decimal): stock's `str(round(amount % 1, precision))` in Python, then
    // `flt(amount)` as every later step takes it (frappe:frappe/utils/data.py:1442-1456).
    let (value, decimals_after) = match to_num(&amount)? {
        Some(v) => (v, None),
        None => {
            let after = if nf.decimal_separator.is_empty() {
                None
            } else {
                let r = builtin(py, "round")?.call1((amount.rem(1)?, precision))?;
                Some(pystr(&r)?)
            };
            let f = flt_impl(py, &amount, None, None)?;
            match to_num(&f)? {
                Some(v) => (v, after),
                None => {
                    return Err(not_built(
                        "fmt_money of this type",
                        "frappe:frappe/utils/data.py:1442",
                    ))
                }
            }
        }
    };
    let currency = currency.filter(|c| !c.is_none());
    let has_currency = match &currency {
        Some(c) => c.is_truthy()?,
        None => false,
    };
    let mut fraction_units = || -> Result<String, PyErrSpec> {
        let lookup = || -> PyResult<String> {
            let c = currency.as_ref().expect("has currency");
            let v = currency_value(py, c, "fraction_units")?;
            let v = if v.is_truthy()? {
                v
            } else {
                100i64.into_bound_py_any(py)?
            };
            cstr(py, &v)
        };
        lookup().map_err(|e| PyErrSpec {
            class: "RuntimeError",
            message: e.to_string(),
        })
    };
    let mut out = num::fmt_money_digits(
        value,
        precision,
        &nf,
        has_currency,
        decimals_after,
        &mut fraction_units,
    )
    .map_err(|e| match e.class {
        "NotImplementedError" => PyNotImplementedError::new_err(e.message),
        _ => raise(py, e),
    })?;
    if let Some(c) = currency.filter(|_| has_currency) {
        let hide = global_default(py, "hide_currency_symbol")?;
        let hidden = hide
            .extract::<String>()
            .is_ok_and(|h| h == "1" || h == "Yes");
        if !hidden {
            let symbol = currency_value(py, &c, "symbol")?;
            let symbol = if symbol.is_truthy()? {
                symbol
            } else {
                c.clone()
            };
            let on_right = currency_value(py, &c, "symbol_on_right")?;
            let sym = pystr(&tr(py, &symbol)?)?;
            out = if on_right.is_truthy()? {
                format!("{out} {sym}")
            } else {
                format!("{sym} {out}")
            };
        }
    }
    Ok(out)
}

/// `in_words` (frappe:frappe/utils/data.py:1607-1621).
pub(crate) fn in_words_impl<'py>(
    py: Python<'py>,
    integer: &Bound<'py, PyAny>,
    in_million: bool,
) -> PyResult<String> {
    let locale = if !in_million {
        s(py, "en_IN")
    } else {
        local(py)?.getattr("lang")?
    };
    let integer = int_of(py, integer)?;
    let num2words = attr(py, "num2words", "num2words")?;
    let call = |lang: &Bound<'py, PyAny>| {
        num2words.call((&integer,), Some(&kw(py, &[("lang", lang.clone())])?))
    };
    let ret = match call(&locale) {
        Ok(r) => r,
        Err(e)
            if e.is_instance_of::<PyNotImplementedError>(py)
                || e.is_instance_of::<pyo3::exceptions::PyOverflowError>(py) =>
        {
            call(&s(py, "en"))?
        }
        Err(e) => return Err(e),
    };
    let mut ret: String = ret.extract()?;
    let loc: Option<String> = locale.extract().ok();
    if loc
        .as_deref()
        .is_some_and(|l| !l.is_empty() && l.starts_with("es"))
    {
        ret = text::spanish_apocope(&ret);
    }
    Ok(ret.replace('-', " "))
}

#[pyfunction]
#[pyo3(signature = (integer, in_million))]
fn in_words<'py>(
    py: Python<'py>,
    integer: Bound<'py, PyAny>,
    in_million: Bound<'py, PyAny>,
) -> PyResult<String> {
    in_words_impl(py, &integer, in_million.is_truthy()?)
}

/// `money_in_words` (frappe:frappe/utils/data.py:1526-1603).
#[pyfunction]
#[pyo3(signature = (number, main_currency = None, fraction_currency = None))]
fn money_in_words<'py>(
    py: Python<'py>,
    number: Bound<'py, PyAny>,
    main_currency: Option<Bound<'py, PyAny>>,
    fraction_currency: Option<Bound<'py, PyAny>>,
) -> R<'py> {
    let number = match builtin(py, "float")?.call1((&number,)) {
        Ok(n) => n,
        Err(e) if e.is_instance_of::<pyo3::exceptions::PyValueError>(py) => return Ok(s(py, "")),
        Err(e) => return Err(e),
    };
    let number: f64 = flt_impl(py, &number, None, None)?.extract()?;
    if number < 0.0 {
        return Ok(s(py, ""));
    }
    let d = get_defaults(py, None)?;
    let main_currency = match main_currency.filter(|c| c.is_truthy().unwrap_or(false)) {
        Some(c) => c,
        None => d.call_method1("get", ("currency", "INR"))?,
    };
    let fraction_currency = match fraction_currency.filter(|c| c.is_truthy().unwrap_or(false)) {
        Some(c) => c,
        None => currency_value(py, &main_currency, "fraction")?,
    };
    let nf = number_format(py)?;
    let fraction_units = currency_value(py, &main_currency, "fraction_units")?;
    let (fraction_units, fraction_length): (i128, usize) = if fraction_units.is_truthy()? {
        let fu: f64 = float_of(py, &fraction_units)?;
        let len: f64 = attr(py, "math", "ceil")?
            .call1((attr(py, "math", "log10")?.call1((&fraction_units,))?,))?
            .extract()?;
        (fu as i128, len as usize)
    } else {
        (0, 0)
    };
    let n = num::percent_f(number, fraction_length).map_err(|e| raise(py, e))?;
    let (main, mut fraction) = match n.split_once('.') {
        Some((a, b)) => (a.to_string(), b.to_string()),
        None => (n.clone(), "00".to_string()),
    };
    if fraction.len() < fraction_length {
        fraction.push_str(&"0".repeat(fraction_length - fraction.len()));
    }
    let in_million = nf.string != "#,##,###.##";
    let title = |t: String| -> PyResult<Bound<'py, PyAny>> { s(py, &t).call_method0("title") };
    let fraction_in_words = || -> R<'py> {
        // in_words(Decimal(f"0.{fraction}") * fraction_units): int() of the product truncates.
        let digits: i128 = fraction.parse().unwrap_or(0);
        let scale = 10i128.pow(fraction.len() as u32);
        let value = (digits * fraction_units) / scale;
        title(in_words_impl(
            py,
            &value.into_bound_py_any(py)?,
            in_million,
        )?)
    };
    let currency_ctx = |c: &Bound<'py, PyAny>| tr_ctx(py, c, "Currency");
    let sp = s(py, " ");
    let out = if main == "0" && ["0", "00", "000"].contains(&fraction.as_str()) {
        currency_ctx(&main_currency)?
            .add(&sp)?
            .add(tr(py, &s(py, "Zero"))?)?
    } else if main == "0" {
        s(
            py,
            &format!(
                "{} {}",
                pystr(&fraction_in_words()?)?,
                pystr(&currency_ctx(&fraction_currency)?)?
            ),
        )
    } else {
        let main_words = title(in_words_impl(py, &s(py, &main), in_million)?)?;
        let mut out = if main_currency.eq("DZD")? {
            main_words
                .add(&sp)?
                .add(tr_ctx(py, &s(py, "Dinars"), "Currency")?)?
        } else {
            currency_ctx(&main_currency)?.add(&sp)?.add(&main_words)?
        };
        if cint_impl(py, &s(py, &fraction), 0i64.into_bound_py_any(py)?)?.is_truthy()? {
            out = out
                .add(&sp)?
                .add(tr(py, &s(py, "and"))?)?
                .add(&sp)?
                .add(fraction_in_words()?)?
                .add(&sp)?
                .add(currency_ctx(&fraction_currency)?)?;
        }
        out
    };
    let pattern = if main_currency.eq("DZD")? {
        tr_ctx(py, &s(py, "{0}."), "Money in words")?
    } else {
        tr_ctx(py, &s(py, "{0} only."), "Money in words")?
    };
    pattern.call_method1("format", (out,))
}

/// `format_duration` (frappe:frappe/utils/data.py:801-833).
#[pyfunction]
#[pyo3(signature = (seconds, hide_days = None))]
fn format_duration<'py>(
    py: Python<'py>,
    seconds: Bound<'py, PyAny>,
    hide_days: Option<Bound<'py, PyAny>>,
) -> PyResult<String> {
    let secs = cint_impl(py, &seconds, 0i64.into_bound_py_any(py)?)?;
    let secs: i128 = secs
        .extract()
        .map_err(|_| PyNotImplementedError::new_err(num::TOO_BIG))?;
    Ok(num::format_duration(secs, truthy_or(&hide_days, false)?))
}

// ---- text ----------------------------------------------------------------------------------------

/// `escape_html` (frappe:frappe/utils/data.py:1843-1859): anything but a str is returned as is.
#[pyfunction]
fn escape_html<'py>(py: Python<'py>, text: Bound<'py, PyAny>) -> R<'py> {
    match text.cast::<PyString>() {
        Ok(t) => Ok(s(py, &text::escape_html(t.to_str()?))),
        Err(_) => Ok(text),
    }
}

fn str_arg(o: &Bound<'_, PyAny>, func: &str) -> PyResult<String> {
    o.extract::<String>().map_err(|_| {
        if o.is_instance_of::<PyString>() {
            not_built(
                &format!("{func} of text with lone surrogates"),
                "frappe:frappe/utils",
            )
        } else {
            PyTypeError::new_err(format!(
                "expected string or bytes-like object, got '{}'",
                o.get_type()
                    .name()
                    .map(|n| n.to_string())
                    .unwrap_or_default()
            ))
        }
    })
}

/// `strip_html` (frappe:frappe/utils/data.py:1838-1840).
#[pyfunction]
fn strip_html(text: Bound<'_, PyAny>) -> PyResult<String> {
    Ok(frappe_core::value::strip_html(&str_arg(
        &text,
        "strip_html",
    )?))
}

/// `strip_html_tags` (frappe:frappe/utils/__init__.py:550-552).
#[pyfunction]
fn strip_html_tags(text: Bound<'_, PyAny>) -> PyResult<String> {
    Ok(text::strip_html_tags(&str_arg(&text, "strip_html_tags")?))
}

/// `strip` (frappe:frappe/utils/data.py:2589-2595).
#[pyfunction]
#[pyo3(signature = (val, chars = None))]
fn strip(val: Bound<'_, PyAny>, chars: Option<String>) -> PyResult<String> {
    let v = if val.is_truthy()? {
        str_arg(&val, "strip")?
    } else {
        String::new()
    };
    Ok(text::strip(&v, chars.as_deref()))
}

/// `get_string_between` (frappe:frappe/utils/data.py:2598-2604): stock searches with the
/// caller's text as a regular expression, so Python's `re` does.
#[pyfunction]
fn get_string_between<'py>(
    py: Python<'py>,
    start: Bound<'py, PyAny>,
    string: Bound<'py, PyAny>,
    end: Bound<'py, PyAny>,
) -> R<'py> {
    if !string.is_truthy()? {
        return Ok(s(py, ""));
    }
    let pattern = format!("{}(.*){}", pystr(&start)?, pystr(&end)?);
    let out = attr(py, "re", "search")?.call1((pattern, &string))?;
    if out.is_truthy()? {
        out.call_method1("group", (1,))
    } else {
        Ok(string)
    }
}

/// `comma_sep` (frappe:frappe/utils/data.py:1920-1940).
fn comma_sep_impl<'py>(
    py: Python<'py>,
    list: &Bound<'py, PyAny>,
    pattern: &Bound<'py, PyAny>,
    add_quotes: bool,
) -> R<'py> {
    if !(list.is_instance_of::<PyList>() || list.is_instance_of::<PyTuple>()) {
        return Ok(list.clone());
    }
    let items: Vec<String> = list
        .try_iter()?
        .map(|i| pystr(&i?))
        .collect::<PyResult<_>>()?;
    match items.len() {
        0 => Ok(s(py, "")),
        1 => Ok(s(py, &items[0])),
        _ => {
            let items: Vec<String> = if add_quotes {
                items.iter().map(|i| format!("'{i}'")).collect()
            } else {
                items
            };
            let head: Vec<String> = items[..items.len() - 1]
                .iter()
                .map(|i| tr(py, &s(py, i)).and_then(|t| pystr(&t)))
                .collect::<PyResult<_>>()?;
            pattern.call_method1("format", (head.join(", "), items.last().unwrap()))
        }
    }
}

#[pyfunction]
#[pyo3(signature = (some_list, pattern, add_quotes))]
fn comma_sep<'py>(
    py: Python<'py>,
    some_list: Bound<'py, PyAny>,
    pattern: Bound<'py, PyAny>,
    add_quotes: Bound<'py, PyAny>,
) -> R<'py> {
    comma_sep_impl(py, &some_list, &pattern, add_quotes.is_truthy()?)
}

/// `comma_or` and `comma_and` (frappe:frappe/utils/data.py:1884-1917): babel's list pattern for
/// `frappe.local.lang`, else the translated fallback.
fn comma_list<'py>(
    py: Python<'py>,
    list: &Bound<'py, PyAny>,
    add_quotes: bool,
    kind: &str,
    fallback: &str,
) -> R<'py> {
    let pattern = (|| -> R<'py> {
        let locale = attr(py, "babel", "Locale")?.call_method(
            "parse",
            (local(py)?.getattr("lang")?,),
            Some(&kw(py, &[("sep", s(py, "-"))])?),
        )?;
        let key = if list.len()? == 2 { "2" } else { "end" };
        locale
            .getattr("list_patterns")?
            .get_item(kind)?
            .get_item(key)
    })();
    let pattern = match pattern {
        Ok(p) => p,
        Err(e) if e.is_instance_of::<pyo3::exceptions::PyException>(py) => {
            tr(py, &s(py, fallback))?
        }
        Err(e) => return Err(e),
    };
    comma_sep_impl(py, list, &pattern, add_quotes)
}

#[pyfunction]
#[pyo3(signature = (some_list, add_quotes))]
fn comma_or<'py>(
    py: Python<'py>,
    some_list: Bound<'py, PyAny>,
    add_quotes: Bound<'py, PyAny>,
) -> R<'py> {
    comma_list(py, &some_list, add_quotes.is_truthy()?, "or", "{0} or {1}")
}

#[pyfunction]
#[pyo3(signature = (some_list, add_quotes))]
fn comma_and<'py>(
    py: Python<'py>,
    some_list: Bound<'py, PyAny>,
    add_quotes: Bound<'py, PyAny>,
) -> R<'py> {
    comma_list(
        py,
        &some_list,
        add_quotes.is_truthy()?,
        "standard",
        "{0} and {1}",
    )
}

/// `new_line_sep` (frappe:frappe/utils/data.py:1943-1959).
#[pyfunction]
fn new_line_sep<'py>(py: Python<'py>, some_list: Bound<'py, PyAny>) -> R<'py> {
    if !(some_list.is_instance_of::<PyList>() || some_list.is_instance_of::<PyTuple>()) {
        return Ok(some_list);
    }
    let items: Vec<String> = some_list
        .try_iter()?
        .map(|i| pystr(&i?))
        .collect::<PyResult<_>>()?;
    Ok(s(
        py,
        &match items.len() {
            0 => String::new(),
            1 => items[0].clone(),
            _ => items.join("\n "),
        },
    ))
}

/// `filter_strip_join` (frappe:frappe/utils/data.py:1962-1964).
#[pyfunction]
fn filter_strip_join<'py>(
    py: Python<'py>,
    some_list: Bound<'py, PyAny>,
    sep: Bound<'py, PyAny>,
) -> PyResult<String> {
    let sep = cstr(py, &sep)?;
    let mut parts = Vec::new();
    for item in some_list.try_iter()? {
        let item = item?;
        if item.is_truthy()? {
            parts.push(text::py_strip(&cstr(py, &item)?).to_string());
        }
    }
    Ok(parts.join(&sep))
}

/// `has_common` (frappe:frappe/utils/data.py:1017-1019): the intersection, a set.
#[pyfunction]
fn has_common<'py>(py: Python<'py>, l1: Bound<'py, PyAny>, l2: Bound<'py, PyAny>) -> R<'py> {
    let a = PySet::type_object(py).call1((l1,))?;
    let b = PySet::type_object(py).call1((l2,))?;
    a.bitand(b)
}

/// `unique` (frappe:frappe/utils/data.py:2580-2586): first occurrences, in order.
#[pyfunction]
fn unique<'py>(py: Python<'py>, seq: Bound<'py, PyAny>) -> PyResult<Bound<'py, PyList>> {
    let seen = PySet::empty(py)?;
    let out = PyList::empty(py);
    for x in seq.try_iter()? {
        let x = x?;
        if !seen.contains(&x)? {
            seen.add(&x)?;
            out.append(&x)?;
        }
    }
    Ok(out)
}

/// `sha256_hash` (frappe:frappe/utils/data.py:2657-2661): a str is encoded as UTF-8; any other
/// value goes to `hashlib.sha256` as stock passes it, so its errors are stock's.
#[pyfunction]
fn sha256_hash(py: Python<'_>, input: Bound<'_, PyAny>) -> PyResult<String> {
    if let Ok(t) = input.cast::<PyString>() {
        return Ok(text::sha256_hex(
            &t.call_method0("encode")?.extract::<Vec<u8>>()?,
        ));
    }
    if let Ok(b) = input.cast::<pyo3::types::PyBytes>() {
        return Ok(text::sha256_hex(b.as_bytes()));
    }
    attr(py, "hashlib", "sha256")?
        .call1((&input,))?
        .call_method0("hexdigest")?
        .extract()
}

/// `random_string` (frappe:frappe/utils/__init__.py:377-383).
#[pyfunction]
fn random_string(length: Bound<'_, PyAny>) -> PyResult<String> {
    let n: i64 = match length.extract() {
        Ok(n) => n,
        // `range` takes an int of any size: nothing for a negative one, else no memory is enough.
        Err(e) if e.is_instance_of::<PyOverflowError>(length.py()) => {
            if length.lt(0)? {
                0
            } else {
                i64::MAX
            }
        }
        Err(_) => {
            return Err(PyTypeError::new_err(format!(
                "'{}' object cannot be interpreted as an integer",
                length
                    .get_type()
                    .name()
                    .map(|n| n.to_string())
                    .unwrap_or_default()
            )))
        }
    };
    text::random_string(n.max(0) as usize).map_err(|e| match e.kind() {
        std::io::ErrorKind::OutOfMemory => PyMemoryError::new_err(()),
        _ => e.into(),
    })
}

/// `make_filter_tuple` (frappe:frappe/utils/data.py:2453-2458).
#[pyfunction]
fn make_filter_tuple<'py>(
    py: Python<'py>,
    doctype: Bound<'py, PyAny>,
    key: Bound<'py, PyAny>,
    value: Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyList>> {
    if value.is_instance_of::<PyList>() || value.is_instance_of::<PyTuple>() {
        PyList::new(py, [doctype, key, value.get_item(0)?, value.get_item(1)?])
    } else {
        PyList::new(py, [doctype, key, s(py, "="), value])
    }
}

/// `get_table_name` (frappe:frappe/utils/__init__.py:1165-1171).
#[pyfunction]
#[pyo3(signature = (table_name, wrap_in_backticks = None))]
fn get_table_name(
    table_name: Bound<'_, PyAny>,
    wrap_in_backticks: Option<Bound<'_, PyAny>>,
) -> PyResult<String> {
    Ok(text::table_name(
        &str_arg(&table_name, "get_table_name")?,
        truthy_or(&wrap_in_backticks, false)?,
    ))
}

/// `parse_json` (frappe:frappe/utils/data.py:2771-2779), with orjson as stock.
#[pyfunction]
fn parse_json<'py>(py: Python<'py>, val: Bound<'py, PyAny>) -> R<'py> {
    let mut val = val;
    if val.is_instance_of::<PyString>() {
        val = attr(py, "orjson", "loads")?.call1((val,))?;
    }
    if val.is_instance_of::<PyDict>() {
        val = frappe(py)?.getattr("_dict")?.call1((val,))?;
    }
    Ok(val)
}

/// `safe_json_loads` (frappe:frappe/utils/__init__.py:1181-1192).
#[pyfunction]
#[pyo3(signature = (*args))]
fn safe_json_loads<'py>(py: Python<'py>, args: Bound<'py, PyTuple>) -> R<'py> {
    let loads = attr(py, "orjson", "loads")?;
    let results = PyList::empty(py);
    for arg in args.iter() {
        match loads.call1((&arg,)) {
            Ok(v) => results.append(v)?,
            Err(e) if e.is_instance_of::<pyo3::exceptions::PyException>(py) => {
                results.append(arg)?
            }
            Err(e) => return Err(e),
        }
    }
    if results.len() == 1 {
        return results.get_item(0);
    }
    Ok(results.into_any())
}

/// `has_html_tags` (frappe:frappe/utils/html_utils.py:13, 138-140). Anything but text goes to
/// Python's `re`, whose TypeError stock raises.
#[pyfunction]
fn has_html_tags(py: Python<'_>, html: &Bound<'_, PyAny>) -> PyResult<bool> {
    if let Some(text) = html.cast::<PyString>().ok().and_then(|s| s.to_str().ok()) {
        return Ok(frappe_core::value::has_html_tags(text));
    }
    py.module("re")?
        .call_method1("search", (r"<[a-zA-Z][^>]*>", html))?
        .is_truthy()
}

fn str_set<'py>(py: Python<'py>, items: &[&str]) -> PyResult<Bound<'py, PySet>> {
    PySet::new(py, items)
}

/// `clean_html` (frappe:frappe/utils/html_utils.py:30-57), through nh3 as stock.
#[pyfunction]
fn clean_html<'py>(py: Python<'py>, html: Bound<'py, PyAny>) -> R<'py> {
    if !html.is_instance_of::<PyString>() {
        return Ok(html);
    }
    let tags = str_set(
        py,
        &[
            "div", "p", "br", "ul", "ol", "li", "strong", "b", "em", "i", "u", "table", "thead",
            "tbody", "td", "tr", "a",
        ],
    )?;
    attr(py, "nh3", "clean")?.call(
        (html,),
        Some(&kw(
            py,
            &[
                ("tags", tags.into_any()),
                (
                    "clean_content_tags",
                    str_set(py, &["script", "style"])?.into_any(),
                ),
                (
                    "strip_comments",
                    PyBool::new(py, true).to_owned().into_any(),
                ),
            ],
        )?),
    )
}

/// `sanitize_html` (frappe:frappe/utils/html_utils.py:165-210), through nh3 as stock.
#[pyfunction]
#[pyo3(signature = (html, linkify = None, always_sanitize = None, disallowed_tags = None))]
fn sanitize_html<'py>(
    py: Python<'py>,
    html: Bound<'py, PyAny>,
    linkify: Option<Bound<'py, PyAny>>,
    always_sanitize: Option<Bound<'py, PyAny>>,
    disallowed_tags: Option<Bound<'py, PyAny>>,
) -> R<'py> {
    let _ = linkify;
    let Ok(text) = html.cast::<PyString>() else {
        return Ok(html);
    };
    if !truthy_or(&always_sanitize, false)? {
        // is_json: json.loads succeeds.
        match attr(py, "json", "loads")?.call1((text,)) {
            Ok(_) => return Ok(html),
            Err(e) if e.is_instance_of::<pyo3::exceptions::PyValueError>(py) => {}
            Err(e) => return Err(e),
        }
        if !has_html_tags(py, text.as_any())? {
            return Ok(html);
        }
    }
    let mut tags: Vec<&str> = allow::ACCEPTABLE_ELEMENTS
        .iter()
        .chain(allow::SVG_ELEMENTS.iter())
        .chain(allow::MATHML_ELEMENTS.iter())
        .copied()
        .collect();
    tags.extend(["html", "head", "meta", "link", "body", "o:p"]);
    let tags = str_set(py, &tags)?;
    if let Some(dis) = disallowed_tags.filter(|d| d.is_truthy().unwrap_or(false)) {
        if dis.eq("*")? {
            tags.clear();
        } else {
            tags.call_method1("difference_update", (dis,))?;
        }
    }
    let attributes = PyDict::new(py);
    attributes.set_item("*", str_set(py, &allow::ACCEPTABLE_ATTRIBUTES)?)?;
    attributes.set_item("svg", str_set(py, &allow::SVG_ATTRIBUTES)?)?;
    let styles = PySet::type_object(py)
        .call1((py
            .module("bleach_allowlist.bleach_allowlist")?
            .getattr("all_styles")?,))?
        .cast_into::<PySet>()?;
    styles.add("gap")?;
    styles.add("row-gap")?;
    let nh3 = py.module("nh3")?;
    let schemes = nh3
        .getattr("ALLOWED_URL_SCHEMES")?
        .call_method1("union", (str_set(py, &["cid"])?,))?;
    nh3.getattr("clean")?.call(
        (html,),
        Some(&kw(
            py,
            &[
                ("tags", tags.into_any()),
                ("attributes", attributes.into_any()),
                (
                    "generic_attribute_prefixes",
                    str_set(py, &["data-"])?.into_any(),
                ),
                (
                    "strip_comments",
                    PyBool::new(py, false).to_owned().into_any(),
                ),
                ("filter_style_properties", styles.into_any()),
                ("url_schemes", schemes),
            ],
        )?),
    )
}

/// `EMOJI_PATTERN.match` (frappe:frappe/utils/html_utils.py:16-24) on code points: the pattern's
/// alternatives all start with a lone high surrogate.
fn emoji_match(cps: &[u32]) -> bool {
    let (Some(&a), Some(&b)) = (cps.first(), cps.get(1)) else {
        return false;
    };
    (a == 0xd83d && (0xde00..=0xde4f).contains(&b))
        || (a == 0xd83c && (0xdf00..=0xffff).contains(&b))
        || (a == 0xd83d && b <= 0xddff)
        || (a == 0xd83d && (0xde80..=0xdeff).contains(&b))
        || (a == 0xd83c && (0xdde0..=0xddff).contains(&b))
}

/// `is_image` (frappe:frappe/utils/data.py:1631-1637).
fn is_image(py: Python<'_>, filepath: &Bound<'_, PyAny>) -> PyResult<bool> {
    let path = if filepath.is_truthy()? {
        filepath.clone()
    } else {
        s(py, "")
    };
    let path = path.call_method1("split", ("?", 1))?.get_item(0)?;
    let mime = attr(py, "mimetypes", "guess_type")?
        .call1((path,))?
        .get_item(0)?;
    let mime = if mime.is_truthy()? {
        pystr(&mime)?
    } else {
        String::new()
    };
    Ok(mime.starts_with("image/"))
}

/// `get_icon_html` (frappe:frappe/utils/html_utils.py:239-254).
#[pyfunction]
#[pyo3(signature = (icon, small = None))]
fn get_icon_html<'py>(
    py: Python<'py>,
    icon: Bound<'py, PyAny>,
    small: Option<Bound<'py, PyAny>>,
) -> PyResult<String> {
    let icon = if icon.is_truthy()? { icon } else { s(py, "") };
    if icon.is_truthy()? {
        let cps: Vec<u32> = icon
            .call_method1("encode", ("utf-32-le", "surrogatepass"))?
            .extract::<Vec<u8>>()?
            .chunks(4)
            .map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]]))
            .collect();
        if emoji_match(&cps) {
            return Ok(format!(
                "<span class=\"text-muted\">{}</span>",
                pystr(&icon)?
            ));
        }
    }
    let escaped = escape_html(py, icon.clone())?;
    let quoted = escaped.repr()?.to_string();
    if is_image(py, &icon)? {
        Ok(if truthy_or(&small, false)? {
            format!("<img style='width: 16px; height: 16px;' src={quoted}>")
        } else {
            format!("<img src={quoted}>")
        })
    } else {
        Ok(format!("<i class={quoted}></i>"))
    }
}

/// `frappe.utils.markdown` (frappe:frappe/utils/__init__.py:851-862), which hides the function of the
/// same name in `frappe.utils.data`: HTML is left as it is, and the result is sanitized.
#[pyfunction]
fn markdown<'py>(
    py: Python<'py>,
    text: Bound<'py, PyAny>,
    sanitize: Bound<'py, PyAny>,
    linkify: Bound<'py, PyAny>,
) -> R<'py> {
    const MARK: &str = "<!-- markdown -->";
    let utils = |name: &str| attr(py, "frappe.utils", name);
    let is_html = utils("is_html")?.call1((&text,))?.is_truthy()?
        && (!text.contains(MARK)? || utils("has_html_tags")?.call1((&text,))?.is_truthy()?);
    let html = if is_html {
        text
    } else {
        utils("md_to_html")?.call1((text,))?
    };
    if !sanitize.is_truthy()? {
        return Ok(html);
    }
    let html = html.call_method1("replace", (MARK, ""))?;
    utils("sanitize_html")?.call((html,), Some(&kw(py, &[("linkify", linkify)])?))
}

/// `md_to_html` (frappe:frappe/utils/data.py:2619-2636), with markdown2 as stock.
#[pyfunction]
fn md_to_html<'py>(py: Python<'py>, markdown_text: Bound<'py, PyAny>) -> R<'py> {
    let markdown2 = py.module("markdown2")?;
    let extras = PyDict::new(py);
    for key in [
        "fenced-code-blocks",
        "tables",
        "header-ids",
        "toc",
        "highlightjs-lang",
    ] {
        extras.set_item(key, py.None())?;
    }
    let classes = PyDict::new(py);
    classes.set_item("table", "table table-bordered")?;
    classes.set_item("img", "screenshot")?;
    extras.set_item("html-classes", classes)?;
    let text = if markdown_text.is_truthy()? {
        markdown_text
    } else {
        s(py, "")
    };
    match markdown2
        .getattr("markdown")?
        .call((text,), Some(&kw(py, &[("extras", extras.into_any())])?))
    {
        Ok(html) => attr(py, "frappe.utils.data", "UnicodeWithAttrs")?.call1((html,)),
        Err(e) if e.is_instance(py, &markdown2.getattr("MarkdownError")?) => {
            Ok(py.None().into_bound(py))
        }
        Err(e) => Err(e),
    }
}

// ---- e-mail and phone ----------------------------------------------------------------------------

/// `split_emails` (frappe:frappe/utils/__init__.py:299-310).
#[pyfunction]
fn split_emails(py: Python<'_>, txt: Bound<'_, PyAny>) -> PyResult<Vec<String>> {
    Ok(text::split_emails(&cstr(py, &txt)?))
}

/// `validate_email_address` (frappe:frappe/utils/__init__.py:257-296); addresses are parsed by
/// `email.utils.getaddresses` as stock does.
#[pyfunction]
#[pyo3(signature = (email_str, throw = None))]
fn validate_email_address<'py>(
    py: Python<'py>,
    email_str: Bound<'py, PyAny>,
    throw: Option<Bound<'py, PyAny>>,
) -> PyResult<String> {
    let raw = if email_str.is_truthy()? {
        cstr(py, &email_str)?
    } else {
        String::new()
    };
    let raw = text::py_strip(&raw).replace(['\n', '\r'], ",");
    let throw_on = truthy_or(&throw, false)?;
    let addresses = attr(py, "email.utils", "getaddresses")?.call1((vec![raw.clone()],))?;
    let mut out = Vec::new();
    let invalid = |shown: &str| -> PyResult<PyErr> {
        let msg = tr_s(py, "{0} is not a valid Email Address")?;
        let msg: String = s(py, &msg)
            .call_method1("format", (text::escape_html(shown),))?
            .extract()?;
        Ok(self::throw(
            py,
            &msg,
            Some("InvalidEmailAddressError"),
            None,
        ))
    };
    for pair in addresses.try_iter()? {
        let (name, addr): (String, String) = pair?.extract()?;
        if addr.is_empty() {
            if throw_on {
                return Err(invalid(if name.is_empty() { &raw } else { &name })?);
            }
            continue;
        }
        if addr.contains("undisclosed-recipient") {
            continue;
        }
        if !text::email_match(&addr) {
            if throw_on {
                return Err(invalid(&addr)?);
            }
            continue;
        }
        out.push(addr);
    }
    Ok(out.join(", "))
}

/// `validate_phone_number` (frappe:frappe/utils/__init__.py:218-234).
#[pyfunction]
#[pyo3(signature = (phone_number, throw = None))]
fn validate_phone_number(
    py: Python<'_>,
    phone_number: Bound<'_, PyAny>,
    throw: Option<Bound<'_, PyAny>>,
) -> PyResult<bool> {
    if !phone_number.is_truthy()? {
        return Ok(false);
    }
    let number = pystr(&phone_number)?;
    let number = text::py_strip(&number);
    let matched = text::is_phone_number(number);
    if !matched && truthy_or(&throw, false)? {
        let msg = tr_s(py, "{0} is not a valid Phone Number")?;
        let msg: String = s(py, &msg).call_method1("format", (number,))?.extract()?;
        return Err(self::throw(py, &msg, Some("InvalidPhoneNumberError"), None));
    }
    Ok(matched)
}

/// `parse_addr` (frappe:frappe/utils/__init__.py:877-893), with `email.utils.parseaddr`.
#[pyfunction]
fn parse_addr<'py>(
    py: Python<'py>,
    email_string: Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyTuple>> {
    let (_name, email): (String, String) = attr(py, "email.utils", "parseaddr")?
        .call1((&email_string,))?
        .extract()?;
    let whole: String = email_string.extract()?;
    if text::check_format(&email) {
        let name = text::name_from_email_string(&whole, &email);
        return PyTuple::new(py, [s(py, &name), s(py, &email)]);
    }
    let found = text::find_emails(&whole);
    if let Some(first) = found.first().filter(|f| text::check_format(f)) {
        let name = text::name_from_email_string(&whole, first);
        return PyTuple::new(py, [s(py, &name), s(py, first)]);
    }
    PyTuple::new(py, [py.None().into_bound(py), s(py, &email)])
}

// ---- URLs and the site ---------------------------------------------------------------------------

fn conf_get<'py>(py: Python<'py>, key: &str) -> R<'py> {
    local(py)?.getattr("conf")?.getattr(key)
}

/// `get_host_name_from_request` (frappe:frappe/utils/data.py:2034-2042).
pub(crate) fn host_name_from_request<'py>(py: Python<'py>) -> PyResult<Option<String>> {
    let Some(request) = local_opt(py, "request")? else {
        return Ok(None);
    };
    if !request.is_truthy()? {
        return Ok(None);
    }
    let host = request.getattr("host")?;
    let host = if host.is_truthy()? {
        host
    } else {
        request
            .getattr("headers")?
            .call_method1("get", ("Host", ""))?
    };
    if !host.is_truthy()? {
        return Ok(None);
    }
    let proto = frappe(py)?
        .getattr("get_request_header")?
        .call1(("X-Forwarded-Proto", ""))?;
    let protocol = if proto.eq("https")? {
        "https://"
    } else {
        "http://"
    };
    Ok(Some(format!("{protocol}{}", pystr(&host)?)))
}

#[pyfunction]
fn get_host_name_from_request(py: Python<'_>) -> PyResult<Option<String>> {
    host_name_from_request(py)
}

/// `get_url` (frappe:frappe/utils/data.py:1967-2027).
pub(crate) fn get_url_impl(
    py: Python<'_>,
    uri: Option<String>,
    full_address: bool,
    allow_header_override: bool,
) -> PyResult<String> {
    let host = conf_get(py, "host_name")?;
    let host = if host.is_truthy()? {
        host
    } else {
        conf_get(py, "hostname")?
    };
    let mut host_name: Option<String> = if host.is_truthy()? {
        Some(pystr(&host)?)
    } else {
        None
    };
    let mut uri = uri.filter(|u| !u.is_empty());
    if let Some(u) = &uri {
        if u.starts_with("http://") || u.starts_with("https://") {
            return Ok(u.clone());
        }
    }
    if host_name.is_none() {
        let request_host = host_name_from_request(py)?;
        let site: Option<String> = local(py)?.getattr("site")?.extract().ok().flatten();
        if let Some(rh) = request_host.filter(|_| allow_header_override) {
            host_name = Some(rh);
        } else if let Some(site) = site.filter(|s| !s.is_empty()) {
            let mut protocol = "http://";
            if conf_get(py, "ssl_certificate")?.is_truthy()? {
                protocol = "https://";
            } else {
                let wildcard = conf_get(py, "wildcard")?;
                if wildcard.is_truthy()? {
                    let domain = wildcard.call_method1("get", ("domain",))?;
                    if domain.is_truthy()?
                        && s(py, &site)
                            .call_method1("endswith", (&domain,))?
                            .is_truthy()?
                        && wildcard
                            .call_method1("get", ("ssl_certificate",))?
                            .is_truthy()?
                    {
                        protocol = "https://";
                    }
                }
            }
            host_name = Some(format!("{protocol}{site}"));
        } else {
            return Err(not_built(
                "get_url without a site (Website Settings subdomain)",
                "frappe:frappe/utils/data.py:1993",
            ));
        }
    }
    let mut host_name = host_name.unwrap_or_default();
    if !host_name.is_empty()
        && !host_name.starts_with("http://")
        && !host_name.starts_with("https://")
    {
        host_name = format!("http://{host_name}");
    }
    if uri.is_none() && full_address {
        let u = frappe(py)?
            .getattr("get_request_header")?
            .call1(("REQUEST_URI", ""))?;
        uri = Some(pystr(&u)?).filter(|u| !u.is_empty());
    }
    let mut port = conf_get(py, "http_port")?;
    if !port.is_truthy()? && conf_get(py, "developer_mode")?.is_truthy()? {
        port = conf_get(py, "webserver_port")?;
    }
    if !conf_get(py, "restart_supervisor_on_update")?.is_truthy()?
        && !conf_get(py, "restart_systemd_on_update")?.is_truthy()?
        && !host_name.is_empty()
        && !text::url_contains_port(&host_name)
        && port.is_truthy()?
    {
        host_name = format!("{host_name}:{}", pystr(&port)?);
    }
    match uri {
        Some(u) => attr(py, "urllib.parse", "urljoin")?
            .call1((host_name, u))?
            .extract(),
        None => Ok(host_name),
    }
}

#[pyfunction]
#[pyo3(signature = (uri, full_address, allow_header_override))]
fn get_url(
    py: Python<'_>,
    uri: Option<Bound<'_, PyAny>>,
    full_address: Option<Bound<'_, PyAny>>,
    allow_header_override: Bound<'_, PyAny>,
) -> PyResult<String> {
    let uri = match uri.filter(|u| u.is_truthy().unwrap_or(false)) {
        Some(u) => Some(str_arg(&u, "get_url")?),
        None => None,
    };
    get_url_impl(
        py,
        uri,
        truthy_or(&full_address, false)?,
        allow_header_override.is_truthy()?,
    )
}

fn desk_slug(py: Python<'_>, doctype: &Bound<'_, PyAny>) -> PyResult<String> {
    let lower: String = doctype.call_method0("lower")?.extract()?;
    let _ = py;
    Ok(text::quoted(&lower.replace(' ', "-")))
}

fn quote_name(py: Python<'_>, name: &Bound<'_, PyAny>) -> PyResult<String> {
    Ok(text::quote(&cstr(py, name)?, ""))
}

/// `get_url_to_form` (frappe:frappe/utils/data.py:2141-2152).
#[pyfunction]
#[pyo3(signature = (doctype, name = None))]
fn get_url_to_form(
    py: Python<'_>,
    doctype: Bound<'_, PyAny>,
    name: Option<Bound<'_, PyAny>>,
) -> PyResult<String> {
    let uri = match name.filter(|n| n.is_truthy().unwrap_or(false)) {
        None => format!("/desk/{}", desk_slug(py, &doctype)?),
        Some(n) => format!("/desk/{}/{}", desk_slug(py, &doctype)?, quote_name(py, &n)?),
    };
    get_url_impl(py, Some(uri), false, true)
}

/// `get_url_to_list` (frappe:frappe/utils/data.py:2155-2161).
#[pyfunction]
fn get_url_to_list(py: Python<'_>, doctype: Bound<'_, PyAny>) -> PyResult<String> {
    get_url_impl(
        py,
        Some(format!("/desk/{}", desk_slug(py, &doctype)?)),
        false,
        true,
    )
}

/// `get_link_to_form` (frappe:frappe/utils/data.py:2062-2073).
#[pyfunction]
#[pyo3(signature = (doctype, name = None, label = None))]
fn get_link_to_form(
    py: Python<'_>,
    doctype: Bound<'_, PyAny>,
    name: Option<Bound<'_, PyAny>>,
    label: Option<Bound<'_, PyAny>>,
) -> PyResult<String> {
    let label = match label.filter(|l| l.is_truthy().unwrap_or(false)) {
        Some(l) => l,
        None => match name.as_ref().filter(|n| n.is_truthy().unwrap_or(false)) {
            Some(n) => n.clone(),
            None => tr(py, &doctype)?,
        },
    };
    let url = get_url_to_form(py, doctype, name)?;
    Ok(format!("<a href=\"{url}\">{}</a>", pystr(&label)?))
}

/// `get_url_to_report` and `get_url_to_report_with_filters` (frappe:frappe/utils/data.py:2164-2185).
fn report_url(
    py: Python<'_>,
    name: &Bound<'_, PyAny>,
    report_type: Option<&Bound<'_, PyAny>>,
    doctype: Option<&Bound<'_, PyAny>>,
    filters: Option<&str>,
) -> PyResult<String> {
    let builder = match report_type {
        Some(t) => t.eq("Report Builder")?,
        None => false,
    };
    let none = py.None().into_bound(py);
    let uri = if builder {
        let slug = desk_slug(py, doctype.unwrap_or(&none))?;
        match filters {
            Some(f) => format!("/desk/{slug}/view/report?{f}"),
            None => format!("/desk/{slug}/view/report/{}", quote_name(py, name)?),
        }
    } else {
        match filters {
            Some(f) => format!("/desk/query-report/{}?{f}", quote_name(py, name)?),
            None => format!("/desk/query-report/{}", quote_name(py, name)?),
        }
    };
    get_url_impl(py, Some(uri), false, true)
}

/// `get_link_to_report` (frappe:frappe/utils/data.py:2083-2130).
#[pyfunction]
#[pyo3(signature = (name, label = None, report_type = None, doctype = None, filters = None))]
fn get_link_to_report(
    py: Python<'_>,
    name: Bound<'_, PyAny>,
    label: Option<Bound<'_, PyAny>>,
    report_type: Option<Bound<'_, PyAny>>,
    doctype: Option<Bound<'_, PyAny>>,
    filters: Option<Bound<'_, PyAny>>,
) -> PyResult<String> {
    let label = match label.filter(|l| l.is_truthy().unwrap_or(false)) {
        Some(l) => l,
        None => tr(py, &name)?,
    };
    let label = pystr(&label)?;
    match filters.filter(|f| f.is_truthy().unwrap_or(false)) {
        Some(filters) => {
            let mut conditions = Vec::new();
            for item in filters.call_method0("items")?.try_iter()? {
                let (k, v): (Bound<'_, PyAny>, Bound<'_, PyAny>) = item?.extract()?;
                let k = pystr(&k)?;
                if v.is_instance_of::<PyList>() {
                    for value in v.try_iter()? {
                        let value = value?;
                        let op = value.get_item(0)?;
                        if op.eq("between")? {
                            let range = value.get_item(1)?;
                            conditions.push(format!(
                                "{k}=[\"{}\",[\"{}\",\"{}\"]]",
                                pystr(&op)?,
                                pystr(&range.get_item(0)?)?,
                                pystr(&range.get_item(1)?)?
                            ));
                        } else {
                            // str(value[0] + '"' + "," + '"' + str(value[1]) + '"]')
                            let inner =
                                op.add("\",\"")?.add(pystr(&value.get_item(1)?)? + "\"]")?;
                            conditions.push(format!("{k}=[\"{}", pystr(&inner)?));
                        }
                    }
                } else {
                    conditions.push(format!("{k}={}", text::quote(&pystr(&v)?, "/")));
                }
            }
            let f = conditions.join("&");
            let url = report_url(py, &name, report_type.as_ref(), doctype.as_ref(), Some(&f))?;
            Ok(format!("<a href='{url}'>{label}</a>"))
        }
        None => {
            let url = report_url(py, &name, report_type.as_ref(), doctype.as_ref(), None)?;
            Ok(format!("<a href='{url}'>{label}</a>"))
        }
    }
}

/// `get_filtered_list_link` (frappe:frappe/utils/data.py:2188-2220).
#[pyfunction]
#[pyo3(signature = (doctype, docnames = None, label = None))]
fn get_filtered_list_link(
    py: Python<'_>,
    doctype: Bound<'_, PyAny>,
    docnames: Option<Bound<'_, PyAny>>,
    label: Option<Bound<'_, PyAny>>,
) -> PyResult<String> {
    let list_url = get_url_impl(
        py,
        Some(format!("/desk/{}", desk_slug(py, &doctype)?)),
        false,
        true,
    )?;
    let url = match docnames.filter(|d| d.is_truthy().unwrap_or(false)) {
        None => list_url,
        Some(names) => {
            let filter =
                attr(py, "json", "dumps")?.call1((PyList::new(py, [s(py, "in"), names])?,))?;
            let query = PyDict::new(py);
            query.set_item("name", filter)?;
            let encoded: String = attr(py, "urllib.parse", "urlencode")?
                .call1((query,))?
                .extract()?;
            format!("{list_url}?{encoded}")
        }
    };
    let label = match label.filter(|l| l.is_truthy().unwrap_or(false)) {
        Some(l) => l,
        None => tr(py, &doctype)?,
    };
    Ok(format!("<a href=\"{url}\">{}</a>", pystr(&label)?))
}

/// `get_files_path` (frappe:frappe/utils/__init__.py:652-653).
#[pyfunction]
fn get_files_path<'py>(
    py: Python<'py>,
    path: Bound<'py, PyTuple>,
    is_private: Bound<'py, PyAny>,
) -> R<'py> {
    let folder = if is_private.is_truthy()? {
        "private"
    } else {
        "public"
    };
    let mut parts = vec![
        local(py)?.getattr("site_path")?,
        s(py, folder),
        s(py, "files"),
    ];
    parts.extend(path.iter());
    attr(py, "os.path", "join")?.call1(PyTuple::new(py, parts)?)
}

/// `get_build_version` (frappe:frappe/utils/__init__.py:1084-1090): the modification time of
/// `assets/assets.json` as `str(float)`, else eight random characters.
#[pyfunction]
fn get_build_version(py: Python<'_>) -> PyResult<String> {
    let sites: String = pystr(&local(py)?.getattr("sites_path")?)?;
    let path = std::path::Path::new(&sites).join("assets/assets.json");
    let mtime = std::fs::metadata(&path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| {
            let d = t.duration_since(std::time::UNIX_EPOCH).ok()?;
            Some(d.as_secs() as f64 + d.subsec_nanos() as f64 * 1e-9)
        });
    match mtime {
        Some(t) => Ok(num::py_repr_float(t)),
        None => Ok(text::random_string(8)?),
    }
}

/// `get_fullname` (frappe:frappe/utils/__init__.py:62-79).
pub(crate) fn fullname_impl<'py>(py: Python<'py>, user: Option<Bound<'py, PyAny>>) -> R<'py> {
    let user = match user.filter(|u| u.is_truthy().unwrap_or(false)) {
        Some(u) => u,
        None => frappe(py)?.getattr("session")?.getattr("user")?,
    };
    let local = local(py)?;
    if local.getattr_opt("fullnames")?.is_none() {
        local.setattr("fullnames", PyDict::new(py))?;
    }
    let names = local.getattr("fullnames")?;
    if !names.call_method1("get", (&user,))?.is_truthy()? {
        let fields = PyList::new(py, ["first_name", "last_name"])?;
        let p = frappe(py)?.getattr("db")?.getattr("get_value")?.call(
            ("User", &user, fields),
            Some(&kw(
                py,
                &[("as_dict", PyBool::new(py, true).to_owned().into_any())],
            )?),
        )?;
        if p.is_truthy()? {
            let mut parts = Vec::new();
            for f in ["first_name", "last_name"] {
                let v = p.call_method1("get", (f,))?;
                if v.is_truthy()? {
                    parts.push(v);
                }
            }
            let joined = s(py, " ").call_method1("join", (PyList::new(py, parts)?,))?;
            let value = if joined.is_truthy()? {
                joined
            } else {
                user.clone()
            };
            names.set_item(&user, value)?;
        } else {
            names.set_item(&user, &user)?;
        }
    }
    names.call_method1("get", (&user,))
}

#[pyfunction]
#[pyo3(signature = (user = None))]
fn get_fullname<'py>(py: Python<'py>, user: Option<Bound<'py, PyAny>>) -> R<'py> {
    fullname_impl(py, user)
}

/// `get_formatted_email` (frappe:frappe/utils/__init__.py:146-163).
#[pyfunction]
#[pyo3(signature = (user, mail = None))]
fn get_formatted_email<'py>(
    py: Python<'py>,
    user: Bound<'py, PyAny>,
    mail: Option<Bound<'py, PyAny>>,
) -> R<'py> {
    let f = frappe(py)?;
    let mut fullname = fullname_impl(py, Some(user.clone()))?;
    let mut mail = mail.unwrap_or_else(|| py.None().into_bound(py));
    // get_hook_method (frappe:frappe/utils/__init__.py:729-735)
    // `get_hooks().get(name)` and `get_hooks(name)` agree in truth and value for a list hook.
    let hooks = f.getattr("get_hooks")?.call1(("get_sender_details",))?;
    if hooks.is_truthy()? {
        let method = f.getattr("get_attr")?.call1((hooks.get_item(0)?,))?;
        let (sender_name, m) = unpack2(&method.call0()?)?;
        mail = m;
        if sender_name.is_truthy()? {
            fullname = sender_name;
        }
    }
    if !mail.is_truthy()? {
        // get_email_address (frappe:frappe/utils/__init__.py:82-90): the session user when empty.
        let who = if user.is_truthy()? {
            user.clone()
        } else {
            f.getattr("session")?.getattr("user")?
        };
        // frappe.get_cached_value("User", who, "email"): None when there is no such user.
        let email = match cached_row(py, "User", &who)? {
            Some(row) => row.call_method1("get", ("email",))?,
            None => py.None().into_bound(py),
        };
        mail = if email.is_truthy()? {
            email
        } else {
            s(py, &validate_email_address(py, user.clone(), None)?)
        };
    }
    if !mail.is_truthy()? {
        return Ok(s(py, ""));
    }
    let email = py.module("email")?;
    let header = email.getattr("header")?;
    let formatted = attr(py, "email.utils", "formataddr")?.call1(((fullname, mail),))?;
    let made = header
        .getattr("make_header")?
        .call1((header.getattr("decode_header")?.call1((formatted,))?,))?;
    cstr_obj(py, &made)
}

/// `set_request` (frappe:frappe/utils/__init__.py:1052-1057), with werkzeug as stock.
#[pyfunction]
#[pyo3(signature = (**kwargs))]
fn set_request(py: Python<'_>, kwargs: Option<Bound<'_, PyDict>>) -> PyResult<()> {
    let builder = attr(py, "werkzeug.test", "EnvironBuilder")?.call((), kwargs.as_ref())?;
    let request =
        attr(py, "werkzeug.wrappers", "Request")?.call1((builder.call_method0("get_environ")?,))?;
    local(py)?.setattr("request", request)
}

/// `get_request_session` (frappe:frappe/utils/__init__.py:837-849), with requests as stock.
#[pyfunction]
#[pyo3(signature = (max_retries, max_redirects, adapter = None))]
fn get_request_session<'py>(
    py: Python<'py>,
    max_retries: Bound<'py, PyAny>,
    max_redirects: Bound<'py, PyAny>,
    adapter: Option<Bound<'py, PyAny>>,
) -> R<'py> {
    let session = attr(py, "requests", "Session")?.call0()?;
    session.setattr("max_redirects", max_redirects)?;
    let adapter = match adapter.filter(|a| a.is_truthy().unwrap_or(false)) {
        Some(a) => a,
        None => {
            let adapters = py.module("requests.adapters")?;
            let retry = adapters.getattr("Retry")?.call(
                (),
                Some(&kw(
                    py,
                    &[
                        ("total", max_retries),
                        ("status_forcelist", PyList::new(py, [500])?.into_any()),
                    ],
                )?),
            )?;
            adapters
                .getattr("HTTPAdapter")?
                .call((), Some(&kw(py, &[("max_retries", retry)])?))?
        }
    };
    session.call_method1("mount", ("http://", &adapter))?;
    session.call_method1("mount", ("https://", &adapter))?;
    Ok(session)
}

// ---- CSV ---------------------------------------------------------------------------------------

/// `escape_formula_injection` over a row (frappe:frappe/utils/csvutils.py:18-22, :186-187).
#[pyfunction]
fn escape_formula_row<'py>(
    py: Python<'py>,
    row: Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyList>> {
    let out = PyList::empty(py);
    for v in row.try_iter()? {
        let v = v?;
        match v.cast::<PyString>() {
            Ok(t) => match text::escape_formula(t.to_str()?) {
                Some(e) => out.append(e)?,
                None => out.append(&v)?,
            },
            Err(_) => out.append(&v)?,
        }
    }
    Ok(out)
}

/// `to_csv` (frappe:frappe/utils/csvutils.py:166-171), with stock's `UnicodeWriter`.
fn to_csv<'py>(py: Python<'py>, data: &Bound<'py, PyAny>) -> R<'py> {
    let writer = attr(py, "frappe.utils.csvutils", "UnicodeWriter")?.call0()?;
    for row in data.try_iter()? {
        writer.call_method1("writerow", (row?,))?;
    }
    writer.call_method0("getvalue")
}

/// `build_csv_response` (frappe:frappe/utils/csvutils.py:174-177).
#[pyfunction]
fn build_csv_response(
    py: Python<'_>,
    data: Bound<'_, PyAny>,
    filename: Bound<'_, PyAny>,
) -> PyResult<()> {
    let response = frappe(py)?.getattr("response")?;
    response.set_item("result", cstr_obj(py, &to_csv(py, &data)?)?)?;
    response.set_item("doctype", filename)?;
    response.set_item("type", "csv")?;
    Ok(())
}

const FILE_ENCODING_OPTIONS: [&str; 4] = ["utf-8-sig", "utf-8", "windows-1250", "windows-1252"];

/// `read_csv_content` (frappe:frappe/utils/csvutils.py:71-136).
#[pyfunction]
#[pyo3(signature = (fcontent, use_sniffer = None, delimiter = None))]
fn read_csv_content<'py>(
    py: Python<'py>,
    fcontent: Bound<'py, PyAny>,
    use_sniffer: Option<Bound<'py, PyAny>>,
    delimiter: Option<Bound<'py, PyAny>>,
) -> R<'py> {
    let f = frappe(py)?;
    let mut content = fcontent;
    if !content.is_instance_of::<PyString>() {
        let mut decoded = None;
        for enc in FILE_ENCODING_OPTIONS {
            match builtin(py, "str")?.call1((&content, enc)) {
                Ok(t) => {
                    decoded = Some(t);
                    break;
                }
                Err(e) if e.is_instance_of::<pyo3::exceptions::PyUnicodeDecodeError>(py) => {
                    continue
                }
                Err(e) => return Err(e),
            }
        }
        match decoded {
            Some(t) => content = t,
            None => {
                let msg = tr_s(py, "Unknown file encoding. Tried to use: {0}")?;
                let msg: String = s(py, &msg)
                    .call_method1("format", (FILE_ENCODING_OPTIONS.join(", "),))?
                    .extract()?;
                f.getattr("msgprint")?.call(
                    (msg,),
                    Some(&kw(
                        py,
                        &[(
                            "raise_exception",
                            PyBool::new(py, true).to_owned().into_any(),
                        )],
                    )?),
                )?;
            }
        }
    }
    let encoded = content.call_method1("encode", ("utf-8",))?;
    let lines = PyList::empty(py);
    for line in encoded.call_method1("splitlines", (true,))?.try_iter()? {
        lines.append(f.getattr("safe_decode")?.call1((line?,))?)?;
    }
    let csv = py.module("csv")?;
    let mut dialect = csv.getattr("get_dialect")?.call1(("excel",))?;
    if let Some(d) = delimiter.filter(|d| d.is_truthy().unwrap_or(false)) {
        dialect = csv.getattr("excel")?.call0()?;
        dialect.setattr("delimiter", d)?;
    } else if truthy_or(&use_sniffer, false)? {
        let sniffer = csv.getattr("Sniffer")?.call0()?;
        let sample = if lines.len() > 20 {
            lines.get_slice(0, 20).into_any()
        } else {
            lines.clone().into_any()
        };
        let joined = s(py, "\n").call_method1("join", (sample,))?;
        let options = f.getattr("flags")?.getattr("delimiter_options")?;
        match sniffer.call_method(
            "sniff",
            (),
            Some(&kw(py, &[("sample", joined), ("delimiters", options)])?),
        ) {
            Ok(d) => dialect = d,
            Err(e) if e.is_instance(py, &csv.getattr("Error")?) => {
                let msg = tr_s(py, "Delimiter detection failed. Try to enable custom delimiters and adjust the delimiter options as per your data.")?;
                f.getattr("msgprint")?.call(
                    (msg,),
                    Some(&kw(
                        py,
                        &[
                            ("indicator", s(py, "orange")),
                            ("alert", PyBool::new(py, true).to_owned().into_any()),
                        ],
                    )?),
                )?;
            }
            Err(e) => return Err(e),
        }
    }
    let parse = || -> R<'py> {
        let rows = PyList::empty(py);
        let reader = csv
            .getattr("reader")?
            .call((&lines,), Some(&kw(py, &[("dialect", dialect.clone())])?))?;
        for row in reader.try_iter()? {
            let r = PyList::empty(py);
            for val in row?.try_iter()? {
                let val: String = val?.extract()?;
                let val = text::unescape_formula(text::py_strip(&val)).to_string();
                if val.is_empty() {
                    r.append(py.None())?;
                } else {
                    r.append(val)?;
                }
            }
            rows.append(r)?;
        }
        Ok(rows.into_any())
    };
    match parse() {
        Ok(rows) => Ok(rows),
        Err(e) if e.is_instance_of::<pyo3::exceptions::PyException>(py) => {
            f.getattr("msgprint")?
                .call1((tr_s(py, "Not a valid Comma Separated Value (CSV File)")?,))?;
            Err(e)
        }
        Err(e) => Err(e),
    }
}

/// `as_unicode(text, encoding)` (frappe:frappe/utils/data.py:2956-2965); `cstr` is this
/// (:1213-1215).
#[pyfunction]
#[pyo3(signature = (text, encoding))]
fn as_unicode<'py>(
    py: Python<'py>,
    text: Bound<'py, PyAny>,
    encoding: Bound<'py, PyAny>,
) -> R<'py> {
    if text.is_instance_of::<PyString>() {
        Ok(text)
    } else if text.is_none() {
        Ok(s(py, ""))
    } else if text.is_instance_of::<pyo3::types::PyBytes>() {
        builtin(py, "str")?.call1((text, encoding))
    } else {
        Ok(text.str()?.into_any())
    }
}

/// `bold(text)` (frappe:frappe/utils/data.py:2922-2924): `f"<strong>{text}</strong>"`.
#[pyfunction(name = "bold")]
fn bold_py<'py>(py: Python<'py>, text: Bound<'py, PyAny>) -> PyResult<String> {
    let inner: String = builtin(py, "format")?.call1((text,))?.extract()?;
    Ok(format!("<strong>{inner}</strong>"))
}

/// `url_contains_port(url)` (frappe:frappe/utils/data.py:2045-2051): `len(url.split(":")) > 2`.
#[pyfunction]
fn url_contains_port(url: Bound<'_, PyAny>) -> PyResult<bool> {
    if let Ok(t) = url.cast::<PyString>() {
        return Ok(text::url_contains_port(t.to_str()?));
    }
    // Not a str: stock's own `url.split(":")`, so its error is Python's.
    Ok(url.call_method1("split", (":",))?.len()? > 2)
}

pub(crate) fn register_utils(m: &Bound<'_, PyModule>) -> PyResult<()> {
    macro_rules! add {
        ($($f:ident),* $(,)?) => { $( m.add_function(wrap_pyfunction!($f, m)?)?; )* };
    }
    add!(
        as_unicode,
        bold_py,
        url_contains_port,
        cint,
        flt,
        rounded,
        floor,
        ceil,
        sbool,
        safe_div,
        round_based_on_smallest_currency_fraction,
        number_format_map,
        fmt_money,
        in_words,
        money_in_words,
        format_duration,
        escape_html,
        strip_html,
        strip_html_tags,
        strip,
        get_string_between,
        comma_sep,
        comma_or,
        comma_and,
        new_line_sep,
        filter_strip_join,
        has_common,
        unique,
        sha256_hash,
        random_string,
        make_filter_tuple,
        get_table_name,
        parse_json,
        safe_json_loads,
        clean_html,
        sanitize_html,
        get_icon_html,
        md_to_html,
        markdown,
        has_html_tags,
        split_emails,
        validate_email_address,
        validate_phone_number,
        parse_addr,
        get_host_name_from_request,
        get_url,
        get_url_to_form,
        get_url_to_list,
        get_link_to_form,
        get_link_to_report,
        get_filtered_list_link,
        get_files_path,
        get_build_version,
        get_fullname,
        get_formatted_email,
        set_request,
        get_request_session,
        escape_formula_row,
        build_csv_response,
        read_csv_content,
    );
    let _ = bold;
    Ok(())
}

/// The truth of an optional argument, `default` when it was not passed.
pub(crate) fn truthy_or(o: &Option<Bound<'_, PyAny>>, default: bool) -> PyResult<bool> {
    match o {
        Some(v) => v.is_truthy(),
        None => Ok(default),
    }
}
