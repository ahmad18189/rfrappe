//! `frappe.utils.file_manager` and the reading half of the File controller (BOT-03 batch 1c,
//! frappe:frappe/utils/file_manager.py, frappe:frappe/core/doctype/file/file.py:801-840, 1017-1018,
//! 1129-1166, frappe:frappe/core/doctype/file/utils.py:477-498).
//!
//! Saving and deleting a File need its controller, which is not built: `save_file` stops, visibly,
//! before it writes anything, and `remove_file` stops at the controller's `on_trash`.

use crate::desk_assign::{db, mattr, none, o, session_user, throw, tr};
use crate::imports::Modules;
use crate::links::{eq, qdts};
use crate::qb::RunQuery;
use crate::utils::{builtin, cint_impl, cstr_obj, frappe, kw, not_built, pystr, s, R};
use pyo3::exceptions::{PyImportError, PyUnicodeDecodeError};
use pyo3::prelude::*;
use pyo3::types::{PyBool, PyBytes, PyDict, PyList, PyString, PyTuple};

/// A name of `frappe.utils.file_manager`, looked up when it is used, as stock's functions do.
fn fm<'py>(py: Python<'py>, name: &str) -> R<'py> {
    mattr(py, "frappe.utils.file_manager", name)
}

fn os_path(py: Python<'_>) -> R<'_> {
    mattr(py, "os", "path")
}

fn yes(py: Python<'_>) -> Bound<'_, PyAny> {
    PyBool::new(py, true).to_owned().into_any()
}

/// `content.encode()` of a text, anything else as it is.
fn as_bytes<'py>(content: Bound<'py, PyAny>) -> R<'py> {
    if content.is_instance_of::<PyString>() {
        return content.call_method0("encode");
    }
    Ok(content)
}

/// `_(text).format(value)`, thrown.
fn refuse(py: Python<'_>, text: &str, value: &Bound<'_, PyAny>) -> PyErr {
    match tr(py, text).and_then(|t| t.call_method1("format", (value,))) {
        Ok(msg) => throw(py, &msg, None, None),
        Err(e) => e,
    }
}

/// `realpath(path)` is outside `realpath(base)`.
fn is_outside(py: Python<'_>, base: Bound<'_, PyAny>, path: &Bound<'_, PyAny>) -> PyResult<bool> {
    let os_path = os_path(py)?;
    let base = os_path.call_method1("realpath", (base,))?;
    let path = os_path.call_method1("realpath", (path,))?;
    os_path
        .call_method1("commonpath", ((&base, path),))?
        .ne(&base)
}

// ---- frappe.utils ------------------------------------------------------------------------------

/// `get_hook_method` (frappe:frappe/utils/__init__.py:729-735).
#[pyfunction]
fn utils_get_hook_method<'py>(
    py: Python<'py>,
    hook_name: Bound<'py, PyAny>,
    fallback: Bound<'py, PyAny>,
) -> R<'py> {
    let f = frappe(py)?;
    let method = f.getattr("get_hooks")?.call1((hook_name,))?;
    if method.is_truthy()? {
        return f.getattr("get_attr")?.call1((method.get_item(0)?,));
    }
    Ok(if fallback.is_truthy()? {
        fallback
    } else {
        none(py)
    })
}

/// `call_hook_method` (frappe:frappe/utils/__init__.py:738-743): once a method has answered, the
/// later ones are not called.
#[pyfunction]
fn utils_call_hook_method<'py>(
    py: Python<'py>,
    hook: Bound<'py, PyAny>,
    args: Bound<'py, PyTuple>,
    kwargs: Bound<'py, PyDict>,
) -> R<'py> {
    let f = frappe(py)?;
    let mut out = none(py);
    for name in f.getattr("get_hooks")?.call1((hook,))?.try_iter()? {
        let name = name?;
        if !out.is_truthy()? {
            out = f
                .getattr("get_attr")?
                .call1((name,))?
                .call(&args, Some(&kwargs))?;
        }
    }
    Ok(out)
}

/// `touch_file` (frappe:frappe/utils/__init__.py:714-717).
#[pyfunction]
fn utils_touch_file<'py>(py: Python<'py>, path: Bound<'py, PyAny>) -> R<'py> {
    let file = builtin(py, "open")?.call1((&path, "a"))?;
    let touched = mattr(py, "os", "utime")?.call1((&path, none(py)));
    file.call_method0("close")?;
    touched?;
    Ok(path)
}

