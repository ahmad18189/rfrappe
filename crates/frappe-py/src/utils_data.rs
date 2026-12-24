//! BOT-03 batch 1c: the rest of the utilities scripts and expressions are given
//! (`VALID_UTILS`, frappe:frappe/utils/safe_exec.py:1044-1162) that batch 1a had not built, all in
//! frappe:frappe/utils/data.py; and the user, error and asset helpers of
//! frappe:frappe/utils/__init__.py beside them. Where stock calls a function of its own module by
//! name, so does the kernel. The filter types and what compares with them are in `filters.rs`.

use crate::desk_assign::{is_exc, mattr, none, o};
use crate::imports::Modules;
use crate::utils::{
    builtin, cint_impl, cstr_obj, flt_impl, frappe, kw, local, local_opt, not_built, pystr, s, R,
};
use frappe_core::utils::text;
use pyo3::exceptions::{PyAttributeError, PyException, PyIndexError, PyValueError};
use pyo3::prelude::*;
use pyo3::types::{
    PyBytes, PyCFunction, PyDate, PyDelta, PyDict, PyInt, PyList, PyString, PyTuple,
};

const DATA: &str = "frappe.utils.data";
const UTILS: &str = "frappe.utils";

fn sibling<'py>(py: Python<'py>, name: &str) -> R<'py> {
    mattr(py, DATA, name)
}

fn get<'py>(obj: &Bound<'py, PyAny>, key: &str) -> R<'py> {
    obj.call_method1("get", (key,))
}

/// `value or default`.
fn or<'py>(value: Bound<'py, PyAny>, default: &Bound<'py, PyAny>) -> R<'py> {
    Ok(if value.is_truthy()? {
        value
    } else {
        default.clone()
    })
}

fn delta<'py>(py: Python<'py>, unit: &str, value: Bound<'py, PyAny>) -> R<'py> {
    mattr(py, "datetime", "timedelta")?.call((), Some(&kw(py, &[(unit, value)])?))
}

// ---- dates and numbers ---------------------------------------------------------------------------

/// `get_eta` (:384-386).
#[pyfunction]
fn data_get_eta<'py>(
    py: Python<'py>,
    from_time: Bound<'py, PyAny>,
    percent_complete: Bound<'py, PyAny>,
) -> R<'py> {
    let now = sibling(py, "now_datetime")?.call0()?;
    let passed = sibling(py, "time_diff")?
        .call1((now, from_time))?
        .call_method0("total_seconds")?;
    let left = o(py, 100)?
        .sub(&percent_complete)?
        .div(percent_complete)?
        .mul(passed)?;
    Ok(delta(py, "seconds", left)?.str()?.into_any())
}

/// `convert_utc_to_timezone` (:394-401): an unknown zone gives the time back as it was.
#[pyfunction]
fn data_convert_utc_to_timezone<'py>(
    py: Python<'py>,
    utc_timestamp: Bound<'py, PyAny>,
    time_zone: Bound<'py, PyAny>,
) -> R<'py> {
    let zone = mattr(py, "zoneinfo", "ZoneInfo")?;
    let time = if utc_timestamp.getattr("tzinfo")?.is_none() {
        utc_timestamp
            .getattr("replace")?
            .call((), Some(&kw(py, &[("tzinfo", zone.call1(("UTC",))?)])?))?
    } else {
        utc_timestamp
    };
    match zone
        .call1((time_zone,))
        .and_then(|zone| time.call_method1("astimezone", (zone,)))
    {
        Ok(v) => Ok(v),
        Err(e) if e.is_instance(py, &mattr(py, "zoneinfo", "ZoneInfoNotFoundError")?) => Ok(time),
        Err(e) => Err(e),
    }
}

/// `get_datetime_in_timezone` (:404-407).
#[pyfunction]
fn data_get_datetime_in_timezone<'py>(py: Python<'py>, time_zone: Bound<'py, PyAny>) -> R<'py> {
    let now =
        mattr(py, "datetime", "datetime")?.call_method1("now", (mattr(py, "datetime", "UTC")?,))?;
    sibling(py, "convert_utc_to_timezone")?.call1((now, time_zone))
}

/// `get_last_day_of_week` (:566-573).
#[pyfunction]
fn data_get_last_day_of_week<'py>(
    py: Python<'py>,
    dt: Bound<'py, PyAny>,
    as_str: Bound<'py, PyAny>,
) -> R<'py> {
    let date = sibling(py, "get_first_day_of_week")?
        .call1((dt,))?
        .add(delta(py, "days", o(py, 6)?)?)?;
    if as_str.is_truthy()? {
        crate::imports::in_frame(&date.getattr("strftime")?, &[sibling(py, "DATE_FORMAT")?])
    } else {
        Ok(date)
    }
}

/// `get_time_str` (:682-689): hours, minutes and seconds without leading zeros; days are dropped.
#[pyfunction]
fn data_get_time_str(py: Python<'_>, timedelta_obj: Bound<'_, PyAny>) -> PyResult<String> {
    let time = if timedelta_obj.is_instance_of::<PyString>() {
        sibling(py, "to_timedelta")?.call1((timedelta_obj,))?
    } else {
        timedelta_obj
    };
    let seconds: i64 = time.getattr("seconds")?.extract()?;
    Ok(format!(
        "{}:{}:{}",
        seconds.div_euclid(3600),
        seconds.rem_euclid(3600) / 60,
        seconds.rem_euclid(60)
    ))
}

