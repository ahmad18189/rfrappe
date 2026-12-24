//! BOT-03 batch 1c: filters checked against a document in memory (frappe:frappe/utils/data.py:
//! 2223-2521: `evaluate_filters`, `compare`, `get_filter`, `sanitize_column`) and the filter types
//! `FilterTuple` and `Filters` (frappe:frappe/types/filter.py), whose classes are Python's: one
//! subclasses a named tuple, the other `list`.

use crate::desk_assign::{is_exc, mattr, none, o, throw, tr};
use crate::imports::Modules;
use crate::utils::{builtin, frappe, kw, pystr, s, R};
use pyo3::basic::CompareOp;
use pyo3::exceptions::{PyException, PyTypeError, PyValueError};
use pyo3::prelude::*;
use pyo3::types::{PyBool, PyDate, PyDateTime, PyDict, PyList, PyString, PyTuple};

const DATA: &str = "frappe.utils.data";
const FILTER: &str = "frappe.types.filter";

fn sibling<'py>(py: Python<'py>, name: &str) -> R<'py> {
    mattr(py, DATA, name)
}

/// `sql_like` (:2223-2234): a `%` counts at the ends only, and a pattern without one is looked for
/// anywhere.
#[pyfunction]
fn data_sql_like(value: Bound<'_, PyAny>, pattern: Bound<'_, PyAny>) -> bool {
    let (Ok(value), Ok(pattern)) = (value.extract::<String>(), pattern.extract::<String>()) else {
        return false;
    };
    match (pattern.starts_with('%'), pattern.ends_with('%')) {
        (true, true) => value.contains(pattern.trim_matches('%')),
        (true, false) => value.ends_with(pattern.trim_start_matches('%')),
        (false, true) => value.starts_with(pattern.trim_end_matches('%')),
        (false, false) => value.contains(&pattern),
    }
}

/// `filter_operator_is` (:2237-2253).
#[pyfunction]
fn data_filter_operator_is(
    py: Python<'_>,
    value: Bound<'_, PyAny>,
    pattern: Bound<'_, PyAny>,
) -> PyResult<bool> {
    let pattern = pystr(&pattern.call_method0("lower")?)?;
    let set = !value.is_none() && !(value.is_instance_of::<PyString>() && value.len()? == 0);
    match pattern.as_str() {
        "set" => Ok(set),
        "not set" => Ok(!set),
        _ => {
            let msg = tr(
                py,
                &format!("Invalid argument for operator 'IS': {pattern}"),
            )?;
            Err(throw(py, &msg, None, None))
        }
    }
}

/// `low <= value <= high`, as Python chains it.
fn within<'py>(
    low: Bound<'py, PyAny>,
    value: &Bound<'py, PyAny>,
    high: impl FnOnce() -> R<'py>,
) -> R<'py> {
    let first = low.rich_compare(value, CompareOp::Le)?;
    if !first.is_truthy()? {
        return Ok(first);
    }
    value.rich_compare(high()?, CompareOp::Le)
}

/// `filter_operator_timespan` (:2256-2261).
#[pyfunction]
fn data_filter_operator_timespan<'py>(
    py: Python<'py>,
    value: Bound<'py, PyAny>,
    pattern: Bound<'py, PyAny>,
) -> R<'py> {
    if !value.is_truthy()? {
        return o(py, false);
    }
    let range = sibling(py, "get_timespan_date_range")?.call1((pattern,))?;
    let low = range.get_item(0)?;
    let date = sibling(py, "getdate")?.call1((value,))?;
    within(low, &date, || range.get_item(1))
}

/// `filter_operator_between` (:2280-2285).
#[pyfunction]
fn data_filter_operator_between<'py>(
    py: Python<'py>,
    value: Bound<'py, PyAny>,
    pattern: Bound<'py, PyAny>,
) -> R<'py> {
    if value.is_none() {
        return o(py, false);
    }
    within(pattern.get_item(0)?, &value, || pattern.get_item(1))
}