/// `create_folder` (frappe:frappe/utils/__init__.py:1315-1326).
#[pyfunction]
fn utils_create_folder<'py>(
    py: Python<'py>,
    path: Bound<'py, PyAny>,
    with_init: Bound<'py, PyAny>,
) -> PyResult<()> {
    let os_path = os_path(py)?;
    if os_path.call_method1("exists", (&path,))?.is_truthy()? {
        return Ok(());
    }
    mattr(py, "os", "makedirs")?.call1((&path,))?;
    if with_init.is_truthy()? {
        let file = os_path.call_method1("join", (path, "__init__.py"))?;
        mattr(py, "frappe.utils", "touch_file")?.call1((file,))?;
    }
    Ok(())
}

// ---- file_manager: the content -----------------------------------------------------------------

/// `safe_b64decode` (file_manager.py:22-34): the padding that may be missing is added.
#[pyfunction]
fn file_safe_b64decode<'py>(py: Python<'py>, binary: Bound<'py, PyAny>) -> R<'py> {
    let padded = binary.add(PyBytes::new(py, b"==="))?;
    mattr(py, "base64", "b64decode")?.call1((padded,))
}

/// The part after the first comma of a data URI, decoded (:148-154, and `decode_file_content`,
/// frappe:frappe/core/doctype/file/utils.py:477-482). `decoder` is `safe_b64decode` as the caller's
/// module holds it.
fn decode_content<'py>(content: Bound<'py, PyAny>, decoder: Bound<'py, PyAny>) -> R<'py> {
    let mut content = as_bytes(content)?;
    let comma = PyBytes::new(content.py(), b",");
    if content.contains(&comma)? {
        content = content.call_method1("split", (comma,))?.get_item(1)?;
    }
    decoder.call1((content,))
}

/// `get_file_url` (:36-38).
#[pyfunction]
fn file_get_file_url<'py>(py: Python<'py>, name: Bound<'py, PyAny>) -> R<'py> {
    let data = db(py)?.getattr("get_value")?.call(
        ("File", name, PyList::new(py, ["file_name", "file_url"])?),
        Some(&kw(py, &[("as_dict", yes(py))])?),
    )?;
    let url = data.getattr("file_url")?;
    if url.is_truthy()? {
        return Ok(url);
    }
    data.getattr("file_name")
}

/// `get_max_file_size` (frappe:frappe/core/api/file.py:85-90): System Settings in megabytes, the site
/// config in bytes, else 25 MB.
#[pyfunction]
fn file_get_max_file_size<'py>(py: Python<'py>) -> R<'py> {
    let f = frappe(py)?;
    let setting = f
        .getattr("get_system_settings")?
        .call1(("max_file_size",))?;
    let bytes = cint_impl(py, &setting, o(py, 0)?)?.mul(1024 * 1024)?;
    if bytes.is_truthy()? {
        return Ok(bytes);
    }
    let conf = f.getattr("conf")?.call_method1("get", ("max_file_size",))?;
    let bytes = cint_impl(py, &conf, o(py, 0)?)?;
    if bytes.is_truthy()? {
        return Ok(bytes);
    }
    o(py, 25 * 1024 * 1024)
}

/// `check_max_file_size` (:217-227).
#[pyfunction]
fn file_check_max_file_size<'py>(py: Python<'py>, content: Bound<'py, PyAny>) -> R<'py> {
    let max = fm(py, "get_max_file_size")?.call0()?;
    let size = builtin(py, "len")?.call1((content,))?;
    if size.gt(&max)? {
        let msg = tr(py, "File size exceeded the maximum allowed size of {0} MB")?
            .call_method1("format", (max.div(1048576)?,))?;
        let class = fm(py, "MaxFileSizeReachedError")?;
        frappe(py)?
            .getattr("msgprint")?
            .call((msg,), Some(&kw(py, &[("raise_exception", class)])?))?;
    }
    Ok(size)
}

/// `get_content_hash` (:392-395).
#[pyfunction]
fn file_get_content_hash<'py>(py: Python<'py>, content: Bound<'py, PyAny>) -> R<'py> {
    let no = PyBool::new(py, false).to_owned().into_any();
    mattr(py, "hashlib", "md5")?
        .call(
            (as_bytes(content)?,),
            Some(&kw(py, &[("usedforsecurity", no)])?),
        )?
        .call_method0("hexdigest")
}

