//! The Report controller (BOT-03 batch 5d, decision 0009; frappe:frappe/core/doctype/report/report.py),
//! with Custom Role (frappe:frappe/core/doctype/custom_role/custom_role.py) and the sidebar's cache
//! (frappe:frappe/desk/doctype/sidebar/sidebar.py:1551-1574).
//!
//! The classes are Python's, with stock's method names; each method calls one function here, which calls
//! the document's other methods by name, so an override runs. A Script Report is the app's own function,
//! called by the interpreter on the caller's connection. What only a site in developer mode does (writing
//! a standard report's files) is not built and raises.

use crate::desk::{json_loads, tr_fmt};
use crate::desk_assign::{b, db, is_exc, mattr, none, o, throw, tr};
use crate::links::{and, eq, qdts, run_dict};
use crate::report::{cint, get, is_row_list, is_str, new_dict, unpack2};
use crate::utils::{frappe, kw, local, not_built, pystr, s, session_user, R};
use pyo3::exceptions::{PyAttributeError, PyException, PyModuleNotFoundError};
use pyo3::prelude::*;
use pyo3::types::{PyDict, PyList, PyTuple};

const REPORT: &str = "frappe.core.doctype.report.report";

/// A name of the controller's module, looked up when it is used.
fn here<'py>(py: Python<'py>, name: &str) -> R<'py> {
    mattr(py, REPORT, name)
}