/// `convert_type_for_between_filters` (:2264-2277).
#[pyfunction]
fn data_convert_type_for_between<'py>(
    py: Python<'py>,
    value: Bound<'py, PyAny>,
    set_time: Bound<'py, PyAny>,
) -> R<'py> {
    let mut value = value;
    if value.is_instance_of::<PyString>() {
        let has_time = value.call_method0("strip")?.contains(" ")?;
        let reader = if has_time { "get_datetime" } else { "getdate" };
        value = sibling(py, reader)?.call1((value,))?;
    }
    if value.is_instance_of::<PyDateTime>() || !value.is_instance_of::<PyDate>() {
        return Ok(value);
    }
    mattr(py, "datetime", "datetime")?.call_method1("combine", (value, set_time))
}

/// The two bounds of `between`, cast to the field's type (:2358-2370).
fn cast_bounds<'py>(
    py: Python<'py>,
    fieldtype: &Bound<'py, PyAny>,
    bounds: &Bound<'py, PyAny>,
) -> R<'py> {
    let out = PyList::empty(py);
    if fieldtype.eq("Datetime")? {
        // A date alone covers the whole day.
        let time = mattr(py, "datetime", "time")?;
        let widen = sibling(py, "convert_type_for_between_filters")?;
        for (index, at) in [time.call0()?, time.call1((23, 59, 59, 999999))?]
            .into_iter()
            .enumerate()
        {
            let bound = widen.call(
                (bounds.get_item(index)?,),
                Some(&kw(py, &[("set_time", at)])?),
            )?;
            out.append(bound)?;
        }
    } else {
        let cast = sibling(py, "cast")?;
        for bound in bounds.try_iter()? {
            out.append(cast.call1((fieldtype, bound?))?)?;
        }
    }
    Ok(out.into_any())
}

/// `compare` (:2332-2378) with `operator_map` (:2288-2309).
#[pyfunction]
fn data_compare<'py>(
    py: Python<'py>,
    val1: Bound<'py, PyAny>,
    condition: Bound<'py, PyAny>,
    val2: Bound<'py, PyAny>,
    fieldtype: Bound<'py, PyAny>,
) -> R<'py> {
    let operator: String = condition.extract().unwrap_or_default();
    let between = ["between", "Between"].contains(&operator.as_str());
    let (mut a, mut b) = (val1, val2);
    if fieldtype.is_truthy()? && !["is", "Timespan"].contains(&operator.as_str()) {
        let cast = |v: Bound<'py, PyAny>| sibling(py, "cast")?.call1((&fieldtype, v));
        if between || ["in", "not in"].contains(&operator.as_str()) {
            if !a.is_none() {
                a = cast(a)?;
            }
            if between {
                b = cast_bounds(py, &fieldtype, &b)?;
            }
        } else {
            a = cast(a)?;
            b = cast(b)?;
        }
    }
    let named = |name: &str| sibling(py, name)?.call1((&a, &b));
    let ordered = |op: CompareOp| a.rich_compare(&b, op);
    match operator.as_str() {
        "^" => {
            let text = if a.is_truthy()? { a } else { s(py, "") };
            text.call_method1("startswith", (b,))
        }
        "in" => o(py, b.contains(a)?),
        "not in" => o(py, !b.contains(a)?),
        "=" => ordered(CompareOp::Eq),
        "!=" => ordered(CompareOp::Ne),
        ">" => ordered(CompareOp::Gt),
        "<" => ordered(CompareOp::Lt),
        ">=" => ordered(CompareOp::Ge),
        "<=" => ordered(CompareOp::Le),
        "not None" => o(py, !a.is_none()),
        "None" => o(py, a.is_none()),
        "like" => named("sql_like"),
        "not like" => o(py, !named("sql_like")?.is_truthy()?),
        "is" => named("filter_operator_is"),
        "Timespan" => named("filter_operator_timespan"),
        "between" | "Between" => named("filter_operator_between"),
        _ => o(py, false),
    }
}

