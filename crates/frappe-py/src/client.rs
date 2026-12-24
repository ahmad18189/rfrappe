//! `frappe.client` as far as it reads values and counts (frappe:frappe/client.py:78-213),
//! `frappe.desk.reportview.get_count` (frappe:frappe/desk/reportview.py:78-121), `frappe.apps.get_apps`
//! (frappe:frappe/apps.py:36-73) and two of the response types that hold a file (frappe:frappe/utils/response.py:109-143). BOT-03 batch 6b2.

use crate::desk::{get, none, throw_obj, tr_fmt};
use crate::imports::Modules;
use crate::utils::{frappe, kw, local, s, R};
use pyo3::exceptions::{PyException, PyNotImplementedError, PyTypeError, PyValueError};
use pyo3::prelude::*;
use pyo3::types::{PyBool, PyDict, PyFloat, PyInt, PyList, PySet, PyString, PyTuple};

fn no_permission(py: Python<'_>, msg: PyResult<Bound<'_, PyAny>>) -> PyErr {
    match msg {
        Ok(msg) => throw_obj(py, &msg, Some("PermissionError"), None),
        Err(e) => e,
    }
}

/// `get_safe_filters(filters)` (frappe:frappe/utils/__init__.py:1024-1034): filters given as JSON, else as
/// they are. A number stays the text it was: a document's name can read as one.
#[pyfunction]
fn utils_get_safe_filters<'py>(py: Python<'py>, filters: Bound<'py, PyAny>) -> R<'py> {
    let parsed = match py.module("orjson")?.call_method1("loads", (&filters,)) {
        Ok(parsed) => parsed,
        Err(e) if e.is_instance_of::<PyTypeError>(py) || e.is_instance_of::<PyValueError>(py) => {
            return Ok(filters)
        }
        Err(e) => return Err(e),
    };
    let number = parsed.is_instance_of::<PyInt>() || parsed.is_instance_of::<PyFloat>();
    Ok(if number && !parsed.is_instance_of::<PyBool>() {
        filters
    } else {
        parsed
    })
}

/// Python's refusal of `f(**kwargs, key=...)` when the client sent `key` too.
fn only_once(kwargs: &Bound<'_, PyDict>, function: &str, key: &str) -> PyResult<()> {
    if kwargs.contains(key)? {
        return Err(PyTypeError::new_err(format!(
            "{function}() got multiple values for keyword argument '{key}'"
        )));
    }
    Ok(())
}

/// `reportview.get_count()`, under `read_only`. With a `limit` the count is an estimate: it stops at the
/// limit, and after a second there is none.
#[pyfunction]
fn reportview_get_count(py: Python<'_>) -> R<'_> {
    let f = frappe(py)?;
    let args = crate::desk::reportview_get_form_params(py)?;
    let doctype = args.getattr("doctype")?;
    let kwargs = args.clone().cast_into::<PyDict>()?;
    if crate::desk::is_virtual_doctype(py, &doctype)? {
        let controller = py
            .module("frappe.model.document")?
            .getattr("get_controller")?
            .call1((&doctype,))?;
        let given = kwargs.copy()?;
        only_once(&given, "frappe.call", "args")?;
        given.set_item("args", &args)?;
        return f
            .getattr("call")?
            .call((controller.getattr("get_count")?,), Some(&given));
    }
    args.setattr(
        "distinct",
        f.getattr("sbool")?.call1((args.getattr("distinct")?,))?,
    )?;
    args.setattr(
        "limit",
        f.getattr("cint")?.call1((args.getattr("limit")?,))?,
    )?;
    args.setattr("order_by", none(py))?;
    let field = s(py, &format!("`tab{}`.name", doctype.str()?));
    args.setattr("fields", PyList::new(py, [field])?)?;
    let rest = kwargs.copy()?;
    rest.del_item("doctype")?;
    only_once(&rest, "frappe.desk.reportview.execute", "run")?;
    rest.set_item("run", 0)?;
    let rows = crate::desk::reportview_execute(py, doctype, PyTuple::empty(py), Some(rest))?;
    let star = py
        .module("frappe.query_builder.functions")?
        .getattr("Count")?
        .call1(("*",))?;
    let query = f
        .getattr("qb")?
        .call_method1("from_", (rows,))?
        .call_method1("select", (star,))?;
    let limit = args.getattr("limit")?;
    if !limit.is_truthy()? {
        return query.call_method0("run")?.get_item(0)?.get_item(0);
    }
    let walked = query.call_method0("walk")?;
    let text = s(py, "SET STATEMENT max_statement_time=1 FOR ").add(walked.get_item(0)?)?;
    let db = f.getattr("db")?;
    let count = match db.call_method1("sql", (text, walked.get_item(1)?)) {
        Ok(rows) => rows.get_item(0)?.get_item(0)?,
        Err(e)
            if e.is_instance_of::<PyException>(py)
                && db
                    .call_method1("is_statement_timeout", (e.value(py),))?
                    .is_truthy()? =>
        {
            none(py)
        }
        Err(e) => return Err(e),
    };
    if count.is_none() || count.eq(&limit)? {
        local(py)?.getattr("response_headers")?.call_method1(
            "set",
            (
                "Cache-Control",
                "private,max-age=600,stale-while-revalidate=10800",
            ),
        )?;
    }
    Ok(count)
}

/// `client.get_count(doctype, filters=None, debug=False, cache=False)` (client.py:78-91): the list view's
/// count, with these three as the request's own.
#[pyfunction]
fn client_get_count<'py>(
    py: Python<'py>,
    doctype: Bound<'py, PyAny>,
    filters: Bound<'py, PyAny>,
    debug: Bound<'py, PyAny>,
) -> R<'py> {
    let form = local(py)?.getattr("form_dict")?;
    form.setattr("doctype", doctype)?;
    form.setattr("filters", utils_get_safe_filters(py, filters)?)?;
    form.setattr("debug", debug)?;
    py.module("frappe.desk.reportview")?
        .getattr("get_count")?
        .call0()
}

