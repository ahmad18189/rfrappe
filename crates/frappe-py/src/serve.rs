//! The request cycle of `frappe.app.application` (frappe:frappe/app.py:109-221,262-292,341-455),
//! run by Rust (piece 3, ARC-01/ARC-03): site binding, form dict, session resumption, token
//! auth, before/after hooks, routing, the terminal transaction, response and error building,
//! and the after-response session write. Python supplies Werkzeug's request and response
//! objects, the Fernet cipher and the Redis client; the decisions are in `frappe_core::serve`.

use crate::imports::Modules;
use crate::site::{self, Ctx};
use crate::trace;
use frappe_core::serve::{self as core, ApiKeyAuth, Route, TxnEnd};
use pyo3::exceptions::{PyNotImplementedError, PyRuntimeError};
use pyo3::prelude::*;
use pyo3::types::{PyDict, PyList, PyTuple};
use std::collections::VecDeque;
use std::sync::Mutex;

pub(crate) fn not_built(what: &str) -> PyErr {
    PyNotImplementedError::new_err(format!("{what} is not implemented in RFrappe yet"))
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|poison| poison.into_inner())
}

/// `frappe.utils.CallbackManager` (frappe:frappe/utils/__init__.py:1246-1300): run in order of
/// addition, each popped before it runs, so no lock is held while Python runs (ARC-04).
#[pyclass(subclass, frozen, module = "frappe._core")]
pub(crate) struct CallbackManager {
    functions: Mutex<VecDeque<Py<PyAny>>>,
}

impl CallbackManager {
    /// Pop the next function, for callers that contain each one's failure. Not for Python: stock's class
    /// has no such method, and a script holds these lists (`frappe.db.after_commit`).
    pub(crate) fn pop(&self) -> Option<Py<PyAny>> {
        lock(&self.functions).pop_front()
    }
}

#[pymethods]
impl CallbackManager {
    #[new]
    pub(crate) fn new() -> Self {
        Self {
            functions: Mutex::new(VecDeque::new()),
        }
    }

    fn add(&self, func: Py<PyAny>) {
        lock(&self.functions).push_back(func);
    }

    fn __call__(&self, func: Py<PyAny>) {
        self.add(func)
    }

    pub(crate) fn run(&self, py: Python<'_>) -> PyResult<()> {
        loop {
            let next = lock(&self.functions).pop_front();
            match next {
                Some(f) => {
                    crate::qb::call_back(py, f.bind(py))?;
                }
                None => return Ok(()),
            }
        }
    }

    pub(crate) fn reset(&self) {
        lock(&self.functions).clear();
    }

    /// Remove and return the functions after the first `count` (used by `defer_enqueue_after_commit`).
    fn cut(&self, count: usize) -> Vec<Py<PyAny>> {
        let mut f = lock(&self.functions);
        let at = count.min(f.len());
        f.split_off(at).into_iter().collect()
    }

    /// Drop the functions queued after the first `count` (frappe:frappe/utils/__init__.py:1298-1300).
    fn truncate(&self, count: usize) {
        drop(self.cut(count));
    }

    fn __len__(&self) -> usize {
        lock(&self.functions).len()
    }

    fn __bool__(&self) -> bool {
        true
    }
}

fn frappe(py: Python<'_>) -> PyResult<Bound<'_, PyModule>> {
    py.module("frappe")
}

fn local(py: Python<'_>) -> PyResult<Bound<'_, PyAny>> {
    frappe(py)?.getattr("local")
}

fn local_attr<'py>(py: Python<'py>, name: &str) -> PyResult<Option<Bound<'py, PyAny>>> {
    local(py)?.getattr_opt(name)
}

fn conf<'py>(py: Python<'py>, key: &str) -> PyResult<Bound<'py, PyAny>> {
    local(py)?.getattr("conf")?.call_method1("get", (key,))
}

fn header(request: &Bound<'_, PyAny>, name: &str) -> PyResult<Option<String>> {
    request
        .getattr("headers")?
        .call_method1("get", (name,))?
        .extract()
}

fn dict_new<'py>(py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
    frappe(py)?.getattr("_dict")?.call0()
}

/// `frappe.local.system_settings`, loaded on first use as stock's `get_system_settings` does
/// (frappe:frappe/core/doctype/system_settings/system_settings.py:280-290): the System Settings
/// Document, its child tables (additional_mcp_roles) included. Stock takes it from its document
/// cache (`client_cache.get_doc`); RFrappe never reads `document_cache::*` (decision 0005) and
/// loads it on this request's own connection, with the statements of stock's cache miss.
pub(crate) fn system_settings<'py>(py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
    let local = local(py)?;
    if let Some(s) = local.getattr_opt("system_settings")? {
        if s.is_truthy()? {
            return Ok(s);
        }
    }
    let f = frappe(py)?;
    let settings = match f.getattr("get_doc")?.call1(("System Settings",)) {
        Ok(d) => d,
        Err(e) if e.is_instance(py, &f.getattr("DoesNotExistError")?) => {
            // "possible during new install": the message is cleared, nothing is cached and the
            // value is None (system_settings.py:284-286).
            f.call_method0("clear_last_message")?;
            return f.getattr("_dict")?.call0();
        }
        Err(e) => return Err(e),
    };
    local.setattr("system_settings", &settings)?;
    Ok(settings)
}

/// `frappe.get_system_settings(key)` as text for RFrappe's own checks: `str(value)`, None when
/// unset.
pub(crate) fn system_setting(py: Python<'_>, key: &str) -> PyResult<Option<String>> {
    let v = system_settings(py)?.call_method1("get", (key,))?;
    if v.is_none() {
        return Ok(None);
    }
    Ok(Some(v.str()?.to_string()))
}

#[pyfunction]
fn get_system_settings<'py>(py: Python<'py>, key: &str) -> PyResult<Bound<'py, PyAny>> {
    system_settings(py)?.call_method1("get", (key,))
}

fn setting_on(py: Python<'_>, key: &str) -> PyResult<bool> {
    Ok(system_setting(py, key)?.is_some_and(|v| v.trim().parse::<f64>().unwrap_or(0.0) != 0.0))
}

fn throw(py: Python<'_>, msg: &str, exc: &str) -> PyErr {
    match frappe(py).and_then(|f| {
        let cls = f.getattr(exc)?;
        let kw = PyDict::new(py);
        kw.set_item("exc", cls)?;
        f.getattr("throw")?.call((msg,), Some(&kw))
    }) {
        Ok(_) => PyRuntimeError::new_err("frappe.throw returned"),
        Err(e) => e,
    }
}

fn raise_exc(py: Python<'_>, exc: &str) -> PyErr {
    match frappe(py).and_then(|f| f.getattr(exc)?.call0()) {
        Ok(e) => PyErr::from_value(e),
        Err(e) => e,
    }
}

// ---- before/after hooks --------------------------------------------------------------------

/// Run a request or job hook. Stock's own hooks (frappe:frappe/hooks.py:538-568) are not
/// imported: each is checked to be in the case where stock's does nothing, else RFrappe fails
/// visibly. App hooks are called through `frappe.call`, as stock does.
pub(crate) fn run_hook(py: Python<'_>, name: &str, kwargs: &Bound<'_, PyDict>) -> PyResult<()> {
    if core::BUILT_IN_HOOKS.contains(&name) || core::BUILT_IN_NOOP_WHEN.contains(&name) {
        return built_in_hook(py, name, kwargs);
    }
    frappe(py)?.getattr("call")?.call((name,), Some(kwargs))?;
    Ok(())
}

fn built_in_hook(py: Python<'_>, name: &str, kwargs: &Bound<'_, PyDict>) -> PyResult<()> {
    let local = local(py)?;
    match name {
        // frappe:frappe/recorder.py:307-319: records only when the intercept flag is set.
        "frappe.recorder.record" => {
            if crate::cache::get_value(py, "recorder-intercept")?
                .is_some_and(|v| v.is_truthy().unwrap_or(true))
            {
                return Err(not_built("the recorder (recorder-intercept is set)"));
            }
        }
        "frappe.recorder.dump" => {
            if local.getattr_opt("_recorder")?.is_some() {
                return Err(not_built("the recorder"));
            }
        }
        // frappe:frappe/monitor.py:25-32.
        "frappe.monitor.start" | "frappe.monitor.stop" => {
            if conf(py, "monitor")?.is_truthy()? {
                return Err(not_built("the monitor (conf.monitor)"));
            }
        }
        // frappe:frappe/rate_limiter.py:15-19.
        "frappe.rate_limiter.apply" => {
            if conf(py, "rate_limit")?.is_truthy()? {
                return Err(not_built("the rate limiter (conf.rate_limit)"));
            }
        }
        // frappe:frappe/integrations/oauth2.py:552-568: nothing without an Origin header.
        "frappe.integrations.oauth2.set_cors_for_privileged_requests" => {
            let request = local.getattr_opt("request")?;
            let origin = match &request {
                Some(r) if !r.is_none() => header(r, "Origin")?,
                _ => None,
            };
            if conf(py, "allow_cors")?
                .extract::<Option<String>>()
                .ok()
                .flatten()
                .as_deref()
                != Some("*")
                && origin.is_some()
            {
                return Err(not_built("CORS for privileged requests (an Origin header)"));
            }
        }
        // frappe:frappe/flow/launcher.py:19-29: only GET text/html 200 responses of app pages, and no app has
        // its page under /api (a file that is HTML comes from there).
        "frappe.flow.launcher.add_to_page" => {
            let (response, request) = (kwargs.get_item("response")?, kwargs.get_item("request")?);
            if let (Some(response), Some(request)) = (response, request) {
                if !response.is_none()
                    && request.getattr("method")?.eq("GET")?
                    && response.getattr("status_code")?.eq(200)?
                    && response.getattr("mimetype")?.eq("text/html")?
                    && !request
                        .getattr("path")?
                        .extract::<String>()?
                        .starts_with("/api/")
                {
                    return Err(not_built("the Flow launcher on HTML pages"));
                }
            }
        }
        "frappe.utils.file_lock.release_document_locks" => {
            crate::bulk_update::file_lock_release_document_locks(py)?;
        }
        _ => unreachable!("not a built-in hook: {name}"),
    }
    Ok(())
}

fn hooks(py: Python<'_>, name: &str) -> PyResult<Vec<String>> {
    Ctx::new(py)?.hook_strings(name)
}