/// `get_file_name` (:398-410): the name, with the suffix if it is taken.
#[pyfunction]
fn file_get_file_name<'py>(
    py: Python<'py>,
    fname: Bound<'py, PyAny>,
    suffix: Bound<'py, PyAny>,
) -> R<'py> {
    let fname = cstr_obj(py, &fname)?;
    let filters = kw(py, &[("file_name", fname.clone())])?;
    let rows = frappe(py)?.getattr("get_all")?.call(
        ("File", filters),
        Some(&kw(py, &[("pluck", s(py, "name"))])?),
    )?;
    let mut taken = rows.len()? > 0;
    if !taken {
        let path = fm(py, "get_files_path")?.call1((&fname,))?;
        let path = fm(py, "encode")?.call1((path,))?;
        taken = os_path(py)?.call_method1("exists", (path,))?.is_truthy()?;
    }
    if !taken {
        return Ok(fname);
    }
    let name = pystr(&fname)?;
    let suffix = pystr(&suffix)?;
    Ok(s(
        py,
        &match name.rsplit_once('.') {
            None => format!("{name}{suffix}"),
            Some((stem, extension)) => format!("{stem}{suffix}.{extension}"),
        },
    ))
}

/// `get_file_data_from_hash` (:191-197): the first row with the same content, as the keys of the
/// `write_file_keys` hook.
#[pyfunction]
fn file_get_file_data_from_hash<'py>(
    py: Python<'py>,
    content_hash: Bound<'py, PyAny>,
    is_private: Bound<'py, PyAny>,
) -> R<'py> {
    let f = frappe(py)?;
    let filters = kw(
        py,
        &[("content_hash", content_hash), ("is_private", is_private)],
    )?;
    let names = f.getattr("get_all")?.call(
        ("File", filters),
        Some(&kw(py, &[("pluck", s(py, "name"))])?),
    )?;
    if let Some(name) = names.try_iter()?.next() {
        let doc = f.getattr("get_doc")?.call1(("File", name?))?;
        let keys = f.getattr("get_hooks")?.call1(("write_file_keys",))?;
        let out = PyDict::new(py);
        for key in keys.try_iter()? {
            let key = key?;
            let value = doc.call_method1("get", (&key,))?;
            out.set_item(key, value)?;
        }
        return Ok(out.into_any());
    }
    Ok(PyBool::new(py, false).to_owned().into_any())
}

// ---- file_manager: the disk --------------------------------------------------------------------

/// `write_file` (:230-247): the file, under its own name, directly in the site's folder.
#[pyfunction]
fn file_write_file<'py>(
    py: Python<'py>,
    content: Bound<'py, PyAny>,
    fname: Bound<'py, PyAny>,
    is_private: Bound<'py, PyAny>,
) -> R<'py> {
    let get_files_path = fm(py, "get_files_path")?;
    let private = kw(py, &[("is_private", is_private)])?;
    let folder = get_files_path.call((), Some(&private))?;
    frappe(py)?.getattr("create_folder")?.call1((&folder,))?;
    let os_path = os_path(py)?;
    let target = os_path.call_method1("join", (&folder, &fname))?;
    let parent = os_path.call_method1("dirname", (target,))?;
    let parent = os_path.call_method1("realpath", (parent,))?;
    if parent.ne(os_path.call_method1("realpath", (&folder,))?)? {
        let title = tr(py, "Invalid Upload")?;
        return Err(throw(py, &tr(py, "Invalid file name")?, None, Some(title)));
    }
    let content = as_bytes(content)?;
    let target = os_path.call_method1(
        "join",
        (
            folder.call_method1("encode", ("utf-8",))?,
            fname.call_method1("encode", ("utf-8",))?,
        ),
    )?;
    let file = builtin(py, "open")?.call1((target, "wb+"))?;
    let written = file.call_method1("write", (content,));
    file.call_method0("close")?;
    written?;
    get_files_path.call((fname,), Some(&private))
}