/// `client.get_value(...)` (client.py:120-172): the value of the first document found that the user may
/// read. `get_list` and `get_single_values` are the module's own, so their arguments are checked too.
#[pyfunction]
fn client_get_value<'py>(
    py: Python<'py>,
    doctype: Bound<'py, PyAny>,
    fieldname: Bound<'py, PyAny>,
    filters: Bound<'py, PyAny>,
    as_dict: Bound<'py, PyAny>,
    debug: Bound<'py, PyAny>,
    parent: Bound<'py, PyAny>,
) -> R<'py> {
    let f = frappe(py)?;
    let allowed = f.getattr("has_permission")?.call(
        (&doctype,),
        Some(&kw(py, &[("parent_doctype", parent.clone())])?),
    )?;
    if !allowed.is_truthy()? {
        let name = f.getattr("_")?.call1((&doctype,))?;
        return Err(no_permission(
            py,
            tr_fmt(py, "No permission for {0}", (name,)),
        ));
    }
    let mut filters = utils_get_safe_filters(py, filters)?;
    if filters.is_instance_of::<PyString>() {
        filters = kw(py, &[("name", filters)])?.into_any();
    }
    let fields = match f.getattr("parse_json")?.call1((&fieldname,)) {
        Ok(fields) => fields,
        Err(e) if e.is_instance_of::<PyTypeError>(py) || e.is_instance_of::<PyValueError>(py) => {
            PyList::new(py, [fieldname])?.into_any()
        }
        Err(e) => return Err(e),
    };
    if !filters.is_truthy()? {
        filters = none(py);
    }
    let client = py.module("frappe.client")?;
    let meta = f.getattr("get_meta")?.call1((&doctype,))?;
    let flags = [("as_dict", as_dict.clone()), ("debug", debug)];
    let value = if meta.getattr("issingle")?.is_truthy()? {
        client
            .getattr("get_single_values")?
            .call((doctype, &fields, filters), Some(&kw(py, &flags)?))?
    } else {
        let given = kw(py, &flags)?;
        given.set_item("filters", filters)?;
        given.set_item("fields", &fields)?;
        given.set_item("limit_page_length", 1)?;
        given.set_item("parent", parent)?;
        client.getattr("get_list")?.call((doctype,), Some(&given))?
    };
    let found = value.is_truthy()?;
    if as_dict.is_truthy()? {
        return if found {
            value.get_item(0)
        } else {
            Ok(PyDict::new(py).into_any())
        };
    }
    if !found {
        return Ok(none(py));
    }
    let row = value.get_item(0)?;
    if fields.len()? > 1 {
        Ok(row)
    } else {
        row.get_item(0)
    }
}

