//! The File controller as far as a File is inserted, saved without a move and deleted (BOT-03 batch 5d,
//! decision 0009, E; frappe:frappe/core/doctype/file/file.py, frappe:frappe/core/doctype/file/utils.py),
//! and the second half of `frappe.utils.file_manager.save_file`. Reading a File is `files.rs`.
//!
//! Every step calls the document's other methods, and its module's functions, by their names, as stock
//! does, so a subclass of File or a replaced function is what runs. A file written by an insert whose
//! transaction rolls back is removed by `on_rollback`, which `write_file` and `before_insert` put on the
//! database's `after_rollback`.
//!
//! Not built, and refused before anything is written: a File whose `is_private` changed after its insert,
//! thumbnails, unzipping, optimising, zipping and renaming.

use crate::desk_assign::{b, bold, db, is_exc, mattr, none, o, throw, tr};
use crate::report::{cint, get, refuse};
use crate::utils::{builtin, cstr_obj, frappe, kw, local, local_opt, not_built, pystr, s, R};
use pyo3::exceptions::{PyImportError, PyOSError};
use pyo3::prelude::*;
use pyo3::types::{PyBytes, PyDict, PyInt, PyList, PyString};

const FILE: &str = "frappe.core.doctype.file.file";
const UTILS: &str = "frappe.core.doctype.file.utils";
const MANAGER: &str = "frappe.utils.file_manager";
const IMAGE: &str = "frappe.utils.image";
/// The flags of a File that say what a rollback has to undo (file.py:329).
const ROLLBACK_FLAGS: [&str; 3] = ["new_file", "original_content", "original_path"];

/// A name of the controller's module, looked up when it is used.
fn here<'py>(py: Python<'py>, name: &str) -> R<'py> {
    mattr(py, FILE, name)
}

fn on(doc: &Bound<'_, PyAny>, field: &str) -> PyResult<bool> {
    doc.getattr(field)?.is_truthy()
}

/// `doc.flags.<name>`, None when it is not set.
fn flag<'py>(doc: &Bound<'py, PyAny>, name: &str) -> R<'py> {
    get(&doc.getattr("flags")?, name)
}

fn set_flag<'py>(
    doc: &Bound<'py, PyAny>,
    name: &str,
    value: impl IntoPyObject<'py>,
) -> PyResult<()> {
    doc.getattr("flags")?.set_item(name, value)
}

fn pop_flags(doc: &Bound<'_, PyAny>, names: &[&str]) -> PyResult<()> {
    for name in names {
        doc.getattr("flags")?
            .call_method1("pop", (*name, none(doc.py())))?;
    }
    Ok(())
}

/// `frappe.throw(msg, exc=class, title=_(title))`, where the class is not one of `frappe`'s names.
fn throw_class<'py>(
    py: Python<'py>,
    msg: Bound<'py, PyAny>,
    class: Bound<'py, PyAny>,
    title: Option<&str>,
) -> PyErr {
    let call = || -> PyResult<()> {
        let kwargs = kw(py, &[("exc", class)])?;
        if let Some(title) = title {
            kwargs.set_item("title", tr(py, title)?)?;
        }
        frappe(py)?.getattr("throw")?.call((msg,), Some(&kwargs))?;
        Ok(())
    };
    match call() {
        Ok(()) => pyo3::exceptions::PyRuntimeError::new_err("frappe.throw returned"),
        Err(e) => e,
    }
}

fn wrong_url(py: Python<'_>) -> PyErr {
    let msg = tr(py, "The File URL you've entered is incorrect");
    match msg.and_then(|m| Ok((m, tr(py, "Invalid File URL")?))) {
        Ok((msg, title)) => throw(py, &msg, None, Some(title)),
        Err(e) => e,
    }
}

fn folder_with_url(py: Python<'_>) -> PyErr {
    match tr(py, "A folder cannot have a File URL") {
        Ok(msg) => throw(py, &msg, None, None),
        Err(e) => e,
    }
}

/// `frappe.safe_encode`: the text as UTF-8, anything without `encode` as it is.
pub(crate) fn safe_encode<'py>(value: &Bound<'py, PyAny>) -> R<'py> {
    if value.is_instance_of::<PyString>() {
        value.call_method1("encode", ("utf-8",))
    } else {
        Ok(value.clone())
    }
}

/// `call(...)` with an open file, which is closed on every way out.
fn with_file<'py>(
    py: Python<'py>,
    path: &Bound<'py, PyAny>,
    mode: &str,
    call: impl FnOnce(&Bound<'py, PyAny>) -> PyResult<()>,
) -> PyResult<()> {
    let file = builtin(py, "open")?.call1((path, mode))?;
    let done = call(&file);
    let closed = file.call_method0("close");
    done?;
    closed?;
    Ok(())
}

fn sync(file: &Bound<'_, PyAny>) -> PyResult<()> {
    mattr(file.py(), "os", "fsync")?.call1((file.call_method0("fileno")?,))?;
    Ok(())
}

// ---- the lifecycle's steps ---------------------------------------------------------------------

/// `autoname` (file.py:94-103).
#[pyfunction]
fn file_doc_autoname(doc: Bound<'_, PyAny>) -> PyResult<()> {
    let py = doc.py();
    let name = if !on(&doc, "is_folder")? {
        let length = kw(py, &[("length", o(py, 10)?)])?;
        frappe(py)?
            .getattr("generate_hash")?
            .call((), Some(&length))?
    } else if on(&doc, "folder")? {
        doc.call_method0("get_name_based_on_parent_folder")?
    } else {
        doc.getattr("file_name")?
    };
    doc.setattr("name", name)
}

/// `get_name_based_on_parent_folder` (file.py:362-364).
#[pyfunction]
fn file_doc_get_name_based_on_parent_folder<'py>(doc: Bound<'py, PyAny>) -> R<'py> {
    let py = doc.py();
    let folder = doc.getattr("folder")?;
    if !folder.is_truthy()? {
        return Ok(none(py));
    }
    mattr(py, "os", "path")?.call_method1("join", (folder, doc.getattr("file_name")?))
}

/// `self.file_url = unquote(self.file_url) if self.file_url else ""`, then `normalize_file_url`.
fn plain_url(doc: &Bound<'_, PyAny>) -> PyResult<()> {
    let py = doc.py();
    let url = doc.getattr("file_url")?;
    let url = if url.is_truthy()? {
        mattr(py, "urllib.parse", "unquote")?.call1((url,))?
    } else {
        s(py, "")
    };
    doc.setattr("file_url", url)?;
    doc.call_method0("normalize_file_url")?;
    Ok(())
}

fn undo_on_rollback(doc: &Bound<'_, PyAny>) -> PyResult<()> {
    db(doc.py())?
        .getattr("after_rollback")?
        .call_method1("add", (doc.getattr("on_rollback")?,))?;
    Ok(())
}

