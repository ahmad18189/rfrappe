//! Request and job decisions (piece 3, docs/contracts/p3-requests-jobs.md): routing, the terminal
//! transaction, error status and format, the authorization header, session ids, and the RQ names
//! and limits of a job. Pure functions; `frappe-py` applies them to the live request.

/// `UNSAFE_HTTP_METHODS` (frappe:frappe/auth.py:29).
pub const UNSAFE_HTTP_METHODS: [&str; 4] = ["POST", "PUT", "DELETE", "PATCH"];

/// Stock's before/after hooks that RFrappe rebuilds as checks (frappe:frappe/hooks.py:538-568).
/// Each runs only as the condition under which stock's hook does nothing; when the condition
/// does not hold, `frappe-py` fails visibly.
pub const BUILT_IN_HOOKS: [&str; 6] = [
    "frappe.recorder.record",
    "frappe.recorder.dump",
    "frappe.monitor.start",
    "frappe.monitor.stop",
    "frappe.rate_limiter.apply",
    "frappe.integrations.oauth2.set_cors_for_privileged_requests",
];

/// `frappe.flow.launcher.add_to_page` and `frappe.utils.file_lock.release_document_locks`, the
/// other two built-ins, also do nothing in the cases RFrappe serves (see `frappe-py`).
pub const BUILT_IN_NOOP_WHEN: [&str; 2] = [
    "frappe.flow.launcher.add_to_page",
    "frappe.utils.file_lock.release_document_locks",
];