fn conf_developer_mode(py: Python<'_>) -> PyResult<Bound<'_, PyAny>> {
    let conf = local(py)?.getattr("conf")?;
    match conf.getattr_opt("developer_mode")? {
        Some(v) => Ok(v),
        None => o(py, 0),
    }
}

/// Whether `frappe.flags.<one of names>` is on.
fn any_flag(py: Python<'_>, names: &[&str]) -> PyResult<bool> {
    let flags = frappe(py)?.getattr("flags")?;
    for name in names {
        if flags.getattr(*name)?.is_truthy()? {
            return Ok(true);
        }
    }
    Ok(false)
}

fn refuse(py: Python<'_>, text: &str) -> PyErr {
    match tr(py, text) {
        Ok(msg) => throw(py, &msg, None, None),
        Err(e) => e,
    }
}

// ---- saving ------------------------------------------------------------------------------------

/// `Report.validate` (report.py:63-95): only the Administrator saves a standard report.
#[pyfunction]
fn report_validate(doc: Bound<'_, PyAny>) -> PyResult<()> {
    let py = doc.py();
    let get_value = db(py)?.getattr("get_value")?;
    if !doc.getattr("module")?.is_truthy()? {
        let module = get_value.call1(("DocType", doc.getattr("ref_doctype")?, "module"))?;
        doc.setattr("module", module)?;
    }
    if !doc.getattr("is_standard")?.is_truthy()? {
        doc.setattr("is_standard", "No")?;
        if session_user(py)?.as_deref() == Some("Administrator")
            && conf_developer_mode(py)?.eq(1)?
        {
            doc.setattr("is_standard", "Yes")?;
        }
    }
    if doc.getattr("is_standard")?.eq("No")? {
        let kind = doc.getattr("report_type")?;
        if !(kind.eq("Report Builder")? || kind.eq("Custom Report")?) {
            frappe(py)?
                .getattr("only_for")?
                .call1(("Script Manager", true))?;
        }
        let stored = get_value.call1(("Report", doc.getattr("name")?, "is_standard"))?;
        if stored.eq("Yes")? {
            return Err(refuse(
                py,
                "Cannot edit a standard report. Please duplicate and create a new report",
            ));
        }
    }
    if doc.getattr("is_standard")?.eq("Yes")? {
        doc.call_method0("validate_standard_report")?;
        // A standard report's form does not show the field, so it does not keep a value.
        doc.setattr("letter_head", none(py))?;
    }
    if doc.getattr("report_type")?.eq("Report Builder")? {
        doc.call_method0("update_report_json")?;
    }
    if doc
        .call_method1("has_value_changed", ("default_print_format",))?
        .is_truthy()?
    {
        doc.call_method0("validate_default_print_format")?;
    }
    Ok(())
}

/// `Report.validate_standard_report` (report.py:454-464).
#[pyfunction]
fn report_validate_standard_report(py: Python<'_>) -> PyResult<()> {
    if session_user(py)?.as_deref() != Some("Administrator") {
        return Err(refuse(
            py,
            "Only Administrator can save a standard report. Please rename and save.",
        ));
    }
    if !cint(py, &conf_developer_mode(py)?)?.is_truthy()?
        && !any_flag(py, &["in_migrate", "in_patch", "in_install", "in_import"])?
    {
        return Err(refuse(
            py,
            "Standard reports can only be created in developer mode.",
        ));
    }
    Ok(())
}

/// `Report.validate_default_print_format` (report.py:466-478).
#[pyfunction]
fn report_validate_default_print_format(doc: Bound<'_, PyAny>) -> PyResult<()> {
    let py = doc.py();
    let format = doc.getattr("default_print_format")?;
    if !format.is_truthy()? {
        return Ok(());
    }
    let fields = PyList::new(py, ["report", "print_format_for", "disabled"])?;
    let pf = db(py)?.getattr("get_value")?.call(
        ("Print Format", format, fields),
        Some(&kw(py, &[("as_dict", b(py, true))])?),
    )?;
    if !pf.is_truthy()?
        || pf.getattr("report")?.ne(doc.getattr("name")?)?
        || pf.getattr("print_format_for")?.ne("Report")?
        || pf.getattr("disabled")?.is_truthy()?
    {
        return Err(refuse(
            py,
            "Selected Print Format is invalid for this Report.",
        ));
    }
    Ok(())
}

/// `Report.set_print_defaults` (report.py:480-487).
#[pyfunction]
fn report_set_print_defaults(
    doc: Bound<'_, PyAny>,
    print_format: Bound<'_, PyAny>,
) -> PyResult<()> {
    let py = doc.py();
    if !doc
        .call_method1("has_permission", ("write",))?
        .is_truthy()?
    {
        return Err(refuse(py, "You are not allowed to edit the report."));
    }
    doc.setattr("default_print_format", &print_format)?;
    doc.call_method0("validate_default_print_format")?;
    doc.call_method(
        "db_set",
        ("default_print_format", print_format),
        Some(&kw(py, &[("update_modified", b(py, false))])?),
    )?;
    Ok(())
}

/// `Report.toggle_disable` (report.py:489-494).
#[pyfunction]
fn report_toggle_disable(doc: Bound<'_, PyAny>, disable: Bound<'_, PyAny>) -> PyResult<()> {
    let py = doc.py();
    let allowed = frappe(py)?.getattr("has_permission")?.call(
        (doc.getattr("doctype")?, "write"),
        Some(&kw(py, &[("doc", doc.clone())])?),
    )?;
    if !allowed.is_truthy()? {
        return Err(refuse(py, "You are not allowed to edit the report."));
    }
    doc.call_method1("db_set", ("disabled", cint(py, &disable)?))?;
    Ok(())
}

/// `Report.on_trash` (report.py:107-119).
#[pyfunction]
fn report_on_trash(doc: Bound<'_, PyAny>) -> PyResult<()> {
    let py = doc.py();
    if doc.getattr("is_standard")?.eq("Yes")? {
        let developer = conf_developer_mode(py)?;
        if !cint(py, &developer)?.is_truthy()? && !any_flag(py, &["in_migrate", "in_patch"])? {
            return Err(refuse(py, "You are not allowed to delete Standard Report"));
        }
        if developer.is_truthy()? && !any_flag(py, &["in_test"])? {
            return Err(not_built(
                "deleting a standard report's folder in developer mode",
                "frappe:frappe/core/doctype/report/report.py:108-114",
            ));
        }
    }
    here(py, "delete_custom_role")?.call1(("report", doc.getattr("name")?))?;
    Ok(())
}

/// `Report.export_doc` (report.py:172-179): a standard report's files, in developer mode.
#[pyfunction]
fn report_export_doc(doc: Bound<'_, PyAny>) -> PyResult<()> {
    let py = doc.py();
    if any_flag(py, &["in_import"])? {
        return Ok(());
    }
    if doc.getattr("is_standard")?.eq("Yes")? && conf_developer_mode(py)?.is_truthy()? {
        return Err(not_built(
            "writing a standard report's files in developer mode (export_to_files, make_boilerplate)",
            "frappe:frappe/core/doctype/report/report.py:172-179",
        ));
    }
    Ok(())
}

/// `Report.set_doctype_roles` (report.py:143-149): the roles of the reference DocType.
#[pyfunction]
fn report_set_doctype_roles(doc: Bound<'_, PyAny>) -> PyResult<()> {
    let py = doc.py();
    if get(&doc, "roles")?.is_truthy()? || doc.getattr("is_standard")?.ne("No")? {
        return Ok(());
    }
    let meta = frappe(py)?
        .getattr("get_meta")?
        .call1((doc.getattr("ref_doctype")?,))?;
    if meta.getattr("istable")?.is_truthy()? {
        return Ok(());
    }
    let roles = PyList::empty(py);
    for rule in meta.getattr("permissions")?.try_iter()? {
        let rule = rule?;
        if rule.getattr("permlevel")?.eq(0)? {
            let row = PyDict::new(py);
            row.set_item("role", rule.getattr("role")?)?;
            roles.append(row)?;
        }
    }
    doc.call_method1("set", ("roles", roles))?;
    Ok(())
}

/// `clear_computed_base_for` (sidebar.py:1552-1574): the cached sidebar of the module the document is
/// in and of the one it was in.
#[pyfunction]
fn sidebar_clear_computed_base_for(doc: Bound<'_, PyAny>) -> PyResult<()> {
    let py = doc.py();
    let modules = pyo3::types::PySet::empty(py)?;
    modules.add(get(&doc, "module")?)?;
    let previous = doc.call_method0("get_doc_before_save")?;
    if previous.is_truthy()? {
        modules.add(get(&previous, "module")?)?;
    }
    let cache = frappe(py)?.getattr("cache")?;
    for module in modules.iter() {
        if module.is_truthy()? {
            cache.call_method1("hdel", ("sidebar_computed_base", module))?;
        }
    }
    Ok(())
}

// ---- frappe.database.duckdb.database: which copy of a DocType is complete ----------------------

/// `get_latest_complete_sync` (database.py:96-109).
#[pyfunction]
fn duckdb_get_latest_complete_sync<'py>(py: Python<'py>, doctype: Bound<'py, PyAny>) -> R<'py> {
    let sync = qdts(py, "DuckDB Sync")?;
    let item = qdts(py, "DuckDB Sync Item")?;
    let qb = frappe(py)?.getattr("qb")?;
    let pending = qb
        .call_method1("from_", (&item,))?
        .call_method1("select", (item.getattr("parent")?,))?
        .call_method1("where", (eq(&item.getattr("synced")?, 0)?,))?;
    let whole = sync.getattr("name")?.call_method1("notin", (pending,))?;
    let wanted = and(
        &and(
            &eq(&sync.getattr("doc_type")?, doctype)?,
            &eq(&sync.getattr("docstatus")?, 1)?,
        )?,
        &whole,
    )?;
    let desc = mattr(py, "pypika", "Order")?.getattr("desc")?;
    let query = qb
        .call_method1("from_", (&sync,))?
        .call_method1(
            "select",
            (
                sync.getattr("name")?,
                sync.getattr("filename")?,
                sync.getattr("creation")?,
            ),
        )?
        .call_method1("where", (wanted,))?
        .call_method(
            "orderby",
            (sync.getattr("creation")?,),
            Some(&kw(py, &[("order", desc)])?),
        )?
        .call_method1("limit", (1,))?;
    let rows = run_dict(&query)?;
    if rows.is_truthy()? {
        return rows.get_item(0);
    }
    Ok(none(py))
}

/// `get_latest_sync` (database.py:89-93). Opening the copy needs DuckDB.
#[pyfunction]
fn duckdb_get_latest_sync<'py>(py: Python<'py>, doctype: Bound<'py, PyAny>) -> R<'py> {
    if doctype.is_truthy()? {
        let latest = mattr(
            py,
            "frappe.database.duckdb.database",
            "get_latest_complete_sync",
        )?
        .call1((doctype,))?;
        if latest.is_truthy()? {
            return Err(not_built(
                "reading a DuckDB copy of a DocType (frappe.database.get_duckdb)",
                "frappe:frappe/database/duckdb/database.py:89-93",
            ));
        }
    }
    Ok(none(py))
}

// ---- roles -------------------------------------------------------------------------------------

/// `get_custom_allowed_roles` (custom_role.py:34-41).
#[pyfunction]
fn custom_role_get_custom_allowed_roles<'py>(
    py: Python<'py>,
    field: Bound<'py, PyAny>,
    name: Bound<'py, PyAny>,
) -> R<'py> {
    let filters = PyDict::new(py);
    filters.set_item(field, name)?;
    let custom_role = db(py)?.call_method1("get_value", ("Custom Role", filters, "name"))?;
    let roles = PyList::empty(py);
    if custom_role.is_truthy()? {
        let doc = frappe(py)?
            .getattr("get_doc")?
            .call1(("Custom Role", custom_role))?;
        for row in doc.getattr("roles")?.try_iter()? {
            roles.append(row?.getattr("role")?)?;
        }
    }
    Ok(roles.into_any())
}