// ---- cookies, session and login ------------------------------------------------------------

/// `CookieManager` (frappe:frappe/auth.py:392-461).
#[pyclass(frozen, module = "frappe._core")]
pub(crate) struct CookieManager {
    cookies: Mutex<Vec<(String, Py<PyDict>)>>,
    to_delete: Mutex<Vec<String>>,
}

#[pymethods]
impl CookieManager {
    #[new]
    fn new() -> Self {
        Self {
            cookies: Mutex::new(Vec::new()),
            to_delete: Mutex::new(Vec::new()),
        }
    }

    fn init_cookies(&self, py: Python<'_>) -> PyResult<()> {
        let session = local(py)?.getattr("session")?;
        if !session.call_method1("get", ("sid",))?.is_truthy()? {
            return Ok(());
        }
        let sid: Option<String> = session.getattr("sid")?.extract()?;
        if let Some(sid) = sid.filter(|s| !s.is_empty()) {
            let expiry = expiry_in_seconds(py)?;
            self.set_cookie(
                py,
                "sid",
                &sid,
                None,
                false,
                true,
                "Lax",
                Some(expiry),
                false,
            )?;
        }
        Ok(())
    }

    #[pyo3(signature = (key, value, expires=None, secure=false, httponly=false, samesite="Lax", max_age=None, deduplicate=false))]
    #[allow(clippy::too_many_arguments)]
    fn set_cookie(
        &self,
        py: Python<'_>,
        key: &str,
        value: &str,
        expires: Option<Py<PyAny>>,
        secure: bool,
        httponly: bool,
        samesite: &str,
        max_age: Option<i64>,
        deduplicate: bool,
    ) -> PyResult<()> {
        let request = local_attr(py, "request")?.filter(|r| !r.is_none());
        let mut secure = secure;
        if let (false, Some(r)) = (secure, &request) {
            secure = r.getattr("scheme")?.extract::<String>()? == "https";
        }
        if deduplicate && expires.is_none() && max_age.is_none() {
            if let Some(r) = &request {
                let current: String = r
                    .getattr("cookies")?
                    .call_method1("get", (key, ""))?
                    .extract()?;
                let current: String = py
                    .module("urllib.parse")?
                    .getattr("unquote")?
                    .call1((current,))?
                    .extract()?;
                if current == value {
                    return Ok(());
                }
            }
        }
        let opts = PyDict::new(py);
        opts.set_item("value", value)?;
        opts.set_item("expires", expires)?;
        opts.set_item("secure", secure)?;
        opts.set_item("httponly", httponly)?;
        opts.set_item("samesite", samesite)?;
        opts.set_item("max_age", max_age)?;
        let mut cookies = lock(&self.cookies);
        match cookies.iter_mut().find(|(k, _)| k == key) {
            Some(slot) => slot.1 = opts.unbind(),
            None => cookies.push((key.to_string(), opts.unbind())),
        }
        Ok(())
    }

    fn delete_cookie(&self, to_delete: &Bound<'_, PyAny>) -> PyResult<()> {
        let mut d = lock(&self.to_delete);
        if let Ok(one) = to_delete.extract::<String>() {
            d.push(one);
        } else {
            for k in to_delete.try_iter()? {
                d.push(k?.extract()?);
            }
        }
        Ok(())
    }

    fn flush_cookies(&self, py: Python<'_>, response: &Bound<'_, PyAny>) -> PyResult<()> {
        let quote = py.module("urllib.parse")?.getattr("quote")?;
        let cookies: Vec<(String, Py<PyDict>)> = lock(&self.cookies)
            .iter()
            .map(|(k, v)| (k.clone(), v.clone_ref(py)))
            .collect();
        for (key, opts) in cookies {
            let opts = opts.bind(py);
            let value: String = opts
                .get_item("value")?
                .map(|v| v.extract())
                .transpose()?
                .unwrap_or_default();
            let kw = PyDict::new(py);
            for k in ["expires", "secure", "httponly", "samesite", "max_age"] {
                kw.set_item(k, opts.get_item(k)?)?;
            }
            let quoted = quote.call1((value.as_bytes(),))?;
            response.call_method("set_cookie", (key, quoted), Some(&kw))?;
        }
        // "expires yesterday!" (auth.py:457-461), once per name.
        let dt = py.module("datetime")?;
        let expires = dt.getattr("datetime")?.call_method0("now")?.call_method1(
            "__add__",
            (dt.getattr("timedelta")?
                .call((), Some(&[("days", -1)].into_py_dict(py)?))?,),
        )?;
        let mut seen = std::collections::BTreeSet::new();
        // `set(self.to_delete)`: Python's set order is not the insertion order; it is reproduced
        // by iterating a Python set built the same way.
        let names = pyo3::types::PySet::new(py, lock(&self.to_delete).iter())?;
        for key in names.iter() {
            let key: String = key.extract()?;
            if seen.insert(key.clone()) {
                let kw = PyDict::new(py);
                kw.set_item("expires", &expires)?;
                response.call_method("set_cookie", (key, ""), Some(&kw))?;
            }
        }
        Ok(())
    }
}

use pyo3::types::IntoPyDict;

/// `get_expiry_in_seconds()` with `get_expiry_period()` (frappe:frappe/sessions.py:543-567).
fn expiry_in_seconds(py: Python<'_>) -> PyResult<i64> {
    let mut period = system_setting(py, "session_expiry")?
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "240:00:00".into());
    if period.split(':').count() == 2 {
        period.push_str(":00");
    }
    Ok(core::expiry_in_seconds(&period))
}

/// `Session` (frappe:frappe/sessions.py:246-495), the resumed Guest session only: cookie
/// sessions (`sid` other than Guest) and login are not built.
#[pyclass(module = "frappe._core")]
pub(crate) struct Session {
    #[pyo3(get, set)]
    sid: String,
    #[pyo3(get, set)]
    user: String,
    #[pyo3(get, set)]
    data: Py<PyAny>,
    update_in_cache: bool,
}

#[pymethods]
impl Session {
    #[getter]
    fn sid_hash(&self) -> String {
        core::hash_sid(&self.sid)
    }

    /// `Session.update` (sessions.py:448-487): extend the session, write the session row and the
    /// user's last_active/last_ip in a savepoint, commit, and cache the session data.
    #[pyo3(signature = (force=false))]
    fn update(&self, py: Python<'_>, force: bool) -> PyResult<bool> {
        let frappe = frappe(py)?;
        let session = local(py)?.getattr("session")?;
        let user: String = session.getattr("user")?.extract()?;
        let data = self.data.bind(py).getattr("data")?;
        let now = frappe.getattr("utils")?.getattr("now_datetime")?.call0()?;
        let last_updated = data.call_method1("get", ("last_updated",))?;
        let since = if last_updated.is_truthy()? {
            Some(
                now.call_method1(
                    "__sub__",
                    (frappe
                        .getattr("utils")?
                        .getattr("get_datetime")?
                        .call1((last_updated,))?,),
                )?
                .call_method0("total_seconds")?
                .extract::<f64>()?,
            )
        } else {
            None
        };
        let read_only = Ctx::new(py)?.flag_on("read_only")?;
        if user == "Guest"
            || !core::session_update_due(
                &user,
                force,
                since,
                expiry_in_seconds(py)?,
                self.update_in_cache,
                read_only,
            )
        {
            return Ok(false);
        }
        let ctx = Ctx::new(py)?;
        data.set_item("last_updated", &now)?;
        data.set_item("lang", frappe.getattr("local")?.getattr("lang")?.str()?)?;
        data.set_item("session_ip", local(py)?.getattr("request_ip")?)?;
        let kw = PyDict::new(py);
        kw.set_item("indent", py.None())?;
        kw.set_item("separators", PyTuple::new(py, [",", ":"])?)?;
        let json = frappe.getattr("as_json")?.call((&data,), Some(&kw))?;
        ctx.builder_sql(
            "update `tabSessions` set `sessiondata`=%s, `lastupdate`=%s where `sid`=%s",
            vec![json, now.clone(), ctx.s(&self.sid_hash())],
        )?;
        // update_user_metadata (sessions.py:497-533) inside savepoint(QueryDeadlockError)
        // (database.py:1654-1676): a deadlock rolls back to the savepoint and is swallowed.
        let db = ctx.db()?;
        let name = savepoint_name(py)?;
        db.get().savepoint(py, &name)?;
        let ip = local(py)?.getattr("request_ip")?;
        // frappe.qb.update(User).where(User.name == user).set(last_ip).set(last_active), in
        // the order of stock's `values` dict (sessions.py:512-527).
        let update = || -> PyResult<()> {
            let qb = frappe.getattr("qb")?;
            let user_dt = qb.call_method1("DocType", ("User",))?;
            let mut query = qb.call_method1("update", (&user_dt,))?.call_method1(
                "where",
                (user_dt
                    .getattr("name")?
                    .call_method1("__eq__", (user.as_str(),))?,),
            )?;
            if !ip.is_none() {
                query = query.call_method1("set", (user_dt.get_item("last_ip")?, &ip))?;
            }
            query = query.call_method1("set", (user_dt.get_item("last_active")?, &now))?;
            crate::qb::RunQuery::run_query(&query)?;
            Ok(())
        };
        match update() {
            Ok(_) => db.get().release_savepoint(py, &name)?,
            Err(e) if e.is_instance(py, &frappe.getattr("QueryDeadlockError")?) => {
                db.get().rollback(py, Some(&name), false)?
            }
            Err(e) => return Err(e),
        }
        db.get().commit(py, true)?;
        crate::cache::hset(py, "session", &self.sid_hash(), &data)?;
        Ok(true)
    }
}

/// `"".join(random.sample(string.ascii_lowercase, 10))` (database.py:1670).
fn savepoint_name(py: Python<'_>) -> PyResult<String> {
    let letters = py.module("string")?.getattr("ascii_lowercase")?;
    let sample = py
        .module("random")?
        .getattr("sample")?
        .call1((letters, 10))?;
    pyo3::types::PyString::new(py, "")
        .call_method1("join", (sample,))?
        .extract()
}

/// `LoginManager` resuming a session (frappe:frappe/auth.py:120-229): only the shared Guest
/// session of a request without a `sid`, as token-authenticated API calls have.
#[pyclass(module = "frappe._core")]
pub(crate) struct LoginManager {
    #[pyo3(get, set)]
    user: String,
    #[pyo3(get, set)]
    info: Py<PyAny>,
    #[pyo3(get, set)]
    full_name: Option<String>,
    #[pyo3(get, set)]
    user_type: Option<String>,
    #[pyo3(get, set)]
    resume: bool,
}

