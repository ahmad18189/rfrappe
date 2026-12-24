//! `frappe.desk.search` (frappe:frappe/desk/search.py) for Link fields and the search box:
//! `search_link`, `search_widget`, `get_std_fields_list`, `build_for_autosuggest`, the image
//! lookup, the `ignore_user_permissions` check, relevance sorting and the translated-DocType
//! paging (BOT-03 batch 5a), with `frappe.respond_as_web_page` and
//! `frappe.desk.form.linked_with.get_parent_doctypes`.

use crate::desk::{int, json_loads, list_of_set, none, not_built, throw_obj, tr, tr_fmt};
use crate::engine::Truth;
use crate::imports::Modules;
use crate::utils::{frappe, kw, s, R};
use frappe_core::desk::PAGE_LENGTH_FOR_LINK_VALIDATION;
use pyo3::prelude::*;
use pyo3::types::{PyBool, PyDict, PyList, PySet, PyString, PyTuple};

fn b(py: Python<'_>, v: bool) -> Bound<'_, PyAny> {
    PyBool::new(py, v).to_owned().into_any()
}

fn truthy(o: &Option<Bound<'_, PyAny>>) -> PyResult<bool> {
    match o {
        Some(v) => v.is_truthy(),
        None => Ok(false),
    }
}

fn opt<'py>(py: Python<'py>, o: &Option<Bound<'py, PyAny>>) -> Bound<'py, PyAny> {
    o.clone().unwrap_or_else(|| none(py))
}

/// `sanitize_searchfield(searchfield)` (search.py:23-28).
#[pyfunction]
fn search_sanitize_searchfield(py: Python<'_>, searchfield: Bound<'_, PyAny>) -> PyResult<()> {
    if !searchfield.is_truthy()? {
        return Ok(());
    }
    let pattern = py
        .module("frappe.database.schema")?
        .getattr("SPECIAL_CHAR_PATTERN")?;
    if !pattern.call_method1("search", (&searchfield,))?.is_none() {
        let msg = tr_fmt(py, "Invalid Search Field {0}", (searchfield,))?;
        return Err(throw_obj(py, &msg, Some("DataError"), None));
    }
    Ok(())
}

/// `get_std_fields_list(meta, key)` (search.py:482-497).
#[pyfunction]
fn search_get_std_fields_list<'py>(
    py: Python<'py>,
    meta: Bound<'py, PyAny>,
    key: Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyList>> {
    let sflist = PyList::new(py, ["name"])?;
    let title_field = meta.getattr("title_field")?;
    if title_field.is_truthy()? && !sflist.contains(&title_field)? {
        sflist.append(&title_field)?;
    }
    if !sflist.contains(&key)? {
        sflist.append(&key)?;
    }
    let search_fields = meta.getattr("search_fields")?;
    if search_fields.is_truthy()? {
        for d in search_fields.call_method1("split", (",",))?.try_iter()? {
            let d = d?.call_method0("strip")?;
            if !sflist.contains(&d)? {
                sflist.append(d)?;
            }
        }
    }
    Ok(sflist)
}

/// `make_dict_from_filter_list(filters)` (search.py:113-122).
fn make_dict_from_filter_list<'py>(py: Python<'py>, filters: &Bound<'py, PyAny>) -> R<'py> {
    let out = PyDict::new(py);
    for f in filters.try_iter()? {
        let f = f?;
        let (fieldname, operator, value) = (f.get_item(1)?, f.get_item(2)?, f.get_item(3)?);
        if operator.eq("=")? {
            out.set_item(fieldname, value)?;
        } else {
            out.set_item(fieldname, PyList::new(py, [operator, value])?)?;
        }
    }
    Ok(out.into_any())
}

/// `relevance_sorter(key, query, as_dict)` (search.py:541-544).
fn relevance_key<'py>(
    py: Python<'py>,
    key: &Bound<'py, PyAny>,
    query: &Bound<'py, PyAny>,
    as_dict: bool,
) -> R<'py> {
    let f = frappe(py)?;
    let raw = if as_dict {
        key.getattr("name")?
    } else {
        key.get_item(0)?
    };
    let name = f.getattr("cstr")?.call1((raw,))?;
    let value = f.getattr("_")?.call1((&name,))?;
    let q = query.call_method0("casefold")?;
    let mut any = false;
    for text in [&name, &value] {
        if text
            .call_method0("casefold")?
            .call_method1("startswith", (&q,))?
            .is_truthy()?
        {
            any = true;
            break;
        }
    }
    Ok(PyTuple::new(py, [b(py, !any), value])?.into_any())
}

/// `sorted(values, key=lambda x: relevance_sorter(x, txt, as_dict))`: Python's stable sort on
/// the same keys, the original index breaking ties as stability does.
fn sort_by_relevance<'py>(
    py: Python<'py>,
    values: &Bound<'py, PyAny>,
    txt: &Bound<'py, PyAny>,
    as_dict: bool,
) -> R<'py> {
    let decorated = PyList::empty(py);
    for (i, v) in values.try_iter()?.enumerate() {
        let v = v?;
        let k = relevance_key(py, &v, txt, as_dict)?;
        decorated.append(PyTuple::new(py, [k, i.into_pyobject(py)?.into_any(), v])?)?;
    }
    let key = py.module("operator")?.call_method1("itemgetter", (0, 1))?;
    let sorted = py
        .module("builtins")?
        .getattr("sorted")?
        .call((decorated,), Some(&kw(py, &[("key", key)])?))?;
    let out = PyList::empty(py);
    for item in sorted.try_iter()? {
        out.append(item?.get_item(2)?)?;
    }
    Ok(out.into_any())
}

