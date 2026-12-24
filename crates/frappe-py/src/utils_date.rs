//! Dates and times of `frappe.utils` (BOT-03 batch 1a): frappe:frappe/utils/data.py:86-1009,
//! :2678-2761 and frappe:frappe/utils/dateutils.py. The calendar arithmetic is
//! `frappe_core::utils::date`; Python's `datetime` builds the values, parses ISO text and formats
//! with `strftime`, and dateutil, babel and `zoneinfo` are called where stock calls them.
//! "Now" is read through `datetime.datetime.now` at each call, as stock reads it.

use crate::imports::Modules;
use crate::utils::{
    attr, builtin, cint_impl, cstr_obj, flt_impl, frappe, kw, local, locale_value, pystr, s,
    sbool_impl, system_setting, throw, tr, tr_s, truthy_or, R,
};
use frappe_core::utils::date::{self as cal, Anchor, Ymd};
use pyo3::exceptions::{PyKeyError, PyOverflowError, PyValueError};
use pyo3::prelude::*;
use pyo3::types::{
    PyDate, PyDateTime, PyDelta, PyDict, PyInt, PyList, PyModule, PyString, PyTime, PyTuple,
};
use pyo3::IntoPyObjectExt;

const DATE_FORMAT: &str = "%Y-%m-%d";
const TIME_FORMAT: &str = "%H:%M:%S.%f";
const DATETIME_FORMAT: &str = "%Y-%m-%d %H:%M:%S.%f";

fn dtm(py: Python<'_>) -> PyResult<Bound<'_, PyModule>> {
    py.module("datetime")
}

fn none(py: Python<'_>) -> Bound<'_, PyAny> {
    py.None().into_bound(py)
}

fn is_datetime(o: &Bound<'_, PyAny>) -> bool {
    o.is_instance_of::<PyDateTime>()
}

fn is_date(o: &Bound<'_, PyAny>) -> bool {
    o.is_instance_of::<PyDate>()
}

fn ymd(o: &Bound<'_, PyAny>) -> PyResult<Ymd> {
    Ok((
        o.getattr("year")?.extract()?,
        o.getattr("month")?.extract()?,
        o.getattr("day")?.extract()?,
    ))
}

/// `ymd` of what `getdate` answered, which is None for "0001-01-01": Python's error then names the
/// attribute stock asks for first.
fn ymd_from(date: &Bound<'_, PyAny>, first: &str) -> PyResult<Ymd> {
    date.getattr(first)?;
    ymd(date)
}

/// `datetime.date(y, m, d)`; out of range, Python's own constructor raises its error.
fn make_date(py: Python<'_>, (y, m, d): Ymd) -> R<'_> {
    if !(cal::MINYEAR..=cal::MAXYEAR).contains(&y) {
        return dtm(py)?.getattr("date")?.call1((y, m, d));
    }
    Ok(PyDate::new(py, y as i32, m as u8, d as u8)?.into_any())
}

fn shift_days(py: Python<'_>, d: Ymd, days: i64) -> R<'_> {
    match cal::add_days(d, days) {
        Some(v) => make_date(py, v),
        None => Err(PyOverflowError::new_err("date value out of range")),
    }
}

pub(crate) fn strftime<'py>(o: &Bound<'py, PyAny>, fmt: &str) -> R<'py> {
    crate::imports::in_frame(&o.getattr("strftime")?, &[s(o.py(), fmt)])
}

fn as_str_or<'py>(d: Bound<'py, PyAny>, as_str: bool) -> R<'py> {
    if as_str {
        strftime(&d, DATE_FORMAT)
    } else {
        Ok(d)
    }
}

fn parser_error(py: Python<'_>) -> R<'_> {
    attr(py, "dateutil.parser", "ParserError")
}

// ---- now -------------------------------------------------------------------------------------------

/// `get_system_timezone` (frappe:frappe/utils/data.py:389-391).
pub(crate) fn system_timezone(py: Python<'_>) -> PyResult<String> {
    let tz = system_setting(py, "time_zone")?;
    if tz.is_truthy()? {
        pystr(&tz)
    } else {
        Ok("Asia/Kolkata".into())
    }
}

#[pyfunction]
fn get_system_timezone(py: Python<'_>) -> PyResult<String> {
    system_timezone(py)
}

/// `now_datetime` (frappe:frappe/utils/data.py:372-374).
pub(crate) fn now_datetime_impl(py: Python<'_>) -> R<'_> {
    let zone = attr(py, "zoneinfo", "ZoneInfo")?.call1((system_timezone(py)?,))?;
    let now = dtm(py)?.getattr("datetime")?.call_method1("now", (zone,))?;
    now.call_method("replace", (), Some(&kw(py, &[("tzinfo", none(py))])?))
}

#[pyfunction]
fn now_datetime(py: Python<'_>) -> R<'_> {
    now_datetime_impl(py)
}

/// `now` (frappe:frappe/utils/data.py:416-425).
#[pyfunction]
fn now(py: Python<'_>) -> PyResult<String> {
    let current = frappe(py)?.getattr("flags")?.getattr("current_date")?;
    if current.is_truthy()? {
        let day: String =
            strftime(&getdate_impl(py, Some(&current), false)?, DATE_FORMAT)?.extract()?;
        let time: String = strftime(&now_datetime_impl(py)?, TIME_FORMAT)?.extract()?;
        return Ok(format!("{day} {time}"));
    }
    strftime(&now_datetime_impl(py)?, DATETIME_FORMAT)?.extract()
}

/// `nowdate` and `today` (frappe:frappe/utils/data.py:428-435).
#[pyfunction]
fn nowdate(py: Python<'_>) -> R<'_> {
    strftime(&now_datetime_impl(py)?, DATE_FORMAT)
}

/// `nowtime` (frappe:frappe/utils/data.py:457-459).
#[pyfunction]
fn nowtime(py: Python<'_>) -> R<'_> {
    strftime(&now_datetime_impl(py)?, TIME_FORMAT)
}

/// `get_timestamp` (frappe:frappe/utils/data.py:377-381).
#[pyfunction]
#[pyo3(signature = (date = None))]
fn get_timestamp<'py>(py: Python<'py>, date: Option<Bound<'py, PyAny>>) -> R<'py> {
    let d = getdate_impl(py, date.as_ref(), false)?;
    attr(py, "time", "mktime")?.call1((d.call_method0("timetuple")?,))
}

/// `convert_utc_to_system_timezone` (frappe:frappe/utils/data.py:394-413).
#[pyfunction]
fn convert_utc_to_system_timezone<'py>(
    py: Python<'py>,
    utc_timestamp: Bound<'py, PyAny>,
) -> R<'py> {
    let tz = system_timezone(py)?;
    let zoneinfo = py.module("zoneinfo")?;
    let mut ts = utc_timestamp;
    if ts.getattr("tzinfo")?.is_none() {
        let utc = zoneinfo.getattr("ZoneInfo")?.call1(("UTC",))?;
        ts = ts.call_method("replace", (), Some(&kw(py, &[("tzinfo", utc)])?))?;
    }
    let converted = zoneinfo
        .getattr("ZoneInfo")?
        .call1((tz,))
        .and_then(|z| ts.call_method1("astimezone", (z,)));
    match converted {
        Ok(v) => Ok(v),
        Err(e) if e.is_instance(py, &zoneinfo.getattr("ZoneInfoNotFoundError")?) => Ok(ts),
        Err(e) => Err(e),
    }
}

// ---- parsing ---------------------------------------------------------------------------------------

/// `is_invalid_date_string` (frappe:frappe/utils/data.py:111-116).
fn is_invalid_date_string(o: &Bound<'_, PyAny>) -> PyResult<bool> {
    let Ok(t) = o.cast::<PyString>() else {
        return Ok(true);
    };
    let t = t.to_cow()?;
    Ok(t.is_empty() || t.starts_with("0001-01-01") || t.starts_with("0000-00-00"))
}

/// `getdate` (frappe:frappe/utils/data.py:119-148).
pub(crate) fn getdate_impl<'py>(
    py: Python<'py>,
    value: Option<&Bound<'py, PyAny>>,
    parse_day_first: bool,
) -> R<'py> {
    let Some(value) = value.filter(|v| v.is_truthy().unwrap_or(true)) else {
        return now_datetime_impl(py)?.call_method0("date");
    };
    if is_datetime(value) {
        return value.call_method0("date");
    }
    if is_date(value) {
        return Ok(value.clone());
    }
    if is_invalid_date_string(value)? {
        return Ok(none(py));
    }
    match dtm(py)?
        .getattr("date")?
        .call_method1("fromisoformat", (value,))
    {
        Ok(d) => return Ok(d),
        Err(e) if e.is_instance_of::<PyValueError>(py) => {}
        Err(e) => return Err(e),
    }
    let parsed = attr(py, "dateutil.parser", "parse")?.call(
        (value,),
        Some(&kw(
            py,
            &[("dayfirst", parse_day_first.into_bound_py_any(py)?)],
        )?),
    );
    match parsed {
        Ok(d) => d.call_method0("date"),
        Err(e) if e.is_instance(py, &parser_error(py)?) => {
            let msg = tr_s(py, "{} is not a valid date string.")?;
            let msg: String = s(py, &msg)
                .call_method1("format", (frappe(py)?.getattr("bold")?.call1((value,))?,))?
                .extract()?;
            Err(throw(py, &msg, None, Some(&tr_s(py, "Invalid Date")?)))
        }
        Err(e) => Err(e),
    }
}

#[pyfunction]
#[pyo3(signature = (string_date = None, parse_day_first = None))]
fn getdate<'py>(
    py: Python<'py>,
    string_date: Option<Bound<'py, PyAny>>,
    parse_day_first: Option<Bound<'py, PyAny>>,
) -> R<'py> {
    getdate_impl(
        py,
        string_date.as_ref(),
        truthy_or(&parse_day_first, false)?,
    )
}