/// `before_insert` (file.py:105-146): the row's fields and checks, then the content on the disk.
#[pyfunction]
fn file_doc_before_insert(doc: Bound<'_, PyAny>) -> PyResult<()> {
    let py = doc.py();
    if on(&doc, "attached_to_doctype")? && !on(&doc, "attached_to_name")? {
        doc.setattr("attached_to_doctype", none(py))?;
        doc.setattr("attached_to_field", none(py))?;
    }
    plain_url(&doc)?;
    for step in [
        "set_folder_name",
        "set_is_private",
        "set_file_name",
        "validate_attachment_limit",
        "set_file_type",
        "validate_file_extension",
        "validate_private_file_access",
    ] {
        doc.call_method0(step)?;
    }
    if on(&doc, "is_folder")? {
        if on(&doc, "file_url")? {
            return Err(folder_with_url(py));
        }
        return Ok(());
    }
    if flag(&doc, "copy_from_existing_file")?.is_truthy()? {
        if !on(&doc, "file_url")? {
            let msg = tr(
                py,
                "File URL is required when copying an existing attachment.",
            )?;
            return Err(throw(py, &msg, Some("MandatoryError"), None));
        }
        return Ok(());
    }
    if on(&doc, "is_remote_file")? {
        doc.setattr("content_hash", none(py))?;
        doc.call_method0("validate_remote_file")?;
    } else {
        let content = doc.call_method0("get_content")?;
        doc.call_method("save_file", (), Some(&kw(py, &[("content", content)])?))?;
        set_flag(&doc, "new_file", true)?;
        undo_on_rollback(&doc)?;
    }
    if !on(&doc, "is_remote_file")? {
        doc.call_method0("validate_duplicate_entry")?;
    }
    Ok(())
}

/// `after_insert` (file.py:148-150).
#[pyfunction]
fn file_doc_after_insert(doc: Bound<'_, PyAny>) -> PyResult<()> {
    if !on(&doc, "is_folder")? {
        doc.call_method0("create_attachment_record")?;
    }
    Ok(())
}

/// `not self.is_new() and self.has_value_changed(field)`.
fn changed_since_insert(doc: &Bound<'_, PyAny>, field: &str) -> PyResult<bool> {
    Ok(!doc.call_method0("is_new")?.is_truthy()?
        && doc
            .call_method1("has_value_changed", (field,))?
            .is_truthy()?)
}

/// `validate` (file.py:179-205).
#[pyfunction]
fn file_doc_validate(doc: Bound<'_, PyAny>) -> PyResult<()> {
    let py = doc.py();
    if on(&doc, "is_folder")? {
        if on(&doc, "file_url")? {
            return Err(folder_with_url(py));
        }
        return Ok(());
    }
    if on(&doc, "is_remote_file")? {
        doc.setattr("content_hash", none(py))?;
    }
    doc.call_method0("validate_attachment_references")?;
    doc.call_method0("enforce_public_file_restrictions")?;
    if changed_since_insert(&doc, "file_url")? {
        plain_url(&doc)?;
        doc.call_method0("validate_private_file_access")?;
    }
    if changed_since_insert(&doc, "is_private")? {
        doc.call_method0("handle_is_private_changed")?;
    }
    for step in [
        "validate_file_path",
        "validate_file_url",
        "validate_file_on_disk",
    ] {
        doc.call_method0(step)?;
    }
    let mut size = local(py)?.getattr("form_dict")?.getattr("file_size")?;
    if !size.is_truthy()? {
        size = doc.getattr("file_size")?;
    }
    doc.setattr("file_size", size)
}

/// `self.flags.ignore_permissions or frappe.flags.in_install`.
fn is_trusted(doc: &Bound<'_, PyAny>) -> PyResult<bool> {
    Ok(flag(doc, "ignore_permissions")?.is_truthy()?
        || get(&frappe(doc.py())?.getattr("flags")?, "in_install")?.is_truthy()?)
}

/// `validate_attachment_change` (file.py:207-221): a move or another URL needs the stored row's write
/// permission.
#[pyfunction]
fn file_doc_validate_attachment_change(doc: Bound<'_, PyAny>) -> PyResult<()> {
    let py = doc.py();
    let before = doc.call_method0("get_doc_before_save")?;
    if !before.is_truthy()? || is_trusted(&doc)? {
        return Ok(());
    }
    let mut moved = false;
    for field in ["attached_to_doctype", "attached_to_name"] {
        if !moved {
            let now = cstr_obj(py, &get(&doc, field)?)?;
            moved = now.ne(cstr_obj(py, &get(&before, field)?)?)?;
        }
    }
    if moved {
        before.call_method1("check_permission", ("write",))?;
    }
    if moved
        || doc
            .call_method1("has_value_changed", ("file_url",))?
            .is_truthy()?
    {
        before.call_method0("validate_protected_file")?;
    }
    Ok(())
}

/// `check_write_permission` (frappe:frappe/handler.py) of a document that is named.
fn check_write_permission<'py>(
    py: Python<'py>,
    doctype: &Bound<'py, PyAny>,
    name: &Bound<'py, PyAny>,
) -> PyResult<()> {
    let f = frappe(py)?;
    let write = kw(py, &[("check_permission", s(py, "write"))])?;
    match f
        .getattr("get_lazy_doc")?
        .call((doctype, name), Some(&write))
    {
        Ok(_) => Ok(()),
        // Not inserted yet: the name is the form's own "new-..." one.
        Err(e) if is_exc(py, &e, "DoesNotExistError")? => {
            f.getattr("new_doc")?
                .call1((doctype,))?
                .call_method1("check_permission", ("write",))?;
            Ok(())
        }
        Err(e) => Err(e),
    }
}

/// `validate_attachment_references` (file.py:223-241).
#[pyfunction]
fn file_doc_validate_attachment_references(doc: Bound<'_, PyAny>) -> PyResult<()> {
    let py = doc.py();
    let doctype = doc.getattr("attached_to_doctype")?;
    if !doctype.is_truthy()? {
        return Ok(());
    }
    let name = doc.getattr("attached_to_name")?;
    if !name.is_truthy()? || !(name.is_instance_of::<PyString>() || name.is_instance_of::<PyInt>())
    {
        let msg = tr(py, "Attached To Name must be a string or an integer")?;
        return Err(throw(py, &msg, Some("ValidationError"), None));
    }
    let field = doc.getattr("attached_to_field")?;
    if field.is_truthy()?
        && here(py, "SPECIAL_CHAR_PATTERN")?
            .call_method1("search", (field,))?
            .is_truthy()?
    {
        let msg = tr(
            py,
            "The fieldname you've specified in Attached To Field is invalid",
        )?;
        return Err(throw(py, &msg, None, None));
    }
    if is_trusted(&doc)? {
        return Ok(());
    }
    check_write_permission(py, &doctype, &name)
}

/// `enforce_public_file_restrictions` (file.py:243-250). `only_for` raises for itself, as in stock.
#[pyfunction]
fn file_doc_enforce_public_file_restrictions(doc: Bound<'_, PyAny>) -> PyResult<()> {
    let f = frappe(doc.py())?;
    if !on(&doc, "is_private")?
        && f.getattr("get_system_settings")?
            .call1(("only_allow_system_managers_to_upload_public_files",))?
            .is_truthy()?
    {
        f.getattr("only_for")?.call1(("System Manager",))?;
    }
    Ok(())
}