#[pymethods]
impl LoginManager {
    /// `clear_cookies` (auth.py:464-469).
    fn clear_cookies(&self, py: Python<'_>) -> PyResult<()> {
        clear_cookies(py)
    }

    /// `run_trigger` (auth.py:338-340). Only the hook of `event` is asked for: Frappe's own hooks are
    /// partly rebuilt, and one that is not fails visibly.
    #[pyo3(signature = (event="on_login"))]
    fn run_trigger(slf: Bound<'_, Self>, event: &str) -> PyResult<()> {
        let py = slf.py();
        let f = py.module("frappe")?;
        let of_event = f.getattr("get_hooks")?.call1((event,))?;
        for method in of_event.try_iter()? {
            let method = f.getattr("get_attr")?.call1((method?,))?;
            let kwargs = [("login_manager", &slf)].into_py_dict(py)?;
            f.getattr("call")?.call((method,), Some(&kwargs))?;
        }
        Ok(())
    }

    /// `logout` (auth.py:375-386) of another user than the session's, as a save that disables him does.
    #[pyo3(signature = (arg=None, user=None))]
    fn logout(
        slf: Bound<'_, Self>,
        arg: Option<Bound<'_, PyAny>>,
        user: Option<Bound<'_, PyAny>>,
    ) -> PyResult<()> {
        let _ = arg;
        let py = slf.py();
        let me = local(py)?.getattr("session")?.getattr("user")?;
        let user = match user {
            Some(user) if user.is_truthy()? && user.ne(&me)? => user,
            _ => return Err(not_built("LoginManager.logout of the session's own user")),
        };
        slf.call_method1("run_trigger", ("on_logout",))?;
        py.module("frappe.sessions")?
            .getattr("clear_sessions")?
            .call1((user,))?;
        Ok(())
    }
}

fn clear_cookies(py: Python<'_>) -> PyResult<()> {
    let local = local(py)?;
    if let Some(session) = local.getattr_opt("session")? {
        session.setattr("sid", "")?;
    }
    let names = PyList::new(
        py,
        [
            "full_name",
            "user_id",
            "sid",
            "user_image",
            "user_lang",
            "system_user",
        ],
    )?;
    local
        .getattr("cookie_manager")?
        .call_method1("delete_cookie", (names,))?;
    Ok(())
}

fn login_manager<'py>(
    py: Python<'py>,
    request: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, LoginManager>> {
    let local = local(py)?;
    let form = local.getattr("form_dict")?;
    let path: String = request.getattr("path")?.extract()?;
    if form
        .call_method1("get", ("cmd",))?
        .extract::<Option<String>>()
        .ok()
        .flatten()
        .as_deref()
        == Some("login")
        || path == "/api/method/login"
    {
        return Err(not_built("login (/api/method/login)"));
    }
    // Session(user=None, resume=True) (sessions.py:249-283).
    let sid = match form
        .call_method1("pop", ("sid", py.None()))?
        .extract::<Option<String>>()?
    {
        Some(s) if !s.is_empty() => s,
        _ => {
            let c: String = request
                .getattr("cookies")?
                .call_method1("get", ("sid", "Guest"))?
                .extract()?;
            py.module("urllib.parse")?
                .getattr("unquote")?
                .call1((c,))?
                .extract()?
        }
    };
    if sid != "Guest" {
        return Err(not_built("cookie sessions (a sid other than Guest)"));
    }
    let data = dict_new(py)?;
    data.set_item("data", dict_new(py)?)?;
    local.setattr("session", &data)?;
    // resume(): get_session_record for Guest is {"user": "Guest"} (sessions.py:362-401).
    let record = dict_new(py)?;
    record.set_item("user", "Guest")?;
    let update = PyDict::new(py);
    update.set_item("data", &record)?;
    update.set_item("user", "Guest")?;
    update.set_item("sid", "Guest")?;
    data.call_method1("update", (update,))?;
    validate_ip_address(py, request, "Guest")?;
    trace::note(|| {
        "[site] rust:serve::http_request session resumed for user=Guest (sid Guest); no Python \
         callback (stock frappe:frappe/sessions.py:249-283, frappe:frappe/auth.py:126-150)"
            .into()
    });
    let session = Bound::new(
        py,
        Session {
            sid: sid.clone(),
            user: "Guest".into(),
            data: data.clone().unbind(),
            update_in_cache: false,
        },
    )?;
    local.setattr("session_obj", &session)?;
    local.setattr("session", &data)?;
    // get_user_info (auth.py:178-182).
    let ctx = Ctx::new(py)?;
    let rows = ctx.sql_dicts(
        "select `user_type`, `first_name`, `last_name`, `user_image` from `tabUser` where `name`=%s",
        vec![ctx.s("Guest")],
    )?;
    let info = dict_new(py)?;
    if let Some(row) = rows.first() {
        info.call_method1("update", (row,))?;
    }
    let user_type: Option<String> = info.call_method1("get", ("user_type",))?.extract()?;
    let manager = Bound::new(
        py,
        LoginManager {
            user: "Guest".into(),
            info: info.clone().unbind(),
            full_name: None,
            user_type: user_type.clone(),
            resume: true,
        },
    )?;
    local.setattr("login_manager", &manager)?;
    // set_user_info(resume=True) (auth.py:189-229).
    let cookies = local.getattr("cookie_manager")?;
    cookies.call_method0("init_cookies")?;
    let names: Vec<String> = ["first_name", "last_name"]
        .iter()
        .filter_map(|k| {
            info.call_method1("get", (*k,))
                .ok()?
                .extract::<Option<String>>()
                .ok()
                .flatten()
        })
        .filter(|s| !s.is_empty())
        .collect();
    let full_name = names.join(" ");
    manager.borrow_mut().full_name = Some(full_name.clone());
    let dedupe = [("deduplicate", true)].into_py_dict(py)?;
    let system_user = if user_type.as_deref() == Some("Website User") {
        "no"
    } else {
        "yes"
    };
    cookies.call_method("set_cookie", ("system_user", system_user), Some(&dedupe))?;
    let image: String = info
        .call_method1("get", ("user_image",))?
        .extract::<Option<String>>()?
        .unwrap_or_default();
    let lang: String = local.getattr("lang")?.extract()?;
    for (k, v) in [
        ("full_name", full_name.as_str()),
        ("user_id", "Guest"),
        ("user_image", image.as_str()),
        ("user_lang", lang.as_str()),
    ] {
        cookies.call_method("set_cookie", (k, v), Some(&dedupe))?;
    }
    Ok(manager)
}

/// `validate_ip_address` (frappe:frappe/auth.py:472-512): only a user without `restrict_ip`.
fn validate_ip_address(py: Python<'_>, request: &Bound<'_, PyAny>, user: &str) -> PyResult<()> {
    let path: String = request.getattr("path")?.extract()?;
    if path.starts_with("/api/method/frappe.realtime.") {
        return Ok(());
    }
    let ctx = Ctx::new(py)?;
    let rows = ctx.sql(
        "select `restrict_ip` from `tabUser` where `name`=%s",
        vec![ctx.s(user)],
    )?;
    if let Some(row) = rows.try_iter()?.next() {
        let ip: Option<String> = row?.get_item(0)?.extract()?;
        if ip.is_some_and(|s| !s.trim().is_empty()) {
            return Err(not_built("restrict_ip"));
        }
    }
    Ok(())
}

// ---- request ---------------------------------------------------------------------------------

/// `make_form_dict` (frappe:frappe/app.py:341-360).
fn make_form_dict(py: Python<'_>, request: &Bound<'_, PyAny>) -> PyResult<()> {
    let kw = [("as_text", true)].into_py_dict(py)?;
    let body: String = request.call_method("get_data", (), Some(&kw))?.extract()?;
    let args = if !body.is_empty() && request.getattr("is_json")?.is_truthy()? {
        let orjson = py.module("orjson")?;
        match orjson.call_method1("loads", (body,)) {
            Ok(v) => v,
            Err(e) if e.is_instance(py, &orjson.getattr("JSONDecodeError")?) => {
                return Err(throw(py, "Invalid request body", "DataError"))
            }
            Err(e) => return Err(e),
        }
    } else {
        let d = PyDict::new(py);
        d.call_method1("update", (request.getattr("args")?,))?;
        d.call_method1("update", (request.getattr("form")?,))?;
        d.into_any()
    };
    let local = local(py)?;
    if args.is_instance_of::<PyDict>() {
        let fd = frappe(py)?.getattr("_dict")?.call1((args,))?;
        fd.call_method1("pop", ("_", py.None()))?;
        local.setattr("form_dict", fd)?;
    } else if args.is_instance_of::<PyList>() {
        local.getattr("form_dict")?.set_item("data", args)?;
    } else {
        return Err(throw(py, "Invalid request arguments", "ValidationError"));
    }
    Ok(())
}

/// `HTTPRequest()` (frappe:frappe/auth.py:33-51).
fn http_request(py: Python<'_>, request: &Bound<'_, PyAny>) -> PyResult<()> {
    let local = local(py)?;
    let dev_server = frappe(py)?.getattr("_dev_server")?.is_truthy()?;
    let remote: Option<String> = request.getattr("remote_addr")?.extract()?;
    let ip = if dev_server && remote.is_some() {
        remote
    } else if let Some(xff) = header(request, "X-Forwarded-For")?.filter(|s| !s.is_empty()) {
        Some(xff.split(',').next().unwrap_or("").trim().to_string())
    } else if let Some(r) = header(request, "REMOTE_ADDR")?.filter(|s| !s.is_empty()) {
        Some(r)
    } else if remote.as_deref().is_some_and(|r| !r.is_empty()) {
        remote
    } else {
        Some("127.0.0.1".into())
    };
    local.setattr("request_ip", ip)?;
    local.setattr("cookie_manager", Bound::new(py, CookieManager::new())?)?;
    // set_lang before the session exists: get_language (frappe:frappe/translate.py:33-79).
    login_manager(py, request)?;
    local.setattr("lang", get_language(py, request)?)?;
    validate_csrf_token(py, request)?;
    local
        .getattr("cookie_manager")?
        .call_method0("init_cookies")?;
    // frappe.local.http_request = HTTPRequest() (frappe:frappe/app.py:218-219): the steps above
    // are its constructor (frappe:frappe/auth.py:34-51).
    local.setattr(
        "http_request",
        Bound::new(py, HTTPRequest { domain: None })?,
    )?;
    Ok(())
}