/// `evaluate_filters` (:2312-2329).
#[pyfunction]
fn data_evaluate_filters(
    py: Python<'_>,
    doc: Bound<'_, PyAny>,
    filters: Bound<'_, PyAny>,
) -> PyResult<bool> {
    let class = sibling(py, "Filters")?;
    let filters = if filters.is_instance(&class)? {
        filters
    } else {
        let doctype = doc.call_method1("get", ("doctype",))?;
        class.call((filters,), Some(&kw(py, &[("doctype", doctype)])?))?
    };
    let hierarchies = mattr(py, "frappe.database.utils", "NestedSetHierarchy")?;
    for entry in filters.try_iter()? {
        let f = sibling(py, "get_filter")?.call1((none(py), entry?))?;
        let hierarchy = f.getattr("operator")?.call_method0("lower")?;
        if hierarchies.contains(&hierarchy)? {
            let doctype = f.getattr("doctype")?;
            let df = frappe(py)?
                .getattr("get_meta")?
                .call1((&doctype,))?
                .call_method1("get_field", (f.getattr("fieldname")?,))?;
            let tree = if df.is_truthy()? {
                df.getattr("options")?
            } else {
                doctype
            };
            let nodes = mattr(
                py,
                "frappe.database.query",
                "get_nested_set_hierarchy_result",
            )?
            .call1((tree, f.getattr("value")?, &hierarchy))?;
            f.setattr("value", nodes)?;
            let negative = pystr(&hierarchy)?.starts_with("not ");
            f.setattr("operator", if negative { "not in" } else { "in" })?;
        }
        let matches = sibling(py, "compare")?.call1((
            doc.call_method1("get", (f.getattr("fieldname")?,))?,
            f.getattr("operator")?,
            f.getattr("value")?,
            f.getattr("fieldtype")?,
        ))?;
        if !matches.is_truthy()? {
            return Ok(false);
        }
    }
    Ok(true)
}

/// The operators `get_filter` knows before the nested set ones (:2409-2426).
const OPERATORS: [&str; 15] = [
    "=", "!=", ">", "<", ">=", "<=", "like", "not like", "in", "not in", "is", "between",
    "timespan", "previous", "next",
];

/// `valid_operators` of `get_filter` (:2408-2431); with the `filters_config` hook's own, in the order
/// Python's set gives them.
fn valid_operators<'py>(py: Python<'py>, filters_config: &Bound<'py, PyAny>) -> R<'py> {
    let known = PyList::new(py, OPERATORS)?;
    for name in mattr(py, "frappe.database.utils", "NestedSetHierarchy")?.try_iter()? {
        known.append(name?)?;
    }
    let known = known.to_tuple().into_any();
    if !filters_config.is_truthy()? {
        return Ok(known);
    }
    let more = PyList::empty(py);
    for key in filters_config.try_iter()? {
        more.append(key?.call_method0("lower")?)?;
    }
    let set = builtin(py, "set")?.call1((known.add(more.to_tuple())?,))?;
    builtin(py, "tuple")?.call1((set,))
}

/// The doctype a filter's field belongs to: its own, or that of one of its child tables (:2436-2444).
fn doctype_of_field<'py>(
    py: Python<'py>,
    doctype: Bound<'py, PyAny>,
    fieldname: &Bound<'py, PyAny>,
) -> R<'py> {
    let model = py.module("frappe.model")?;
    for list in ["default_fields", "optional_fields", "child_table_fields"] {
        if model.getattr(list)?.contains(fieldname)? {
            return Ok(doctype);
        }
    }
    let get_meta = frappe(py)?.getattr("get_meta")?;
    let has = |meta: &Bound<'py, PyAny>| -> PyResult<bool> {
        meta.call_method1("has_field", (fieldname,))?.is_truthy()
    };
    let meta = get_meta.call1((&doctype,))?;
    if has(&meta)? {
        return Ok(doctype);
    }
    let options = PyDict::new(py);
    options.set_item("include_computed", true)?;
    let tables = meta.getattr("get_table_fields")?.call((), Some(&options))?;
    for table in tables.try_iter()? {
        let child = table?.getattr("options")?;
        if has(&get_meta.call1((&child,))?)? {
            return Ok(child);
        }
    }
    Ok(doctype)
}

