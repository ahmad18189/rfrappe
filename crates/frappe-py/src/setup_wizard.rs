//! BOT-03 batch 5e: what the apps' own setup calls of Frappe's: `make_records` and `add_all_roles_to`
//! (frappe:frappe/desk/page/setup_wizard/setup_wizard.py), the genders and salutations
//! (frappe:frappe/desk/page/setup_wizard/install_fixtures.py), and the Global Search Settings
//! controller with `update_global_search_doctypes` (frappe:frappe/desk/doctype/global_search_settings/
//! global_search_settings.py). The wizard itself (`setup_complete`) is not built.

use crate::desk_assign::{b, bold, db, mattr, none, session_user, throw, tr};
use crate::utils::{builtin, frappe, kw, pystr, s, R};
use pyo3::exceptions::PyImportError;
use pyo3::prelude::*;
use pyo3::types::{PyDict, PyList, PySet};

const WIZARD: &str = "frappe.desk.page.setup_wizard.setup_wizard";
const SEARCH: &str = "frappe.desk.doctype.global_search_settings.global_search_settings";

fn get<'py>(obj: &Bound<'py, PyAny>, key: &str) -> R<'py> {
    obj.call_method1("get", (key,))
}

fn insert_quietly(doc: &Bound<'_, PyAny>) -> PyResult<()> {
    let py = doc.py();
    let options = kw(
        py,
        &[
            ("ignore_permissions", b(py, true)),
            ("ignore_if_duplicate", b(py, true)),
        ],
    )?;
    doc.call_method("insert", (), Some(&options))?;
    Ok(())
}

/// `update_genders` and `update_salutations` (install_fixtures.py:25-54): a document per name, in English, those that exist left.
#[pyfunction]
fn setup_insert_names(
    py: Python<'_>,
    doctype: &str,
    field: &str,
    names: Vec<String>,
) -> PyResult<()> {
    for name in names {
        let doc = frappe(py)?.getattr("new_doc")?.call1((doctype,))?;
        doc.setattr(field, name)?;
        insert_quietly(&doc)?;
    }
    Ok(())
}

/// One record of `make_records` as a document ready to insert; None when its `__condition` says no.
#[pyfunction]
fn setup_new_record<'py>(record: Bound<'py, PyAny>) -> R<'py> {
    let py = record.py();
    let doctype = get(&record, "doctype")?;
    let condition = get(&record, "__condition")?;
    if condition.is_truthy()? && !condition.call0()?.is_truthy()? {
        return Ok(none(py));
    }
    if doctype.is_none() {
        // the controller stock then looks for (frappe:frappe/model/document.py:146-157)
        return Err(PyImportError::new_err(
            "Module import failed for None, the DocType you're trying to open might be deleted.\nError: No module named 'frappe.core.doctype.'",
        ));
    }
    let f = frappe(py)?;
    let doc = f.getattr("new_doc")?.call1((doctype,))?;
    doc.call_method1("update", (record,))?;
    // the root of a tree has no parent, which its DocType may require
    let own = f.getattr("scrub")?.call1((doc.getattr("doctype")?,))?;
    let parent = format!("parent_{}", pystr(&own)?);
    let field = doc.getattr("meta")?.call_method1("get_field", (&parent,))?;
    if field.is_truthy()? && !get(&doc, &parent)?.is_truthy()? {
        doc.getattr("flags")?.setattr("ignore_mandatory", true)?;
    }
    Ok(doc)
}

const SAVEPOINT: &str = "setup_fixtures_creation";

/// The body of the `try` in `make_records`.
#[pyfunction]
fn setup_insert_record(doc: Bound<'_, PyAny>) -> PyResult<()> {
    db(doc.py())?.call_method1("savepoint", (SAVEPOINT,))?;
    insert_quietly(&doc)
}

/// The `except` of `make_records`: the record undone, then its `__exception` handler if the error is
/// the one it names, else the error printed and logged. Called while Python handles `error`.
#[pyfunction]
fn setup_insert_failed(record: Bound<'_, PyAny>, error: Bound<'_, PyAny>) -> PyResult<()> {
    let py = record.py();
    let f = frappe(py)?;
    f.call_method0("clear_last_message")?;
    db(py)?.call_method(
        "rollback",
        (),
        Some(&kw(py, &[("save_point", s(py, SAVEPOINT))])?),
    )?;
    let exception = get(&record, "__exception")?;
    if exception.is_truthy()? {
        let config = f.getattr("_dict")?.call1((exception,))?;
        if error.is_instance(&config.getattr("exception")?)? {
            config.getattr("handler")?.call0()?;
            return Ok(());
        }
    }
    mattr(py, WIZARD, "show_document_insert_error")?.call0()?;
    Ok(())
}