/// `save_file_on_filesystem` (:200-208).
#[pyfunction]
fn file_save_file_on_filesystem<'py>(
    py: Python<'py>,
    fname: Bound<'py, PyAny>,
    content: Bound<'py, PyAny>,
    is_private: Bound<'py, PyAny>,
) -> R<'py> {
    let path = fm(py, "write_file")?.call1((content, &fname, &is_private))?;
    let folder = if is_private.is_truthy()? {
        "/private/files/"
    } else {
        "/files/"
    };
    let name = os_path(py)?.call_method1("basename", (path,))?;
    let out = PyDict::new(py);
    out.set_item("file_name", name)?;
    out.set_item("file_url", format!("{folder}{}", pystr(&fname)?))?;
    Ok(out.into_any())
}

/// `save_file` (:147-188) as far as the checks go. The rest needs the File controller, so nothing is
/// written here.
#[pyfunction]
fn file_save_file<'py>(
    py: Python<'py>,
    fname: Bound<'py, PyAny>,
    mut content: Bound<'py, PyAny>,
    decode: Bound<'py, PyAny>,
    is_private: Bound<'py, PyAny>,
) -> R<'py> {
    if decode.is_truthy()? {
        content = decode_content(content, fm(py, "safe_b64decode")?)?;
    }
    fm(py, "check_max_file_size")?.call1((&content,))?;
    let content_hash = fm(py, "get_content_hash")?.call1((&content,))?;
    mattr(py, "mimetypes", "guess_type")?.call1((&fname,))?;
    let hash = pystr(&content_hash)?;
    let suffix = hash.get(hash.len().saturating_sub(6)..).unwrap_or("");
    fm(py, "get_file_name")?.call1((&fname, suffix))?;
    fm(py, "get_file_data_from_hash")?.call(
        (content_hash,),
        Some(&kw(py, &[("is_private", is_private)])?),
    )?;
    Err(not_built(
        "frappe.utils.file_manager.save_file: inserting a File needs its controller (before_insert, \
         autoname, validate, after_insert of frappe:frappe/core/doctype/file/file.py), so nothing was \
         written",
        "frappe:frappe/utils/file_manager.py:160-186",
    ))
}

fn remove_all_files(
    py: Python<'_>,
    dt: &Bound<'_, PyAny>,
    dn: &Bound<'_, PyAny>,
    from_delete: &Bound<'_, PyAny>,
    delete_permanently: &Bound<'_, PyAny>,
) -> PyResult<()> {
    let f = frappe(py)?;
    let attached = [
        ("attached_to_doctype", dt.clone()),
        ("attached_to_name", dn.clone()),
    ];
    let names = f.getattr("get_all")?.call(
        ("File", kw(py, &attached)?),
        Some(&kw(py, &[("pluck", s(py, "name"))])?),
    )?;
    for fid in names.try_iter()? {
        let fid = fid?;
        let kwargs = kw(py, &[("delete_permanently", delete_permanently.clone())])?;
        if from_delete.is_truthy()? {
            kwargs.set_item("ignore_permissions", true)?;
            f.getattr("delete_doc")?
                .call(("File", fid), Some(&kwargs))?;
        } else {
            kwargs.set_item("fid", fid)?;
            kwargs.set_item("from_delete", from_delete)?;
            for (name, value) in &attached {
                kwargs.set_item(name, value)?;
            }
            fm(py, "remove_file")?.call((), Some(&kwargs))?;
        }
    }
    Ok(())
}

/// `remove_all` (:250-268): error 1054, a column that is not there yet, is passed over.
#[pyfunction]
fn file_remove_all<'py>(
    py: Python<'py>,
    dt: Bound<'py, PyAny>,
    dn: Bound<'py, PyAny>,
    from_delete: Bound<'py, PyAny>,
    delete_permanently: Bound<'py, PyAny>,
) -> PyResult<()> {
    match remove_all_files(py, &dt, &dn, &from_delete, &delete_permanently) {
        Err(e) if e.value(py).getattr("args")?.get_item(0)?.ne(1054)? => Err(e),
        _ => Ok(()),
    }
}

