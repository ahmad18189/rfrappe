//! `frappe.utils.pdf` around the program that makes the PDF (BOT-03 batch 1c,
//! frappe:frappe/utils/pdf.py): its options, the HTML it gets, the header and footer files, and what
//! is done with its answer.
//!
//! The libraries are stock's: pdfkit calls the program, bs4 and cssutils read the HTML and its styles,
//! pypdf writes the answer again. Nothing here installs or fetches a program: without one on PATH
//! pdfkit raises, as in stock.

use crate::desk_assign::{mattr, none, throw, tr};
use crate::recursion;
use crate::utils::{builtin, cstr_obj, frappe, kw, local, pystr, s, R};
use pyo3::exceptions::PyOSError;
use pyo3::prelude::*;
use pyo3::types::{PyBool, PyCFunction, PyDict, PyList, PySet, PyTuple};
use std::collections::BTreeSet;

/// A name of `frappe.utils.pdf`, looked up when it is used, as stock's functions do.
fn pdf<'py>(py: Python<'py>, name: &str) -> R<'py> {
    mattr(py, "frappe.utils.pdf", name)
}

fn soup_of<'py>(py: Python<'py>, html: &Bound<'py, PyAny>, parser: &str) -> R<'py> {
    mattr(py, "bs4", "BeautifulSoup")?.call1((html, parser))
}

fn stream<'py>(py: Python<'py>, data: Option<&Bound<'py, PyAny>>) -> R<'py> {
    let class = mattr(py, "io", "BytesIO")?;
    match data {
        Some(data) => class.call1((data,)),
        None => class.call0(),
    }
}

fn get_single<'py>(py: Python<'py>, field: &str) -> R<'py> {
    frappe(py)?
        .getattr("db")?
        .call_method1("get_single_value", ("Print Settings", field))
}

/// `options.get(key)`.
fn get<'py>(options: &Bound<'py, PyAny>, key: &str) -> R<'py> {
    options.call_method1("get", (key,))
}

// ---- options -----------------------------------------------------------------------------------

/// `_hostname` (pdf.py:262-272): the host of a URL, or of a name with or without a port.
#[pyfunction]
fn pdf_hostname<'py>(py: Python<'py>, value: Bound<'py, PyAny>) -> R<'py> {
    let value = if value.contains("://")? {
        value
    } else {
        s(py, "//").add(value)?
    };
    mattr(py, "urllib.parse", "urlparse")?
        .call1((value,))?
        .getattr("hostname")
}

/// `_pdf_bypass_proxy_hosts` (:241-259): the site's own host and its other domains, which are all the
/// program may fetch from.
#[pyfunction]
fn pdf_bypass_proxy_hosts(py: Python<'_>) -> PyResult<Vec<String>> {
    let hostname = pdf(py, "_hostname")?;
    let no = PyBool::new(py, false).to_owned().into_any();
    let site = mattr(py, "frappe.utils", "get_url")?
        .call((), Some(&kw(py, &[("allow_header_override", no)])?))?;
    let mut hosts = BTreeSet::new();
    let mut add = |value: Bound<'_, PyAny>| -> PyResult<()> {
        let host = hostname.call1((value,))?;
        if !host.is_none() {
            hosts.insert(pystr(&host)?);
        }
        Ok(())
    };
    add(site)?;
    let domains = frappe(py)?.getattr("conf")?.getattr("domains")?;
    if domains.is_truthy()? {
        for domain in domains.try_iter()? {
            let domain = domain?;
            add(if domain.is_instance_of::<PyDict>() {
                domain.get_item("domain")?
            } else {
                domain
            })?;
        }
    }
    Ok(hosts.into_iter().collect())
}

/// The files the program reads, which only `cleanup` removes.
const TEMPORARY: [&str; 3] = ["header-html", "footer-html", "cookie-jar"];

/// Those of them the caller brought.
fn given<'py>(options: &Bound<'py, PyAny>) -> PyResult<Vec<Bound<'py, PyAny>>> {
    TEMPORARY.iter().map(|key| get(options, key)).collect()
}