/// `get_user_date_format` (:692-697) and `get_user_time_format` (:703-708), kept for the request.
#[pyfunction]
fn data_user_format<'py>(py: Python<'py>, kept: &str, reader: &str) -> R<'py> {
    if let Some(format) = local_opt(py, kept)? {
        if !format.is_none() {
            return Ok(format);
        }
    }
    let format = mattr(py, "frappe.locale", reader)?.call0()?;
    local(py)?.setattr(kept, &format)?;
    Ok(format)
}

/// `get_month` (:896-907).
#[pyfunction]
fn data_get_month<'py>(py: Python<'py>, datetime: Bound<'py, PyAny>) -> R<'py> {
    let mut date = datetime;
    if !date.is_truthy()? {
        date = sibling(py, "now_datetime")?.call0()?;
    }
    if date.is_instance_of::<PyString>() {
        date = sibling(py, "get_datetime")?.call1((date,))?;
    }
    mattr(py, "calendar", "month_name")?.get_item(date.getattr("month")?)
}

/// `remainder` (:1340-1350).
#[pyfunction]
fn data_remainder<'py>(
    py: Python<'py>,
    numerator: Bound<'py, PyAny>,
    denominator: Bound<'py, PyAny>,
    precision: Bound<'py, PyAny>,
) -> R<'py> {
    let precision = cint_impl(py, &precision, o(py, 0)?)?;
    let multiplier = o(py, 10)?.pow(&precision, none(py))?;
    let left = if precision.is_truthy()? {
        numerator
            .mul(&multiplier)?
            .rem(denominator.mul(&multiplier)?)?
            .div(multiplier)?
    } else {
        numerator.rem(denominator)?
    };
    flt_impl(py, &left, Some(&precision), None)
}

/// `parse_val` (:1399-1407).
#[pyfunction]
fn data_parse_val<'py>(py: Python<'py>, v: Bound<'py, PyAny>) -> R<'py> {
    // A datetime is a date.
    if v.is_instance_of::<PyDate>() {
        return Ok(v.str()?.into_any());
    }
    if v.is_instance_of::<PyDelta>() {
        let text = pystr(&v)?;
        let short: Vec<&str> = text.split(':').take(2).collect();
        return Ok(s(py, &short.join(":")));
    }
    if v.is_instance_of::<PyInt>() {
        return builtin(py, "int")?.call1((v,));
    }
    Ok(v)
}

// ---- text ----------------------------------------------------------------------------------------

/// `get_abbr` (:438-454).
#[pyfunction]
fn data_get_abbr(
    py: Python<'_>,
    string: Bound<'_, PyAny>,
    max_len: Bound<'_, PyAny>,
) -> PyResult<String> {
    let mut abbr = String::new();
    let mut length = 0usize;
    for part in string.call_method1("split", (" ",))?.try_iter()? {
        let part: String = part?.extract()?;
        if o(py, length)?.lt(&max_len)? {
            if let Some(first) = part.chars().next() {
                abbr.push(first);
                length += 1;
            }
        }
    }
    Ok(if abbr.is_empty() { "?".into() } else { abbr })
}

/// `quoted` (:2563-2568).
#[pyfunction]
fn data_quoted(py: Python<'_>, url: Bound<'_, PyAny>) -> PyResult<String> {
    Ok(text::quoted(&pystr(&cstr_obj(py, &url)?)?))
}

/// `slug` (frappe:frappe/desk/utils.py:32-33).
fn slug<'py>(name: &Bound<'py, PyAny>) -> R<'py> {
    name.call_method0("lower")?
        .call_method1("replace", (" ", "-"))
}

/// `quote(cstr(name), safe='')`.
fn quote_all(py: Python<'_>, name: &Bound<'_, PyAny>) -> PyResult<String> {
    let text = cstr_obj(py, name)?;
    let quoted = mattr(py, "urllib.parse", "quote")?
        .call((text,), Some(&kw(py, &[("safe", s(py, ""))])?))?;
    pystr(&quoted)
}

fn quoted_slug(py: Python<'_>, doctype: &Bound<'_, PyAny>) -> PyResult<String> {
    pystr(&sibling(py, "quoted")?.call1((slug(doctype)?,))?)
}

/// `get_host_name` (:2054-2059).
#[pyfunction]
fn data_get_host_name(py: Python<'_>) -> R<'_> {
    sibling(py, "get_url")?
        .call0()?
        .call_method1("rsplit", ("//", 1))?
        .get_item(-1)
}

/// `get_absolute_url` (:2133-2138).
#[pyfunction]
fn data_get_absolute_url(
    py: Python<'_>,
    doctype: Bound<'_, PyAny>,
    name: Bound<'_, PyAny>,
) -> PyResult<String> {
    Ok(format!(
        "/desk/{}/{}",
        quoted_slug(py, &doctype)?,
        quote_all(py, &name)?
    ))
}

/// `get_url_to_report` (:2164-2177), and `get_url_to_report_with_filters` (:2180-2185) when `filters` is
/// given, in a tuple of one: a Report Builder address with filters does not name the report, as in
/// stock.
#[pyfunction]
#[pyo3(signature = (name, report_type, doctype, filters = None))]
fn data_get_url_to_report<'py>(
    py: Python<'py>,
    name: Bound<'py, PyAny>,
    report_type: Bound<'py, PyAny>,
    doctype: Bound<'py, PyAny>,
    filters: Option<Bound<'py, PyTuple>>,
) -> R<'py> {
    let builder = report_type.eq("Report Builder")?;
    let filters = match filters {
        Some(one) => format!("?{}", pystr(&one.get_item(0)?)?),
        None => String::new(),
    };
    let uri = if !builder {
        format!("/desk/query-report/{}{filters}", quote_all(py, &name)?)
    } else if filters.is_empty() {
        format!(
            "/desk/{}/view/report/{}",
            quoted_slug(py, &doctype)?,
            quote_all(py, &name)?
        )
    } else {
        format!("/desk/{}/view/report{filters}", quoted_slug(py, &doctype)?)
    };
    sibling(py, "get_url")?.call((), Some(&kw(py, &[("uri", s(py, &uri))])?))
}

