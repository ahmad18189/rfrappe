//! BOT-03 batch 6a: `frappe.defaults` (frappe:frappe/defaults.py): the values of `tabDefaultValue` by
//! parent (a user, `__default`, `__global`), read through stock's shared `defaults::{parent}` entries
//! (decision 0005, amendment of batch 1a) and written as DefaultValue documents.
//!
//! `python/frappe/defaults.py` keeps stock's names and signatures; each function is one call in here.
//! Where stock's functions call each other by their module names, the kernel looks the name up on the
//! module, so a replaced attribute is called as in stock.

use crate::desk_assign::{db, mattr, none};
use crate::qb::RunQuery;
use crate::utils::{cstr_obj, frappe, kw, local, pystr, s, R};
use pyo3::exceptions::PyException;
use pyo3::prelude::*;
use pyo3::types::{PyBool, PyDict, PyList, PyTuple};

const DEFAULTS: &str = "frappe.defaults";
const CACHE_MANAGER: &str = "frappe.cache_manager";

type Opt<'py> = Option<Bound<'py, PyAny>>;

/// A function of the module, called by its name.
fn call<'py>(py: Python<'py>, name: &str, args: &[&Bound<'py, PyAny>]) -> R<'py> {
    mattr(py, DEFAULTS, name)?.call1(PyTuple::new(py, args)?)
}

fn is_list(d: &Bound<'_, PyAny>) -> bool {
    d.is_instance_of::<PyList>() || d.is_instance_of::<PyTuple>()
}

/// `(isinstance(d, list | tuple) and d[0]) or d`.
fn first<'py>(d: &Bound<'py, PyAny>) -> R<'py> {
    if is_list(d) {
        let head = d.get_item(0)?;
        if head.is_truthy()? {
            return Ok(head);
        }
    }
    Ok(d.clone())
}

/// `user or frappe.session.user`.
fn or_session<'py>(py: Python<'py>, user: &Bound<'py, PyAny>) -> R<'py> {
    if user.is_truthy()? {
        Ok(user.clone())
    } else {
        local(py)?.getattr("session")?.getattr("user")
    }
}

fn scrubbed<'py>(py: Python<'py>, name: &str, key: &Bound<'py, PyAny>) -> R<'py> {
    frappe(py)?.getattr(name)?.call1((key,))
}