/// What `run` answers. If it fails, the files it made and named in `options` are removed
/// (docs/catalog/batch-1c-deviations.txt 15).
fn or_remove<'py, T>(
    options: &Bound<'py, PyAny>,
    given: &[Bound<'py, PyAny>],
    run: impl FnOnce() -> PyResult<T>,
) -> PyResult<T> {
    let answer = run();
    if answer.is_err() {
        for (key, given) in TEMPORARY.iter().zip(given) {
            let made = get(options, key).ok().filter(|path| !path.is(given));
            if let Some(path) = made.and_then(|path| path.extract::<String>().ok()) {
                let _ = std::fs::remove_file(path);
            }
        }
    }
    answer
}

/// `prepare_options` (:275-320): `[html, options]`. The caller's dict is changed and handed back,
/// unless it is empty.
#[pyfunction]
fn pdf_prepare_options<'py>(
    py: Python<'py>,
    html: Bound<'py, PyAny>,
    options: Bound<'py, PyAny>,
) -> PyResult<(Bound<'py, PyAny>, Bound<'py, PyAny>)> {
    let options = if options.is_truthy()? {
        options
    } else {
        PyDict::new(py).into_any()
    };
    let html = or_remove(&options, &given(&options)?, || {
        fill_options(py, html, &options)
    })?;
    Ok((html, options))
}

fn fill_options<'py>(
    py: Python<'py>,
    html: Bound<'py, PyAny>,
    options: &Bound<'py, PyAny>,
) -> R<'py> {
    for key in ["print-media-type", "background", "images", "quiet"] {
        options.set_item(key, none(py))?;
    }
    options.set_item("encoding", "UTF-8")?;
    for key in ["margin-right", "margin-left"] {
        if !get(options, key)?.is_truthy()? {
            options.set_item(key, "15mm")?;
        }
    }
    let (html, from_html): (Bound<'py, PyAny>, Bound<'py, PyAny>) =
        pdf(py, "read_options_from_html")?
            .call1((html,))?
            .extract()?;
    if from_html.is_truthy()? {
        options.call_method1("update", (from_html,))?;
    }
    options.call_method1("update", (pdf(py, "get_cookie_options")?.call0()?,))?;
    let html = pdf(py, "inline_private_images")?.call1((html,))?;

    let mut size = get(options, "page-size")?;
    if !size.is_truthy()? {
        size = get_single(py, "pdf_page_size")?;
    }
    if !size.is_truthy()? {
        size = s(py, "A4");
    }
    if size.eq("Custom")? {
        options.call_method1("pop", ("page-size", none(py)))?;
        for (key, field) in [
            ("page-height", "pdf_page_height"),
            ("page-width", "pdf_page_width"),
        ] {
            let mut value = get(options, key)?;
            if !value.is_truthy()? {
                value = get_single(py, field)?;
            }
            options.set_item(key, value)?;
        }
    } else {
        options.set_item("page-size", size)?;
    }
    Ok(html)
}

