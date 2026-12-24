//! BOT-03 batch 1b: `frappe.utils.xlsxutils` (frappe:frappe/utils/xlsxutils.py): which style each
//! cell of a report gets, the workbook `make_xlsx` writes, and reading an attached one. The file
//! formats are xlsxwriter's, openpyxl's and xlrd's, called where stock calls them. The style
//! builder is a class apps call, so its state stays in Python attributes and each step goes through
//! `self`; a function stock calls by its module-level name is looked up on the Python module.

use crate::desk_assign::{db, mattr, none, o, throw, tr};
use crate::imports::Modules;
use crate::utils::{frappe, kw, pystr, raise, s, R};
use frappe_core::utils::num;
use pyo3::prelude::*;
use pyo3::types::{PyDelta, PyDict, PyList, PySlice, PyString, PyTime, PyTuple};

const XLSX: &str = "frappe.utils.xlsxutils";

fn sibling<'py>(py: Python<'py>, name: &str) -> R<'py> {
    mattr(py, XLSX, name)
}

fn builder(py: Python<'_>) -> R<'_> {
    sibling(py, "XLSXStyleBuilder")
}

fn get<'py>(obj: &Bound<'py, PyAny>, key: &str) -> R<'py> {
    obj.call_method1("get", (key,))
}

/// `mapping.items()`, as pairs.
fn items<'py>(
    mapping: &Bound<'py, PyAny>,
) -> PyResult<Vec<(Bound<'py, PyAny>, Bound<'py, PyAny>)>> {
    mapping
        .call_method0("items")?
        .try_iter()?
        .map(|p| p?.extract())
        .collect()
}

/// A `functools.cache` of one call: an unhashable argument is its TypeError.
fn cached<'py>(
    store: &Bound<'py, PyDict>,
    key: Bound<'py, PyAny>,
    make: impl FnOnce() -> R<'py>,
) -> R<'py> {
    key.hash()?;
    if let Some(v) = store.get_item(&key)? {
        return Ok(v);
    }
    let v = make()?;
    store.set_item(key, &v)?;
    Ok(v)
}

fn style<'py>(py: Python<'py>, pairs: &[(&str, Bound<'py, PyAny>)]) -> R<'py> {
    Ok(kw(py, pairs)?.into_any())
}

// ---- XLSXMetadata (:33-81) -----------------------------------------------------------------------

/// `get_column` (:63-67).
#[pyfunction]
fn xlsx_metadata_get_column<'py>(
    metadata: Bound<'py, PyAny>,
    fieldname: Bound<'py, PyAny>,
) -> R<'py> {
    let py = metadata.py();
    let columns = metadata.getattr("column_map")?.call_method0("values")?;
    for col in columns.try_iter()? {
        let col = col?;
        if get(&col, "fieldname")?.eq(&fieldname)? {
            return Ok(col);
        }
    }
    Ok(none(py))
}

/// `get_header_index` (:69-75): one empty row is left after the filters.
#[pyfunction]
fn xlsx_metadata_get_header_index(metadata: Bound<'_, PyAny>) -> PyResult<usize> {
    let count = metadata.getattr("applied_filters_map")?.len()?;
    Ok(if count > 0 { count + 1 } else { 0 })
}

/// `get_first_row_index` / `get_last_row_index` (:77-81).
#[pyfunction]
fn xlsx_metadata_get_row_index<'py>(metadata: Bound<'py, PyAny>, which: &str) -> R<'py> {
    let py = metadata.py();
    let rows = metadata.getattr("row_map")?;
    if !rows.is_truthy()? {
        return o(py, 0);
    }
    py.module("builtins")?
        .getattr(which)?
        .call1((rows.call_method0("keys")?,))
}

// ---- XLSXStyleBuilder (:84-440) ------------------------------------------------------------------

/// `__init__` (:109-139).
#[pyfunction]
fn xlsx_builder_init<'py>(
    this: Bound<'py, PyAny>,
    metadata: Bound<'py, PyAny>,
    default_styling: Bound<'py, PyAny>,
) -> PyResult<()> {
    let py = this.py();
    this.setattr("metadata", &metadata)?;
    let index = PyDict::new(py);
    for (idx, col) in items(&metadata.getattr("column_map")?)? {
        let fieldname = get(&col, "fieldname")?;
        if fieldname.is_truthy()? {
            index.set_item(fieldname, idx)?;
        }
    }
    this.setattr("field_index_map", index)?;
    let result = PyDict::new(py);
    this.setattr("styles", PyList::empty(py))?;
    for name in ["column_styles", "row_styles", "cell_styles"] {
        this.setattr(name, PyDict::new(py))?;
    }
    for name in ["styles", "column_styles", "row_styles", "cell_styles"] {
        result.set_item(name, this.getattr(name)?)?;
    }
    this.setattr("result", result)?;
    this.setattr("header_index", metadata.call_method0("get_header_index")?)?;
    let first = metadata.call_method0("get_first_row_index")?;
    this.setattr("first_row_index", &first)?;
    this.setattr(
        "last_row_index",
        metadata.call_method0("get_last_row_index")?,
    )?;
    let row = metadata.getattr("row_map")?.call_method1("get", (first,))?;
    this.setattr("row_is_dict", row.is_instance_of::<PyDict>())?;
    this.call_method0("_register_common_styles")?;
    if default_styling.is_truthy()? {
        this.call_method0("apply_default_styles")?;
    }
    Ok(())
}

