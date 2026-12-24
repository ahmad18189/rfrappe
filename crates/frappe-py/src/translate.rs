//! `frappe._` (frappe:frappe/utils/translations.py:4-40) and the merged translations it reads
//! (frappe:frappe/translate.py:135-215, frappe:frappe/gettext/translate.py:401-432).
//!
//! The merged dictionary of a language lives in stock's Redis hash `merged_translations` (a
//! plain `dict[str, str]`, shared per decision 0005), with the request's `frappe.local.cache` in
//! front, as stock's `hget` does. On a miss it is built as stock builds it: each installed app's
//! CSV and compiled MO catalogue (babel's `read_mo`, as stock calls it), the parent language
//! first, then the user translations (hash `lang_user_translations`, from `tabTranslation`) and
//! the country names babel gives for `frappe.local.lang`.

use crate::cache;
use crate::imports::Modules;
use pyo3::prelude::*;
use pyo3::types::{PyDict, PyString};

const MERGED: &str = "merged_translations";
const USER: &str = "lang_user_translations";

type R<'py> = PyResult<Bound<'py, PyAny>>;

fn frappe(py: Python<'_>) -> PyResult<Bound<'_, PyModule>> {
    py.module("frappe")
}

/// `get_parent_language` (frappe:frappe/translate.py:84-93).
fn parent_language(lang: &str) -> Option<&str> {
    for sep in ['_', '-'] {
        if lang.contains(sep) {
            return lang.split(sep).next();
        }
    }
    None
}

/// `get_bench_path()` (frappe:frappe/utils/__init__.py:656-659): `FRAPPE_BENCH_ROOT`, else the
/// bench above the sites folder. Stock climbs from its own package (`apps/frappe/frappe`), which
/// is the same folder on a bench; RFrappe's package is not inside the bench.
fn bench_path(py: Python<'_>) -> PyResult<std::path::PathBuf> {
    if let Ok(root) = std::env::var("FRAPPE_BENCH_ROOT") {
        if !root.is_empty() {
            return Ok(root.into());
        }
    }
    let sites: String = frappe(py)?
        .getattr("local")?
        .getattr("sites_path")?
        .extract()?;
    let sites = std::fs::canonicalize(&sites).unwrap_or_else(|_| sites.into());
    Ok(sites.parent().map(|p| p.to_path_buf()).unwrap_or_default())
}

/// `get_translation_dict_from_file` (frappe:frappe/translate.py:195-218) on
/// `{app}/translations/{lang}.csv`, read with `csv.reader` as `read_csv_file` does (:666-675).
fn from_csv<'py>(py: Python<'py>, lang: &str, app: &str, out: &Bound<'py, PyDict>) -> PyResult<()> {
    let dir: String = frappe(py)?
        .getattr("get_app_path")?
        .call1((app, "translations"))?
        .extract()?;
    let path = std::path::Path::new(&dir).join(format!("{lang}.csv"));
    if !path.exists() {
        return Ok(());
    }
    let io = py.module("io")?;
    let text = std::fs::read_to_string(&path)?;
    let reader = py
        .module("csv")?
        .getattr("reader")?
        .call1((io.getattr("StringIO")?.call(
            (text,),
            Some(&crate::utils::kw(
                py,
                &[("newline", PyString::new(py, "").into_any())],
            )?),
        )?,))?;
    let strip_fn = py.module("frappe.utils.data")?.getattr("strip")?;
    let strip = |v: &Bound<'py, PyAny>| strip_fn.call1((v,));
    for row in reader.try_iter()? {
        let row: Vec<String> = row?.extract()?;
        let n = row.len();
        if n == 2 || n == 3 {
            let source = row[0].replace("\\n", "\n");
            let target = PyString::new(py, &row[1].replace("\\n", "\n")).into_any();
            if n == 3 && !row[2].is_empty() {
                out.set_item(format!("{source}:{}", row[2]), strip(&target)?)?;
            } else {
                out.set_item(source, strip(&target)?)?;
            }
        } else if n > 0 {
            return Err(crate::utils::not_built(
                "a bad row in a translation CSV (stock logs it as an Error Log)",
                "frappe:frappe/translate.py:211-215",
            ));
        }
    }
    Ok(())
}

