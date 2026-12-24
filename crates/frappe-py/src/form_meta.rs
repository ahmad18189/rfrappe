//! BOT-03 batch 5c: a DocType's form bundle. `Meta.as_dict` and the dashboard links
//! (frappe:frappe/model/meta.py:180-181, 765-846, 1077-1101), `FormMeta` with its scripts,
//! templates, print formats, workflow and Kanban fields (frappe:frappe/desk/form/meta.py), and
//! the text helpers they read files with (frappe:frappe/model/utils/__init__.py:57-92,
//! frappe:frappe/bundler.py:566-581, frappe:frappe/utils/__init__.py:656-659, 784-798).
//!
//! What a bundle keeps between requests is decision 0007, B2: only what stock's `FormMeta` adds to
//! Meta, for DocTypes that are no child tables, under a key of RFrappe's own beside stock's
//! `doctype_form_meta::{doctype}`, so every stock path that deletes stock's key deletes it too.
//! Fields come from Meta on every call.
//!
//! Frappe's own form scripts are files stock ships beside its DocTypes. RFrappe does not have
//! them: a bundle that needs one fails visibly.

use crate::desk_assign::{b, db, is_exc, mattr, none, throw, tr};
use crate::engine::Truth;
use crate::shared_value::refused_type;
use crate::utils::{frappe, kw, s, R};
use pyo3::exceptions::{PyImportError, PyNotImplementedError, PyValueError};
use pyo3::prelude::*;
use pyo3::types::{PyDict, PyList, PyModule, PySet, PyTuple};

const META: &str = "frappe.model.meta";
const FORM_META: &str = "frappe.desk.form.meta";
const MODEL_UTILS: &str = "frappe.model.utils";
const MODULES: &str = "frappe.modules.utils";

/// Frappe's DocTypes without a form script, style, list, tree, calendar, Kanban or HTML file in
/// their folder (frappe:frappe/*/doctype/*; SMS Settings has an empty `sms_settings.js`): their
/// bundle needs no file RFrappe lacks.
const FRAPPE_DOCTYPES_WITHOUT_FORM_FILES: &[&str] = &[
    "Automation Event Subscription",
    "Automation Settings",
    "Custom Workspace",
    "Dock",
    "Flow Agent Memory",
    "Flow Knowledge Base",
    "Flow Knowledge Chunk",
    "Flow Knowledge Settings",
    "Flow Settings",
    "Flow Skill",
    "Flow Trigger",
    "Print Format Snippet",
    "SMS Settings",
    "Sidebar Item Type",
    "Studio App File",
    "Unhandled Email",
];

fn dunder_dict<'py>(o: &Bound<'py, PyAny>) -> PyResult<Bound<'py, PyDict>> {
    Ok(o.getattr("__dict__")?.cast_into::<PyDict>()?)
}

fn new_dict<'py>(py: Python<'py>, from: Option<&Bound<'py, PyAny>>) -> R<'py> {
    let class = frappe(py)?.getattr("_dict")?;
    match from {
        Some(v) => class.call1((v,)),
        None => class.call0(),
    }
}

fn os_path<'py>(py: Python<'py>, function: &str, args: impl pyo3::call::PyCallArgs<'py>) -> R<'py> {
    py.import("os")?
        .getattr("path")?
        .call_method1(function, args)
}

// ---- Meta.as_dict (model/meta.py:180-181, 1077-1101) -----------------------------------------------

/// `isinstance(value, str | int | float | datetime)`.
fn serializable(v: &Bound<'_, PyAny>) -> PyResult<bool> {
    let py = v.py();
    let builtins = py.import("builtins")?;
    let types = PyTuple::new(
        py,
        [
            builtins.getattr("str")?,
            builtins.getattr("int")?,
            builtins.getattr("float")?,
            py.import("datetime")?.getattr("datetime")?,
        ],
    )?;
    v.is_instance(&types)
}

/// `_serialize(doc, no_nulls, is_child=True)`: a row of the DocType, or a document.
fn serialize_child<'py>(py: Python<'py>, row: &Bound<'py, PyAny>, no_nulls: bool) -> R<'py> {
    let out = new_dict(py, None)?;
    let values = match row.cast::<PyDict>() {
        Ok(d) => d.clone(),
        Err(_) => dunder_dict(row)?,
    };
    for (key, value) in values.iter() {
        if (!no_nulls && value.is_none()) || serializable(&value)? {
            out.set_item(key, value)?;
        }
    }
    Ok(out)
}

/// `Meta.as_dict(no_nulls=False)`. The rows of the DocType's own tables are plain dicts in
/// RFrappe, Documents in stock.
#[pyfunction]
pub(crate) fn meta_as_dict<'py>(
    py: Python<'py>,
    meta: Bound<'py, PyAny>,
    no_nulls: Truth,
) -> R<'py> {
    let out = new_dict(py, None)?;
    let skip = mattr(py, META, "CACHE_PROPERTIES")?;
    let document = mattr(py, "frappe.model.document", "Document")?;
    let is_table = |key: &Bound<'py, PyAny>| -> PyResult<bool> {
        for (_, parentfield) in crate::site::DOCTYPE_TABLES {
            if key.eq(parentfield)? {
                return Ok(true);
            }
        }
        Ok(false)
    };
    for (key, value) in dunder_dict(&meta)?.iter() {
        if skip.contains(&key)? {
            continue;
        }
        if value.is_instance_of::<PyList>() || value.is_instance_of::<PyTuple>() {
            if value.is_truthy()?
                && (is_table(&key)? || value.get_item(0)?.is_instance(&document)?)
            {
                let rows = PyList::empty(py);
                for row in value.try_iter()? {
                    rows.append(serialize_child(py, &row?, no_nulls.0)?)?;
                }
                out.set_item(key, rows)?;
            }
            continue;
        }
        if (!no_nulls.0 && value.is_none()) || serializable(&value)? {
            out.set_item(key, value)?;
        }
    }
    // "set empty lists for unset table fields"
    for (_, parentfield) in crate::site::DOCTYPE_TABLES {
        if out.call_method1("get", (parentfield,))?.is_none() {
            out.set_item(parentfield, PyList::empty(py))?;
        }
    }
    Ok(out)
}

