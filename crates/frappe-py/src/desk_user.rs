//! `frappe.get_user()` (`frappe.utils.user.UserPermissions`, frappe:frappe/utils/user.py:20-219)
//! as far as the notification counts read it (`get_can_read`), with the domain and module
//! lookups it needs (`get_active_domains`, `get_active_modules`, frappe:frappe/core/doctype/
//! domain_settings/domain_settings.py:76-105) and `frappe.share.get_shared_doctypes`
//! (frappe:frappe/share.py:217-228); `frappe.is_setup_complete`; the notification counts
//! (`get_notifications`, `clear_notifications`, frappe:frappe/desk/notifications.py:20-154);
//! `frappe.client.get_list` (frappe:frappe/client.py:26-75). BOT-03 batch 5a.
//!
//! Shared Redis keys read and written here, in stock's names and formats (decision 0005,
//! amendment of the batch): `user_doc` (hash, field the user), `active_domains`,
//! `active_modules`, `notification_count:{group}` (hash, field the user).

use crate::desk::{get, int, none, not_built};
use crate::imports::Modules;
use crate::qb::RunQuery;
use crate::utils::{frappe, kw, s, R};
use frappe_core::desk::LISTS;
use pyo3::prelude::*;
use pyo3::types::{PyBool, PyDict, PyList, PySet, PyTuple};