/// `show_document_insert_error` (setup_wizard.py:733-736).
#[pyfunction]
fn setup_show_document_insert_error(py: Python<'_>) -> PyResult<()> {
    let f = frappe(py)?;
    let print = builtin(py, "print")?;
    print.call1(("Document Insert Error",))?;
    print.call1((f.getattr("get_traceback")?.call0()?,))?;
    f.getattr("log_error")?.call1(("Exception during Setup",))?;
    Ok(())
}

/// `_get_default_roles` (setup_wizard.py:544-552): every role but the ones a setup must not give. The set keeps the order
/// stock's has.
#[pyfunction]
fn setup_get_default_roles(py: Python<'_>) -> R<'_> {
    let skip = PySet::new(
        py,
        [
            "Administrator",
            "Customer",
            "Supplier",
            "Partner",
            "Employee",
        ],
    )?
    .call_method1("union", (mattr(py, WIZARD, "AUTOMATIC_ROLES")?,))?;
    let roles = frappe(py)?
        .getattr("get_all")?
        .call(("Role",), Some(&kw(py, &[("pluck", s(py, "name"))])?))?;
    builtin(py, "set")?.call1((roles,))?.sub(skip)
}

/// `add_all_roles_to(name)` (setup_wizard.py:538-541).
#[pyfunction]
fn setup_add_all_roles_to(py: Python<'_>, name: Bound<'_, PyAny>) -> PyResult<()> {
    let user = frappe(py)?.getattr("get_doc")?.call1(("User", name))?;
    let roles = mattr(py, WIZARD, "_get_default_roles")?.call0()?;
    let roles = builtin(py, "tuple")?.call1((roles,))?;
    user.getattr("append_roles")?.call1(roles.cast_into()?)?;
    user.call_method0("save")?;
    Ok(())
}

// ---- Global Search Settings ------------------------------------------------------------------------

fn joined<'py>(py: Python<'py>, names: &[Bound<'py, PyAny>]) -> R<'py> {
    let bolded = PyList::empty(py);
    for name in names {
        bolded.append(bold(py, name)?)?;
    }
    s(py, ", ").call_method1("join", (bolded,))
}

/// `GlobalSearchSettings.validate` (global_search_settings.py:24-45): no DocType of Core and none twice; then the shared list of the
/// searched DocTypes is dropped (decision 0005).
#[pyfunction]
fn global_search_settings_validate(doc: Bound<'_, PyAny>) -> PyResult<()> {
    let py = doc.py();
    let f = frappe(py)?;
    let seen = PyList::empty(py);
    let (mut core, mut repeated) = (Vec::new(), Vec::new());
    for row in doc.getattr("allowed_in_global_search")?.try_iter()? {
        let doctype = row?.getattr("document_type")?;
        if seen.contains(&doctype)? {
            repeated.push(doctype.clone());
        }
        let meta = f.getattr("get_meta")?.call1((&doctype,))?;
        if meta.getattr("module")?.eq("Core")? {
            core.push(doctype.clone());
        }
        seen.append(doctype)?;
    }
    for (names, msg) in [
        (
            core,
            "Core Modules {0} cannot be searched in Global Search.",
        ),
        (repeated, "Document Type {0} has been repeated."),
    ] {
        if !names.is_empty() {
            let names = joined(py, &names)?;
            let msg = tr(py, msg)?.call_method1("format", (names,))?;
            return Err(throw(py, &msg, None, None));
        }
    }
    f.getattr("cache")?
        .call_method1("hdel", ("global_search", "search_priorities"))?;
    Ok(())
}

/// `show_message(progress, msg)` (global_search_settings.py:101-106).
#[pyfunction]
fn global_search_settings_show_message<'py>(
    py: Python<'py>,
    progress: Bound<'py, PyAny>,
    msg: Bound<'py, PyAny>,
) -> PyResult<()> {
    let message = PyDict::new(py);
    message.set_item("progress", progress)?;
    message.set_item("total", 3)?;
    message.set_item("msg", msg)?;
    frappe(py)?.getattr("publish_realtime")?.call(
        ("global_search_settings", message),
        Some(&kw(py, &[("user", session_user(py)?)])?),
    )?;
    Ok(())
}

/// `update_global_search_doctypes` (global_search_settings.py:62-98): the settings' rows from every app's `global_search_doctypes` hook,
/// for the site's active domains and "Default".
#[pyfunction]
fn global_search_update_doctypes(py: Python<'_>) -> PyResult<()> {
    let f = frappe(py)?;
    let show = |progress: i64, msg: Bound<'_, PyAny>| -> PyResult<()> {
        mattr(py, SEARCH, "show_message")?.call1((progress, msg))?;
        Ok(())
    };
    show(1, tr(py, "Fetching default Global Search documents.")?)?;
    let truthy = |names: Bound<'_, PyAny>| -> PyResult<Vec<Py<PyAny>>> {
        let mut out = Vec::new();
        for name in names.try_iter()? {
            let name = name?;
            if name.is_truthy()? {
                out.push(name.unbind());
            }
        }
        Ok(out)
    };
    let apps = truthy(f.getattr("get_installed_apps")?.call0()?)?;
    let mut domains = truthy(f.getattr("get_active_domains")?.call0()?)?;
    domains.push(s(py, "Default").unbind());

    let listed = PyList::empty(py);
    for app in &apps {
        let hooks = f.getattr("get_hooks")?.call(
            (),
            Some(&kw(
                py,
                &[
                    ("hook", s(py, "global_search_doctypes")),
                    ("app_name", app.bind(py).clone()),
                ],
            )?),
        )?;
        if !hooks.is_truthy()? {
            continue;
        }
        for domain in &domains {
            let of_domain = hooks.call_method1("get", (domain,))?;
            if of_domain.is_truthy()? {
                listed.call_method1("extend", (of_domain,))?;
            }
        }
    }

    let known = PySet::empty(py)?;
    for row in f.getattr("get_all")?.call1(("DocType",))?.try_iter()? {
        known.add(row?.getattr("name")?)?;
    }
    let allowed = PyList::empty(py);
    for entry in listed.iter() {
        let index = get(&entry, "index")?;
        let doctype = get(&entry, "doctype")?;
        if index.is_none() {
            allowed.append(doctype)?;
        } else {
            allowed.call_method1("insert", (index, doctype))?;
        }
    }

    show(2, tr(py, "Setting up Global Search documents.")?)?;
    let settings = f
        .getattr("get_single")?
        .call1(("Global Search Settings",))?;
    settings.setattr("allowed_in_global_search", PyList::empty(py))?;
    for doctype in allowed.iter() {
        if known.contains(&doctype)? {
            let row = kw(py, &[("document_type", doctype)])?;
            settings.call_method1("append", ("allowed_in_global_search", row))?;
        }
    }
    settings.call_method(
        "save",
        (),
        Some(&kw(py, &[("ignore_permissions", b(py, true))])?),
    )?;
    show(3, s(py, "Global Search Documents have been reset."))
}

/// `reset_global_search_settings_doctypes` (:56-59), of who may write the settings.
#[pyfunction]
fn global_search_reset_doctypes(py: Python<'_>) -> PyResult<()> {
    frappe(py)?.getattr("has_permission")?.call(
        ("Global Search Settings", "write"),
        Some(&kw(py, &[("throw", b(py, true))])?),
    )?;
    mattr(py, SEARCH, "update_global_search_doctypes")?.call0()?;
    Ok(())
}

pub(crate) fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    macro_rules! add {
        ($($f:ident),* $(,)?) => { $( m.add_function(wrap_pyfunction!($f, m)?)?; )* };
    }
    add!(
        setup_insert_names,
        setup_new_record,
        setup_insert_record,
        setup_insert_failed,
        setup_show_document_insert_error,
        setup_get_default_roles,
        setup_add_all_roles_to,
        global_search_settings_validate,
        global_search_settings_show_message,
        global_search_update_doctypes,
        global_search_reset_doctypes,
    );
    Ok(())
}