/// `get_parent_dt(dt)` (model/meta.py:870-881).
#[pyfunction]
fn meta_get_parent_dt<'py>(py: Python<'py>, dt: Bound<'py, PyAny>) -> R<'py> {
    let f = frappe(py)?;
    if !f.getattr("is_table")?.call1((&dt,))?.is_truthy()? {
        return Ok(s(py, ""));
    }
    let filters = PyDict::new(py);
    filters.set_item(
        "fieldtype",
        ("in", py.import("frappe.model")?.getattr("table_fields")?),
    )?;
    filters.set_item("options", dt)?;
    let parent = db(py)?.call_method1("get_value", ("DocField", filters, "parent"))?;
    Ok(if parent.is_truthy()? {
        parent
    } else {
        s(py, "")
    })
}

// ---- dashboards (model/meta.py:765-846) --------------------------------------------------------------

/// Whether the DocType is one of Frappe's own, by its module's app.
fn is_frappes(py: Python<'_>, module: &Bound<'_, PyAny>) -> PyResult<bool> {
    mattr(py, MODULES, "get_module_app")?
        .call1((module,))?
        .eq("frappe")
}

/// `Meta.get_dashboard_data()` (:765-790). Frappe itself has one `[doctype]_dashboard.py`, User
/// Type's.
#[pyfunction]
fn meta_get_dashboard_data<'py>(py: Python<'py>, meta: Bound<'py, PyAny>) -> R<'py> {
    let f = frappe(py)?;
    let mut data = new_dict(py, None)?;
    let name = meta.getattr("name")?;
    let custom = meta.getattr("custom")?.is_truthy()?;
    if !custom {
        let suffix = kw(py, &[("suffix", s(py, "_dashboard"))])?;
        match mattr(py, META, "load_doctype_module")?.call((&name,), Some(&suffix)) {
            Ok(module) => {
                if module.hasattr("get_data")? {
                    data = new_dict(py, Some(&module.call_method0("get_data")?))?;
                }
            }
            Err(e) if e.is_instance_of::<PyImportError>(py) => {}
            Err(e)
                if e.is_instance_of::<PyNotImplementedError>(py)
                    && !name.eq("User Type")?
                    && is_frappes(py, &meta.getattr("module")?)? => {}
            Err(e) => return Err(e),
        }
    }
    meta.call_method1("add_doctype_links", (&data,))?;
    if !custom {
        let hooks = f
            .getattr("get_hooks")?
            .call1(("override_doctype_dashboards", PyDict::new(py)))?
            .call_method1("get", (&name, PyList::empty(py)))?;
        for hook in hooks.try_iter()? {
            let changed = f
                .getattr("get_attr")?
                .call1((hook?,))?
                .call((), Some(&kw(py, &[("data", data)])?))?;
            data = new_dict(py, Some(&changed))?;
        }
    }
    Ok(data)
}

/// `Meta.add_doctype_links(data)` (:792-846): the DocType's `links` rows in the dashboard format.
/// Each row gets `added`, as in stock, where it is part of the form bundle.
#[pyfunction]
fn meta_add_doctype_links(
    py: Python<'_>,
    meta: Bound<'_, PyAny>,
    data: Bound<'_, PyAny>,
) -> PyResult<()> {
    let translate = frappe(py)?.getattr("_")?;
    let links = meta.call_method1("get", ("links",))?;
    let links: Vec<Bound<'_, PyAny>> = if links.is_truthy()? {
        links.try_iter()?.collect::<PyResult<_>>()?
    } else {
        Vec::new()
    };
    if !data.getattr("transactions")?.is_truthy()? {
        data.setattr("transactions", PyList::empty(py))?;
    }
    for name in ["non_standard_fieldnames", "internal_links"] {
        if !data.getattr(name)?.is_truthy()? {
            data.setattr(name, PyDict::new(py))?;
        }
    }
    for link in links {
        link.setattr("added", false)?;
        if link.getattr("hidden")?.is_truthy()? {
            continue;
        }
        let link_doctype = link.getattr("link_doctype")?;
        let link_fieldname = link.getattr("link_fieldname")?;
        let parent_doctype = link.getattr("parent_doctype")?;
        let is_child_table = link.getattr("is_child_table")?.is_truthy()?;
        let link_group = link.getattr("group")?;
        // "For internal links parent doctype will be the key"
        let doctype = if parent_doctype.is_truthy()? {
            parent_doctype.clone()
        } else {
            link_doctype.clone()
        };
        let mut added = false;
        for group in data.getattr("transactions")?.try_iter()? {
            let group = new_dict(py, Some(&group?))?;
            if !link_group.is_truthy()?
                || !translate
                    .call1((group.getattr("label")?,))?
                    .eq(translate.call1((&link_group,))?)?
            {
                continue;
            }
            let items = group.call_method1("get", ("items",))?;
            if !items.contains(&doctype)? {
                items.call_method1("append", (&doctype,))?;
            }
            link.setattr("added", true)?;
            added = true;
            if !is_child_table {
                if !group.contains("fieldnames")? {
                    group.set_item("fieldnames", PyDict::new(py))?;
                }
                group
                    .get_item("fieldnames")?
                    .set_item(&link_doctype, &link_fieldname)?;
            }
        }
        if !added {
            let group = PyDict::new(py);
            group.set_item("label", &link_group)?;
            group.set_item("items", PyList::new(py, [&doctype])?)?;
            if !is_child_table {
                let names = PyDict::new(py);
                names.set_item(&link_doctype, &link_fieldname)?;
                group.set_item("fieldnames", names)?;
            }
            data.getattr("transactions")?
                .call_method1("append", (group,))?;
        }
        if !data.getattr("fieldname")?.is_truthy()? && link_fieldname.is_truthy()? {
            data.setattr("fieldname", &link_fieldname)?;
        }
        if !is_child_table {
            data.getattr("non_standard_fieldnames")?
                .set_item(&link_doctype, &link_fieldname)?;
        } else {
            data.getattr("internal_links")?.set_item(
                &parent_doctype,
                PyList::new(py, [link.getattr("table_fieldname")?, link_fieldname])?,
            )?;
        }
    }
    Ok(())
}