/// `filter_translated(values, txt, as_dict)` (search.py:547-557).
fn filter_translated<'py>(
    py: Python<'py>,
    values: &Bound<'py, PyAny>,
    txt: &Bound<'py, PyAny>,
    as_dict: bool,
) -> R<'py> {
    let f = frappe(py)?;
    let re = py.module("re")?;
    let pattern = re.call_method1("escape", (txt,))?.add(".*")?;
    let ignorecase = re.getattr("IGNORECASE")?;
    let out = PyList::empty(py);
    for result in values.try_iter()? {
        let result = result?;
        let cells = if as_dict {
            result.call_method0("values")?
        } else {
            result.clone()
        };
        let mut hit = false;
        'cells: for value in cells.try_iter()? {
            let text = f.getattr("cstr")?.call1((value?,))?;
            let translated = f.getattr("_")?.call1((&text,))?;
            for t in [text, f.getattr("cstr")?.call1((translated,))?] {
                if !re
                    .call_method1("search", (&pattern, t, &ignorecase))?
                    .is_none()
                {
                    hit = true;
                    break 'cells;
                }
            }
        }
        if hit {
            out.append(result)?;
        }
    }
    Ok(out.into_any())
}

/// `page_translated(values, txt, as_dict, start, page_length)` (search.py:351-356).
fn page_translated<'py>(
    py: Python<'py>,
    values: &Bound<'py, PyAny>,
    txt: &Bound<'py, PyAny>,
    as_dict: bool,
    start: &Bound<'py, PyAny>,
    page_length: &Bound<'py, PyAny>,
) -> R<'py> {
    let values = filter_translated(py, values, txt, as_dict)?;
    let values = sort_by_relevance(py, &values, txt, as_dict)?;
    // Python's ints: a request may ask for a page past 64 bits, which is empty or the whole rest.
    let page = crate::utils::builtin(py, "slice")?.call1((start, start.add(page_length)?))?;
    values.get_item(page)
}

/// `get_parent_doctypes(child_doctypes, without_ignore_user_permissions_enabled=False)`
/// (frappe:frappe/desk/form/linked_with.py:953-969) with `get_custom_fields_of_existing_doctypes`
/// (:1051-1060).
#[pyfunction]
#[pyo3(signature = (child_doctypes, without_ignore_user_permissions_enabled=Truth(false)))]
pub(crate) fn linked_with_get_parent_doctypes<'py>(
    py: Python<'py>,
    child_doctypes: Bound<'py, PyAny>,
    without_ignore_user_permissions_enabled: Truth,
) -> PyResult<Bound<'py, PyDict>> {
    let f = frappe(py)?;
    let parents = PyDict::new(py);
    for child in child_doctypes.try_iter()? {
        parents.set_item(child?, PyList::empty(py))?;
    }
    if parents.is_empty() {
        return Ok(parents);
    }
    let keys = PyList::new(py, parents.keys())?;
    let filters = PyList::new(
        py,
        [
            PyList::new(
                py,
                [
                    s(py, "fieldtype"),
                    s(py, "in"),
                    py.module("frappe.model")?.getattr("table_fields")?,
                ],
            )?,
            PyList::new(py, [s(py, "options"), s(py, "in"), keys.into_any()])?,
        ],
    )?;
    if without_ignore_user_permissions_enabled.0 {
        filters.append(PyList::new(
            py,
            [s(py, "ignore_user_permissions"), s(py, "!="), int(py, 1)],
        )?)?;
    }
    let get_all = f.getattr("get_all")?;
    let rows = get_all.call(
        ("DocField",),
        Some(&kw(
            py,
            &[
                ("filters", filters.clone().into_any()),
                ("fields", PyList::new(py, ["parent", "options"])?.into_any()),
            ],
        )?),
    )?;
    // get_custom_fields_of_existing_doctypes(filters, fields=["dt as parent", "options"])
    let custom = get_all.call(
        ("Custom Field",),
        Some(&kw(
            py,
            &[
                ("filters", filters.into_any()),
                (
                    "fields",
                    PyList::new(py, ["dt as parent", "options"])?.into_any(),
                ),
            ],
        )?),
    )?;
    let custom = if custom.is_truthy()? {
        let names = PySet::empty(py)?;
        for row in custom.try_iter()? {
            names.add(row?.getattr("parent")?)?;
        }
        let filt = PyDict::new(py);
        filt.set_item("name", PyTuple::new(py, [s(py, "in"), names.into_any()])?)?;
        let existing = PySet::new(
            py,
            get_all
                .call(
                    ("DocType",),
                    Some(&kw(
                        py,
                        &[("filters", filt.into_any()), ("pluck", s(py, "name"))],
                    )?),
                )?
                .try_iter()?
                .collect::<PyResult<Vec<_>>>()?,
        )?;
        let kept = PyList::empty(py);
        for row in custom.try_iter()? {
            let row = row?;
            if existing.contains(row.getattr("parent")?)? {
                kept.append(row)?;
            }
        }
        kept.into_any()
    } else {
        custom
    };
    let rows = rows.add(custom)?;
    for row in rows.try_iter()? {
        let row = row?;
        parents
            .as_any()
            .get_item(row.getattr("options")?)?
            .call_method1("append", (row.getattr("parent")?,))?;
    }
    Ok(parents)
}