/// `get_defaults_for(parent)` (defaults.py:241-273): the client-cache key `defaults::{parent}`, else
/// the rows of `tabDefaultValue` by creation, through `frappe.qb`.
pub(crate) fn get_defaults_for<'py>(py: Python<'py>, parent: &Bound<'py, PyAny>) -> R<'py> {
    let key = format!("defaults::{}", pystr(parent)?);
    if let Some(v) = crate::cache::get_shared(py, &key)? {
        if !v.is_none() {
            return Ok(v);
        }
    }
    let table = mattr(py, "frappe.query_builder", "DocType")?.call1(("DefaultValue",))?;
    let res = frappe(py)?
        .getattr("qb")?
        .call_method1("from_", (&table,))?
        .call_method1("where", (equals(&table, "parent", parent)?,))?
        .call_method1(
            "select",
            (table.getattr("defkey")?, table.getattr("defvalue")?),
        )?
        .call_method1("orderby", ("creation",))?
        .run_query_with(Some(&kw(py, &[("as_dict", yes(py))])?))?;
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

fn yes(py: Python<'_>) -> Bound<'_, PyAny> {
    PyBool::new(py, true).to_owned().into_any()
}

/// `table.<field> == value`.
fn equals<'py>(table: &Bound<'py, PyAny>, field: &str, value: &Bound<'py, PyAny>) -> R<'py> {
    table
        .getattr(field)?
        .rich_compare(value, pyo3::basic::CompareOp::Eq)
}

/// `get_defaults(user=None)` (defaults.py:109-122).
pub(crate) fn get_defaults<'py>(py: Python<'py>, user: &Bound<'py, PyAny>) -> R<'py> {
    let global = call(py, "get_defaults_for", &[])?;
    let user = if user.is_truthy()? {
        user.clone()
    } else {
        match crate::utils::session_user(py)? {
            Some(u) => s(py, &u),
            None => s(py, "Guest"),
        }
    };
    if !user.is_truthy()? {
        return Ok(global);
    }
    let defaults = global.call_method0("copy")?;
    defaults.call_method1("update", (call(py, "get_defaults_for", &[&user])?,))?;
    defaults.call_method(
        "update",
        (),
        Some(&kw(py, &[("user", user.clone()), ("owner", user)])?),
    )?;
    Ok(defaults)
}

/// `is_a_user_permission_key(key)` (defaults.py:82-83).
fn is_a_user_permission_key<'py>(py: Python<'py>, key: &Bound<'py, PyAny>) -> PyResult<bool> {
    Ok(!key.contains(":")? && key.ne(scrubbed(py, "scrub", key)?)?)
}

/// `not_in_user_permission(key, value, user=None)` (defaults.py:86-97).
pub(crate) fn not_in_user_permission<'py>(
    py: Python<'py>,
    key: &Bound<'py, PyAny>,
    value: &Bound<'py, PyAny>,
    user: &Bound<'py, PyAny>,
) -> PyResult<bool> {
    let user = or_session(py, user)?;
    let perms = call(py, "get_user_permissions", &[&user])?
        .call_method1("get", (scrubbed(py, "unscrub", key)?,))?;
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

fn blocked<'py>(
    py: Python<'py>,
    key: &Bound<'py, PyAny>,
    value: &Bound<'py, PyAny>,
    user: &Bound<'py, PyAny>,
) -> PyResult<bool> {
    call(py, "not_in_user_permission", &[key, value, user])?.is_truthy()
}

/// `get_user_default(key, user=None)` (defaults.py:20-43).
#[pyfunction]
fn defaults_get_user_default<'py>(
    py: Python<'py>,
    key: Bound<'py, PyAny>,
    user: Bound<'py, PyAny>,
) -> R<'py> {
    let user_defaults = call(py, "get_defaults", &[&or_session(py, &user)?])?;
    let mut d = user_defaults.call_method1("get", (&key, none(py)))?;
    if call(py, "is_a_user_permission_key", &[&key])?.is_truthy()? {
        if d.is_truthy()? && is_list(&d) && d.len()? == 1 {
            // A User Permission's value counts only when it is the only one.
            d = d.get_item(0)?;
        } else {
            d = user_defaults.call_method1("get", (scrubbed(py, "scrub", &key)?, none(py)))?;
            let value = first(&d)?;
            if !value.is_truthy()? || blocked(py, &key, &value, &user)? {
                d = call(
                    py,
                    "get_user_permission_default",
                    &[&key, &user_defaults, &user],
                )?;
            }
        }
    } else {
        let value = first(&d)?;
        if !value.is_truthy()? || blocked(py, &key, &value, &user)? {
            let permitted = call(
                py,
                "get_user_permission_default",
                &[&scrubbed(py, "unscrub", &key)?, &user_defaults, &user],
            )?;
            if permitted.is_truthy()? {
                d = permitted;
            }
        }
    }
    let value = first(&d)?;
    if blocked(py, &key, &value, &user)? {
        return Ok(none(py));
    }
    Ok(value)
}

/// `get_user_permission_default(key, defaults, user=None)` (defaults.py:46-61).
#[pyfunction]
fn defaults_get_user_permission_default<'py>(
    py: Python<'py>,
    key: Bound<'py, PyAny>,
    defaults: Bound<'py, PyAny>,
    user: Bound<'py, PyAny>,
) -> R<'py> {
    let rows = call(py, "get_user_permissions", &[&user])?.call_method1("get", (&key,))?;
    let mut user_default = s(py, "");
    if !rows.is_truthy()? {
        return Ok(user_default);
    }
    for item in rows.try_iter()? {
        let doc = item?.call_method1("get", ("doc",))?;
        if defaults.call_method1("get", (&key,))?.eq(&doc)? {
            user_default = doc;
        }
    }
    for item in rows.try_iter()? {
        let item = item?;
        if item.call_method1("get", ("is_default",))?.is_truthy()? {
            user_default = item.call_method1("get", ("doc",))?;
            break;
        }
    }
    Ok(user_default)
}