/// The four groups of an address in HTML (`URLS_*_PATTERN`, :74-82).
fn groups(found: &Bound<'_, PyTuple>) -> PyResult<(String, String, String, String)> {
    found.get_item(0)?.call_method0("groups")?.extract()
}

/// `expand_relative_urls` (:2533-2560).
#[pyfunction]
fn data_expand_relative_urls<'py>(py: Python<'py>, html: Bound<'py, PyAny>) -> R<'py> {
    let url = pystr(&sibling(py, "get_url")?.call0()?)?;
    let url = url.strip_suffix('/').unwrap_or(&url).to_string();
    let expand = PyCFunction::new_closure(
        py,
        None,
        None,
        move |args: &Bound<'_, PyTuple>, _: Option<&Bound<'_, PyDict>>| -> PyResult<String> {
            let (attribute, open, mut path, close) = groups(args)?;
            let mut host = "";
            if !["mailto", "data:", "tel:"]
                .iter()
                .any(|p| path.starts_with(p))
            {
                if !path.starts_with('/') {
                    path.insert(0, '/');
                }
                host = &url;
            }
            // background-image: url('/assets/...'), for the print media type of wkhtmltopdf.
            let end = if attribute.contains("url") && open.starts_with('(') && close.ends_with(')')
            {
                " !important"
            } else {
                ""
            };
            Ok(format!("{attribute}{open}{host}{path}{close}{end}"))
        },
    )?;
    let html = sibling(py, "URLS_NOT_HTTP_TAG_PATTERN")?.call_method1("sub", (&expand, html))?;
    sibling(py, "URL_NOTATION_PATTERN")?.call_method1("sub", (expand, html))
}

/// `quote_urls` (:2571-2577).
#[pyfunction]
fn data_quote_urls<'py>(py: Python<'py>, html: Bound<'py, PyAny>) -> R<'py> {
    let quote = PyCFunction::new_closure(
        py,
        None,
        None,
        |args: &Bound<'_, PyTuple>, _: Option<&Bound<'_, PyDict>>| -> PyResult<String> {
            let (attribute, open, url, close) = groups(args)?;
            Ok(format!("{attribute}{open}{}{close}", text::quoted(&url)))
        },
    )?;
    sibling(py, "URLS_HTTP_TAG_PATTERN")?.call_method1("sub", (quote, html))
}

/// `to_markdown` (:2607-2616). Stock's `except HTMLParser.HTMLParseError` names a class Python no longer
/// has, so any error of the conversion ends as that AttributeError.
#[pyfunction]
fn data_to_markdown<'py>(py: Python<'py>, html: Bound<'py, PyAny>) -> R<'py> {
    let html = or(html, &s(py, ""))?;
    match mattr(py, "frappe.core.utils", "html2text")?.call1((html,)) {
        Err(e) if e.is_instance_of::<PyException>(py) => Err(PyAttributeError::new_err(
            "type object 'HTMLParser' has no attribute 'HTMLParseError'",
        )),
        result => result,
    }
}

/// `is_subset` (:2644-2646).
#[pyfunction]
fn data_is_subset(
    py: Python<'_>,
    list_a: Bound<'_, PyAny>,
    list_b: Bound<'_, PyAny>,
) -> PyResult<bool> {
    let set = builtin(py, "set")?;
    let shared = set.call1((&list_a,))?.bitand(set.call1((list_b,))?)?;
    Ok(shared.len()? == list_a.len()?)
}

/// `orjson_dumps` (:2782-2798).
#[pyfunction]
fn data_orjson_dumps<'py>(
    py: Python<'py>,
    obj: Bound<'py, PyAny>,
    default: Bound<'py, PyAny>,
    option: Bound<'py, PyAny>,
    decode: Bound<'py, PyAny>,
) -> R<'py> {
    let orjson = py.module("orjson")?;
    let base = sibling(py, "DEFAULT_ORJSON_OPTIONS")?;
    let option = if option.is_none() {
        base
    } else {
        option.bitor(base)?
    };
    let decode = decode.is_truthy()?;
    match orjson.getattr("dumps")?.call1((&obj, &default, option)) {
        Ok(value) if decode => value.call_method0("decode"),
        Ok(value) => Ok(value),
        Err(e) if e.is_instance(py, &orjson.getattr("JSONEncodeError")?) => {
            let text = mattr(py, "json", "dumps")?
                .call((obj,), Some(&kw(py, &[("default", default)])?))?;
            if decode {
                Ok(text)
            } else {
                text.call_method0("encode")
            }
        }
        Err(e) => Err(e),
    }
}