/// `get_cookie_options` (:323-337): the session's cookie in a file of its own, for the site's host.
#[pyfunction]
fn pdf_get_cookie_options(py: Python<'_>) -> PyResult<Bound<'_, PyDict>> {
    let options = PyDict::new(py);
    let f = frappe(py)?;
    let session = f.getattr("session")?;
    if !session.is_truthy()?
        || !session.getattr("sid")?.is_truthy()?
        || !local(py)?.hasattr("request")?
    {
        return Ok(options);
    }
    let jar = format!("/tmp/{}.jar", pystr(&f.getattr("generate_hash")?.call0()?)?);
    let host = pystr(&mattr(py, "frappe.utils", "get_host_name")?.call0()?)?;
    let domain = host.split(':').next().unwrap_or("");
    let sid = pystr(&session.getattr("sid")?)?;
    std::fs::write(&jar, format!("sid={sid}; Domain={domain};\n"))?;
    options.set_item("cookie-jar", jar)?;
    Ok(options)
}

/// `read_options_from_html` (:340-364): the header, the footer and the page of `.print-format`.
#[pyfunction]
fn pdf_read_options_from_html<'py>(
    py: Python<'py>,
    html: Bound<'py, PyAny>,
) -> PyResult<(Bound<'py, PyAny>, Bound<'py, PyDict>)> {
    const ATTRS: &[&str] = &[
        "margin-top",
        "margin-bottom",
        "margin-left",
        "margin-right",
        "page-size",
        "header-spacing",
        "orientation",
        "page-width",
        "page-height",
    ];
    let options = PyDict::new(py);
    let soup = soup_of(py, &html, "html5lib")?;
    options.call_method1(
        "update",
        (pdf(py, "prepare_header_footer")?.call1((&soup,))?,),
    )?;
    let none = none(py);
    or_remove(
        options.as_any(),
        &[none.clone(), none.clone(), none],
        || {
            pdf(py, "toggle_visible_pdf")?.call1((&soup,))?;
            for style in pdf(py, "get_print_format_styles")?
                .call1((&soup,))?
                .try_iter()?
            {
                let style = style?;
                let name = pystr(&style.getattr("name")?)?;
                if ATTRS.contains(&name.as_str()) {
                    options.set_item(name, style.getattr("value")?)?;
                }
            }
            Ok(soup.str()?.into_any())
        },
    )
    .map(|html| (html, options.clone()))
}

/// `get_print_format_styles` (:367-406): the properties of the rules that name `.print-format` itself,
/// not something inside it. `@import` fetches nothing.
#[pyfunction]
fn pdf_get_print_format_styles<'py>(
    py: Python<'py>,
    soup: Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyList>> {
    let log = frappe(py)?.getattr("logger")?.call1(("cssutils",))?;
    mattr(py, "cssutils", "log")?.call_method1("setLog", (log,))?;
    let mut sheet = String::new();
    for tag in soup.call_method1("find_all", ("style",))?.try_iter()? {
        sheet.push_str(&pystr(&cstr_obj(py, &tag?.getattr("string")?)?)?);
    }
    let fetch = PyCFunction::new_closure(
        py,
        None,
        None,
        |args: &Bound<'_, PyTuple>, _: Option<&Bound<'_, PyDict>>| -> PyResult<Py<PyAny>> {
            let py = args.py();
            Ok((none(py), "").into_pyobject(py)?.into_any().unbind())
        },
    )?;
    let sheet = mattr(py, "cssutils", "CSSParser")?
        .call((), Some(&kw(py, &[("fetcher", fetch.into_any())])?))?
        .call_method1("parseString", (sheet,))?;
    let rule_class = mattr(py, "cssutils", "css")?.getattr("CSSStyleRule")?;
    let out = PyList::empty(py);
    for rule in sheet.try_iter()? {
        let rule = rule?;
        if !rule.is_instance(&rule_class)? {
            continue;
        }
        let selector = pystr(&rule.getattr("selectorText")?)?;
        if selector.split(',').any(|x| x.trim() == ".print-format") {
            for entry in rule.getattr("style")?.try_iter()? {
                out.append(entry?)?;
            }
        }
    }
    Ok(out)
}

// ---- images, header and footer -----------------------------------------------------------------

/// `inline_private_images` (:409-416): the program has no right to them, so they go into the HTML.
#[pyfunction]
fn pdf_inline_private_images<'py>(py: Python<'py>, html: Bound<'py, PyAny>) -> R<'py> {
    let soup = soup_of(py, &html, "html.parser")?;
    for img in soup.call_method1("find_all", ("img",))?.try_iter()? {
        let img = img?;
        let data = pdf(py, "_get_base64_image")?.call1((img.get_item("src")?,))?;
        if data.is_truthy()? {
            img.set_item("src", data)?;
        }
    }
    Ok(soup.str()?.into_any())
}