// ---- the text helpers ----------------------------------------------------------------------------------

/// `with open(path) as f: f.read()`, with `encoding` when given.
fn read<'py>(py: Python<'py>, path: &Bound<'py, PyAny>, encoding: Option<&str>) -> R<'py> {
    let kwargs = PyDict::new(py);
    if let Some(e) = encoding {
        kwargs.set_item("encoding", e)?;
    }
    let file = py
        .import("builtins")?
        .getattr("open")?
        .call((path,), Some(&kwargs))?;
    let text = file.call_method0("read");
    file.call_method0("close")?;
    text
}

/// `get_html_format(print_path)` (utils/__init__.py:784-798): the file with its
/// `{% include 'path' %}` directives replaced from the first app that has the path.
#[pyfunction]
fn utils_get_html_format<'py>(py: Python<'py>, print_path: Bound<'py, PyAny>) -> R<'py> {
    if !os_path(py, "exists", (&print_path,))?.is_truthy()? {
        return Ok(none(py));
    }
    let f = frappe(py)?;
    let mut html = read(py, &print_path, None)?;
    let found = py
        .import("re")?
        .call_method1("findall", (r#"({% include ['"]([^'"]*)['"] %})"#, &html))?;
    for pair in found.try_iter()? {
        let pair = pair?;
        let (directive, path) = (pair.get_item(0)?, pair.get_item(1)?);
        for app in f.getattr("get_installed_apps")?.call0()?.try_iter()? {
            let app = app?;
            let mut args = vec![app];
            for part in path.call_method1("split", ("/",))?.try_iter()? {
                args.push(part?);
            }
            let include = f.getattr("get_app_path")?.call1(PyTuple::new(py, args)?)?;
            if os_path(py, "exists", (&include,))?.is_truthy()? {
                html = html.call_method1("replace", (&directive, read(py, &include, None)?))?;
                break;
            }
        }
    }
    Ok(html)
}

/// `scrub_html_template(content)` (bundler.py:566-574); its last `replace` changes nothing.
#[pyfunction]
fn bundler_scrub_html_template<'py>(py: Python<'py>, content: Bound<'py, PyAny>) -> R<'py> {
    let re = py.import("re")?;
    let content = re.call_method1("sub", (r"\s+", " ", content))?;
    re.call_method1("sub", (r"(<!--.*?-->)", "", content))
}

/// `html_to_js_template(path, content)` (bundler.py:577-581).
#[pyfunction]
fn bundler_html_to_js_template<'py>(
    py: Python<'py>,
    path: Bound<'py, PyAny>,
    content: Bound<'py, PyAny>,
) -> R<'py> {
    let path = path.str()?.to_string();
    let file: Vec<char> = path.rsplit('/').next().unwrap_or("").chars().collect();
    let key: String = file[..file.len().saturating_sub(5)].iter().collect();
    let content = mattr(py, "frappe.bundler", "scrub_html_template")?.call1((content,))?;
    Ok(s(
        py,
        &format!("frappe.templates[\"{key}\"] = '{}';\n", content.str()?),
    ))
}