/// `can_fill_form(doctype)` (search.py:472-479).
fn can_fill_form(py: Python<'_>, doctype: &Bound<'_, PyAny>) -> PyResult<bool> {
    let f = frappe(py)?;
    let forms = if f.getattr("is_table")?.call1((doctype,))?.is_truthy()? {
        linked_with_get_parent_doctypes(py, PyList::new(py, [doctype])?.into_any(), Truth(false))?
            .as_any()
            .get_item(doctype)?
    } else {
        PyList::new(py, [doctype])?.into_any()
    };
    let has_permission = py.module("frappe.permissions")?.getattr("has_permission")?;
    for form in forms.try_iter()? {
        let form = form?;
        for ptype in ["create", "write"] {
            if has_permission
                .call(
                    (&form, ptype),
                    Some(&kw(py, &[("print_logs", b(py, false))])?),
                )?
                .is_truthy()?
            {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

fn uip_throw(py: Python<'_>, msg: Bound<'_, PyAny>) -> PyErr {
    match tr(py, "Error validating \"Ignore User Permissions\"") {
        Ok(title) => throw_obj(py, &msg, None, Some(&title)),
        Err(e) => e,
    }
}

fn can_search(fields: &[&Bound<'_, PyAny>]) -> PyResult<bool> {
    for field in fields {
        if field.getattr("read_only")?.is_truthy()? || field.getattr("hidden")?.is_truthy()? {
            return Ok(false);
        }
    }
    Ok(true)
}

fn label_ctx<'py>(
    py: Python<'py>,
    link_field: &Bound<'py, PyAny>,
    link_fieldname: &Bound<'py, PyAny>,
    field_doctype: &Bound<'py, PyAny>,
) -> R<'py> {
    let f = frappe(py)?;
    let label = link_field.getattr("label")?;
    let label = if label.is_truthy()? {
        label
    } else {
        link_fieldname.clone()
    };
    let t = f.getattr("_")?.call(
        (label,),
        Some(&kw(py, &[("context", field_doctype.clone())])?),
    )?;
    f.getattr("bold")?.call1((t,))
}

fn bold_tr<'py>(py: Python<'py>, v: &Bound<'py, PyAny>) -> R<'py> {
    let f = frappe(py)?;
    f.getattr("bold")?.call1((f.getattr("_")?.call1((v,))?,))
}

/// `validate_ignore_user_permissions(form_doctype, link_fieldname, link_doctype)`
/// (search.py:359-469).
fn validate_ignore_user_permissions(
    py: Python<'_>,
    form_doctype: &Bound<'_, PyAny>,
    link_fieldname: &Bound<'_, PyAny>,
    link_doctype: &Bound<'_, PyAny>,
) -> PyResult<bool> {
    let f = frappe(py)?;
    if !can_fill_form(py, form_doctype)? {
        return Ok(false);
    }
    let get_meta = f.getattr("get_meta")?;
    let meta = get_meta.call1((form_doctype,))?;
    let mut matched_child_field: Option<Bound<'_, PyAny>> = None;
    let mut locked_child_field = false;
    for table_field in meta.call_method0("get_table_fields")?.try_iter()? {
        let table_field = table_field?;
        let options = table_field.getattr("options")?;
        if !f
            .getattr("db")?
            .call_method1("exists", ("DocType", &options))?
            .is_truthy()?
        {
            continue;
        }
        let child_field = get_meta
            .call1((&options,))?
            .call_method1("get_field", (link_fieldname,))?;
        if !child_field.is_truthy()? {
            continue;
        }
        let ft = child_field.getattr("fieldtype")?;
        if !(ft.eq("Link")? || ft.eq("Dynamic Link")?) {
            continue;
        }
        if ft.eq("Link")? && child_field.getattr("options")?.ne(link_doctype)? {
            continue;
        }
        if child_field
            .getattr("ignore_user_permissions")?
            .is_truthy()?
        {
            if can_search(&[&table_field, &child_field])? {
                return Ok(true);
            }
            locked_child_field = true;
            continue;
        }
        matched_child_field = Some(child_field);
    }
    let mut link_field = meta.call_method1("get_field", (link_fieldname,))?;
    if link_field.is_truthy()? {
        let ft = link_field.getattr("fieldtype")?;
        if !(ft.eq("Link")? || ft.eq("Dynamic Link")? || ft.eq("Table MultiSelect")?) {
            link_field = none(py);
        }
    }
    let mut field_doctype = form_doctype.clone();
    if locked_child_field
        && !(link_field.is_truthy()?
            && link_field.getattr("ignore_user_permissions")?.is_truthy()?)
    {
        return Ok(false);
    }
    if !link_field.is_truthy()? {
        if let Some(m) = &matched_child_field {
            link_field = m.clone();
            field_doctype = m.getattr("parent")?;
        }
    }
    if !link_field.is_truthy()? {
        for field in meta.getattr("fields")?.try_iter()? {
            let field = field?;
            if field.getattr("fieldtype")?.eq("Link")?
                && field.getattr("options")?.eq(link_doctype)?
                && field.getattr("ignore_user_permissions")?.is_truthy()?
                && can_search(&[&field])?
            {
                return Ok(true);
            }
        }
        let escaped = py
            .module("frappe.utils")?
            .getattr("escape_html")?
            .call1((link_fieldname,))?;
        let msg = tr_fmt(
            py,
            "Field <code>{0}</code> not found in {1}",
            (escaped, bold_tr(py, form_doctype)?),
        )?;
        return Err(uip_throw(py, msg));
    }
    if !can_search(&[&link_field])? {
        return Ok(false);
    }
    let mut ignore_user_permissions = link_field.getattr("ignore_user_permissions")?;
    let mut found_doctype = none(py);
    if link_field.getattr("fieldtype")?.eq("Table MultiSelect")? {
        let child_meta = get_meta.call1((link_field.getattr("options")?,))?;
        let mut child_link_field = None;
        for field in child_meta.getattr("fields")?.try_iter()? {
            let field = field?;
            if field.getattr("fieldtype")?.eq("Link")? {
                child_link_field = Some(field);
                break;
            }
        }
        let Some(child_link_field) = child_link_field else {
            let msg = tr_fmt(
                py,
                "Table MultiSelect requires a table with at least one Link field, but none was found in {0}",
                (bold_tr(py, &link_field.getattr("options")?)?,),
            )?;
            return Err(uip_throw(py, msg));
        };
        found_doctype = child_link_field.getattr("options")?;
        if !ignore_user_permissions.is_truthy()? {
            ignore_user_permissions = child_link_field.getattr("ignore_user_permissions")?;
        }
    }
    if !ignore_user_permissions.is_truthy()? {
        let msg = tr_fmt(
            py,
            "The field {0} in {1} does not allow ignoring user permissions",
            (
                label_ctx(py, &link_field, link_fieldname, &field_doctype)?,
                bold_tr(py, &field_doctype)?,
            ),
        )?;
        return Err(uip_throw(py, msg));
    }
    let ft = link_field.getattr("fieldtype")?;
    if ft.eq("Dynamic Link")? {
        return Ok(true);
    }
    if ft.eq("Link")? {
        found_doctype = link_field.getattr("options")?;
    }
    if found_doctype.ne(link_doctype)? {
        let escaped = py
            .module("frappe.utils")?
            .getattr("escape_html")?
            .call1((link_doctype,))?;
        let msg = tr_fmt(
            py,
            "The field {0} in {1} links to {2} and not {3}",
            (
                label_ctx(py, &link_field, link_fieldname, &field_doctype)?,
                bold_tr(py, &field_doctype)?,
                bold_tr(py, &found_doctype)?,
                f.getattr("bold")?.call1((escaped,))?,
            ),
        )?;
        return Err(uip_throw(py, msg));
    }
    Ok(true)
}

/// `frappe.respond_as_web_page(...)` (frappe:frappe/__init__.py:1278-1333): the response state
/// stock sets. Rendering the page (`build_response("page")`) is not built: RFrappe's response
/// builder raises NotImplementedError for a response of type "page". The Python function passes
/// stock's defaults (`primary_action="/"`, `fullpage=False`, `template="message"`).
#[pyfunction]
#[pyo3(signature = (title, html, success=None, http_status_code=None, context=None,
    indicator_color=None, primary_action=None, primary_label=None, fullpage=None, width=None,
    template=None))]