/// `get_filter` (:2381-2450).
#[pyfunction]
fn data_get_filter<'py>(
    py: Python<'py>,
    doctype: Bound<'py, PyAny>,
    filters: Bound<'py, PyAny>,
    filters_config: Bound<'py, PyAny>,
) -> R<'py> {
    let f = frappe(py)?;
    let entry = if filters.is_instance(&sibling(py, "FilterTuple")?)? {
        filters
    } else if !filters.is_instance(&sibling(py, "Filters")?)? {
        sibling(py, "Filters")?
            .call((filters,), Some(&kw(py, &[("doctype", doctype)])?))?
            .get_item(0)?
    } else {
        filters.get_item(0)?
    };
    let out = f.getattr("_dict")?.call0()?;
    for (index, key) in ["doctype", "fieldname", "operator", "value"]
        .iter()
        .enumerate()
    {
        out.set_item(key, entry.get_item(index)?)?;
    }
    let fieldname = sibling(py, "sanitize_column")?.call1((out.get_item("fieldname")?,))?;
    out.set_item("fieldname", &fieldname)?;

    let known = valid_operators(py, &filters_config)?;
    let operator = out.get_item("operator")?.call_method0("lower")?;
    if !known.contains(operator)? {
        let list = s(py, ", ").call_method1("join", (known,))?;
        let msg = tr(py, "Operator must be one of {0}")?.call_method1("format", (list,))?;
        return Err(throw(py, &msg, None, None));
    }

    let mut doctype = out.get_item("doctype")?;
    let mut fieldtype = none(py);
    if doctype.is_truthy()? {
        doctype = doctype_of_field(py, doctype, &fieldname)?;
        out.set_item("doctype", &doctype)?;
        match f.getattr("get_meta")?.call1((doctype,)) {
            Ok(meta) => {
                let field = meta.call_method1("get_field", (&fieldname,))?;
                if field.is_truthy()? {
                    fieldtype = field.getattr("fieldtype")?;
                }
            }
            Err(e) if is_exc(py, &e, "DoesNotExistError")? => {}
            Err(e) => return Err(e),
        }
    }
    out.set_item("fieldtype", fieldtype)?;
    Ok(out)
}

/// `make_filter_dict` (:2461-2469).
#[pyfunction]
fn data_make_filter_dict<'py>(py: Python<'py>, filters: Bound<'py, PyAny>) -> R<'py> {
    let out = frappe(py)?.getattr("_dict")?.call0()?;
    for f in filters.try_iter()? {
        let f = f?;
        out.set_item(
            f.get_item(1)?,
            PyTuple::new(py, [f.get_item(2)?, f.get_item(3)?])?,
        )?;
    }
    Ok(out)
}

/// `_sanitize_column` (:2476-2521), with sqlparse as stock.
#[pyfunction]
fn data_sanitize_column<'py>(
    py: Python<'py>,
    column_name: Bound<'py, PyAny>,
    db_type: Bound<'py, PyAny>,
) -> R<'py> {
    const BLOCKED: &str = r"\b(?:select|create|insert|delete|drop|update|case|and|or)\b";
    let options = PyDict::new(py);
    options.set_item("strip_comments", true)?;
    options.set_item("keyword_case", "lower")?;
    let mut name = mattr(py, "sqlparse", "format")?.call((column_name,), Some(&options))?;
    if db_type.eq("mariadb")? {
        // A comment that starts with `#` is MariaDB's own.
        name = mattr(py, "re", "sub")?.call1(("#.*", "", name))?;
    }
    let text = pystr(&name)?;
    // `re.match("^.*[,'();\n`].*")`: the newline is one of them, so any place counts.
    let special = text.contains([',', '\'', '(', ')', ';', '\n', '`']);
    let refused = special
        && (!text.contains("ifnull")
            || !mattr(py, "re", "search")?
                .call1((BLOCKED, &name, mattr(py, "re", "IGNORECASE")?))?
                .is_none());
    if refused {
        let msg = tr(py, "Invalid field name {0}")?.call_method1("format", (name,))?;
        return Err(throw(py, &msg, Some("DataError"), None));
    }
    Ok(name)
}

// ---- frappe.types.filter -------------------------------------------------------------------------