/// `render_include(content)` (model/utils/__init__.py:57-92): up to five levels of
/// `{% include "app/path" %}` in a script.
#[pyfunction]
fn model_utils_render_include<'py>(py: Python<'py>, content: Bound<'py, PyAny>) -> R<'py> {
    let f = frappe(py)?;
    let re = py.import("re")?;
    let mut content = crate::utils::cstr_obj(py, &content)?;
    for _ in 0..5 {
        if !content.contains("{% include")? {
            break;
        }
        let paths = re.call_method1("findall", (r#"{% include\s['"](.*)['"]\s%}"#, &content))?;
        if !paths.is_truthy()? {
            return Err(PyErr::from_value(
                mattr(py, MODEL_UTILS, "InvalidIncludePath")?.call0()?,
            ));
        }
        for path in paths.try_iter()? {
            let path = path?;
            let parts = path.call_method1("split", ("/", 1))?;
            if parts.len()? != 2 {
                return Err(PyValueError::new_err(
                    "not enough values to unpack (expected 2, got 1)",
                ));
            }
            let (app, app_path) = (parts.get_item(0)?, parts.get_item(1)?);
            let app_file = f.getattr("get_app_path")?.call1((&app, app_path))?;
            let resolved = os_path(py, "realpath", (app_file,))?;
            let root = os_path(
                py,
                "realpath",
                (f.getattr("get_app_path")?.call1((&app,))?,),
            )?;
            let below = format!("{}/", root.str()?);
            if !resolved.call_method1("startswith", (below,))?.is_truthy()? {
                return Err(throw(
                    py,
                    &tr(py, "Security Error: The Path provided is not safe.")?,
                    None,
                    None,
                ));
            }
            frappe_file_is_here(py, &app, &resolved)?;
            let mut include = read(py, &resolved, Some("utf-8"))?;
            if path.call_method1("endswith", (".html",))?.is_truthy()? {
                include =
                    mattr(py, "frappe.bundler", "html_to_js_template")?.call1((&path, include))?;
            }
            let pattern = format!(r#"{{% include\s['"]{}['"]\s%}}"#, path.str()?);
            let include = include.call_method1("replace", ("\\", "\\\\"))?;
            content = re.call_method1("sub", (pattern, include, content))?;
        }
    }
    Ok(content)
}

/// A file of Frappe's own that RFrappe does not ship is not built; stock always has it.
fn frappe_file_is_here(
    py: Python<'_>,
    app: &Bound<'_, PyAny>,
    path: &Bound<'_, PyAny>,
) -> PyResult<()> {
    if app.eq("frappe")? && !os_path(py, "exists", (path,))?.is_truthy()? {
        let package = os_path(py, "dirname", (frappe(py)?.getattr("__file__")?,))?;
        let path = path.str()?.to_string();
        let shown = path
            .strip_prefix(&format!("{}/", package.str()?))
            .unwrap_or(&path)
            .to_string();
        return Err(PyNotImplementedError::new_err(format!(
            "Frappe's own script file frappe/{shown} is not in RFrappe yet"
        )));
    }
    Ok(())
}

// ---- frappe.desk.form.meta ------------------------------------------------------------------------------

/// `get_js(path)` (form/meta.py:281-284).
#[pyfunction]
fn form_meta_get_js<'py>(py: Python<'py>, path: Bound<'py, PyAny>) -> R<'py> {
    let js = frappe(py)?.getattr("read_file")?.call1((path,))?;
    if js.is_truthy()? {
        return mattr(py, FORM_META, "render_include")?.call1((js,));
    }
    Ok(none(py))
}

/// `get_code_files_via_hooks(hook, name)` (form/meta.py:263-278).
#[pyfunction]
fn form_meta_get_code_files_via_hooks<'py>(
    py: Python<'py>,
    hook: Bound<'py, PyAny>,
    name: Bound<'py, PyAny>,
) -> R<'py> {
    let f = frappe(py)?;
    let out = PyList::empty(py);
    for app in f.getattr("get_installed_apps")?.call0()?.try_iter()? {
        let app = app?;
        let code_hook = f.getattr("get_hooks")?.call(
            (&hook,),
            Some(&kw(
                py,
                &[
                    ("default", PyDict::new(py).into_any()),
                    ("app_name", app.clone()),
                ],
            )?),
        )?;
        if !code_hook.is_truthy()? {
            continue;
        }
        let files = code_hook.call_method1("get", (&name, PyList::empty(py)))?;
        let files = if files.is_instance_of::<PyList>() {
            files
        } else {
            PyList::new(py, [files])?.into_any()
        };
        for file in files.try_iter()? {
            let mut args = vec![app.clone()];
            for part in file?
                .call_method1("strip", ("/",))?
                .call_method1("split", ("/",))?
                .try_iter()?
            {
                args.push(part?);
            }
            let path = f.getattr("get_app_path")?.call1(PyTuple::new(py, args)?)?;
            frappe_file_is_here(py, &app, &path)?;
            out.append(path)?;
        }
    }
    Ok(out.into_any())
}

/// `FormMeta._add_code(path, fieldname)` (form/meta.py:117-124).
#[pyfunction]
fn form_meta_add_code_file(
    py: Python<'_>,
    meta: Bound<'_, PyAny>,
    path: Bound<'_, PyAny>,
    fieldname: Bound<'_, PyAny>,
) -> PyResult<()> {
    let js = mattr(py, FORM_META, "get_js")?.call1((&path,))?;
    if !js.is_truthy()? {
        return Ok(());
    }
    let bench_path = mattr(py, FORM_META, "get_bench_path")?.call0()?;
    let bench_path = format!("{}/", bench_path.str()?);
    let asset_path = path.call_method1("replace", (bench_path, ""))?;
    let scrubbed = mattr(py, FORM_META, "scrub")?.call1((meta.getattr("name")?,))?;
    let before = meta.call_method1("get", (&fieldname,))?;
    let before = if before.is_truthy()? {
        before
    } else {
        s(py, "")
    };
    let added = format!(
        "\n\n/* Adding {} */\n\n{}\n\n//# sourceURL={}{}",
        asset_path.str()?,
        js.str()?,
        scrubbed.str()?,
        fieldname.str()?
    );
    meta.call_method1("set", (fieldname, before.add(added)?))?;
    Ok(())
}

/// `FormMeta.add_code()` (form/meta.py:82-115).
#[pyfunction]
fn form_meta_add_code(py: Python<'_>, meta: Bound<'_, PyAny>) -> PyResult<()> {
    if meta.getattr("custom")?.is_truthy()? {
        return Ok(());
    }
    let name = meta.getattr("name")?;
    let module = meta.getattr("module")?;
    let scrub = mattr(py, FORM_META, "scrub")?;
    let add_hooks = || -> PyResult<()> {
        for (hook, fieldname) in [
            ("doctype_js", "__js"),
            ("doctype_list_js", "__list_js"),
            ("doctype_kanban_js", "__kanban_js"),
            ("doctype_tree_js", "__tree_js"),
            ("doctype_calendar_js", "__calendar_js"),
        ] {
            meta.call_method1("add_code_via_hook", (hook, fieldname))?;
        }
        Ok(())
    };
    if is_frappes(py, &module)? {
        let known = name.str()?.to_string();
        if !FRAPPE_DOCTYPES_WITHOUT_FORM_FILES.contains(&known.as_str()) {
            return Err(PyNotImplementedError::new_err(format!(
                "the form files of Frappe's own DocType {known} (frappe/{}/doctype/{}/*.js, *.css, *.html) are not in RFrappe yet",
                scrub.call1((&module,))?.str()?,
                scrub.call1((&name,))?.str()?,
            )));
        }
        frappe(py)?
            .getattr("get_system_settings")?
            .call1(("country",))?;
        add_hooks()?;
        return meta
            .call_method1("set", ("__templates", none(py)))
            .map(drop);
    }
    let folder = mattr(py, FORM_META, "get_module_path")?.call1((&module,))?;
    let path = os_path(py, "join", (folder, "doctype", scrub.call1((&name,))?))?;
    let file = |fname: String| -> R<'_> { os_path(py, "join", (&path, scrub.call1((fname,))?)) };
    let add = |fname: String, fieldname: &str| -> PyResult<()> {
        meta.call_method1("_add_code", (file(fname)?, fieldname))
            .map(drop)
    };
    let country = frappe(py)?
        .getattr("get_system_settings")?
        .call1(("country",))?;
    let country = if country.is_truthy()? {
        Some(country.str()?.to_string())
    } else {
        None
    };
    let n = name.str()?.to_string();
    add(format!("{n}.js"), "__js")?;
    if let Some(c) = &country {
        add(format!("regional/{c}.js"), "__js")?;
    }
    add(format!("{n}.css"), "__css")?;
    add(format!("{n}_list.js"), "__list_js")?;
    if let Some(c) = &country {
        add(format!("regional/{c}_list.js"), "__list_js")?;
    }
    add(format!("{n}_kanban.js"), "__kanban_js")?;
    add(format!("{n}_calendar.js"), "__calendar_js")?;
    add(format!("{n}_tree.js"), "__tree_js")?;
    let listview = file(format!("{n}_list.html"))?;
    if os_path(py, "exists", (&listview,))?.is_truthy()? {
        let html = mattr(py, FORM_META, "get_html_format")?.call1((listview,))?;
        meta.call_method1("set", ("__listview_template", html))?;
    }
    add_hooks()?;
    meta.call_method1("add_html_templates", (path,))?;
    Ok(())
}

/// `FormMeta.add_html_templates(path)` (form/meta.py:126-138).
#[pyfunction]
fn form_meta_add_html_templates(
    py: Python<'_>,
    meta: Bound<'_, PyAny>,
    path: Bound<'_, PyAny>,
) -> PyResult<()> {
    if meta.getattr("custom")?.is_truthy()? {
        return Ok(());
    }
    let scrub_html = mattr(py, "frappe.bundler", "scrub_html_template")?;
    let templates = PyDict::new(py);
    for fname in py
        .import("os")?
        .call_method1("listdir", (&path,))?
        .try_iter()?
    {
        let fname = fname?;
        if fname.call_method1("endswith", (".html",))?.is_truthy()? {
            let text = read(py, &os_path(py, "join", (&path, &fname))?, Some("utf-8"))?;
            let key = fname.call_method1("split", (".", 1))?.get_item(0)?;
            templates.set_item(key, scrub_html.call1((text,))?)?;
        }
    }
    let templates = if templates.is_empty() {
        none(py)
    } else {
        templates.into_any()
    };
    meta.call_method1("set", ("__templates", templates))?;
    Ok(())
}

/// `FormMeta.add_custom_script()` (form/meta.py:144-182): the enabled Client Scripts, oldest first.
#[pyfunction]
fn form_meta_add_custom_script(py: Python<'_>, meta: Bound<'_, PyAny>) -> PyResult<()> {
    let name = meta.getattr("name")?;
    let filters = PyDict::new(py);
    filters.set_item("dt", &name)?;
    filters.set_item("enabled", 1)?;
    let scripts = frappe(py)?.getattr("get_all")?.call(
        ("Client Script",),
        Some(&kw(
            py,
            &[
                ("filters", filters.into_any()),
                (
                    "fields",
                    PyList::new(py, ["name", "script", "view"])?.into_any(),
                ),
                ("order_by", s(py, "creation asc")),
            ],
        )?),
    )?;
    let (mut form_script, mut list_script) = (String::new(), String::new());
    for script in scripts.try_iter()? {
        let script = script?;
        let text = script.getattr("script")?;
        if !text.is_truthy()? {
            continue;
        }
        let view = script.getattr("view")?;
        let target = if view.eq("List")? {
            &mut list_script
        } else if view.eq("Form")? {
            &mut form_script
        } else {
            continue;
        };
        target.push_str(&format!(
            "\n// {}\n{}\n\n",
            script.getattr("name")?.str()?,
            text.str()?
        ));
    }
    let file = mattr(py, FORM_META, "scrub")?
        .call1((name,))?
        .str()?
        .to_string();
    form_script.push_str(&format!("\n\n//# sourceURL={file}__custom_js"));
    list_script.push_str(&format!("\n\n//# sourceURL={file}__custom_list_js"));
    meta.call_method1("set", ("__custom_js", form_script))?;
    meta.call_method1("set", ("__custom_list_js", list_script))?;
    Ok(())
}

/// `FormMeta._show_missing_doctype_msg(df)` (form/meta.py:184-200).
#[pyfunction]
fn form_meta_show_missing_doctype_msg(py: Python<'_>, df: Bound<'_, PyAny>) -> PyResult<()> {
    let f = frappe(py)?;
    f.getattr("clear_last_message")?.call0()?;
    let bold = |v: Bound<'_, PyAny>| f.getattr("bold")?.call1((v,)).map(Bound::unbind);
    let mut msg = tr(py, "Field {0} is referring to non-existing doctype {1}.")?.call_method1(
        "format",
        (
            bold(df.getattr("fieldname")?)?,
            bold(df.getattr("options")?)?,
        ),
    )?;
    if df.call_method1("get", ("is_custom_field",))?.is_truthy()? {
        let link = mattr(py, FORM_META, "get_link_to_form")?
            .call1(("Custom Field", df.getattr("name")?))?;
        let more = tr(
            py,
            "Please delete the field from {0} or add the required doctype.",
        )?
        .call_method1("format", (link,))?;
        msg = msg.add(" ")?.add(more)?;
    }
    Err(throw(py, &msg, None, Some(tr(py, "Missing DocType")?)))
}

/// `FormMeta.load_print_formats()` (form/meta.py:202-218).
#[pyfunction]
fn form_meta_load_print_formats(py: Python<'_>, meta: Bound<'_, PyAny>) -> PyResult<()> {
    let update = PyDict::new(py);
    update.set_item("doctype", ":Print Format")?;
    let print_formats = db(py)?.call_method(
        "sql",
        (
            "select * FROM `tabPrint Format`\n\t\t\tWHERE doc_type=%s AND docstatus<2 and disabled=0",
            (meta.getattr("name")?,),
        ),
        Some(&kw(
            py,
            &[
                ("as_dict", crate::desk_assign::o(py, 1)?),
                ("update", update.into_any()),
            ],
        )?),
    )?;
    let names = PyList::empty(py);
    for pf in print_formats.try_iter()? {
        names.append(pf?.getattr("name")?)?;
    }
    let filters = PyDict::new(py);
    filters.set_item("parenttype", "Print Format")?;
    filters.set_item("parent", ("in", names))?;
    let roles = frappe(py)?.getattr("get_all")?.call(
        ("Has Role",),
        Some(&kw(
            py,
            &[
                ("filters", filters.into_any()),
                ("fields", PyList::new(py, ["parent", "role"])?.into_any()),
            ],
        )?),
    )?;
    for pf in print_formats.try_iter()? {
        let pf = pf?;
        let own = PyList::empty(py);
        for row in roles.try_iter()? {
            let row = row?;
            if row.getattr("parent")?.eq(pf.getattr("name")?)? {
                own.append(row.getattr("role")?)?;
            }
        }
        pf.set_item("__roles", own)?;
    }
    meta.call_method1("set", ("__print_formats", print_formats))?;
    Ok(())
}

/// `FormMeta.load_workflows()` (form/meta.py:220-230).
#[pyfunction]
fn form_meta_load_workflows(py: Python<'_>, meta: Bound<'_, PyAny>) -> PyResult<()> {
    let get_doc = frappe(py)?.getattr("get_doc")?;
    let workflow_name = meta.call_method0("get_workflow")?;
    let docs = PyList::empty(py);
    if workflow_name.is_truthy()?
        && db(py)?
            .call_method1("exists", ("Workflow", &workflow_name))?
            .is_truthy()?
    {
        let workflow = get_doc.call1(("Workflow", &workflow_name))?;
        docs.append(&workflow)?;
        for d in workflow.call_method1("get", ("states",))?.try_iter()? {
            docs.append(get_doc.call1(("Workflow State", d?.getattr("state")?))?)?;
        }
    }
    meta.call_method1("set", ("__workflow_docs", docs))?;
    Ok(())
}

/// `FormMeta.load_templates()` (form/meta.py:232-241). Of Frappe's own modules only DocType's has
/// `form_grid_templates`, and its bundle needs files RFrappe does not have.
#[pyfunction]
fn form_meta_load_templates(py: Python<'_>, meta: Bound<'_, PyAny>) -> PyResult<()> {
    if meta.getattr("custom")?.is_truthy()? {
        return Ok(());
    }
    let name = meta.getattr("name")?;
    let module = match mattr(py, FORM_META, "load_doctype_module")?.call1((&name,)) {
        Ok(m) => m,
        Err(e)
            if e.is_instance_of::<PyNotImplementedError>(py)
                && !name.eq("DocType")?
                && is_frappes(py, &meta.getattr("module")?)? =>
        {
            return Ok(());
        }
        Err(e) => return Err(e),
    };
    if !module.hasattr("form_grid_templates")? {
        return Ok(());
    }
    let app = module
        .getattr("__name__")?
        .call_method1("split", (".", 1))?
        .get_item(0)?;
    let templates = PyDict::new(py);
    for item in module
        .getattr("form_grid_templates")?
        .call_method0("items")?
        .try_iter()?
    {
        let item = item?;
        let path = frappe(py)?
            .getattr("get_app_path")?
            .call1((&app, item.get_item(1)?))?;
        templates.set_item(
            item.get_item(0)?,
            mattr(py, FORM_META, "get_html_format")?.call1((path,))?,
        )?;
    }
    meta.call_method1("set", ("__form_grid_templates", templates))?;
    Ok(())
}

/// `FormMeta.load_kanban_column_fields()` (form/meta.py:249-260): read as the calling user. A
/// refused read leaves its message, as in stock.
#[pyfunction]
fn form_meta_load_kanban_column_fields(py: Python<'_>, meta: Bound<'_, PyAny>) -> PyResult<()> {
    let filters = PyDict::new(py);
    filters.set_item("reference_doctype", meta.getattr("name")?)?;
    let values = match frappe(py)?.getattr("get_list")?.call(
        ("Kanban Board",),
        Some(&kw(
            py,
            &[
                ("fields", PyList::new(py, ["field_name"])?.into_any()),
                ("filters", filters.into_any()),
            ],
        )?),
    ) {
        Ok(v) => v,
        Err(e) if is_exc(py, &e, "PermissionError")? => return Ok(()),
        Err(e) => return Err(e),
    };
    let fields = PySet::empty(py)?;
    for x in values.try_iter()? {
        fields.add(x?.get_item("field_name")?)?;
    }
    meta.call_method1(
        "set",
        ("__kanban_column_fields", PyList::new(py, fields.iter())?),
    )?;
    Ok(())
}

/// `FormMeta.load_assets()` (form/meta.py:55-68).
#[pyfunction]
fn form_meta_load_assets(meta: Bound<'_, PyAny>) -> PyResult<()> {
    if meta
        .call_method1("get", ("__assets_loaded",))?
        .is_truthy()?
    {
        return Ok(());
    }
    if !meta.getattr("istable")?.is_truthy()? {
        for step in [
            "add_code",
            "add_custom_script",
            "load_print_formats",
            "load_workflows",
            "load_templates",
            "load_dashboard",
            "load_kanban_meta",
        ] {
            meta.call_method0(step)?;
        }
    }
    meta.call_method1("set", ("__assets_loaded", true))?;
    Ok(())
}

/// `FormMeta.as_dict(no_nulls=False, parenttype=None)` (form/meta.py:70-80).
#[pyfunction]
fn form_meta_as_dict<'py>(
    py: Python<'py>,
    meta: Bound<'py, PyAny>,
    no_nulls: Truth,
    parenttype: Bound<'py, PyAny>,
) -> R<'py> {
    let out = meta_as_dict(py, meta.clone(), no_nulls)?;
    let values = dunder_dict(&meta)?;
    for key in mattr(py, FORM_META, "ASSET_KEYS")?.try_iter()? {
        let key = key?;
        let value = values.get_item(&key)?.unwrap_or_else(|| none(py));
        out.set_item(key, value)?;
    }
    let masked = PyList::empty(py);
    let parenttype = kw(py, &[("parenttype", parenttype)])?;
    for df in meta
        .call_method("get_masked_fields", (), Some(&parenttype))?
        .try_iter()?
    {
        masked.append(df?.getattr("fieldname")?)?;
    }
    out.set_item("masked_fields", masked)?;
    Ok(out)
}