#[allow(clippy::too_many_arguments)]
pub(crate) fn respond_as_web_page<'py>(
    py: Python<'py>,
    title: Bound<'py, PyAny>,
    html: Bound<'py, PyAny>,
    success: Option<Bound<'py, PyAny>>,
    http_status_code: Option<Bound<'py, PyAny>>,
    context: Option<Bound<'py, PyAny>>,
    indicator_color: Option<Bound<'py, PyAny>>,
    primary_action: Option<Bound<'py, PyAny>>,
    primary_label: Option<Bound<'py, PyAny>>,
    fullpage: Option<Bound<'py, PyAny>>,
    width: Option<Bound<'py, PyAny>>,
    template: Option<Bound<'py, PyAny>>,
) -> PyResult<()> {
    let local = frappe(py)?.getattr("local")?;
    local.setattr("message_title", title)?;
    local.setattr("message", html)?;
    let response = local.getattr("response")?;
    response.set_item("type", "page")?;
    response.set_item("route", opt(py, &template))?;
    local.setattr("no_cache", 1)?;
    if truthy(&http_status_code)? {
        response.set_item("http_status_code", opt(py, &http_status_code))?;
    }
    let context = match context {
        Some(c) if c.is_truthy()? => c,
        _ => PyDict::new(py).into_any(),
    };
    let indicator_color = if truthy(&indicator_color)? {
        opt(py, &indicator_color)
    } else if truthy(&success)? {
        s(py, "green")
    } else if truthy(&http_status_code)? && opt(py, &http_status_code).gt(300)? {
        s(py, "red")
    } else {
        s(py, "blue")
    };
    context.set_item("indicator_color", indicator_color)?;
    context.set_item("primary_label", opt(py, &primary_label))?;
    context.set_item("primary_action", opt(py, &primary_action))?;
    context.set_item("error_code", opt(py, &http_status_code))?;
    context.set_item("fullpage", opt(py, &fullpage))?;
    if truthy(&width)? {
        context.set_item("card_width", opt(py, &width))?;
    }
    response.set_item("context", context)?;
    Ok(())
}

/// Whether a query's ImportError is RFrappe's own missing module of Frappe: stock has every
/// module of its frappe package, so turning that into the 404 page would hide a path RFrappe has
/// not built. It fails visibly instead.
fn rfrappe_missing_module(py: Python<'_>, err: &PyErr) -> PyResult<Option<String>> {
    if !err.is_instance_of::<pyo3::exceptions::PyImportError>(py) {
        return Ok(None);
    }
    let name = err.value(py).getattr("name")?;
    if name.is_none() {
        return Ok(None);
    }
    let name: String = name.extract()?;
    Ok((name == "frappe" || name.starts_with("frappe.")).then_some(name))
}

