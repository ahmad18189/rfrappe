//! BOT-03 batch 1b: `format_value` (frappe:frappe/utils/formatters.py:26-153), the display form of
//! a stored value by its field, and the four helpers of `frappe.utils.data` and `frappe.locale` it
//! and the spreadsheet writer need. A function stock calls by its module-level name is looked up
//! on the Python module.

use crate::desk_assign::{db, mattr, none, o};
use crate::imports::Modules;
use crate::model::{get_field_currency, get_field_precision};
use crate::utils::{cstr_obj, frappe, kw, pystr, s, tr, R};
use pyo3::exceptions::PyStopIteration;
use pyo3::prelude::*;
use pyo3::types::{PyDate, PyDateTime, PyDelta, PyDict, PyFloat, PyInt, PyList, PyString};

const FORMATTERS: &str = "frappe.utils.formatters";

fn sibling<'py>(py: Python<'py>, name: &str) -> R<'py> {
    mattr(py, FORMATTERS, name)
}

/// The fieldtype of a value that comes without its field (:37-51).
fn guessed_fieldtype(value: &Bound<'_, PyAny>) -> &'static str {
    if value.is_instance_of::<PyDateTime>() {
        "Datetime"
    } else if value.is_instance_of::<PyDate>() {
        "Date"
    } else if value.is_instance_of::<PyDelta>() {
        "Time"
    } else if value.is_instance_of::<PyInt>() {
        "Int"
    } else if value.is_instance_of::<PyFloat>() {
        "Float"
    } else {
        "Data"
    }
}

/// `format_value` (:26-153).
#[pyfunction]
fn formatters_format_value<'py>(
    py: Python<'py>,
    value: Bound<'py, PyAny>,
    df: Bound<'py, PyAny>,
    doc: Bound<'py, PyAny>,
    currency: Bound<'py, PyAny>,
    translated: Bound<'py, PyAny>,
    format: Bound<'py, PyAny>,
) -> R<'py> {
    let f = frappe(py)?;
    let dict = f.getattr("_dict")?;
    let df = if df.is_instance_of::<PyString>() {
        dict.call((), Some(&kw(py, &[("fieldtype", df)])?))?
    } else if !df.is_truthy()? {
        let guessed = s(py, guessed_fieldtype(&value));
        dict.call((), Some(&kw(py, &[("fieldtype", guessed)])?))?
    } else if df.is_instance_of::<PyDict>() {
        dict.call1((df,))?
    } else {
        df
    };
    let value = if value.is_none() {
        s(py, "")
    } else if translated.is_truthy()? {
        tr(py, &value)?
    } else {
        value
    };
    if !df.is_truthy()? {
        return Ok(value);
    }

    let fieldtype = df.call_method1("get", ("fieldtype",))?;
    let fieldtype = if fieldtype.is_instance_of::<PyString>() {
        pystr(&fieldtype)?
    } else {
        String::new()
    };
    let opt_doc = || Some(doc.clone()).filter(|d| !d.is_none());
    match fieldtype.as_str() {
        "Date" => return sibling(py, "formatdate")?.call1((value,)),
        "Datetime" => return sibling(py, "format_datetime")?.call1((value,)),
        "Time" => {
            return match sibling(py, "format_time")?.call1((&value,)) {
                Err(e) if e.value(py).is_instance(&sibling(py, "ParserError")?)? => {
                    sibling(py, "format_timedelta")?.call1((value,))
                }
                other => other,
            };
        }
        _ => {}
    }
    // Shows 0 as blank in table columns.
    if matches!(fieldtype.as_str(), "Int" | "Float" | "Currency" | "Percent")
        && value.eq(0)?
        && df
            .call_method1("get", ("print_hide_if_no_value",))?
            .is_truthy()?
    {
        return Ok(s(py, ""));
    }
    match fieldtype.as_str() {
        "Currency" => {
            let default = db(py)?.call_method1("get_default", ("currency",))?;
            let mut currency = currency;
            if !currency.is_truthy()? {
                currency = get_field_currency(py, &df, opt_doc().as_ref())?;
            }
            if !currency.is_truthy()? {
                currency = default;
            }
            let precision = get_field_precision(py, &df, opt_doc(), None)?;
            sibling(py, "fmt_money")?.call(
                (value,),
                Some(&kw(
                    py,
                    &[
                        ("precision", o(py, precision)?),
                        ("currency", currency),
                        ("format", format),
                    ],
                )?),
            )
        }
        "Float" => {
            let mut precision = get_field_precision(py, &df, opt_doc(), None)?;
            let currency = if currency.is_truthy()? {
                currency
            } else {
                get_field_currency(py, &df, opt_doc().as_ref())?
            };
            // Shows 1.000000 as 1, when the field has no options.
            if !df.getattr("options")?.is_truthy()? {
                let text = pystr(&sibling(py, "cstr")?.call1((&value,))?)?;
                let mut parts = text.split('.');
                let decimals = parts.nth(1);
                let whole = match decimals {
                    None => true,
                    Some(d) => sibling(py, "cint")?.call1((d,))?.eq(0)?,
                };
                if whole {
                    precision = 0;
                }
            }
            sibling(py, "fmt_money")?.call(
                (value,),
                Some(&kw(
                    py,
                    &[("precision", o(py, precision)?), ("currency", currency)],
                )?),
            )
        }
        "Int" => {
            if value.eq("")? {
                return Ok(s(py, ""));
            }
            let int = sibling(py, "cint")?.call1((value,))?;
            sibling(py, "cstr")?.call1((int,))
        }
        "Percent" => {
            let number = sibling(py, "flt")?.call1((value, 2))?;
            Ok(s(py, &format!("{}%", pystr(&number)?)))
        }
        "Text" | "Small Text" | "Long Text" => {
            let blocks = sibling(py, "BLOCK_TAGS_PATTERN")?;
            if blocks.call_method1("search", (&value,))?.is_truthy()? {
                return Ok(value);
            }
            f.getattr("safe_decode")?
                .call1((value,))?
                .call_method1("replace", ("\n", "<br>"))
        }
        "Markdown Editor" => mattr(py, "frappe.utils", "markdown")?.call1((value,)),
        "Table MultiSelect" => {
            let meta = f.getattr("get_meta")?.call1((df.getattr("options")?,))?;
            let mut link_field = None;
            for field in meta.getattr("fields")?.try_iter()? {
                let field = field?;
                if field.getattr("fieldtype")?.eq("Link")? {
                    link_field = Some(field);
                    break;
                }
            }
            let Some(link_field) = link_field else {
                return Err(PyStopIteration::new_err(()));
            };
            let values = PyList::empty(py);
            for row in value.try_iter()? {
                let row = row?;
                let titles = PyDict::new(py);
                titles.set_item(
                    "__link_titles",
                    doc.call_method1("get", ("__link_titles",))?,
                )?;
                row.call_method1("update", (titles,))?;
                let cell = row.call_method1("get", (link_field.getattr("fieldname")?, ""))?;
                values.append(sibling(py, "format_value")?.call1((cell, &link_field, row))?)?;
            }
            s(py, ", ").call_method1("join", (values,))
        }
        "Duration" => sibling(py, "format_duration")?.call1((value, df.getattr("hide_days")?)),
        "Text Editor" => Ok(s(
            py,
            &format!("<div class='ql-snow'>{}</div>", pystr(&value)?),
        )),
        "Link" | "Dynamic Link" => {
            if !doc.is_truthy()?
                || !doc.call_method1("get", ("__link_titles",))?.is_truthy()?
                || !df.getattr("options")?.is_truthy()?
            {
                return Ok(value);
            }
            let mut doctype = df.getattr("options")?;
            if fieldtype == "Dynamic Link" {
                let parent = df.getattr("parent")?;
                if !parent.is_truthy()? {
                    return Ok(value);
                }
                doctype = f
                    .getattr("get_meta")?
                    .call1((parent,))?
                    .call_method1("get_field", (doctype,))?
                    .getattr("options")?;
            }
            let title = format!("{}::{}", pystr(&doctype)?, pystr(&value)?);
            doc.getattr("__link_titles")?
                .call_method1("get", (title, value))
        }
        "Select" if value.is_instance_of::<PyString>() => {
            let parent = df.getattr("parent")?;
            let context = if parent.is_truthy()? {
                parent
            } else {
                s(py, "")
            };
            f.getattr("_")?
                .call((value,), Some(&kw(py, &[("context", context)])?))
        }
        _ => Ok(value),
    }
}

