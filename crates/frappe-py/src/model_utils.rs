//! BOT-03 batch 4b: `frappe.model.utils` (`get_fetch_values`, `set_default`) and
//! `frappe.model.utils.user_settings` (frappe:frappe/model/utils/user_settings.py). Rust owns
//! them (ARC-01); statements go through `frappe.db` with stock's text.
//!
//! User settings live in stock's shared hash `_user_settings` (`{db_name}|_user_settings`), field
//! `{doctype}::{user}`, value the settings as a JSON string, pickled (protocol 5): RFrappe reads
//! and writes it as stock does (decision 0005, amendment of 2026-12-21, batch 4b).

use crate::links::{db, R};
use crate::utils::{frappe, kw, local};
use pyo3::prelude::*;
use pyo3::types::{PyDict, PySet, PyString, PyTuple};

/// `get_fetch_values(doctype, fieldname, value)` (frappe:frappe/model/utils/__init__.py:95-137).
#[pyfunction]
fn get_fetch_values<'py>(
    py: Python<'py>,
    doctype: Bound<'py, PyAny>,
    fieldname: Bound<'py, PyAny>,
    value: Bound<'py, PyAny>,
) -> R<'py> {
    let fr = frappe(py)?;
    let result = fr.getattr("_dict")?.call0()?;
    let meta = fr.getattr("get_meta")?.call1((&doctype,))?;
    // fieldname in target doctype: fieldname in source doctype
    let to_fetch = PyDict::new(py);
    for df in meta
        .call_method1("get_fields_to_fetch", (&fieldname,))?
        .try_iter()?
    {
        let df = df?;
        let source = df
            .getattr("fetch_from")?
            .call_method1("split", (".", 1))?
            .get_item(1)?;
        to_fetch.set_item(df.getattr("fieldname")?, source)?;
    }
    // nothing to fetch
    if to_fetch.is_empty() {
        return Ok(result);
    }
    // initialise empty values for target fields
    for target in to_fetch.keys() {
        result.set_item(target, py.None())?;
    }
    // fetch only if Link field has a truthy value
    if !value.is_truthy()? {
        return Ok(result);
    }
    // tuple(set(fields_to_fetch.values())): a Python set, so its order is Python's
    let unique = PySet::new(py, to_fetch.values().iter())?;
    let columns = PyTuple::new(py, unique.iter())?;
    let db_values = db(py)?.call_method(
        "get_value",
        (
            meta.call_method1("get_options", (&fieldname,))?,
            &value,
            columns,
        ),
        Some(&kw(py, &[("as_dict", crate::links::t(py))])?),
    )?;
    // if value doesn't exist in source doctype, get_value returns None
    if !db_values.is_truthy()? {
        return Ok(result);
    }
    for item in to_fetch.items().iter() {
        let target = item.get_item(0)?;
        let source = item.get_item(1)?;
        result.set_item(target, db_values.call_method1("get", (source,))?)?;
    }
    Ok(result)
}

/// `set_default(doc, key)` (frappe:frappe/model/utils/__init__.py:26-35). Stock calls
/// `frappe.db.set`, which its Database class does not define, so a document that is not yet the
/// default raises AttributeError there; RFrappe makes the same call.
#[pyfunction]
fn set_default<'py>(
    py: Python<'py>,
    doc: Bound<'py, PyAny>,
    key: Bound<'py, PyAny>,
) -> PyResult<()> {
    if !doc.getattr("is_default")?.is_truthy()? {
        db(py)?.getattr("set")?.call1((&doc, "is_default", 1))?;
    }
    let sql = format!(
        "update `tab{}` set `is_default`=0\n\t\twhere `{}`={} and name!={}",
        doc.getattr("doctype")?.str()?,
        key.str()?,
        "%s",
        "%s"
    );
    db(py)?.call_method1(
        "sql",
        (
            sql,
            PyTuple::new(
                py,
                [doc.call_method1("get", (&key,))?, doc.getattr("name")?],
            )?,
        ),
    )?;
    Ok(())
}