/// `search_widget(...)` (search.py:126-348).
#[pyfunction]
#[pyo3(signature = (doctype, txt, query=None, searchfield=None, start=None, page_length=None,
    filters=None, filter_fields=None, as_dict=None, reference_doctype=None,
    ignore_user_permissions=None, *, link_fieldname=None, for_link_validation=None,
    query_filters_as_dict=None, keep_order=None))]
#[allow(clippy::too_many_arguments)]
pub(crate) fn search_widget<'py>(
    py: Python<'py>,
    doctype: Bound<'py, PyAny>,
    txt: Bound<'py, PyAny>,
    query: Option<Bound<'py, PyAny>>,
    searchfield: Option<Bound<'py, PyAny>>,
    start: Option<Bound<'py, PyAny>>,
    page_length: Option<Bound<'py, PyAny>>,
    filters: Option<Bound<'py, PyAny>>,
    filter_fields: Option<Bound<'py, PyAny>>,
    as_dict: Option<Bound<'py, PyAny>>,
    reference_doctype: Option<Bound<'py, PyAny>>,
    ignore_user_permissions: Option<Bound<'py, PyAny>>,
    link_fieldname: Option<Bound<'py, PyAny>>,
    for_link_validation: Option<Bound<'py, PyAny>>,
    query_filters_as_dict: Option<Bound<'py, PyAny>>,
    keep_order: Option<Bound<'py, PyAny>>,
) -> R<'py> {
    let f = frappe(py)?;
    let start = start.unwrap_or_else(|| int(py, 0));
    let page_length = opt(py, &page_length); // stock's default 10 is in the Python signature
    let as_dict_obj = as_dict.unwrap_or_else(|| b(py, false));
    let as_dict = as_dict_obj.is_truthy()?;
    let reference_doctype = opt(py, &reference_doctype);
    let link_fieldname = opt(py, &link_fieldname);
    let for_link_validation = truthy(&for_link_validation)?;
    let mut ignore_user_permissions = ignore_user_permissions.unwrap_or_else(|| b(py, false));
    let mut searchfield = opt(py, &searchfield);
    let mut filter_fields = opt(py, &filter_fields);

    if ignore_user_permissions.is_truthy()? {
        if reference_doctype.is_truthy()? && link_fieldname.is_truthy()? {
            ignore_user_permissions = b(
                py,
                validate_ignore_user_permissions(
                    py,
                    &reference_doctype,
                    &link_fieldname,
                    &doctype,
                )?,
            );
        } else {
            f.getattr("logger")?.call0()?.call_method1(
                "error",
                ("setting ignore_user_permissions=True requires reference_doctype and link_fieldname to be set. Ignoring flag.",),
            )?;
            ignore_user_permissions = b(py, false);
        }
    }
    if ignore_user_permissions.is_truthy()? {
        searchfield = none(py);
        filter_fields = none(py);
    }
    let cint = f.getattr("cint")?;
    let start = cint.call1((start,))?;
    let mut page_length = cint.call1((page_length,))?;
    if page_length.le(0)? {
        page_length = int(py, PAGE_LENGTH_FOR_LINK_VALIDATION);
    }
    let mut filters = opt(py, &filters);
    if filters.is_instance_of::<PyString>() {
        filters = json_loads(py, &filters)?;
    }
    if searchfield.is_truthy()? {
        search_sanitize_searchfield(py, searchfield.clone())?;
    }
    if !searchfield.is_truthy()? {
        searchfield = s(py, "name");
    }
    let standard_queries = f.getattr("get_hooks")?.call1(("standard_queries",))?;
    let standard_queries = if standard_queries.is_truthy()? {
        standard_queries
    } else {
        PyDict::new(py).into_any()
    };
    let mut query = opt(py, &query);
    if !query.is_truthy()? && standard_queries.contains(&doctype)? {
        query = standard_queries.get_item(&doctype)?.get_item(-1)?;
    }
    if filters.is_none() {
        filters = PyDict::new(py).into_any();
    }

    if query.is_truthy()? {
        let query = f.getattr("override_whitelisted_method")?.call1((&query,))?;
        let meta = f.getattr("get_meta")?.call1((&doctype,))?;
        let translated = meta.getattr("translated_doctype")?.is_truthy()?;
        let query_txt = if translated { s(py, "") } else { txt.clone() };
        let query_start = if translated {
            int(py, 0)
        } else {
            start.clone()
        };
        let query_page_length = if translated {
            int(py, PAGE_LENGTH_FOR_LINK_VALIDATION)
        } else {
            page_length.clone()
        };
        if f.getattr("sbool")?
            .call1((opt(py, &query_filters_as_dict),))?
            .is_truthy()?
            && filters.is_instance_of::<PyList>()
        {
            filters = make_dict_from_filter_list(py, &filters)?;
        }
        let flags = f.getattr("flags")?;
        if ignore_user_permissions.is_truthy()? {
            flags.setattr("ignore_user_permissions_for_doctype", &doctype)?;
        }
        let outcome = (|| -> R<'py> {
            f.getattr("is_whitelisted")?
                .call1((f.getattr("get_attr")?.call1((&query,))?,))?;
            f.getattr("call")?.call(
                (
                    &query,
                    &doctype,
                    query_txt,
                    &searchfield,
                    query_start,
                    query_page_length,
                    &filters,
                ),
                Some(&kw(
                    py,
                    &[
                        ("as_dict", as_dict_obj.clone()),
                        ("reference_doctype", reference_doctype.clone()),
                        ("ignore_user_permissions", ignore_user_permissions.clone()),
                        ("link_fieldname", link_fieldname.clone()),
                    ],
                )?),
            )
        })();
        flags.setattr("ignore_user_permissions_for_doctype", none(py))?;
        let values = match outcome {
            Ok(v) => v,
            Err(e) => {
                if let Some(module) = rfrappe_missing_module(py, &e)? {
                    let err = not_built(&format!(
                        "search_widget's query {} (module {module} of Frappe)",
                        query.str()?
                    ));
                    err.set_cause(py, Some(e));
                    return Err(err);
                }
                let caught = e.is_instance(py, &f.getattr("PermissionError")?)
                    || e.is_instance(py, &f.getattr("AppNotInstalledError")?)
                    || e.is_instance_of::<pyo3::exceptions::PyImportError>(py);
                if !caught {
                    return Err(e);
                }
                let dev = f
                    .getattr("local")?
                    .getattr("conf")?
                    .getattr("developer_mode")?;
                if dev.is_truthy()? {
                    return Err(e);
                }
                f.getattr("respond_as_web_page")?.call(
                    (),
                    Some(&kw(
                        py,
                        &[
                            ("title", s(py, "Invalid Method")),
                            ("html", s(py, "Method not found")),
                            ("indicator_color", s(py, "red")),
                            ("http_status_code", int(py, 404)),
                        ],
                    )?),
                )?;
                return Ok(PyList::empty(py).into_any());
            }
        };
        if !for_link_validation && translated {
            return page_translated(py, &values, &txt, as_dict, &start, &page_length);
        }
        return Ok(values);
    }

    let meta = f.getattr("get_meta")?.call1((&doctype,))?;
    let translated = meta.getattr("translated_doctype")?.is_truthy()?;
    let mut include_disabled = false;
    if filters.is_instance_of::<PyDict>() {
        if filters.contains("include_disabled")? {
            if filters.get_item("include_disabled")?.eq(1)? {
                include_disabled = true;
            }
            filters.call_method1("pop", ("include_disabled",))?;
        }
        let make = py
            .module("frappe.utils.data")?
            .getattr("make_filter_tuple")?;
        let list = PyList::empty(py);
        for item in filters.call_method0("items")?.try_iter()? {
            let item = item?;
            list.append(make.call1((&doctype, item.get_item(0)?, item.get_item(1)?))?)?;
        }
        filters = list.into_any();
    }
    if for_link_validation {
        filters.call_method1(
            "append",
            (PyList::new(
                py,
                [doctype.clone(), s(py, "name"), s(py, "="), txt.clone()],
            )?,),
        )?;
    }
    let or_filters = PyList::empty(py);
    if txt.is_truthy()? {
        const FIELD_TYPES: [&str; 9] = [
            "Autocomplete",
            "Data",
            "Text",
            "Small Text",
            "Long Text",
            "Link",
            "Select",
            "Read Only",
            "Text Editor",
        ];
        let search_fields = PyList::new(py, ["name"])?;
        let title_field = meta.getattr("title_field")?;
        if title_field.is_truthy()? {
            search_fields.append(&title_field)?;
        }
        if meta.getattr("search_fields")?.is_truthy()? {
            for sf in meta.call_method0("get_search_fields")?.try_iter()? {
                search_fields.append(sf?)?;
            }
        }
        for sf in search_fields.iter() {
            let stripped = sf.call_method0("strip")?;
            let fmeta = meta.call_method1("get_field", (&stripped,))?;
            let typed = fmeta.is_truthy()? && {
                let ft = fmeta.getattr("fieldtype")?;
                let mut hit = false;
                for t in FIELD_TYPES {
                    if ft.eq(t)? {
                        hit = true;
                        break;
                    }
                }
                hit
            };
            if !translated && (sf.eq("name")? || typed) {
                let like = s(py, "%").add(&txt)?.add("%")?;
                or_filters.append(PyList::new(
                    py,
                    [doctype.clone(), stripped, s(py, "like"), like],
                )?)?;
            }
        }
    }
    if !include_disabled {
        for (fieldname, op) in [("enabled", "="), ("disabled", "!=")] {
            let cond = PyDict::new(py);
            cond.set_item("fieldname", fieldname)?;
            cond.set_item("fieldtype", "Check")?;
            if meta.call_method1("get", ("fields", cond))?.is_truthy()? {
                filters.call_method1(
                    "append",
                    (PyList::new(
                        py,
                        [doctype.clone(), s(py, fieldname), s(py, op), int(py, 1)],
                    )?,),
                )?;
            }
        }
    }
    let key = if searchfield.is_truthy()? {
        searchfield.clone()
    } else {
        s(py, "name")
    };
    let mut fields = search_get_std_fields_list(py, meta.clone(), key)?.into_any();
    if filter_fields.is_truthy()? {
        let joined = fields.add(json_loads(py, &filter_fields)?)?;
        fields = list_of_set(py, &joined)?.into_any();
    }
    let formatted = PyList::empty(py);
    for field in fields.try_iter()? {
        formatted.append(field?.call_method0("strip")?)?;
    }
    let title_field = meta.getattr("title_field")?;
    if meta.getattr("show_title_field_in_link")?.is_truthy()? && title_field.is_truthy()? {
        formatted.insert(1, format!("{} as label", title_field.str()?))?;
    }
    let order_by_meta = py
        .module("frappe.model.db_query")?
        .getattr("get_order_by")?
        .call1((&doctype, &meta))?;
    let mut order_by = format!(
        "idx desc, {}, `tab{}`.`name` asc",
        order_by_meta.str()?,
        doctype.str()?
    );
    let add_relevance = txt.is_truthy()? && !for_link_validation && !translated;
    if add_relevance {
        let cleaned = if txt.is_truthy()? {
            txt.clone()
        } else {
            s(py, "")
        }
        .call_method1("replace", ("%", ""))?
        .call_method1("replace", ("@", ""))?;
        let escaped = f.getattr("db")?.call_method1("escape", (cleaned,))?;
        let locate = PyDict::new(py);
        locate.set_item("LOCATE", PyList::new(py, [escaped, s(py, "name")])?)?;
        let nullif = PyDict::new(py);
        nullif.set_item("NULLIF", PyList::new(py, [locate.into_any(), int(py, 0)])?)?;
        let div = PyDict::new(py);
        div.set_item("DIV", PyList::new(py, [int(py, 1), nullif.into_any()])?)?;
        let relevance = PyDict::new(py);
        relevance.set_item("IFNULL", PyList::new(py, [div.into_any(), int(py, -9999)])?)?;
        relevance.set_item("as", "_relevance")?;
        formatted.append(relevance)?;
        order_by = format!("_relevance desc, {order_by}");
    }
    let values = f.getattr("get_list")?.call(
        (&doctype,),
        Some(&kw(
            py,
            &[
                ("filters", filters),
                ("fields", formatted.into_any()),
                ("or_filters", or_filters.into_any()),
                (
                    "limit_start",
                    if translated {
                        int(py, 0)
                    } else {
                        start.clone()
                    },
                ),
                (
                    "limit_page_length",
                    if translated {
                        none(py)
                    } else {
                        page_length.clone()
                    },
                ),
                ("order_by", s(py, &order_by)),
                ("ignore_permissions", b(py, doctype.eq("DocType")?)),
                ("ignore_user_permissions", ignore_user_permissions),
                ("reference_doctype", reference_doctype),
                ("as_list", b(py, !as_dict)),
                ("strict", b(py, false)),
            ],
        )?),
    )?;
    let mut values = values;
    if !for_link_validation {
        if translated {
            values = page_translated(py, &values, &txt, as_dict, &start, &page_length)?;
        } else if !truthy(&keep_order)? {
            values = sort_by_relevance(py, &values, &txt, as_dict)?;
        }
        if add_relevance {
            if as_dict {
                for r in values.try_iter()? {
                    r?.call_method1("pop", ("_relevance", none(py)))?;
                }
            } else {
                let trimmed = PyList::empty(py);
                for r in values.try_iter()? {
                    trimmed.append(r?.get_item(pyo3::types::PySlice::new(py, 0, -1, 1))?)?;
                }
                values = trimmed.into_any();
            }
        }
    }
    Ok(values)
}