/// `get_translations_from_mo` (frappe:frappe/gettext/translate.py:401-432).
fn from_mo<'py>(py: Python<'py>, lang: &str, app: &str, out: &Bound<'py, PyDict>) -> PyResult<()> {
    let locale = lang.replace('-', "_");
    let path = bench_path(py)?
        .join("sites")
        .join("assets")
        .join("locale")
        .join(&locale)
        .join("LC_MESSAGES")
        .join(format!("{app}.mo"));
    if !path.exists() {
        return Ok(());
    }
    let file = py
        .module("builtins")?
        .getattr("open")?
        .call1((path.to_string_lossy().to_string(), "rb"))?;
    let catalog = py
        .module("babel.messages.mofile")?
        .getattr("read_mo")?
        .call1((&file,));
    file.call_method0("close")?;
    for m in catalog?.try_iter()? {
        let m = m?;
        let id = m.getattr("id")?;
        if !id.is_truthy()? {
            continue;
        }
        let context = m.getattr("context")?;
        if context.is_truthy()? {
            let context = context.call_method0("decode")?;
            out.set_item(
                format!("{}:{}", id.str()?, context.str()?),
                m.getattr("string")?,
            )?;
        } else {
            out.set_item(&id, m.getattr("string")?)?;
        }
    }
    Ok(())
}

/// `get_translations_from_apps(lang)` (frappe:frappe/translate.py:172-189).
fn from_apps<'py>(py: Python<'py>, lang: &str) -> PyResult<Bound<'py, PyDict>> {
    let out = PyDict::new(py);
    let apps = frappe(py)?.getattr("get_installed_apps")?.call(
        (),
        Some(&crate::utils::kw(
            py,
            &[(
                "_ensure_on_bench",
                true.into_pyobject(py)?.to_owned().into_any(),
            )],
        )?),
    )?;
    for app in apps.try_iter()? {
        let app: String = app?.extract()?;
        from_csv(py, lang, &app, &out)?;
        from_mo(py, lang, &app, &out)?;
    }
    if let Some(parent) = parent_language(lang) {
        let merged = from_apps(py, parent)?;
        merged.update(out.as_mapping())?;
        return Ok(merged);
    }
    Ok(out)
}

/// `get_user_translations(lang)` (frappe:frappe/translate.py:221-236).
fn user_translations<'py>(py: Python<'py>, lang: &str) -> R<'py> {
    if let Some(v) = cache::hget(py, USER, lang)? {
        return Ok(v);
    }
    // frappe.get_all("Translation", fields=[...], filters={"language": lang}) (translate.py:
    // 224-226), through the engine, which writes stock's statement.
    let filters = PyDict::new(py);
    filters.set_item("language", lang)?;
    let kwargs = PyDict::new(py);
    kwargs.set_item("fields", vec!["source_text", "translated_text", "context"])?;
    kwargs.set_item("filters", filters)?;
    kwargs.set_item("as_list", true)?;
    let rows = frappe(py)?
        .getattr("get_all")?
        .call(("Translation",), Some(&kwargs))?;
    let out = PyDict::new(py);
    for row in rows.try_iter()? {
        let row = row?;
        let mut key: String = row.get_item(0)?.extract()?;
        let context = row.get_item(2)?;
        if context.is_truthy()? {
            key = format!("{key}:{}", context.str()?);
        }
        out.set_item(key, row.get_item(1)?)?;
    }
    cache::hset(py, USER, lang, out.as_any())?;
    Ok(out.into_any())
}

