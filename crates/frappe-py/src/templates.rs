//! BOT-03 batch 1c: `frappe.utils.jinja` (frappe:frappe/utils/jinja.py) and the bodies of
//! `frappe.utils.jinja_globals` (frappe:frappe/utils/jinja_globals.py), decision 0008. Jinja2 loads,
//! compiles and renders, called where stock calls it. The environment's class, the two caches a site
//! keeps, the render flag and the frames that catch an error of `render` stay in Python: only a
//! Python frame gives the next exception its `__context__` and `frappe.get_traceback` its subject.

use crate::desk_assign::{b, mattr, none, o, tr};
use crate::imports::Modules;
use crate::safe_exec::reached;
use crate::utils::{builtin, frappe, kw, local, local_opt, pystr, s, R};
use pyo3::exceptions::PyModuleNotFoundError;
use pyo3::prelude::*;
use pyo3::types::{PyBool, PyCFunction, PyDict, PyFunction, PyList, PyModule, PyString, PyTuple};

const JINJA: &str = "frappe.utils.jinja";
const GLOBALS: &str = "frappe.utils.jinja_globals";
const SAFE_EXEC: &str = "frappe.utils.safe_exec";

fn sibling<'py>(py: Python<'py>, name: &str) -> R<'py> {
    mattr(py, JINJA, name)
}

/// `guess_is_path` (:179-187): one line with a dot, whose last piece is a known file type.
#[pyfunction]
fn jinja_guess_is_path(py: Python<'_>, template: Bound<'_, PyAny>) -> PyResult<bool> {
    if template.contains("\n")? || !template.contains(".")? {
        return Ok(false);
    }
    let last = template.call_method1("rsplit", (".",))?.get_item(-1)?;
    let known = PyTuple::new(
        py,
        [
            "html", "css", "scss", "py", "md", "json", "js", "xml", "txt",
        ],
    )?;
    known.contains(last)
}

/// `get_jenv` (:9-42): this request's environment, one with the full namespace and one with the
/// restricted one, over the site's shared base and its template cache.
#[pyfunction]
fn jinja_get_jenv<'py>(py: Python<'py>, restrict_globals: Bound<'py, PyAny>) -> R<'py> {
    let restrict = if restrict_globals.is_none() {
        mattr(py, SAFE_EXEC, "is_render_exec_enabled")?
            .call0()?
            .is_truthy()?
    } else {
        restrict_globals.is_truthy()?
    };
    let (key, namespace) = if restrict {
        ("jenv_restricted", "render_safe_globals")
    } else {
        ("jenv_unrestricted", "get_safe_globals")
    };
    if let Some(jenv) = local_opt(py, key)? {
        if jenv.is_truthy()? {
            return Ok(jenv);
        }
    }
    let base = sibling(py, "_get_jenv")?.call0()?;
    let jenv = base.call_method0("overlay")?;
    // The site's template cache (:22-25).
    if !frappe(py)?.getattr("_dev_server")?.is_truthy()? {
        jenv.setattr("cache", base.getattr("cache")?)?;
    }
    // An overlay is linked to its base: what is changed below has to be a copy (:27-29).
    for name in ["globals", "filters"] {
        jenv.setattr(name, base.getattr(name)?.call_method0("copy")?)?;
    }
    let globals = jenv.getattr("globals")?;
    globals.call_method1("update", (mattr(py, SAFE_EXEC, namespace)?.call0()?,))?;
    let hooks = sibling(py, "get_jinja_hooks")?.call0()?;
    for (index, name) in [(0, "globals"), (1, "filters")] {
        let found = hooks.get_item(index)?;
        if found.is_truthy()? {
            jenv.getattr(name)?.call_method1("update", (found,))?;
        }
    }
    local(py)?.setattr(key, &jenv)?;
    Ok(jenv)
}

/// `get_template` (:72-76).
#[pyfunction]
fn jinja_get_template<'py>(py: Python<'py>, path: Bound<'py, PyAny>) -> R<'py> {
    let jenv = sibling(py, "get_jenv")?.call0()?;
    let globals = jenv.getattr("globals")?;
    jenv.getattr("get_template")?
        .call((path,), Some(&kw(py, &[("globals", globals)])?))
}