/// `build_for_autosuggest(res, doctype)` (search.py:500-530).
#[pyfunction]
fn search_build_for_autosuggest<'py>(
    py: Python<'py>,
    res: Bound<'py, PyAny>,
    doctype: Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyList>> {
    let f = frappe(py)?;
    let meta = f.getattr("get_meta")?.call1((&doctype,))?;
    let translated = meta.getattr("translated_doctype")?.is_truthy()?;
    let cstr = f.getattr("cstr")?;
    let translate = f.getattr("_")?;
    let unique = py.module("frappe.utils")?.getattr("unique")?;
    let to_string = |parts: &Bound<'py, PyAny>| -> R<'py> {
        let items = PyList::empty(py);
        for part in parts.try_iter()? {
            let part = part?;
            if part.is_truthy()? {
                let text = cstr.call1((part,))?;
                items.append(if translated {
                    translate.call1((text,))?
                } else {
                    text
                })?;
            }
        }
        s(py, ", ").call_method1("join", (unique.call1((items,))?,))
    };
    let tail = pyo3::types::PySlice::new(py, 1, isize::MAX, 1);
    let results = PyList::empty(py);
    if meta.getattr("show_title_field_in_link")?.is_truthy()? {
        for item in res.try_iter()? {
            let mut item = PyList::new(py, item?.try_iter()?.collect::<PyResult<Vec<_>>>()?)?;
            if item.len() == 1 {
                let first = item.get_item(0)?;
                item = PyList::new(py, [first.clone(), first])?;
            }
            let label = if translated {
                translate.call1((item.get_item(1)?,))?
            } else {
                item.get_item(1)?
            };
            item.set_item(1, item.get_item(0)?)?;
            if item.len() >= 3 && item.get_item(2)?.eq(&label)? {
                item.del_item(2)?;
            }
            let row = PyDict::new(py);
            row.set_item("value", item.get_item(0)?)?;
            row.set_item("description", to_string(&item.as_any().get_item(&tail)?)?)?;
            if label.is_truthy()? {
                row.set_item("label", label)?;
            }
            results.append(row)?;
        }
    } else {
        for item in res.try_iter()? {
            let item = item?;
            let first = item.get_item(0)?;
            let label = if translated {
                translate.call1((&first,))?
            } else {
                first.clone()
            };
            let row = PyDict::new(py);
            row.set_item("value", first)?;
            row.set_item("description", to_string(&item.get_item(&tail)?)?)?;
            row.set_item("label", label)?;
            results.append(row)?;
        }
    }
    Ok(results)
}

