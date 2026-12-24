//! `frappe.utils.oauth` as far as a sign-in link goes (BOT-03 batch 1c,
//! frappe:frappe/utils/oauth.py:23-165): the providers, their keys, the single-use state and the URL.
//! What happens when the user comes back (`login_via_oauth2` and the rest) needs the login manager and
//! the website, and is not built.
//!
//! The state is stock's Redis key `frappe_oauth_login:<state>` (decision 0005, amendment for batch 1c).

use crate::desk_assign::{db, mattr, none, o};
use crate::utils::{frappe, kw, pystr, s, R};
use pyo3::prelude::*;
use pyo3::types::{PyDict, PyList};

/// A name of `frappe.utils.oauth`, looked up when it is used, as stock's functions do.
fn oauth<'py>(py: Python<'py>, name: &str) -> R<'py> {
    mattr(py, "frappe.utils.oauth", name)
}

/// `build_oauth_url` (:23-46): the two texts put together, or `url` alone when it is a whole URL.
#[pyfunction]
fn oauth_build_oauth_url<'py>(
    py: Python<'py>,
    base_url: Bound<'py, PyAny>,
    url: Bound<'py, PyAny>,
) -> R<'py> {
    if url.is_none() {
        return Ok(base_url);
    }
    let parsed = mattr(py, "urllib.parse", "urlparse")?.call1((&url,))?;
    if parsed.getattr("scheme")?.is_truthy()? && parsed.getattr("netloc")?.is_truthy()? {
        return Ok(url);
    }
    base_url.add(url)
}

/// `get_oauth2_providers` (:49-80).
#[pyfunction]
fn oauth_get_oauth2_providers(py: Python<'_>) -> PyResult<Bound<'_, PyDict>> {
    let out = PyDict::new(py);
    let fields = kw(py, &[("fields", PyList::new(py, ["*"])?.into_any())])?;
    let rows = frappe(py)?
        .getattr("get_all")?
        .call(("Social Login Key",), Some(&fields))?;
    let loads = mattr(py, "json", "loads")?;
    for provider in rows.try_iter()? {
        let provider = provider?;
        let get = |name: &str| provider.getattr(name);
        let base_url = get("base_url")?;
        let mut urls = [
            get("authorize_url")?,
            get("access_token_url")?,
            get("api_endpoint")?,
        ];
        if get("custom_base_url")?.is_truthy()? {
            let build = oauth(py, "build_oauth_url")?;
            for url in &mut urls {
                *url = build.call1((&base_url, &*url))?;
            }
        }
        let [authorize_url, access_token_url, api_endpoint] = urls;
        let name = get("name")?;
        let flow_params = kw(
            py,
            &[
                ("name", name.clone()),
                ("authorize_url", authorize_url),
                ("access_token_url", access_token_url),
                ("base_url", base_url),
            ],
        )?;
        let entry = PyDict::new(py);
        entry.set_item("flow_params", flow_params)?;
        entry.set_item("redirect_uri", get("redirect_url")?)?;
        entry.set_item("api_endpoint", api_endpoint)?;
        out.set_item(name, &entry)?;
        for field in ["auth_url_data", "api_endpoint_args"] {
            let data = get(field)?;
            if data.is_truthy()? {
                entry.set_item(field, loads.call1((data,))?)?;
            }
        }
    }
    Ok(out)
}

/// The site config's `<provider>_login`.
fn site_keys<'py>(py: Python<'py>, provider: &Bound<'py, PyAny>) -> R<'py> {
    frappe(py)?
        .getattr("conf")?
        .call_method1("get", (format!("{}_login", pystr(provider)?),))
}

/// `get_oauth_keys` (:83-92): the site config, else the row and its encrypted secret.
#[pyfunction]
fn oauth_get_oauth_keys<'py>(
    py: Python<'py>,
    provider: Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyDict>> {
    const DOCTYPE: &str = "Social Login Key";
    let keys = site_keys(py, &provider)?;
    let (client_id, client_secret) = if keys.is_truthy()? {
        (keys.get_item("client_id")?, keys.get_item("client_secret")?)
    } else {
        let get_value = db(py)?.getattr("get_value")?;
        (
            get_value.call1((DOCTYPE, &provider, "client_id"))?,
            oauth(py, "get_decrypted_password")?.call1((DOCTYPE, provider, "client_secret"))?,
        )
    };
    kw(
        py,
        &[("client_id", client_id), ("client_secret", client_secret)],
    )
}

fn state_key(py: Python<'_>, state: &Bound<'_, PyAny>) -> PyResult<String> {
    let prefix = pystr(&oauth(py, "OAUTH_LOGIN_FLOW_CACHE_PREFIX")?)?;
    Ok(format!("{prefix}:{}", pystr(state)?))
}

/// `create_oauth_state` (:98-105): kept for ten minutes.
#[pyfunction]
fn oauth_create_oauth_state<'py>(py: Python<'py>, redirect_to: Bound<'py, PyAny>) -> R<'py> {
    let f = frappe(py)?;
    let length = kw(py, &[("length", o(py, 32)?)])?;
    let state = f.getattr("generate_hash")?.call((), Some(&length))?;
    let value = if redirect_to.is_truthy()? {
        redirect_to
    } else {
        s(py, "")
    };
    f.getattr("cache")?.getattr("set_value")?.call(
        (state_key(py, &state)?, value),
        Some(&kw(py, &[("expires_in_sec", o(py, 600)?)])?),
    )?;
    Ok(state)
}

/// `consume_oauth_state` (:108-118): read once, then gone.
#[pyfunction]
fn oauth_consume_oauth_state<'py>(py: Python<'py>, state: Bound<'py, PyAny>) -> R<'py> {
    if !state.is_truthy()? {
        return Ok(none(py));
    }
    let key = state_key(py, &state)?;
    let cache = frappe(py)?.getattr("cache")?;
    let redirect_to = cache.call_method1("get_value", (&key,))?;
    cache.call_method1("delete_value", (key,))?;
    Ok(redirect_to)
}

/// `get_oauth2_authorize_url` (:121-136): redirect_uri and state first, the provider's own data over
/// them.
#[pyfunction]
fn oauth_get_oauth2_authorize_url<'py>(
    py: Python<'py>,
    provider: Bound<'py, PyAny>,
    redirect_to: Bound<'py, PyAny>,
) -> R<'py> {
    let flow = oauth(py, "get_oauth2_flow")?.call1((&provider,))?;
    let state = oauth(py, "create_oauth_state")?.call1((redirect_to,))?;
    let redirect_uri = oauth(py, "get_redirect_uri")?.call1((&provider,))?;
    let data = kw(py, &[("redirect_uri", redirect_uri), ("state", state)])?;
    let extra = oauth(py, "get_oauth2_providers")?
        .call0()?
        .get_item(provider)?
        .call_method1("get", ("auth_url_data", PyDict::new(py)))?;
    data.call_method1("update", (extra,))?;
    flow.getattr("get_authorize_url")?.call((), Some(&data))
}

