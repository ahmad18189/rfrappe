//! `frappe.desk.doctype.event.event.get_events` (frappe:frappe/desk/doctype/event/event.py:342-525),
//! which Frappe's own notification config counts today's events with
//! (`frappe.core.notifications.get_todays_events`, frappe:frappe/core/notifications.py:37-44), and
//! `get_things_todo` (:19-34) beside it; `frappe.only_for` (frappe:frappe/__init__.py:569-592) and
//! User's `user_query` (frappe:frappe/core/doctype/user/user.py:1454-1485). BOT-03 batch 5a.

use crate::desk::{int, none};
use crate::imports::Modules;
use crate::utils::{frappe, kw, s, R};
use frappe_core::desk::{events_sql, WEEKDAYS};
use pyo3::prelude::*;
use pyo3::types::{PyBool, PyDict, PyList, PySet, PyString, PyTuple};

/// `only_for(roles, message=False)` (frappe:frappe/__init__.py:569-592).
#[pyfunction]
#[pyo3(signature = (roles, message=false))]
pub(crate) fn only_for(py: Python<'_>, roles: Bound<'_, PyAny>, message: bool) -> PyResult<()> {
    let f = frappe(py)?;
    if f.getattr("local")?
        .getattr("session")?
        .getattr("user")?
        .eq("Administrator")?
    {
        return Ok(());
    }
    let roles = if roles.is_instance_of::<PyString>() {
        PyTuple::new(py, [roles])?.into_any()
    } else {
        roles
    };
    let mine = py
        .module("frappe.permissions")?
        .getattr("get_roles")?
        .call0()?;
    let set = PySet::new(py, roles.try_iter()?.collect::<PyResult<Vec<_>>>()?)?;
    if !set.call_method1("isdisjoint", (mine,))?.is_truthy()? {
        return Ok(());
    }
    if !message {
        return Err(PyErr::from_value(f.getattr("PermissionError")?));
    }
    let tr = f.getattr("_")?;
    let bold = f.getattr("bold")?;
    let names = PyList::empty(py);
    for role in roles.try_iter()? {
        names.append(bold.call1((tr.call1((role?,))?,))?)?;
    }
    let msg = tr
        .call1(("This action is only allowed for {}",))?
        .call_method1("format", (s(py, ", ").call_method1("join", (names,))?,))?;
    f.getattr("throw")?.call1((
        msg,
        f.getattr("PermissionError")?,
        tr.call1(("Not Permitted",))?,
    ))?;
    Ok(())
}

fn utils<'py>(py: Python<'py>, name: &str) -> R<'py> {
    py.module("frappe.utils")?.getattr(name)
}

/// `resolve_event(e, target_date, repeat_till)` (event.py:434-461).
#[allow(clippy::too_many_arguments)]
fn resolve_event<'py>(
    py: Python<'py>,
    e: &Bound<'py, PyAny>,
    target_date: &Bound<'py, PyAny>,
    repeat_till: &Bound<'py, PyAny>,
    start: &Bound<'py, PyAny>,
    end: &Bound<'py, PyAny>,
    resolved: &Bound<'py, PyList>,
) -> PyResult<()> {
    let weekday: usize = target_date.call_method0("weekday")?.extract()?;
    if e.getattr("repeat_on")?.eq("Weekly")? && !e.get_item(WEEKDAYS[weekday])?.is_truthy()? {
        return Ok(());
    }
    let starts_on = e.getattr("starts_on")?;
    if !(starts_on.call_method0("date")?.le(target_date)?
        && target_date.ge(start)?
        && target_date.le(end)?
        && target_date.le(repeat_till)?)
    {
        return Ok(());
    }
    let ends_on = e.getattr("ends_on")?;
    let ends_on_date = if ends_on.is_truthy()? {
        let days = ends_on.sub(&starts_on)?.getattr("days")?;
        utils(py, "add_days")?.call1((target_date, days))?
    } else {
        none(py)
    };
    let repeat_till_field = e.getattr("repeat_till")?;
    if ends_on_date.is_truthy()?
        && repeat_till_field.is_truthy()?
        && (ends_on_date.gt(&repeat_till_field)? || ends_on_date.lt(start)?)
    {
        return Ok(());
    }
    let new_event = e.call_method0("copy")?;
    new_event.setattr("original_starts_on", new_event.getattr("starts_on")?)?;
    new_event.setattr("original_ends_on", new_event.getattr("ends_on")?)?;
    let combine = py
        .module("datetime")?
        .getattr("datetime")?
        .getattr("combine")?;
    new_event.setattr(
        "starts_on",
        combine.call1((target_date, starts_on.call_method0("time")?))?,
    )?;
    new_event.setattr(
        "ends_on",
        if ends_on_date.is_truthy()? {
            combine.call1((&ends_on_date, ends_on.call_method0("time")?))?
        } else {
            none(py)
        },
    )?;
    resolved.append(new_event)?;
    Ok(())
}