/// The steps of `render_template` before the render (:131-139).
#[pyfunction]
fn jinja_compile<'py>(
    py: Python<'py>,
    template: Bound<'py, PyAny>,
    is_path: Bound<'py, PyAny>,
    safe_render: Bound<'py, PyAny>,
    restrict_globals: Bound<'py, PyAny>,
) -> PyResult<(Bound<'py, PyAny>, bool)> {
    if is_path.is_truthy()?
        || sibling(py, "guess_is_path")?
            .call1((&template,))?
            .is_truthy()?
    {
        return Ok((sibling(py, "get_template")?.call1((template,))?, true));
    }
    let jenv = sibling(py, "get_jenv")?.call(
        (),
        Some(&kw(py, &[("restrict_globals", restrict_globals)])?),
    )?;
    if safe_render.is_truthy()? && template.contains(".__")? {
        let msg = tr(py, "Illegal template")?;
        frappe(py)?.getattr("throw")?.call1((msg,))?;
    }
    Ok((jenv.call_method1("from_string", (template,))?, false))
}

/// The text `_throw_render_error` shows (:165-174): the template and the traceback to a System User of
/// a site that allows it, one sentence to everyone else, with the traceback in the log.
#[pyfunction]
fn jinja_error_message<'py>(
    py: Python<'py>,
    title: Bound<'py, PyAny>,
    template: Bound<'py, PyAny>,
    traceback: Bound<'py, PyAny>,
) -> R<'py> {
    let allowed = mattr(py, "frappe.utils.response", "is_traceback_allowed")?
        .call0()?
        .is_truthy()?;
    if !allowed {
        let text = format!("{}\n{}", pystr(&title)?, pystr(&traceback)?);
        mattr(py, "frappe.utils.logger", "get_logger")?
            .call1(("render-template",))?
            .call_method1("error", (text,))?;
        return tr(py, "There was an error while rendering this template.");
    }
    let escape = mattr(py, "html", "escape")?;
    let source = if template.is_truthy()? {
        format!("<pre>{}</pre>", pystr(&escape.call1((template,))?)?)
    } else {
        String::new()
    };
    Ok(s(
        py,
        &format!(
            "{source}<pre>{}</pre>",
            pystr(&escape.call1((traceback,))?)?
        ),
    ))
}