// ---- the shared copy (decision 0007, B2) --------------------------------------------------------------------

const WORKFLOW_DOCS: &str = "__workflow_docs";
/// In the shared copy only: the `added` flag `add_doctype_links` gave each `links` row, by the
/// row's name. The rows themselves come from Meta.
const LINKS_ADDED: &str = "links_added";

fn cache_key(doctype: &str) -> String {
    format!("doctype_form_meta::{doctype}::rfrappe")
}

/// The shared copy of a DocType's bundle, and which of its links were added. A value that cannot be
/// read, or does not have both, is not one `store_assets` wrote: a miss, so the bundle is built and
/// stored again.
fn cached_assets<'py>(
    py: Python<'py>,
    doctype: &str,
) -> PyResult<Option<(Bound<'py, PyDict>, Bound<'py, PyDict>)>> {
    let Some(value) = crate::cache::get_own(py, &cache_key(doctype))? else {
        return Ok(None);
    };
    let Ok(assets) = value.cast_into::<PyDict>() else {
        return Ok(None);
    };
    let added = match assets.get_item(LINKS_ADDED)? {
        Some(added) => added.cast_into::<PyDict>().ok(),
        None => None,
    };
    let Some(added) = added else {
        return Ok(None);
    };
    assets.del_item(LINKS_ADDED)?;
    Ok(Some((assets, added)))
}