/// `get_events(start, end, user=None, for_reminder=False, filters=None)` (event.py:344-525),
/// without its `http_cache`, which stays on the Python function.
#[pyfunction]
#[pyo3(signature = (start, end, user=None, for_reminder=None, filters=None))]
pub(crate) fn event_get_events<'py>(
    py: Python<'py>,
    start: Bound<'py, PyAny>,
    end: Bound<'py, PyAny>,
    user: Option<Bound<'py, PyAny>>,
    for_reminder: Option<Bound<'py, PyAny>>,
    filters: Option<Bound<'py, PyAny>>,
) -> PyResult<Bound<'py, PyList>> {
    // `if for_reminder` (event.py:424): any truthy value, the request's casted 0 or 1 included.
    let for_reminder = match &for_reminder {
        Some(v) => v.is_truthy()?,
        None => false,
    };
    let f = frappe(py)?;
    let getdate = utils(py, "getdate")?;
    let (start, end) = (getdate.call1((start,))?, getdate.call1((end,))?);
    let caller = f.getattr("session")?.getattr("user")?;
    let user = user.filter(|u| u.is_truthy().unwrap_or(false));
    let target_user = user.clone().unwrap_or_else(|| caller.clone());
    if let Some(u) = &user {
        if u.ne(&caller)? {
            only_for(py, s(py, "System Manager"), false)?;
        }
    }
    let resolved = PyList::empty(py);
    let mut filters = filters.unwrap_or_else(|| none(py));
    if filters.is_instance_of::<PyString>() {
        filters = py.module("json")?.call_method1("loads", (&filters,))?;
    }
    let filter_condition: String = py
        .module("frappe.desk.reportview")?
        .getattr("get_filters_cond")?
        .call1(("Event", filters, PyList::empty(py)))?
        .extract()?;
    let mut tables = vec!["`tabEvent`"];
    if filter_condition.contains("`tabEvent Participants`") {
        tables.push("`tabEvent Participants`");
    }
    let values = PyDict::new(py);
    values.set_item("start", &start)?;
    values.set_item("end", &end)?;
    values.set_item("user", &target_user)?;
    let candidates = f.getattr("db")?.call_method(
        "sql",
        (
            events_sql(&tables.join(", "), &filter_condition, for_reminder),
            values,
        ),
        Some(&kw(
            py,
            &[("as_dict", PyBool::new(py, true).to_owned().into_any())],
        )?),
    )?;
    let add_days = utils(py, "add_days")?;
    let add_months = utils(py, "add_months")?;
    let add_years = utils(py, "add_years")?;
    let month_diff = utils(py, "month_diff")?;
    for e in candidates.try_iter()? {
        let e = e?;
        if !e.getattr("repeat_this_event")?.is_truthy()? {
            resolved.append(&e)?;
            continue;
        }
        let rt = e.getattr("repeat_till")?;
        if rt.is_truthy()? && rt.lt(&start)? {
            continue;
        }
        let repeat_till = getdate.call1((if rt.is_truthy()? {
            rt
        } else {
            s(py, "3000-01-01")
        },))?;
        let repeat_on = e.getattr("repeat_on")?;
        let run = |first: Bound<'py, PyAny>,
                   step: &dyn Fn(&Bound<'py, PyAny>) -> R<'py>|
         -> PyResult<()> {
            let mut target = first;
            while target.le(&end)? {
                resolve_event(py, &e, &target, &repeat_till, &start, &end, &resolved)?;
                target = step(&target)?;
            }
            Ok(())
        };
        let first_in_range = || -> R<'py> { e.getattr("starts_on")?.call_method0("date") };
        let months_between = |first: &Bound<'py, PyAny>| -> PyResult<i64> {
            month_diff.call1((&start, first))?.extract()
        };
        if repeat_on.eq("Daily")? || repeat_on.eq("Weekly")? {
            run(start.clone(), &|t| add_days.call1((t, 1)))?;
        } else if repeat_on.eq("Monthly")? {
            let first = first_in_range()?;
            let jump = months_between(&first)? - 1;
            run(add_months.call1((&first, jump))?, &|t| {
                add_months.call1((t, 1))
            })?;
        } else if repeat_on.eq("Quarterly")? {
            let first = first_in_range()?;
            let jump = months_between(&first)?.div_euclid(3);
            run(add_months.call1((&first, 3 * jump))?, &|t| {
                add_months.call1((t, 3))
            })?;
        } else if repeat_on.eq("Yearly")? {
            let first = first_in_range()?;
            let jump = months_between(&first)?.div_euclid(12);
            run(add_years.call1((&first, jump))?, &|t| {
                add_years.call1((t, 1))
            })?;
        } else if repeat_on.eq("Half Yearly")? {
            let first = first_in_range()?;
            let jump = months_between(&first)?.div_euclid(6);
            run(add_months.call1((&first, 6 * jump))?, &|t| {
                add_months.call1((t, 6))
            })?;
        }
    }
    for event in resolved.iter() {
        for fieldname in WEEKDAYS {
            event.call_method1("pop", (fieldname, none(py)))?;
        }
    }
    Ok(resolved)
}