/// `_get_jloader` (:197-216): `app/templates/...` first, then `templates/...` in each app. The apps
/// are the `template_apps` hook, or the installed ones from the last to the first, and `frappe` in any
/// case.
#[pyfunction]
fn jinja_make_loader(py: Python<'_>) -> R<'_> {
    let f = frappe(py)?;
    let hooked = f.getattr("get_hooks")?.call1(("template_apps",))?;
    let mut apps: Vec<Bound<'_, PyAny>> = Vec::new();
    if hooked.is_truthy()? {
        for app in hooked.try_iter()? {
            apps.push(app?);
        }
    } else {
        let installed = f
            .getattr("get_installed_apps")?
            .call((), Some(&kw(py, &[("_ensure_on_bench", b(py, true))])?))?;
        for app in installed.try_iter()? {
            apps.push(app?);
        }
        apps.reverse();
    }
    let mut has_frappe = false;
    for app in &apps {
        has_frappe |= app.eq("frappe")?;
    }
    if !has_frappe {
        apps.push(s(py, "frappe"));
    }
    let jinja = py.module("jinja2")?;
    let package = jinja.getattr("PackageLoader")?;
    let by_app = PyDict::new(py);
    for app in &apps {
        by_app.set_item(app, package.call1((app, "."))?)?;
    }
    let loaders = PyList::new(py, [jinja.getattr("PrefixLoader")?.call1((by_app,))?])?;
    for app in &apps {
        loaders.append(package.call1((app, "."))?)?;
    }
    jinja.getattr("ChoiceLoader")?.call1((loaders,))
}

/// `set_filters` (:219-231). erpnext passes an environment of its own.
#[pyfunction]
fn jinja_set_filters(py: Python<'_>, jenv: Bound<'_, PyAny>) -> PyResult<()> {
    let f = frappe(py)?;
    let filters = PyDict::new(py);
    filters.set_item("json", f.getattr("as_json")?)?;
    filters.set_item("len", builtin(py, "len")?)?;
    for (name, function) in [("int", "cint"), ("str", "cstr"), ("flt", "flt")] {
        filters.set_item(name, mattr(py, "frappe.utils", function)?)?;
    }
    jenv.getattr("filters")?
        .call_method1("update", (filters,))?;
    Ok(())
}

/// What stock's `isfunction` accepts: a plain Python function; and here also a function of Frappe's
/// own that is Rust in RFrappe, which carries the name of the module it belongs to (decision 0008).
fn is_plain_function(value: &Bound<'_, PyAny>) -> PyResult<bool> {
    if value.is_instance_of::<PyFunction>() {
        return Ok(true);
    }
    if !value.is_instance_of::<PyCFunction>() {
        return Ok(false);
    }
    let home = value.getattr("__module__")?;
    Ok(home
        .extract::<String>()
        .is_ok_and(|home| home.starts_with("frappe.")))
}

/// `get_obj_dict_from_paths` (:244-261).
fn hooked_functions<'py>(
    py: Python<'py>,
    paths: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyDict>> {
    let f = frappe(py)?;
    let out = PyDict::new(py);
    for path in paths.try_iter()? {
        let path = path?;
        let found = match f.getattr("get_module")?.call1((&path,)) {
            Ok(module) => module,
            Err(e) if e.is_instance_of::<PyModuleNotFoundError>(py) => {
                f.getattr("get_attr")?.call1((path,))?
            }
            Err(e) => return Err(e),
        };
        if found.is_instance_of::<PyModule>() {
            let home = found.getattr("__name__")?;
            for member in mattr(py, "inspect", "getmembers")?
                .call1((&found,))?
                .try_iter()?
            {
                let member = member?;
                let function = member.get_item(1)?;
                // Not the functions merely imported into the module.
                if is_plain_function(&function)? && function.getattr("__module__")?.eq(&home)? {
                    out.set_item(member.get_item(0)?, function)?;
                }
            }
        } else if is_plain_function(&found)? {
            out.set_item(found.getattr("__name__")?, found)?;
        }
    }
    Ok(out)
}

/// `get_jinja_hooks` (:234-269): (methods, filters).
#[pyfunction]
fn jinja_hooks(py: Python<'_>) -> PyResult<Bound<'_, PyTuple>> {
    let site = local_opt(py, "site")?;
    if !site.is_some_and(|site| site.is_truthy().unwrap_or(false)) {
        return PyTuple::new(py, [none(py), none(py)]);
    }
    let values = frappe(py)?.getattr("get_hooks")?.call1(("jinja",))?;
    let paths = |kind: &str| values.call_method1("get", (kind, PyList::empty(py)));
    let (methods, filters) = (paths("methods")?, paths("filters")?);
    PyTuple::new(
        py,
        [
            hooked_functions(py, &methods)?.into_any(),
            hooked_functions(py, &filters)?.into_any(),
        ],
    )
}

// ---- jinja_globals.py ----------------------------------------------------------------------------

/// `resolve_class` (:5-20).
fn resolve<'py>(py: Python<'py>, classes: Bound<'py, PyAny>) -> R<'py> {
    let _level = crate::recursion::enter(py)?;
    let join = |parts: Vec<Bound<'py, PyAny>>| -> R<'py> {
        s(py, " ")
            .call_method1("join", (PyList::new(py, parts)?,))?
            .call_method0("strip")
    };
    if classes.is_none() || classes.is(PyBool::new(py, false)) {
        return Ok(s(py, ""));
    }
    if classes.is_instance_of::<PyList>() || classes.is_instance_of::<PyTuple>() {
        let mut parts = Vec::new();
        for class in classes.try_iter()? {
            parts.push(resolve(py, class?)?);
        }
        return join(parts);
    }
    if classes.is_instance_of::<PyDict>() {
        let mut parts = Vec::new();
        for name in classes.try_iter()? {
            let name = name?;
            if classes.get_item(&name)?.is_truthy()? {
                parts.push(name);
            }
        }
        return join(parts);
    }
    Ok(classes)
}

#[pyfunction]
fn jinja_resolve_class<'py>(py: Python<'py>, classes: Bound<'py, PyTuple>) -> R<'py> {
    if classes.len() == 1 {
        resolve(py, classes.get_item(0)?)
    } else {
        resolve(py, classes.into_any())
    }
}

/// `inspect` (:23-31).
#[pyfunction]
fn jinja_inspect<'py>(
    py: Python<'py>,
    var: Bound<'py, PyAny>,
    render: Bound<'py, PyAny>,
) -> R<'py> {
    if !render.is_truthy()? {
        return Ok(s(py, ""));
    }
    let context = PyDict::new(py);
    context.set_item("var", var)?;
    sibling(py, "get_jenv")?
        .call0()?
        .call_method1("from_string", ("<pre>{{ var | pprint | e }}</pre>",))?
        .call_method1("render", (context,))
}