/// The body of `_get_base64_image` (:419-436): a private image the user may read.
#[pyfunction]
fn pdf_base64_image<'py>(py: Python<'py>, src: Bound<'py, PyAny>) -> R<'py> {
    let parse = |name: &str| mattr(py, "urllib.parse", name);
    let url = parse("urlparse")?.call1((src,))?;
    let path = parse("unquote")?.call1((url.getattr("path")?,))?;
    let query = parse("parse_qs")?.call1((url.getattr("query")?,))?;
    let mime = mattr(py, "mimetypes", "guess_type")?
        .call1((&path,))?
        .get_item(0)?;
    if mime.is_none() || !pystr(&mime)?.starts_with("image/") {
        return Ok(none(py));
    }
    let mut name = none(py);
    let fid = get(&query, "fid")?;
    if fid.is_truthy()? && fid.get_item(0)?.is_truthy()? {
        name = fid.get_item(0)?;
    }
    let file = pdf(py, "find_file_by_url")?.call((path,), Some(&kw(py, &[("name", name)])?))?;
    if !file.is_truthy()? || !file.getattr("is_private")?.is_truthy()? {
        return Ok(none(py));
    }
    let data = mattr(py, "base64", "b64encode")?
        .call1((file.call_method0("get_content")?,))?
        .call_method0("decode")?;
    Ok(s(
        py,
        &format!("data:{};base64,{}", pystr(&mime)?, pystr(&data)?),
    ))
}

/// `prepare_header_footer` (:439-484): `#header-html` and `#footer-html` leave the body and become
/// files of their own, made by the last `pdf_header_html` and `pdf_footer_html` hook.
#[pyfunction]
fn pdf_prepare_header_footer<'py>(
    py: Python<'py>,
    soup: Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyDict>> {
    let options = PyDict::new(py);
    let none = none(py);
    or_remove(
        options.as_any(),
        &[none.clone(), none.clone(), none],
        || header_footer(py, soup, &options),
    )?;
    Ok(options)
}

fn header_footer<'py>(
    py: Python<'py>,
    soup: Bound<'py, PyAny>,
    options: &Bound<'py, PyDict>,
) -> PyResult<()> {
    let f = frappe(py)?;
    let head = soup.call_method1("find", ("head",))?.getattr("contents")?;
    let styles = soup.call_method1("find_all", ("style",))?;
    let bundle = pdf(py, "bundled_asset")?.call1(("print.bundle.css",))?;
    let bundle = mattr(py, "os", "path")?.call_method1(
        "join",
        (
            local(py)?.getattr("sites_path")?,
            bundle.call_method1("lstrip", ("/",))?,
        ),
    )?;
    let css = f.getattr("read_file")?.call1((bundle,))?;
    for (html_id, hook, margin) in [
        ("header-html", "pdf_header_html", "margin-top"),
        ("footer-html", "pdf_footer_html", "margin-bottom"),
    ] {
        let by_id = kw(py, &[("id", s(py, html_id))])?;
        let content = soup.getattr("find")?.call((), Some(&by_id))?;
        if !content.is_truthy()? {
            options.set_item(margin, "15mm")?;
            continue;
        }
        let content = content.call_method0("extract")?;
        for tag in soup
            .getattr("find_all")?
            .call((), Some(&by_id))?
            .try_iter()?
        {
            tag?.call_method0("extract")?;
        }
        pdf(py, "toggle_visible_pdf")?.call1((&content,))?;
        let method = f.getattr("get_hooks")?.call1((hook,))?.get_item(-1)?;
        let html = f.getattr("call")?.call(
            (method,),
            Some(&kw(
                py,
                &[
                    ("soup", soup.clone()),
                    ("head", head.clone()),
                    ("content", content),
                    ("styles", styles.clone()),
                    ("html_id", s(py, html_id)),
                    ("css", css.clone()),
                ],
            )?),
        )?;
        let hash = pystr(&f.getattr("generate_hash")?.call0()?)?;
        let path = format!("/tmp/frappe-pdf-{hash}.html");
        std::fs::write(&path, pystr(&html)?)?;
        options.set_item(html_id, path)?;
    }
    Ok(())
}