/// `delete_custom_role` (frappe:frappe/core/doctype/page/page.py:310-313).
#[pyfunction]
fn page_delete_custom_role<'py>(
    py: Python<'py>,
    field: Bound<'py, PyAny>,
    docname: Bound<'py, PyAny>,
) -> PyResult<()> {
    let filters = PyDict::new(py);
    filters.set_item(field, docname)?;
    let name = db(py)?.call_method1("get_value", ("Custom Role", filters, "name"))?;
    if name.is_truthy()? {
        frappe(py)?
            .getattr("delete_doc")?
            .call1(("Custom Role", name))?;
    }
    Ok(())
}

/// `Report.is_permitted` (report.py:151-166): True, or None. A Custom Role replaces the report's own.
#[pyfunction]
fn report_is_permitted<'py>(doc: Bound<'py, PyAny>) -> R<'py> {
    let py = doc.py();
    let f = frappe(py)?;
    let filters = PyDict::new(py);
    filters.set_item("parent", doc.getattr("name")?)?;
    let asked = kw(
        py,
        &[
            ("fields", PyList::new(py, ["role"])?.into_any()),
            ("filters", filters.into_any()),
        ],
    )?;
    let rows = f.getattr("get_all")?.call(("Has Role",), Some(&asked))?;
    let own = PyList::empty(py);
    for row in rows.try_iter()? {
        own.append(row?.getattr("role")?)?;
    }
    let mut allowed = own.into_any();
    let custom = here(py, "get_custom_allowed_roles")?.call1(("report", doc.getattr("name")?))?;
    if custom.is_truthy()? {
        allowed = custom;
    }
    if !allowed.is_truthy()? {
        return Ok(b(py, true));
    }
    let roles = f.getattr("get_roles")?.call0()?;
    let common = mattr(py, "frappe.utils", "has_common")?.call1((roles, allowed))?;
    Ok(if common.is_truthy()? {
        b(py, true)
    } else {
        none(py)
    })
}

// ---- running -----------------------------------------------------------------------------------

/// The timer that switches a slow report to prepared, cancelled on every way out: an error and a panic
/// drop it too (decision 0009, A).
struct Watcher<'py>(Option<Bound<'py, PyAny>>);