/// `remove_file` (:271-296): a comment on the document, then the File. Without a document nothing
/// happens. Deleting stops at `File.on_trash`, which is not built.
#[pyfunction]
fn file_remove_file<'py>(
    py: Python<'py>,
    fid: Bound<'py, PyAny>,
    mut doctype: Bound<'py, PyAny>,
    mut name: Bound<'py, PyAny>,
    from_delete: Bound<'py, PyAny>,
    delete_permanently: Bound<'py, PyAny>,
) -> R<'py> {
    let f = frappe(py)?;
    let get_value = db(py)?.getattr("get_value")?;
    let mut file_name = none(py);
    if !(doctype.is_truthy()? && name.is_truthy()?) {
        let fields = PyList::new(py, ["attached_to_doctype", "attached_to_name", "file_name"])?;
        let attached = get_value.call1(("File", &fid, fields))?;
        if attached.is_truthy()? {
            (doctype, name, file_name) = attached.extract()?;
        }
    }
    if !(doctype.is_truthy()? && name.is_truthy()?) || from_delete.is_truthy()? {
        return Ok(none(py));
    }
    let doc = f.getattr("get_doc")?.call1((&doctype, &name))?;
    let mut ignore_permissions = f.getattr("flags")?.getattr("in_web_form")?;
    if !ignore_permissions.is_truthy()? {
        ignore_permissions = doc.call_method1("has_permission", ("write",))?;
    }
    if !file_name.is_truthy()? {
        file_name = get_value.call1(("File", &fid, "file_name"))?;
    }
    let comment = doc.call_method1("add_comment", ("Attachment Removed", file_name))?;
    f.getattr("delete_doc")?.call(
        ("File", fid),
        Some(&kw(
            py,
            &[
                ("ignore_permissions", ignore_permissions),
                ("delete_permanently", delete_permanently),
            ],
        )?),
    )?;
    Ok(comment)
}

/// `delete_file_data_content` (:299-301).
#[pyfunction]
fn file_delete_file_data_content<'py>(
    py: Python<'py>,
    doc: Bound<'py, PyAny>,
    only_thumbnail: Bound<'py, PyAny>,
) -> PyResult<()> {
    let fallback = kw(py, &[("fallback", fm(py, "delete_file_from_filesystem")?)])?;
    let method = fm(py, "get_hook_method")?.call(("delete_file_data_content",), Some(&fallback))?;
    let only_thumbnail = kw(py, &[("only_thumbnail", only_thumbnail)])?;
    method.call((doc,), Some(&only_thumbnail))?;
    Ok(())
}

/// `delete_file_from_filesystem` (:304-310).
#[pyfunction]
fn file_delete_file_from_filesystem<'py>(
    py: Python<'py>,
    doc: Bound<'py, PyAny>,
    only_thumbnail: Bound<'py, PyAny>,
) -> PyResult<()> {
    let delete_file = fm(py, "delete_file")?;
    if !only_thumbnail.is_truthy()? {
        delete_file.call1((doc.getattr("file_url")?,))?;
    }
    delete_file.call1((doc.getattr("thumbnail_url")?,))?;
    Ok(())
}

/// `delete_file` (:313-330).
#[pyfunction]
fn file_delete_file<'py>(py: Python<'py>, path: Bound<'py, PyAny>) -> PyResult<()> {
    if !path.is_truthy()? {
        return Ok(());
    }
    if path.call_method1("split", ("/",))?.contains("..")? {
        let msg = tr(
            py,
            "It is risky to delete this file: {0}. Please contact your System Manager.",
        )?
        .call_method1("format", (&path,))?;
        frappe(py)?.getattr("msgprint")?.call1((msg,))?;
    }
    let os_path = os_path(py)?;
    let parts = os_path.call_method1("split", (path.call_method1("strip", ("/",))?,))?;
    let folder = if parts.get_item(0)?.eq("files")? {
        "public"
    } else {
        "private"
    };
    let path = mattr(py, "frappe.utils", "get_site_path")?.call1((
        folder,
        "files",
        parts.get_item(-1)?,
    ))?;
    let path = fm(py, "encode")?.call1((path,))?;
    if os_path.call_method1("exists", (&path,))?.is_truthy()? {
        mattr(py, "os", "remove")?.call1((path,))?;
    }
    Ok(())
}

/// Every byte of a file, opened by Python, so a missing file raises Python's own error.
fn read<'py>(py: Python<'py>, path: Bound<'py, PyAny>) -> R<'py> {
    let mode = kw(py, &[("mode", s(py, "rb"))])?;
    let file = builtin(py, "open")?.call((path,), Some(&mode))?;
    let content = file.call_method0("read");
    file.call_method0("close")?;
    content
}