/// `_register_common_styles` (:142-143).
#[pyfunction]
fn xlsx_builder_register_common_styles(this: Bound<'_, PyAny>) -> PyResult<()> {
    let py = this.py();
    let bold = style(py, &[("bold", o(py, true)?)])?;
    this.setattr(
        "bold_style_id",
        this.call_method1("register_style", (bold,))?,
    )
}

/// `register_style` (:145-157).
#[pyfunction]
fn xlsx_builder_register_style<'py>(
    this: Bound<'py, PyAny>,
    style: Bound<'py, PyAny>,
) -> PyResult<usize> {
    let py = this.py();
    if !style.is_truthy()? {
        let msg = tr(py, "Cannot register an empty XLSX style")?;
        return Err(throw(py, &msg, None, None));
    }
    let styles = this.getattr("styles")?;
    let id = styles.len()?;
    styles.call_method1("append", (style,))?;
    Ok(id)
}

/// `style_column`, `style_row` and `style_cell` (:160-207): one more style of that place, the last
/// one winning.
#[pyfunction]
fn xlsx_builder_add<'py>(
    this: Bound<'py, PyAny>,
    kind: &str,
    key: Bound<'py, PyAny>,
    style_id: Bound<'py, PyAny>,
) -> R<'py> {
    let ids = this.getattr(kind)?;
    if !ids.contains(&key)? {
        ids.set_item(&key, PyList::empty(this.py()))?;
    }
    ids.get_item(key)?.call_method1("append", (style_id,))?;
    Ok(this)
}

/// `apply_default_styles` (:210-234).
#[pyfunction]
fn xlsx_builder_apply_default_styles<'py>(
    this: Bound<'py, PyAny>,
    currency_formatting: Bound<'py, PyAny>,
) -> R<'py> {
    let metadata = this.getattr("metadata")?;
    this.call_method0("style_header")?;
    for (flag, step) in [
        ("applied_filters_map", "style_filters"),
        ("has_total_row", "style_total_row"),
        ("has_indentation", "apply_indentations"),
    ] {
        if metadata.getattr(flag)?.is_truthy()? {
            this.call_method0(step)?;
        }
    }
    this.call_method1("apply_default_fieldtype_formats", (currency_formatting,))?;
    Ok(this)
}

/// `style_header` (:236-251).
#[pyfunction]
fn xlsx_builder_style_header(this: Bound<'_, PyAny>) -> R<'_> {
    let py = this.py();
    let header = this.getattr("header_index")?;
    this.call_method1("style_row", (&header, this.getattr("bold_style_id")?))?;
    let align = |side: &str| -> R<'_> {
        this.call_method1("register_style", (style(py, &[("align", s(py, side))])?,))
    };
    let (right, left) = (align("right")?, align("left")?);
    let right_types = this.getattr("RIGHT_ALIGN_FIELDTYPES")?;
    for (idx, col) in items(&this.getattr("metadata")?.getattr("column_map")?)? {
        let id = if right_types.contains(get(&col, "fieldtype")?)? {
            &right
        } else {
            &left
        };
        this.call_method1("style_cell", (&header, idx, id))?;
    }
    Ok(this)
}

/// `style_filters` (:253-257): the label column only.
#[pyfunction]
fn xlsx_builder_style_filters(this: Bound<'_, PyAny>) -> R<'_> {
    let rows = this.getattr("metadata")?.getattr("applied_filters_map")?;
    for row_idx in rows.call_method0("keys")?.try_iter()? {
        this.call_method1("style_cell", (row_idx?, 0, this.getattr("bold_style_id")?))?;
    }
    Ok(this)
}

/// The rows of `metadata.row_map`, without the total row when there is one.
fn body_rows<'py>(
    this: &Bound<'py, PyAny>,
) -> PyResult<Vec<(Bound<'py, PyAny>, Bound<'py, PyAny>)>> {
    let metadata = this.getattr("metadata")?;
    let mut rows = items(&metadata.getattr("row_map")?)?;
    if metadata.getattr("has_total_row")?.is_truthy()? {
        let last = this.getattr("last_row_index")?;
        let mut kept = Vec::with_capacity(rows.len());
        for (idx, row) in rows {
            if !idx.eq(&last)? {
                kept.push((idx, row));
            }
        }
        rows = kept;
    }
    Ok(rows)
}