impl Drop for Watcher<'_> {
    fn drop(&mut self) {
        if let Some(timer) = self.0.take() {
            // `Timer.cancel` sets an event and cannot fail.
            let _ = timer.call_method0("cancel");
        }
    }
}

fn watch<'py>(doc: &Bound<'py, PyAny>) -> PyResult<Watcher<'py>> {
    let py = doc.py();
    if doc.getattr("prepared_report")?.is_truthy()?
        || doc
            .getattr("disable_prepared_report_automation")?
            .is_truthy()?
    {
        return Ok(Watcher(None));
    }
    let given = PyDict::new(py);
    given.set_item("report", doc.getattr("name")?)?;
    given.set_item("site", local(py)?.getattr("site")?)?;
    let timer = here(py, "threading")?.getattr("Timer")?.call(
        (),
        Some(&kw(
            py,
            &[
                ("interval", o(py, 15)?),
                ("function", here(py, "enable_prepared_report")?),
                ("kwargs", given.into_any()),
            ],
        )?),
    )?;
    timer.call_method0("start")?;
    Ok(Watcher(Some(timer)))
}

/// `Report.execute_script_report` (report.py:199-229).
#[pyfunction]
fn report_execute_script_report<'py>(doc: Bound<'py, PyAny>, filters: Bound<'py, PyAny>) -> R<'py> {
    let py = doc.py();
    let now = here(py, "datetime")?.getattr("datetime")?.getattr("now")?;
    let start = now.call0()?;
    let watcher = watch(&doc)?;
    let res = (|| {
        if doc.getattr("is_standard")?.ne("Yes")? {
            return doc.call_method1("execute_script", (&filters,));
        }
        if doc.getattr("snapshot_report")?.is_truthy()? {
            return doc.call_method1("execute_snapshot_report", (&filters,));
        }
        doc.call_method1("execute_module", (&filters,))
    })();
    drop(watcher);
    let res = res?;
    let seconds = now.call0()?.sub(start)?.call_method0("total_seconds")?;
    frappe(py)?.getattr("cache")?.call_method1(
        "hset",
        ("report_execution_time", doc.getattr("name")?, seconds),
    )?;
    Ok(res)
}

/// `Report.execute_query_report` (report.py:186-197).
#[pyfunction]
fn report_execute_query_report<'py>(doc: Bound<'py, PyAny>, filters: Bound<'py, PyAny>) -> R<'py> {
    let py = doc.py();
    let query = doc.getattr("query")?;
    if !query.is_truthy()? {
        let title = tr(py, "Report Document Error")?;
        let msg = tr(py, "Must specify a Query to run")?;
        return Err(throw(py, &msg, None, Some(title)));
    }
    crate::qb::check_safe_sql_query(py, &query, true)?;
    let list = crate::utils::builtin(py, "list")?;
    let result = PyList::empty(py);
    let db = db(py)?;
    for row in db.call_method1("sql", (query, filters))?.try_iter()? {
        result.append(list.call1((row?,))?)?;
    }
    let mut columns = doc.call_method0("get_columns")?;
    if !columns.is_truthy()? {
        let names = PyList::empty(py);
        let cstr = mattr(py, "frappe.utils", "cstr")?;
        for column in db.call_method0("get_description")?.try_iter()? {
            names.append(cstr.call1((column?.get_item(0)?,))?)?;
        }
        columns = names.into_any();
    }
    Ok(PyList::new(py, [columns, result.into_any()])?.into_any())
}

/// `Report.get_columns` (report.py:140-141).
#[pyfunction]
fn report_get_columns<'py>(doc: Bound<'py, PyAny>) -> R<'py> {
    let py = doc.py();
    let bare = kw(
        py,
        &[
            ("no_default_fields", b(py, true)),
            ("no_child_table_fields", b(py, true)),
        ],
    )?;
    let out = PyList::empty(py);
    for column in doc.getattr("columns")?.try_iter()? {
        out.append(column?.call_method("as_dict", (), Some(&bare))?)?;
    }
    Ok(out.into_any())
}

/// `Report.get_module_method` (report.py:231-237). A report of Frappe's own that RFrappe does not have
/// is refused by name.
#[pyfunction]
fn report_get_module_method<'py>(doc: Bound<'py, PyAny>, method: Bound<'py, PyAny>) -> R<'py> {
    let py = doc.py();
    let name = pystr(&method)?;
    if !matches!(
        name.as_str(),
        "execute" | "execute_snapshot_report" | "get_xlsx_styles"
    ) {
        return Err(PyException::new_err("Unknown report method"));
    }
    let mut module = doc.getattr("module")?;
    if !module.is_truthy()? {
        module = db(py)?.call_method1(
            "get_value",
            ("DocType", doc.getattr("ref_doctype")?, "module"),
        )?;
    }
    let path =
        pystr(&here(py, "get_report_module_dotted_path")?.call1((module, doc.getattr("name")?))?)?;
    match frappe(py)?
        .getattr("get_attr")?
        .call1((format!("{path}.{name}"),))
    {
        Err(e) if e.is_instance_of::<PyModuleNotFoundError>(py) => {
            let missing: String = match e.value(py).getattr("name")?.extract() {
                Ok(m) => m,
                Err(_) => return Err(e),
            };
            // Stock has every module of its own; one that is missing here is not built. A Query
            // Report without a module of its own is stock's normal case for the styles.
            let own_report = path == missing || path.starts_with(&format!("{missing}."));
            if missing.starts_with("frappe.") && !(own_report && name == "get_xlsx_styles") {
                return Err(not_built(
                    &format!("the module {missing} that the report {path} needs"),
                    "frappe:frappe/core/doctype/report/report.py:231-237",
                ));
            }
            Err(e)
        }
        other => other,
    }
}