/// `get_things_todo(as_list=False)` (frappe:frappe/core/notifications.py:19-34).
#[pyfunction]
#[pyo3(signature = (as_list=false))]
fn notifications_get_things_todo<'py>(py: Python<'py>, as_list: bool) -> R<'py> {
    let f = frappe(py)?;
    let user = f.getattr("session")?.getattr("user")?;
    let fields = if as_list {
        PyList::new(py, ["name", "description"])?.into_any()
    } else {
        let count = PyDict::new(py);
        count.set_item("COUNT", "*")?;
        PyList::new(py, [count])?.into_any()
    };
    let row = |a: &str, b: &str, c: Bound<'py, PyAny>| -> R<'py> {
        Ok(PyList::new(py, [s(py, a), s(py, b), s(py, "="), c])?.into_any())
    };
    let filters = PyList::new(py, [row("ToDo", "status", s(py, "Open"))?])?;
    let or_filters = PyList::new(
        py,
        [
            row("ToDo", "allocated_to", user.clone())?,
            row("ToDo", "assigned_by", user)?,
        ],
    )?;
    let data = f.getattr("get_list")?.call(
        ("ToDo",),
        Some(&kw(
            py,
            &[
                ("fields", fields),
                ("filters", filters.into_any()),
                ("or_filters", or_filters.into_any()),
                ("as_list", PyBool::new(py, true).to_owned().into_any()),
            ],
        )?),
    )?;
    if as_list {
        return Ok(data);
    }
    data.get_item(0)?.get_item(0)
}

/// `user_query(doctype, txt, searchfield, start, page_len, filters)` (user.py:1454-1485), under
/// `whitelist` and `validate_and_sanitize_search_inputs` in the Python layer.
#[pyfunction]
fn user_query<'py>(
    py: Python<'py>,
    doctype: Bound<'py, PyAny>,
    txt: Bound<'py, PyAny>,
    searchfield: Bound<'py, PyAny>,
    start: Bound<'py, PyAny>,
    page_len: Bound<'py, PyAny>,
    filters: Bound<'py, PyAny>,
) -> R<'py> {
    let _ = doctype;
    let f = frappe(py)?;
    let list_filters = PyDict::new(py);
    list_filters.set_item("enabled", 1)?;
    list_filters.set_item("docstatus", PyList::new(py, [s(py, "<"), int(py, 2)])?)?;
    let like = format!("%{}%", txt.str()?);
    let or_filters = PyList::new(
        py,
        [PyList::new(
            py,
            [searchfield.clone(), s(py, "like"), s(py, &like)],
        )?],
    )?;
    if searchfield.contains("name")? {
        for field in ["first_name", "middle_name", "last_name"] {
            or_filters.append(PyList::new(
                py,
                [s(py, field), s(py, "like"), s(py, &like)],
            )?)?;
        }
    }
    if filters.is_truthy()? {
        let ignore = filters
            .call_method1("get", ("ignore_user_type",))?
            .is_truthy()?
            && f.getattr("session")?
                .getattr("data")?
                .getattr("user_type")?
                .eq("System User")?;
        if !ignore {
            list_filters.set_item(
                "user_type",
                PyList::new(py, [s(py, "!="), s(py, "Website User")])?,
            )?;
        }
        filters.call_method1("pop", ("ignore_user_type", none(py)))?;
        list_filters.call_method1("update", (&filters,))?;
    }
    f.getattr("get_list")?.call(
        ("User",),
        Some(&kw(
            py,
            &[
                ("filters", list_filters.into_any()),
                ("fields", PyList::new(py, ["name", "full_name"])?.into_any()),
                ("limit_start", start),
                ("limit_page_length", page_len),
                ("order_by", s(py, "name asc")),
                ("or_filters", or_filters.into_any()),
                ("as_list", PyBool::new(py, true).to_owned().into_any()),
            ],
        )?),
    )
}

pub(crate) fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_function(wrap_pyfunction!(only_for, module)?)?;
    module.add_function(wrap_pyfunction!(event_get_events, module)?)?;
    module.add_function(wrap_pyfunction!(notifications_get_things_todo, module)?)?;
    module.add_function(wrap_pyfunction!(user_query, module)?)?;
    Ok(())
}