/// `frappe.auth.HTTPRequest` (frappe:frappe/auth.py:33-118) once constructed. Its constructor's
/// steps are `http_request` above; `domain` is built, and each of stock's methods fails visibly
/// if called again.
#[pyclass(module = "frappe.auth", name = "HTTPRequest")]
pub(crate) struct HTTPRequest {
    domain: Option<String>,
}

const HTTP_REQUEST_METHODS: &[&str] = &[
    "set_request_ip",
    "set_cookies",
    "set_session",
    "set_lang",
    "validate_csrf_token",
    "is_allowed_referrer",
];

#[pymethods]
impl HTTPRequest {
    /// `domain` (auth.py:53-60): the request host without a leading `www.`.
    #[getter]
    fn domain(&mut self, py: Python<'_>) -> PyResult<Option<String>> {
        if self.domain.as_deref().is_none_or(str::is_empty) {
            let host: Option<String> =
                frappe(py)?.getattr("request")?.getattr("host")?.extract()?;
            self.domain = host.map(|h| h.strip_prefix("www.").map(str::to_string).unwrap_or(h));
        }
        Ok(self.domain.clone())
    }

    fn __getattr__(&self, name: &str) -> PyResult<()> {
        if HTTP_REQUEST_METHODS.contains(&name) {
            return Err(not_built(&format!(
                "HTTPRequest.{name} called after construction"
            )));
        }
        Err(pyo3::exceptions::PyAttributeError::new_err(format!(
            "'HTTPRequest' object has no attribute '{name}'"
        )))
    }
}

/// `get_language` for a Guest session (translate.py:33-79): `_lang`, the preferred_language
/// cookie and Accept-Language are not built; System Settings language, else "en".
fn get_language(py: Python<'_>, request: &Bound<'_, PyAny>) -> PyResult<String> {
    let local = local(py)?;
    if local
        .getattr("form_dict")?
        .call_method1("get", ("_lang",))?
        .is_truthy()?
    {
        return Err(not_built("the _lang request argument"));
    }
    let user: String = local.getattr("session")?.getattr("user")?.extract()?;
    if user != "Guest" {
        return local.getattr("lang")?.extract();
    }
    if request
        .getattr("cookies")?
        .call_method1("get", ("preferred_language",))?
        .is_truthy()?
        || request.getattr("accept_languages")?.is_truthy()?
    {
        return Err(not_built("languages from cookies or Accept-Language"));
    }
    Ok(system_setting(py, "language")?
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "en".into()))
}

/// `validate_csrf_token` (auth.py:86-99): a session without a csrf token needs none.
fn validate_csrf_token(py: Python<'_>, request: &Bound<'_, PyAny>) -> PyResult<()> {
    let method: String = request.getattr("method")?.extract()?;
    if !core::UNSAFE_HTTP_METHODS.contains(&method.as_str())
        || conf(py, "ignore_csrf")?.is_truthy()?
    {
        return Ok(());
    }
    let token = local(py)?
        .getattr("session")?
        .getattr("data")?
        .call_method1("get", ("csrf_token",))?;
    if token.is_truthy()? {
        return Err(not_built("CSRF tokens of cookie sessions"));
    }
    Ok(())
}

/// `get_request_host` (frappe:frappe/utils/data.py:2030-2031).
fn request_host(request: &Bound<'_, PyAny>) -> PyResult<String> {
    let host: Option<String> = request.getattr("host")?.extract()?;
    match host.filter(|h| !h.is_empty()) {
        Some(h) => Ok(h),
        None => Ok(header(request, "Host")?.unwrap_or_default()),
    }
}

/// `init_request` (frappe:frappe/app.py:190-221). Rust picks the site from the Host
/// (frappe_core::context::request_site), then has the thin `frappe.init` fill `frappe.local`.
#[pyfunction]
fn init_request(py: Python<'_>, request: &Bound<'_, PyAny>) -> PyResult<()> {
    let frappe = frappe(py)?;
    let app = py.module("frappe.app")?;
    let fixed: Option<String> = app.getattr("_site")?.extract()?;
    let host = request_host(request)?;
    let named = header(request, "X-Frappe-Site-Name")?;
    let site = frappe_core::context::request_site(fixed.as_deref(), named.as_deref(), Some(&host));
    trace::note(|| {
        format!(
            "[site] rust:serve::init_request Host={host:?} X-Frappe-Site-Name={named:?} fixed={fixed:?} \
             -> site={site} by frappe_core::context::request_site; no Python callback \
             (stock frappe:frappe/app.py:191 has no app hook)"
        )
    });
    let kw = PyDict::new(py);
    kw.set_item("sites_path", app.getattr("_sites_path")?)?;
    kw.set_item("force", true)?;
    kw.set_item("is_request", true)?;
    trace::note(|| {
        format!(
            "[site] rust:serve::init_request -> py:frappe.init({site}, is_request=True): fills \
             frappe.local (stock frappe:frappe/app.py:193, frappe:frappe/__init__.py:144-226)"
        )
    });
    let init = frappe.getattr("init")?.call((&site,), Some(&kw));
    let local = frappe.getattr("local")?;
    local.setattr("request", request)?;
    request.setattr("after_response", Bound::new(py, CallbackManager::new())?)?;
    init?;
    if !local.getattr("conf")?.is_truthy()? || !conf(py, "db_name")?.is_truthy()? {
        return Err(PyErr::new::<pyo3::exceptions::PyAssertionError, _>(
            "config should be loaded",
        ));
    }
    local.setattr(
        "is_ajax",
        header(request, "X-Requested-With")?.as_deref() == Some("XMLHttpRequest"),
    )?;
    trace::note(|| {
        format!(
            "[site] rust:serve::init_request -> py:frappe.connect(set_admin_as_user=False): a \
             Database for db {} that connects on first query (stock frappe:frappe/app.py:202)",
            conf(py, "db_name")
                .and_then(|v| v.str().map(|s| s.to_string()))
                .unwrap_or_default()
        )
    });
    frappe
        .getattr("connect")?
        .call((), Some(&[("set_admin_as_user", false)].into_py_dict(py)?))?;
    if conf(py, "maintenance_mode")?.is_truthy()? {
        return Err(not_built("maintenance mode"));
    }
    let path: String = request.getattr("path")?.extract()?;
    if path.starts_with("/api/method/upload_file") {
        return Err(not_built("file uploads"));
    }
    let max: i64 = frappe
        .getattr("utils")?
        .getattr("cint")?
        .call1((conf(py, "max_file_size")?,))?
        .extract()?;
    request.setattr(
        "max_content_length",
        if max != 0 { max } else { 25 * 1024 * 1024 },
    )?;
    make_form_dict(py, request)?;
    if request.getattr("method")?.extract::<String>()? != "OPTIONS" {
        http_request(py, request)?;
    }
    for hook in hooks(py, "before_request")? {
        run_hook(py, &hook, &PyDict::new(py))?;
    }
    Ok(())
}

/// `validate_auth` (frappe:frappe/auth.py:641-664).
fn validate_auth(py: Python<'_>, request: &Bound<'_, PyAny>) -> PyResult<()> {
    let local = local(py)?;
    let value = header(request, "Authorization")?.unwrap_or_default();
    let parts = core::authorization_parts(&value);
    let user_before: String = local.getattr("session")?.getattr("user")?.extract()?;
    if parts.len() == 2 {
        if parts[0].eq_ignore_ascii_case("bearer") {
            return Err(not_built("OAuth bearer tokens"));
        }
        validate_auth_via_api_keys(py, request, parts[0], parts[1])?;
    }
    for hook in hooks(py, "auth_hooks")? {
        frappe(py)?.getattr("get_attr")?.call1((hook,))?.call0()?;
    }
    let user: String = local
        .getattr("session")?
        .getattr("user")?
        .extract::<Option<String>>()?
        .unwrap_or_default();
    if parts.len() == 2 && (user.is_empty() || user == "Guest") {
        return Err(raise_exc(py, "AuthenticationError"));
    }
    if user != user_before && !user.is_empty() && user != "Guest" {
        validate_ip_address(py, request, &user)?;
    }
    Ok(())
}

fn validate_auth_via_api_keys(
    py: Python<'_>,
    request: &Bound<'_, PyAny>,
    scheme: &str,
    token: &str,
) -> PyResult<()> {
    let source = header(request, "Frappe-Authorization-Source")?;
    if source.as_deref().is_some_and(|s| s != "User") {
        return Err(not_built("Frappe-Authorization-Source other than User"));
    }
    let b64 = py.module("base64")?;
    let decode = |t: &str| -> Option<String> {
        let raw = b64.call_method1("b64decode", (t,)).ok()?;
        raw.call_method1("decode", ("utf-8",)).ok()?.extract().ok()
    };
    match core::api_key_auth(scheme, token, decode) {
        ApiKeyAuth::Skip => Ok(()),
        ApiKeyAuth::BadBase64 => Err(throw(
            py,
            "Failed to decode token, please provide a valid base64-encoded token.",
            "InvalidAuthorizationToken",
        )),
        ApiKeyAuth::Pair(key, secret) => validate_api_key_secret(py, &key, &secret),
    }
}