/// `get_user_default_as_list(key, user=None)` (defaults.py:64-79; `:79` filters without `user`).
#[pyfunction]
fn defaults_get_user_default_as_list<'py>(
    py: Python<'py>,
    key: Bound<'py, PyAny>,
    user: Bound<'py, PyAny>,
) -> R<'py> {
    let user_defaults = call(py, "get_defaults", &[&or_session(py, &user)?])?;
    let mut d = user_defaults.call_method1("get", (&key, none(py)))?;
    if call(py, "is_a_user_permission_key", &[&key])?.is_truthy()? {
        if d.is_truthy()? && is_list(&d) && d.len()? == 1 {
            d = PyList::new(py, [d.get_item(0)?])?.into_any();
        } else {
            d = user_defaults.call_method1("get", (scrubbed(py, "scrub", &key)?, none(py)))?;
        }
    }
    if !is_list(&d) {
        d = PyList::new(py, [d])?.into_any();
    }
    let out = PyList::empty(py);
    for value in d.try_iter()? {
        let value = value?;
        if value.is_truthy()?
            && !call(py, "not_in_user_permission", &[&key, &value])?.is_truthy()?
        {
            out.append(value)?;
        }
    }
    Ok(out.into_any())
}

/// `get_global_default(key)` (defaults.py:140-147).
pub(crate) fn get_global_default<'py>(py: Python<'py>, key: &Bound<'py, PyAny>) -> R<'py> {
    let d = call(py, "get_defaults", &[])?.call_method1("get", (key, none(py)))?;
    let value = first(&d)?;
    if call(py, "not_in_user_permission", &[key, &value])?.is_truthy()? {
        return Ok(none(py));
    }
    Ok(value)
}

#[pyfunction]
fn defaults_get_global_default<'py>(py: Python<'py>, key: Bound<'py, PyAny>) -> R<'py> {
    get_global_default(py, &key)
}

#[pyfunction]
fn defaults_get_defaults<'py>(py: Python<'py>, user: Bound<'py, PyAny>) -> R<'py> {
    get_defaults(py, &user)
}

#[pyfunction]
fn defaults_get_defaults_for<'py>(py: Python<'py>, parent: Bound<'py, PyAny>) -> R<'py> {
    get_defaults_for(py, &parent)
}

#[pyfunction]
fn defaults_is_a_user_permission_key<'py>(
    py: Python<'py>,
    key: Bound<'py, PyAny>,
) -> PyResult<bool> {
    is_a_user_permission_key(py, &key)
}

#[pyfunction]
fn defaults_not_in_user_permission<'py>(
    py: Python<'py>,
    key: Bound<'py, PyAny>,
    value: Bound<'py, PyAny>,
    user: Bound<'py, PyAny>,
) -> PyResult<bool> {
    not_in_user_permission(py, &key, &value, &user)
}