/// `get_datetime` (frappe:frappe/utils/data.py:151-186).
pub(crate) fn get_datetime_impl<'py>(py: Python<'py>, value: Option<&Bound<'py, PyAny>>) -> R<'py> {
    let Some(value) = value.filter(|v| !v.is_none()) else {
        return now_datetime_impl(py);
    };
    if is_datetime(value) || value.is_instance_of::<PyDelta>() {
        return Ok(value.clone());
    }
    let datetime = dtm(py)?.getattr("datetime")?;
    if value.is_instance_of::<PyList>() || value.is_instance_of::<PyTuple>() {
        return datetime.call1((value,));
    }
    if is_date(value) {
        return datetime.call_method1("combine", (value, dtm(py)?.getattr("time")?.call0()?));
    }
    if is_invalid_date_string(value)? {
        return Ok(none(py));
    }
    match datetime.call_method1("fromisoformat", (value,)) {
        Ok(d) => Ok(d),
        Err(e) if e.is_instance_of::<PyValueError>(py) => {
            attr(py, "dateutil.parser", "parse")?.call1((value,))
        }
        Err(e) => Err(e),
    }
}

#[pyfunction]
#[pyo3(signature = (datetime_str = None))]
fn get_datetime<'py>(py: Python<'py>, datetime_str: Option<Bound<'py, PyAny>>) -> R<'py> {
    get_datetime_impl(py, datetime_str.as_ref())
}

/// `parse_timedelta` (frappe:frappe/utils/data.py:2882-2889) with stock's two patterns
/// (`TIMEDELTA_DAY_PATTERN`, `TIMEDELTA_BASE_PATTERN`, :70-73), matched from the start.
fn parse_timedelta<'py>(py: Python<'py>, text: &str) -> R<'py> {
    fn digits(t: &str) -> usize {
        t.chars()
            .take_while(|c| c.is_ascii_digit())
            .map(char::len_utf8)
            .sum()
    }
    fn seconds(t: &str) -> usize {
        if !t.starts_with(|c: char| c.is_ascii_digit()) {
            return 0;
        }
        1 + t[1..]
            .chars()
            .take_while(|c| c.is_ascii_digit() || *c == '.' || *c == '+')
            .map(char::len_utf8)
            .sum::<usize>()
    }
    // hours:minutes:seconds at the start of `t`.
    fn hms(t: &str) -> Option<(&str, &str, &str)> {
        let h = digits(t);
        if h == 0 || !t[h..].starts_with(':') {
            return None;
        }
        let r = &t[h + 1..];
        let m = digits(r);
        if m == 0 || !r[m..].starts_with(':') {
            return None;
        }
        let r2 = &r[m + 1..];
        let sec = seconds(r2);
        (sec > 0).then(|| (&t[..h], &r[..m], &r2[..sec]))
    }
    if text.chars().any(|c| c.is_numeric() && !c.is_ascii_digit()) {
        return Err(crate::utils::not_built(
            "parse_timedelta of non-ASCII digits",
            "frappe:frappe/utils/data.py:2882",
        ));
    }
    let groups: Option<Vec<(&str, &str)>> = if text.contains("day") {
        let d: usize = text
            .chars()
            .take_while(|c| c.is_ascii_digit() || *c == '-')
            .map(char::len_utf8)
            .sum();
        let rest = &text[d..];
        (|| {
            if d == 0 {
                return None;
            }
            let rest = rest.strip_prefix(" day")?;
            let rest = rest.trim_start_matches('s');
            let rest = rest.strip_prefix(", ")?;
            let (h, m, sec) = hms(rest)?;
            Some(vec![
                ("days", &text[..d]),
                ("hours", h),
                ("minutes", m),
                ("seconds", sec),
            ])
        })()
    } else {
        hms(text).map(|(h, m, sec)| vec![("hours", h), ("minutes", m), ("seconds", sec)])
    };
    let Some(groups) = groups else {
        return Err(pyo3::exceptions::PyAttributeError::new_err(
            "'NoneType' object has no attribute 'groupdict'",
        ));
    };
    let kwargs = PyDict::new(py);
    for (k, v) in groups {
        kwargs.set_item(k, builtin(py, "float")?.call1((v,))?)?;
    }
    dtm(py)?.getattr("timedelta")?.call((), Some(&kwargs))
}