/// `get_site_url_prefix` (file.py:280-283).
#[pyfunction]
fn file_doc_get_site_url_prefix<'py>(doc: Bound<'py, PyAny>) -> R<'py> {
    let py = doc.py();
    let site_url = here(py, "get_url")?.call0()?;
    let prefix = format!("{}/", pystr(&site_url)?);
    let starts = doc
        .getattr("file_url")?
        .call_method1("startswith", (prefix,))?;
    Ok(if starts.is_truthy()? {
        site_url
    } else {
        s(py, "")
    })
}

/// The site's own URL in front of `file_url` ("" when it is not there), and the rest.
fn local_url(doc: &Bound<'_, PyAny>) -> PyResult<(String, String)> {
    let site_url = pystr(&doc.call_method0("get_site_url_prefix")?)?;
    let url = pystr(&doc.getattr("file_url")?)?;
    let rest = url
        .strip_prefix(site_url.as_str())
        .unwrap_or(&url)
        .to_string();
    Ok((site_url, rest))
}

/// `normalize_file_url` (file.py:252-278): one spelling for each file, so that the check of private files
/// compares what will be read.
#[pyfunction]
fn file_doc_normalize_file_url(doc: Bound<'_, PyAny>) -> PyResult<()> {
    let py = doc.py();
    if !on(&doc, "file_url")? {
        return Ok(());
    }
    let (site_url, url) = local_url(&doc)?;
    if site_url.is_empty() && on(&doc, "is_remote_file")? {
        return Ok(());
    }
    if url.split('/').any(|part| part == "..") {
        return Err(wrong_url(py));
    }
    for prefix in ["/private/files/", "/files/"] {
        let Some(rest) = url.strip_prefix(prefix) else {
            continue;
        };
        let path = format!("/{}", rest.trim_start_matches('/'));
        let name = pystr(&mattr(py, "posixpath", "normpath")?.call1((path,))?)?;
        let name = name.trim_start_matches('/');
        if name.is_empty() || name == "." {
            return Err(wrong_url(py));
        }
        return doc.setattr("file_url", format!("{site_url}{prefix}{name}"));
    }
    Ok(())
}

/// `validate_private_file_access` (file.py:285-313): the URL of a private file is taken only from a user
/// who may read one of the Files that have it.
#[pyfunction]
fn file_doc_validate_private_file_access(doc: Bound<'_, PyAny>) -> PyResult<()> {
    let py = doc.py();
    if !on(&doc, "file_url")? {
        return Ok(());
    }
    let f = frappe(py)?;
    let (_, url) = local_url(&doc)?;
    let filters = PyDict::new(py);
    filters.set_item("file_url", url)?;
    filters.set_item("is_private", 1)?;
    if !doc.call_method0("is_new")?.is_truthy()? {
        let other = PyList::new(py, [s(py, "!="), doc.getattr("name")?])?;
        filters.set_item("name", other)?;
    }
    let fields = PyList::new(py, ["name", "owner"])?;
    let wanted = kw(
        py,
        &[
            ("filters", filters.into_any()),
            ("fields", fields.into_any()),
        ],
    )?;
    let rows = f.getattr("get_all")?.call(("File",), Some(&wanted))?;
    if !rows.is_truthy()? {
        return Ok(());
    }
    let user = f.getattr("session")?.getattr("user")?;
    if user.eq("Administrator")? {
        return Ok(());
    }
    for row in rows.try_iter()? {
        let row = row?;
        if user.eq(row.getattr("owner")?)? {
            return Ok(());
        }
        let other = f
            .getattr("get_doc")?
            .call1(("File", row.getattr("name")?))?;
        let as_user = kw(py, &[("user", user.clone())])?;
        if here(py, "has_permission")?
            .call((other, "read"), Some(&as_user))?
            .is_truthy()?
        {
            return Ok(());
        }
    }
    let msg = tr(py, "You do not have permission to access this file")?;
    Err(throw(py, &msg, Some("PermissionError"), None))
}

/// `handle_is_private_changed` (file.py:395-470) as far as nothing has to move.
#[pyfunction]
fn file_doc_handle_is_private_changed(doc: Bound<'_, PyAny>) -> PyResult<()> {
    let py = doc.py();
    if on(&doc, "is_remote_file")? {
        return Ok(());
    }
    let url = pystr(&doc.getattr("file_url")?)?;
    let name = url.rsplit('/').next().unwrap_or("");
    let folder = if cint(py, &doc.getattr("is_private")?)?.is_truthy()? {
        "/private/files/"
    } else {
        "/files/"
    };
    if format!("{folder}{name}") == url {
        return Ok(());
    }
    Err(not_built(
        "making a private File public, or a public one private",
        "frappe:frappe/core/doctype/file/file.py:395-470",
    ))
}

/// `validate_attachment_limit` (file.py:483-509).
#[pyfunction]
fn file_doc_validate_attachment_limit(doc: Bound<'_, PyAny>) -> PyResult<()> {
    let py = doc.py();
    let doctype = doc.getattr("attached_to_doctype")?;
    let name = doc.getattr("attached_to_name")?;
    if !(doctype.is_truthy()? && name.is_truthy()?) {
        return Ok(());
    }
    let f = frappe(py)?;
    let meta = f.getattr("get_meta")?.call1((&doctype,))?;
    let limit = cint(py, &meta.getattr("max_attachments")?)?;
    if !limit.is_truthy()? {
        return Ok(());
    }
    let filters = kw(
        py,
        &[
            ("attached_to_doctype", doctype.clone()),
            ("attached_to_name", name.clone()),
        ],
    )?;
    let wanted = kw(
        py,
        &[("filters", filters.into_any()), ("limit", limit.add(1)?)],
    )?;
    let count = f
        .getattr("get_all")?
        .call(("File",), Some(&wanted))?
        .len()?;
    if limit.le(count)? {
        let msg = tr(
            py,
            "Maximum Attachment Limit of {0} has been reached for {1} {2}.",
        )?
        .call_method1("format", (bold(py, &limit)?, doctype, name))?;
        let class = here(py, "AttachmentLimitReached")?;
        return Err(throw_class(
            py,
            msg,
            class,
            Some("Attachment Limit Reached"),
        ));
    }
    Ok(())
}

/// `validate_remote_file` (file.py:511-515).
#[pyfunction]
fn file_doc_validate_remote_file(doc: Bound<'_, PyAny>) -> PyResult<()> {
    let py = doc.py();
    let site_url = pystr(&here(py, "get_url")?.call0()?)?;
    if !on(&doc, "file_url")? {
        return Ok(());
    }
    let url = pystr(&doc.getattr("file_url")?)?;
    if url.contains("/files/") {
        if let Some(rest) = url.strip_prefix(site_url.as_str()) {
            doc.setattr("file_url", rest)?;
        }
    }
    Ok(())
}

/// `set_folder_name` (file.py:517-526).
#[pyfunction]
fn file_doc_set_folder_name(doc: Bound<'_, PyAny>) -> PyResult<()> {
    let py = doc.py();
    if on(&doc, "folder")? {
        return Ok(());
    }
    if on(&doc, "attached_to_doctype")? {
        let filters = kw(py, &[("is_attachments_folder", o(py, 1)?)])?;
        let folder = db(py)?.call_method1("get_value", ("File", filters))?;
        doc.setattr("folder", folder)?;
    } else if !on(&doc, "is_home_folder")? {
        doc.setattr("folder", "Home")?;
    }
    Ok(())
}

