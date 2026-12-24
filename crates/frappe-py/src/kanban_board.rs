//! BOT-03 batch 5e: the Kanban Board controller and `quick_kanban_board`
//! (frappe:frappe/desk/doctype/kanban_board/kanban_board.py). A new board takes its title, image, card,
//! preview and group fields from the metadata of its DocType; a saved one clears the caches of that
//! DocType and its users' settings of it (`doctype_cache.rs`). Where stock calls a function of the
//! module or a method of the document by name, so does the kernel.
//!
//! Not built, and failing visibly: the file of a standard board in its app, which a site in developer
//! mode writes and removes, and the module's other routes.

use crate::desk_assign::{b, mattr, none, throw, tr};
use crate::utils::{frappe, kw, not_built, s, R};
use pyo3::prelude::*;
use pyo3::types::{PyDict, PyList, PySet};

const KANBAN: &str = "frappe.desk.doctype.kanban_board.kanban_board";

/// A name of kanban_board.py, looked up when it is used, as stock's functions do.
fn here<'py>(py: Python<'py>, name: &str) -> R<'py> {
    mattr(py, KANBAN, name)
}

fn get<'py>(obj: &Bound<'py, PyAny>, key: &str) -> R<'py> {
    obj.call_method1("get", (key,))
}

fn on(doc: &Bound<'_, PyAny>, field: &str) -> PyResult<bool> {
    doc.getattr(field)?.is_truthy()
}

fn standard(doc: &Bound<'_, PyAny>) -> PyResult<bool> {
    doc.getattr("is_standard")?.eq("Yes")
}

fn was_standard(doc: &Bound<'_, PyAny>) -> PyResult<bool> {
    doc.call_method0("_was_standard")?.is_truthy()
}

fn flag(py: Python<'_>, name: &str) -> PyResult<bool> {
    get(&frappe(py)?.getattr("flags")?, name)?.is_truthy()
}

fn developer_mode(py: Python<'_>) -> PyResult<bool> {
    get(&frappe(py)?.getattr("conf")?, "developer_mode")?.is_truthy()
}

fn refuse(py: Python<'_>, msg: &str, exc: Option<&str>) -> PyErr {
    match tr(py, msg) {
        Ok(msg) => throw(py, &msg, exc, None),
        Err(e) => e,
    }
}

// ---- the controller --------------------------------------------------------------------------------

/// `KanbanBoard.validate` (:50-53).
#[pyfunction]
fn kanban_board_validate(doc: Bound<'_, PyAny>) -> PyResult<()> {
    if standard(&doc)? || was_standard(&doc)? {
        doc.call_method0("validate_standard")?;
    }
    doc.call_method0("validate_column_name")?;
    Ok(())
}

/// `KanbanBoard.validate_standard` (:55-75).
#[pyfunction]
fn kanban_board_validate_standard(doc: Bound<'_, PyAny>) -> PyResult<()> {
    let py = doc.py();
    if !developer_mode(py)? && !flag(py, "in_migrate")? {
        return Err(refuse(
            py,
            "Standard Kanban Boards can only be changed in developer mode",
            Some("PermissionError"),
        ));
    }
    if !standard(&doc)? {
        return Ok(());
    }
    if !doc.call_method0("is_new")?.is_truthy()? && !was_standard(&doc)? {
        return Err(refuse(
            py,
            "Only a new Kanban Board can be made standard",
            None,
        ));
    }
    if !on(&doc, "module")? {
        return Err(refuse(
            py,
            "Module is required for a standard Kanban Board",
            Some("MandatoryError"),
        ));
    }
    if on(&doc, "private")? {
        return Err(refuse(
            py,
            "A standard Kanban Board cannot be private",
            None,
        ));
    }
    if !on(&doc, "use_kanban_v2")? {
        return Err(refuse(
            py,
            "A standard Kanban Board must use Kanban v2",
            None,
        ));
    }
    Ok(())
}

/// `KanbanBoard._was_standard` (:77-79).
#[pyfunction]
fn kanban_board_was_standard(doc: Bound<'_, PyAny>) -> PyResult<bool> {
    let before = doc.call_method0("get_doc_before_save")?;
    Ok(before.is_truthy()? && standard(&before)?)
}