/// `cleanup` (:487-490).
#[pyfunction]
fn pdf_cleanup(options: Bound<'_, PyAny>) -> PyResult<()> {
    let os = options.py();
    for key in TEMPORARY {
        let path = get(&options, key)?;
        if path.is_truthy()?
            && mattr(os, "os", "path")?
                .call_method1("exists", (&path,))?
                .is_truthy()?
        {
            mattr(os, "os", "remove")?.call1((path,))?;
        }
    }
    Ok(())
}

/// `toggle_visible_pdf` (:493-500).
#[pyfunction]
fn pdf_toggle_visible_pdf(soup: Bound<'_, PyAny>) -> PyResult<()> {
    let py = soup.py();
    let with_class = |name: &str| -> PyResult<_> {
        let class = kw(py, &[("class", s(py, name))])?;
        soup.getattr("find_all")?
            .call((), Some(&kw(py, &[("attrs", class.into_any())])?))?
            .try_iter()
    };
    for tag in with_class("visible-pdf")? {
        tag?.getattr("attrs")?
            .get_item("class")?
            .call_method1("remove", ("visible-pdf",))?;
    }
    for tag in with_class("hidden-pdf")? {
        tag?.call_method0("extract")?;
    }
    Ok(())
}

// ---- the program and its answer ----------------------------------------------------------------

/// `get_wkhtmltopdf_version` (:513-524). Stock means to keep the answer in Redis, but passes None as
/// the hash's field, which its `hget` and `hset` both ignore: the program is asked every time.
#[pyfunction]
fn pdf_get_wkhtmltopdf_version<'py>(py: Python<'py>) -> R<'py> {
    const KEY: &str = "wkhtmltopdf_version";
    let cache = frappe(py)?.getattr("cache")?;
    let mut version = cache.call_method1("hget", (KEY, none(py)))?;
    if !version.is_truthy()? {
        let ask = || -> R<'py> {
            let answer = mattr(py, "subprocess", "check_output")?
                .call1((PyList::new(py, ["wkhtmltopdf", "--version"])?,))?
                .call_method1("decode", ("utf-8",))?
                .call_method1("split", (" ",))?
                .get_item(1)?;
            cache.call_method1("hset", (KEY, none(py), &answer))?;
            Ok(answer)
        };
        match ask() {
            Ok(answer) => version = answer,
            Err(e) if e.is_instance_of::<pyo3::exceptions::PyException>(py) => {}
            Err(e) => return Err(e),
        }
    }
    Ok(if version.is_truthy()? {
        version
    } else {
        s(py, "0")
    })
}

/// `is_wkhtmltopdf_valid` (:505-510): the build with patched Qt.
#[pyfunction]
fn pdf_is_wkhtmltopdf_valid(py: Python<'_>) -> PyResult<bool> {
    let ask = || -> PyResult<bool> {
        let answer = mattr(py, "subprocess", "check_output")?
            .call1((PyList::new(py, ["wkhtmltopdf", "--version"])?,))?
            .call_method1("decode", ("utf-8",))?;
        Ok(pystr(&answer)?.to_lowercase().contains("qt"))
    };
    match ask() {
        Err(e) if e.is_instance_of::<pyo3::exceptions::PyException>(py) => Ok(false),
        other => other,
    }
}

/// `get_file_data_from_writer` (:229-238).
#[pyfunction]
fn pdf_get_file_data_from_writer<'py>(py: Python<'py>, writer: Bound<'py, PyAny>) -> R<'py> {
    let out = stream(py, None)?;
    writer.call_method1("write", (&out,))?;
    out.call_method1("seek", (0,))?;
    out.call_method0("read")
}