fn hms_delta<'py>(py: Python<'py>, t: &Bound<'py, PyAny>) -> R<'py> {
    dtm(py)?.getattr("timedelta")?.call(
        (),
        Some(&kw(
            py,
            &[
                ("hours", t.getattr("hour")?),
                ("minutes", t.getattr("minute")?),
                ("seconds", t.getattr("second")?),
                ("microseconds", t.getattr("microsecond")?),
            ],
        )?),
    )
}

/// Whether a dateutil `ParserError` is one stock answers with `parse_timedelta`:
/// `"day" in e.args[1] or "hour must be in" in e.args[0]` (frappe:frappe/utils/data.py:178,630).
fn wants_timedelta(py: Python<'_>, e: &PyErr) -> PyResult<bool> {
    let args = e.value(py).getattr("args")?;
    let second = args.get_item(1)?;
    if second.contains("day")? {
        return Ok(true);
    }
    args.get_item(0)?.contains("hour must be in")
}

/// `get_timedelta` (frappe:frappe/utils/data.py:188-218).
#[pyfunction]
fn get_timedelta<'py>(py: Python<'py>, time: &Bound<'py, PyAny>) -> R<'py> {
    if time.is_instance_of::<PyDelta>() {
        return Ok(time.clone());
    }
    let time = if time.is_truthy()? {
        time.clone()
    } else {
        s(py, "0:0:0")
    };
    let attempt = || -> R<'py> {
        match attr(py, "dateutil.parser", "parse")?.call1((&time,)) {
            Ok(t) => hms_delta(py, &t),
            Err(e) if e.is_instance(py, &parser_error(py)?) => {
                if wants_timedelta(py, &e)? {
                    parse_timedelta(py, &time.extract::<String>()?)
                } else {
                    Err(e)
                }
            }
            Err(e) => Err(e),
        }
    };
    match attempt() {
        Ok(v) => Ok(v),
        Err(e) if crate::may_swallow(py, &e) => Ok(none(py)),
        Err(e) => Err(e),
    }
}

/// `to_timedelta` (frappe:frappe/utils/data.py:221-236).
#[pyfunction]
fn to_timedelta<'py>(py: Python<'py>, time_str: Bound<'py, PyAny>) -> R<'py> {
    to_timedelta_impl(py, time_str)
}

fn to_timedelta_impl<'py>(py: Python<'py>, time_str: Bound<'py, PyAny>) -> R<'py> {
    let value = if time_str.is_instance_of::<PyTime>() {
        time_str.str()?.into_any()
    } else {
        time_str
    };
    if value.is_instance_of::<PyString>() {
        let t = attr(py, "dateutil.parser", "parse")?.call1((&value,))?;
        return hms_delta(py, &t);
    }
    Ok(value)
}

/// `get_time` (frappe:frappe/utils/data.py:642-665).
fn get_time_impl<'py>(py: Python<'py>, value: &Bound<'py, PyAny>) -> R<'py> {
    if is_datetime(value) {
        return value.call_method0("time");
    }
    if value.is_instance_of::<PyTime>() {
        return Ok(value.clone());
    }
    let min = || dtm(py)?.getattr("datetime")?.getattr("min");
    if value.is_instance_of::<PyDelta>() {
        return min()?.add(value)?.call_method0("time");
    }
    match dtm(py)?
        .getattr("time")?
        .call_method1("fromisoformat", (value,))
    {
        Ok(t) => return Ok(t),
        Err(e) if e.is_instance_of::<PyValueError>(py) => {}
        Err(e) => return Err(e),
    }
    match attr(py, "dateutil.parser", "parse")?.call1((value,)) {
        Ok(t) => t.call_method0("time"),
        Err(e) if e.is_instance(py, &parser_error(py)?) => {
            if wants_timedelta(py, &e)? {
                min()?
                    .add(parse_timedelta(py, &value.extract::<String>()?)?)?
                    .call_method0("time")
            } else {
                Err(e)
            }
        }
        Err(e) => Err(e),
    }
}

#[pyfunction]
fn get_time<'py>(py: Python<'py>, time_str: Bound<'py, PyAny>) -> R<'py> {
    get_time_impl(py, &time_str)
}

/// `get_datetime_str` and `get_date_str` (frappe:frappe/utils/data.py:668-679).
#[pyfunction]
fn get_datetime_str<'py>(py: Python<'py>, datetime_obj: Bound<'py, PyAny>) -> R<'py> {
    let v = if datetime_obj.is_instance_of::<PyString>() {
        get_datetime_impl(py, Some(&datetime_obj))?
    } else {
        datetime_obj
    };
    strftime(&v, DATETIME_FORMAT)
}

#[pyfunction]
fn get_date_str<'py>(py: Python<'py>, date_obj: Bound<'py, PyAny>) -> R<'py> {
    let v = if date_obj.is_instance_of::<PyString>() {
        get_datetime_impl(py, Some(&date_obj))?
    } else {
        date_obj
    };
    strftime(&v, DATE_FORMAT)
}

// ---- arithmetic ------------------------------------------------------------------------------------

/// `add_to_date` (frappe:frappe/utils/data.py:283-322); the shift is dateutil's `relativedelta`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn add_to_date_impl<'py>(
    py: Python<'py>,
    date: Option<Bound<'py, PyAny>>,
    shifts: &[(&str, Bound<'py, PyAny>)],
    as_string: bool,
    as_datetime: bool,
) -> R<'py> {
    let mut as_string = as_string;
    let mut as_datetime = as_datetime;
    let mut date = match date.filter(|d| !d.is_none()) {
        Some(d) => d,
        None => now_datetime_impl(py)?,
    };
    if shifts
        .iter()
        .any(|(k, v)| *k == "hours" && v.is_truthy().unwrap_or(false))
    {
        as_datetime = true;
    }
    if date.is_instance_of::<PyString>() {
        as_string = true;
        if date.contains(" ")? {
            as_datetime = true;
        }
        date = match get_datetime_impl(py, Some(&date)) {
            Ok(d) => d,
            Err(e) if e.is_instance(py, &parser_error(py)?) => {
                return Err(throw(
                    py,
                    &tr_s(py, "Please select a valid date filter")?,
                    None,
                    Some(&tr_s(py, "Invalid Date")?),
                ));
            }
            Err(e) => return Err(e),
        };
    }
    let delta =
        attr(py, "dateutil.relativedelta", "relativedelta")?.call((), Some(&kw(py, shifts)?))?;
    let date = date.add(delta)?;
    if as_string {
        strftime(
            &date,
            if as_datetime {
                DATETIME_FORMAT
            } else {
                DATE_FORMAT
            },
        )
    } else {
        Ok(date)
    }
}