/// `KanbanBoard.on_change` (:81-83): the DocType's caches and every user's settings of it.
#[pyfunction]
fn kanban_board_on_change(doc: Bound<'_, PyAny>) -> PyResult<()> {
    let py = doc.py();
    let doctype = doc.getattr("reference_doctype")?;
    frappe(py)?
        .getattr("clear_cache")?
        .call((), Some(&kw(py, &[("doctype", doctype.clone())])?))?;
    here(py, "clear_user_settings_cache")?.call1((doctype,))?;
    Ok(())
}

/// The file of a standard board in its app: `export_board` and `remove_export`.
#[pyfunction]
fn kanban_board_export_not_built() -> PyResult<()> {
    Err(not_built(
        "the file of a standard Kanban Board in its app (developer mode)",
        "frappe:frappe/desk/doctype/kanban_board/kanban_board.py:85-130",
    ))
}

/// `KanbanBoard.on_update` (:85-93).
#[pyfunction]
fn kanban_board_on_update(doc: Bound<'_, PyAny>) -> PyResult<()> {
    let py = doc.py();
    if !developer_mode(py)? || flag(py, "in_import")? {
        return Ok(());
    }
    if standard(&doc)? {
        doc.call_method0("export_board")?;
    } else if was_standard(&doc)? {
        doc.call_method0("get_doc_before_save")?
            .call_method0("remove_export")?;
    }
    Ok(())
}

/// `KanbanBoard.on_trash` (:95-105).
#[pyfunction]
fn kanban_board_on_trash(doc: Bound<'_, PyAny>) -> PyResult<()> {
    let py = doc.py();
    if flag(py, "in_migrate")? || !standard(&doc)? {
        return Ok(());
    }
    if !developer_mode(py)? {
        return Err(refuse(
            py,
            "Standard Kanban Boards can only be deleted in developer mode",
            Some("PermissionError"),
        ));
    }
    doc.call_method0("remove_export")?;
    Ok(())
}

/// `KanbanBoard.before_rename` (:112-114).
#[pyfunction]
fn kanban_board_before_rename(doc: Bound<'_, PyAny>) -> PyResult<()> {
    if standard(&doc)? {
        return Err(refuse(
            doc.py(),
            "A standard Kanban Board cannot be renamed",
            None,
        ));
    }
    Ok(())
}

/// `KanbanBoard.before_insert` (:132-141): a board that is not imported starts with its DocType's fields.
#[pyfunction]
fn kanban_board_before_insert(doc: Bound<'_, PyAny>) -> PyResult<()> {
    if flag(doc.py(), "in_import")? {
        return Ok(());
    }
    doc.setattr("use_kanban_v2", 1)?;
    for method in [
        "seed_title_and_image_fields",
        "seed_card_fields",
        "seed_preview_fields",
        "seed_group_by_fields",
    ] {
        doc.call_method0(method)?;
    }
    Ok(())
}

/// `KanbanBoard.seed_title_and_image_fields` (:143-150).
#[pyfunction]
fn kanban_board_seed_title_and_image_fields(doc: Bound<'_, PyAny>) -> PyResult<()> {
    if !on(&doc, "reference_doctype")? {
        return Ok(());
    }
    for (field, default) in [
        ("title_field", "default_title_field"),
        ("image_field", "default_image_field"),
    ] {
        if !on(&doc, field)? {
            let value = here(doc.py(), default)?.call1((doc.getattr("reference_doctype")?,))?;
            doc.setattr(field, value)?;
        }
    }
    Ok(())
}

/// `seed_card_fields`, `seed_preview_fields` and `seed_group_by_fields`: the table's fields from the
/// module's function of that default.
#[pyfunction]
fn kanban_board_seed(doc: Bound<'_, PyAny>, table: &str, default: &str) -> PyResult<()> {
    let names = here(doc.py(), default)?.call1((doc.getattr("reference_doctype")?,))?;
    doc.call_method1("_seed_field_table", (table, names))?;
    Ok(())
}