/// `validate_api_key_secret` (frappe:frappe/auth.py:733-759) for `User`.
fn validate_api_key_secret(py: Python<'_>, key: &str, secret: &str) -> PyResult<()> {
    if key.is_empty() || secret.is_empty() {
        return Err(raise_exc(py, "AuthenticationError"));
    }
    let ctx = Ctx::new(py)?;
    let found = ctx.sql(
        "select `name` from `tabUser` where `api_key`=%s and `enabled`=1 limit 1",
        vec![ctx.s(key)],
    );
    let docname: Option<String> = match found {
        Ok(rows) => match rows.try_iter()?.next() {
            Some(r) => r?.get_item(0)?.extract()?,
            None => None,
        },
        Err(e) if crate::may_swallow(py, &e) => {
            return Err(raise_exc(py, "AuthenticationError"));
        }
        Err(e) => return Err(e),
    };
    let Some(docname) = docname else {
        return Err(raise_exc(py, "AuthenticationError"));
    };
    let local = local(py)?;
    let form = local.getattr("form_dict")?;
    let stored = get_decrypted_password(py, "User", &docname, "api_secret")?;
    if stored.as_deref() != Some(secret) || stored.as_deref() == Some("") {
        return Err(raise_exc(py, "AuthenticationError"));
    }
    let rows = ctx.sql(
        "select `name` from `tabUser` where `api_key`=%s limit 1",
        vec![ctx.s(key)],
    )?;
    let user: Option<String> = match rows.try_iter()?.next() {
        Some(r) => r?.get_item(0)?.extract()?,
        None => None,
    };
    let current: String = local.getattr("login_manager")?.getattr("user")?.extract()?;
    if current.is_empty() || current == "Guest" {
        trace::note(|| {
            format!(
                "[site] rust:serve::validate_api_key_secret api key -> user={} -> py:frappe.set_user \
                 (stock frappe:frappe/auth.py:756)",
                user.as_deref().unwrap_or("")
            )
        });
        frappe(py)?.getattr("set_user")?.call1((user,))?;
    }
    local.setattr("form_dict", form)?;
    Ok(())
}

/// `get_decrypted_password(raise_exception=False)` (frappe:frappe/utils/password.py:23-45):
/// the `__Auth` row, decrypted with the site's Fernet key; None when missing or undecryptable.
pub(crate) fn get_decrypted_password(
    py: Python<'_>,
    doctype: &str,
    name: &str,
    field: &str,
) -> PyResult<Option<String>> {
    let ctx = Ctx::new(py)?;
    let rows = ctx.sql(
        "select `password` from `__Auth` where `doctype`=%s and `name`=%s and `fieldname`=%s and `encrypted`=1 limit 1",
        vec![ctx.s(doctype), ctx.s(name), ctx.s(field)],
    )?;
    let cipher: Option<String> = match rows.try_iter()?.next() {
        Some(r) => r?.get_item(0)?.extract()?,
        None => None,
    };
    let Some(cipher) = cipher.filter(|c| !c.is_empty()) else {
        return Ok(None);
    };
    let key = conf(py, "encryption_key")?;
    if !key.is_truthy()? {
        return Err(not_built("generating a missing encryption_key"));
    }
    let decrypt = py
        .module("frappe.utils.password")?
        .getattr("fernet_decrypt")?;
    match decrypt.call1((key, cipher, format!("{doctype}.{name}.{field}"))) {
        Ok(v) => v.extract(),
        Err(e) if e.is_instance(py, &frappe(py)?.getattr("ValidationError")?) => Ok(None),
        Err(e) => Err(e),
    }
}

fn is_instance(py: Python<'_>, e: &PyErr, module: &str, class: &str) -> PyResult<bool> {
    Ok(e.is_instance(py, &py.module(module)?.getattr(class)?))
}

/// Dispatch (frappe:frappe/app.py:117-155): OPTIONS and `/api/` only.
fn dispatch<'py>(py: Python<'py>, request: &Bound<'py, PyAny>) -> PyResult<Bound<'py, PyAny>> {
    let method: String = request.getattr("method")?.extract()?;
    let path: String = request.getattr("path")?.extract()?;
    let werkzeug = py.module("werkzeug.wrappers")?;
    if method == "OPTIONS" {
        return werkzeug.getattr("Response")?.call0();
    }
    let cmd = local(py)?
        .getattr("form_dict")?
        .call_method1("get", ("cmd",))?;
    if cmd.is_truthy()? {
        // Whatever the path (app.py:122-131): `handler.handle`, whose own answer is dropped.
        return match cmd.extract::<String>() {
            Ok(cmd) => {
                let data = execute_cmd(py, &cmd)?;
                if !data.is_none() && !is_response(py, &data)? {
                    local(py)?.getattr("response")?.set_item("message", data)?;
                }
                build_json_response(py)
            }
            Err(_) => Err(not_built("a `cmd` that is no text")),
        };
    }
    if !path.starts_with("/api/") {
        return Err(not_built(&format!(
            "serving {path} (RFrappe serves /api only)"
        )));
    }
    api_handle(py, request, &method, &path)
}

fn is_response(py: Python<'_>, data: &Bound<'_, PyAny>) -> PyResult<bool> {
    data.is_instance(&py.module("werkzeug.wrappers")?.getattr("Response")?)
}

/// `frappe.api.handle` (frappe:frappe/api/__init__.py:28-82) with the v1 endpoints
/// (frappe:frappe/api/v1.py:33-87).
fn api_handle<'py>(
    py: Python<'py>,
    request: &Bound<'py, PyAny>,
    method: &str,
    path: &str,
) -> PyResult<Bound<'py, PyAny>> {
    if setting_on(py, "log_api_requests")? {
        return Err(not_built("API Request Log (log_api_requests)"));
    }
    let f = frappe(py)?;
    let local = local(py)?;
    let response = local.getattr("response")?;
    let data: Bound<'py, PyAny> = match core::route(path, method) {
        Route::Method(name) => {
            let cmd = name.split('/').next().unwrap_or("").to_string();
            local.getattr("form_dict")?.set_item("cmd", &cmd)?;
            let data = execute_cmd(py, &cmd)?;
            if data.is_none() {
                return build_json_response(py);
            }
            if is_response(py, &data)? {
                return Ok(data);
            }
            response.set_item("message", data)?;
            return build_json_response(py);
        }
        Route::Create(doctype) => {
            let data = request_form_data(py, request)?;
            data.call_method1("pop", ("doctype", py.None()))?;
            let doc = f
                .getattr("new_doc")?
                .call((doctype,), Some(data.cast::<PyDict>()?))?;
            doc.call_method0("insert")?
                .call_method0("copy_with_fieldlevel_read_permissions")?
        }
        Route::Read(doctype, name) => {
            if local.getattr("form_dict")?.contains("run_method")? {
                return Err(not_built("run_method on GET /api/resource"));
            }
            let doc = f.getattr("get_doc")?.call1((doctype, name))?;
            doc.call_method1("check_permission", ("read",))?;
            doc.call_method0("apply_fieldlevel_read_permissions")?;
            if local
                .getattr("form_dict")?
                .call_method1("get", ("expand_links",))?
                .is_truthy()?
            {
                return Err(not_built("expand_links"));
            }
            doc
        }
        Route::Update(doctype, name) => {
            let data = request_form_data(py, request)?;
            let doc = f.getattr("get_doc")?.call(
                (doctype, name),
                Some(&[("for_update", true)].into_py_dict(py)?),
            )?;
            doc.call_method1("check_permission", ("write",))?;
            if data.contains("flags")? {
                data.del_item("flags")?;
            }
            doc.call_method1("update", (data,))?;
            doc.call_method0("save")?;
            let parenttype = doc.call_method1("get", ("parenttype",))?;
            if parenttype.is_truthy()? {
                f.getattr("get_doc")?
                    .call1((parenttype, doc.getattr("parent")?))?
                    .call_method0("save")?;
            }
            doc.call_method0("copy_with_fieldlevel_read_permissions")?
        }
        Route::Delete(doctype, name) => {
            f.getattr("delete_doc")?.call(
                (doctype, name),
                Some(&[("ignore_missing", false)].into_py_dict(py)?),
            )?;
            response.set_item("http_status_code", 202)?;
            pyo3::types::PyString::new(py, "ok").into_any()
        }
        // document_list (frappe:frappe/api/v1.py:10-31).
        Route::List(doctype) => {
            let form = local.getattr("form_dict")?;
            for key in ["fields", "expand"] {
                let v = form.call_method1("get", (key,))?;
                if v.is_truthy()? {
                    form.set_item(key, f.getattr("parse_json")?.call1((v,))?)?;
                }
            }
            let mut limit = form.getattr("limit")?;
            if !limit.is_truthy()? {
                limit = form.getattr("limit_page_length")?;
            }
            if !limit.is_truthy()? {
                limit = 20i64.into_pyobject(py)?.into_any();
            }
            form.call_method1("setdefault", ("limit_page_length", limit))?;
            let sbool = py.module("frappe.utils.data")?.getattr("sbool")?;
            for param in ["as_dict", "debug"] {
                let v = form.call_method1("get", (param,))?;
                if !v.is_none() {
                    form.set_item(param, sbool.call1((v,))?)?;
                }
            }
            let get_list = py.module("frappe.client")?.getattr("get_list")?;
            f.getattr("call")?
                .call((get_list, doctype), Some(form.cast::<PyDict>()?))?
        }
        Route::ExecuteDocMethod(..) => {
            return Err(not_built(
                "POST /api/resource/<doctype>/<name> (run_method)",
            ))
        }
        Route::V2DocMethod(doctype, name, method) => {
            crate::doc_method::execute_doc_method_v2(py, &doctype, &name, &method)?
        }
        Route::V2 => return Err(not_built("/api/v2")),
        Route::NotFound => return Err(raise_exc(py, "DoesNotExistError")),
        Route::MethodNotAllowed(valid) => {
            let e = py
                .module("werkzeug.exceptions")?
                .getattr("MethodNotAllowed")?
                .call1((PyList::new(py, valid)?,))?;
            return Err(PyErr::from_value(e));
        }
    };
    if !data.is_none() {
        response.set_item("data", data)?;
    }
    build_json_response(py)
}

/// `get_request_form_data` (frappe:frappe/api/v1.py:133-142).
fn request_form_data<'py>(
    py: Python<'py>,
    request: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyAny>> {
    let f = frappe(py)?;
    let form = local(py)?.getattr("form_dict")?;
    let data = form.call_method1("get", ("data",))?;
    let data = if data.is_none() {
        let raw = request.call_method0("get_data")?;
        f.getattr("safe_decode")?.call1((raw,))?
    } else {
        data
    };
    match f.getattr("parse_json")?.call1((data,)) {
        Ok(v) => Ok(v),
        Err(e) if e.is_instance_of::<pyo3::exceptions::PyValueError>(py) => Ok(form),
        Err(e) => Err(e),
    }
}