/// `web_blocks` (:40-89) renders Web Templates, which come with the website.
#[pyfunction]
fn jinja_web_blocks(py: Python<'_>) -> PyResult<()> {
    Err(reached(
        py,
        "web_blocks",
        "frappe:frappe/utils/jinja_globals.py:40-89",
    ))
}

/// `include_script`, `include_icons` and `include_style` (:98-144). `kind` is the list of files a
/// browser is told to fetch early.
#[pyfunction]
fn jinja_include<'py>(
    py: Python<'py>,
    kind: &str,
    path: Bound<'py, PyAny>,
    preload: Bound<'py, PyAny>,
) -> R<'py> {
    let path = mattr(py, GLOBALS, "bundled_asset")?.call1((path,))?;
    if preload.is_truthy()? {
        local(py)?
            .getattr("preload_assets")?
            .get_item(kind)?
            .call_method1("append", (&path,))?;
    }
    let text = pystr(&path)?;
    let html = match kind {
        "script" => format!("<script type=\"text/javascript\" src=\"{text}\"></script>"),
        "style" => format!("<link type=\"text/css\" rel=\"stylesheet\" href=\"{text}\">"),
        _ => {
            // Stock joins with `+`: a path that is no text raises.
            let head = s(py, "<script type=\"text/javascript\">fetch(`");
            let tail =
                "?v=${window._version_number}`, {credentials: \"same-origin\"}).then((r) => \
                        r.text()).then((svg) => {let c = document.getElementById(\"all-symbols\"); \
                        c.insertAdjacentHTML(\"beforeend\", svg);});</script>";
            return head.add(path)?.add(tail);
        }
    };
    Ok(s(py, &html))
}

/// `bundled_asset` (:147-157).
#[pyfunction]
fn jinja_bundled_asset<'py>(
    py: Python<'py>,
    path: Bound<'py, PyAny>,
    rtl: Bound<'py, PyAny>,
) -> R<'py> {
    let mut path = path;
    if path.contains(".bundle.")? && !path.call_method1("startswith", ("/assets",))?.is_truthy()? {
        let assets = mattr(py, "frappe.utils", "get_assets_json")?.call0()?;
        if path.call_method1("endswith", (".css",))?.is_truthy()?
            && mattr(py, GLOBALS, "is_rtl")?.call1((rtl,))?.is_truthy()?
        {
            path = s(py, &format!("rtl_{}", pystr(&path)?));
        }
        let built = assets.call_method1("get", (&path,))?;
        if built.is_truthy()? {
            path = built;
        }
    }
    mattr(py, "frappe.website.utils", "abs_url")?.call1((path,))
}

/// `is_rtl` (:160-165): the argument comes back as it is; without one, four languages by exact code.
#[pyfunction]
fn jinja_is_rtl<'py>(py: Python<'py>, rtl: Bound<'py, PyAny>) -> R<'py> {
    if !rtl.is_none() {
        return Ok(rtl);
    }
    let lang = local(py)?.getattr("lang")?;
    o(
        py,
        PyList::new(py, ["ar", "he", "fa", "ps"])?.contains(lang)?,
    )
}

// ---- frappe.website.utils: what templates use of it ----------------------------------------------