#[pyfunction]
#[pyo3(signature = (date = None, years = None, months = None, weeks = None, days = None, hours = None, minutes = None, seconds = None, as_string = None, as_datetime = None))]
#[allow(clippy::too_many_arguments)]
fn add_to_date<'py>(
    py: Python<'py>,
    date: Option<Bound<'py, PyAny>>,
    years: Option<Bound<'py, PyAny>>,
    months: Option<Bound<'py, PyAny>>,
    weeks: Option<Bound<'py, PyAny>>,
    days: Option<Bound<'py, PyAny>>,
    hours: Option<Bound<'py, PyAny>>,
    minutes: Option<Bound<'py, PyAny>>,
    seconds: Option<Bound<'py, PyAny>>,
    as_string: Option<Bound<'py, PyAny>>,
    as_datetime: Option<Bound<'py, PyAny>>,
) -> R<'py> {
    let zero = || 0i64.into_bound_py_any(py);
    let shifts = [
        ("years", years.map_or_else(zero, Ok)?),
        ("months", months.map_or_else(zero, Ok)?),
        ("weeks", weeks.map_or_else(zero, Ok)?),
        ("days", days.map_or_else(zero, Ok)?),
        ("hours", hours.map_or_else(zero, Ok)?),
        ("minutes", minutes.map_or_else(zero, Ok)?),
        ("seconds", seconds.map_or_else(zero, Ok)?),
    ];
    add_to_date_impl(
        py,
        date,
        &shifts,
        truthy_or(&as_string, false)?,
        truthy_or(&as_datetime, false)?,
    )
}

fn add_one<'py>(
    py: Python<'py>,
    date: Bound<'py, PyAny>,
    unit: &str,
    n: Bound<'py, PyAny>,
) -> R<'py> {
    let zero = 0i64.into_bound_py_any(py)?;
    let shifts: Vec<(&str, Bound<'py, PyAny>)> = [
        "years", "months", "weeks", "days", "hours", "minutes", "seconds",
    ]
    .iter()
    .map(|k| (*k, if *k == unit { n.clone() } else { zero.clone() }))
    .collect();
    add_to_date_impl(py, Some(date), &shifts, false, false)
}

/// `add_days`, `add_months`, `add_years` (frappe:frappe/utils/data.py:325-337).
#[pyfunction]
fn add_days<'py>(py: Python<'py>, date: Bound<'py, PyAny>, days: Bound<'py, PyAny>) -> R<'py> {
    add_one(py, date, "days", days)
}

#[pyfunction]
fn add_months<'py>(py: Python<'py>, date: Bound<'py, PyAny>, months: Bound<'py, PyAny>) -> R<'py> {
    add_one(py, date, "months", months)
}

#[pyfunction]
fn add_years<'py>(py: Python<'py>, date: Bound<'py, PyAny>, years: Bound<'py, PyAny>) -> R<'py> {
    add_one(py, date, "years", years)
}

/// `days_diff` and `date_diff` (frappe:frappe/utils/data.py:340-347).
#[pyfunction]
fn days_diff<'py>(
    py: Python<'py>,
    string_ed_date: Bound<'py, PyAny>,
    string_st_date: Bound<'py, PyAny>,
) -> R<'py> {
    let a = getdate_impl(py, Some(&string_ed_date), false)?;
    let b = getdate_impl(py, Some(&string_st_date), false)?;
    if is_date(&a) && is_date(&b) && !is_datetime(&a) && !is_datetime(&b) {
        return (cal::to_ordinal(ymd(&a)?) - cal::to_ordinal(ymd(&b)?)).into_bound_py_any(py);
    }
    a.sub(b)?.getattr("days")
}

/// `month_diff` (frappe:frappe/utils/data.py:350-354).
#[pyfunction]
fn month_diff<'py>(
    py: Python<'py>,
    string_ed_date: Bound<'py, PyAny>,
    string_st_date: Bound<'py, PyAny>,
) -> PyResult<i64> {
    let ed = getdate_impl(py, Some(&string_ed_date), false)?;
    let st = getdate_impl(py, Some(&string_st_date), false)?;
    let (ey, em): (i64, i64) = (
        ed.getattr("year")?.extract()?,
        ed.getattr("month")?.extract()?,
    );
    let (sy, sm): (i64, i64) = (
        st.getattr("year")?.extract()?,
        st.getattr("month")?.extract()?,
    );
    Ok((ey - sy) * 12 + em - sm + 1)
}

/// `time_diff` (frappe:frappe/utils/data.py:357-359).
fn time_diff_impl<'py>(py: Python<'py>, a: &Bound<'py, PyAny>, b: &Bound<'py, PyAny>) -> R<'py> {
    get_datetime_impl(py, Some(a))?.sub(get_datetime_impl(py, Some(b))?)
}

#[pyfunction]
fn time_diff<'py>(
    py: Python<'py>,
    string_ed_date: Bound<'py, PyAny>,
    string_st_date: Bound<'py, PyAny>,
) -> R<'py> {
    time_diff_impl(py, &string_ed_date, &string_st_date)
}

#[pyfunction]
fn time_diff_in_seconds<'py>(
    py: Python<'py>,
    string_ed_date: Bound<'py, PyAny>,
    string_st_date: Bound<'py, PyAny>,
) -> R<'py> {
    time_diff_impl(py, &string_ed_date, &string_st_date)?.call_method0("total_seconds")
}

/// `time_diff_in_hours` (frappe:frappe/utils/data.py:367-369).
#[pyfunction]
fn time_diff_in_hours<'py>(
    py: Python<'py>,
    string_ed_date: Bound<'py, PyAny>,
    string_st_date: Bound<'py, PyAny>,
) -> PyResult<f64> {
    let secs: f64 = time_diff_impl(py, &string_ed_date, &string_st_date)?
        .call_method0("total_seconds")?
        .extract()?;
    frappe_core::utils::num::py_round(secs / 3600.0, 6).map_err(|e| crate::utils::raise(py, e))
}

// ---- calendar ----------------------------------------------------------------------------------

/// `get_first_day` (frappe:frappe/utils/data.py:471-487).
fn first_day_impl<'py>(
    py: Python<'py>,
    dt: &Bound<'py, PyAny>,
    d_years: &Bound<'py, PyAny>,
    d_months: &Bound<'py, PyAny>,
) -> R<'py> {
    let date = getdate_impl(py, Some(dt), false)?;
    let from = ymd_from(&date, "month")?;
    let ints = (
        d_years.is_instance_of::<PyInt>(),
        d_months.is_instance_of::<PyInt>(),
    );
    if let (true, true, Ok(dy), Ok(dm)) = (
        ints.0,
        ints.1,
        d_years.extract::<i64>(),
        d_months.extract::<i64>(),
    ) {
        if let Some((y, m)) = cal::first_day(from, dy, dm) {
            return make_date(py, (y, m, 1));
        }
    }
    // Other operands, and years or months past 64 bits: stock's own arithmetic, so its errors are Python's.
    let total = date.getattr("month")?.add(d_months)?.sub(1)?;
    let (overflow, month): (Bound<'py, PyAny>, Bound<'py, PyAny>) =
        builtin(py, "divmod")?.call1((total, 12))?.extract()?;
    let year = date.getattr("year")?.add(d_years)?.add(overflow)?;
    dtm(py)?.getattr("date")?.call1((year, month.add(1)?, 1))
}