fn b(py: Python<'_>, v: bool) -> Bound<'_, PyAny> {
    PyBool::new(py, v).to_owned().into_any()
}

/// `get_active_domains()` (domain_settings.py:76-91), through the `active_domains` key.
#[pyfunction]
pub(crate) fn domain_settings_get_active_domains(py: Python<'_>) -> R<'_> {
    crate::cache::get_value_or(py, "active_domains", || {
        let filters = PyDict::new(py);
        filters.set_item("parent", "Domain Settings")?;
        let rows = frappe(py)?.getattr("get_all")?.call(
            ("Has Domain",),
            Some(&kw(
                py,
                &[
                    ("filters", filters.into_any()),
                    ("fields", PyList::new(py, ["domain"])?.into_any()),
                    ("distinct", b(py, true)),
                ],
            )?),
        )?;
        let out = PyList::empty(py);
        for row in rows.try_iter()? {
            out.append(row?.call_method1("get", ("domain",))?)?;
        }
        out.append("")?;
        Ok(out.into_any())
    })
}

/// `get_active_modules()` (domain_settings.py:94-105), through the `active_modules` key.
#[pyfunction]
pub(crate) fn domain_settings_get_active_modules(py: Python<'_>) -> R<'_> {
    crate::cache::get_value_or(py, "active_modules", || {
        let active_domains = domain_settings_get_active_domains(py)?;
        let rows = frappe(py)?.getattr("get_all")?.call(
            ("Module Def",),
            Some(&kw(
                py,
                &[(
                    "fields",
                    PyList::new(py, ["name", "restrict_to_domain"])?.into_any(),
                )],
            )?),
        )?;
        let out = PyList::empty(py);
        for m in rows.try_iter()? {
            let m = m?;
            let rtd = m.getattr("restrict_to_domain")?;
            if !rtd.is_truthy()? || active_domains.contains(&rtd)? {
                out.append(m.getattr("name")?)?;
            }
        }
        Ok(out.into_any())
    })
}

/// The `==` operator, which PyPika overloads into a criterion.
fn eq_op<'py>(a: &Bound<'py, PyAny>, other: impl IntoPyObject<'py>) -> R<'py> {
    a.rich_compare(other, pyo3::basic::CompareOp::Eq)
}

/// `get_shared_doctypes(user=None)` (frappe:frappe/share.py:217-228).
#[pyfunction]
#[pyo3(signature = (user=None))]
pub(crate) fn share_get_shared_doctypes<'py>(
    py: Python<'py>,
    user: Option<Bound<'py, PyAny>>,
) -> R<'py> {
    let f = frappe(py)?;
    let user = match user {
        Some(u) if u.is_truthy()? => u,
        _ => f.getattr("session")?.getattr("user")?,
    };
    let qb = f.getattr("qb")?;
    let table = qb.call_method1("DocType", ("DocShare",))?;
    let cond = eq_op(&table.getattr("user")?, &user)?
        .call_method1("__or__", (eq_op(&table.getattr("everyone")?, 1)?,))?;
    let query = qb
        .call_method1("from_", (&table,))?
        .call_method1("where", (cond,))?
        .call_method1("select", (table.getattr("share_doctype")?,))?
        .call_method0("distinct")?;
    query.run_query_with(Some(&kw(py, &[("pluck", b(py, true))])?))
}

/// `is_setup_complete()` (frappe:frappe/__init__.py:1560-1575) without its `request_cache`,
/// which stays on the Python function.
#[pyfunction]
fn is_setup_complete(py: Python<'_>) -> PyResult<bool> {
    let f = frappe(py)?;
    if !f
        .getattr("db")?
        .call_method1("table_exists", ("Installed Application",))?
        .is_truthy()?
    {
        return Ok(false);
    }
    let filters = PyDict::new(py);
    filters.set_item(
        "app_name",
        PyTuple::new(
            py,
            [
                s(py, "in"),
                PyList::new(py, ["frappe", "erpnext"])?.into_any(),
            ],
        )?,
    )?;
    let flags = f.getattr("get_all")?.call(
        ("Installed Application", filters),
        Some(&kw(py, &[("pluck", s(py, "is_setup_complete"))])?),
    )?;
    py.module("builtins")?
        .getattr("all")?
        .call1((flags,))?
        .is_truthy()
}

// ---- UserPermissions -----------------------------------------------------------------------

/// `UserPermissions.__init__(name="")` with `setup_user` (user.py:25-66).
#[pyfunction]
#[pyo3(signature = (slf, name=None))]
fn user_perms_init<'py>(
    py: Python<'py>,
    slf: Bound<'py, PyAny>,
    name: Option<Bound<'py, PyAny>>,
) -> PyResult<()> {
    let f = frappe(py)?;
    slf.setattr("defaults", none(py))?;
    let name = match name {
        Some(n) if n.is_truthy()? => n,
        _ => f.getattr("session")?.call_method1("get", ("user",))?,
    };
    slf.setattr("name", &name)?;
    slf.setattr("roles", PyList::empty(py))?;
    for list in LISTS {
        slf.setattr(list, PyList::empty(py))?;
    }
    // setup_user (:49-66)
    if f.getattr("flags")?.getattr("in_install_db")?.is_truthy()?
        || f.getattr("in_test")?.is_truthy()?
    {
        return Ok(());
    }
    if name.is_none() {
        return Ok(());
    }
    let key: String = name.str()?.to_string();
    let user_doc = match crate::cache::hget(py, "user_doc", &key)? {
        Some(v) => v,
        None => {
            let v = match f.getattr("get_doc")?.call1(("User", &name)) {
                Ok(d) => d.call_method0("as_dict")?,
                Err(e) if e.is_instance(py, &f.getattr("DoesNotExistError")?) => none(py),
                Err(e) => {
                    let missing = f
                        .getattr("db")?
                        .call_method1("is_table_missing", (e.value(py),))?;
                    if !missing.is_truthy()? {
                        return Err(e);
                    }
                    none(py)
                }
            };
            crate::cache::hset(py, "user_doc", &key, &v)?;
            v
        }
    };
    if user_doc.is_truthy()? {
        slf.setattr("doc", f.getattr("get_doc")?.call1((user_doc,))?)?;
    }
    Ok(())
}