/// `_type_narrow` (frappe:frappe/types/filter.py:54-62).
fn type_narrow<'py>(py: Python<'py>, value: Bound<'py, PyAny>) -> R<'py> {
    if value.is_instance_of::<PyBool>() {
        return o(py, i64::from(value.is_truthy()?));
    }
    let allowed = mattr(py, FILTER, "_InputValue")?;
    if value.is_instance(&allowed)? {
        return Ok(value);
    }
    let mut names = Vec::new();
    for class in allowed.getattr("__args__")?.try_iter()? {
        names.push(pystr(&class?.getattr("__name__")?)?);
    }
    Err(PyValueError::new_err(format!(
        "Value must be one of types: {}; found {}",
        names.join(", "),
        value.get_type().str()?
    )))
}

type Parts<'py> = [Bound<'py, PyAny>; 4];

/// The steps inside `FilterTuple.__new__`'s try (frappe:frappe/types/filter.py:91-141). `parts` is
/// updated on the way, because the error text shows the values as far as they were read.
fn filter_parts<'py>(py: Python<'py>, spec: &Bound<'py, PyAny>, parts: &mut Parts<'py>) -> R<'py> {
    if spec.is_instance(&mattr(py, "collections.abc", "Sequence")?)? {
        let length = spec.len()?;
        let first = match length {
            2 => {
                parts[1] = spec.get_item(0)?;
                parts[3] = spec.get_item(1)?;
                4
            }
            3 => 1,
            4 => 0,
            5 => {
                let msg = format!(
                    "List type filters now should have 2, 3 or 4 elements: got 5 (Input: {}). Hint: you probably need to remove the last filter element, a no-op from history.",
                    spec.repr()?
                );
                mattr(py, "frappe.deprecation_dumpster", "deprecation_warning")?.call1((
                    "2024-12-05",
                    "v16",
                    msg,
                ))?;
                0
            }
            _ => {
                return Err(PyValueError::new_err(format!(
                    "Invalid sequence length: {length}. Expected 2, 3, or 4 elements."
                )))
            }
        };
        for (i, part) in parts.iter_mut().skip(first).enumerate() {
            *part = spec.get_item(i)?;
        }
    }
    let unspecified = mattr(py, FILTER, "UNSPECIFIED")?;
    for (index, name) in [(0, "doctype"), (1, "fieldname")] {
        if parts[index].is(&unspecified) || parts[index].is_none() {
            return Err(PyValueError::new_err(format!("{name} is required")));
        }
    }
    if parts[3].is(&unspecified) {
        return Err(PyValueError::new_err("value is required; can be None"));
    }
    let list = parts[2].eq("in")? || parts[2].eq("not in")?;
    if list && parts[3].is_instance_of::<PyString>() {
        let text = parts[3].clone();
        parts[3] = match mattr(py, "json", "loads")?.call1((&text,)) {
            Ok(parsed) if parsed.is_instance_of::<PyList>() => parsed,
            Err(e) if !e.is_instance_of::<PyValueError>(py) => return Err(e),
            _ => text.call_method1("split", (",",))?,
        };
    }
    let value = parts[3].clone();
    if value.is_instance(&mattr(py, FILTER, "_InputValue")?)? {
        return type_narrow(py, value);
    }
    let narrowed = PyList::empty(py);
    for v in value.try_iter()? {
        narrowed.append(type_narrow(py, v?)?)?;
    }
    Ok(narrowed.to_tuple().into_any())
}

/// `ValueError(text) from cause`.
fn caused(py: Python<'_>, text: String, cause: PyErr) -> PyErr {
    let error = PyValueError::new_err(text);
    error.set_cause(py, Some(cause));
    error
}