/// `get_file` (:333-347): `[name, content]`, text when it is UTF-8.
#[pyfunction]
fn file_get_file<'py>(py: Python<'py>, fname: Bound<'py, PyAny>) -> PyResult<Bound<'py, PyList>> {
    let path = fm(py, "get_file_path")?.call1((fname,))?;
    let content = read(py, fm(py, "encode")?.call1((&path,))?)?;
    let content = match content.call_method0("decode") {
        Err(e) if e.is_instance_of::<PyUnicodeDecodeError>(py) => content,
        other => other?,
    };
    let name = path.call_method1("rsplit", ("/", 1))?.get_item(-1)?;
    PyList::new(py, [name, content])
}

/// `get_file_path` (:350-389): the URL of the row with this name or file name, else the name itself,
/// as a path that stays inside the site's folder.
#[pyfunction]
fn file_get_file_path<'py>(py: Python<'py>, file_name: Bound<'py, PyAny>) -> R<'py> {
    if file_name.contains("../")? {
        return Ok(none(py));
    }
    let file = qdts(py, "File")?;
    let by_name = eq(&file.getattr("name")?, &file_name)?;
    let by_file_name = eq(&file.getattr("file_name")?, &file_name)?;
    let rows = mattr(py, "frappe", "qb")?
        .call_method1("from_", (&file,))?
        .call_method1("where", (by_name.call_method1("__or__", (by_file_name,))?,))?
        .call_method1("select", (file.getattr("file_url")?,))?
        .run_query()?;
    let mut path = file_name;
    if rows.is_truthy()? {
        path = rows.get_item(0)?.get_item(0)?;
    }
    if !path.contains("/")? {
        path = s(py, "/files/").add(path)?;
    }
    let text = pystr(&path)?;
    let get_files_path = fm(py, "get_files_path")?;
    let under = |rest: &str| PyTuple::new(py, rest.split('/').collect::<Vec<_>>());
    let private = |v: i64| kw(py, &[("is_private", o(py, v)?)]);
    let (is_private, path) = if let Some(rest) = text.strip_prefix("/private/files/") {
        (1, get_files_path.call(under(rest)?, Some(&private(1)?))?)
    } else if let Some(rest) = text.strip_prefix("/files/") {
        (0, get_files_path.call1(under(rest)?)?)
    } else {
        return Err(refuse(
            py,
            "There is some problem with the file url: {0}",
            &path,
        ));
    };
    let base = get_files_path.call((), Some(&private(is_private)?))?;
    if is_outside(py, base, &path)? {
        return Err(refuse(py, "Cannot access file path {0}", &path));
    }
    Ok(path)
}

// ---- the File controller, as far as reading a File goes ----------------------------------------

const FILE: &str = "frappe.core.doctype.file.file";

/// `decode_file_content` (frappe:frappe/core/doctype/file/utils.py:477-482).
#[pyfunction]
fn file_decode_file_content<'py>(py: Python<'py>, content: Bound<'py, PyAny>) -> R<'py> {
    let decoder = mattr(py, "frappe.core.doctype.file.utils", "safe_b64decode")?;
    decode_content(content, decoder)
}

/// `find_file_by_url` (frappe:frappe/core/doctype/file/utils.py:485-498): one of the rows with this
/// URL that the user may read; the content may be attached to several documents.
#[pyfunction]
fn file_find_file_by_url<'py>(
    py: Python<'py>,
    path: Bound<'py, PyAny>,
    name: Bound<'py, PyAny>,
) -> R<'py> {
    let f = frappe(py)?;
    let filters = PyDict::new(py);
    filters.set_item("file_url", path.str()?)?;
    if name.is_truthy()? {
        filters.set_item("name", name.str()?)?;
    }
    let query = kw(
        py,
        &[("filters", filters.into_any()), ("fields", s(py, "*"))],
    )?;
    let rows = f.getattr("get_all")?.call(("File",), Some(&query))?;
    for row in rows.try_iter()? {
        let values = kw(py, &[("doctype", s(py, "File"))])?;
        values.call_method1("update", (row?,))?;
        let file = f.getattr("get_doc")?.call((), Some(&values))?;
        if file.call_method0("is_downloadable")?.is_truthy()? {
            return Ok(file);
        }
    }
    Ok(none(py))
}