/// Frappe's whitelisted methods RFrappe has (python/frappe/client.py; BOT-03 batch 5a: the desk
/// query helpers and notification counts, python/frappe/desk; batch 5b: assignments, comments,
/// likes and tagged documents; batch 1c: what the scripts and templates of its case list call).
const BUILT_METHODS: &[&str] = &[
    "frappe.ping",
    "frappe.handler.ping",
    "frappe.client.insert",
    "frappe.client.set_value",
    "frappe.client.delete",
    "frappe.client.submit",
    "frappe.client.cancel",
    "frappe.client.get_list",
    "frappe.client.save",
    "frappe.client.get_count",
    "frappe.client.get_value",
    "frappe.client.get_single_value",
    "frappe.client.has_permission",
    "frappe.client.get_doc_permissions",
    "frappe.auth.get_logged_user",
    "frappe.apps.get_apps",
    "frappe.core.doctype.user.user.get_timezones",
    "frappe.handler.download_file",
    "frappe.handler.run_doc_method",
    "frappe.desk.search.search_link",
    "frappe.desk.search.search_widget",
    "frappe.desk.reportview.get",
    "frappe.desk.reportview.get_count",
    "frappe.desk.reportview.delete_items",
    "frappe.desk.calendar.get_events",
    "frappe.desk.notifications.get_notifications",
    "frappe.desk.doctype.event.event.get_events",
    "frappe.desk.form.assign_to.add",
    "frappe.desk.form.assign_to.add_multiple",
    "frappe.desk.form.assign_to.remove",
    "frappe.desk.form.assign_to.remove_multiple",
    "frappe.desk.form.assign_to.close",
    "frappe.desk.form.utils.add_comment",
    "frappe.desk.form.utils.update_comment",
    "frappe.desk.like.toggle_like",
    "frappe.desk.doctype.tag.tag.get_tagged_docs",
    "frappe.desk.doctype.tag.tag.add_tag",
    "frappe.desk.form.load.getdoc",
    "frappe.desk.form.load.getdoctype",
    "frappe.desk.form.load.get_docinfo",
    "frappe.desk.form.load.get_filtered_attachments",
    "frappe.desk.form.load.get_communications",
    "frappe.desk.form.load.get_user_info_for_viewers",
    "frappe.desk.form.linked_with.get_submitted_linked_docs",
    "frappe.desk.form.linked_with.cancel_all_linked_docs",
    "frappe.desk.form.linked_with.get_linked_docs_to_delete",
    "frappe.desk.form.linked_with.delete_all_linked_docs",
    "frappe.desk.form.linked_with.get",
    "frappe.desk.form.linked_with.get_linked_doctypes",
    "frappe.desk.notifications.get_open_count",
    "frappe.desk.doctype.bulk_update.bulk_update.submit_cancel_or_update_docs",
    "frappe.core.doctype.submission_queue.submission_queue.get_latest_submissions",
    "frappe.model.document.unlock_document",
    "frappe.desk.query_report.run",
    "frappe.desk.query_report.export_query",
    "frappe.desk.query_report.get_script",
    "frappe.desk.query_report.get_print_format_data",
    "frappe.desk.query_report.get_data_for_custom_field",
    "frappe.desk.query_report.save_report",
    "frappe.desk.reportview.export_query",
    "frappe.core.doctype.access_log.access_log.make_access_log",
    "frappe.core.doctype.prepared_report.prepared_report.make_prepared_report",
    "frappe.core.doctype.prepared_report.prepared_report.stop_prepared_report",
    "frappe.core.doctype.prepared_report.prepared_report.get_reports_in_queued_state",
    "frappe.core.doctype.prepared_report.prepared_report.delete_prepared_reports",
    "frappe.core.doctype.prepared_report.prepared_report.download_attachment",
    "frappe.core.doctype.prepared_report.prepared_report.enqueue_json_to_csv_conversion",
    "frappe.share.add",
    "frappe.share.get_users",
    "frappe.core.doctype.user_permission.user_permission.add_user_permissions",
    "frappe.core.doctype.user_permission.user_permission.check_applicable_doc_perm",
    "frappe.core.doctype.user_permission.user_permission.clear_user_permissions",
    "frappe.core.doctype.user_permission.user_permission.get_current_user_permissions",
    "frappe.utils.goal.get_monthly_goal_graph_data",
    "frappe.utils.global_search.search",
    "frappe.utils.nestedset.rebuild_tree_for_doctype",
    "frappe.contacts.doctype.contact.contact.get_contact_details",
    "frappe.contacts.doctype.address.address.get_address_display",
    "frappe.contacts.doctype.address.address.get_default_address",
    // The document and the right to print it; the page itself is not built and says so.
    "frappe.utils.print_format.download_pdf",
];

/// Whether stock refuses this name of Frappe's too, so that its own refusal can follow: a function that
/// RFrappe has and does not mark as whitelisted (every one that stock marks is marked here:
/// `bot03_1c_whitelisted_as_in_stock`), or what hangs from an attribute of `frappe` that is no module
/// (`frappe.db.sql`), which stock cannot import either. False for a name RFrappe does not know.
fn stock_refuses(py: Python<'_>, cmd: &str) -> bool {
    let Some((module, name)) = cmd.rsplit_once('.') else {
        return false;
    };
    let refused = || -> PyResult<bool> {
        let f = frappe(py)?;
        if let Some(first) = module.split('.').nth(1) {
            if !f.getattr(first)?.is_instance_of::<PyModule>() {
                return Ok(true);
            }
        }
        let method = py.module(module)?.getattr(name)?;
        Ok(!f.getattr("whitelisted")?.contains(method)?)
    };
    refused().unwrap_or(false)
}

/// `execute_cmd` (frappe:frappe/handler.py:69-89) with `is_whitelisted` and
/// `is_valid_http_method` (frappe:frappe/__init__.py:493-511, handler.py:102-113).
#[pyfunction]
fn execute_cmd<'py>(py: Python<'py>, cmd: &str) -> PyResult<Bound<'py, PyAny>> {
    let f = frappe(py)?;
    let ctx = Ctx::new(py)?;
    // override_whitelisted_method (frappe:frappe/__init__.py:1601-1604): the last override.
    let overrides = ctx.merged_hook("override_whitelisted_methods")?;
    let cmd = overrides
        .as_ref()
        .and_then(|h| h.get(cmd))
        .and_then(|v| v.strings().last().cloned())
        .unwrap_or_else(|| cmd.to_string());
    // An API Server Script of this name comes before the method (:72-75). RFrappe does not run it.
    let script = crate::engine_perm::server_script_map(&ctx)?
        .call_method1("get", ("_api", PyDict::new(py)))?
        .call_method1("get", (cmd.as_str(),))?;
    if script.is_truthy()? {
        return Err(not_built(&format!("the Server Script {}", script.str()?)));
    }
    // Frappe's own whitelisted methods are rebuilt one by one; the others (and the legacy
    // names frappe:frappe/hooks.py:478-492 overrides) fail visibly rather than as a 417.
    if cmd.starts_with("frappe.")
        && !BUILT_METHODS.contains(&cmd.as_str())
        && !stock_refuses(py, &cmd)
    {
        return Err(not_built(&format!("the Frappe method {cmd}")));
    }
    // handler.get_attr (:289-303): a name without a dot is one of the handler module's own.
    let handler = py.module("frappe.handler")?;
    if handler.getattr("_NOT_BUILT")?.contains(cmd.as_str())? {
        return Err(not_built(&format!("the command {cmd}")));
    }
    let method = match handler.getattr("get_attr")?.call1((cmd.as_str(),)) {
        Ok(m) => m,
        Err(e) => {
            let msg = format!(
                "Failed to get method for command {cmd} with {}",
                e.value(py).str()?
            );
            return Err(throw(py, &msg, "ValidationError"));
        }
    };
    // run_doc_method checks the document's method itself (:85-87).
    if !method.eq(handler.getattr("run_doc_method")?)? {
        is_whitelisted(py, &method)?;
        is_valid_http_method(py, &method)?;
    }
    let form = local(py)?.getattr("form_dict")?;
    f.getattr("call")?
        .call((method,), Some(form.cast::<PyDict>()?))
}

/// `is_valid_http_method(method)` (frappe:frappe/handler.py:102-113).
#[pyfunction]
pub(crate) fn is_valid_http_method(py: Python<'_>, method: &Bound<'_, PyAny>) -> PyResult<()> {
    if Ctx::new(py)?.flag_on("in_safe_exec")? || local(py)?.getattr_opt("job")?.is_some() {
        return Ok(());
    }
    let f = frappe(py)?;
    let http_method = local(py)?.getattr("request")?.getattr("method")?;
    let allowed = f
        .getattr("allowed_http_methods_for_whitelisted_func")?
        .get_item(method)?;
    if !allowed.contains(http_method)? {
        f.getattr("throw_permission_error")?.call0()?;
    }
    Ok(())
}

/// `frappe.is_whitelisted(method)` (frappe:frappe/__init__.py:493-511).
#[pyfunction]
pub(crate) fn is_whitelisted(py: Python<'_>, method: &Bound<'_, PyAny>) -> PyResult<()> {
    let f = frappe(py)?;
    let ctx = Ctx::new(py)?;
    let whitelisted = f.getattr("whitelisted")?;
    let guest = f.getattr("guest_methods")?;
    let user = ctx.user()?;
    let is_guest = user == "Guest";
    if !whitelisted.contains(method)? || (is_guest && !guest.contains(method)?) {
        if whitelisted.contains(method)?
            && is_guest
            && local(py)?
                .getattr("response")?
                .call_method1("get", ("session_expired",))?
                .is_truthy()?
        {
            return Err(raise_exc(py, "SessionExpired"));
        }
        let qual = format!(
            "{}.{}",
            method.getattr("__module__")?.str()?,
            method.getattr("__name__")?.str()?
        );
        let detail = format!(
            "Function {} is not whitelisted.",
            f.getattr("bold")?.call1((qual,))?.str()?
        );
        let msg = format!("<p>You are not permitted to access this resource. Login to access</p><div>{detail}</div>");
        return Err(ctx.throw_titled(&msg, "PermissionError", "Method Not Allowed"));
    }
    if is_guest && !f.getattr("xss_safe_methods")?.contains(method)? {
        // frappe:frappe/__init__.py:506-511: each argument that is text.
        let sanitize_html = py
            .module("frappe.utils.html_utils")?
            .getattr("sanitize_html")?;
        let form = local(py)?.getattr("form_dict")?;
        for item in form
            .call_method0("copy")?
            .call_method0("items")?
            .try_iter()?
        {
            let (key, value) = item?.extract::<(Bound<'_, PyAny>, Bound<'_, PyAny>)>()?;
            if value.is_instance_of::<pyo3::types::PyString>() {
                form.set_item(key, sanitize_html.call1((value,))?)?;
            }
        }
    }
    Ok(())
}