#[pyfunction]
#[pyo3(signature = (dt, d_years, d_months, as_str = None))]
fn get_first_day<'py>(
    py: Python<'py>,
    dt: Bound<'py, PyAny>,
    d_years: Bound<'py, PyAny>,
    d_months: Bound<'py, PyAny>,
    as_str: Option<Bound<'py, PyAny>>,
) -> R<'py> {
    let d = first_day_impl(py, &dt, &d_years, &d_months)?;
    as_str_or(d, truthy_or(&as_str, false)?)
}

/// `get_last_day` (frappe:frappe/utils/data.py:576-581).
fn last_day_impl<'py>(py: Python<'py>, dt: &Bound<'py, PyAny>) -> R<'py> {
    let first = first_day_impl(
        py,
        dt,
        &0i64.into_bound_py_any(py)?,
        &1i64.into_bound_py_any(py)?,
    )?;
    shift_days(py, ymd(&first)?, -1)
}

#[pyfunction]
fn get_last_day<'py>(py: Python<'py>, dt: Bound<'py, PyAny>) -> R<'py> {
    last_day_impl(py, &dt)
}

/// `is_last_day_of_the_month` (frappe:frappe/utils/data.py:584-587).
#[pyfunction]
fn is_last_day_of_the_month<'py>(py: Python<'py>, dt: Bound<'py, PyAny>) -> PyResult<bool> {
    let last = last_day_impl(py, &dt)?;
    getdate_impl(py, Some(&dt), false)?.eq(getdate_impl(py, Some(&last), false)?)
}

/// `get_quarter_start` (frappe:frappe/utils/data.py:499-508).
#[pyfunction]
#[pyo3(signature = (dt = None, as_str = None))]
fn get_quarter_start<'py>(
    py: Python<'py>,
    dt: Option<Bound<'py, PyAny>>,
    as_str: Option<Bound<'py, PyAny>>,
) -> R<'py> {
    let date = getdate_impl(py, dt.as_ref(), false)?;
    as_str_or(
        make_date(py, cal::quarter_start(ymd_from(&date, "month")?))?,
        truthy_or(&as_str, false)?,
    )
}

/// `get_quarter_ending` (frappe:frappe/utils/data.py:600-618): stock walks the quarter ends
/// through `getdate(f"{year}-{month}-01")`.
fn quarter_ending_impl<'py>(py: Python<'py>, date: Option<&Bound<'py, PyAny>>) -> R<'py> {
    let mut date = getdate_impl(py, date, false)?;
    let year: i64 = date.getattr("year")?.extract()?;
    for month in [3, 6, 9, 12] {
        let start = getdate_impl(py, Some(&s(py, &format!("{year}-{month}-01"))), false)?;
        let end = getdate_impl(py, Some(&last_day_impl(py, &start)?), false)?;
        if date.le(&end)? {
            date = end;
            break;
        }
    }
    Ok(date)
}

#[pyfunction]
#[pyo3(signature = (date = None, as_str = None))]
fn get_quarter_ending<'py>(
    py: Python<'py>,
    date: Option<Bound<'py, PyAny>>,
    as_str: Option<Bound<'py, PyAny>>,
) -> R<'py> {
    as_str_or(
        quarter_ending_impl(py, date.as_ref())?,
        truthy_or(&as_str, false)?,
    )
}

/// `get_year_start` (frappe:frappe/utils/data.py:551-555).
#[pyfunction]
#[pyo3(signature = (dt, as_str = None))]
fn get_year_start<'py>(
    py: Python<'py>,
    dt: Bound<'py, PyAny>,
    as_str: Option<Bound<'py, PyAny>>,
) -> R<'py> {
    let d = getdate_impl(py, Some(&dt), false)?;
    as_str_or(
        make_date(py, (ymd(&d)?.0, 1, 1))?,
        truthy_or(&as_str, false)?,
    )
}

/// `get_year_ending` (frappe:frappe/utils/data.py:630-639).
fn year_ending_impl<'py>(py: Python<'py>, date: Option<&Bound<'py, PyAny>>) -> R<'py> {
    let d = getdate_impl(py, date, false)?;
    let next = make_date(py, (ymd(&d)?.0 + 1, 1, 1))?;
    shift_days(py, ymd(&next)?, -1)
}

#[pyfunction]
#[pyo3(signature = (date = None, as_str = None))]
fn get_year_ending<'py>(
    py: Python<'py>,
    date: Option<Bound<'py, PyAny>>,
    as_str: Option<Bound<'py, PyAny>>,
) -> R<'py> {
    as_str_or(
        year_ending_impl(py, date.as_ref())?,
        truthy_or(&as_str, false)?,
    )
}

/// `get_start_of_week_index` (frappe:frappe/utils/data.py:107-108).
fn start_of_week_index(py: Python<'_>) -> PyResult<i64> {
    let v = locale_value(py, "first_day_of_the_week")?;
    let name = if v.is_truthy()? {
        pystr(&v)?
    } else {
        "Sunday".into()
    };
    cal::weekday_index(&name).ok_or_else(|| PyKeyError::new_err(name))
}

/// `get_first_day_of_week` (frappe:frappe/utils/data.py:518-525).
fn first_day_of_week_impl<'py>(py: Python<'py>, dt: &Bound<'py, PyAny>) -> R<'py> {
    let d = ymd_from(&getdate_impl(py, Some(dt), false)?, "weekday")?;
    let offset = cal::week_start_offset_days(d, start_of_week_index(py)?);
    shift_days(py, d, -offset)
}

#[pyfunction]
#[pyo3(signature = (dt, as_str = None))]
fn get_first_day_of_week<'py>(
    py: Python<'py>,
    dt: Bound<'py, PyAny>,
    as_str: Option<Bound<'py, PyAny>>,
) -> R<'py> {
    as_str_or(first_day_of_week_impl(py, &dt)?, truthy_or(&as_str, false)?)
}

/// `get_last_day_of_week` (frappe:frappe/utils/data.py:566-573).
fn last_day_of_week_impl<'py>(py: Python<'py>, dt: &Bound<'py, PyAny>) -> R<'py> {
    let first = first_day_of_week_impl(py, dt)?;
    shift_days(py, ymd(&first)?, 6)
}

/// `get_weekdays` (frappe:frappe/utils/data.py:873-878).
#[pyfunction]
fn get_weekdays() -> Vec<&'static str> {
    cal::WEEKDAYS.to_vec()
}

/// `get_weekday` (frappe:frappe/utils/data.py:881-893).
#[pyfunction]
#[pyo3(signature = (datetime = None))]
fn get_weekday<'py>(
    py: Python<'py>,
    datetime: Option<Bound<'py, PyAny>>,
) -> PyResult<&'static str> {
    let mut d = match datetime.filter(|d| d.is_truthy().unwrap_or(true)) {
        Some(d) => d,
        None => now_datetime_impl(py)?,
    };
    if d.is_instance_of::<PyString>() {
        d = get_datetime_impl(py, Some(&d))?;
    }
    let index: usize = d.call_method0("weekday")?.extract()?;
    Ok(cal::WEEKDAYS[index])
}