/// `File.validate_file_path` (file.py:369-382).
#[pyfunction]
fn file_validate_file_path(doc: Bound<'_, PyAny>) -> PyResult<()> {
    let py = doc.py();
    if doc.getattr("is_remote_file")?.is_truthy()? {
        return Ok(());
    }
    let url = doc.getattr("file_url")?;
    let mut wrong = url.is_truthy()? && url.call_method1("split", ("/",))?.contains("..")?;
    if !wrong {
        let private = kw(py, &[("is_private", doc.getattr("is_private")?)])?;
        let base = mattr(py, FILE, "get_files_path")?.call((), Some(&private))?;
        wrong = is_outside(py, base, &doc.call_method0("get_full_path")?)?;
    }
    if wrong {
        let msg = tr(py, "The File URL you've entered is incorrect")?;
        let title = tr(py, "Invalid File URL")?;
        return Err(throw(py, &msg, None, Some(title)));
    }
    Ok(())
}

/// `File.validate_file_url` (file.py:384-393).
#[pyfunction]
fn file_validate_file_url(doc: Bound<'_, PyAny>) -> PyResult<()> {
    let py = doc.py();
    let url = doc.getattr("file_url")?;
    if doc.getattr("is_remote_file")?.is_truthy()? || !url.is_truthy()? {
        return Ok(());
    }
    let url = pystr(&url)?;
    if url.starts_with("/files/") || url.starts_with("/private/files/") {
        return Ok(());
    }
    let msg = tr(py, "URL must start with http:// or https://")?;
    Err(throw(py, &msg, None, Some(tr(py, "Invalid URL")?)))
}

/// `File.get_content` (file.py:804-840): the content just given to the document, else the file's,
/// as text in the first encoding that reads it unless it is a known binary format.
#[pyfunction]
fn file_get_content<'py>(doc: Bound<'py, PyAny>, encodings: Bound<'py, PyAny>) -> R<'py> {
    let py = doc.py();
    if doc.getattr("is_folder")?.is_truthy()? {
        let msg = tr(py, "Cannot get file contents of a Folder")?;
        return Err(throw(py, &msg, None, None));
    }
    doc.call_method0("validate_file_path")?;
    if doc.call_method1("get", ("content",))?.is_truthy()? {
        let mut content = doc.getattr("content")?;
        doc.setattr("_content", &content)?;
        if doc.getattr("decode")?.is_truthy()? {
            content = mattr(py, FILE, "decode_file_content")?.call1((content,))?;
            doc.setattr("_content", &content)?;
            doc.setattr("decode", false)?;
        }
        return Ok(content);
    }
    if doc.getattr("file_url")?.is_truthy()? {
        doc.call_method0("validate_file_url")?;
    }
    let path = doc.call_method0("get_full_path")?;
    let encodings = if encodings.is_none() {
        mattr(py, FILE, "FILE_ENCODING_OPTIONS")?
    } else {
        encodings
    };
    let mut content = read(py, path)?;
    let kind = mattr(py, "filetype", "guess")?.call1((&content,))?;
    let ole = mattr(py, FILE, "OLE_FILE_SIGNATURE")?;
    if !kind.is_truthy()? && !content.call_method1("startswith", (ole,))?.is_truthy()? {
        for encoding in encodings.try_iter()? {
            match content.call_method1("decode", (encoding?,)) {
                Ok(text) => {
                    content = text;
                    break;
                }
                Err(e) if e.is_instance_of::<PyUnicodeDecodeError>(py) => continue,
                Err(e) => return Err(e),
            }
        }
    }
    doc.setattr("_content", &content)?;
    Ok(content)
}