/// `mimetypes.guess_type(name)[0]`.
fn guess_type<'py>(py: Python<'py>, name: &Bound<'py, PyAny>) -> R<'py> {
    mattr(py, "mimetypes", "guess_type")?
        .call1((name,))?
        .get_item(0)
}

/// `set_file_type` (file.py:528-537).
#[pyfunction]
fn file_doc_set_file_type(doc: Bound<'_, PyAny>) -> PyResult<()> {
    let py = doc.py();
    if on(&doc, "is_folder")? {
        return Ok(());
    }
    let kind = guess_type(py, &doc.getattr("file_name")?)?;
    if !kind.is_truthy()? {
        return Ok(());
    }
    let extension = mattr(py, "mimetypes", "guess_extension")?.call1((kind,))?;
    if !extension.is_truthy()? {
        return doc.setattr("file_type", none(py));
    }
    let extension = pystr(&extension)?;
    doc.setattr(
        "file_type",
        extension.trim_start_matches('.').to_uppercase(),
    )
}

/// `validate_file_on_disk` (file.py:539-547).
#[pyfunction]
fn file_doc_validate_file_on_disk<'py>(doc: Bound<'py, PyAny>) -> R<'py> {
    let py = doc.py();
    let path = doc.call_method0("get_full_path")?;
    if path
        .call_method1("startswith", (here(py, "URL_PREFIXES")?,))?
        .is_truthy()?
    {
        return Ok(b(py, true));
    }
    if !mattr(py, "os", "path")?
        .call_method1("exists", (path,))?
        .is_truthy()?
    {
        let msg = tr(py, "File {0} does not exist")?
            .call_method1("format", (doc.getattr("file_url")?,))?;
        return Err(throw_class(py, msg, builtin(py, "IOError")?, None));
    }
    Ok(none(py))
}

/// `validate_file_extension` (file.py:549-563): only what a request sends.
#[pyfunction]
fn file_doc_validate_file_extension(doc: Bound<'_, PyAny>) -> PyResult<()> {
    let py = doc.py();
    if on(&doc, "is_folder")? {
        return Ok(());
    }
    match local_opt(py, "request")? {
        Some(request) if request.is_truthy()? => {}
        _ => return Ok(()),
    }
    let allowed = frappe(py)?
        .getattr("get_system_settings")?
        .call1(("allowed_file_extensions",))?;
    if !allowed.is_truthy()? {
        return Ok(());
    }
    let extension = mattr(py, "os", "path")?
        .call_method1("splitext", (doc.getattr("file_name")?,))?
        .get_item(1)?;
    let extension = pystr(&extension)?.trim_start_matches('.').to_uppercase();
    if !allowed.call_method0("splitlines")?.contains(&extension)? {
        let msg =
            tr(py, "File type of {0} is not allowed")?.call_method1("format", (extension,))?;
        let class = here(py, "FileTypeNotAllowed")?;
        return Err(throw_class(py, msg, class, None));
    }
    Ok(())
}

/// `check_content` (file.py:565-569): a PDF with a script in it is refused.
#[pyfunction]
fn file_doc_check_content(doc: Bound<'_, PyAny>) -> PyResult<()> {
    let py = doc.py();
    let has_script = mattr(py, "frappe.utils.pdf", "pdf_contains_js")?;
    if doc.getattr("file_type")?.eq("PDF")?
        && on(&doc, "_content")?
        && has_script.call1((doc.getattr("_content")?,))?.is_truthy()?
    {
        let msg = tr(
            py,
            "This PDF cannot be uploaded as it contains unsafe content.",
        )?;
        return Err(throw(py, &msg, None, None));
    }
    Ok(())
}

/// `validate_duplicate_entry` (file.py:571-599): the same content on the same document keeps one URL.
#[pyfunction]
fn file_doc_validate_duplicate_entry(doc: Bound<'_, PyAny>) -> PyResult<()> {
    let py = doc.py();
    if flag(&doc, "ignore_duplicate_entry_error")?.is_truthy()? || on(&doc, "is_folder")? {
        return Ok(());
    }
    if !on(&doc, "content_hash")? {
        doc.call_method0("generate_content_hash")?;
    }
    let filters = PyDict::new(py);
    for field in ["content_hash", "is_private"] {
        filters.set_item(field, doc.getattr(field)?)?;
    }
    let name = doc.getattr("name")?;
    if name.is_truthy()? {
        filters.set_item("name", ("!=", name))?;
    }
    if on(&doc, "attached_to_doctype")? && on(&doc, "attached_to_name")? {
        for field in ["attached_to_doctype", "attached_to_name"] {
            filters.set_item(field, doc.getattr(field)?)?;
        }
    }
    let found = db(py)?.call_method(
        "get_value",
        ("File", filters, PyList::new(py, ["name", "file_url"])?),
        Some(&kw(py, &[("as_dict", o(py, 1)?)])?),
    )?;
    if found.is_truthy()? {
        let other = frappe(py)?
            .getattr("get_cached_doc")?
            .call1(("File", found.getattr("name")?))?;
        if other.call_method0("exists_on_disk")?.is_truthy()? {
            doc.setattr("file_url", found.getattr("file_url")?)?;
        }
    }
    Ok(())
}

/// `set_file_name` (file.py:601-611).
#[pyfunction]
fn file_doc_set_file_name(doc: Bound<'_, PyAny>) -> PyResult<()> {
    let py = doc.py();
    let name = doc.getattr("file_name")?;
    if name.is_truthy()? {
        let plain = mattr(py, "re", "sub")?.call1(("/", "", name))?;
        return doc.setattr("file_name", plain);
    }
    let url = doc.getattr("file_url")?;
    if !url.is_truthy()? {
        let msg = tr(py, "Fields `file_name` or `file_url` must be set for File")?;
        return Err(throw(py, &msg, Some("MandatoryError"), None));
    }
    let url = pystr(&url)?;
    let last = url.rsplit('/').next().unwrap_or("");
    let last = last.split('?').next().unwrap_or("");
    let parts = mattr(py, "os", "path")?.call_method1("splitext", (last,))?;
    let (stem, extension) = (pystr(&parts.get_item(0)?)?, pystr(&parts.get_item(1)?)?);
    let most: usize = db(py)?.getattr("VARCHAR_LEN")?.extract()?;
    let room = most.saturating_sub(extension.chars().count());
    let name: String = stem
        .chars()
        .take(room)
        .chain(extension.chars().take(most))
        .collect();
    doc.setattr("file_name", name)
}

/// `generate_content_hash` (file.py:613-622).
#[pyfunction]
fn file_doc_generate_content_hash(doc: Bound<'_, PyAny>) -> PyResult<()> {
    let py = doc.py();
    if on(&doc, "content_hash")? || !on(&doc, "file_url")? || on(&doc, "is_remote_file")? {
        return Ok(());
    }
    let url = pystr(&doc.getattr("file_url")?)?;
    let name = url.rsplit('/').next().unwrap_or("");
    let private = kw(py, &[("is_private", doc.getattr("is_private")?)])?;
    let path = here(py, "get_files_path")?.call((name,), Some(&private))?;
    let read = with_file(py, &path, "rb", |file| {
        let content = file.call_method0("read")?;
        let hash = here(py, "get_content_hash")?.call1((content,))?;
        doc.setattr("content_hash", hash)
    });
    match read {
        Err(e) if e.is_instance_of::<PyOSError>(py) => {
            Err(refuse(py, "File {0} does not exist", (path,), None))
        }
        other => other,
    }
}

