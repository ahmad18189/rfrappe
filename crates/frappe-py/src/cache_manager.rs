//! BOT-03 batch 1b: `frappe.clear_cache(user=...)`, stock's `clear_user_cache(user)`
//! (frappe:frappe/cache_manager.py:92-106, 124-129). It deletes what stock deletes (decision
//! 0005 item 3): the user's field of every hash in `user_cache_keys`, the user's
//! `notification_count:*` fields, the `user:<user>*` keys and three `defaults::*` keys.

use crate::cache::delete_shared;
use crate::desk_assign::mattr;
use crate::utils::{frappe, pystr};
use pyo3::prelude::*;

const CACHE_MANAGER: &str = "frappe.cache_manager";

/// `clear_user_cache(user)` (cache_manager.py:92-106), for one user.
#[pyfunction]
fn cache_clear_user_cache(py: Python<'_>, user: Bound<'_, PyAny>) -> PyResult<()> {
    // The counts first: their config is read through a hash this clears.
    mattr(py, "frappe.desk.notifications", "clear_notifications")?.call1((&user,))?;
    let cache = frappe(py)?.getattr("cache")?;
    cache.call_method1(
        "hdel_names",
        (mattr(py, CACHE_MANAGER, "user_cache_keys")?, &user),
    )?;
    cache.call_method1("delete_keys", (format!("user:{}", pystr(&user)?),))?;
    mattr(py, CACHE_MANAGER, "clear_defaults_cache")?.call1((user,))?;
    Ok(())
}

/// `clear_defaults_cache(user)` (cache_manager.py:124-127).
#[pyfunction]
fn cache_clear_defaults_cache(py: Python<'_>, user: Bound<'_, PyAny>) -> PyResult<()> {
    delete_shared(py, &format!("defaults::{}", pystr(&user)?))?;
    for key in mattr(py, CACHE_MANAGER, "common_default_keys")?.try_iter()? {
        delete_shared(py, &format!("defaults::{}", pystr(&key?)?))?;
    }
    Ok(())
}

/// The functions whose `@redis_cache` results `clear_routing_cache` drops, by their key's prefix.
const ROUTING: [&str; 4] = [
    "frappe.website.page_renderers.document_page._find_matching_document_webview",
    "frappe.website.doctype.web_page.web_page.get_dynamic_web_pages",
    "frappe.website.doctype.web_form.web_form.get_published_web_forms",
    "frappe.www.sitemap.get_public_pages_from_doctypes",
];

/// `clear_routing_cache` (frappe:frappe/website/router.py:313-323), which every `clear_cache` ends
/// with (cache_manager.py:339). RFrappe fills none of these keys yet; stock's workers read them.
#[pyfunction]
pub(crate) fn cache_clear_routing_cache(py: Python<'_>) -> PyResult<()> {
    let cache = frappe(py)?.getattr("cache")?;
    for prefix in ROUTING {
        cache.call_method1("delete_keys", (prefix,))?;
    }
    cache.call_method1("delete_value", ("home_page",))?;
    Ok(())
}

pub(crate) fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(cache_clear_user_cache, m)?)?;
    m.add_function(wrap_pyfunction!(cache_clear_defaults_cache, m)?)?;
    m.add_function(wrap_pyfunction!(cache_clear_routing_cache, m)?)?;
    Ok(())
}