/// `KanbanBoard._seed_field_table` (:162-175): a row per field, but not the board's own, title or image field.
#[pyfunction]
fn kanban_board_seed_field_table(
    doc: Bound<'_, PyAny>,
    table: &str,
    fieldnames: Bound<'_, PyAny>,
) -> PyResult<()> {
    let py = doc.py();
    if get(&doc, table)?.is_truthy()? || !on(&doc, "reference_doctype")? {
        return Ok(());
    }
    let meta = frappe(py)?
        .getattr("get_meta")?
        .call1((doc.getattr("reference_doctype")?,))?;
    let skip = PySet::empty(py)?;
    for field in ["field_name", "title_field", "image_field"] {
        skip.add(doc.getattr(field)?)?;
    }
    for fieldname in fieldnames.try_iter()? {
        let fieldname = fieldname?;
        if skip.contains(&fieldname)? {
            continue;
        }
        let df = meta.call_method1("get_field", (&fieldname,))?;
        let label = if df.is_truthy()? {
            df.getattr("label")?
        } else {
            fieldname.clone()
        };
        let row = kw(py, &[("fieldname", fieldname), ("label", label)])?;
        doc.call_method1("append", (table, row))?;
    }
    Ok(())
}

/// `KanbanBoard.validate_column_name` (:177-180).
#[pyfunction]
fn kanban_board_validate_column_name(doc: Bound<'_, PyAny>) -> PyResult<()> {
    let py = doc.py();
    for column in doc.getattr("columns")?.try_iter()? {
        if !on(&column?, "column_name")? {
            frappe(py)?.getattr("msgprint")?.call(
                (tr(py, "Column Name cannot be empty")?,),
                Some(&kw(py, &[("raise_exception", b(py, true))])?),
            )?;
        }
    }
    Ok(())
}

// ---- the fields a board starts with ----------------------------------------------------------------

fn meta_of<'py>(doctype: &Bound<'py, PyAny>) -> R<'py> {
    frappe(doctype.py())?.getattr("get_meta")?.call1((doctype,))
}

fn is_title(py: Python<'_>, df: &Bound<'_, PyAny>) -> PyResult<bool> {
    here(py, "TITLE_FIELDTYPES")?.contains(df.getattr("fieldtype")?)
}

/// `default_title_field(doctype)` (:186-197).
#[pyfunction]
fn kanban_default_title_field(doctype: Bound<'_, PyAny>) -> R<'_> {
    let py = doctype.py();
    let meta = meta_of(&doctype)?;
    let title = get(&meta, "title_field")?;
    if title.is_truthy()? {
        let df = meta.call_method1("get_field", (&title,))?;
        if df.is_truthy()? && is_title(py, &df)? {
            return Ok(title);
        }
    }
    for df in meta.getattr("fields")?.try_iter()? {
        let df = df?;
        if is_title(py, &df)? && on(&df, "fieldname")? && !on(&df, "hidden")? {
            return df.getattr("fieldname");
        }
    }
    Ok(s(py, "name"))
}

/// `default_image_field(doctype)` (:200-205).
#[pyfunction]
fn kanban_default_image_field(doctype: Bound<'_, PyAny>) -> R<'_> {
    let meta = meta_of(&doctype)?;
    let image = meta.getattr("image_field")?;
    if image.is_truthy()? {
        return Ok(image);
    }
    let images = meta.call_method0("get_image_fields")?;
    if images.is_truthy()? {
        images.get_item(0)?.getattr("fieldname")
    } else {
        Ok(none(doctype.py()))
    }
}

/// The fields of the DocType with the flag `wanted` that a card can show, else its mandatory ones; at
/// most six.
fn shown_fields<'py>(
    meta: &Bound<'py, PyAny>,
    wanted: &str,
    skip: Option<&Bound<'py, PySet>>,
) -> R<'py> {
    let py = meta.py();
    let no_value = mattr(py, "frappe.model", "no_value_fields")?;
    let tables = mattr(py, "frappe.model", "table_fields")?;
    let mut names = PyList::empty(py);
    for flag in [wanted, "reqd"] {
        for df in meta.getattr("fields")?.try_iter()? {
            let df = df?;
            let fieldtype = df.getattr("fieldtype")?;
            let fieldname = df.getattr("fieldname")?;
            let skipped = match skip {
                Some(skip) => skip.contains(&fieldname)?,
                None => false,
            };
            if !skipped
                && on(&df, flag)?
                && !no_value.contains(&fieldtype)?
                && !tables.contains(&fieldtype)?
                && fieldtype.ne("Check")?
                && !on(&df, "hidden")?
            {
                names.append(fieldname)?;
            }
        }
        if !names.is_empty() {
            break;
        }
    }
    if names.len() > 6 {
        names = names.get_slice(0, 6);
    }
    Ok(names.into_any())
}