/// `frappe.override_whitelisted_method(original_method)` (frappe:frappe/__init__.py:1601-1604).
#[pyfunction]
pub(crate) fn override_whitelisted_method(
    py: Python<'_>,
    original_method: &str,
) -> PyResult<String> {
    let ctx = Ctx::new(py)?;
    let overrides = ctx.merged_hook("override_whitelisted_methods")?;
    Ok(overrides
        .as_ref()
        .and_then(|h| h.get(original_method))
        .and_then(|v| v.strings().last().cloned())
        .unwrap_or_else(|| original_method.to_string()))
}

/// `build_response("json")` → `as_json` (frappe:frappe/utils/response.py:91-156).
fn build_json_response(py: Python<'_>) -> PyResult<Bound<'_, PyAny>> {
    let local = local(py)?;
    let response = local.getattr("response")?;
    if response.contains("docs")? && !response.get_item("docs")?.is_truthy()? {
        response.del_item("docs")?;
    }
    let kind = response.call_method1("get", ("type",))?;
    if kind.is_truthy()? && kind.eq("binary")? {
        return crate::report_export::as_binary(py);
    }
    if kind.is_truthy()? && kind.extract::<String>().ok().as_deref() != Some("json") {
        return match kind.extract::<String>().ok().as_deref() {
            Some("download") => crate::client::as_raw(py),
            Some("csv") => crate::client::as_csv(py),
            _ => Err(not_built(&format!("responses of type {}", kind.str()?))),
        };
    }
    if is_api_v2(py)? {
        make_logs_v2(py)?;
    } else {
        make_logs_v1(py)?;
    }
    let out = py
        .module("werkzeug.wrappers")?
        .getattr("Response")?
        .call0()?;
    let status = response.call_method1("get", ("http_status_code",))?;
    if status.is_truthy()? {
        out.setattr("status_code", &status)?;
        response.del_item("http_status_code")?;
    }
    out.setattr("mimetype", "application/json")?;
    let kw = PyDict::new(py);
    kw.set_item(
        "default",
        py.module("frappe.utils.response")?
            .getattr("json_handler")?,
    )?;
    kw.set_item("separators", PyTuple::new(py, [",", ":"])?)?;
    kw.set_item("ensure_ascii", false)?;
    let body = py
        .module("json")?
        .getattr("dumps")?
        .call((response,), Some(&kw))?;
    out.setattr("data", body.call_method1("encode", ("utf-8",))?)?;
    Ok(out)
}

fn compact_json<'py>(py: Python<'py>, v: &Bound<'py, PyAny>) -> PyResult<Bound<'py, PyAny>> {
    let kw = PyDict::new(py);
    kw.set_item("separators", PyTuple::new(py, [",", ":"])?)?;
    kw.set_item("ensure_ascii", false)?;
    kw.set_item(
        "default",
        py.module("frappe.utils.response")?
            .getattr("json_handler")?,
    )?;
    py.module("json")?.getattr("dumps")?.call((v,), Some(&kw))
}

fn traceback_allowed(py: Python<'_>, status: u16) -> PyResult<bool> {
    let local = local(py)?;
    if local.getattr_opt("db")?.is_none_or(|d| d.is_none()) {
        return Ok(false);
    }
    let dev = frappe(py)?.getattr("_dev_server")?.is_truthy()?;
    let allow = setting_on(py, "allow_error_traceback")?;
    let ctx = Ctx::new(py)?;
    let disable = ctx.flag_on("disable_traceback")?;
    let system_user = if allow && !disable {
        let user = ctx.user()?;
        let rows = ctx.sql(
            "select `user_type` from `tabUser` where `name`=%s",
            vec![ctx.s(&user)],
        )?;
        match rows.try_iter()?.next() {
            Some(r) => {
                r?.get_item(0)?.extract::<Option<String>>()?.as_deref() == Some("System User")
            }
            None => false,
        }
    } else {
        false
    };
    Ok(core::traceback_allowed(
        dev,
        allow,
        disable,
        system_user,
        status,
        conf(py, "logging")?.is_truthy()?,
    ))
}

/// `get_api_version` (frappe:frappe/api/__init__.py:102-108).
fn is_api_v2(py: Python<'_>) -> PyResult<bool> {
    let path: String = local(py)?.getattr("request")?.getattr("path")?.extract()?;
    Ok(path.starts_with("/api/v2"))
}

/// `_make_logs_v2` (frappe:frappe/utils/response.py:212-219).
fn make_logs_v2(py: Python<'_>) -> PyResult<()> {
    let local = local(py)?;
    let response = local.getattr("response")?;
    let messages = local.getattr("message_log")?;
    if messages.is_truthy()? {
        response.set_item("messages", messages)?;
    }
    let debug = local.getattr("debug_log")?;
    if debug.is_truthy()? && traceback_allowed(py, 500)? {
        let out = PyList::empty(py);
        for m in debug.try_iter()? {
            out.append([("message", m?)].into_py_dict(py)?)?;
        }
        response.set_item("debug", out)?;
    }
    Ok(())
}

/// `response.errors` of `report_error` for `/api/v2` (response.py:55-61), with
/// `_link_error_with_message_log` (:81-88): the message that the exception itself logged moves there.
fn report_error_v2(py: Python<'_>, err: &PyErr, traceback: Option<&str>) -> PyResult<()> {
    let local = local(py)?;
    let error = [("type", err.get_type(py).name()?)].into_py_dict(py)?;
    if let Some(text) = traceback {
        error.set_item("exception", text)?;
    }
    let id = err.value(py).getattr_opt("__frappe_exc_id")?;
    let id = id.unwrap_or_else(|| py.None().into_bound(py));
    let messages = local.getattr("message_log")?;
    for message in messages.call_method0("copy")?.try_iter()? {
        let message = message?;
        if message.call_method1("get", ("__frappe_exc_id",))?.eq(&id)? {
            error.call_method1("update", (&message,))?;
            messages.call_method1("remove", (&message,))?;
            for key in ["raise_exception", "__frappe_exc_id"] {
                error.call_method1("pop", (key, py.None()))?;
            }
            break;
        }
    }
    let response = local.getattr("response")?;
    response.set_item("errors", PyList::new(py, [error])?)
}

/// `_make_logs_v1` (frappe:frappe/utils/response.py:190-209).
fn make_logs_v1(py: Python<'_>) -> PyResult<()> {
    let local = local(py)?;
    let response = local.getattr("response")?;
    let error_log = local.getattr("error_log")?;
    if error_log.is_truthy()? && traceback_allowed(py, 500)? {
        return Err(not_built(
            "exc and _exc_source in responses (error_log with tracebacks allowed)",
        ));
    }
    let messages = local.getattr("message_log")?;
    if messages.is_truthy()? {
        let inner = PyList::empty(py);
        for m in messages.try_iter()? {
            inner.append(compact_json(py, &m?)?)?;
        }
        response.set_item("_server_messages", compact_json(py, inner.as_any())?)?;
    }
    if local.getattr("debug_log")?.is_truthy()? && traceback_allowed(py, 500)? {
        response.set_item(
            "_debug_messages",
            compact_json(py, &local.getattr("debug_log")?)?,
        )?;
    }
    let error_message = Ctx::new(py)?.flag("error_message")?;
    if error_message.is_truthy()? {
        response.set_item("_error_message", error_message)?;
    }
    Ok(())
}

/// `handle_exception` (frappe:frappe/app.py:363-438) under `handle_does_not_exist_error`
/// (frappe:frappe/permissions.py:941-957), JSON responses only.
fn handle_exception<'py>(py: Python<'py>, err: PyErr) -> PyResult<Bound<'py, PyAny>> {
    let f = frappe(py)?;
    let mut err = err;
    if err.is_instance(py, &f.getattr("DoesNotExistError")?) {
        if let Some(doctype) = err
            .value(py)
            .getattr_opt("doctype")?
            .filter(|d| d.is_truthy().unwrap_or(false))
        {
            let doctype: String = doctype.extract()?;
            if let Err(perm) = site::check_doctype_permission(&Ctx::new(py)?, &doctype, "read") {
                if perm.is_instance(py, &f.getattr("PermissionError")?) {
                    err = perm;
                } else {
                    return Err(perm);
                }
            }
        }
    }
    let value = err.value(py);
    let status: u16 = value
        .getattr_opt("http_status_code")?
        .map(|s| s.extract())
        .transpose()?
        .unwrap_or(500);
    let local = local(py)?;
    let request = local.getattr("request")?;
    let accept = header(&request, "Accept")?;
    let path: String = request.getattr("path")?.extract()?;
    let is_ajax = local
        .getattr_opt("is_ajax")?
        .is_some_and(|a| a.is_truthy().unwrap_or(false));
    let session = local.getattr("session")?;
    if !session
        .getattr_opt("user")?
        .is_some_and(|u| u.is_truthy().unwrap_or(false))
    {
        session.setattr("user", "Guest")?;
    }
    if local
        .getattr_opt("mcp_request")?
        .is_some_and(|m| m.is_truthy().unwrap_or(false))
    {
        return Err(not_built("MCP requests"));
    }
    if !core::respond_as_json(accept.as_deref(), is_ajax, &path) {
        return Err(not_built("HTML error pages"));
    }
    // report_error(status) (response.py:39-65).
    let v2 = is_api_v2(py)?;
    let mut traceback = None;
    if traceback_allowed(py, status)? && (status != 404 || conf(py, "logging")?.is_truthy()?) {
        let tb = py
            .module("traceback")?
            .call_method1("format_exception", (value,))?;
        let text: String = pyo3::types::PyString::new(py, "")
            .call_method1("join", (tb,))?
            .extract()?;
        if v2 {
            println!("{text}");
            traceback = Some(text);
        } else {
            f.getattr("errprint")?.call1((text.as_str(),))?;
            local
                .getattr("response")?
                .set_item("exception", text.lines().last().unwrap_or(""))?;
        }
    }
    if v2 {
        report_error_v2(py, &err, traceback.as_deref())?;
    } else {
        local
            .getattr("response")?
            .set_item("exc_type", err.get_type(py).name()?)?;
    }
    let response = build_json_response(py)?;
    response.setattr("status_code", status)?;
    if err.get_type(py).is(&f.getattr("AuthenticationError")?) {
        if let Some(lm) = local.getattr_opt("login_manager")? {
            lm.call_method0("clear_cookies")?;
        }
    }
    if status >= 500 || conf(py, "developer_mode")?.is_truthy()? {
        // log_error_snapshot (frappe:frappe/utils/error.py:205-219) defers an Error Log insert
        // to Redis: not built. The request's own exception is the cause, so it is in the log.
        let refused = not_built("the Error Log snapshot of a 5xx or developer-mode error");
        refused.set_cause(py, Some(err));
        return Err(refused);
    }
    Ok(response)
}