/// One end of a timespan: today shifted (dateutil's `relativedelta` on a date), then anchored.
fn timespan_end<'py>(
    py: Python<'py>,
    today: Ymd,
    ((years, months, days), anchor): cal::End,
) -> R<'py> {
    let shifted = match cal::add_ymd(today, years, months, days) {
        Ok(v) => v,
        // Out of range: dateutil's own addition raises the error stock raises.
        Err(_) => {
            let delta = attr(py, "dateutil.relativedelta", "relativedelta")?.call(
                (),
                Some(&kw(
                    py,
                    &[
                        ("years", years.into_bound_py_any(py)?),
                        ("months", months.into_bound_py_any(py)?),
                        ("days", days.into_bound_py_any(py)?),
                    ],
                )?),
            )?;
            ymd(&make_date(py, today)?.add(delta)?)?
        }
    };
    let d = make_date(py, shifted)?;
    match anchor {
        Anchor::Day => Ok(d),
        Anchor::WeekStart => first_day_of_week_impl(py, &d),
        Anchor::WeekEnd => last_day_of_week_impl(py, &d),
        Anchor::MonthStart => make_date(py, (shifted.0, shifted.1, 1)),
        Anchor::MonthEnd => last_day_impl(py, &d),
        Anchor::QuarterStart => make_date(py, cal::quarter_start(shifted)),
        Anchor::QuarterEnd => make_date(py, cal::quarter_end(shifted)),
        Anchor::YearStart => make_date(py, (shifted.0, 1, 1)),
        Anchor::YearEnd => year_ending_impl(py, Some(&d)),
    }
}

/// `get_timespan_date_range` (frappe:frappe/utils/data.py:910-1006).
#[pyfunction]
fn get_timespan_date_range<'py>(py: Python<'py>, timespan: Bound<'py, PyAny>) -> R<'py> {
    let today = getdate_impl(py, None, false)?;
    let span: Option<String> = timespan.extract().ok();
    let Some((a, b)) = span.as_deref().and_then(cal::timespan) else {
        return Ok(none(py));
    };
    let t = ymd(&today)?;
    Ok(PyTuple::new(py, [timespan_end(py, t, a)?, timespan_end(py, t, b)?])?.into_any())
}

// ---- formatting ----------------------------------------------------------------------------------

/// `get_user_date_format` and `get_user_time_format` (frappe:frappe/utils/data.py:692-708),
/// cached on `frappe.local` as stock caches them.
fn user_format(py: Python<'_>, attr_name: &str, key: &str, default: &str) -> PyResult<String> {
    let local = local(py)?;
    let current = local.getattr_opt(attr_name)?;
    if let Some(v) = current.filter(|v| !v.is_none()) {
        return pystr(&v);
    }
    let v = locale_value(py, key)?;
    let v = if v.is_truthy()? {
        pystr(&v)?
    } else {
        default.to_string()
    };
    local.setattr(attr_name, &v)?;
    Ok(v)
}

pub(crate) fn user_date_format(py: Python<'_>) -> PyResult<String> {
    user_format(py, "user_date_format", "date_format", "yyyy-mm-dd")
}

fn user_time_format(py: Python<'_>) -> PyResult<String> {
    user_format(py, "user_time_format", "time_format", "HH:mm:ss")
}

/// `(frappe.local.lang or default).replace("-", "_")`.
fn babel_locale(py: Python<'_>, default: &str) -> PyResult<String> {
    let lang = local(py)?.getattr("lang")?;
    let lang = if lang.is_truthy()? {
        pystr(&lang)?
    } else {
        default.to_string()
    };
    Ok(lang.replace('-', "_"))
}

fn babel_fallback(py: Python<'_>, e: &PyErr) -> PyResult<bool> {
    Ok(
        e.is_instance(py, &attr(py, "babel.core", "UnknownLocaleError")?)
            || e.is_instance_of::<PyValueError>(py),
    )
}

/// `format_date` (frappe:frappe/utils/data.py:711-743).
#[pyfunction]
#[pyo3(signature = (string_date = None, format_string = None, parse_day_first = None))]
fn format_date<'py>(
    py: Python<'py>,
    string_date: Option<Bound<'py, PyAny>>,
    format_string: Option<Bound<'py, PyAny>>,
    parse_day_first: Option<Bound<'py, PyAny>>,
) -> R<'py> {
    let Some(value) = string_date.filter(|v| v.is_truthy().unwrap_or(true)) else {
        return Ok(s(py, ""));
    };
    let date = getdate_impl(py, Some(&value), truthy_or(&parse_day_first, false)?)?;
    let fmt = match format_string.filter(|f| f.is_truthy().unwrap_or(false)) {
        Some(f) => pystr(&f)?,
        None => user_date_format(py)?,
    };
    let fmt = fmt.replace("mm", "MM").replace('Y', "y");
    let result = attr(py, "babel.dates", "format_date")?.call(
        (&date, &fmt),
        Some(&kw(py, &[("locale", s(py, &babel_locale(py, "")?))])?),
    );
    match result {
        Ok(v) => Ok(v),
        Err(e) if babel_fallback(py, &e)? => {
            let fallback = fmt
                .replace("MM", "%m")
                .replace("dd", "%d")
                .replace("yyyy", "%Y");
            strftime(&date, &fallback)
        }
        Err(e) => Err(e),
    }
}

/// `format_time` (frappe:frappe/utils/data.py:745-770).
#[pyfunction]
#[pyo3(signature = (time_string = None, format_string = None))]
fn format_time<'py>(
    py: Python<'py>,
    time_string: Option<Bound<'py, PyAny>>,
    format_string: Option<Bound<'py, PyAny>>,
) -> R<'py> {
    let Some(value) = time_string.filter(|v| v.is_truthy().unwrap_or(true)) else {
        return Ok(s(py, ""));
    };
    let time = get_time_impl(py, &value)?;
    let fmt = match format_string.filter(|f| f.is_truthy().unwrap_or(false)) {
        Some(f) => f,
        None => s(py, &user_time_format(py)?),
    };
    let result = attr(py, "babel.dates", "format_time")?.call(
        (&time, fmt),
        Some(&kw(py, &[("locale", s(py, &babel_locale(py, "")?))])?),
    );
    match result {
        Ok(v) => Ok(v),
        Err(e) if babel_fallback(py, &e)? => strftime(&time, "%H:%M:%S"),
        Err(e) => Err(e),
    }
}