/// `get_report_module_dotted_path` (report.py:513-522).
#[pyfunction]
fn report_get_report_module_dotted_path(
    py: Python<'_>,
    module: Bound<'_, PyAny>,
    report_name: Bound<'_, PyAny>,
) -> PyResult<String> {
    let scrub = here(py, "scrub")?;
    let module = scrub.call1((module,))?;
    let app = local(py)?.getattr("module_app")?.get_item(&module)?;
    let name = pystr(&scrub.call1((report_name,))?)?;
    Ok(format!(
        "{}.{}.report.{name}.{name}",
        pystr(&app)?,
        pystr(&module)?
    ))
}

fn as_filters<'py>(py: Python<'py>, filters: Bound<'py, PyAny>) -> R<'py> {
    frappe(py)?.getattr("_dict")?.call1((filters,))
}

/// `Report.execute_module` (report.py:239-241).
#[pyfunction]
fn report_execute_module<'py>(doc: Bound<'py, PyAny>, filters: Bound<'py, PyAny>) -> R<'py> {
    let py = doc.py();
    doc.call_method1("get_module_method", ("execute",))?
        .call1((as_filters(py, filters)?,))
}

/// `Report.execute_snapshot_report` (report.py:254-259).
#[pyfunction]
fn report_execute_snapshot_report<'py>(
    doc: Bound<'py, PyAny>,
    filters: Bound<'py, PyAny>,
) -> R<'py> {
    let py = doc.py();
    let method = match doc.call_method1("get_module_method", ("execute_snapshot_report",)) {
        Ok(method) => method,
        Err(e) if e.is_instance_of::<PyAttributeError>(py) => {
            return Ok(PyTuple::new(py, [PyList::empty(py), PyList::empty(py)])?.into_any());
        }
        Err(e) => return Err(e),
    };
    method.call1((as_filters(py, filters)?,))
}

/// `Report.execute_script` (report.py:243-252): the script in the Report row, in the sandbox of decision
/// 0008.
#[pyfunction]
fn report_execute_script<'py>(doc: Bound<'py, PyAny>, filters: Bound<'py, PyAny>) -> R<'py> {
    let py = doc.py();
    let safe_exec = mattr(py, "frappe.utils.safe_exec", "safe_exec")?;
    let loc = PyDict::new(py);
    loc.set_item("filters", as_filters(py, filters)?)?;
    loc.set_item("data", none(py))?;
    loc.set_item("result", none(py))?;
    let file = format!("Report {}", pystr(&doc.getattr("name")?)?);
    safe_exec.call(
        (doc.getattr("report_script")?, none(py), &loc),
        Some(&kw(py, &[("script_filename", s(py, &file))])?),
    )?;
    let data = loc.as_any().get_item("data")?;
    if data.is_truthy()? {
        return Ok(data);
    }
    let columns = doc.call_method0("get_columns")?;
    Ok(PyTuple::new(py, [columns, loc.as_any().get_item("result")?])?.into_any())
}

/// `Report.get_xlsx_styles_from_module` (report.py:496-506).
#[pyfunction]
fn report_get_xlsx_styles_from_module<'py>(
    doc: Bound<'py, PyAny>,
    metadata: Bound<'py, PyAny>,
) -> R<'py> {
    let py = doc.py();
    let kind = doc.getattr("report_type")?;
    if doc.getattr("is_standard")?.ne("Yes")?
        || !(kind.eq("Query Report")? || kind.eq("Script Report")?)
    {
        return Ok(none(py));
    }
    match doc.call_method1("get_module_method", ("get_xlsx_styles",)) {
        Ok(method) => method.call1((metadata,)),
        Err(e)
            if e.is_instance_of::<PyAttributeError>(py)
                || e.is_instance_of::<PyModuleNotFoundError>(py) =>
        {
            Ok(none(py))
        }
        Err(e) => Err(e),
    }
}

// ---- the data as a list, for the callers of `Report.get_data` ----------------------------------

/// `Report.get_data` (report.py:261-280).
#[pyfunction]
fn report_get_data<'py>(
    doc: Bound<'py, PyAny>,
    filters: Bound<'py, PyAny>,
    limit: Bound<'py, PyAny>,
    user: Bound<'py, PyAny>,
    as_dict: Bound<'py, PyAny>,
    ignore_prepared_report: Bound<'py, PyAny>,
    are_default_filters: Bound<'py, PyAny>,
) -> R<'py> {
    let py = doc.py();
    let kind = doc.getattr("report_type")?;
    let ran =
        if PyTuple::new(py, ["Query Report", "Script Report", "Custom Report"])?.contains(&kind)? {
            doc.call_method1(
                "run_query_report",
                (filters, user, ignore_prepared_report, are_default_filters),
            )?
        } else {
            doc.call_method1("run_standard_report", (filters, limit, user))?
        };
    let (columns, mut result) = unpack2(&ran)?;
    if as_dict.is_truthy()? {
        result = doc.call_method1("build_data_dict", (result, &columns))?;
    }
    Ok(PyTuple::new(py, [columns, result])?.into_any())
}