/// `set_is_private` (file.py:1042-1047).
#[pyfunction]
fn file_doc_set_is_private(doc: Bound<'_, PyAny>) -> PyResult<()> {
    let py = doc.py();
    if on(&doc, "is_private")? || !on(&doc, "file_url")? {
        return Ok(());
    }
    let private = doc
        .getattr("file_url")?
        .call_method1("startswith", ("/private",))?;
    doc.setattr("is_private", cint(py, &private)?)
}

// ---- the content ---------------------------------------------------------------------------------

/// The site strips the Exif data of the JPEGs it takes (file.py:923-926).
fn strips_exif(py: Python<'_>, kind: &Bound<'_, PyAny>) -> PyResult<bool> {
    Ok(kind.eq("image/jpeg")?
        && frappe(py)?
            .getattr("get_system_settings")?
            .call1(("strip_exif_metadata_from_uploaded_images",))?
            .is_truthy()?)
}

/// The last six characters of a content's hash, which make a taken file name free.
fn hash_suffix(hash: &Bound<'_, PyAny>) -> PyResult<String> {
    let hash = pystr(hash)?;
    Ok(hash
        .get(hash.len().saturating_sub(6)..)
        .unwrap_or("")
        .to_string())
}

/// Another File with this content in the same folder (public or private) whose file is there: its URL is
/// taken, and nothing is written (file.py:935-952).
fn takes_existing_file<'py>(
    doc: &Bound<'py, PyAny>,
    hash: &Bound<'py, PyAny>,
    private: &Bound<'py, PyAny>,
) -> PyResult<bool> {
    let py = doc.py();
    let f = frappe(py)?;
    let filters = kw(
        py,
        &[
            ("content_hash", hash.clone()),
            ("is_private", private.clone()),
        ],
    )?;
    let same = f.getattr("get_value")?.call(
        ("File", filters, PyList::new(py, ["file_url", "name"])?),
        Some(&kw(py, &[("as_dict", b(py, true))])?),
    )?;
    if !same.is_truthy()? {
        return Ok(false);
    }
    let other = f
        .getattr("get_cached_doc")?
        .call1(("File", same.getattr("name")?))?;
    if !other.call_method0("exists_on_disk")?.is_truthy()? {
        return Ok(false);
    }
    if !doc.call_method0("exists_on_disk")?.is_truthy()? || !on(doc, "file_url")? {
        doc.setattr("file_url", same.getattr("file_url")?)?;
    }
    Ok(true)
}

/// `save_file` (file.py:895-975).
#[pyfunction]
fn file_doc_save_file<'py>(
    doc: Bound<'py, PyAny>,
    content: Bound<'py, PyAny>,
    decode: Bound<'py, PyAny>,
    ignore_existing_file_check: Bound<'py, PyAny>,
    overwrite: Bound<'py, PyAny>,
) -> R<'py> {
    let py = doc.py();
    if on(&doc, "is_remote_file")? {
        return Ok(none(py));
    }
    if !flag(&doc, "new_file")?.is_truthy()? {
        set_flag(&doc, "original_content", doc.call_method0("get_content")?)?;
    }
    if content.is_truthy()? {
        doc.setattr("content", content)?;
        doc.setattr("decode", decode)?;
        doc.call_method0("get_content")?;
    }
    if !on(&doc, "_content")? {
        return Ok(none(py));
    }
    let private = cint(py, &doc.getattr("is_private")?)?;
    doc.setattr("is_private", &private)?;
    let kind = guess_type(py, &doc.getattr("file_name")?)?;
    doc.setattr("content_type", &kind)?;
    if strips_exif(py, &kind)? {
        let stripped =
            mattr(py, IMAGE, "strip_exif_data")?.call1((doc.getattr("_content")?, &kind))?;
        doc.setattr("_content", stripped)?;
    }
    let size = doc.call_method0("check_max_file_size")?;
    doc.setattr("file_size", &size)?;
    let hash = here(py, "get_content_hash")?.call1((doc.getattr("_content")?,))?;
    doc.setattr("content_hash", &hash)?;

    let overwrite = overwrite.is_truthy()?;
    if !ignore_existing_file_check.is_truthy()?
        && !overwrite
        && takes_existing_file(&doc, &hash, &private)?
    {
        return Ok(none(py));
    }
    // Only a file no other row points at is written over in its place.
    let mut in_place = overwrite && on(&doc, "file_url")?;
    if in_place {
        let filters = PyDict::new(py);
        filters.set_item("file_url", doc.getattr("file_url")?)?;
        filters.set_item("name", ("!=", doc.getattr("name")?))?;
        in_place = !db(py)?
            .call_method1("exists", ("File", filters))?
            .is_truthy()?;
    }
    if !in_place {
        pop_flags(&doc, &["original_content"])?;
        let wanted = kw(
            py,
            &[
                ("name", doc.getattr("file_name")?),
                ("suffix", s(py, &hash_suffix(&hash)?)),
                ("is_private", doc.getattr("is_private")?),
            ],
        )?;
        let name = here(py, "generate_file_name")?.call((), Some(&wanted))?;
        doc.setattr("file_name", name)?;
    }
    here(py, "call_hook_method")?.call(
        ("before_write_file",),
        Some(&kw(py, &[("file_size", doc.getattr("file_size")?)])?),
    )?;
    let method = here(py, "get_hook_method")?.call1(("write_file",))?;
    if method.is_truthy()? {
        return method.call1((&doc,));
    }
    if in_place {
        doc.call_method0("write_file")?;
        let out = PyDict::new(py);
        for field in ["file_name", "file_url"] {
            out.set_item(field, doc.getattr(field)?)?;
        }
        return Ok(out.into_any());
    }
    doc.call_method0("save_file_on_filesystem")
}

/// `save_file_on_filesystem` (file.py:977-986).
#[pyfunction]
fn file_doc_save_file_on_filesystem<'py>(doc: Bound<'py, PyAny>) -> R<'py> {
    let py = doc.py();
    let safe = here(py, "get_safe_file_name")?.call1((doc.getattr("file_name")?,))?;
    let folder = if on(&doc, "is_private")? {
        "/private/files/"
    } else {
        "/files/"
    };
    doc.setattr("file_url", format!("{folder}{}", pystr(&safe)?))?;
    let path = doc.call_method0("write_file")?;
    let out = PyDict::new(py);
    out.set_item(
        "file_name",
        mattr(py, "os", "path")?.call_method1("basename", (path,))?,
    )?;
    out.set_item("file_url", doc.getattr("file_url")?)?;
    Ok(out.into_any())
}