/// A workflow document as plain values: `as_dict` with `docstatus`, a `DocStatus`, as the int it is.
fn plain_document<'py>(doc: &Bound<'py, PyAny>) -> R<'py> {
    let out = doc.call_method0("as_dict")?;
    let plain = |row: &Bound<'py, PyAny>| -> PyResult<()> {
        let docstatus = row.call_method1("get", ("docstatus",))?;
        if !docstatus.is_none() {
            row.set_item("docstatus", docstatus.extract::<i64>()?)?;
        }
        Ok(())
    };
    plain(&out)?;
    for value in out.call_method0("values")?.try_iter()? {
        let value = value?;
        if value.is_instance_of::<PyList>() {
            for row in value.try_iter()? {
                let row = row?;
                if row.is_instance_of::<PyDict>() {
                    plain(&row)?;
                }
            }
        }
    }
    Ok(out)
}

/// Write what `FormMeta` added to Meta. An app's dashboard may return anything: a value with
/// another type in it (`shared_value`) is not stored, and the bundle is built on each call.
fn store_assets(py: Python<'_>, doctype: &str, meta: &Bound<'_, PyAny>) -> PyResult<()> {
    let assets = PyDict::new(py);
    for (key, value) in dunder_dict(meta)?.iter() {
        if !key.call_method1("startswith", ("__",))?.is_truthy()? {
            continue;
        }
        if key.eq(WORKFLOW_DOCS)? {
            let docs = PyList::empty(py);
            for doc in value.try_iter()? {
                docs.append(plain_document(&doc?)?)?;
            }
            assets.set_item(key, docs)?;
        } else {
            assets.set_item(key, value)?;
        }
    }
    let added = PyDict::new(py);
    for link in meta.getattr("links")?.try_iter()? {
        let link = link?;
        added.set_item(link.getattr("name")?, link.getattr("added")?)?;
    }
    assets.set_item(LINKS_ADDED, added)?;
    if refused_type(&assets)?.is_some() {
        return Ok(());
    }
    crate::cache::set_shared(py, &cache_key(doctype), &assets)
}