/// `get_image_field(doctype)` (search.py:76-90).
fn get_image_field<'py>(
    py: Python<'py>,
    doctype: &Bound<'py, PyAny>,
) -> PyResult<Option<Bound<'py, PyAny>>> {
    let f = frappe(py)?;
    if f.getattr("only_has_select_perm")?
        .call1((doctype,))?
        .is_truthy()?
        || !f
            .getattr("has_permission")?
            .call1((doctype, "read"))?
            .is_truthy()?
    {
        return Ok(None);
    }
    let meta = f.getattr("get_meta")?.call1((doctype,))?;
    let image_field = meta.getattr("image_field")?;
    if !image_field.is_truthy()? {
        return Ok(None);
    }
    let df = meta.call_method1("get_field", (&image_field,))?;
    if !df.is_truthy()? {
        return Ok(None);
    }
    if let Some(v) = df.getattr_opt("is_virtual")? {
        if v.is_truthy()? {
            return Ok(None);
        }
    }
    let permlevel = df.getattr("permlevel")?;
    if permlevel.is_truthy()?
        && !meta
            .call_method1("get_permlevel_access", ("read",))?
            .contains(&permlevel)?
    {
        return Ok(None);
    }
    Ok(Some(image_field))
}

/// `add_images(rows, doctype)` (search.py:93-110).
fn add_images(
    py: Python<'_>,
    rows: &Bound<'_, PyList>,
    doctype: &Bound<'_, PyAny>,
) -> PyResult<()> {
    let Some(image_field) = get_image_field(py, doctype)? else {
        return Ok(());
    };
    if rows.is_empty() {
        return Ok(());
    }
    let names = PyList::empty(py);
    for r in rows.iter() {
        names.append(r.get_item("value")?)?;
    }
    let filters = PyDict::new(py);
    filters.set_item("name", PyList::new(py, [s(py, "in"), names.into_any()])?)?;
    let found = frappe(py)?.getattr("get_list")?.call(
        (doctype,),
        Some(&kw(
            py,
            &[
                ("filters", filters.into_any()),
                (
                    "fields",
                    PyList::new(py, [s(py, "name"), image_field])?.into_any(),
                ),
                ("as_list", b(py, true)),
            ],
        )?),
    )?;
    let images = py.module("builtins")?.getattr("dict")?.call1((found,))?;
    for row in rows.iter() {
        let image = images.call_method1("get", (row.get_item("value")?,))?;
        if image.is_truthy()? {
            row.set_item("image", image)?;
        }
    }
    Ok(())
}