/// `Report.run_query_report` (report.py:282-315).
#[pyfunction]
fn report_run_query_report<'py>(
    doc: Bound<'py, PyAny>,
    filters: Bound<'py, PyAny>,
    user: Bound<'py, PyAny>,
    ignore_prepared_report: Bound<'py, PyAny>,
    are_default_filters: Bound<'py, PyAny>,
) -> R<'py> {
    let py = doc.py();
    let data = here(py, "_run")?.call(
        (),
        Some(&kw(
            py,
            &[
                ("report_name", doc.getattr("name")?),
                ("filters", filters),
                ("user", user),
                ("ignore_prepared_report", ignore_prepared_report),
                ("are_default_filters", are_default_filters),
            ],
        )?),
    )?;
    let columns = PyList::empty(py);
    for d in get(&data, "columns")?.try_iter()? {
        let d = d?;
        if d.is_instance_of::<PyDict>() {
            let col = as_filters(py, d)?;
            if !col.getattr("fieldname")?.is_truthy()? {
                col.setattr("fieldname", col.getattr("label")?)?;
            }
            columns.append(col)?;
            continue;
        }
        let (mut fieldtype, mut options) = (s(py, "Data"), none(py));
        let parts = d.call_method1("split", (":",))?;
        if parts.len()? > 1 && parts.get_item(1)?.is_truthy()? {
            fieldtype = parts.get_item(1)?;
            if fieldtype.contains("/")? {
                (fieldtype, options) = unpack2(&fieldtype.call_method1("split", ("/",))?)?;
            }
        }
        let label = parts.get_item(0)?;
        let col = new_dict(py)?;
        col.set_item("label", &label)?;
        col.set_item("fieldtype", fieldtype)?;
        col.set_item("fieldname", label)?;
        col.set_item("options", options)?;
        columns.append(col)?;
    }
    let result = PyList::empty(py);
    result.call_method1("extend", (get(&data, "result")?,))?;
    Ok(PyTuple::new(py, [columns, result])?.into_any())
}

/// `Report._format` (report.py:348-351).
#[pyfunction]
fn report_format<'py>(py: Python<'py>, parts: Bound<'py, PyAny>) -> R<'py> {
    let parts = parts.try_iter()?.collect::<PyResult<Vec<_>>>()?;
    s(py, "`tab{}`.`{}`")
        .getattr("format")?
        .call1(PyTuple::new(py, parts)?)
}

fn format_parts<'py>(py: Python<'py>, parts: Bound<'py, PyAny>) -> R<'py> {
    here(py, "Report")?.call_method1("_format", (parts,))
}

/// `Report.run_standard_report` (report.py:317-346): a Report Builder report, by its saved settings.
#[pyfunction]
fn report_run_standard_report<'py>(
    doc: Bound<'py, PyAny>,
    filters: Bound<'py, PyAny>,
    limit: Bound<'py, PyAny>,
    user: Bound<'py, PyAny>,
) -> R<'py> {
    let py = doc.py();
    let params = json_loads(py, &doc.getattr("json")?)?;
    let columns = doc.call_method1("get_standard_report_columns", (&params,))?;
    let order = doc.call_method1("get_standard_report_order_by", (&params,))?;
    let (order_by, group_by, group_by_args): (
        Bound<'py, PyAny>,
        Bound<'py, PyAny>,
        Bound<'py, PyAny>,
    ) = order.extract()?;
    let fields = PyList::empty(py);
    for column in columns.try_iter()? {
        let column = column?;
        if column.get_item(0)?.eq("_aggregate_column")? && group_by_args.is_truthy()? {
            fields.append(
                here(py, "get_group_by_field")?.call1((&group_by_args, column.get_item(1)?))?,
            )?;
        } else {
            let parts = PyList::new(py, [column.get_item(1)?, column.get_item(0)?])?;
            fields.append(format_parts(py, parts.into_any())?)?;
        }
    }
    let filters = doc.call_method1("get_standard_report_filters", (&params, filters))?;
    let rows = frappe(py)?.getattr("get_list")?.call(
        (doc.getattr("ref_doctype")?,),
        Some(&kw(
            py,
            &[
                ("fields", fields.into_any()),
                ("filters", filters),
                ("order_by", order_by),
                ("group_by", group_by),
                ("as_list", b(py, true)),
                ("limit", limit),
                ("user", user),
            ],
        )?),
    )?;
    let columns = doc.call_method1("build_standard_report_columns", (columns, group_by_args))?;
    let list = crate::utils::builtin(py, "list")?;
    let result = PyList::empty(py);
    for row in rows.try_iter()? {
        result.append(list.call1((row?,))?)?;
    }
    let mut result = result.into_any();
    if get(&params, "add_totals_row")?.is_truthy()? {
        result = here(py, "append_totals_row")?.call1((result,))?;
    }
    Ok(PyTuple::new(py, [columns, result])?.into_any())
}