/// `write_file` (file.py:877-893).
#[pyfunction]
fn file_doc_write_file<'py>(doc: Bound<'py, PyAny>) -> R<'py> {
    let py = doc.py();
    if on(&doc, "is_remote_file")? {
        return Ok(none(py));
    }
    let path = doc.call_method0("get_full_path")?;
    let content = doc.getattr("_content")?;
    if content.is_instance_of::<PyString>() {
        doc.setattr("_content", content.call_method0("encode")?)?;
    }
    doc.call_method0("check_content")?;
    with_file(py, &path, "wb+", |file| {
        file.call_method1("write", (doc.getattr("_content")?,))?;
        sync(file)
    })?;
    undo_on_rollback(&doc)?;
    Ok(path)
}

/// `check_max_file_size` (file.py:988-1000).
#[pyfunction]
fn file_doc_check_max_file_size<'py>(doc: Bound<'py, PyAny>) -> R<'py> {
    let py = doc.py();
    let max = mattr(py, "frappe.core.api.file", "get_max_file_size")?.call0()?;
    let content = doc.getattr("_content")?;
    let size = if content.is_truthy()? {
        content.len()?
    } else {
        0
    };
    let size = o(py, size)?;
    if flag(&doc, "skip_file_size_check")?.is_truthy()? || size.le(&max)? {
        return Ok(size);
    }
    let mut msg = pystr(
        &tr(py, "File size exceeded the maximum allowed size of {0} MB")?
            .call_method1("format", (max.div(1_048_576)?,))?,
    )?;
    if frappe(py)?
        .getattr("has_permission")?
        .call1(("System Settings", "write"))?
        .is_truthy()?
    {
        let hint = tr(py, "You can increase the limit from System Settings.")?;
        msg = format!("{msg}.<br>{}", pystr(&hint)?);
    }
    let class = here(py, "MaxFileSizeReachedError")?;
    Err(throw_class(py, s(py, &msg), class, None))
}

// ---- undoing and deleting ------------------------------------------------------------------------

/// `on_rollback` (file.py:328-360): a new file is removed, one written over gets its content back, one
/// that was moved goes back.
#[pyfunction]
fn file_doc_on_rollback(doc: Bound<'_, PyAny>) -> PyResult<()> {
    let py = doc.py();
    if flag(&doc, "new_file")?.is_truthy()? {
        doc.call_method0("_delete_file_on_disk")?;
        return pop_flags(&doc, &ROLLBACK_FLAGS);
    }
    let original = flag(&doc, "original_content")?;
    if original.is_truthy()? {
        let path = doc.call_method0("get_full_path")?;
        let mode = if original.is_instance_of::<PyBytes>() {
            "wb+"
        } else {
            "w+"
        };
        with_file(py, &path, mode, |file| {
            file.call_method1("write", (&original,))?;
            sync(file)?;
            pop_flags(&doc, &ROLLBACK_FLAGS)
        })?;
    }
    let moved = flag(&doc, "original_path")?;
    if moved.is_truthy()? {
        mattr(py, "shutil", "move")?.call1((moved.get_item("new")?, moved.get_item("old")?))?;
        pop_flags(&doc, &ROLLBACK_FLAGS)?;
    }
    Ok(())
}

/// `on_trash` (file.py:319-326): the content goes when the deletion is committed.
#[pyfunction]
fn file_doc_on_trash(doc: Bound<'_, PyAny>) -> PyResult<()> {
    let py = doc.py();
    if on(&doc, "is_home_folder")? || on(&doc, "is_attachments_folder")? {
        let msg = tr(py, "Cannot delete Home and Attachments folders")?;
        return Err(throw(py, &msg, None, None));
    }
    doc.call_method0("validate_empty_folder")?;
    doc.call_method0("validate_protected_file")?;
    db(py)?
        .getattr("after_commit")?
        .call_method1("add", (doc.getattr("_delete_file_on_disk")?,))?;
    if !on(&doc, "is_folder")? {
        doc.call_method1(
            "add_comment_in_reference_doc",
            ("Attachment Removed", doc.getattr("file_name")?),
        )?;
    }
    Ok(())
}

/// `validate_empty_folder` (file.py:667-670).
#[pyfunction]
fn file_doc_validate_empty_folder(doc: Bound<'_, PyAny>) -> PyResult<()> {
    let py = doc.py();
    if !on(&doc, "is_folder")? {
        return Ok(());
    }
    let name = doc.getattr("name")?;
    let filters = kw(py, &[("folder", name.clone())])?.into_any();
    let wanted = kw(py, &[("filters", filters), ("limit", o(py, 1)?)])?;
    let inside = frappe(py)?
        .getattr("get_all")?
        .call(("File",), Some(&wanted))?;
    if inside.is_truthy()? {
        let msg = tr(py, "Folder {0} is not empty")?.call_method1("format", (name,))?;
        return Err(throw_class(py, msg, here(py, "FolderNotEmpty")?, None));
    }
    Ok(())
}

/// `validate_protected_file` (file.py:672-707).
#[pyfunction]
fn file_doc_validate_protected_file(doc: Bound<'_, PyAny>) -> PyResult<()> {
    let py = doc.py();
    let f = frappe(py)?;
    let doctype = doc.getattr("attached_to_doctype")?;
    let name = doc.getattr("attached_to_name")?;
    if !(doctype.is_truthy()? && name.is_truthy()?) {
        return Ok(());
    }
    let parent = match f.getattr("get_doc")?.call1((&doctype, name)) {
        Ok(d) => d,
        Err(e) if is_exc(py, &e, "DoesNotExistError")? => return Ok(()),
        Err(e) if e.is_instance_of::<PyImportError>(py) => {
            let protects = db(py)?
                .call_method1("exists", ("DocType", &doctype))?
                .is_truthy()?
                && f.getattr("get_meta")?
                    .call1((&doctype,))?
                    .getattr("protect_attached_files")?
                    .is_truthy()?;
            return if protects { Err(e) } else { Ok(()) };
        }
        Err(e) => return Err(e),
    };
    let docstatus = parent.getattr("docstatus")?;
    if docstatus.eq(0)?
        || !parent
            .getattr("meta")?
            .getattr("protect_attached_files")?
            .is_truthy()?
        || (docstatus.eq(2)?
            && parent
                .call_method1("has_permission", ("delete",))?
                .is_truthy()?)
    {
        return Ok(());
    }
    let msg = tr(
        py,
        "This file is attached to a protected document and cannot be changed or deleted.",
    )?;
    Err(throw(py, &msg, None, Some(tr(py, "Protected File")?)))
}

/// `_delete_file_on_disk` (file.py:709-724): the content only when no other File has it.
#[pyfunction]
fn file_doc_delete_file_on_disk(doc: Bound<'_, PyAny>) -> PyResult<()> {
    let py = doc.py();
    let hash = doc.getattr("content_hash")?;
    let mut alone = hash.is_truthy()?;
    if alone {
        let filters = PyDict::new(py);
        filters.set_item("content_hash", hash)?;
        let other = PyList::new(py, [s(py, "!="), doc.getattr("name")?])?;
        filters.set_item("name", other)?;
        let wanted = kw(py, &[("filters", filters.into_any()), ("limit", o(py, 1)?)])?;
        alone = !frappe(py)?
            .getattr("get_all")?
            .call(("File",), Some(&wanted))?
            .is_truthy()?;
    }
    if alone {
        doc.call_method0("delete_file_data_content")?;
    } else {
        let only = kw(py, &[("only_thumbnail", b(py, true))])?;
        doc.call_method("delete_file_data_content", (), Some(&only))?;
    }
    Ok(())
}