/// `get_roles()` (user.py:68-72).
#[pyfunction]
fn user_perms_get_roles<'py>(py: Python<'py>, slf: Bound<'py, PyAny>) -> R<'py> {
    if !slf.getattr("roles")?.is_truthy()? {
        let roles = py
            .module("frappe.permissions")?
            .getattr("get_roles")?
            .call1((slf.getattr("name")?,))?;
        slf.setattr("roles", roles)?;
    }
    slf.getattr("roles")
}

fn append(slf: &Bound<'_, PyAny>, list: &str, item: &Bound<'_, PyAny>) -> PyResult<()> {
    slf.getattr(list)?.call_method1("append", (item,))?;
    Ok(())
}

/// `build_permissions()` with `build_doctype_map` and `build_perm_map` (user.py:74-202).
#[pyfunction]
fn user_perms_build_permissions(py: Python<'_>, slf: Bound<'_, PyAny>) -> PyResult<()> {
    let f = frappe(py)?;
    let perms = py.module("frappe.permissions")?;
    // build_doctype_map
    let doctype_map = PyDict::new(py);
    let active_domains = f.getattr("get_active_domains")?.call0()?;
    let all_doctypes = f.getattr("get_all")?.call(
        ("DocType",),
        Some(&kw(
            py,
            &[(
                "fields",
                PyList::new(
                    py,
                    [
                        "name",
                        "in_create",
                        "module",
                        "istable",
                        "issingle",
                        "read_only",
                        "restrict_to_domain",
                    ],
                )?
                .into_any(),
            )],
        )?),
    )?;
    for dt in all_doctypes.try_iter()? {
        let dt = dt?;
        let rtd = dt.getattr("restrict_to_domain")?;
        if !rtd.is_truthy()? || active_domains.contains(&rtd)? {
            doctype_map.set_item(dt.get_item("name")?, &dt)?;
        }
    }
    slf.setattr("doctype_map", &doctype_map)?;
    // build_perm_map
    let perm_map = PyDict::new(py);
    let get_rights = perms.getattr("get_rights")?;
    for r in perms.getattr("get_valid_perms")?.call0()?.try_iter()? {
        let r = r?;
        let dt = r.get_item("parent")?;
        if !perm_map.contains(&dt)? {
            perm_map.set_item(&dt, PyDict::new(py))?;
        }
        let slot = perm_map.as_any().get_item(&dt)?;
        for k in get_rights.call1((&dt,))?.try_iter()? {
            let k = k?;
            if !slot.call_method1("get", (&k,))?.is_truthy()? {
                slot.set_item(&k, r.call_method1("get", (&k,))?)?;
            }
        }
    }
    slf.setattr("perm_map", &perm_map)?;
    // build_permissions
    let user_shared = py
        .module("frappe.share")?
        .getattr("get_shared_doctypes")?
        .call0()?;
    let no_list_view_link = PyList::empty(py);
    let active_modules = py
        .module("frappe.core.doctype.domain_settings.domain_settings")?
        .getattr("get_active_modules")?
        .call0()?;
    let active_modules = if active_modules.is_truthy()? {
        active_modules
    } else {
        PyList::empty(py).into_any()
    };
    let is_admin = f.getattr("session")?.getattr("user")?.eq("Administrator")?;
    let permitted_modules = slf.getattr("permitted_modules")?;
    let allow_modules = slf.getattr("allow_modules")?;
    for dt in doctype_map.keys().iter() {
        let dtp = doctype_map.as_any().get_item(&dt)?;
        let p = match perm_map.get_item(&dt)? {
            Some(p) => p,
            None => PyDict::new(py).into_any(),
        };
        let pg = |k: &str| -> PyResult<bool> { p.call_method1("get", (k,))?.is_truthy() };
        let dg = |k: &str| dtp.call_method1("get", (k,));
        if !pg("read")? && user_shared.contains(&dt)? {
            p.set_item("read", 1)?;
        }
        if pg("select")? {
            append(&slf, "can_select", &dt)?;
        }
        if !dg("istable")?.is_truthy()? {
            if pg("create")? && !dg("issingle")?.is_truthy()? {
                if dg("in_create")?.is_truthy()? {
                    append(&slf, "in_create", &dt)?;
                } else {
                    append(&slf, "can_create", &dt)?;
                }
            } else if pg("write")? {
                append(&slf, "can_write", &dt)?;
            } else if pg("read")? {
                if dg("read_only")?.is_truthy()? {
                    append(&slf, "all_read", &dt)?;
                    no_list_view_link.append(&dt)?;
                } else {
                    append(&slf, "can_read", &dt)?;
                    let module = dtp.get_item("module")?;
                    if !permitted_modules.contains(&module)? {
                        permitted_modules.call_method1("append", (module,))?;
                    }
                }
            }
        }
        if pg("submit")?
            && f.getattr("get_meta")?
                .call1((&dt,))?
                .getattr("is_submittable")?
                .is_truthy()?
        {
            append(&slf, "can_submit", &dt)?;
        }
        if pg("cancel")? {
            append(&slf, "can_cancel", &dt)?;
        }
        if pg("delete")? {
            append(&slf, "can_delete", &dt)?;
        }
        if pg("read")? || pg("write")? || pg("create")? {
            if pg("report")? {
                append(&slf, "can_get_report", &dt)?;
            }
            for key in ["import", "print", "email"] {
                if pg(key)? {
                    append(&slf, &format!("can_{key}"), &dt)?;
                }
            }
            if !dg("istable")?.is_truthy()? {
                if is_admin || (!dg("issingle")?.is_truthy()? && !dg("read_only")?.is_truthy()?) {
                    append(&slf, "can_search", &dt)?;
                }
                let module = dg("module")?;
                if !allow_modules.contains(&module)?
                    && !(active_modules.is_truthy()? && !active_modules.contains(&module)?)
                {
                    allow_modules.call_method1("append", (module,))?;
                }
            }
            if pg("export")? {
                append(&slf, "can_export", &dt)?;
            }
        }
    }
    let can_write = slf.getattr("can_write")?;
    can_write.call_method1("__iadd__", (slf.getattr("can_create")?,))?;
    can_write.call_method1("__iadd__", (slf.getattr("in_create")?,))?;
    slf.getattr("can_read")?
        .call_method1("__iadd__", (&can_write,))?;
    let filters = PyDict::new(py);
    filters.set_item("user", slf.getattr("name")?)?;
    filters.set_item("read", 1)?;
    let shared = f.getattr("get_all")?.call(
        ("DocShare", filters),
        Some(&kw(
            py,
            &[("distinct", b(py, true)), ("pluck", s(py, "share_doctype"))],
        )?),
    )?;
    slf.setattr("shared", &shared)?;
    let joined = slf.getattr("can_read")?.add(&shared)?;
    let set = PySet::empty(py)?;
    for item in joined.try_iter()? {
        set.add(item?)?;
    }
    slf.setattr("can_read", PyList::new(py, set.iter())?)?;
    slf.getattr("all_read")?
        .call_method1("__iadd__", (slf.getattr("can_read")?,))?;
    let can_read = slf.getattr("can_read")?;
    for dt in no_list_view_link.iter() {
        if can_read.contains(&dt)? {
            can_read.call_method1("remove", (dt,))?;
        }
    }
    if user_perms_get_roles(py, slf.clone())?.contains("System Manager")? {
        let get_all = f.getattr("get_all")?;
        let filt = PyDict::new(py);
        filt.set_item("allow_import", 1)?;
        let can_import = slf.getattr("can_import")?;
        can_import.call_method1(
            "__iadd__",
            (get_all.call(
                ("DocType", filt),
                Some(&kw(py, &[("pluck", s(py, "name"))])?),
            )?,),
        )?;
        let filt = PyDict::new(py);
        filt.set_item("property", "allow_import")?;
        filt.set_item("value", "1")?;
        can_import.call_method1(
            "__iadd__",
            (get_all.call(
                ("Property Setter",),
                Some(&kw(
                    py,
                    &[("pluck", s(py, "doc_type")), ("filters", filt.into_any())],
                )?),
            )?,),
        )?;
    }
    Ok(())
}