// ---- files and pictures --------------------------------------------------------------------------

/// `is_image` (:1631-1637).
#[pyfunction]
fn data_is_image(py: Python<'_>, filepath: Bound<'_, PyAny>) -> PyResult<bool> {
    let path = or(filepath, &s(py, ""))?
        .call_method1("split", ("?", 1))?
        .get_item(0)?;
    let kind = mattr(py, "mimetypes", "guess_type")?
        .call1((path,))?
        .get_item(0)?;
    Ok(!kind.is_none() && pystr(&kind)?.starts_with("image/"))
}

/// `image_to_base64` (:1804-1812).
#[pyfunction]
fn data_image_to_base64<'py>(
    py: Python<'py>,
    image: Bound<'py, PyAny>,
    extn: Bound<'py, PyAny>,
) -> R<'py> {
    let buffer = mattr(py, "io", "BytesIO")?.call0()?;
    let lower = pystr(&extn.call_method0("lower")?)?;
    let kind = if ["jpg", "jpe"].contains(&lower.as_str()) {
        s(py, "JPEG")
    } else {
        extn
    };
    image.call_method1("save", (&buffer, kind))?;
    mattr(py, "base64", "b64encode")?.call1((buffer.call_method0("getvalue")?,))
}

/// `_get_base64` of `get_thumbnail_base64_for_image` (:1778-1799): None for a missing file and for one
/// that cannot be read; stock keeps that None too.
#[pyfunction]
fn data_thumbnail_of_file<'py>(py: Python<'py>, src: Bound<'py, PyAny>) -> R<'py> {
    let f = frappe(py)?;
    let path = f
        .getattr("get_site_path")?
        .call1(("public", src.call_method1("lstrip", ("/",))?))?;
    if !mattr(py, "os.path", "exists")?
        .call1((path,))?
        .is_truthy()?
    {
        return Ok(none(py));
    }
    let read = match mattr(py, "frappe.core.doctype.file.utils", "get_local_image")?.call1((src,)) {
        Ok(read) => read,
        Err(e) if e.is_instance_of::<pyo3::exceptions::PyOSError>(py) => return Ok(none(py)),
        Err(e) => return Err(e),
    };
    let (image, extn) = (read.get_item(0)?, read.get_item(2)?);
    let size = image.getattr("size")?;
    let lanczos = mattr(py, "PIL.Image", "Resampling")?.getattr("LANCZOS")?;
    image.call_method1("thumbnail", ((50, 50), lanczos))?;
    let encoded = sibling(py, "image_to_base64")?.call1((image, &extn))?;
    let text = f.getattr("safe_decode")?.call1((encoded,))?;
    let out = PyDict::new(py);
    out.set_item(
        "base64",
        format!("data:image/{};base64,{}", pystr(&extn)?, pystr(&text)?),
    )?;
    out.set_item("width", size.get_item(0)?)?;
    out.set_item("height", size.get_item(1)?)?;
    Ok(out.into_any())
}

/// `get_thumbnail_base64_for_image` (:1753-1801), kept in stock's hash `thumbnail_base64` of the site
/// (decision 0005, batch 1c).
#[pyfunction]
fn data_get_thumbnail_base64<'py>(py: Python<'py>, src: Bound<'py, PyAny>) -> R<'py> {
    let f = frappe(py)?;
    if !src.is_truthy()? {
        let msg = format!("Invalid source for image: {}", pystr(&src)?);
        return f.getattr("throw")?.call1((msg,));
    }
    if !src.call_method1("startswith", ("/files",))?.is_truthy()?
        || src.contains("..")?
        || src.call_method1("endswith", (".svg",))?.is_truthy()?
    {
        return Ok(none(py));
    }
    let make = mattr(py, "functools", "partial")?
        .call1((wrap_pyfunction!(data_thumbnail_of_file, py)?, &src))?;
    f.getattr("cache")?.call0()?.getattr("hget")?.call(
        ("thumbnail_base64", src),
        Some(&kw(py, &[("generator", make)])?),
    )
}

/// `pdf_to_base64` (:1815-1831).
#[pyfunction]
fn data_pdf_to_base64<'py>(py: Python<'py>, filename: Bound<'py, PyAny>) -> R<'py> {
    if filename.contains("../")? {
        return Ok(none(py));
    }
    let end = filename.call_method1("rsplit", (".",))?.get_item(-1)?;
    if !(end.eq("pdf")? || end.eq("PDF")?) {
        return Ok(none(py));
    }
    let path = mattr(py, "frappe.utils.file_manager", "get_file_path")?.call1((filename,))?;
    if !path.is_truthy()? {
        return Ok(none(py));
    }
    let content = read_binary(py, &path)?;
    mattr(py, "base64", "b64encode")?.call1((content,))
}

fn read_binary<'py>(py: Python<'py>, path: &Bound<'py, PyAny>) -> R<'py> {
    let file = builtin(py, "open")?.call1((path, "rb"))?;
    let content = file.call_method0("read");
    file.call_method0("close")?;
    content
}