fn session_user(py: Python<'_>) -> PyResult<Bound<'_, PyAny>> {
    local(py)?.getattr("session")?.getattr("user")
}

fn settings_key(py: Python<'_>, doctype: &Bound<'_, PyAny>) -> PyResult<String> {
    Ok(frappe_core::model::user_settings_field(
        &doctype.str()?.to_string(),
        &session_user(py)?.str()?.to_string(),
    ))
}

/// `get_user_settings(doctype, for_update=False)` (user_settings.py:13-27).
#[pyfunction]
// Every argument is passed by the Python layer, which carries stock's defaults.
fn get_user_settings<'py>(
    py: Python<'py>,
    doctype: Bound<'py, PyAny>,
    for_update: Bound<'py, PyAny>,
) -> R<'py> {
    let key = settings_key(py, &doctype)?;
    let cached = crate::cache::hget(py, frappe_core::model::USER_SETTINGS_HASH, &key)?;
    let mut user_settings = cached.unwrap_or_else(|| py.None().into_bound(py));
    if user_settings.is_none() {
        let rows = db(py)?.call_method1(
            "sql",
            (
                "select data from `__UserSettings`\n\t\t\twhere `user`=%s and `doctype`=%s",
                PyTuple::new(py, [session_user(py)?, doctype.clone()])?,
            ),
        )?;
        let first = if rows.is_truthy()? {
            rows.get_item(0)?.get_item(0)?
        } else {
            rows
        };
        user_settings = if first.is_truthy()? {
            first
        } else {
            PyString::new(py, "{}").into_any()
        };
        if !for_update.is_truthy()? {
            update_user_settings(
                py,
                doctype,
                user_settings.clone(),
                Some(crate::links::t(py)),
            )?;
        }
    }
    if user_settings.is_truthy()? {
        Ok(user_settings)
    } else {
        Ok(PyString::new(py, "{}").into_any())
    }
}

/// `update_user_settings(doctype, user_settings, for_update=False)` (user_settings.py:30-43).
#[pyfunction]
#[pyo3(signature = (doctype, user_settings, for_update=None))]
fn update_user_settings<'py>(
    py: Python<'py>,
    doctype: Bound<'py, PyAny>,
    user_settings: Bound<'py, PyAny>,
    for_update: Option<Bound<'py, PyAny>>,
) -> PyResult<()> {
    let json = py.import("json")?;
    let for_update = match for_update {
        Some(f) => f.is_truthy()?,
        None => false,
    };
    let current = if for_update {
        json.call_method1("loads", (&user_settings,))?
    } else {
        let stored = get_user_settings(py, doctype.clone(), crate::links::t(py))?;
        let mut current = json.call_method1("loads", (stored,))?;
        if current.is_instance_of::<PyString>() {
            // corrupt due to old code, remove this in a future release
            current = PyDict::new(py).into_any();
        }
        current.call_method1("update", (&user_settings,))?;
        current
    };
    let key = settings_key(py, &doctype)?;
    let dumped = json.call_method1("dumps", (current,))?;
    crate::cache::hset(py, frappe_core::model::USER_SETTINGS_HASH, &key, &dumped)
}

/// `sync_user_settings()` (user_settings.py:58-74): every cached entry of the site into
/// `__UserSettings`.
#[pyfunction]
pub(crate) fn sync_user_settings(py: Python<'_>) -> PyResult<()> {
    let queries = PyDict::new(py);
    queries.set_item(
        "mariadb",
        "INSERT INTO `__UserSettings`(`user`, `doctype`, `data`)\n\t\t\t\tVALUES (%s, %s, %s)\n\t\t\t\tON DUPLICATE key UPDATE `data`=%s",
    )?;
    queries.set_item(
        "*",
        "INSERT INTO `__UserSettings` (`user`, `doctype`, `data`)\n\t\t\t\tVALUES (%s, %s, %s)\n\t\t\t\tON CONFLICT (`user`, `doctype`) DO UPDATE SET `data`=%s",
    )?;
    let safe_decode = frappe(py)?.getattr("safe_decode")?;
    for item in crate::cache::hgetall(py, frappe_core::model::USER_SETTINGS_HASH)?
        .items()
        .iter()
    {
        let key = safe_decode.call1((item.get_item(0)?,))?;
        let data = item.get_item(1)?;
        // doctype, user = key.split("::")
        let parts = key.call_method1("split", ("::",))?;
        let (doctype, user) = match parts.len()? {
            2 => (parts.get_item(0)?, parts.get_item(1)?),
            n => {
                let msg = if n < 2 {
                    format!("not enough values to unpack (expected 2, got {n})")
                } else {
                    format!("too many values to unpack (expected 2, got {n})")
                };
                return Err(pyo3::exceptions::PyValueError::new_err(msg));
            }
        };
        db(py)?.call_method(
            "multisql",
            (
                &queries,
                PyTuple::new(py, [user.clone(), doctype, data.clone(), data])?,
            ),
            Some(&kw(py, &[("as_dict", 1i64.into_pyobject(py)?.into_any())])?),
        )?;
    }
    Ok(())
}