/// `abs_url` (frappe:frappe/website/utils.py:251-263).
#[pyfunction]
fn website_abs_url<'py>(py: Python<'py>, path: Bound<'py, PyAny>) -> R<'py> {
    if !path.is_truthy()? {
        return Ok(none(py));
    }
    for start in ["http://", "https://", "tel:", "data:", "/"] {
        if path.call_method1("startswith", (start,))?.is_truthy()? {
            return Ok(path);
        }
    }
    s(py, "/").add(path)
}

/// `extract_comment_tag` (frappe:frappe/website/utils.py:381-388).
#[pyfunction]
fn website_extract_comment_tag<'py>(
    py: Python<'py>,
    source: Bound<'py, PyAny>,
    tag: Bound<'py, PyAny>,
) -> R<'py> {
    let pattern = format!("<!-- {}:([^>]*) -->", pystr(&tag)?);
    let found = mattr(py, "re", "search")?.call1((pattern, source))?;
    if found.is_none() {
        return Ok(found);
    }
    found
        .call_method0("groups")?
        .get_item(0)?
        .call_method0("strip")
}

/// `extract_title` (frappe:frappe/website/utils.py:354-378): the title comment, the first `<h1>` unless
/// it holds a template tag, or the file's name.
#[pyfunction]
fn website_extract_title<'py>(
    py: Python<'py>,
    source: Bound<'py, PyAny>,
    path: Bound<'py, PyAny>,
) -> R<'py> {
    const WEBSITE: &str = "frappe.website.utils";
    let title = mattr(py, WEBSITE, "extract_comment_tag")?.call1((&source, "title"))?;
    if title.is_truthy()? {
        return Ok(title);
    }
    if source.contains("<h1>")? {
        let heading = mattr(py, WEBSITE, "H1_TAG_PATTERN")?
            .call_method1("search", (&source,))?
            .call_method0("group")?
            .call_method0("strip")?;
        let slice = pyo3::types::PySlice::new(py, 0, 300, 1);
        let heading = heading.get_item(slice)?;
        if !heading.contains("{{")? && heading.is_truthy()? {
            return Ok(heading);
        }
    }
    let base = path
        .call_method1("rsplit", (".",))?
        .get_item(0)?
        .call_method1("rstrip", ("/",))?;
    mattr(py, "os.path", "basename")?
        .call1((base,))?
        .call_method1("replace", ("_", " "))?
        .call_method1("replace", ("-", " "))?
        .call_method0("title")
}

/// `get_html_content_based_on_type` (frappe:frappe/website/utils.py:391-405).
#[pyfunction]
fn website_html_content<'py>(
    py: Python<'py>,
    doc: Bound<'py, PyAny>,
    fieldname: Bound<'py, PyAny>,
    content_type: Bound<'py, PyAny>,
) -> R<'py> {
    let get = |suffix: &str| -> R<'py> { doc.call_method1("get", (fieldname.add(suffix)?,)) };
    let mut content = doc.call_method1("get", (&fieldname,))?;
    if content_type.eq("Markdown")? {
        content = mattr(py, "frappe.utils", "md_to_html")?.call1((get("_md")?,))?;
    } else if content_type.eq("HTML")? {
        content = get("_html")?;
    }
    if content.is_none() {
        return Ok(s(py, ""));
    }
    Ok(content)
}

// ---- frappe.www.printview: the columns of a table that show ---------------------------------------

const PRINTVIEW: &str = "frappe.www.printview";

/// `is_visible` (frappe:frappe/www/printview.py:811-819).
#[pyfunction]
fn printview_is_visible(df: Bound<'_, PyAny>, doc: Bound<'_, PyAny>) -> PyResult<bool> {
    let py = df.py();
    let kind = df.getattr("fieldtype")?;
    if PyTuple::new(py, ["Section Break", "Column Break", "Button"])?.contains(&kind)? {
        return Ok(false);
    }
    let permlevel = df.getattr("permlevel")?;
    let name = df.getattr("fieldname")?;
    if permlevel.is_truthy()?
        && permlevel.gt(0)?
        && !doc
            .call_method1("has_permlevel_access_to", (&name, &df))?
            .is_truthy()?
    {
        return Ok(false);
    }
    Ok(!doc.call_method1("is_print_hide", (name, df))?.is_truthy()?)
}