/// `search_link(...)` (search.py:39-73) without its `http_cache`, which stays on the Python
/// function.
#[pyfunction]
#[pyo3(signature = (doctype, txt, query=None, filters=None, page_length=None, searchfield=None,
    reference_doctype=None, ignore_user_permissions=None, *, link_fieldname=None, start=None,
    include_image=None, keep_order=None))]
#[allow(clippy::too_many_arguments)]
fn search_link<'py>(
    py: Python<'py>,
    doctype: Bound<'py, PyAny>,
    txt: Bound<'py, PyAny>,
    query: Option<Bound<'py, PyAny>>,
    filters: Option<Bound<'py, PyAny>>,
    page_length: Option<Bound<'py, PyAny>>,
    searchfield: Option<Bound<'py, PyAny>>,
    reference_doctype: Option<Bound<'py, PyAny>>,
    ignore_user_permissions: Option<Bound<'py, PyAny>>,
    link_fieldname: Option<Bound<'py, PyAny>>,
    start: Option<Bound<'py, PyAny>>,
    include_image: Option<Bound<'py, PyAny>>,
    keep_order: Option<Bound<'py, PyAny>>,
) -> PyResult<Bound<'py, PyList>> {
    let f = frappe(py)?;
    let sbool = f.getattr("sbool")?;
    let start = f
        .getattr("cint")?
        .call1((start.unwrap_or_else(|| int(py, 0)),))?;
    let keep = sbool.call1((keep_order.unwrap_or_else(|| b(py, false)),))?;
    let results = search_widget(
        py,
        doctype.clone(),
        txt.call_method0("strip")?,
        query,
        searchfield,
        Some(start),
        page_length,
        filters,
        None,
        None,
        reference_doctype,
        Some(ignore_user_permissions.unwrap_or_else(|| b(py, false))),
        link_fieldname,
        None,
        None,
        Some(keep),
    )?;
    let rows = search_build_for_autosuggest(py, results, doctype.clone())?;
    if sbool
        .call1((include_image.unwrap_or_else(|| b(py, false)),))?
        .is_truthy()?
    {
        add_images(py, &rows, &doctype)?;
    }
    Ok(rows)
}

#[pyfunction]
fn search_relevance_sorter<'py>(
    py: Python<'py>,
    key: Bound<'py, PyAny>,
    query: Bound<'py, PyAny>,
    as_dict: Bound<'py, PyAny>,
) -> R<'py> {
    relevance_key(py, &key, &query, as_dict.is_truthy()?)
}

pub(crate) fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_function(wrap_pyfunction!(search_sanitize_searchfield, module)?)?;
    module.add_function(wrap_pyfunction!(search_get_std_fields_list, module)?)?;
    module.add_function(wrap_pyfunction!(search_widget, module)?)?;
    module.add_function(wrap_pyfunction!(search_build_for_autosuggest, module)?)?;
    module.add_function(wrap_pyfunction!(search_link, module)?)?;
    module.add_function(wrap_pyfunction!(search_relevance_sorter, module)?)?;
    module.add_function(wrap_pyfunction!(linked_with_get_parent_doctypes, module)?)?;
    module.add_function(wrap_pyfunction!(respond_as_web_page, module)?)?;
    let _ = not_built;
    Ok(())
}