/// `validate_egress_url` (:1640-1669).
#[pyfunction]
fn data_validate_egress_url(py: Python<'_>, url: Bound<'_, PyAny>) -> PyResult<()> {
    let parsed = mattr(py, "urllib.parse", "urlparse")?.call1((url,))?;
    let scheme = parsed.getattr("scheme")?;
    if !(scheme.eq("http")? || scheme.eq("https")?) {
        return Err(PyValueError::new_err(format!(
            "Disallowed scheme: {}",
            scheme.repr()?
        )));
    }
    let hostname = parsed.getattr("hostname")?;
    if !hostname.is_truthy()? {
        return Err(PyValueError::new_err("URL has no hostname"));
    }
    let socket = py.module("socket")?;
    let found = match socket.getattr("getaddrinfo")?.call1((&hostname, none(py))) {
        Ok(found) => found,
        Err(e) if e.is_instance(py, &socket.getattr("gaierror")?) => {
            return Err(PyValueError::new_err(format!(
                "Cannot resolve host {}",
                hostname.repr()?
            )))
        }
        Err(e) => return Err(e),
    };
    let parse = mattr(py, "ipaddress", "ip_address")?;
    for record in found.try_iter()? {
        let address = record?
            .get_item(4)
            .and_then(|a| a.get_item(0))
            .and_then(|a| parse.call1((a,)));
        let address = match address {
            Ok(address) => address,
            Err(e)
                if e.is_instance_of::<PyValueError>(py) || e.is_instance_of::<PyIndexError>(py) =>
            {
                continue
            }
            Err(e) => return Err(e),
        };
        for kind in ["is_private", "is_loopback", "is_link_local", "is_reserved"] {
            if address.getattr(kind)?.is_truthy()? {
                return Err(PyValueError::new_err(format!(
                    "Requests to internal address {} are not permitted",
                    pystr(&address)?
                )));
            }
        }
    }
    Ok(())
}

/// The largest picture `get_image_thumbnail_uri` reads (:1722).
const THUMBNAIL_BYTES: usize = 20 * 1024 * 1024;

/// `get_image_thumbnail_uri` (:1672-1750): a small copy as a data: address, or the address itself on any
/// error. The one utility that reads the network or the disk for a template; expressions do not get it.
#[pyfunction]
fn data_get_image_thumbnail_uri<'py>(
    py: Python<'py>,
    url: Bound<'py, PyAny>,
    max_dim: Bound<'py, PyAny>,
    quality: Bound<'py, PyAny>,
) -> R<'py> {
    let Ok(address) = url.extract::<String>() else {
        return Ok(url);
    };
    let local_file = address.starts_with('/');
    if !(address.starts_with("http://") || address.starts_with("https://") || local_file) {
        return Ok(url);
    }
    let kept = match local_opt(py, "_print_thumbnail_cache")? {
        Some(kept) if !kept.is_none() => kept,
        _ => {
            let kept = PyDict::new(py).into_any();
            local(py)?.setattr("_print_thumbnail_cache", &kept)?;
            kept
        }
    };
    let key = PyTuple::new(py, [&url, &max_dim, &quality])?;
    if kept.contains(&key)? {
        return kept.get_item(key);
    }
    if !local_file {
        match sibling(py, "validate_egress_url")?.call1((&url,)) {
            Err(e) if e.is_instance_of::<PyValueError>(py) => return Ok(url),
            checked => checked?,
        };
    }
    let made = || -> PyResult<Option<Bound<'py, PyAny>>> {
        let content = if local_file {
            public_file(py, &address)?
        } else {
            fetched_picture(py, &url)?
        };
        let Some(content) = content else {
            return Ok(None);
        };
        thumbnail(py, content, &max_dim, &quality).map(Some)
    };
    match made() {
        Ok(Some(uri)) => {
            kept.set_item(key, &uri)?;
            Ok(uri)
        }
        Ok(None) => Ok(url),
        Err(e) if e.is_instance_of::<PyException>(py) => Ok(url),
        Err(e) => Err(e),
    }
}

/// The content of a file under the site's public folder, links followed first (:1703-1709).
fn public_file<'py>(py: Python<'py>, address: &str) -> PyResult<Option<Bound<'py, PyAny>>> {
    let path = py.module("os.path")?;
    let real = |p: Bound<'py, PyAny>| path.getattr("realpath")?.call1((p,));
    let base = real(frappe(py)?.getattr("get_site_path")?.call1(("public",))?)?;
    let file = real(
        path.getattr("join")?
            .call1((&base, address.trim_start_matches('/')))?,
    )?;
    let common = path
        .getattr("commonpath")?
        .call1((PyTuple::new(py, [&base, &file])?,))?;
    if common.ne(&base)? || !path.getattr("isfile")?.call1((&file,))?.is_truthy()? {
        return Ok(None);
    }
    read_binary(py, &file).map(Some)
}

/// The picture at an address, through the guarded session of scripts, without redirects (:1711-1727).
fn fetched_picture<'py>(
    py: Python<'py>,
    url: &Bound<'py, PyAny>,
) -> PyResult<Option<Bound<'py, PyAny>>> {
    let session = mattr(py, "frappe.utils.safe_exec", "get_safe_request_session")?.call0()?;
    let retry = mattr(py, "requests.adapters", "Retry")?;
    let once = PyDict::new(py);
    once.set_item("total", 0)?;
    once.set_item("read", false)?;
    let adapters = session.getattr("adapters")?.call_method0("values")?;
    for adapter in adapters.try_iter()? {
        adapter?.setattr("max_retries", retry.call((), Some(&once))?)?;
    }
    let options = PyDict::new(py);
    options.set_item("timeout", 5)?;
    options.set_item("stream", true)?;
    options.set_item("allow_redirects", false)?;
    let response = session.getattr("get")?.call((url,), Some(&options))?;
    response.call_method0("raise_for_status")?;
    let mut content: Vec<u8> = Vec::new();
    for chunk in response.call_method1("iter_content", (8192,))?.try_iter()? {
        content.extend(chunk?.extract::<Vec<u8>>()?);
        if content.len() > THUMBNAIL_BYTES {
            return Ok(None);
        }
    }
    Ok(Some(PyBytes::new(py, &content).into_any()))
}