// ---- frappe.utils.data ---------------------------------------------------------------------------

/// `encode` (frappe:frappe/utils/data.py:1384-1396).
#[pyfunction]
fn data_encode<'py>(
    py: Python<'py>,
    obj: Bound<'py, PyAny>,
    encoding: Bound<'py, PyAny>,
) -> R<'py> {
    if let Ok(list) = obj.cast::<PyList>() {
        let out = PyList::empty(py);
        for item in list {
            if item.is_instance_of::<PyString>() {
                out.append(item.call_method1("encode", (&encoding,))?)?;
            } else {
                out.append(item)?;
            }
        }
        return Ok(out.into_any());
    }
    if obj.is_instance_of::<PyString>() {
        return obj.call_method1("encode", (encoding,));
    }
    Ok(obj)
}

/// `get_currency_precision` (frappe:frappe/utils/data.py:1410-1413).
#[pyfunction]
fn data_get_currency_precision(py: Python<'_>) -> PyResult<Option<i64>> {
    crate::utils::currency_precision(py)
}

/// `format_timedelta` (frappe:frappe/utils/data.py:2862-2879).
#[pyfunction]
fn data_format_timedelta<'py>(py: Python<'py>, value: Bound<'py, PyAny>) -> R<'py> {
    let total = if value.is_instance_of::<PyDelta>() {
        value.call_method0("total_seconds")?
    } else {
        mattr(py, "frappe.utils.data", "cint")?.call1((value,))?
    };
    let hours_rest = total.divmod(3600)?;
    let minutes_seconds = hours_rest.get_item(1)?.divmod(60)?;
    let seconds = minutes_seconds.get_item(1)?;
    let builtins = py.module("builtins")?;
    let int = builtins.getattr("int")?;
    let rounded = builtins.getattr("round")?.call1((&seconds, 6))?;
    let whole = int.call1((&seconds,))?;
    let seconds = if rounded.eq(&whole)? { whole } else { rounded };
    let format = builtins.getattr("format")?;
    let hours = format.call1((int.call1((hours_rest.get_item(0)?,))?, "01"))?;
    let minutes = format.call1((int.call1((minutes_seconds.get_item(0)?,))?, "02"))?;
    let seconds = format.call1((seconds, "02"))?;
    cstr_obj(
        py,
        &s(
            py,
            &format!(
                "{}:{}:{}",
                pystr(&hours)?,
                pystr(&minutes)?,
                pystr(&seconds)?
            ),
        ),
    )
}