/// `frappe.desk.form.meta.get_meta(doctype, cached=True)` (form/meta.py:32-47). A child table's
/// bundle is its Meta alone and is never stored. developer_mode and `cached=False` neither read nor
/// write the shared copy.
#[pyfunction]
fn form_meta_get_meta<'py>(py: Python<'py>, doctype: Bound<'py, PyAny>, cached: Truth) -> R<'py> {
    let f = frappe(py)?;
    let class = mattr(py, FORM_META, "FormMeta")?;
    let developer_mode = f.getattr("conf")?.getattr("developer_mode")?;
    let build =
        |cached: Bound<'py, PyAny>| class.call((&doctype,), Some(&kw(py, &[("cached", cached)])?));
    if !cached.0 || developer_mode.is_truthy()? {
        // "In developer mode use cached `Meta` for better DX. In prod don't use cached meta when
        // explicitly requesting from DB."
        return build(b(py, developer_mode.is_truthy()?));
    }
    let meta = f.getattr("get_meta")?.call1((&doctype,))?;
    if meta.getattr("istable")?.is_truthy()? {
        return build(b(py, true));
    }
    let name: String = meta.getattr("name")?.extract()?;
    let Some((assets, added)) = cached_assets(py, &name)? else {
        // "Cache miss - explicitly get meta from DB to avoid mismatches"
        let built = build(b(py, false))?;
        store_assets(py, &name, &built)?;
        return Ok(built);
    };
    if let Some(docs) = assets.get_item(WORKFLOW_DOCS)? {
        let rebuilt = PyList::empty(py);
        for doc in docs.try_iter()? {
            rebuilt.append(f.getattr("get_doc")?.call1((doc?,))?)?;
        }
        assets.set_item(WORKFLOW_DOCS, rebuilt)?;
    }
    let form_meta = class.call_method1("__new__", (&class,))?;
    let values = dunder_dict(&form_meta)?;
    values.update(dunder_dict(&meta)?.as_mapping())?;
    values.update(assets.as_mapping())?;
    for link in form_meta.getattr("links")?.try_iter()? {
        let link = link?;
        link.setattr(
            "added",
            added.call_method1("get", (link.getattr("name")?, false))?,
        )?;
    }
    Ok(form_meta)
}