/// `apply_indentations` (:259-279).
#[pyfunction]
fn xlsx_builder_apply_indentations<'py>(
    this: Bound<'py, PyAny>,
    col_idx: Bound<'py, PyAny>,
    field: Bound<'py, PyAny>,
    pt: Bound<'py, PyAny>,
) -> R<'py> {
    let py = this.py();
    if !this.getattr("row_is_dict")?.is_truthy()? {
        return Ok(this);
    }
    let known = PyDict::new(py);
    let style_cell = this.getattr("style_cell")?;
    for (row_idx, row) in body_rows(&this)? {
        let indent = row.call_method1("get", (&field,))?;
        if !indent.is_truthy()? {
            continue;
        }
        let indent = sibling(py, "cint")?.call1((indent,))?;
        let id = cached(&known, indent.clone(), || {
            let one = style(
                py,
                &[("align", s(py, "left")), ("indent", indent.mul(&pt)?)],
            )?;
            this.call_method1("register_style", (one,))
        })?;
        style_cell.call1((row_idx, &col_idx, id))?;
    }
    Ok(this)
}

/// `apply_default_fieldtype_formats` (:284-302): each style is registered, used or not.
#[pyfunction]
fn xlsx_builder_apply_default_fieldtype_formats<'py>(
    this: Bound<'py, PyAny>,
    currency_formatting: Bound<'py, PyAny>,
) -> R<'py> {
    let py = this.py();
    let formats = PyDict::new(py);
    for fieldtype in ["Float", "Percent"] {
        let format = this.call_method1("get_number_format", (fieldtype,))?;
        let one = style(py, &[("num_format", format)])?;
        formats.set_item(fieldtype, this.call_method1("register_style", (one,))?)?;
    }
    for (fieldtype, getter) in [
        ("Date", "get_date_format"),
        ("Time", "get_time_format"),
        ("Datetime", "get_datetime_format"),
    ] {
        let format = this.call_method0(getter)?;
        let one = style(py, &[("num_format", format), ("align", s(py, "right"))])?;
        formats.set_item(fieldtype, this.call_method1("register_style", (one,))?)?;
    }
    for (idx, col) in items(&this.getattr("metadata")?.getattr("column_map")?)? {
        if let Some(id) = formats.get_item(get(&col, "fieldtype")?)? {
            this.call_method1("style_column", (idx, id))?;
        }
    }
    if currency_formatting.is_truthy()? {
        this.call_method0("apply_currency_fieldtype_formats")?;
    }
    Ok(this)
}

/// `apply_currency_fieldtype_formats` (:304-366): each Currency cell in the currency its field's
/// options name, in the row or through a link of the row, else in the site's.
#[pyfunction]
fn xlsx_builder_apply_currency_fieldtype_formats(this: Bound<'_, PyAny>) -> R<'_> {
    let py = this.py();
    let mut columns = Vec::new();
    for (idx, col) in items(&this.getattr("metadata")?.getattr("column_map")?)? {
        if get(&col, "fieldtype")?.eq("Currency")? {
            columns.push((idx, get(&col, "options")?));
        }
    }
    if columns.is_empty() {
        return Ok(this);
    }
    let db = db(py)?;
    let default = db.call_method1("get_default", ("currency",))?;
    let row_is_dict = this.getattr("row_is_dict")?.is_truthy()?;
    let index = this.getattr("field_index_map")?;
    let style_cell = this.getattr("style_cell")?;
    let row_value = |row: &Bound<'_, PyAny>, field: Bound<'_, PyAny>| -> PyResult<Py<PyAny>> {
        if row_is_dict {
            return Ok(row.call_method1("get", (field,))?.unbind());
        }
        let idx = index.call_method1("get", (field,))?;
        if idx.is_none() {
            return Ok(py.None());
        }
        Ok(row.get_item(idx)?.unbind())
    };
    let (values, styles, parsed) = (PyDict::new(py), PyDict::new(py), PyDict::new(py));
    for (row_idx, row) in body_rows(&this)? {
        for (col_idx, options) in &columns {
            let mut currency = none(py);
            if options.is_truthy()? {
                if !options.contains(":")? {
                    currency = row_value(&row, options.clone())?.into_bound(py);
                } else {
                    let parts = cached(&parsed, options.clone(), || {
                        options.call_method1("split", (":",))
                    })?;
                    if parts.len()? == 3 {
                        let link = row_value(&row, parts.get_item(1)?)?.into_bound(py);
                        if link.is_truthy()? {
                            let args =
                                PyTuple::new(py, [parts.get_item(0)?, link, parts.get_item(2)?])?;
                            currency = cached(&values, args.clone().into_any(), || {
                                db.call_method1("get_value", args)
                            })?;
                        }
                    }
                }
            }
            if !currency.is_truthy()? {
                currency = default.clone();
            }
            let id = cached(&styles, currency.clone(), || {
                let format = this.call_method1("get_number_format", ("Currency", currency))?;
                this.call_method1("register_style", (style(py, &[("num_format", format)])?,))
            })?;
            style_cell.call1((&row_idx, col_idx, id))?;
        }
    }
    Ok(this)
}

/// `_get_currency_symbol_info` (:368-375).
#[pyfunction]
fn xlsx_currency_symbol_info<'py>(
    py: Python<'py>,
    currency: Bound<'py, PyAny>,
) -> PyResult<(Bound<'py, PyAny>, bool)> {
    let db = db(py)?;
    if !currency.is_truthy()? {
        return Ok((s(py, ""), false));
    }
    let hide = db.call_method1("get_default", ("hide_currency_symbol",))?;
    if hide.eq("1")? || hide.eq("Yes")? {
        return Ok((s(py, ""), false));
    }
    let fields = PyList::new(py, ["symbol", "symbol_on_right"])?;
    let info = db.call_method1("get_value", ("Currency", &currency, fields))?;
    if !info.is_truthy()? {
        return Ok((currency, false));
    }
    let (symbol, on_right): (Bound<'py, PyAny>, Bound<'py, PyAny>) =
        (info.get_item(0)?, info.get_item(1)?);
    let on_right = on_right.is_truthy()?;
    Ok((
        if symbol.is_truthy()? {
            symbol
        } else {
            currency
        },
        on_right,
    ))
}