/// `has_permission` of a File (file.py:1129-1166): public, the user's own, shared, or that of the
/// document it is attached to.
#[pyfunction]
fn file_has_permission<'py>(
    py: Python<'py>,
    doc: Bound<'py, PyAny>,
    ptype: Bound<'py, PyAny>,
    user: Bound<'py, PyAny>,
    debug: Bound<'py, PyAny>,
) -> R<'py> {
    let f = frappe(py)?;
    let answer = |v: bool| Ok(PyBool::new(py, v).to_owned().into_any());
    let user = if user.is_truthy()? {
        user
    } else {
        session_user(py)?
    };
    let is = |names: &[&str]| -> PyResult<bool> {
        for name in names {
            if ptype.eq(name)? {
                return Ok(true);
            }
        }
        Ok(false)
    };
    if user.eq("Administrator")? {
        return answer(true);
    }
    if !doc.getattr("is_private")?.is_truthy()? && is(&["read", "select"])? {
        return answer(true);
    }
    let guest = user.eq("Guest")?;
    if !guest && doc.getattr("owner")?.eq(&user)? {
        return answer(true);
    }
    if !guest && is(&["read", "write", "share", "submit"])? {
        let filter = PyList::new(py, [s(py, "share_name"), s(py, "="), doc.getattr("name")?])?;
        let query = kw(
            py,
            &[
                ("filters", PyList::new(py, [filter])?.into_any()),
                ("rights", PyList::new(py, [&ptype])?.into_any()),
                ("user", user.clone()),
            ],
        )?;
        let get_shared = py.module("frappe.share")?.getattr("get_shared")?;
        if get_shared.call(("File",), Some(&query))?.is_truthy()? {
            return answer(true);
        }
    }
    let doctype = doc.getattr("attached_to_doctype")?;
    let name = doc.getattr("attached_to_name")?;
    if !(doctype.is_truthy()? && name.is_truthy()?) {
        return answer(false);
    }
    let ref_doc = match f.getattr("get_lazy_doc")?.call1((doctype, name)) {
        Ok(d) => d,
        Err(e) if e.is_instance_of::<PyImportError>(py) => return answer(false),
        Err(e) if e.is_instance(py, &f.getattr("DoesNotExistError")?) => {
            f.getattr("clear_last_message")?.call0()?;
            return answer(false);
        }
        Err(e) => return Err(e),
    };
    let right = if is(&["write", "create", "delete"])? {
        "write"
    } else {
        "read"
    };
    let kwargs = kw(py, &[("debug", debug), ("user", user)])?;
    ref_doc
        .getattr("has_permission")?
        .call((right,), Some(&kwargs))
}

pub(crate) fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(utils_get_hook_method, m)?)?;
    m.add_function(wrap_pyfunction!(utils_call_hook_method, m)?)?;
    m.add_function(wrap_pyfunction!(utils_touch_file, m)?)?;
    m.add_function(wrap_pyfunction!(utils_create_folder, m)?)?;
    m.add_function(wrap_pyfunction!(file_safe_b64decode, m)?)?;
    m.add_function(wrap_pyfunction!(file_get_file_url, m)?)?;
    m.add_function(wrap_pyfunction!(file_get_max_file_size, m)?)?;
    m.add_function(wrap_pyfunction!(file_check_max_file_size, m)?)?;
    m.add_function(wrap_pyfunction!(file_get_content_hash, m)?)?;
    m.add_function(wrap_pyfunction!(file_get_file_name, m)?)?;
    m.add_function(wrap_pyfunction!(file_get_file_data_from_hash, m)?)?;
    m.add_function(wrap_pyfunction!(file_write_file, m)?)?;
    m.add_function(wrap_pyfunction!(file_save_file_on_filesystem, m)?)?;
    m.add_function(wrap_pyfunction!(file_save_file, m)?)?;
    m.add_function(wrap_pyfunction!(file_remove_all, m)?)?;
    m.add_function(wrap_pyfunction!(file_remove_file, m)?)?;
    m.add_function(wrap_pyfunction!(file_delete_file_data_content, m)?)?;
    m.add_function(wrap_pyfunction!(file_delete_file_from_filesystem, m)?)?;
    m.add_function(wrap_pyfunction!(file_delete_file, m)?)?;
    m.add_function(wrap_pyfunction!(file_get_file, m)?)?;
    m.add_function(wrap_pyfunction!(file_get_file_path, m)?)?;
    m.add_function(wrap_pyfunction!(file_decode_file_content, m)?)?;
    m.add_function(wrap_pyfunction!(file_find_file_by_url, m)?)?;
    m.add_function(wrap_pyfunction!(file_validate_file_path, m)?)?;
    m.add_function(wrap_pyfunction!(file_validate_file_url, m)?)?;
    m.add_function(wrap_pyfunction!(file_get_content, m)?)?;
    m.add_function(wrap_pyfunction!(file_has_permission, m)?)?;
    Ok(())
}