pub(crate) fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_function(wrap_pyfunction!(meta_as_dict, module)?)?;
    module.add_function(wrap_pyfunction!(meta_get_parent_dt, module)?)?;
    module.add_function(wrap_pyfunction!(meta_get_dashboard_data, module)?)?;
    module.add_function(wrap_pyfunction!(meta_add_doctype_links, module)?)?;
    module.add_function(wrap_pyfunction!(utils_get_html_format, module)?)?;
    module.add_function(wrap_pyfunction!(bundler_scrub_html_template, module)?)?;
    module.add_function(wrap_pyfunction!(bundler_html_to_js_template, module)?)?;
    module.add_function(wrap_pyfunction!(model_utils_render_include, module)?)?;
    module.add_function(wrap_pyfunction!(form_meta_get_js, module)?)?;
    module.add_function(wrap_pyfunction!(
        form_meta_get_code_files_via_hooks,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(form_meta_add_code_file, module)?)?;
    module.add_function(wrap_pyfunction!(form_meta_add_code, module)?)?;
    module.add_function(wrap_pyfunction!(form_meta_add_html_templates, module)?)?;
    module.add_function(wrap_pyfunction!(form_meta_add_custom_script, module)?)?;
    module.add_function(wrap_pyfunction!(
        form_meta_show_missing_doctype_msg,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(form_meta_load_print_formats, module)?)?;
    module.add_function(wrap_pyfunction!(form_meta_load_workflows, module)?)?;
    module.add_function(wrap_pyfunction!(form_meta_load_templates, module)?)?;
    module.add_function(wrap_pyfunction!(
        form_meta_load_kanban_column_fields,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(form_meta_load_assets, module)?)?;
    module.add_function(wrap_pyfunction!(form_meta_as_dict, module)?)?;
    module.add_function(wrap_pyfunction!(form_meta_get_meta, module)?)?;
    Ok(())
}