/// Scaled and written again as PNG or JPEG (:1729-1744).
fn thumbnail<'py>(
    py: Python<'py>,
    content: Bound<'py, PyAny>,
    max_dim: &Bound<'py, PyAny>,
    quality: &Bound<'py, PyAny>,
) -> R<'py> {
    let image = py.module("PIL.Image")?;
    let bytes = mattr(py, "io", "BytesIO")?;
    let mut img = image.getattr("open")?.call1((bytes.call1((content,))?,))?;
    let lanczos = image.getattr("Resampling")?.getattr("LANCZOS")?;
    img.call_method1(
        "thumbnail",
        (PyTuple::new(py, [max_dim, max_dim])?, lanczos),
    )?;
    let mode = pystr(&img.getattr("mode")?)?;
    let png = ["RGBA", "LA", "P"].contains(&mode.as_str());
    if !png && mode != "RGB" {
        img = img.call_method1("convert", ("RGB",))?;
    }
    let options = PyDict::new(py);
    options.set_item("format", if png { "PNG" } else { "JPEG" })?;
    options.set_item("optimize", true)?;
    if !png {
        options.set_item("quality", quality)?;
    }
    let out = bytes.call0()?;
    img.getattr("save")?.call((&out,), Some(&options))?;
    let encoded = mattr(py, "base64", "b64encode")?
        .call1((out.call_method0("getvalue")?,))?
        .call_method1("decode", ("ascii",))?;
    Ok(s(
        py,
        &format!(
            "data:image/{};base64,{}",
            if png { "png" } else { "jpeg" },
            pystr(&encoded)?
        ),
    ))
}

// ---- campaign parameters in addresses (:2998-3079) ------------------------------------------------

/// `get_utm_values` of `add_trackers_to_url` (:3005-3009): the slugs, or the names without one.
#[pyfunction]
fn data_utm_values<'py>(
    py: Python<'py>,
    source: Bound<'py, PyAny>,
    medium: Bound<'py, PyAny>,
    campaign: Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyTuple>> {
    let db = frappe(py)?.getattr("db")?;
    let slug_of = |doctype: &str, name: &Bound<'py, PyAny>| -> R<'py> {
        or(db.call_method1("get_value", (doctype, name, "slug"))?, name)
    };
    // Stock asks for the campaign before the medium.
    let source = slug_of("UTM Source", &source)?;
    let campaign = slug_of("UTM Campaign", &campaign)?;
    let medium = slug_of("UTM Medium", &medium)?;
    PyTuple::new(py, [source, medium, campaign])
}

/// `add_trackers_to_url` (:2998-3035). The slugs are kept in the shared key
/// `utm_<source>_<medium>_<campaign>` (decision 0005, batch 1c).
#[pyfunction]
fn data_add_trackers_to_url<'py>(
    py: Python<'py>,
    url: Bound<'py, PyAny>,
    source: Bound<'py, PyAny>,
    campaign: Bound<'py, PyAny>,
    medium: Bound<'py, PyAny>,
    content: Bound<'py, PyAny>,
) -> R<'py> {
    let parse = py.module("urllib.parse")?;
    let list = builtin(py, "list")?;
    let parts = list.call1((parse.getattr("urlparse")?.call1((&url,))?,))?;
    if parts.get_item(0)?.eq("mailto")? {
        return Ok(url);
    }
    let key = format!(
        "utm_{}_{}_{}",
        pystr(&cstr_obj(py, &source)?)?,
        pystr(&cstr_obj(py, &medium)?)?,
        pystr(&cstr_obj(py, &campaign)?)?
    );
    let read = mattr(py, "functools", "partial")?.call1((
        wrap_pyfunction!(data_utm_values, py)?,
        source,
        medium,
        campaign,
    ))?;
    let options = PyDict::new(py);
    options.set_item("shared", true)?;
    let slugs = frappe(py)?
        .getattr("cache")?
        .getattr("get_value")?
        .call((key, read), Some(&options))?;
    let trackers = PyDict::new(py);
    trackers.set_item("utm_source", slugs.get_item(0)?)?;
    for (name, value) in [
        ("utm_medium", slugs.get_item(1)?),
        ("utm_campaign", slugs.get_item(2)?),
        ("utm_content", content),
    ] {
        if value.is_truthy()? {
            trackers.set_item(name, value)?;
        }
    }
    let pairs = parse.getattr("parse_qsl")?.call1((parts.get_item(4)?,))?;
    let query = builtin(py, "dict")?.call1((pairs,))?.bitor(trackers)?;
    parts.set_item(4, parse.getattr("urlencode")?.call1((query,))?)?;
    parse.getattr("urlunparse")?.call1((parts,))
}