/// `get_can_read()` (user.py:215-219).
#[pyfunction]
fn user_perms_get_can_read<'py>(py: Python<'py>, slf: Bound<'py, PyAny>) -> R<'py> {
    if !slf.getattr("can_read")?.is_truthy()? {
        user_perms_build_permissions(py, slf.clone())?;
    }
    slf.getattr("can_read")
}

/// `frappe.get_user()` (frappe:frappe/__init__.py:397-402).
fn get_user(py: Python<'_>) -> R<'_> {
    frappe(py)?.getattr("get_user")?.call0()
}

// ---- frappe.desk.notifications -------------------------------------------------------------

/// `clear_notifications(user=None)` (notifications.py:139-154).
#[pyfunction]
#[pyo3(signature = (user=None))]
fn notifications_clear_notifications(
    py: Python<'_>,
    user: Option<Bound<'_, PyAny>>,
) -> PyResult<()> {
    let f = frappe(py)?;
    if f.getattr("flags")?.getattr("in_install")?.is_truthy()? {
        return Ok(());
    }
    let config = crate::notifications::get_notification_config(py)?;
    if !config.is_truthy()? {
        return Ok(());
    }
    let mut groups = Vec::new();
    for key in ["for_doctype", "for_module"] {
        let part = get(&config, key)?;
        if part.is_truthy()? {
            for g in part.try_iter()? {
                groups.push(format!("notification_count:{}", g?.str()?));
            }
        }
    }
    match user {
        Some(u) if u.is_truthy()? => crate::cache::hdel_names(py, &groups, &u.str()?.to_string()),
        _ => crate::cache::delete_values(py, &groups),
    }
}

fn mysql_retry_code(e: &Bound<'_, PyAny>) -> PyResult<bool> {
    let first = e.getattr("args")?.get_item(0)?;
    Ok(first.eq(1412)? || first.eq(1684)?)
}

/// `get_notifications_for_doctypes(config, notification_count)` (notifications.py:51-86).
fn notifications_for_doctypes<'py>(
    py: Python<'py>,
    config: &Bound<'py, PyAny>,
    notification_count: &Bound<'py, PyDict>,
) -> PyResult<Bound<'py, PyDict>> {
    let f = frappe(py)?;
    let can_read = get_user(py)?.call_method0("get_can_read")?;
    let out = PyDict::new(py);
    let for_doctype = config.getattr("for_doctype")?;
    let user = f.getattr("session")?.getattr("user")?;
    for d in for_doctype.try_iter()? {
        let d = d?;
        if !can_read.contains(&d)? {
            continue;
        }
        let condition = for_doctype.get_item(&d)?;
        if let Some(c) = notification_count.get_item(&d)? {
            out.set_item(&d, c)?;
            continue;
        }
        let result = if condition.is_instance_of::<PyDict>() {
            let field = PyDict::new(py);
            field.set_item("COUNT", "*")?;
            field.set_item("as", "count")?;
            f.getattr("get_list")?
                .call(
                    (&d,),
                    Some(&kw(
                        py,
                        &[
                            ("fields", PyList::new(py, [field])?.into_any()),
                            ("filters", condition.clone()),
                            ("ignore_ifnull", b(py, true)),
                        ],
                    )?),
                )
                .and_then(|rows| rows.get_item(0)?.getattr("count"))
        } else {
            f.getattr("get_attr")?
                .call1((&condition,))
                .and_then(|func| func.call0())
        };
        match result {
            Ok(result) => {
                out.set_item(&d, &result)?;
                if !user.is_none() {
                    let name = format!("notification_count:{}", d.str()?);
                    crate::cache::hset(py, &name, &user.str()?.to_string(), &result)?;
                }
            }
            Err(e) if e.is_instance(py, &f.getattr("PermissionError")?) => {
                f.getattr("clear_messages")?.call0()?;
            }
            Err(e) if e.is_instance_of::<pyo3::exceptions::PyException>(py) => {
                let v = e.value(py);
                if v.getattr("args")?.is_truthy()? && !mysql_retry_code(v.as_any())? {
                    return Err(e);
                }
            }
            Err(e) => return Err(e),
        }
    }
    Ok(out)
}