/// `set_default(key, value, parent, parenttype="__default")` (defaults.py:153-182): the value's rows
/// are read with a lock and replaced by one, unless the first already holds the value.
#[pyfunction]
fn defaults_set_default<'py>(
    py: Python<'py>,
    key: Bound<'py, PyAny>,
    value: Bound<'py, PyAny>,
    parent: Bound<'py, PyAny>,
    parenttype: Bound<'py, PyAny>,
) -> PyResult<()> {
    let table = mattr(py, DEFAULTS, "DocType")?.call1(("DefaultValue",))?;
    let current = frappe(py)?
        .getattr("qb")?
        .call_method1("from_", (&table,))?
        .call_method1(
            "where",
            (equals(&table, "defkey", &key)?
                .call_method1("__and__", (equals(&table, "parent", &parent)?,))?,),
        )?
        .call_method1("select", (table.getattr("defvalue")?,))?
        .call_method0("for_update")?
        .run_query_with(Some(&kw(py, &[("as_dict", yes(py))])?))?;
    if current.is_truthy()? {
        let held = current.get_item(0)?.get_item("defvalue")?;
        if held.eq(cstr_obj(py, &value)?)? {
            return Ok(());
        }
        let filters = PyDict::new(py);
        filters.set_item("defkey", &key)?;
        filters.set_item("parent", &parent)?;
        db(py)?.call_method1("delete", ("DefaultValue", filters))?;
    } else if value.is_none() {
        return Ok(());
    }
    if value.is_none() {
        call(py, "_clear_cache", &[&parent])?;
    } else {
        call(py, "add_default", &[&key, &value, &parent, &parenttype])?;
    }
    if parent.is_truthy()? {
        call(py, "clear_defaults_cache", &[&parent])?;
    }
    Ok(())
}

/// `add_default(key, value, parent, parenttype=None)` (defaults.py:185-197).
#[pyfunction]
fn defaults_add_default<'py>(
    py: Python<'py>,
    key: Bound<'py, PyAny>,
    value: Bound<'py, PyAny>,
    parent: Bound<'py, PyAny>,
    parenttype: Bound<'py, PyAny>,
) -> PyResult<()> {
    let row = PyDict::new(py);
    row.set_item("doctype", "DefaultValue")?;
    row.set_item("parent", &parent)?;
    if parenttype.is_truthy()? {
        row.set_item("parenttype", parenttype)?;
    } else {
        row.set_item("parenttype", "__default")?;
    }
    row.set_item("parentfield", "system_defaults")?;
    row.set_item("defkey", key)?;
    row.set_item("defvalue", value)?;
    frappe(py)?.getattr("get_doc")?.call1((row,))?.call_method(
        "insert",
        (),
        Some(&kw(py, &[("ignore_permissions", yes(py))])?),
    )?;
    call(py, "_clear_cache", &[&parent])?;
    Ok(())
}

/// `clear_default(key, value, parent, name, parenttype)` (defaults.py:200-238). The caches go first, so
/// a call without a filter clears them before it raises.
#[pyfunction]
fn defaults_clear_default<'py>(
    py: Python<'py>,
    key: Bound<'py, PyAny>,
    value: Bound<'py, PyAny>,
    parent: Bound<'py, PyAny>,
    name: Bound<'py, PyAny>,
    parenttype: Bound<'py, PyAny>,
) -> PyResult<()> {
    let filters = PyDict::new(py);
    if name.is_truthy()? {
        filters.set_item("name", name)?;
    } else {
        for (field, given) in [
            ("defkey", &key),
            ("defvalue", &value),
            ("parent", &parent),
            ("parenttype", &parenttype),
        ] {
            if given.is_truthy()? {
                filters.set_item(field, given)?;
            }
        }
    }
    if parent.is_truthy()? {
        call(py, "clear_defaults_cache", &[&parent])?;
    } else {
        call(py, "clear_defaults_cache", &[&s(py, "__default")])?;
        call(py, "clear_defaults_cache", &[&s(py, "__global")])?;
    }
    if filters.is_empty() {
        return Err(PyException::new_err("[clear_default] No key specified."));
    }
    db(py)?.call_method1("delete", ("DefaultValue", filters))?;
    call(py, "_clear_cache", &[&parent])?;
    Ok(())
}