/// `_build_currency_format` (:377-389).
#[pyfunction]
fn xlsx_build_currency_format<'py>(
    py: Python<'py>,
    format_string: Bound<'py, PyAny>,
    currency_symbol: Bound<'py, PyAny>,
    symbol_on_right: Bound<'py, PyAny>,
) -> R<'py> {
    if !currency_symbol.is_truthy()? {
        return Ok(format_string);
    }
    let (f, c) = (pystr(&format_string)?, pystr(&currency_symbol)?);
    Ok(s(
        py,
        &if symbol_on_right.is_truthy()? {
            format!("{f}\" {c}\";-{f}\" {c}\"")
        } else {
            format!("\"{c} \"{f};\"{c} \"-{f}")
        },
    ))
}

/// `get_number_format` (:392-418).
#[pyfunction]
fn xlsx_get_number_format<'py>(
    py: Python<'py>,
    fieldtype: Bound<'py, PyAny>,
    currency: Bound<'py, PyAny>,
) -> R<'py> {
    let format = mattr(py, "frappe.locale", "get_number_format")?.call0()?;
    let thousands = format.getattr("thousands_separator")?;
    let precision = format.getattr("precision")?;
    let builder = builder(py)?;
    let number = |precision: Bound<'py, PyAny>| -> R<'py> {
        builder.call_method1("_build_number_format", (&thousands, precision))
    };
    if fieldtype.eq("Currency")? {
        let own = sibling(py, "get_currency_precision")?.call0()?;
        let text = number(if own.is_none() { precision } else { own })?;
        let info = builder.call_method1("_get_currency_symbol_info", (currency,))?;
        return builder.call_method1(
            "_build_currency_format",
            (text, info.get_item(0)?, info.get_item(1)?),
        );
    }
    let percent = fieldtype.eq("Percent")?;
    if percent || fieldtype.eq("Float")? {
        let set = db(py)?.call_method1("get_default", ("float_precision",))?;
        let set = sibling(py, "cint")?.call1((set,))?;
        let text = number(if set.is_truthy()? { set } else { precision })?;
        if !percent {
            return Ok(text);
        }
        return Ok(s(py, &format!("{}\"%\" ", pystr(&text)?)));
    }
    Ok(s(py, "General"))
}

/// `_build_number_format` (:420-428): Excel reads only "." as the decimal separator.
#[pyfunction]
fn xlsx_build_number_format(
    py: Python<'_>,
    thousands_sep: Bound<'_, PyAny>,
    precision: i64,
) -> PyResult<String> {
    let whole = if thousands_sep.is_truthy()? {
        "#,##0"
    } else {
        "#0"
    };
    Ok(if precision > 0 {
        num::push_zeros(format!("{whole}."), precision as usize).map_err(|e| raise(py, e))?
    } else {
        whole.to_owned()
    })
}

/// `get_datetime_format` (:438-440).
#[pyfunction]
fn xlsx_get_datetime_format(py: Python<'_>) -> R<'_> {
    let builder = builder(py)?;
    let date = builder.call_method0("get_date_format")?;
    let time = builder.call_method0("get_time_format")?;
    Ok(s(py, &format!("{} {}", pystr(&date)?, pystr(&time)?)))
}

/// `get_default_xlsx_styles` (:443-478).
#[pyfunction]
fn xlsx_get_default_styles<'py>(
    py: Python<'py>,
    columns: Bound<'py, PyAny>,
    data: Bound<'py, PyAny>,
    applied_filters: Bound<'py, PyAny>,
    has_total_row: Bound<'py, PyAny>,
    has_indentation: Bound<'py, PyAny>,
    currency_formatting: Bound<'py, PyAny>,
) -> R<'py> {
    let numbered = |rows: &Bound<'py, PyAny>, start: usize| -> R<'py> {
        let map = PyDict::new(py);
        for (n, row) in rows.try_iter()?.enumerate() {
            map.set_item(n + start, row?)?;
        }
        Ok(map.into_any())
    };
    let filters = if applied_filters.is_truthy()? {
        applied_filters
    } else {
        PyList::empty(py).into_any()
    };
    let header = match filters.len()? {
        0 => 0,
        n => n + 1,
    };
    let filter_map = numbered(&filters, 0)?;
    let column_map = numbered(&columns, 0)?;
    let row_map = numbered(&data, header + 1)?;
    let metadata = sibling(py, "XLSXMetadata")?.call(
        (),
        Some(&kw(
            py,
            &[
                ("column_map", column_map),
                ("row_map", row_map),
                ("applied_filters_map", filter_map),
                ("has_total_row", has_total_row),
                ("has_indentation", has_indentation),
            ],
        )?),
    )?;
    builder(py)?
        .call(
            (metadata,),
            Some(&kw(py, &[("default_styling", o(py, false)?)])?),
        )?
        .call_method1("apply_default_styles", (currency_formatting,))?
        .getattr("result")
}