/// `get_notifications_for_targets(config, notification_percent)` (notifications.py:89-136).
fn notifications_for_targets<'py>(
    py: Python<'py>,
    config: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyDict>> {
    let f = frappe(py)?;
    let can_read = get_user(py)?.call_method0("get_can_read")?;
    let out = PyDict::new(py);
    let targets = config.getattr("targets")?;
    for doctype in targets.try_iter()? {
        let doctype = doctype?;
        if !can_read.contains(&doctype)? {
            continue;
        }
        let slot = PyDict::new(py);
        out.set_item(&doctype, &slot)?;
        let d = targets.get_item(&doctype)?;
        let condition = d.get_item("filters")?;
        let target_field = d.get_item("target_field")?;
        let value_field = d.get_item("value_field")?;
        if !condition.is_instance_of::<PyDict>() {
            // stock's `else` branch then reads `doc_list`, which was never bound (:111-129)
            return Err(pyo3::exceptions::PyUnboundLocalError::new_err(
                "cannot access local variable 'doc_list' where it is not associated with a value",
            ));
        }
        let listed = f.getattr("get_list")?.call(
            (&doctype,),
            Some(&kw(
                py,
                &[
                    (
                        "fields",
                        PyList::new(
                            py,
                            [s(py, "name"), target_field.clone(), value_field.clone()],
                        )?
                        .into_any(),
                    ),
                    ("filters", condition),
                    ("limit_page_length", int(py, 100)),
                    ("ignore_ifnull", b(py, true)),
                ],
            )?),
        );
        match listed {
            Ok(doc_list) => {
                for doc in doc_list.try_iter()? {
                    let doc = doc?;
                    let value = doc.get_item(&value_field)?;
                    let target = doc.get_item(&target_field)?;
                    let pct = if value.lt(&target)? {
                        value.div(&target)?.mul(100)?
                    } else {
                        int(py, 100)
                    };
                    slot.set_item(doc.getattr("name")?, pct)?;
                }
            }
            Err(e) if e.is_instance(py, &f.getattr("PermissionError")?) => {
                f.getattr("clear_messages")?.call0()?;
            }
            Err(e) if e.is_instance_of::<pyo3::exceptions::PyException>(py) => {
                if !mysql_retry_code(e.value(py).as_any())? {
                    return Err(e);
                }
            }
            Err(e) => return Err(e),
        }
    }
    Ok(out)
}