/// `sync_database` (frappe:frappe/app.py:441-455).
fn sync_database(py: Python<'_>, request: &Bound<'_, PyAny>) -> PyResult<()> {
    let Some(db) = crate::current_db_opt(py)? else {
        return Ok(());
    };
    let method: String = request.getattr("method")?.extract()?;
    let commit_flag = Ctx::new(py)?.flag_on("commit")?;
    db.get().note(|| {
        format!(
            "[txn] rust:serve::sync_database {method} flags.commit={commit_flag}: the request's \
             terminal commit or rollback; no Python callback besides the Database's \
             before_commit/after_commit managers (stock frappe:frappe/app.py:441-455)"
        )
    });
    match core::sync_database(&method, commit_flag) {
        TxnEnd::Commit => db.get().commit(py, true)?,
        TxnEnd::Rollback => db.get().rollback(py, None, true)?,
    }
    if let Some(session) = local_attr(py, "session_obj")? {
        let update = session.getattr("update")?;
        request
            .getattr("after_response")?
            .call_method1("add", (update,))?;
    }
    Ok(())
}

fn log_error_to_logger(
    py: Python<'_>,
    logger: Option<&str>,
    message: &str,
    err: &PyErr,
) -> PyResult<()> {
    let kw = PyDict::new(py);
    kw.set_item("exc_info", err.value(py))?;
    let name = match logger {
        Some(n) => format!("frappe.{n}"),
        None => "frappe".into(),
    };
    py.module("logging")?
        .call_method1("getLogger", (name,))?
        .call_method("error", (message,), Some(&kw))?;
    Ok(())
}

/// `frappe.app.application` after Werkzeug wrapped the environ (frappe:frappe/app.py:109-179).
#[pyfunction]
fn handle_request<'py>(py: Python<'py>, request: Bound<'py, PyAny>) -> PyResult<Bound<'py, PyAny>> {
    // ARC-01: the trace starts before the site is bound (RFRAPPE_TRACE).
    trace::begin_unit();
    let outcome = init_request(py, &request)
        .and_then(|()| validate_auth(py, &request))
        .and_then(|()| dispatch(py, &request));
    let response = match outcome {
        Ok(r) => {
            sync_database(py, &request)?;
            r
        }
        Err(e) => {
            let r = if is_instance(py, &e, "werkzeug.exceptions", "HTTPException")? {
                e.value(py)
                    .call_method1("get_response", (request.getattr("environ")?,))
            } else {
                handle_exception(py, e)
            };
            // Stock rolls back after handle_exception (app.py:172-175). When RFrappe's
            // handle_exception refuses (a path not built), the rollback still runs before the
            // refusal leaves, and frappe.app.application closes the connection (frappe.destroy).
            if let Some(db) = crate::current_db_opt(py)? {
                db.get().rollback(py, None, true)?;
            }
            r?
        }
    };
    // after_request hooks (app.py:182-187): failures are logged and swallowed.
    if local_attr(py, "initialised")?.is_some_and(|i| i.is_truthy().unwrap_or(false)) {
        let run = || -> PyResult<()> {
            for hook in hooks(py, "after_request")? {
                let kw = PyDict::new(py);
                kw.set_item("response", &response)?;
                kw.set_item("request", &request)?;
                run_hook(py, &hook, &kw)?;
            }
            Ok(())
        };
        if let Err(e) = run() {
            if e.is_instance_of::<PyNotImplementedError>(py) {
                return Err(e);
            }
            log_error_to_logger(py, None, "Failed to run after request hook", &e)?;
        }
    }
    // log_request (app.py:242-258).
    if local_attr(py, "conf")?.is_some() && conf(py, "enable_frappe_logger")?.is_truthy()? {
        return Err(not_built("the request log (enable_frappe_logger)"));
    }
    process_response(py, &response)?;
    Ok(response)
}

/// `set_authenticate_headers` (frappe:frappe/app.py:332-338) with `get_resource_url`
/// (frappe:frappe/integrations/oauth2.py:540-543). The MCP endpoint's variant reads a System
/// Settings table field RFrappe does not load, so it fails visibly.
fn set_authenticate_headers(py: Python<'_>, headers: &Bound<'_, PyAny>) -> PyResult<()> {
    let request = frappe(py)?.getattr("request")?;
    let path: String = request.getattr("path")?.extract()?;
    if path == "/api/v2/mcp" {
        return Err(not_built(
            "WWW-Authenticate for the MCP endpoint (additional_mcp_roles)",
        ));
    }
    let url = py
        .module("urllib.parse")?
        .call_method1("urlparse", (request.getattr("url")?,))?;
    let scheme: String = url.getattr("scheme")?.extract()?;
    let netloc: String = url.getattr("netloc")?.extract()?;
    headers.set_item(
        "WWW-Authenticate",
        format!(
            "Bearer resource_metadata=\"{scheme}://{netloc}/.well-known/oauth-protected-resource\""
        ),
    )
}

fn oauth_resource_metadata(py: Python<'_>) -> PyResult<bool> {
    let ctx = Ctx::new(py)?;
    let rows = ctx.sql(
        "select `value` from `tabSingles` where `doctype`='OAuth Settings' and `field`='show_protected_resource_metadata'",
        vec![],
    )?;
    let value: Option<String> = match rows.try_iter()?.next() {
        Some(row) => row?.get_item(0)?.extract()?,
        None => None,
    };
    Ok(value.is_some_and(|v| v.trim().parse::<f64>().unwrap_or(0.0) != 0.0))
}

/// `process_response` (frappe:frappe/app.py:262-292).
fn process_response(py: Python<'_>, response: &Bound<'_, PyAny>) -> PyResult<()> {
    let headers = response.getattr("headers")?;
    headers.call_method1(
        "setdefault",
        (
            "Cache-Control",
            "no-store,no-cache,must-revalidate,max-age=0",
        ),
    )?;
    let local = local(py)?;
    if local.getattr_opt("conf")?.is_some() {
        let cors = local
            .getattr_opt("allow_cors")?
            .map(Ok)
            .unwrap_or_else(|| conf(py, "allow_cors"))?;
        if cors.is_truthy()? {
            return Err(not_built("CORS headers (allow_cors)"));
        }
    }
    let status: u16 = response.getattr("status_code")?.extract()?;
    // is_oauth_metadata_enabled("resource") (frappe:frappe/integrations/oauth2.py:523-537):
    // OAuth Settings.show_protected_resource_metadata, read from tabSingles (stock reads it
    // through its document cache, which RFrappe does not read).
    if (status == 401 || status == 403) && oauth_resource_metadata(py)? {
        set_authenticate_headers(py, &headers)?;
    }
    if let Some(extra) = local.getattr_opt("response_headers")? {
        headers.call_method1("update", (extra,))?;
    }
    let public = headers
        .call_method1("getlist", ("Cache-Control",))?
        .try_iter()?
        .any(|h| {
            h.and_then(|h| h.extract::<String>())
                .is_ok_and(|h| h.contains("public"))
        });
    if let Some(cm) = local.getattr_opt("cookie_manager")? {
        if !public {
            cm.call_method1("flush_cookies", (response,))?;
        }
    }
    if frappe(py)?.getattr("_dev_server")?.is_truthy()? {
        headers.call_method1(
            "update",
            ([(
                "Cache-Control",
                "no-store,no-cache,must-revalidate,max-age=0",
            )]
            .into_py_dict(py)?,),
        )?;
    }
    Ok(())
}

/// `run_after_response_callbacks` (frappe:frappe/app.py:53-89): rate_limiter.update and
/// recorder.dump (nothing to do: RFrappe refuses to start either), then the request's queue,
/// each failure logged on the `frappe.after_response` logger.
#[pyfunction]
fn after_response(py: Python<'_>) -> PyResult<()> {
    if local_attr(py, "rate_limiter")?.is_some() || local_attr(py, "_recorder")?.is_some() {
        return Err(not_built(
            "the rate limiter or the recorder after the response",
        ));
    }
    let request = local_attr(py, "request")?;
    let manager = match request.and_then(|r| r.getattr_opt("after_response").ok().flatten()) {
        Some(m) => m,
        None => {
            py.module("logging")?
                .call_method1("getLogger", ("frappe.after_response",))?
                .call_method1(
                    "error",
                    ("No request or after_response callback manager found",),
                )?;
            return Ok(());
        }
    };
    let manager = manager.cast_into::<CallbackManager>()?;
    while let Some(func) = manager.get().pop() {
        if let Err(e) = func.call0(py) {
            // Stock catches Exception only (app.py:82-89): anything else ends the drain, so that
            // no later callback commits what this one left half done.
            if !e.is_instance_of::<pyo3::exceptions::PyException>(py) {
                return Err(e);
            }
            let repr = func.bind(py).repr()?.to_string();
            log_error_to_logger(
                py,
                Some("after_response"),
                &format!("Failed to run after response callback: {repr}"),
                &e,
            )?;
        }
    }
    Ok(())
}

pub fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_class::<CallbackManager>()?;
    module.add_class::<CookieManager>()?;
    module.add_class::<Session>()?;
    module.add_class::<LoginManager>()?;
    module.add_class::<HTTPRequest>()?;
    module.add_function(wrap_pyfunction!(handle_request, module)?)?;
    module.add_function(wrap_pyfunction!(execute_cmd, module)?)?;
    module.add_function(wrap_pyfunction!(is_valid_http_method, module)?)?;
    module.add_function(wrap_pyfunction!(init_request, module)?)?;
    module.add_function(wrap_pyfunction!(get_system_settings, module)?)?;
    module.add_function(wrap_pyfunction!(after_response, module)?)?;
    module.add_function(wrap_pyfunction!(is_whitelisted, module)?)?;
    module.add_function(wrap_pyfunction!(override_whitelisted_method, module)?)?;
    Ok(())
}