// ---- make_xlsx (:482-636) ------------------------------------------------------------------------

/// `resolve_style_ids` (:538-546): one style as it is, several merged in order.
fn resolve<'py>(registry: &Bound<'py, PyAny>, ids: &Bound<'py, PyAny>) -> R<'py> {
    if ids.len()? == 1 {
        return registry.get_item(ids.get_item(0)?);
    }
    let merged = PyDict::new(registry.py()).into_any();
    for id in ids.try_iter()? {
        merged.call_method1("update", (registry.get_item(id?)?,))?;
    }
    Ok(merged)
}

/// `{k: tuple(v) for k, v in (styles.get(key) or {}).items() if v}` (:525-526).
fn style_ids<'py>(styles: &Bound<'py, PyAny>, key: &str) -> PyResult<Bound<'py, PyDict>> {
    let py = styles.py();
    let out = PyDict::new(py);
    let kept = get(styles, key)?;
    if kept.is_truthy()? {
        for (k, v) in items(&kept)? {
            if v.is_truthy()? {
                out.set_item(
                    k,
                    v.try_iter()?
                        .collect::<PyResult<Vec<_>>>()
                        .and_then(|ids| PyTuple::new(py, ids))?,
                )?;
            }
        }
    }
    Ok(out)
}

/// The characters `ILLEGAL_CHARACTERS_RE` (:23-25) matches that valid Unicode text can hold.
fn is_illegal(c: char) -> bool {
    matches!(c, '\0'..='\u{8}' | '\u{b}'..='\u{c}' | '\u{e}'..='\u{1f}' | '\u{feff}' | '\u{fffe}' | '\u{ffff}')
}

/// The text a cell gets (:606-613), and whether a reader would take it for a formula.
fn cell_text<'py>(
    value: Bound<'py, PyAny>,
    clean_html: bool,
) -> PyResult<(Bound<'py, PyAny>, bool)> {
    let py = value.py();
    let mut value = value;
    if clean_html {
        value = sibling(py, "handle_html")?.call1((value,))?;
    }
    let plain = value
        .cast::<PyString>()
        .ok()
        .and_then(|t| t.to_str().ok().map(|t| !t.contains(is_illegal)));
    if plain != Some(true) {
        let illegal = sibling(py, "ILLEGAL_CHARACTERS_RE")?;
        if illegal.call_method1("search", (&value,))?.is_truthy()? {
            value = illegal.call_method1("sub", ("", &value))?;
        }
    }
    let formula = value
        .call_method1("startswith", (sibling(py, "FORMULA_TRIGGER_CHARS")?,))?
        .is_truthy()?;
    Ok((value, formula))
}