/// `get_notifications()` (notifications.py:20-48), under `read_only` in the Python layer.
#[pyfunction]
fn notifications_get_notifications(py: Python<'_>) -> PyResult<Bound<'_, PyDict>> {
    let f = frappe(py)?;
    let out = PyDict::new(py);
    out.set_item("open_count_doctype", PyDict::new(py))?;
    out.set_item("targets", PyDict::new(py))?;
    if f.getattr("flags")?.getattr("in_install")?.is_truthy()?
        || !f.getattr("is_setup_complete")?.call0()?.is_truthy()?
    {
        return Ok(out);
    }
    let config = crate::notifications::get_notification_config(py)?;
    if !config.is_truthy()? {
        return Ok(out);
    }
    let groups = PyList::empty(py);
    for key in ["for_doctype", "for_module"] {
        for g in get(&config, key)?.try_iter()? {
            groups.append(g?)?;
        }
    }
    let notification_count = PyDict::new(py);
    let user = f.getattr("session")?.getattr("user")?;
    if user.is_truthy()? {
        let user = user.str()?.to_string();
        for name in groups.iter() {
            let key = format!("notification_count:{}", name.str()?);
            if let Some(count) = crate::cache::hget(py, &key, &user)? {
                if !count.is_none() {
                    notification_count.set_item(&name, count)?;
                }
            }
        }
    }
    out.set_item(
        "open_count_doctype",
        notifications_for_doctypes(py, &config, &notification_count)?,
    )?;
    out.set_item("targets", notifications_for_targets(py, &config)?)?;
    Ok(out)
}

// ---- frappe.client.get_list (frappe:frappe/client.py:26-75) --------------------------------

#[pyfunction]
#[pyo3(signature = (doctype, fields=None, filters=None, group_by=None, order_by=None,
    limit_start=None, limit_page_length=None, parent=None, debug=None, as_dict=None,
    or_filters=None, expand=None))]