// ---- frappe.locale -------------------------------------------------------------------------------

/// `get_locale_value(key, language)` (frappe:frappe/locale.py:42-52).
#[pyfunction]
fn locale_get_locale_value<'py>(py: Python<'py>, key: &str, language: Bound<'py, PyAny>) -> R<'py> {
    let language = if language.is_truthy()? {
        Some(language)
    } else {
        None
    };
    crate::utils::locale_value_for(py, key, language)
}

/// The four settings with stock's defaults (frappe:frappe/locale.py:5-39).
#[pyfunction]
fn locale_setting<'py>(py: Python<'py>, key: &str, language: Bound<'py, PyAny>) -> R<'py> {
    let value = mattr(py, "frappe.locale", "get_locale_value")?.call1((key, language))?;
    let value = if value.is_truthy()? {
        value
    } else {
        s(
            py,
            match key {
                "number_format" => "#,###.##",
                "date_format" => "yyyy-mm-dd",
                "time_format" => "HH:mm:ss",
                "first_day_of_the_week" => "Sunday",
                _ => return Ok(none(py)),
            },
        )
    };
    if key == "number_format" {
        return mattr(py, "frappe.locale", "NumberFormat")?.call_method1("from_string", (value,));
    }
    Ok(value)
}

/// The date, time and number formats of the user's language, as `locale_setting` gives each
/// (frappe:frappe/locale.py:5-30). A namespace for scripts needs the three together; asked one by one,
/// each would read the site's defaults from Redis again, because RFrappe keeps no local copy (decision
/// 0005).
#[pyfunction]
fn locale_formats<'py>(py: Python<'py>) -> PyResult<[Bound<'py, PyAny>; 3]> {
    let [date, time, number] = crate::utils::locale_values(
        py,
        [
            ("date_format", "yyyy-mm-dd"),
            ("time_format", "HH:mm:ss"),
            ("number_format", "#,###.##"),
        ],
    )?;
    let number =
        mattr(py, "frappe.locale", "NumberFormat")?.call_method1("from_string", (number,))?;
    Ok([date, time, number])
}

pub(crate) fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(formatters_format_value, m)?)?;
    m.add_function(wrap_pyfunction!(data_encode, m)?)?;
    m.add_function(wrap_pyfunction!(data_get_currency_precision, m)?)?;
    m.add_function(wrap_pyfunction!(data_format_timedelta, m)?)?;
    m.add_function(wrap_pyfunction!(locale_get_locale_value, m)?)?;
    m.add_function(wrap_pyfunction!(locale_setting, m)?)?;
    m.add_function(wrap_pyfunction!(locale_formats, m)?)?;
    Ok(())
}