/// `column_has_value` (frappe:frappe/www/printview.py:1057-1075).
#[pyfunction]
fn printview_column_has_value(
    py: Python<'_>,
    data: Bound<'_, PyAny>,
    fieldname: Bound<'_, PyAny>,
    col_df: Bound<'_, PyAny>,
) -> PyResult<bool> {
    let kind = col_df.getattr("fieldtype")?;
    if (kind.eq("Float")? || kind.eq("Currency")?)
        && !col_df.getattr("print_hide_if_no_value")?.is_truthy()?
    {
        return Ok(true);
    }
    for row in data.try_iter()? {
        let value = row?.call_method1("get", (&fieldname,))?;
        if !value.is_truthy()? {
            continue;
        }
        if !value.is_instance_of::<PyString>() {
            return Ok(true);
        }
        let text = mattr(py, PRINTVIEW, "strip_html")?
            .call1((value,))?
            .call_method0("strip")?;
        if text.is_truthy()? {
            return Ok(true);
        }
    }
    Ok(false)
}

/// `get_visible_columns` (frappe:frappe/www/printview.py:1026-1054).
#[pyfunction]
fn printview_get_visible_columns<'py>(
    py: Python<'py>,
    data: Bound<'py, PyAny>,
    table_meta: Bound<'py, PyAny>,
    df: Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyList>> {
    let columns = PyList::empty(py);
    let first = data.get_item(0)?;
    let doc = if first.is_truthy()? {
        first
    } else {
        frappe(py)?
            .getattr("new_doc")?
            .call1((df.getattr("options")?,))?
    };
    let hidden = df.call_method1("get", ("hide_in_print_layout",))?;
    let hidden = if hidden.is_truthy()? {
        hidden
    } else {
        PyList::empty(py).into_any()
    };
    let shows = |column: &Bound<'py, PyAny>| -> PyResult<bool> {
        if hidden.contains(column.getattr("fieldname")?)? {
            return Ok(false);
        }
        Ok(mattr(py, PRINTVIEW, "is_visible")?
            .call1((column, &doc))?
            .is_truthy()?
            && mattr(py, PRINTVIEW, "column_has_value")?
                .call1((&data, column.call_method1("get", ("fieldname",))?, column))?
                .is_truthy()?)
    };
    let chosen = df.call_method1("get", ("visible_columns",))?;
    if chosen.is_truthy()? {
        // The columns the print format builder chose, over the field's own properties.
        for column in chosen.try_iter()? {
            let column = column?;
            let field = table_meta
                .call_method1("get_field", (column.call_method1("get", ("fieldname",))?,))?;
            if !field.is_truthy()? {
                continue;
            }
            let merged = field_as_dict(&field)?.call_method0("copy")?;
            merged.call_method1("update", (column,))?;
            if shows(&merged)? {
                columns.append(merged)?;
            }
        }
    } else {
        for field in table_meta.getattr("fields")?.try_iter()? {
            let field = field?;
            if shows(&field)? {
                columns.append(field)?;
            }
        }
    }
    Ok(columns)
}

/// `docfield.as_dict()`: RFrappe's `Meta` keeps its fields as `_dict`, which is that already.
fn field_as_dict<'py>(field: &Bound<'py, PyAny>) -> R<'py> {
    if field.is_instance_of::<PyDict>() {
        Ok(field.clone())
    } else {
        field.call_method0("as_dict")
    }
}

pub(crate) fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    macro_rules! add {
        ($($f:ident),* $(,)?) => { $( m.add_function(wrap_pyfunction!($f, m)?)?; )* };
    }
    add!(
        jinja_guess_is_path,
        jinja_get_jenv,
        jinja_get_template,
        jinja_compile,
        jinja_error_message,
        jinja_make_loader,
        jinja_set_filters,
        jinja_hooks,
        jinja_resolve_class,
        jinja_inspect,
        jinja_web_blocks,
        jinja_include,
        jinja_bundled_asset,
        jinja_is_rtl,
        website_abs_url,
        website_extract_comment_tag,
        website_extract_title,
        website_html_content,
        printview_is_visible,
        printview_column_has_value,
        printview_get_visible_columns,
    );
    Ok(())
}