/// `format_datetime` (frappe:frappe/utils/data.py:773-798).
#[pyfunction]
#[pyo3(signature = (datetime_string, format_string = None))]
fn format_datetime<'py>(
    py: Python<'py>,
    datetime_string: Bound<'py, PyAny>,
    format_string: Option<Bound<'py, PyAny>>,
) -> R<'py> {
    if !datetime_string.is_truthy()? {
        return Ok(none(py));
    }
    let value = get_datetime_impl(py, Some(&datetime_string))?;
    let fmt = match format_string.filter(|f| f.is_truthy().unwrap_or(false)) {
        Some(f) => f,
        None => s(
            py,
            &format!(
                "{} {}",
                user_date_format(py)?.replace("mm", "MM"),
                user_time_format(py)?
            ),
        ),
    };
    let result = attr(py, "babel.dates", "format_datetime")?.call(
        (&value, fmt),
        Some(&kw(py, &[("locale", s(py, &babel_locale(py, "")?))])?),
    );
    match result {
        Ok(v) => Ok(v),
        Err(e) if babel_fallback(py, &e)? => strftime(&value, "%Y-%m-%d %H:%M:%S"),
        Err(e) => Err(e),
    }
}

/// `global_date_format` (frappe:frappe/utils/data.py:1009-1014).
#[pyfunction]
#[pyo3(signature = (date, format))]
fn global_date_format<'py>(
    py: Python<'py>,
    date: Bound<'py, PyAny>,
    format: Bound<'py, PyAny>,
) -> R<'py> {
    let d = getdate_impl(py, Some(&date), false)?;
    attr(py, "babel.dates", "format_date")?.call(
        (d,),
        Some(&kw(
            py,
            &[
                ("locale", s(py, &babel_locale(py, "en")?)),
                ("format", format),
            ],
        )?),
    )
}

/// `pretty_date` (frappe:frappe/utils/data.py:1862-1881).
#[pyfunction]
#[pyo3(signature = (iso_datetime, mini = None))]
fn pretty_date<'py>(
    py: Python<'py>,
    iso_datetime: Bound<'py, PyAny>,
    mini: Option<Bound<'py, PyAny>>,
) -> R<'py> {
    if !iso_datetime.is_truthy()? {
        return Ok(s(py, ""));
    }
    let value = if iso_datetime.is_instance_of::<PyString>() {
        get_datetime_impl(py, Some(&iso_datetime))?
    } else {
        iso_datetime
    };
    let now = now_datetime_impl(py)?;
    let lang = local(py)?.getattr("lang")?;
    let locale = if lang.is_truthy()? {
        s(py, &pystr(&lang)?.replace('-', "_"))
    } else {
        none(py)
    };
    let mini = truthy_or(&mini, false)?;
    attr(py, "babel.dates", "format_timedelta")?.call(
        (value.sub(now)?,),
        Some(&kw(
            py,
            &[
                ("add_direction", (!mini).into_bound_py_any(py)?),
                ("locale", locale),
                ("format", s(py, if mini { "narrow" } else { "long" })),
            ],
        )?),
    )
}

/// `guess_date_format` (frappe:frappe/utils/data.py:2678-2761): the first of stock's formats
/// `datetime.strptime` accepts.
#[pyfunction]
fn guess_date_format<'py>(
    py: Python<'py>,
    date_string: Bound<'py, PyAny>,
) -> PyResult<Option<String>> {
    let strptime = dtm(py)?.getattr("datetime")?.getattr("strptime")?;
    let first = |text: &Bound<'py, PyAny>, formats: &[&str]| -> PyResult<Option<String>> {
        for f in formats {
            match crate::imports::in_frame(&strptime, &[text.clone(), s(py, f)]) {
                Ok(_) => return Ok(Some(f.to_string())),
                Err(e) if e.is_instance_of::<PyValueError>(py) => continue,
                Err(e) => return Err(e),
            }
        }
        Ok(None)
    };
    let text = date_string.call_method0("strip")?;
    if let Some(f) = first(&text, &cal::GUESS_DATE_FORMATS)? {
        return Ok(Some(f));
    }
    if let Some(f) = first(&text, &cal::GUESS_TIME_FORMATS)? {
        return Ok(Some(f));
    }
    if text.contains(" ")? {
        let parts = text.call_method1("split", (" ", 1))?;
        let (d, t) = (parts.get_item(0)?, parts.get_item(1)?);
        let df = first(&d, &cal::GUESS_DATE_FORMATS)?.unwrap_or_default();
        let tf = first(&t, &cal::GUESS_TIME_FORMATS)?.unwrap_or_default();
        if !df.is_empty() && !tf.is_empty() {
            return Ok(Some(format!("{df} {tf}").trim().to_string()));
        }
    }
    Ok(None)
}

// ---- dateutils ---------------------------------------------------------------------------------

/// `user_to_str` (frappe:frappe/utils/dateutils.py:26-36).
fn user_to_str<'py>(
    py: Python<'py>,
    date: &Bound<'py, PyAny>,
    date_format: Option<&str>,
) -> R<'py> {
    if !date.is_truthy()? {
        return Ok(date.clone());
    }
    let fmt = match date_format {
        Some(f) => f.to_string(),
        None => user_date_format(py)?,
    };
    let Some((_, pattern)) = cal::USER_DATE_FORMATS.iter().find(|(k, _)| *k == fmt) else {
        return Err(PyKeyError::new_err(fmt));
    };
    let strptime = dtm(py)?.getattr("datetime")?.getattr("strptime")?;
    match crate::imports::in_frame(&strptime, &[date.clone(), s(py, pattern)]) {
        Ok(d) => strftime(&d, "%Y-%m-%d"),
        Err(e) if e.is_instance_of::<PyValueError>(py) => Err(PyValueError::new_err(format!(
            "Date {} must be in format {fmt}",
            pystr(date)?
        ))),
        Err(e) => Err(e),
    }
}

/// `parse_date` (frappe:frappe/utils/dateutils.py:39-64).
#[pyfunction]
fn parse_date<'py>(py: Python<'py>, date: Bound<'py, PyAny>) -> R<'py> {
    let mut date = date;
    if date.contains(" ")? {
        date = date.call_method1("split", (" ", 1))?.get_item(0)?;
    }
    let order = cal::parse_date_order(&user_date_format(py)?);
    let mut parsed = none(py);
    for f in order {
        match user_to_str(py, &date, f) {
            Ok(p) => {
                parsed = p;
                if parsed.is_truthy()? {
                    break;
                }
            }
            Err(e) if e.is_instance_of::<PyValueError>(py) => {}
            Err(e) => return Err(e),
        }
    }
    if !parsed.is_truthy()? {
        return Err(pyo3::exceptions::PyException::new_err(format!(
            "Cannot understand date - '{}'.\n\t\t\tTry formatting it like your default format - '{}'",
            pystr(&date)?,
            user_date_format(py)?
        )));
    }
    Ok(parsed)
}

/// `get_from_date_from_timespan` (frappe:frappe/utils/dateutils.py:122-134).
#[pyfunction]
fn get_from_date_from_timespan<'py>(
    py: Python<'py>,
    to_date: Bound<'py, PyAny>,
    timespan: Bound<'py, PyAny>,
) -> R<'py> {
    let span: String = timespan.extract().unwrap_or_default();
    let (years, months, days) = cal::from_date_shift(&span);
    let zero = 0i64.into_bound_py_any(py)?;
    let shifts = [
        ("years", years.into_bound_py_any(py)?),
        ("months", months.into_bound_py_any(py)?),
        ("weeks", zero.clone()),
        ("days", days.into_bound_py_any(py)?),
        ("hours", zero.clone()),
        ("minutes", zero.clone()),
        ("seconds", zero),
    ];
    add_to_date_impl(py, Some(to_date), &shifts, false, true)
}