/// `delete_file_data_content` (file.py:1002-1007).
#[pyfunction]
fn file_doc_delete_file_data_content<'py>(
    doc: Bound<'py, PyAny>,
    only_thumbnail: Bound<'py, PyAny>,
) -> PyResult<()> {
    let py = doc.py();
    let only = kw(py, &[("only_thumbnail", only_thumbnail)])?;
    let method = here(py, "get_hook_method")?.call1(("delete_file_data_content",))?;
    if method.is_truthy()? {
        method.call((doc,), Some(&only))?;
    } else {
        doc.call_method("delete_file_from_filesystem", (), Some(&only))?;
    }
    Ok(())
}

/// `delete_file_from_filesystem` (file.py:1009-1015).
#[pyfunction]
fn file_doc_delete_file_from_filesystem<'py>(
    doc: Bound<'py, PyAny>,
    only_thumbnail: Bound<'py, PyAny>,
) -> PyResult<()> {
    let delete = here(doc.py(), "delete_file")?;
    if !only_thumbnail.is_truthy()? {
        delete.call1((doc.getattr("file_url")?,))?;
    }
    delete.call1((doc.getattr("thumbnail_url")?,))?;
    Ok(())
}

// ---- the document it is attached to ---------------------------------------------------------------

/// `create_attachment_record` (file.py:1024-1032).
#[pyfunction]
fn file_doc_create_attachment_record(doc: Bound<'_, PyAny>) -> PyResult<()> {
    let py = doc.py();
    let icon = if on(&doc, "is_private")? {
        " <i class=\"fa fa-lock text-warning\"></i>"
    } else {
        ""
    };
    let (url, name) = (doc.getattr("file_url")?, doc.getattr("file_name")?);
    let href = if url.is_truthy()? {
        let raw = safe_encode(&url)?;
        mattr(py, "urllib.parse", "quote")?
            .call((raw,), Some(&kw(py, &[("safe", s(py, "/:"))])?))?
    } else {
        name.clone()
    };
    let shown = if name.is_truthy()? { name } else { url };
    let shown = here(py, "escape_html")?.call1((shown,))?;
    let text = format!(
        "<a href='{}' target='_blank'>{}</a>{icon}",
        pystr(&href)?,
        pystr(&shown)?
    );
    doc.call_method1("add_comment_in_reference_doc", ("Attachment", text))?;
    Ok(())
}

/// `add_comment_in_reference_doc` (file.py:1034-1040).
#[pyfunction]
fn file_doc_add_comment_in_reference_doc<'py>(
    doc: Bound<'py, PyAny>,
    comment_type: Bound<'py, PyAny>,
    text: Bound<'py, PyAny>,
) -> PyResult<()> {
    let py = doc.py();
    let doctype = doc.getattr("attached_to_doctype")?;
    let name = doc.getattr("attached_to_name")?;
    if !(doctype.is_truthy()? && name.is_truthy()?) {
        return Ok(());
    }
    let f = frappe(py)?;
    let added = f
        .getattr("get_doc")?
        .call1((doctype, name))
        .and_then(|d| d.call_method1("add_comment", (comment_type, text)));
    match added {
        Ok(_) => Ok(()),
        Err(e) if is_exc(py, &e, "DoesNotExistError")? => {
            f.getattr("clear_messages")?.call0()?;
            Ok(())
        }
        Err(e) => Err(e),
    }
}

// ---- frappe.core.doctype.file.utils -----------------------------------------------------------------

/// `delete_file` (utils.py:179-196): a path with ".." is refused, the rest is `file_manager.delete_file`,
/// which takes the same steps.
#[pyfunction]
fn file_utils_delete_file(py: Python<'_>, path: Bound<'_, PyAny>) -> PyResult<()> {
    if path.is_truthy()? && path.call_method1("split", ("/",))?.contains("..")? {
        return Err(refuse(
            py,
            "It is risky to delete this file: {0}. Please contact your System Manager.",
            (path,),
            None,
        ));
    }
    mattr(py, MANAGER, "delete_file")?.call1((path,))?;
    Ok(())
}

/// `get_file_name` (utils.py:237-243).
#[pyfunction]
fn file_utils_get_file_name<'py>(
    py: Python<'py>,
    fname: Bound<'py, PyAny>,
    optional_suffix: Bound<'py, PyAny>,
) -> R<'py> {
    let fname = cstr_obj(py, &fname)?;
    let parts = mattr(py, "os", "path")?.call_method1("splitext", (fname,))?;
    let suffix = if optional_suffix.is_truthy()? {
        optional_suffix
    } else {
        let length = kw(py, &[("length", o(py, 6)?)])?;
        frappe(py)?
            .getattr("generate_hash")?
            .call((), Some(&length))?
    };
    let name = format!(
        "{}{}{}",
        pystr(&parts.get_item(0)?)?,
        pystr(&suffix)?,
        pystr(&parts.get_item(1)?)?
    );
    Ok(s(py, &name))
}

/// `generate_file_name` (utils.py:219-234). Stock calls itself until a name is free; this is its loop.
#[pyfunction]
fn file_utils_generate_file_name<'py>(
    py: Python<'py>,
    name: Bound<'py, PyAny>,
    suffix: Bound<'py, PyAny>,
    is_private: Bound<'py, PyAny>,
) -> R<'py> {
    let private = kw(py, &[("is_private", is_private)])?;
    let taken = |name: &Bound<'py, PyAny>| -> PyResult<bool> {
        let path = mattr(py, UTILS, "get_files_path")?.call((name,), Some(&private))?;
        let path = mattr(py, UTILS, "encode")?.call1((path,))?;
        mattr(py, "os", "path")?
            .call_method1("exists", (path,))?
            .is_truthy()
    };
    let mut suffix = suffix;
    loop {
        if !taken(&name)? {
            return Ok(name);
        }
        let candidate = mattr(py, UTILS, "get_file_name")?.call1((&name, suffix))?;
        if !taken(&candidate)? {
            return Ok(candidate);
        }
        suffix = none(py);
        // A signal, a request's timeout for one, ends the search.
        py.check_signals()?;
    }
}

/// `get_safe_file_name` (utils.py:501-502).
#[pyfunction]
fn file_utils_get_safe_file_name<'py>(py: Python<'py>, file_name: Bound<'py, PyAny>) -> R<'py> {
    mattr(py, "re", "sub")?.call1((r"[/\\%?#]", "_", file_name))
}

// ---- frappe.utils.image --------------------------------------------------------------------------------