/// `make_xlsx` (:482-636).
#[pyfunction]
fn xlsx_make_xlsx<'py>(
    py: Python<'py>,
    data: Bound<'py, PyAny>,
    sheet_name: Bound<'py, PyAny>,
    wb: Bound<'py, PyAny>,
    column_widths: Bound<'py, PyAny>,
    styles: Bound<'py, PyAny>,
) -> R<'py> {
    let styles = if styles.is_truthy()? {
        styles
    } else {
        PyDict::new(py).into_any()
    };
    let builder = builder(py)?;
    let mut file = None;
    let wb = if wb.is_none() {
        let buffer = mattr(py, "io", "BytesIO")?.call0()?;
        let options = PyDict::new(py);
        options.set_item("constant_memory", true)?;
        if !styles.is_truthy()? {
            options.set_item(
                "default_date_format",
                builder.call_method0("get_datetime_format")?,
            )?;
        }
        let made = mattr(py, "xlsxwriter", "Workbook")?.call1((&buffer, options))?;
        file = Some(buffer);
        made
    } else {
        wb
    };
    let name = sibling(py, "get_sanitized_sheet_name")?.call1((&sheet_name,))?;
    let ws = wb.call_method1("add_worksheet", (name,))?;

    let registry = get(&styles, "styles")?;
    let registry = if registry.is_truthy()? {
        registry
    } else {
        PyList::empty(py).into_any()
    };
    let col_ids = style_ids(&styles, "column_styles")?;
    let row_ids = style_ids(&styles, "row_styles")?;
    let cell_ids = style_ids(&styles, "cell_styles")?;
    if col_ids.is_empty() && row_ids.is_empty() && cell_ids.is_empty() {
        let bold = wb.call_method1("add_format", (style(py, &[("bold", o(py, true)?)])?,))?;
        ws.call_method("set_row", (0,), Some(&kw(py, &[("cell_format", bold)])?))?;
    }

    let formats = PyDict::new(py);
    let get_format = |ids: Bound<'py, PyAny>| -> R<'py> {
        cached(&formats, ids.clone(), || {
            wb.call_method1("add_format", (resolve(&registry, &ids)?,))
        })
    };
    // Times need an explicit number format, or Excel shows a fraction of a day.
    let time_format = builder.call_method0("get_time_format")?;
    let time_formats = PyDict::new(py);

    if column_widths.is_truthy()? {
        for (i, width) in column_widths.try_iter()?.enumerate() {
            let width = width?;
            if width.is_truthy()? {
                ws.call_method1("set_column", (i, i, width))?;
            }
        }
    }
    for (col, ids) in col_ids.iter() {
        let format = kw(py, &[("cell_format", get_format(ids)?)])?;
        ws.call_method("set_column", (&col, &col), Some(&format))?;
    }
    // Sorted: constant_memory mode writes rows in order.
    let rows = py
        .module("builtins")?
        .getattr("sorted")?
        .call1((row_ids.call_method0("items")?,))?;
    for pair in rows.try_iter()? {
        let (row, ids): (Bound<'py, PyAny>, Bound<'py, PyAny>) = pair?.extract()?;
        let format = kw(py, &[("cell_format", get_format(ids)?)])?;
        ws.call_method("set_row", (row,), Some(&format))?;
    }

    let empty = PyTuple::empty(py).into_any();
    let ids_of = |map: &Bound<'py, PyDict>, key: &Bound<'py, PyAny>| -> R<'py> {
        Ok(map.get_item(key)?.unwrap_or_else(|| empty.clone()))
    };
    // Column, then row, then cell: the later one wins.
    let cell_formats = PyDict::new(py);
    for (pos, own) in cell_ids.iter() {
        let (row, col): (Bound<'py, PyAny>, Bound<'py, PyAny>) = pos.extract()?;
        let ids = ids_of(&col_ids, &col)?
            .add(ids_of(&row_ids, &row)?)?
            .add(own)?;
        cell_formats.set_item(pos, get_format(ids)?)?;
    }
    for (row, of_row) in row_ids.iter() {
        for (col, of_col) in col_ids.iter() {
            let pos = PyTuple::new(py, [row.clone(), col])?;
            if !cell_formats.contains(&pos)? {
                cell_formats.set_item(pos, get_format(of_col.add(&of_row)?)?)?;
            }
        }
    }

    let clean_html = !(sheet_name.eq("Data Import Template")? || sheet_name.eq("Data Export")?);
    let write = ws.getattr("write")?;
    let write_string = ws.getattr("write_string")?;
    for (r, row) in data.try_iter()?.enumerate() {
        for (c, value) in row?.try_iter()?.enumerate() {
            let mut value = value?;
            let mut formula = false;
            if value.is_instance_of::<PyString>() {
                (value, formula) = cell_text(value, clean_html)?;
            }
            let mut format = if cell_formats.is_empty() {
                None
            } else {
                cell_formats.get_item((r, c))?
            };
            let duration = value.is_instance_of::<PyDelta>();
            if duration || value.is_instance_of::<PyTime>() {
                let ids = ids_of(&col_ids, &o(py, c)?)?
                    .add(ids_of(&row_ids, &o(py, r)?)?)?
                    .add(ids_of(&cell_ids, &PyTuple::new(py, [r, c])?.into_any())?)?;
                let number = if duration {
                    s(py, "[h]:mm:ss")
                } else {
                    time_format.clone()
                };
                let key = PyTuple::new(py, [ids.clone(), number.clone()])?.into_any();
                format = Some(cached(&time_formats, key, || {
                    let own = mattr(py, "builtins", "dict")?.call1((resolve(&registry, &ids)?,))?;
                    own.call_method1("setdefault", ("num_format", number))?;
                    wb.call_method1("add_format", (own,))
                })?);
            }
            let format = format.unwrap_or_else(|| none(py));
            if formula {
                // Literal text, so the cell is not parsed as a formula.
                write_string.call1((r, c, value, format))?;
            } else {
                write.call1((r, c, value, format))?;
            }
        }
    }
    let Some(file) = file else {
        return Ok(none(py));
    };
    wb.call_method0("close")?;
    file.call_method1("seek", (0,))?;
    Ok(file)
}

// ---- Utilities (:640-693) ------------------------------------------------------------------------

/// `get_sanitized_sheet_name` (:640-641).
#[pyfunction]
fn xlsx_get_sanitized_sheet_name<'py>(py: Python<'py>, name: Bound<'py, PyAny>) -> R<'py> {
    let length: isize = sibling(py, "MAX_SHEET_NAME_LENGTH")?.extract()?;
    sibling(py, "INVALID_SHEET_NAME_RE")?
        .call_method1("sub", (" ", name))?
        .get_item(PySlice::new(py, 0, length, 1))
}