/// `get_period` (frappe:frappe/utils/dateutils.py:137-147).
#[pyfunction]
#[pyo3(signature = (date, interval))]
fn get_period<'py>(
    py: Python<'py>,
    date: Bound<'py, PyAny>,
    interval: Bound<'py, PyAny>,
) -> R<'py> {
    let date = getdate_impl(py, Some(&date), false)?;
    let months: Vec<Bound<'py, PyAny>> = cal::MONTH_ABBR
        .iter()
        .map(|m| tr(py, &s(py, m)))
        .collect::<PyResult<_>>()?;
    let (y, m, _) = ymd(&date)?;
    let quarter: String = tr(py, &s(py, "Quarter {0} {1}"))?
        .call_method1("format", ((m - 1) / 3 + 1, y))?
        .extract()?;
    let table = PyDict::new(py);
    table.set_item("Daily", strftime(&date, "%d-%m-%y")?)?;
    table.set_item("Weekly", strftime(&date, "%d-%m-%y")?)?;
    table.set_item(
        "Monthly",
        format!("{} {y}", pystr(&months[(m - 1) as usize])?),
    )?;
    table.set_item("Quarterly", quarter)?;
    table.set_item("Yearly", y.to_string())?;
    table.as_any().get_item(interval)
}

/// `get_period_ending` (frappe:frappe/utils/dateutils.py:162-171): every entry is computed, as
/// stock's dict literal computes them, then the one asked for.
#[pyfunction]
fn get_period_ending<'py>(
    py: Python<'py>,
    date: Bound<'py, PyAny>,
    timegrain: Bound<'py, PyAny>,
) -> R<'py> {
    let table = PyDict::new(py);
    table.set_item("Daily", &date)?;
    table.set_item("Weekly", last_day_of_week_impl(py, &date)?)?;
    table.set_item("Monthly", last_day_impl(py, &date)?)?;
    table.set_item("Quarterly", quarter_ending_impl(py, Some(&date))?)?;
    table.set_item("Yearly", year_ending_impl(py, Some(&date))?)?;
    let chosen = table.as_any().get_item(timegrain)?;
    getdate_impl(py, Some(&chosen), false)
}

// ---- cast ----------------------------------------------------------------------------------------

/// `cast` (frappe:frappe/utils/data.py:1062-1108).
#[pyfunction]
#[pyo3(signature = (fieldtype, value = None))]
fn cast<'py>(
    py: Python<'py>,
    fieldtype: Bound<'py, PyAny>,
    value: Option<Bound<'py, PyAny>>,
) -> R<'py> {
    let value = value.unwrap_or_else(|| none(py));
    let ft: Option<String> = fieldtype.extract().ok();
    let Some(ft) = ft else {
        return Ok(value);
    };
    match ft.as_str() {
        "Currency" | "Float" | "Percent" => flt_impl(py, &value, None, None),
        "Int" | "Check" => cint_impl(py, &sbool_impl(py, &value)?, 0i64.into_bound_py_any(py)?),
        "Data" | "Text" | "Small Text" | "Long Text" | "Text Editor" | "Select" | "Link"
        | "Dynamic Link" => cstr_obj(py, &value),
        "Date" => {
            if value.is_truthy()? {
                getdate_impl(py, Some(&value), false)
            } else {
                make_date(py, (1, 1, 1))
            }
        }
        "Datetime" => {
            if value.is_truthy()? {
                get_datetime_impl(py, Some(&value))
            } else {
                Ok(PyDateTime::new(py, 1, 1, 1, 0, 0, 0, 0, None)?.into_any())
            }
        }
        "Time" => get_timedelta(py, &value),
        _ => Ok(value),
    }
}

#[pyfunction(name = "is_invalid_date_string")]
fn is_invalid_date_string_py(date_string: Bound<'_, PyAny>) -> PyResult<bool> {
    is_invalid_date_string(&date_string)
}

/// `cast_fieldtype` (frappe:frappe/utils/data.py:1022-1059), with stock's deprecation notice
/// printed by click's `secho`, as stock prints it.
#[pyfunction]
#[pyo3(signature = (fieldtype, value, show_warning))]
fn cast_fieldtype<'py>(
    py: Python<'py>,
    fieldtype: Bound<'py, PyAny>,
    value: Bound<'py, PyAny>,
    show_warning: Bound<'py, PyAny>,
) -> R<'py> {
    if show_warning.is_truthy()? {
        let message = "Function `frappe.utils.data.cast_fieldtype` has been deprecated in favour of `frappe.utils.data.cast`. Use the newer util for safer type casting.";
        py.module("click")?
            .getattr("secho")?
            .call((message,), Some(&kw(py, &[("fg", s(py, "yellow"))])?))?;
    }
    let ft: Option<String> = fieldtype.extract().ok();
    match ft.as_deref() {
        Some("Currency" | "Float" | "Percent") => flt_impl(py, &value, None, None),
        Some("Int" | "Check") => cint_impl(py, &value, 0i64.into_bound_py_any(py)?),
        Some(
            "Data" | "Text" | "Small Text" | "Long Text" | "Text Editor" | "Select" | "Link"
            | "Dynamic Link",
        ) => cstr_obj(py, &value),
        Some("Date") => getdate_impl(py, Some(&value), false),
        Some("Datetime") => get_datetime_impl(py, Some(&value)),
        Some("Time") => to_timedelta_impl(py, value),
        _ => Ok(value),
    }
}

pub(crate) fn register_dates(m: &Bound<'_, PyModule>) -> PyResult<()> {
    macro_rules! add {
        ($($f:ident),* $(,)?) => { $( m.add_function(wrap_pyfunction!($f, m)?)?; )* };
    }
    add!(
        get_system_timezone,
        now_datetime,
        now,
        nowdate,
        nowtime,
        get_timestamp,
        convert_utc_to_system_timezone,
        getdate,
        get_datetime,
        to_timedelta,
        get_time,
        get_timedelta,
        get_datetime_str,
        get_date_str,
        add_to_date,
        add_days,
        add_months,
        add_years,
        days_diff,
        month_diff,
        time_diff,
        time_diff_in_seconds,
        time_diff_in_hours,
        get_first_day,
        get_last_day,
        is_last_day_of_the_month,
        get_quarter_start,
        get_quarter_ending,
        get_year_start,
        get_year_ending,
        get_first_day_of_week,
        get_weekdays,
        get_weekday,
        get_timespan_date_range,
        format_date,
        format_time,
        format_datetime,
        global_date_format,
        pretty_date,
        guess_date_format,
        parse_date,
        get_from_date_from_timespan,
        get_period,
        get_period_ending,
        cast,
        cast_fieldtype,
        is_invalid_date_string_py,
    );
    Ok(())
}