/// `FilterTuple.__new__` (frappe:frappe/types/filter.py:78-160) up to the tuple itself.
#[pyfunction]
fn filter_tuple_parts<'py>(
    py: Python<'py>,
    spec: Bound<'py, PyAny>,
    doctype: Bound<'py, PyAny>,
    fieldname: Bound<'py, PyAny>,
    operator: Bound<'py, PyAny>,
    value: Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyTuple>> {
    let mut parts = [doctype, fieldname, operator, value];
    match filter_parts(py, &spec, &mut parts) {
        Ok(value) => {
            parts[3] = value;
            PyTuple::new(py, parts)
        }
        Err(e) if e.is_instance_of::<PyException>(py) => {
            let [doctype, fieldname, operator, value] = &parts;
            let lines = [
                "Error creating FilterTuple:".to_string(),
                format!(
                    "Input: {}, doctype={}, fieldname={}, operator={}, value={}",
                    pystr(&spec)?,
                    pystr(doctype)?,
                    pystr(fieldname)?,
                    pystr(operator)?,
                    pystr(value)?
                ),
                format!("Error: {}", e.value(py).str()?),
                "Usage: FilterTuple( (fieldname, value),                  doctype=dt )".to_string(),
                "       FilterTuple( (fieldname, operator, value),        doctype=dt )".to_string(),
                "       FilterTuple( (doctype, fieldname, operator, value)           )".to_string(),
                "       FilterTuple( doctype=doctype, fieldname=fieldname, operator=operator, value=value )".to_string(),
            ];
            Err(caused(py, lines.join("\n"), e))
        }
        Err(e) => Err(e),
    }
}

/// What `Filters(...)` adds (frappe:frappe/types/filter.py:188-207): a sequence of filters given as the
/// one argument is unpacked.
fn filters_fill<'py>(
    py: Python<'py>,
    this: &Bound<'py, PyAny>,
    specs: &Bound<'py, PyTuple>,
    doctype: &Bound<'py, PyAny>,
) -> PyResult<()> {
    let abc = py.module("collections.abc")?;
    let sequence = abc.getattr("Sequence")?;
    let mut items = specs.clone().into_any();
    if specs.len() == 1 {
        let only = specs.get_item(0)?;
        if only.len()? == 0 {
            return Ok(());
        }
        let single = only.is_instance(&mattr(py, FILTER, "FilterTuple")?)?;
        if !single && only.is_instance(&sequence)? {
            let first = only.get_item(0)?;
            if !first.is_instance_of::<PyString>()
                && (first.is_instance(&sequence)? || first.is_instance(&abc.getattr("Mapping")?)?)
            {
                items = only;
            }
        }
    }
    this.call_method1("extend", (items, doctype))?;
    Ok(())
}

/// `Filters.__init__` (frappe:frappe/types/filter.py:171-232).
#[pyfunction]
fn filters_init<'py>(
    py: Python<'py>,
    this: Bound<'py, PyAny>,
    specs: Bound<'py, PyTuple>,
    doctype: Bound<'py, PyAny>,
) -> PyResult<()> {
    match filters_fill(py, &this, &specs, &doctype) {
        Ok(()) => {}
        Err(e) if e.is_instance_of::<PyException>(py) => {
            let message = e.value(py).str()?.to_string();
            let (first, rest) = message.split_once('\n').unwrap_or((&message, ""));
            let rest = mattr(py, "textwrap", "indent")?.call1((rest, "       "))?;
            let lines = [
                "\nError creating Filters:".to_string(),
                format!("Input: {}, doctype={}", specs.str()?, pystr(&doctype)?),
                "Usage: Filters( FilterTuple(...), ...                                    )"
                    .to_string(),
                "       Filters( (fieldnam, value), ...                        doctype=dt )"
                    .to_string(),
                "       Filters( (fieldname, operator, value), ...             doctype=dt )"
                    .to_string(),
                "       Filters( (doctype, fieldname, operator, value), ...               )"
                    .to_string(),
                "       Filters( {'fieldname': value, ...}, ...                doctype=dt )"
                    .to_string(),
                "       Filters( {'fieldname': (operator, value), ...}, ...    doctype=dt )\n"
                    .to_string(),
                format!("Cause:\n{first}\n{}", pystr(&rest)?),
            ];
            return Err(caused(py, lines.join("\n"), e));
        }
        Err(e) => return Err(e),
    }
    if this.len()? > 0 {
        this.call_method0("optimize")?;
    }
    Ok(())
}