/// `parse_and_map_trackers_from_url` (:3038-3043).
#[pyfunction]
fn data_parse_and_map_trackers<'py>(
    py: Python<'py>,
    url: Bound<'py, PyAny>,
    create: Bound<'py, PyAny>,
) -> R<'py> {
    let query = mattr(py, "urllib.parse", "urlparse")?
        .call1((url,))?
        .getattr("query")?;
    let pairs = mattr(py, "urllib.parse", "parse_qsl")?.call1((query,))?;
    let trackers = builtin(py, "dict")?.call1((pairs,))?;
    sibling(py, "map_trackers")?.call1((trackers, create))
}

/// `map_trackers` (:3046-3079): the names of the records behind the slugs, made when asked. A new record
/// is handed out as the document, as in stock.
#[pyfunction]
fn data_map_trackers<'py>(
    py: Python<'py>,
    url_trackers: Bound<'py, PyAny>,
    create: Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyDict>> {
    let f = frappe(py)?;
    let db = f.getattr("db")?;
    let create = create.is_truthy()?;
    let out = PyDict::new(py);
    let given = |key: &str| -> R<'py> {
        let short = get(&url_trackers, key)?;
        url_trackers.call_method1("get", (format!("utm_{key}"), short))
    };
    for (key, doctype, description) in [
        ("source", "UTM Source", "description"),
        ("medium", "UTM Medium", "description"),
        ("campaign", "UTM Campaign", "campaign_description"),
    ] {
        let value = given(key)?;
        if !value.is_truthy()? {
            continue;
        }
        let filters = PyDict::new(py);
        filters.set_item("slug", slug(&value)?)?;
        let mut name = or(
            db.call_method1("get_value", (doctype, filters, "name"))?,
            &value,
        )?;
        if create
            && name.eq(&value)?
            && !db.call_method1("exists", (doctype, &name))?.is_truthy()?
        {
            let doc = f.getattr("new_doc")?.call1((doctype,))?;
            doc.setattr("name", &value)?;
            let text = format!("Autogenerated from {}", pystr(&url_trackers)?);
            doc.setattr(description, text)?;
            let options = PyDict::new(py);
            options.set_item("ignore_permissions", true)?;
            doc.getattr("save")?.call((), Some(&options))?;
            name = doc;
        }
        out.set_item(format!("utm_{key}"), name)?;
    }
    let content = given("content")?;
    if content.is_truthy()? {
        out.set_item("utm_content", content)?;
    }
    Ok(out)
}

// ---- users, errors and assets (frappe:frappe/utils/__init__.py, response.py) ----------------------

/// `get_user_info_for_avatar` (data.py:2807-2822).
#[pyfunction]
fn data_get_user_info_for_avatar<'py>(
    py: Python<'py>,
    user_id: Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyDict>> {
    let f = frappe(py)?;
    let out = PyDict::new(py);
    match f.getattr("get_cached_doc")?.call1(("User", &user_id)) {
        Ok(user) => {
            out.set_item("email", user.getattr("email")?)?;
            out.set_item("image", user.getattr("user_image")?)?;
            out.set_item("name", user.getattr("full_name")?)?;
        }
        Err(e) if is_exc(py, &e, "DoesNotExistError")? => {
            f.getattr("clear_last_message")?.call0()?;
            out.set_item("email", &user_id)?;
            out.set_item("image", "")?;
            out.set_item("name", &user_id)?;
        }
        Err(e) => return Err(e),
    }
    Ok(out)
}

/// `get_email_addresses` (utils/__init__.py:108-122).
#[pyfunction]
fn utils_get_email_addresses<'py>(
    py: Python<'py>,
    users: Bound<'py, PyAny>,
    enabled: Bound<'py, PyAny>,
) -> R<'py> {
    let set = builtin(py, "set")?;
    let chosen = set.call0()?;
    for user in users.try_iter()? {
        let user = user?;
        if user.is_truthy()? {
            chosen.call_method1("add", (user,))?;
        }
    }
    if chosen.len()? == 0 {
        return Ok(chosen);
    }
    let filters = PyList::empty(py);
    filters.append(PyList::new(py, [s(py, "name"), s(py, "in"), chosen])?)?;
    filters.append(PyList::new(py, ["name", "!=", "Guest"])?)?;
    filters.append(PyList::new(py, ["email", "is", "set"])?)?;
    if !enabled.is_none() {
        let on = builtin(py, "int")?.call1((enabled,))?;
        filters.append(PyList::new(py, [s(py, "enabled"), s(py, "="), on])?)?;
    }
    let emails = frappe(py)?.getattr("get_all")?.call(
        ("User",),
        Some(&kw(
            py,
            &[("filters", filters.into_any()), ("pluck", s(py, "email"))],
        )?),
    )?;
    set.call1((emails,))
}

/// `get_user_by_email` (utils/__init__.py:125-143).
#[pyfunction]
fn utils_get_user_by_email<'py>(
    py: Python<'py>,
    email: Bound<'py, PyAny>,
    include_standard_users: Bound<'py, PyAny>,
    enabled: Bound<'py, PyAny>,
) -> R<'py> {
    if !email.is_truthy()? {
        return Ok(none(py));
    }
    let f = frappe(py)?;
    let filters = PyDict::new(py);
    filters.set_item("email", email.call_method0("strip")?.call_method0("lower")?)?;
    if !include_standard_users.is_truthy()? {
        filters.set_item("name", ("not in", f.getattr("STANDARD_USERS")?))?;
    }
    if !enabled.is_none() {
        filters.set_item("enabled", builtin(py, "int")?.call1((enabled,))?)?;
    }
    f.getattr("db")?
        .call_method1("get_value", ("User", filters))
}