/// `get_pdf` (:110-169). The switches that keep the program away from local files, scripts and other
/// hosts are set last, over whatever the caller or the HTML says.
#[pyfunction]
fn pdf_get_pdf<'py>(
    py: Python<'py>,
    html: Bound<'py, PyAny>,
    options: Bound<'py, PyAny>,
    output: Bound<'py, PyAny>,
    smart_shrinking: Bound<'py, PyAny>,
) -> R<'py> {
    let html = pdf(py, "scrub_urls")?.call1((html,))?;
    let given = if options.is_truthy()? {
        given(&options)?
    } else {
        vec![none(py); TEMPORARY.len()]
    };
    let (html, options): (Bound<'py, PyAny>, Bound<'py, PyAny>) = pdf(py, "prepare_options")?
        .call1((html, options))?
        .extract()?;
    or_remove(&options, &given, || {
        for (key, value) in [
            ("disable-javascript", ""),
            ("disable-local-file-access", ""),
            ("proxy", "http://0.0.0.0:0"),
        ] {
            options.set_item(key, value)?;
        }
        options.set_item(
            "bypass-proxy-for",
            pdf(py, "_pdf_bypass_proxy_hosts")?.call0()?,
        )?;
        if !smart_shrinking.is_truthy()? {
            let version = mattr(py, "packaging.version", "Version")?;
            let installed = pdf(py, "get_wkhtmltopdf_version")?.call0()?;
            if version
                .call1((installed,))?
                .gt(version.call1(("0.12.3",))?)?
            {
                options.set_item("disable-smart-shrinking", "")?;
            }
        }
        Ok(())
    })?;

    let answer = answer_of(py, &html, &options);
    pdf(py, "cleanup")?.call1((&options,))?;
    let reader = answer?;

    // read before anything else, as in stock, which never uses it with `output`
    let password = if options.contains("password")? {
        Some(options.get_item("password")?)
    } else {
        None
    };
    if output.is_truthy()? {
        output.call_method1("append_pages_from_reader", (reader,))?;
        return Ok(output);
    }
    let writer = mattr(py, "pypdf", "PdfWriter")?.call0()?;
    writer.call_method1("append_pages_from_reader", (reader,))?;
    if let Some(password) = password {
        writer.call_method1("encrypt", (password,))?;
    }
    pdf(py, "get_file_data_from_writer")?.call1((writer,))
}

/// The program's answer as a reader of its pages. An error of the program that is about a missing
/// image or page of the document becomes one sentence for the user.
fn answer_of<'py>(
    py: Python<'py>,
    html: &Bound<'py, PyAny>,
    options: &Bound<'py, PyAny>,
) -> R<'py> {
    let run = || -> R<'py> {
        let data = mattr(py, "pdfkit", "from_string")?.call(
            (html,),
            Some(&kw(
                py,
                &[
                    ("options", options.clone()),
                    ("verbose", PyBool::new(py, true).to_owned().into_any()),
                ],
            )?),
        )?;
        mattr(py, "pypdf", "PdfReader")?.call1((stream(py, Some(&data))?,))
    };
    let error = match run() {
        Err(e) if e.is_instance_of::<PyOSError>(py) => e,
        other => return other,
    };
    let text = pystr(error.value(py).as_any())?;
    for known in pdf(py, "PDF_CONTENT_ERRORS")?.try_iter()? {
        if text.contains(&pystr(&known?)?) {
            builtin(py, "print")?.call1((html, options))?;
            let msg = tr(py, "PDF generation failed because of broken image links")?;
            return Err(throw(py, &msg, None, None));
        }
    }
    Err(error)
}

// ---- a PDF's content ---------------------------------------------------------------------------