/// `_filter_fieldnames(filters)` (client.py:200-205).
#[pyfunction]
fn client_filter_fieldnames<'py>(
    py: Python<'py>,
    filters: Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyList>> {
    let row = |v: &Bound<'py, PyAny>| v.is_instance_of::<PyList>() || v.is_instance_of::<PyTuple>();
    let out = PyList::empty(py);
    if filters.is_instance_of::<PyDict>() {
        for key in filters.try_iter()? {
            out.append(key?)?;
        }
    } else if row(&filters) {
        for filter in filters.try_iter()? {
            let filter = filter?;
            if row(&filter) && filter.len()? > 0 {
                out.append(filter.get_item(usize::from(filter.len()? == 4))?)?;
            }
        }
    }
    Ok(out)
}

/// `client.get_single_values(doctype, fields, filters, as_dict=True, debug=False)` (client.py:175-197): only
/// the fields the user may read, and no filter on another one, which would tell its value.
#[pyfunction]
fn client_get_single_values<'py>(
    py: Python<'py>,
    doctype: Bound<'py, PyAny>,
    fields: Bound<'py, PyAny>,
    filters: Bound<'py, PyAny>,
    as_dict: Bound<'py, PyAny>,
    debug: Bound<'py, PyAny>,
) -> R<'py> {
    let f = frappe(py)?;
    let permitted = PySet::empty(py)?;
    let names = py
        .module("frappe.model")?
        .getattr("get_permitted_fields")?
        .call1((&doctype,))?;
    for name in names.try_iter()? {
        permitted.add(name?)?;
    }
    for name in client_filter_fieldnames(py, filters.clone())?.iter() {
        if !permitted.contains(&name)? {
            let field = format!("{}.{}", doctype.str()?, name.str()?);
            let field = f.getattr("bold")?.call1((field,))?;
            let msg = "You do not have permission to access field: {0}";
            return Err(no_permission(py, tr_fmt(py, msg, (field,))));
        }
    }
    let wanted = PyList::empty(py);
    for field in fields.try_iter()? {
        let field = field?;
        if permitted.contains(&field)? {
            wanted.append(field)?;
        }
    }
    if wanted.is_empty() {
        return Ok(wanted.into_any());
    }
    let as_dict = as_dict.is_truthy()?;
    let value = crate::engine::get_values_from_single(
        py,
        wanted.as_any(),
        Some(&filters),
        doctype.extract()?,
        as_dict,
        debug.is_truthy()?,
        None,
        true,
        false,
        false,
    )?;
    if !as_dict || !value.is_truthy()? {
        return Ok(value);
    }
    // a dict filter answers with the whole document
    let row = value.get_item(0)?;
    let out = f.getattr("_dict")?.call0()?;
    for field in wanted.iter() {
        let v = row.call_method1("get", (&field,))?;
        out.set_item(field, v)?;
    }
    Ok(PyList::new(py, [out])?.into_any())
}