/// `_clear_cache(parent)` (defaults.py:276-279): the user's caches, or everything for the two parents
/// that are no user (and for none).
#[pyfunction]
fn defaults_clear_cache<'py>(py: Python<'py>, parent: Bound<'py, PyAny>) -> PyResult<()> {
    let f = frappe(py)?;
    if f.getattr("flags")?.getattr("in_install")?.is_truthy()? {
        return Ok(());
    }
    let common = mattr(py, DEFAULTS, "common_default_keys")?;
    let user = if common.contains(&parent)? {
        none(py)
    } else {
        parent
    };
    f.getattr("clear_cache")?
        .call((), Some(&kw(py, &[("user", user)])?))?;
    Ok(())
}

/// The `parent` argument of `frappe.db.set_default` and `add_default`: left out, it is "__default"; None
/// is a value of its own.
pub(crate) enum Parent<'py> {
    Default,
    Given(Bound<'py, PyAny>),
}

impl<'a, 'py> FromPyObject<'a, 'py> for Parent<'py> {
    type Error = PyErr;

    fn extract(obj: Borrowed<'a, 'py, PyAny>) -> PyResult<Self> {
        Ok(Self::Given(obj.to_owned()))
    }
}

/// `frappe.db.set_default` and `frappe.db.add_default` (frappe:frappe/database/database.py:1166-1174):
/// the module's function of the same name.
pub(crate) fn through_db<'py>(
    py: Python<'py>,
    name: &str,
    key: Bound<'py, PyAny>,
    val: Bound<'py, PyAny>,
    parent: Parent<'py>,
    parenttype: Opt<'py>,
) -> PyResult<()> {
    let parent = match parent {
        Parent::Default => s(py, "__default"),
        Parent::Given(p) => p,
    };
    let parenttype = parenttype.unwrap_or_else(|| none(py));
    call(py, name, &[&key, &val, &parent, &parenttype])?;
    Ok(())
}

/// `clear_defaults_cache()` for every user (frappe:frappe/cache_manager.py:128-129).
#[pyfunction]
fn cache_clear_defaults_cache_of_all(py: Python<'_>) -> PyResult<()> {
    let installing = frappe(py)?.getattr("flags")?.getattr("in_install")?;
    if installing.ne("frappe")? {
        crate::cache::delete_shared_keys(py, "defaults::*")?;
    }
    Ok(())
}

/// `clear_doctype_map(doctype, name="*")` (frappe:frappe/cache_manager.py:222-223), by the key
/// `get_doctype_map_key` gives.
#[pyfunction]
fn cache_clear_doctype_map<'py>(
    py: Python<'py>,
    doctype: Bound<'py, PyAny>,
    name: Bound<'py, PyAny>,
) -> PyResult<()> {
    let key = mattr(py, CACHE_MANAGER, "get_doctype_map_key")?.call1((doctype, name))?;
    crate::cache::delete_shared_keys(py, &key.extract::<String>()?)
}

pub(crate) fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(defaults_get_user_default, m)?)?;
    m.add_function(wrap_pyfunction!(defaults_get_user_permission_default, m)?)?;
    m.add_function(wrap_pyfunction!(defaults_get_user_default_as_list, m)?)?;
    m.add_function(wrap_pyfunction!(defaults_get_global_default, m)?)?;
    m.add_function(wrap_pyfunction!(defaults_get_defaults, m)?)?;
    m.add_function(wrap_pyfunction!(defaults_get_defaults_for, m)?)?;
    m.add_function(wrap_pyfunction!(defaults_is_a_user_permission_key, m)?)?;
    m.add_function(wrap_pyfunction!(defaults_not_in_user_permission, m)?)?;
    m.add_function(wrap_pyfunction!(defaults_set_default, m)?)?;
    m.add_function(wrap_pyfunction!(defaults_add_default, m)?)?;
    m.add_function(wrap_pyfunction!(defaults_clear_default, m)?)?;
    m.add_function(wrap_pyfunction!(defaults_clear_cache, m)?)?;
    m.add_function(wrap_pyfunction!(cache_clear_defaults_cache_of_all, m)?)?;
    m.add_function(wrap_pyfunction!(cache_clear_doctype_map, m)?)?;
    Ok(())
}