/// `get_translated_countries` (frappe:frappe/geo/country_info.py:44-56): for
/// `frappe.local.lang`, as stock reads it, not the language being merged.
fn translated_countries<'py>(py: Python<'py>) -> PyResult<Bound<'py, PyDict>> {
    let lang = frappe(py)?.getattr("local")?.getattr("lang")?;
    let locale = py.module("babel.dates")?.getattr("Locale")?.call_method(
        "parse",
        (lang,),
        Some(&crate::utils::kw(
            py,
            &[("sep", PyString::new(py, "-").into_any())],
        )?),
    )?;
    let territories = locale.getattr("territories")?;
    let info = py
        .module("frappe.geo.country_info")?
        .getattr("get_all")?
        .call0()?;
    let out = PyDict::new(py);
    for item in info.call_method0("items")?.try_iter()? {
        let item = item?;
        let (country, data) = (item.get_item(0)?, item.get_item(1)?);
        let code = data.call_method1("get", ("code",))?;
        let code = if code.is_truthy()? {
            code
        } else {
            PyString::new(py, "").into_any()
        };
        let name = territories.call_method1("get", (code.call_method0("upper")?,))?;
        if name.is_truthy()? && country.ne(&name)? {
            out.set_item(country, name)?;
        }
    }
    Ok(out)
}

/// `_merge_translations` (frappe:frappe/translate.py:143-161).
fn merge<'py>(py: Python<'py>, lang: &str) -> PyResult<Bound<'py, PyDict>> {
    let parent = parent_language(lang);
    let all = match parent {
        Some(p) => from_apps(py, p)?.copy()?,
        None => PyDict::new(py),
    };
    all.update(from_apps(py, lang)?.as_mapping())?;
    // `with suppress(Exception)`: what is merged before a failure stays.
    let rest = || -> PyResult<()> {
        if let Some(p) = parent {
            all.update(user_translations(py, p)?.cast::<PyDict>()?.as_mapping())?;
        }
        all.update(user_translations(py, lang)?.cast::<PyDict>()?.as_mapping())?;
        all.update(translated_countries(py)?.as_mapping())?;
        Ok(())
    };
    if let Err(e) = rest() {
        if !crate::may_swallow(py, &e) {
            return Err(e);
        }
    }
    Ok(all)
}

/// `get_all_translations(lang)` (frappe:frappe/translate.py:135-169).
pub(crate) fn all_translations<'py>(py: Python<'py>, lang: &Bound<'py, PyAny>) -> R<'py> {
    if !lang.is_truthy()? {
        return Ok(PyDict::new(py).into_any());
    }
    let attempt = || -> R<'py> {
        let lang: String = lang.extract()?;
        if let Some(v) = cache::hget(py, MERGED, &lang)? {
            return Ok(v);
        }
        let merged = merge(py, &lang)?;
        cache::hset(py, MERGED, &lang, merged.as_any())?;
        Ok(merged.into_any())
    };
    match attempt() {
        Ok(v) => Ok(v),
        Err(e) if crate::may_swallow(py, &e) => {
            // frappe.logger().error("Unable to load translations", exc_info=True)
            if let Ok(logger) = frappe(py)?.getattr("logger").and_then(|l| l.call0()) {
                let _ = logger.call_method(
                    "error",
                    ("Unable to load translations",),
                    Some(&crate::utils::kw(
                        py,
                        &[("exc_info", e.into_value(py).into_bound(py).into_any())],
                    )?),
                );
            }
            Ok(PyDict::new(py).into_any())
        }
        Err(e) => Err(e),
    }
}

/// `get_user_lang(user)` (frappe:frappe/translate.py:96-106). `get_cached_value("User", ...)` is
/// the request's cached row (`utils::cached_row`): RFrappe never shares stock's pickled User
/// document (decision 0005).
fn user_lang<'py>(py: Python<'py>, user: &Bound<'py, PyAny>) -> R<'py> {
    if let Some(row) = crate::utils::cached_row(py, "User", user)? {
        let v = row.call_method1("get", ("language",))?;
        if v.is_truthy()? {
            return Ok(v);
        }
    }
    let v = frappe(py)?
        .getattr("get_system_settings")?
        .call1(("language",))?;
    if v.is_truthy()? {
        return Ok(v);
    }
    let v = frappe(py)?.getattr("local")?.getattr("lang")?;
    if v.is_truthy()? {
        return Ok(v);
    }
    Ok(PyString::new(py, "en").into_any())
}