/// `apps.get_apps()`: the apps of the site with an entry on the apps screen that the user may open.
#[pyfunction]
fn apps_get_apps(py: Python<'_>) -> R<'_> {
    let f = frappe(py)?;
    let setup = py.module("frappe.core.doctype.installed_applications.installed_applications")?;
    let out = PyList::empty(py);
    for app in f.getattr("get_installed_apps")?.call0()?.try_iter()? {
        let app = app?;
        let unfinished = !setup
            .getattr("get_setup_wizard_completed_apps")?
            .call0()?
            .contains(&app)?
            && !setup
                .getattr("get_setup_wizard_not_required_apps")?
                .call0()?
                .contains(&app)?;
        if unfinished
            && !f
                .getattr("get_roles")?
                .call0()?
                .contains("System Manager")?
        {
            continue;
        }
        if app.eq("frappe")? {
            continue;
        }
        let entries = f.getattr("get_hooks")?.call(
            ("add_to_apps_screen",),
            Some(&kw(py, &[("app_name", app.clone())])?),
        )?;
        for entry in entries.try_iter()? {
            let entry = entry?;
            let path = get(&entry, "has_permission")?;
            match apps_screen_entry(py, &app, &entry, &path) {
                Ok(Some(row)) => out.append(row)?,
                Ok(None) => {}
                // A path that is not built is never logged as a hook that failed.
                Err(e)
                    if !e.is_instance_of::<PyException>(py)
                        || e.is_instance_of::<PyNotImplementedError>(py) =>
                {
                    return Err(e)
                }
                Err(e) => {
                    let title = format!(
                        "Failed to call has_permission hook ({}) for {}",
                        path.str()?,
                        app.str()?
                    );
                    crate::jobs::log_error_for(py, &title, &e)?;
                }
            }
        }
    }
    Ok(out.into_any())
}

/// One entry of `add_to_apps_screen` (apps.py:54-72), or None when its hook refuses the user.
fn apps_screen_entry<'py>(
    py: Python<'py>,
    app: &Bound<'py, PyAny>,
    entry: &Bound<'py, PyAny>,
    path: &Bound<'py, PyAny>,
) -> PyResult<Option<Bound<'py, PyDict>>> {
    let f = frappe(py)?;
    if path.is_truthy()?
        && !py
            .module("frappe.apps")?
            .getattr("_has_permission")?
            .call1((path,))?
            .is_truthy()?
    {
        return Ok(None);
    }
    let translate = f.getattr("_")?;
    let text = get(entry, "setup_wizard_text")?;
    let text = if text.is_truthy()? {
        translate.call1((text,))?
    } else {
        none(py)
    };
    kw(
        py,
        &[
            ("name", app.clone()),
            ("logo", get(entry, "logo")?),
            ("title", translate.call1((get(entry, "title")?,))?),
            ("route", get(entry, "route")?),
            ("setup_wizard_text", text),
        ],
    )
    .map(Some)
}

/// A Response with the file `body` under `filename` (response.py:109-143).
fn file_response<'py>(
    py: Python<'py>,
    mimetype: Bound<'py, PyAny>,
    filename: Bound<'py, PyAny>,
    disposition: Bound<'py, PyAny>,
    body: Bound<'py, PyAny>,
) -> R<'py> {
    let response = py
        .module("werkzeug.wrappers")?
        .getattr("Response")?
        .call0()?;
    response.setattr("mimetype", mimetype)?;
    let filename = filename
        .call_method1("encode", ("utf-8",))?
        .call_method1("decode", ("unicode-escape", "ignore"))?;
    response.getattr("headers")?.call_method(
        "add",
        ("Content-Disposition", disposition),
        Some(&kw(py, &[("filename", filename)])?),
    )?;
    response.setattr("data", body)?;
    Ok(response)
}

/// `as_raw` (response.py:129-143): the answer of type `download`.
pub(crate) fn as_raw(py: Python<'_>) -> R<'_> {
    let given = local(py)?.getattr("response")?;
    let filename = given.get_item("filename")?;
    let mut mimetype = get(&given, "content_type")?;
    if !mimetype.is_truthy()? {
        mimetype = py
            .module("mimetypes")?
            .call_method1("guess_type", (&filename,))?
            .get_item(0)?;
    }
    if !mimetype.is_truthy()? {
        mimetype = s(py, "application/unknown");
    }
    let shown = given.call_method1("get", ("display_content_as", "attachment"))?;
    file_response(
        py,
        mimetype,
        filename,
        shown,
        given.get_item("filecontent")?,
    )
}

/// `as_csv` (response.py:109-116).
pub(crate) fn as_csv(py: Python<'_>) -> R<'_> {
    let given = local(py)?.getattr("response")?;
    let filename = s(py, &format!("{}.csv", given.get_item("doctype")?.str()?));
    let body = given.get_item("result")?;
    file_response(py, s(py, "text/csv"), filename, s(py, "attachment"), body)
}

pub(crate) fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_function(wrap_pyfunction!(utils_get_safe_filters, module)?)?;
    module.add_function(wrap_pyfunction!(reportview_get_count, module)?)?;
    module.add_function(wrap_pyfunction!(client_get_count, module)?)?;
    module.add_function(wrap_pyfunction!(client_get_value, module)?)?;
    module.add_function(wrap_pyfunction!(client_filter_fieldnames, module)?)?;
    module.add_function(wrap_pyfunction!(client_get_single_values, module)?)?;
    module.add_function(wrap_pyfunction!(apps_get_apps, module)?)?;
    Ok(())
}