/// `handle_html` (:644-657): the text of a cell that holds tags; what cannot be parsed is kept.
#[pyfunction]
fn xlsx_handle_html<'py>(py: Python<'py>, data: Bound<'py, PyAny>) -> R<'py> {
    if !data.contains("<")? || !data.contains(">")? {
        return Ok(data);
    }
    let html = sibling(py, "unescape_html")?.call1((&data,))?;
    let text = sibling(py, "html2text")?.call(
        (html,),
        Some(&kw(
            py,
            &[("strip_links", o(py, true)?), ("wrap", o(py, false)?)],
        )?),
    );
    let text = match text {
        Ok(t) => t,
        Err(e) if crate::may_swallow(py, &e) => return Ok(data),
        Err(e) => return Err(e),
    };
    text.call_method1("replace", ("  \n", ", "))?
        .call_method1("replace", ("\n", " "))?
        .call_method1("replace", ("# ", ", "))
}

/// `read_xlsx_file_from_attached_file` (:660-680). By `file_url` it reads any File for any caller,
/// as in stock: its callers are server code.
#[pyfunction]
fn xlsx_read_xlsx<'py>(
    py: Python<'py>,
    file_url: Bound<'py, PyAny>,
    fcontent: Bound<'py, PyAny>,
    filepath: Bound<'py, PyAny>,
    read_only: Bound<'py, PyAny>,
) -> R<'py> {
    let source = if file_url.is_truthy()? {
        let filters = kw(py, &[("file_url", file_url)])?;
        frappe(py)?
            .getattr("get_doc")?
            .call1(("File", filters))?
            .call_method0("get_full_path")?
    } else if fcontent.is_truthy()? {
        mattr(py, "io", "BytesIO")?.call1((fcontent,))?
    } else if filepath.is_truthy()? {
        filepath
    } else {
        return Ok(none(py));
    };
    let book = mattr(py, "openpyxl", "load_workbook")?.call(
        (),
        Some(&kw(
            py,
            &[
                ("filename", source),
                ("data_only", o(py, true)?),
                ("read_only", read_only.clone()),
            ],
        )?),
    )?;
    let rows = PyList::empty(py);
    for row in book
        .getattr("active")?
        .call_method0("iter_rows")?
        .try_iter()?
    {
        let cells = PyList::empty(py);
        for cell in row?.try_iter()? {
            cells.append(cell?.getattr("value")?)?;
        }
        rows.append(cells)?;
    }
    if read_only.is_truthy()? {
        book.call_method0("close")?;
    }
    Ok(rows.into_any())
}

/// `read_xls_file_from_attached_file` (:683-687): the first sheet.
#[pyfunction]
fn xlsx_read_xls<'py>(py: Python<'py>, content: Bound<'py, PyAny>) -> R<'py> {
    let book = mattr(py, "xlrd", "open_workbook")?
        .call((), Some(&kw(py, &[("file_contents", content)])?))?;
    let sheet = book.call_method0("sheets")?.get_item(0)?;
    let count: usize = sheet.getattr("nrows")?.extract()?;
    let rows = PyList::empty(py);
    for i in 0..count {
        rows.append(sheet.call_method1("row_values", (i,))?)?;
    }
    Ok(rows.into_any())
}

/// `build_xlsx_response` (:690-693).
#[pyfunction]
fn xlsx_build_response<'py>(
    py: Python<'py>,
    data: Bound<'py, PyAny>,
    filename: Bound<'py, PyAny>,
    styles: Bound<'py, PyAny>,
) -> PyResult<()> {
    let file = mattr(py, "frappe.utils.xlsxutils", "make_xlsx")?
        .call((data, &filename), Some(&kw(py, &[("styles", styles)])?))?;
    let content = file.call_method0("getvalue")?;
    mattr(py, "frappe.desk.utils", "provide_binary_file")?.call1((filename, "xlsx", content))?;
    Ok(())
}

// ---- helpers of other modules --------------------------------------------------------------------

/// `unescape_html` (frappe:frappe/utils/html_utils.py:257-260).
#[pyfunction]
fn html_unescape_html<'py>(py: Python<'py>, value: Bound<'py, PyAny>) -> R<'py> {
    mattr(py, "html", "unescape")?.call1((value,))
}

const URL_PREFIXES: [&str; 3] = ["http://", "https://", "/api/method/"];

fn has_url_prefix(path: &str) -> bool {
    URL_PREFIXES.iter().any(|p| path.starts_with(p))
}

/// `is_safe_path` (frappe:frappe/utils/file_manager.py:440-449): a URL, or a path inside the site.
#[pyfunction]
fn file_is_safe_path<'py>(py: Python<'py>, path: Bound<'py, PyAny>) -> PyResult<bool> {
    if has_url_prefix(&pystr(&path)?) {
        return Ok(true);
    }
    let os_path = mattr(py, "os", "path")?;
    let base = frappe(py)?.getattr("get_site_path")?.call0()?;
    let path = os_path.call_method1("abspath", (path,))?;
    let base = os_path.call_method1("abspath", (base,))?;
    let shared = os_path.call_method1("commonpath", ((&base, path),))?;
    base.eq(shared)
}

/// `File.is_remote_file` (frappe:frappe/core/doctype/file/file.py:88-92).
#[pyfunction]
fn file_is_remote_file(doc: Bound<'_, PyAny>) -> PyResult<bool> {
    let url = doc.getattr("file_url")?;
    if url.is_truthy()? {
        return Ok(has_url_prefix(&pystr(&url)?));
    }
    Ok(!doc.getattr("content")?.is_truthy()?)
}