/// `default_card_fieldnames(doctype)` (:208-225).
#[pyfunction]
fn kanban_default_card_fieldnames(doctype: Bound<'_, PyAny>) -> R<'_> {
    shown_fields(&meta_of(&doctype)?, "in_list_view", None)
}

/// `default_preview_fieldnames(doctype)` (:228-247).
#[pyfunction]
fn kanban_default_preview_fieldnames(doctype: Bound<'_, PyAny>) -> R<'_> {
    let meta = meta_of(&doctype)?;
    let skip = PySet::empty(doctype.py())?;
    skip.add(meta.call_method0("get_title_field")?)?;
    skip.add(meta.getattr("image_field")?)?;
    skip.add("name")?;
    shown_fields(&meta, "in_preview", Some(&skip))
}

/// `default_group_by_fieldnames(doctype)` (:250-252).
#[pyfunction]
fn kanban_default_group_by_fieldnames(doctype: Bound<'_, PyAny>) -> R<'_> {
    let names = PyList::empty(doctype.py());
    for df in meta_of(&doctype)?.getattr("fields")?.try_iter()? {
        let df = df?;
        if df.getattr("fieldtype")?.eq("Select")? && !on(&df, "hidden")? {
            names.append(df.getattr("fieldname")?)?;
        }
    }
    Ok(names.into_any())
}

// ---- quick_kanban_board ----------------------------------------------------------------------------

/// `quick_kanban_board(doctype, board_name, field_name, project=None)` (:684-721): a board with a column per
/// option of the field.
#[pyfunction]
fn kanban_quick_board<'py>(
    py: Python<'py>,
    doctype: Bound<'py, PyAny>,
    board_name: Bound<'py, PyAny>,
    field_name: Bound<'py, PyAny>,
    project: Bound<'py, PyAny>,
) -> R<'py> {
    let f = frappe(py)?;
    let doc = f.getattr("new_doc")?.call1(("Kanban Board",))?;
    let meta = f.getattr("get_meta")?.call1((&doctype,))?;
    doc.setattr("kanban_board_name", board_name)?;
    doc.setattr("reference_doctype", &doctype)?;
    doc.setattr("field_name", &field_name)?;
    if project.is_truthy()? {
        let filters =
            s(py, "[[\"Task\",\"project\",\"=\",\"{}\"]]").call_method1("format", (project,))?;
        doc.setattr("filters", filters)?;
    }
    let mut options = s(py, "");
    for field in meta.getattr("fields")?.try_iter()? {
        let field = field?;
        if field.getattr("fieldname")?.eq(&field_name)? {
            options = field.getattr("options")?;
        }
    }
    if options.is_truthy()? {
        for column in options.call_method1("split", ("\n",))?.try_iter()? {
            let column = column?;
            if column.is_truthy()? {
                let row = PyDict::new(py);
                row.set_item("column_name", column)?;
                doc.call_method1("append", ("columns", row))?;
            }
        }
    }
    if doctype.eq("Note")? || doctype.eq("ToDo")? {
        doc.setattr("private", 1)?;
    }
    doc.call_method0("save")?;
    Ok(doc)
}

pub(crate) fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    macro_rules! add {
        ($($f:ident),* $(,)?) => { $( m.add_function(wrap_pyfunction!($f, m)?)?; )* };
    }
    add!(
        kanban_board_validate,
        kanban_board_validate_standard,
        kanban_board_was_standard,
        kanban_board_on_change,
        kanban_board_export_not_built,
        kanban_board_on_update,
        kanban_board_on_trash,
        kanban_board_before_rename,
        kanban_board_before_insert,
        kanban_board_seed_title_and_image_fields,
        kanban_board_seed,
        kanban_board_seed_field_table,
        kanban_board_validate_column_name,
        kanban_default_title_field,
        kanban_default_image_field,
        kanban_default_card_fieldnames,
        kanban_default_preview_fieldnames,
        kanban_default_group_by_fieldnames,
        kanban_quick_board,
    );
    Ok(())
}