/// `_(msg, lang=None, context=None)` (frappe:frappe/utils/translations.py:4-40).
#[pyfunction]
#[pyo3(signature = (msg, lang = None, context = None))]
pub(crate) fn translate<'py>(
    py: Python<'py>,
    msg: Bound<'py, PyAny>,
    lang: Option<Bound<'py, PyAny>>,
    context: Option<Bound<'py, PyAny>>,
) -> R<'py> {
    let local = frappe(py)?.getattr("local")?;
    let lang = lang.filter(|l| !l.is_none());
    if !local.hasattr("lang")? {
        let l = match lang.as_ref().filter(|l| l.is_truthy().unwrap_or(false)) {
            Some(l) => l.clone(),
            None => PyString::new(py, "en").into_any(),
        };
        local.setattr("lang", l)?;
    }
    let lang = match lang.filter(|l| l.is_truthy().unwrap_or(false)) {
        Some(l) => l,
        None => {
            settle_job_language(&local)?;
            local.getattr("lang")?
        }
    };
    let all = all_translations(py, &lang)?;
    let as_unicode = py.module("frappe.utils.data")?.getattr("as_unicode")?;
    let text = as_unicode.call1((&msg,))?.call_method0("strip")?;
    let context = context.filter(|c| c.is_truthy().unwrap_or(false));
    // stock tries the stripped message twice (`msg`, then `msg_with_html`, the same text).
    if let Some(c) = &context {
        let key = format!("{}:{}", text.str()?, c.str()?);
        let hit = all.call_method1("get", (key,))?;
        if hit.is_truthy()? {
            return Ok(hit);
        }
    }
    let hit = all.call_method1("get", (&text,))?;
    if hit.is_truthy()? {
        return Ok(hit);
    }
    Ok(msg)
}

/// A job resolves its user's language on first use (frappe:frappe/utils/translations.py:16-22).
fn settle_job_language(local: &Bound<'_, PyAny>) -> PyResult<()> {
    if let Some(job) = local.getattr_opt("job")?.filter(|j| !j.is_none()) {
        if !job.getattr("lang_resolved")?.is_truthy()? {
            let user = job.getattr("user")?;
            local.setattr("lang", user_lang(local.py(), &user)?)?;
            job.setattr("lang_resolved", true)?;
        }
    }
    Ok(())
}

/// What `print_language` puts away and brings back: the language and the request's two template
/// environments, whose translations are the language's.
const PRINT_STATE: [&str; 3] = ["lang", "jenv_restricted", "jenv_unrestricted"];

/// `print_language` (frappe:frappe/translate.py:952-989) up to its `yield`: what was there before, or
/// None when the language stays.
#[pyfunction]
fn translate_print_language_begin<'py>(
    py: Python<'py>,
    language: Bound<'py, PyAny>,
) -> PyResult<Option<Vec<Bound<'py, PyAny>>>> {
    let local = frappe(py)?.getattr("local")?;
    settle_job_language(&local)?;
    if !language.is_truthy()? || language.eq(local.getattr("lang")?)? {
        return Ok(None);
    }
    let mut before = Vec::new();
    for name in PRINT_STATE {
        let value = local.getattr_opt(name)?;
        before.push(value.unwrap_or_else(|| py.None().into_bound(py)));
        let now = if name == "lang" {
            Some(&language)
        } else {
            None
        };
        local.setattr(name, now)?;
    }
    Ok(Some(before))
}

/// Its `finally`.
#[pyfunction]
fn translate_print_language_end(py: Python<'_>, before: Vec<Bound<'_, PyAny>>) -> PyResult<()> {
    let local = frappe(py)?.getattr("local")?;
    for (name, value) in PRINT_STATE.into_iter().zip(before) {
        local.setattr(name, value)?;
    }
    Ok(())
}

pub(crate) fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(translate, m)?)?;
    m.add_function(wrap_pyfunction!(translate_print_language_begin, m)?)?;
    m.add_function(wrap_pyfunction!(translate_print_language_end, m)?)?;
    Ok(())
}