/// `update_user_settings_data(user_setting, fieldname, old, new, condition_fieldname=None,
/// condition_values=None)` (user_settings.py:89-116).
#[pyfunction]
#[pyo3(signature = (user_setting, fieldname, old, new, condition_fieldname=None, condition_values=None))]
pub(crate) fn update_user_settings_data<'py>(
    py: Python<'py>,
    user_setting: Bound<'py, PyAny>,
    fieldname: &str,
    old: Bound<'py, PyAny>,
    new: Bound<'py, PyAny>,
    condition_fieldname: Option<String>,
    condition_values: Option<Bound<'py, PyAny>>,
) -> PyResult<()> {
    let index = |f: &str| -> PyResult<usize> {
        Ok(match f {
            "doctype" => 0,
            "docfield" => 1,
            "operator" => 2,
            "value" => 3,
            other => return Err(pyo3::exceptions::PyKeyError::new_err(other.to_string())),
        })
    };
    let data = user_setting.call_method1("get", ("data",))?;
    if !data.is_truthy()? {
        return Ok(());
    }
    let json = py.import("json")?;
    let data = json.call_method1("loads", (data,))?;
    let mut update = false;
    let field_ix = index(fieldname)?;
    let condition_values = condition_values.unwrap_or_else(|| py.None().into_bound(py));
    for view in [
        "List", "Gantt", "Kanban", "Calendar", "Image", "Inbox", "Report",
    ] {
        let view_settings = data.call_method1("get", (view,))?;
        if !view_settings.is_truthy()? {
            continue;
        }
        let filters = view_settings.call_method1("get", ("filters",))?;
        if !filters.is_truthy()? {
            continue;
        }
        for view_filter in filters.try_iter()? {
            let view_filter = view_filter?;
            if let Some(c) = condition_fieldname.as_deref().filter(|c| !c.is_empty()) {
                if !crate::links::py_eq(&view_filter.get_item(index(c)?)?, &condition_values)? {
                    continue;
                }
            }
            if crate::links::py_eq(&view_filter.get_item(field_ix)?, &old)? {
                view_filter.set_item(field_ix, &new)?;
                update = true;
            }
        }
    }
    if update {
        let doctype = user_setting.getattr("doctype")?;
        let user = user_setting.getattr("user")?;
        db(py)?.call_method1(
            "sql",
            (
                "update __UserSettings set data=%s where doctype=%s and user=%s",
                PyTuple::new(
                    py,
                    [
                        json.call_method1("dumps", (data,))?,
                        doctype.clone(),
                        user.clone(),
                    ],
                )?,
            ),
        )?;
        // clear that user settings from the redis cache
        let key = format!("{}::{}", doctype.str()?, user.str()?);
        crate::cache::hset(
            py,
            frappe_core::model::USER_SETTINGS_HASH,
            &key,
            &py.None().into_bound(py),
        )?;
    }
    Ok(())
}

pub(crate) fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add(
        "model_utils_get_fetch_values",
        wrap_pyfunction!(get_fetch_values, module)?,
    )?;
    module.add(
        "model_utils_set_default",
        wrap_pyfunction!(set_default, module)?,
    )?;
    module.add(
        "user_settings_get",
        wrap_pyfunction!(get_user_settings, module)?,
    )?;
    module.add(
        "user_settings_update",
        wrap_pyfunction!(update_user_settings, module)?,
    )?;
    module.add(
        "user_settings_sync",
        wrap_pyfunction!(sync_user_settings, module)?,
    )?;
    module.add(
        "user_settings_update_data",
        wrap_pyfunction!(update_user_settings_data, module)?,
    )?;
    Ok(())
}