/// `get_oauth2_flow` (:139-151): the library stock uses holds the keys and the URLs.
#[pyfunction]
fn oauth_get_oauth2_flow<'py>(py: Python<'py>, provider: Bound<'py, PyAny>) -> R<'py> {
    let service = mattr(py, "rauth", "OAuth2Service")?;
    let params = oauth(py, "get_oauth_keys")?.call1((&provider,))?;
    let flow_params = oauth(py, "get_oauth2_providers")?
        .call0()?
        .get_item(provider)?
        .get_item("flow_params")?;
    params.call_method1("update", (flow_params,))?;
    service.call((), Some(params.cast::<PyDict>()?))
}

/// `get_redirect_uri` (:154-165).
#[pyfunction]
fn oauth_get_redirect_uri<'py>(py: Python<'py>, provider: Bound<'py, PyAny>) -> R<'py> {
    let keys = site_keys(py, &provider)?;
    if keys.is_truthy()? && keys.call_method1("get", ("redirect_uri",))?.is_truthy()? {
        return keys.get_item("redirect_uri");
    }
    let redirect_uri = oauth(py, "get_oauth2_providers")?
        .call0()?
        .get_item(provider)?
        .get_item("redirect_uri")?;
    mattr(py, "frappe.utils", "get_url")?.call1((redirect_uri,))
}

pub(crate) fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(oauth_build_oauth_url, m)?)?;
    m.add_function(wrap_pyfunction!(oauth_get_oauth2_providers, m)?)?;
    m.add_function(wrap_pyfunction!(oauth_get_oauth_keys, m)?)?;
    m.add_function(wrap_pyfunction!(oauth_create_oauth_state, m)?)?;
    m.add_function(wrap_pyfunction!(oauth_consume_oauth_state, m)?)?;
    m.add_function(wrap_pyfunction!(oauth_get_oauth2_authorize_url, m)?)?;
    m.add_function(wrap_pyfunction!(oauth_get_oauth2_flow, m)?)?;
    m.add_function(wrap_pyfunction!(oauth_get_redirect_uri, m)?)?;
    Ok(())
}