/// `File.get_full_path` (file.py:842-875): the file on disk, never outside the site's folder.
#[pyfunction]
fn file_get_full_path(doc: Bound<'_, PyAny>) -> R<'_> {
    let py = doc.py();
    const FILE: &str = "frappe.core.doctype.file.file";
    let url = doc.getattr("file_url")?;
    let file_name = doc.getattr("file_name")?;
    let path = if url.is_truthy()? { &url } else { &file_name };
    let site = pystr(&mattr(py, FILE, "get_url")?.call0()?)?;
    if path.is_none() {
        // `"/files/" in None`
        path.contains("/files/")?;
    }
    let mut path = pystr(path)?;
    if path.contains("/files/") && path.starts_with(&site) {
        path = path
            .split_once(&site)
            .map(|p| p.1.to_owned())
            .unwrap_or(path);
    }
    if !path.contains('/') {
        path = if doc.getattr("is_private")?.is_truthy()? {
            format!("/private/files/{path}")
        } else {
            format!("/files/{path}")
        };
    }
    let under = |rest: &str| PyTuple::new(py, rest.split('/').collect::<Vec<_>>());
    let get_files_path = mattr(py, FILE, "get_files_path")?;
    let path = if let Some(rest) = path.strip_prefix("/private/files/") {
        get_files_path.call(under(rest)?, Some(&kw(py, &[("is_private", o(py, 1)?)])?))?
    } else if let Some(rest) = path.strip_prefix("/files/") {
        get_files_path.call1(under(rest)?)?
    } else {
        if !has_url_prefix(&path) && !url.is_truthy()? {
            let msg = tr(py, "There is some problem with the file url: {0}")?
                .call_method1("format", (path,))?;
            return Err(throw(py, &msg, None, None));
        }
        s(py, &path)
    };
    if !mattr(py, FILE, "is_safe_path")?
        .call1((&path,))?
        .is_truthy()?
    {
        let msg = tr(py, "Cannot access file path {0}")?.call_method1("format", (path,))?;
        return Err(throw(py, &msg, None, None));
    }
    let sep = mattr(py, "os", "path")?.getattr("sep")?;
    if file_name.contains(&sep)? {
        let msg = tr(py, "File name cannot have {0}")?.call_method1("format", (sep,))?;
        return Err(throw(py, &msg, None, None));
    }
    Ok(path)
}

pub(crate) fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(xlsx_metadata_get_column, m)?)?;
    m.add_function(wrap_pyfunction!(xlsx_metadata_get_header_index, m)?)?;
    m.add_function(wrap_pyfunction!(xlsx_metadata_get_row_index, m)?)?;
    m.add_function(wrap_pyfunction!(xlsx_builder_init, m)?)?;
    m.add_function(wrap_pyfunction!(xlsx_builder_register_common_styles, m)?)?;
    m.add_function(wrap_pyfunction!(xlsx_builder_register_style, m)?)?;
    m.add_function(wrap_pyfunction!(xlsx_builder_add, m)?)?;
    m.add_function(wrap_pyfunction!(xlsx_builder_apply_default_styles, m)?)?;
    m.add_function(wrap_pyfunction!(xlsx_builder_style_header, m)?)?;
    m.add_function(wrap_pyfunction!(xlsx_builder_style_filters, m)?)?;
    m.add_function(wrap_pyfunction!(xlsx_builder_apply_indentations, m)?)?;
    m.add_function(wrap_pyfunction!(
        xlsx_builder_apply_default_fieldtype_formats,
        m
    )?)?;
    m.add_function(wrap_pyfunction!(
        xlsx_builder_apply_currency_fieldtype_formats,
        m
    )?)?;
    m.add_function(wrap_pyfunction!(xlsx_currency_symbol_info, m)?)?;
    m.add_function(wrap_pyfunction!(xlsx_build_currency_format, m)?)?;
    m.add_function(wrap_pyfunction!(xlsx_get_number_format, m)?)?;
    m.add_function(wrap_pyfunction!(xlsx_build_number_format, m)?)?;
    m.add_function(wrap_pyfunction!(xlsx_get_datetime_format, m)?)?;
    m.add_function(wrap_pyfunction!(xlsx_get_default_styles, m)?)?;
    m.add_function(wrap_pyfunction!(xlsx_make_xlsx, m)?)?;
    m.add_function(wrap_pyfunction!(xlsx_get_sanitized_sheet_name, m)?)?;
    m.add_function(wrap_pyfunction!(xlsx_handle_html, m)?)?;
    m.add_function(wrap_pyfunction!(xlsx_read_xlsx, m)?)?;
    m.add_function(wrap_pyfunction!(xlsx_read_xls, m)?)?;
    m.add_function(wrap_pyfunction!(xlsx_build_response, m)?)?;
    m.add_function(wrap_pyfunction!(html_unescape_html, m)?)?;
    m.add_function(wrap_pyfunction!(file_is_safe_path, m)?)?;
    m.add_function(wrap_pyfunction!(file_is_remote_file, m)?)?;
    m.add_function(wrap_pyfunction!(file_get_full_path, m)?)?;
    Ok(())
}