/// `Filters.append` (frappe:frappe/types/filter.py:243-267): the tuples to add for one entry.
#[pyfunction]
fn filters_entries<'py>(
    py: Python<'py>,
    value: Bound<'py, PyAny>,
    doctype: Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyList>> {
    let class = mattr(py, FILTER, "FilterTuple")?;
    let abc = py.module("collections.abc")?;
    let sequence = abc.getattr("Sequence")?;
    let out = PyList::empty(py);
    if value.is_instance(&class)? {
        out.append(value)?;
    } else if value.is_instance(&abc.getattr("Mapping")?)? {
        if doctype.is(&mattr(py, FILTER, "UNSPECIFIED")?) || doctype.is_none() {
            return Err(PyValueError::new_err(
                "When initiated with a mapping, doctype keyword argument is required",
            ));
        }
        let plain = mattr(py, FILTER, "_InputValue")?;
        for item in value.call_method0("items")?.try_iter()? {
            let item = item?;
            let (key, v) = (item.get_item(0)?, item.get_item(1)?);
            let kwargs = kw(
                py,
                &[("doctype", doctype.clone()), ("fieldname", key.clone())],
            )?;
            if v.is_instance(&plain)? {
                kwargs.set_item("value", v)?;
            } else if v.is_instance(&sequence)? {
                kwargs.set_item("operator", v.get_item(0)?)?;
                kwargs.set_item("value", v.get_item(1)?)?;
            } else {
                return Err(PyValueError::new_err(format!(
                    "Invalid value for key '{}': expected value or (operator, value[s]) tuple",
                    pystr(&key)?
                )));
            }
            out.append(class.call((), Some(&kwargs))?)?;
        }
    } else if value.is_instance(&sequence)? {
        out.append(class.call((value,), Some(&kw(py, &[("doctype", doctype)])?))?)?;
    } else {
        return Err(PyTypeError::new_err(format!(
            "Expected FilterTruple, Mapping or Sequence, got {}",
            pystr(&value.get_type().getattr("__name__")?)?
        )));
    }
    Ok(out)
}

/// `Filters.optimize` (frappe:frappe/types/filter.py:247-275): sorted by doctype, field and whether the
/// operator is `=`; several `=` on one field become one `in`.
#[pyfunction]
fn filters_optimized<'py>(
    py: Python<'py>,
    filters: Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyList>> {
    // (key, place, filter): Python sorts it, so keys that do not compare raise as in stock, and the
    // place keeps the order of equal keys without comparing filters.
    let sorted = PyList::empty(py);
    for (place, f) in filters.try_iter()?.enumerate() {
        let f = f?;
        let equal = f.getattr("operator")?.eq("=")?;
        let key = (f.getattr("doctype")?, f.getattr("fieldname")?, equal);
        sorted.append((key, place, f))?;
    }
    sorted.call_method0("sort")?;
    let class = mattr(py, FILTER, "FilterTuple")?;
    let out = PyList::empty(py);
    let mut start = 0;
    while start < sorted.len() {
        let key = sorted.get_item(start)?.get_item(0)?;
        let mut group = Vec::new();
        while start < sorted.len() && sorted.get_item(start)?.get_item(0)?.eq(&key)? {
            group.push(sorted.get_item(start)?.get_item(2)?);
            start += 1;
        }
        if !key.get_item(2)?.is_truthy()? {
            for f in group {
                out.append(f)?;
            }
            continue;
        }
        let kwargs = kw(
            py,
            &[
                ("doctype", key.get_item(0)?),
                ("fieldname", key.get_item(1)?),
            ],
        )?;
        let values = PyList::empty(py);
        for f in &group {
            values.append(f.getattr("value")?)?;
        }
        if group.len() > 1 {
            kwargs.set_item("operator", "in")?;
            kwargs.set_item("value", values.to_tuple())?;
        } else {
            kwargs.set_item("operator", "=")?;
            kwargs.set_item("value", values.get_item(0)?)?;
        }
        out.append(class.call((), Some(&kwargs))?)?;
    }
    Ok(out)
}

pub(crate) fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    macro_rules! add {
        ($($f:ident),* $(,)?) => { $( m.add_function(wrap_pyfunction!($f, m)?)?; )* };
    }
    add!(
        data_sql_like,
        data_filter_operator_is,
        data_filter_operator_timespan,
        data_filter_operator_between,
        data_convert_type_for_between,
        data_compare,
        data_evaluate_filters,
        data_get_filter,
        data_make_filter_dict,
        data_sanitize_column,
        filter_tuple_parts,
        filters_init,
        filters_entries,
        filters_optimized,
    );
    Ok(())
}