/// `Report.get_standard_report_columns` (report.py:353-365).
#[pyfunction]
fn report_get_standard_report_columns<'py>(
    doc: Bound<'py, PyAny>,
    params: Bound<'py, PyAny>,
) -> R<'py> {
    let py = doc.py();
    for key in ["fields", "columns"] {
        let saved = get(&params, key)?;
        if saved.is_truthy()? {
            return Ok(saved);
        }
    }
    let doctype = doc.getattr("ref_doctype")?;
    let columns = PyList::empty(py);
    columns.append(PyList::new(py, [s(py, "name"), doctype.clone()])?)?;
    let meta = frappe(py)?.getattr("get_meta")?.call1((&doctype,))?;
    for df in meta.getattr("fields")?.try_iter()? {
        let df = df?;
        if df.getattr("in_list_view")?.is_truthy()? {
            columns.append(PyList::new(
                py,
                [df.getattr("fieldname")?, doctype.clone()],
            )?)?;
        }
    }
    Ok(columns.into_any())
}

/// `Report.get_standard_report_filters` (report.py:367-377): the saved filters and the given ones.
#[pyfunction]
fn report_get_standard_report_filters<'py>(
    py: Python<'py>,
    params: Bound<'py, PyAny>,
    filters: Bound<'py, PyAny>,
) -> R<'py> {
    let mut all = get(&params, "filters")?;
    if !all.is_truthy()? {
        all = PyList::empty(py).into_any();
    }
    if filters.is_truthy()? {
        for item in filters.call_method0("items")?.try_iter()? {
            let (key, value): (Bound<'py, PyAny>, Bound<'py, PyAny>) = item?.extract()?;
            let (condition, value) = if is_row_list(&value) {
                unpack2(&value)?
            } else {
                (s(py, "="), value)
            };
            all.call_method1("append", (PyList::new(py, [key, condition, value])?,))?;
        }
    }
    Ok(all)
}

/// `Report.get_standard_report_order_by` (report.py:379-403).
#[pyfunction]
fn report_get_standard_report_order_by<'py>(
    doc: Bound<'py, PyAny>,
    params: Bound<'py, PyAny>,
) -> R<'py> {
    let py = doc.py();
    let sort = |field: Bound<'py, PyAny>, order: &str| -> R<'py> {
        let parts = field.call_method1("split", (".",))?;
        format_parts(py, parts)?.add(" ")?.add(get(&params, order)?)
    };
    let by = get(&params, "sort_by")?;
    let mut order_by = if by.is_truthy()? {
        sort(by, "sort_order")?
    } else {
        let saved = get(&params, "order_by")?;
        if saved.is_truthy()? {
            saved
        } else {
            let parts = PyList::new(py, [doc.getattr("ref_doctype")?, s(py, "creation")])?;
            format_parts(py, parts.into_any())?.add(" desc")?
        }
    };
    let next = get(&params, "sort_by_next")?;
    if next.is_truthy()? {
        order_by = order_by.add(s(py, ", ").add(sort(next, "sort_order_next")?)?)?;
    }
    let (mut group_by, mut group_by_args) = (none(py), none(py));
    if get(&params, "group_by")?.is_truthy()? {
        group_by_args = as_filters(py, params.get_item("group_by")?)?;
        group_by = group_by_args.get_item("group_by")?;
        order_by = s(py, "_aggregate_column desc");
    }
    Ok(PyTuple::new(py, [order_by, group_by, group_by_args])?.into_any())
}

/// `Report.build_standard_report_columns` (report.py:405-438).
#[pyfunction]
fn report_build_standard_report_columns<'py>(
    py: Python<'py>,
    columns: Bound<'py, PyAny>,
    group_by_args: Bound<'py, PyAny>,
) -> R<'py> {
    let get_default_df = mattr(py, "frappe.model.meta", "get_default_df")?;
    let out = PyList::empty(py);
    for pair in columns.try_iter()? {
        let (fieldname, doctype) = unpack2(&pair?)?;
        let meta = frappe(py)?.getattr("get_meta")?.call1((&doctype,))?;
        let own = meta.call_method1("get_field", (&fieldname,))?;
        if own.is_truthy()? {
            out.append(crate::doc_db_set::docfield_as_dict(py, &own)?)?;
            continue;
        }
        let label = || meta.call_method1("get_label", (&fieldname,));
        let default = get_default_df.call1((&fieldname,))?;
        if default.is_truthy()? {
            let column = default.call_method0("copy")?;
            if !get(&column, "label")?.is_truthy()? {
                column.setattr("label", label()?)?;
            }
            out.append(column)?;
            continue;
        }
        let label = if fieldname.eq("_aggregate_column")? {
            here(py, "get_group_by_column_label")?.call1((&group_by_args, &meta))?
        } else {
            label()?
        };
        let is_name = fieldname.eq("name")?;
        let column = new_dict(py)?;
        column.set_item("fieldname", &fieldname)?;
        column.set_item("label", label)?;
        column.set_item("fieldtype", if is_name { "Link" } else { "Data" })?;
        column.set_item("options", if is_name { doctype } else { none(py) })?;
        out.append(column)?;
    }
    Ok(out.into_any())
}