/// `strip_exif_data` (frappe:frappe/utils/image.py:27-49), with Pillow as in stock: an image without Exif
/// data stays as it is, another is turned as its orientation says and written again without them.
#[pyfunction]
fn image_strip_exif_data<'py>(
    py: Python<'py>,
    content: Bound<'py, PyAny>,
    content_type: Bound<'py, PyAny>,
) -> R<'py> {
    let image = mattr(py, IMAGE, "Image")?;
    let buffer = mattr(py, "io", "BytesIO")?;
    let mut picture = image.call_method1("open", (buffer.call1((&content,))?,))?;
    if !picture.call_method0("getexif")?.is_truthy()? {
        return Ok(content);
    }
    picture = mattr(py, IMAGE, "ImageOps")?.call_method1("exif_transpose", (picture,))?;
    let mode = pystr(&picture.getattr("mode")?)?;
    if content_type.eq("image/jpeg")? && ["RGBA", "LA", "P"].contains(&mode.as_ref()) {
        let white = image.call_method1("new", ("RGBA", picture.getattr("size")?, "white"))?;
        let picture_rgba = picture.call_method1("convert", ("RGBA",))?;
        picture = image
            .call_method1("alpha_composite", (white, picture_rgba))?
            .call_method1("convert", ("RGB",))?;
    }
    let output = buffer.call0()?;
    let format = content_type.call_method1("split", ("/",))?.get_item(1)?;
    let how = kw(
        py,
        &[
            ("format", format),
            ("exif", PyBytes::new(py, b"").into_any()),
        ],
    )?;
    picture.call_method("save", (&output,), Some(&how))?;
    output.call_method0("getvalue")
}

// ---- frappe.utils.file_manager.save_file --------------------------------------------------------------

/// `save_file` (frappe:frappe/utils/file_manager.py:147-188). The file is written under its name, then the
/// File's own insert reads it back and writes it again under a free one, as in stock.
#[pyfunction]
#[allow(clippy::too_many_arguments)]
fn file_manager_save_file<'py>(
    py: Python<'py>,
    fname: Bound<'py, PyAny>,
    mut content: Bound<'py, PyAny>,
    dt: Bound<'py, PyAny>,
    dn: Bound<'py, PyAny>,
    folder: Bound<'py, PyAny>,
    decode: Bound<'py, PyAny>,
    is_private: Bound<'py, PyAny>,
    df: Bound<'py, PyAny>,
) -> R<'py> {
    let fm = |name: &str| mattr(py, MANAGER, name);
    let f = frappe(py)?;
    if decode.is_truthy()? {
        if content.is_instance_of::<PyString>() {
            content = content.call_method1("encode", ("utf-8",))?;
        }
        let comma = PyBytes::new(py, b",");
        if content.contains(&comma)? {
            content = content.call_method1("split", (comma,))?.get_item(1)?;
        }
        content = fm("safe_b64decode")?.call1((content,))?;
    }
    let size = fm("check_max_file_size")?.call1((&content,))?;
    let hash = fm("get_content_hash")?.call1((&content,))?;
    let kind = guess_type(py, &fname)?;
    let fname = fm("get_file_name")?.call1((fname, hash_suffix(&hash)?))?;
    let private = kw(py, &[("is_private", is_private.clone())])?;
    let mut data = fm("get_file_data_from_hash")?.call((&hash,), Some(&private))?;
    if !data.is_truthy()? {
        fm("call_hook_method")?.call(
            ("before_write_file",),
            Some(&kw(py, &[("file_size", size.clone())])?),
        )?;
        let fallback = kw(py, &[("fallback", fm("save_file_on_filesystem")?)])?;
        let method = fm("get_hook_method")?.call(("write_file",), Some(&fallback))?;
        let how = kw(
            py,
            &[("content_type", kind), ("is_private", is_private.clone())],
        )?;
        data = method.call((fname, content), Some(&how))?;
        data = mattr(py, "copy", "copy")?.call1((data,))?;
    }
    let values = kw(
        py,
        &[
            ("doctype", s(py, "File")),
            ("attached_to_doctype", dt),
            ("attached_to_name", dn),
            ("attached_to_field", df),
            ("folder", folder),
            ("file_size", size),
            ("content_hash", hash),
            ("is_private", is_private),
        ],
    )?;
    data.call_method1("update", (values,))?;
    let file = f.getattr("get_doc")?.call1((data,))?;
    set_flag(&file, "ignore_permissions", true)?;
    match file.call_method0("insert") {
        Ok(_) => Ok(file),
        Err(e) if is_exc(py, &e, "DuplicateEntryError")? => f
            .getattr("get_doc")?
            .call1(("File", file.getattr("duplicate_entry")?)),
        Err(e) => Err(e),
    }
}

pub(crate) fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    for function in [
        wrap_pyfunction!(file_doc_autoname, m)?,
        wrap_pyfunction!(file_doc_get_name_based_on_parent_folder, m)?,
        wrap_pyfunction!(file_doc_before_insert, m)?,
        wrap_pyfunction!(file_doc_after_insert, m)?,
        wrap_pyfunction!(file_doc_validate, m)?,
        wrap_pyfunction!(file_doc_validate_attachment_change, m)?,
        wrap_pyfunction!(file_doc_validate_attachment_references, m)?,
        wrap_pyfunction!(file_doc_enforce_public_file_restrictions, m)?,
        wrap_pyfunction!(file_doc_get_site_url_prefix, m)?,
        wrap_pyfunction!(file_doc_normalize_file_url, m)?,
        wrap_pyfunction!(file_doc_validate_private_file_access, m)?,
        wrap_pyfunction!(file_doc_handle_is_private_changed, m)?,
        wrap_pyfunction!(file_doc_validate_attachment_limit, m)?,
        wrap_pyfunction!(file_doc_validate_remote_file, m)?,
        wrap_pyfunction!(file_doc_set_folder_name, m)?,
        wrap_pyfunction!(file_doc_set_file_type, m)?,
        wrap_pyfunction!(file_doc_validate_file_on_disk, m)?,
        wrap_pyfunction!(file_doc_validate_file_extension, m)?,
        wrap_pyfunction!(file_doc_check_content, m)?,
        wrap_pyfunction!(file_doc_validate_duplicate_entry, m)?,
        wrap_pyfunction!(file_doc_set_file_name, m)?,
        wrap_pyfunction!(file_doc_generate_content_hash, m)?,
        wrap_pyfunction!(file_doc_set_is_private, m)?,
        wrap_pyfunction!(file_doc_save_file, m)?,
        wrap_pyfunction!(file_doc_save_file_on_filesystem, m)?,
        wrap_pyfunction!(file_doc_write_file, m)?,
        wrap_pyfunction!(file_doc_check_max_file_size, m)?,
        wrap_pyfunction!(file_doc_on_rollback, m)?,
        wrap_pyfunction!(file_doc_on_trash, m)?,
        wrap_pyfunction!(file_doc_validate_empty_folder, m)?,
        wrap_pyfunction!(file_doc_validate_protected_file, m)?,
        wrap_pyfunction!(file_doc_delete_file_on_disk, m)?,
        wrap_pyfunction!(file_doc_delete_file_data_content, m)?,
        wrap_pyfunction!(file_doc_delete_file_from_filesystem, m)?,
        wrap_pyfunction!(file_doc_create_attachment_record, m)?,
        wrap_pyfunction!(file_doc_add_comment_in_reference_doc, m)?,
        wrap_pyfunction!(file_utils_delete_file, m)?,
        wrap_pyfunction!(file_utils_get_file_name, m)?,
        wrap_pyfunction!(file_utils_generate_file_name, m)?,
        wrap_pyfunction!(file_utils_get_safe_file_name, m)?,
        wrap_pyfunction!(file_manager_save_file, m)?,
        wrap_pyfunction!(image_strip_exif_data, m)?,
    ] {
        m.add_function(function)?;
    }
    Ok(())
}