/// `has_javascript` inside `pdf_contains_js` (:544-565): a `/JS` anywhere below `object`. A reference is
/// followed once, and never to a parent.
fn has_script<'py>(object: &Bound<'py, PyAny>, seen: &Bound<'py, PySet>) -> PyResult<bool> {
    let py = object.py();
    let _level = recursion::enter(py)?;
    let mut object = object.clone();
    if object.is_instance(&mattr(py, "pypdf.generic", "IndirectObject")?)? {
        let key = (object.getattr("idnum")?, object.getattr("generation")?).into_pyobject(py)?;
        if seen.contains(&key)? {
            return Ok(false);
        }
        seen.add(key)?;
        object = object.call_method0("get_object")?;
    }
    if object.is_instance_of::<PyDict>() {
        for item in object.call_method0("items")?.try_iter()? {
            let (key, value): (Bound<'py, PyAny>, Bound<'py, PyAny>) = item?.extract()?;
            if key.eq("/Parent")? {
                continue;
            }
            if key.eq("/JS")? || has_script(&value, seen)? {
                return Ok(true);
            }
        }
    } else if object.is_instance_of::<PyList>() {
        for item in object.try_iter()? {
            if has_script(&item?, seen)? {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

/// The root and every page of a document, each with a memory of its own (:567-575).
fn document_has_script(reader: &Bound<'_, PyAny>, root: &Bound<'_, PyAny>) -> PyResult<bool> {
    let py = reader.py();
    if has_script(root, &PySet::empty(py)?)? {
        return Ok(true);
    }
    for page in reader.getattr("pages")?.try_iter()? {
        if has_script(&page?, &PySet::empty(py)?)? {
            return Ok(true);
        }
    }
    Ok(false)
}

/// `pdf_contains_js` (:527-582): False for a file that cannot be decrypted.
#[pyfunction]
fn pdf_contains_js(py: Python<'_>, file_content: Bound<'_, PyAny>) -> PyResult<bool> {
    let locked = mattr(py, "pypdf.errors", "FileNotDecryptedError")?;
    let reader = mattr(py, "pypdf", "PdfReader")?.call1((stream(py, Some(&file_content))?,))?;
    let root = reader
        .getattr("trailer")?
        .call_method1("get", ("/Root", PyDict::new(py)))?;
    match document_has_script(&reader, &root) {
        Err(e) if e.matches(py, locked)? => Ok(false),
        found => found,
    }
}

/// `get_host_url` (:585-589).
#[pyfunction]
fn pdf_get_host_url<'py>(py: Python<'py>) -> R<'py> {
    let request = frappe(py)?.getattr("request")?;
    if request.is_truthy()? {
        return request.getattr("host_url");
    }
    pdf(py, "get_url")?.call0()?.add("/")
}

pub(crate) fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(pdf_hostname, m)?)?;
    m.add_function(wrap_pyfunction!(pdf_bypass_proxy_hosts, m)?)?;
    m.add_function(wrap_pyfunction!(pdf_prepare_options, m)?)?;
    m.add_function(wrap_pyfunction!(pdf_get_cookie_options, m)?)?;
    m.add_function(wrap_pyfunction!(pdf_read_options_from_html, m)?)?;
    m.add_function(wrap_pyfunction!(pdf_get_print_format_styles, m)?)?;
    m.add_function(wrap_pyfunction!(pdf_inline_private_images, m)?)?;
    m.add_function(wrap_pyfunction!(pdf_base64_image, m)?)?;
    m.add_function(wrap_pyfunction!(pdf_prepare_header_footer, m)?)?;
    m.add_function(wrap_pyfunction!(pdf_cleanup, m)?)?;
    m.add_function(wrap_pyfunction!(pdf_toggle_visible_pdf, m)?)?;
    m.add_function(wrap_pyfunction!(pdf_get_wkhtmltopdf_version, m)?)?;
    m.add_function(wrap_pyfunction!(pdf_is_wkhtmltopdf_valid, m)?)?;
    m.add_function(wrap_pyfunction!(pdf_get_file_data_from_writer, m)?)?;
    m.add_function(wrap_pyfunction!(pdf_get_pdf, m)?)?;
    m.add_function(wrap_pyfunction!(pdf_get_host_url, m)?)?;
    m.add_function(wrap_pyfunction!(pdf_contains_js, m)?)?;
    Ok(())
}