/// `Report.build_data_dict` (report.py:440-452).
#[pyfunction]
fn report_build_data_dict<'py>(
    py: Python<'py>,
    result: Bound<'py, PyAny>,
    columns: Bound<'py, PyAny>,
) -> R<'py> {
    let data = PyList::empty(py);
    let mut last: Option<Bound<'py, PyAny>> = None;
    for row in result.try_iter()? {
        let row = row?;
        if is_row_list(&row) {
            let as_dict = new_dict(py)?;
            for (idx, value) in row.try_iter()?.enumerate() {
                as_dict.set_item(get(&columns.get_item(idx)?, "fieldname")?, value?)?;
            }
            last = Some(as_dict);
        } else if row.is_instance_of::<PyDict>() {
            last = Some(as_filters(py, row)?);
        }
        // The loop variable keeps its value for a row that is neither.
        match &last {
            Some(row) => data.append(row)?,
            None => {
                return Err(pyo3::exceptions::PyUnboundLocalError::new_err(
                    "cannot access local variable '_row' where it is not associated with a value",
                ))
            }
        }
    }
    Ok(data.into_any())
}

/// `get_group_by_field` (report.py:525-532).
#[pyfunction]
fn report_get_group_by_field<'py>(py: Python<'py>, args: Bound<'py, PyAny>) -> R<'py> {
    let function = args.get_item("aggregate_function")?;
    let field = PyDict::new(py);
    if function.eq("count")? {
        field.set_item("COUNT", "*")?;
    } else {
        field.set_item(
            function.call_method0("upper")?,
            args.get_item("aggregate_on")?,
        )?;
    }
    field.set_item("as", "_aggregate_column")?;
    Ok(field.into_any())
}

/// `get_group_by_column_label` (report.py:535-542).
#[pyfunction]
fn report_get_group_by_column_label<'py>(
    py: Python<'py>,
    args: Bound<'py, PyAny>,
    meta: Bound<'py, PyAny>,
) -> R<'py> {
    if args.get_item("aggregate_function")?.eq("count")? {
        return Ok(s(py, "Count"));
    }
    let words = PyDict::new(py);
    words.set_item("avg", "Average")?;
    words.set_item("sum", "Sum")?;
    let field = meta.call_method1("get_label", (args.getattr("aggregate_on")?,))?;
    let word = words
        .as_any()
        .get_item(args.getattr("aggregate_function")?)?;
    tr_fmt(
        py,
        "{0} of {1}",
        (crate::utils::tr(py, &word)?, crate::utils::tr(py, &field)?),
    )
}

pub(crate) fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    let _ = (is_str, is_exc);
    m.add_function(wrap_pyfunction!(report_validate, m)?)?;
    m.add_function(wrap_pyfunction!(report_validate_standard_report, m)?)?;
    m.add_function(wrap_pyfunction!(report_validate_default_print_format, m)?)?;
    m.add_function(wrap_pyfunction!(report_set_print_defaults, m)?)?;
    m.add_function(wrap_pyfunction!(report_toggle_disable, m)?)?;
    m.add_function(wrap_pyfunction!(report_on_trash, m)?)?;
    m.add_function(wrap_pyfunction!(report_export_doc, m)?)?;
    m.add_function(wrap_pyfunction!(report_set_doctype_roles, m)?)?;
    m.add_function(wrap_pyfunction!(sidebar_clear_computed_base_for, m)?)?;
    m.add_function(wrap_pyfunction!(duckdb_get_latest_complete_sync, m)?)?;
    m.add_function(wrap_pyfunction!(duckdb_get_latest_sync, m)?)?;
    m.add_function(wrap_pyfunction!(custom_role_get_custom_allowed_roles, m)?)?;
    m.add_function(wrap_pyfunction!(page_delete_custom_role, m)?)?;
    m.add_function(wrap_pyfunction!(report_is_permitted, m)?)?;
    m.add_function(wrap_pyfunction!(report_execute_script_report, m)?)?;
    m.add_function(wrap_pyfunction!(report_execute_query_report, m)?)?;
    m.add_function(wrap_pyfunction!(report_get_columns, m)?)?;
    m.add_function(wrap_pyfunction!(report_get_module_method, m)?)?;
    m.add_function(wrap_pyfunction!(report_get_report_module_dotted_path, m)?)?;
    m.add_function(wrap_pyfunction!(report_execute_module, m)?)?;
    m.add_function(wrap_pyfunction!(report_execute_snapshot_report, m)?)?;
    m.add_function(wrap_pyfunction!(report_execute_script, m)?)?;
    m.add_function(wrap_pyfunction!(report_get_xlsx_styles_from_module, m)?)?;
    m.add_function(wrap_pyfunction!(report_get_data, m)?)?;
    m.add_function(wrap_pyfunction!(report_run_query_report, m)?)?;
    m.add_function(wrap_pyfunction!(report_format, m)?)?;
    m.add_function(wrap_pyfunction!(report_run_standard_report, m)?)?;
    m.add_function(wrap_pyfunction!(report_get_standard_report_columns, m)?)?;
    m.add_function(wrap_pyfunction!(report_get_standard_report_filters, m)?)?;
    m.add_function(wrap_pyfunction!(report_get_standard_report_order_by, m)?)?;
    m.add_function(wrap_pyfunction!(report_build_standard_report_columns, m)?)?;
    m.add_function(wrap_pyfunction!(report_build_data_dict, m)?)?;
    m.add_function(wrap_pyfunction!(report_get_group_by_field, m)?)?;
    m.add_function(wrap_pyfunction!(report_get_group_by_column_label, m)?)?;
    Ok(())
}