#[allow(clippy::too_many_arguments)]
fn client_get_list<'py>(
    py: Python<'py>,
    doctype: Bound<'py, PyAny>,
    fields: Option<Bound<'py, PyAny>>,
    filters: Option<Bound<'py, PyAny>>,
    group_by: Option<Bound<'py, PyAny>>,
    order_by: Option<Bound<'py, PyAny>>,
    limit_start: Option<Bound<'py, PyAny>>,
    limit_page_length: Option<Bound<'py, PyAny>>,
    parent: Option<Bound<'py, PyAny>>,
    debug: Option<Bound<'py, PyAny>>,
    as_dict: Option<Bound<'py, PyAny>>,
    or_filters: Option<Bound<'py, PyAny>>,
    expand: Option<Bound<'py, PyAny>>,
) -> R<'py> {
    let f = frappe(py)?;
    let o = |v: Option<Bound<'py, PyAny>>| v.unwrap_or_else(|| none(py));
    let as_dict = as_dict.unwrap_or_else(|| b(py, true));
    let limit_page_length = match limit_page_length {
        Some(l) => l,
        None => int(py, 20),
    };
    let args = f.getattr("_dict")?.call(
        (),
        Some(&kw(
            py,
            &[
                ("doctype", doctype.clone()),
                ("parent_doctype", o(parent)),
                ("fields", o(fields)),
                ("filters", o(filters)),
                ("or_filters", o(or_filters)),
                ("group_by", o(group_by)),
                ("order_by", o(order_by)),
                ("limit_start", o(limit_start)),
                ("limit_page_length", limit_page_length),
                ("debug", debug.unwrap_or_else(|| b(py, false))),
                ("as_list", b(py, !as_dict.is_truthy()?)),
            ],
        )?),
    )?;
    crate::desk::validate_args(py, &args)?;
    let kwargs = args.cast_into::<PyDict>()?;
    let list = f.getattr("get_list")?.call((), Some(&kwargs))?;
    match &expand {
        Some(e) if e.is_truthy()? => Err(not_built(
            "frappe.client.get_list with expand (attach_expanded_links, frappe:frappe/client.py:67-73)",
        )),
        _ => Ok(list),
    }
}

pub(crate) fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_function(wrap_pyfunction!(
        domain_settings_get_active_domains,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        domain_settings_get_active_modules,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(share_get_shared_doctypes, module)?)?;
    module.add_function(wrap_pyfunction!(is_setup_complete, module)?)?;
    module.add_function(wrap_pyfunction!(user_perms_init, module)?)?;
    module.add_function(wrap_pyfunction!(user_perms_get_roles, module)?)?;
    module.add_function(wrap_pyfunction!(user_perms_build_permissions, module)?)?;
    module.add_function(wrap_pyfunction!(user_perms_get_can_read, module)?)?;
    module.add_function(wrap_pyfunction!(notifications_clear_notifications, module)?)?;
    module.add_function(wrap_pyfunction!(notifications_get_notifications, module)?)?;
    module.add_function(wrap_pyfunction!(client_get_list, module)?)?;
    Ok(())
}