/// An `/api` route (frappe:frappe/api/v1.py:146-154, mounted at `/api` and `/api/v1` by
/// frappe:frappe/api/__init__.py:91-100; werkzeug `Map(strict_slashes=False, merge_slashes=False)`).
#[derive(Debug, PartialEq, Eq)]
pub enum Route {
    Method(String),
    List(String),
    Create(String),
    Read(String, String),
    Update(String, String),
    Delete(String, String),
    ExecuteDocMethod(String, String),
    /// `/api/v2/document/<doctype>/<name>/method/<method>` (frappe:frappe/api/v2.py:379-383).
    V2DocMethod(String, String, String),
    /// The rest of `/api/v2`: not built.
    V2,
    /// No rule matched: stock raises `frappe.DoesNotExistError` (api/__init__.py:61-62).
    NotFound,
    /// A rule matched the path but not the method: werkzeug's `MethodNotAllowed` (405).
    MethodNotAllowed(Vec<&'static str>),
}

/// Match `path` (already percent-decoded, as werkzeug's `request.path`) and `method`.
pub fn route(path: &str, method: &str) -> Route {
    let rest = if path == "/api/v2" || path.starts_with("/api/v2/") {
        return v2_doc_method(path, method).unwrap_or(Route::V2);
    } else if let Some(r) = path.strip_prefix("/api/v1/").filter(|r| matches_v1(r)) {
        r
    } else if let Some(r) = path.strip_prefix("/api/") {
        r
    } else {
        return Route::NotFound;
    };
    // werkzeug matches HEAD wherever GET is allowed.
    let m = if method == "HEAD" { "GET" } else { method };
    if let Some(name) = rest.strip_prefix("method/") {
        // `<path:method>`: one or more characters; a trailing slash is left to strict_slashes.
        let name = name.strip_suffix('/').unwrap_or(name);
        return if name.is_empty() {
            Route::NotFound
        } else {
            Route::Method(name.to_string())
        };
    }
    let Some(res) = rest.strip_prefix("resource/") else {
        return Route::NotFound;
    };
    let (doctype, name) = match res.split_once('/') {
        None => (res, None),
        Some((d, n)) => (d, Some(n.strip_suffix('/').unwrap_or(n))),
    };
    if doctype.is_empty() {
        return Route::NotFound;
    }
    let d = doctype.to_string();
    match name.filter(|n| !n.is_empty()) {
        None => match m {
            "GET" | "QUERY" => Route::List(d),
            "POST" => Route::Create(d),
            _ => Route::MethodNotAllowed(vec!["GET", "HEAD", "POST", "QUERY"]),
        },
        Some(n) => {
            let n = n.to_string();
            match m {
                "GET" => Route::Read(d, n),
                "PUT" => Route::Update(d, n),
                "DELETE" => Route::Delete(d, n),
                "POST" | "QUERY" => Route::ExecuteDocMethod(d, n),
                _ => Route::MethodNotAllowed(vec!["DELETE", "GET", "HEAD", "POST", "PUT", "QUERY"]),
            }
        }
    }
}

/// The document name may hold slashes, the method may not: the last `/method/` divides them.
fn v2_doc_method(path: &str, method: &str) -> Option<Route> {
    if !["GET", "HEAD", "POST", "QUERY"].contains(&method) {
        return None;
    }
    let rest = path.strip_prefix("/api/v2/document/")?;
    let (doctype, rest) = rest.split_once('/')?;
    let (name, method) = rest
        .strip_suffix('/')
        .unwrap_or(rest)
        .rsplit_once("/method/")?;
    let whole = |s: &str| !s.is_empty() && !s.starts_with('/');
    (!doctype.is_empty() && whole(name) && !method.is_empty() && !method.contains('/'))
        .then(|| Route::V2DocMethod(doctype.into(), name.into(), method.into()))
}

fn matches_v1(rest: &str) -> bool {
    rest.starts_with("method/") || rest.starts_with("resource/")
}

/// How a request's transaction ends without an exception (frappe:frappe/app.py:441-451).
#[derive(Debug, PartialEq, Eq)]
pub enum TxnEnd {
    Commit,
    Rollback,
}

pub fn sync_database(method: &str, flags_commit: bool) -> TxnEnd {
    if UNSAFE_HTTP_METHODS.contains(&method) || flags_commit {
        TxnEnd::Commit
    } else {
        TxnEnd::Rollback
    }
}

/// `respond_as_json` of frappe:frappe/app.py:366-369.
pub fn respond_as_json(accept: Option<&str>, is_ajax: bool, path: &str) -> bool {
    let header = accept.unwrap_or("");
    (accept.is_some_and(|a| !a.is_empty()) && (is_ajax || header.contains("application/json")))
        || (path.starts_with("/api/") && !header.starts_with("text"))
}

/// Whether the error response carries the traceback (frappe:frappe/utils/response.py:43,68-78):
/// `_dev_server`, or System Settings allow_error_traceback for a system user without
/// `flags.disable_traceback`; never for a 404 unless `conf.logging`.
pub fn traceback_allowed(
    dev_server: bool,
    allow_error_traceback: bool,
    disable_traceback: bool,
    system_user: bool,
    status: u16,
    conf_logging: bool,
) -> bool {
    let allowed = dev_server || (allow_error_traceback && !disable_traceback && system_user);
    allowed && (status != 404 || conf_logging)
}

/// The `Authorization` header split as stock splits it: `str.split(" ")`
/// (frappe:frappe/auth.py:645).
pub fn authorization_parts(header: &str) -> Vec<&str> {
    header.split(' ').collect()
}

/// What `validate_auth_via_api_keys` does with a two-part header (frappe:frappe/auth.py:707-730).
#[derive(Debug, PartialEq, Eq)]
pub enum ApiKeyAuth {
    /// `token key:secret`, or `basic` whose decoded text is `key:secret`.
    Pair(String, String),
    /// The scheme is base64 and the text did not decode: `InvalidAuthorizationToken`.
    BadBase64,
    /// Neither scheme, or not exactly two `:`-separated parts: stock passes
    /// (`except (AttributeError, TypeError, ValueError): pass`).
    Skip,
}

pub fn api_key_auth(
    scheme: &str,
    token: &str,
    decode_base64: impl Fn(&str) -> Option<String>,
) -> ApiKeyAuth {
    let text = match scheme.to_lowercase().as_str() {
        "basic" => match decode_base64(token) {
            Some(t) => t,
            None => return ApiKeyAuth::BadBase64,
        },
        "token" => token.to_string(),
        _ => return ApiKeyAuth::Skip,
    };
    let parts: Vec<&str> = text.split(':').collect();
    match parts.as_slice() {
        [k, s] => ApiKeyAuth::Pair(k.to_string(), s.to_string()),
        _ => ApiKeyAuth::Skip,
    }
}

/// `hash_sid` (frappe:frappe/sessions.py:30-42): "Guest" and empty stay as they are.
pub fn hash_sid(sid: &str) -> String {
    use sha2::{Digest, Sha256};
    if sid.is_empty() || sid == "Guest" {
        return sid.to_string();
    }
    Sha256::digest(sid.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// `Session.update`'s condition for writing (frappe:frappe/sessions.py:448-468).
pub fn session_update_due(
    user: &str,
    force: bool,
    since_last_update: Option<f64>,
    expiry_seconds: i64,
    update_in_cache: bool,
    read_only: bool,
) -> bool {
    if user == "Guest" {
        return false;
    }
    let half = expiry_seconds as f64 / 2.0;
    let threshold = if half.min(600.0) == 0.0 {
        600.0
    } else {
        half.min(600.0)
    };
    (force || since_last_update.is_none_or(|t| t > threshold) || update_in_cache) && !read_only
}

/// `get_expiry_in_seconds` (frappe:frappe/sessions.py:543-548) of an "hh:mm:ss" period.
pub fn expiry_in_seconds(expiry: &str) -> i64 {
    let parts: Vec<i64> = expiry
        .split(':')
        .map(|p| p.trim().parse().unwrap_or(0))
        .collect();
    let at = |i: usize| parts.get(i).copied().unwrap_or(0);
    at(0) * 3600 + at(1) * 60 + at(2)
}

/// The RQ job id of an enqueue (frappe:frappe/utils/background_jobs.py:777-789).
pub fn job_id(site: &str, job_id: Option<&str>, uuid4: &str) -> String {
    match job_id.filter(|j| !j.is_empty()) {
        None => format!("{site}||{uuid4}"),
        Some(j) => format!("{site}||{}", j.replace(':', "|")),
    }
}

/// `get_bench_id` (frappe:frappe/utils/__init__.py:662-663).
pub fn bench_id(conf_bench_id: Option<&str>, bench_path: &str) -> String {
    match conf_bench_id {
        Some(id) => id.to_string(),
        None => bench_path.trim_matches('/').replace('/', "-"),
    }
}

/// `generate_qname` (frappe:frappe/utils/background_jobs.py:750-757).
pub fn queue_name(bench_id: &str, qtype: &str) -> String {
    format!("{bench_id}:{qtype}")
}

/// `get_queues_timeout` (frappe:frappe/utils/background_jobs.py:102-121): the queues and their
/// timeouts, `workers` of the common config last.
pub fn queues_timeout(custom: &[(String, Option<i64>)]) -> Vec<(String, i64)> {
    let mut out: Vec<(String, i64)> = vec![
        ("short".into(), 300),
        ("default".into(), 300),
        ("long".into(), 1500),
    ];
    for (name, timeout) in custom {
        let t = timeout.unwrap_or(300);
        match out.iter_mut().find(|(n, _)| n == name) {
            Some(slot) => slot.1 = t,
            None => out.push((name.clone(), t)),
        }
    }
    out
}

/// `has_html_tags` (frappe:frappe/utils/html_utils.py:13,138-140): a match of
/// `<[a-zA-Z][^>]*>`. A Guest call's string argument without one is left as it is by
/// `sanitize_html` (frappe:frappe/utils/html_utils.py:175-180, frappe:frappe/__init__.py:506-511).
pub fn has_html_tag(text: &str) -> bool {
    let b = text.as_bytes();
    b.iter().enumerate().any(|(i, &c)| {
        c == b'<' && b.get(i + 1).is_some_and(u8::is_ascii_alphabetic) && b[i + 1..].contains(&b'>')
    })
}

/// `validate_queue` (frappe:frappe/utils/background_jobs.py:675-693): the message stock throws.
pub fn validate_queue(queue: &str, queues: &[(String, i64)]) -> Result<(), String> {
    if queues.iter().any(|(n, _)| n == queue) {
        Ok(())
    } else {
        let names: Vec<&str> = queues.iter().map(|(n, _)| n.as_str()).collect();
        Err(format!("Queue should be one of {}", names.join(", ")))
    }
}

/// RQ ttls stock passes (frappe:frappe/utils/background_jobs.py:42-44,245-246).
pub const RQ_JOB_FAILURE_TTL: i64 = 7 * 24 * 60 * 60;
pub const RQ_RESULTS_TTL: i64 = 10 * 60;
pub const MAX_QUEUED_JOBS: i64 = 500;

/// Whether `_execute_job` retries a failed job (frappe:frappe/utils/background_jobs.py:349-367):
/// a deadlock, lock-wait timeout or `RetryBackgroundJobError`, fewer than five retries so far.
pub fn retry_job(retry: i64, deadlock_or_timeout: bool) -> Option<u64> {
    (retry < 5 && deadlock_or_timeout).then(|| (retry + 1) as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arc03_guest_arguments_with_tags_are_the_only_ones_sanitize_html_changes() {
        assert!(has_html_tag("<b>x</b>"));
        assert!(has_html_tag("a <img src=x> b"));
        assert!(!has_html_tag("1 < 2 > 0"), "a tag starts with a letter");
        assert!(!has_html_tag("<b"), "no closing >");
        assert!(!has_html_tag("<é>"), "[a-zA-Z] is ASCII only");
        assert!(!has_html_tag(""));
    }

    #[test]
    fn api01_routes_match_stocks_v1_rules() {
        assert_eq!(
            route("/api/resource/M5 Order", "POST"),
            Route::Create("M5 Order".into())
        );
        assert_eq!(
            route("/api/v1/resource/M5 Order", "GET"),
            Route::List("M5 Order".into())
        );
        assert_eq!(
            route("/api/resource/M5 Order/", "GET"),
            Route::List("M5 Order".into())
        );
        assert_eq!(
            route("/api/resource/M5 Order/a/b", "GET"),
            Route::Read("M5 Order".into(), "a/b".into())
        );
        assert_eq!(
            route("/api/resource/M5 Order/x/", "PUT"),
            Route::Update("M5 Order".into(), "x".into())
        );
        assert_eq!(
            route("/api/resource/M5 Order/x", "DELETE"),
            Route::Delete("M5 Order".into(), "x".into())
        );
        assert_eq!(
            route("/api/resource/M5 Order/x", "HEAD"),
            Route::Read("M5 Order".into(), "x".into())
        );
        assert_eq!(
            route("/api/method/frappe.client.submit", "POST"),
            Route::Method("frappe.client.submit".into())
        );
        assert_eq!(
            route("/api/resource/M5 Order", "PUT"),
            Route::MethodNotAllowed(vec!["GET", "HEAD", "POST", "QUERY"])
        );
        assert_eq!(route("/api/resource/", "GET"), Route::NotFound);
        assert_eq!(route("/api/other", "GET"), Route::NotFound);
        assert_eq!(route("/api/v2/document/x", "GET"), Route::V2);
        let doc_method =
            |name: &str| Route::V2DocMethod("M5 Order".into(), name.into(), "submit".into());
        for (path, name) in [
            ("x/method/submit", "x"),
            ("a/b/method/submit/", "a/b"),
            ("a/method/b/method/submit", "a/method/b"),
        ] {
            let path = format!("/api/v2/document/M5 Order/{path}");
            assert_eq!(route(&path, "POST"), doc_method(name));
            assert_eq!(route(&path, "PUT"), Route::V2);
        }
        for path in [
            "x",
            "x/copy",
            "method/submit",
            "x/method/",
            "/method/submit",
        ] {
            assert_eq!(
                route(&format!("/api/v2/document/M5 Order/{path}"), "GET"),
                Route::V2
            );
        }
    }

    #[test]
    fn arc03_unsafe_methods_commit_and_safe_ones_roll_back() {
        assert_eq!(sync_database("POST", false), TxnEnd::Commit);
        assert_eq!(sync_database("DELETE", false), TxnEnd::Commit);
        assert_eq!(sync_database("GET", false), TxnEnd::Rollback);
        assert_eq!(sync_database("GET", true), TxnEnd::Commit);
        assert_eq!(sync_database("OPTIONS", false), TxnEnd::Rollback);
    }

    #[test]
    fn api03_api_errors_are_json_and_hide_the_traceback() {
        assert!(respond_as_json(Some("application/json"), false, "/app"));
        assert!(respond_as_json(None, false, "/api/resource/x"));
        assert!(!respond_as_json(
            Some("text/html"),
            false,
            "/api/resource/x"
        ));
        assert!(!traceback_allowed(false, false, false, true, 417, false));
        assert!(traceback_allowed(false, true, false, true, 417, false));
        assert!(!traceback_allowed(true, true, false, true, 404, false));
    }

    #[test]
    fn api02_authorization_header_is_split_as_stock_splits_it() {
        assert_eq!(authorization_parts("token a:b"), vec!["token", "a:b"]);
        assert_eq!(authorization_parts("token  a:b").len(), 3);
        let b64 = |_: &str| Some("k:s".to_string());
        assert_eq!(
            api_key_auth("Token", "a:b", b64),
            ApiKeyAuth::Pair("a".into(), "b".into())
        );
        assert_eq!(
            api_key_auth("Basic", "xx", b64),
            ApiKeyAuth::Pair("k".into(), "s".into())
        );
        assert_eq!(api_key_auth("basic", "xx", |_| None), ApiKeyAuth::BadBase64);
        assert_eq!(api_key_auth("token", "a:b:c", b64), ApiKeyAuth::Skip);
        assert_eq!(api_key_auth("bearer", "a:b", b64), ApiKeyAuth::Skip);
    }

    #[test]
    fn arc03_session_ids_and_update_threshold() {
        assert_eq!(hash_sid("Guest"), "Guest");
        assert_eq!(
            hash_sid("abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert!(session_update_due(
            "Administrator",
            false,
            None,
            3600 * 240,
            false,
            false
        ));
        assert!(!session_update_due("Guest", true, None, 100, false, false));
        assert!(!session_update_due(
            "a",
            false,
            Some(10.0),
            3600,
            false,
            false
        ));
        assert!(session_update_due(
            "a",
            false,
            Some(601.0),
            3600 * 240,
            false,
            false
        ));
        assert!(!session_update_due("a", true, None, 3600, false, true));
        assert_eq!(expiry_in_seconds("240:00:00"), 864000);
    }

    #[test]
    fn job01_job_ids_queue_names_and_timeouts() {
        assert_eq!(job_id("s.localhost", None, "u-1"), "s.localhost||u-1");
        assert_eq!(job_id("s.localhost", Some("a:b"), "u"), "s.localhost||a|b");
        assert_eq!(bench_id(None, "/benches/upd/b"), "benches-upd-b");
        assert_eq!(bench_id(Some("x"), "/b"), "x");
        assert_eq!(queue_name("benches-upd-b", "short"), "benches-upd-b:short");
        let q = queues_timeout(&[("long".into(), Some(10)), ("extra".into(), None)]);
        assert_eq!(
            q,
            vec![
                ("short".into(), 300),
                ("default".into(), 300),
                ("long".into(), 10),
                ("extra".into(), 300)
            ]
        );
        assert!(validate_queue("short", &q).is_ok());
        assert_eq!(
            validate_queue("x", &q).unwrap_err(),
            "Queue should be one of short, default, long, extra"
        );
    }

    #[test]
    fn job02_deadlocks_retry_five_times() {
        assert_eq!(retry_job(0, true), Some(1));
        assert_eq!(retry_job(4, true), Some(5));
        assert_eq!(retry_job(5, true), None);
        assert_eq!(retry_job(0, false), None);
    }
}