/// `get_mail_sender` (utils/__init__.py:165-176).
#[pyfunction]
fn utils_get_mail_sender<'py>(py: Python<'py>, user: Bound<'py, PyAny>) -> R<'py> {
    let f = frappe(py)?;
    let user = if user.is_truthy()? {
        user
    } else {
        f.getattr("session")?.getattr("user")?
    };
    if f.getattr("STANDARD_USERS")?.contains(&user)? {
        return Ok(user);
    }
    or(
        mattr(py, UTILS, "get_formatted_email")?.call1((user,))?,
        &none(py),
    )
}

/// `_get_assets` of `get_assets_json` (utils/__init__.py:1094-1101): the two lists the asset build
/// writes, as one.
#[pyfunction]
fn utils_read_assets(py: Python<'_>) -> R<'_> {
    let f = frappe(py)?;
    let (read, parse) = (f.getattr("read_file")?, f.getattr("parse_json")?);
    let assets = parse.call1((read.call1(("assets/assets.json",))?,))?;
    let rtl = read.call1(("assets/assets-rtl.json",))?;
    if rtl.is_truthy()? {
        assets.call_method1("update", (parse.call1((rtl,))?,))?;
    }
    Ok(assets)
}

/// `get_assets_json` (utils/__init__.py:1093-1111), kept in the bench's key `assets_json` unless the site
/// is in developer mode (decision 0005, batch 1c).
#[pyfunction]
fn utils_get_assets_json(py: Python<'_>) -> R<'_> {
    let f = frappe(py)?;
    if get(&f.getattr("conf")?, "developer_mode")?.is_truthy()? {
        return utils_read_assets(py);
    }
    let options = PyDict::new(py);
    options.set_item("shared", true)?;
    options.set_item("generator", wrap_pyfunction!(utils_read_assets, py)?)?;
    f.getattr("client_cache")?
        .getattr("get_value")?
        .call(("assets_json",), Some(&options))
}

/// `get_traceback` (utils/__init__.py:393-413) of the exception being handled. The form with the values
/// of variables is for sites in developer mode.
#[pyfunction]
fn utils_get_traceback<'py>(py: Python<'py>, with_context: Bound<'py, PyAny>) -> R<'py> {
    let info = py.module("sys")?.getattr("exc_info")?.call0()?;
    let mut any = false;
    for part in info.try_iter()? {
        any |= part?.is_truthy()?;
    }
    if !any {
        return Ok(s(py, ""));
    }
    let f = frappe(py)?;
    if with_context.is_truthy()? && get(&f.getattr("conf")?, "developer_mode")?.is_truthy()? {
        return Err(not_built(
            "get_traceback(with_context=True) in developer mode",
            "frappe:frappe/utils/__init__.py:404-408",
        ));
    }
    let info = info.cast_into::<PyTuple>().map_err(PyErr::from)?;
    let lines = mattr(py, "traceback", "format_exception")?.call1(info)?;
    let bench = pystr(&mattr(py, UTILS, "get_bench_path")?.call0()?)?;
    s(py, "")
        .call_method1("join", (lines,))?
        .call_method1("replace", (format!("{bench}/"), ""))
}

/// `is_traceback_allowed` (frappe:frappe/utils/response.py:68-78), with Python's `and` and `or`: the first
/// value that decides is the answer.
#[pyfunction]
fn response_is_traceback_allowed(py: Python<'_>) -> R<'_> {
    let f = frappe(py)?;
    let db = f.getattr("db")?;
    if !db.is_truthy()? {
        return Ok(db);
    }
    let dev = f.getattr("_dev_server")?;
    if dev.is_truthy()? {
        return Ok(dev);
    }
    let allowed = f
        .getattr("get_system_settings")?
        .call1(("allow_error_traceback",))?;
    if !allowed.is_truthy()? {
        return Ok(allowed);
    }
    if get(&local(py)?.getattr("flags")?, "disable_traceback")?.is_truthy()? {
        return o(py, false);
    }
    mattr(py, "frappe.permissions", "is_system_user")?.call0()
}

pub(crate) fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    macro_rules! add {
        ($($f:ident),* $(,)?) => { $( m.add_function(wrap_pyfunction!($f, m)?)?; )* };
    }
    add!(
        data_get_eta,
        data_convert_utc_to_timezone,
        data_get_datetime_in_timezone,
        data_get_last_day_of_week,
        data_get_time_str,
        data_user_format,
        data_get_month,
        data_remainder,
        data_parse_val,
        data_get_abbr,
        data_quoted,
        data_get_host_name,
        data_get_absolute_url,
        data_get_url_to_report,
        data_expand_relative_urls,
        data_quote_urls,
        data_to_markdown,
        data_is_subset,
        data_orjson_dumps,
        data_is_image,
        data_image_to_base64,
        data_get_thumbnail_base64,
        data_pdf_to_base64,
        data_validate_egress_url,
        data_get_image_thumbnail_uri,
        data_add_trackers_to_url,
        data_parse_and_map_trackers,
        data_map_trackers,
        data_get_user_info_for_avatar,
        utils_get_email_addresses,
        utils_get_user_by_email,
        utils_get_mail_sender,
        utils_get_assets_json,
        utils_get_traceback,
        response_is_traceback_allowed,
    );
    Ok(())
}
