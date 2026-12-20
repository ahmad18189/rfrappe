//! Site context (BOT-05, decision 0004): which site, whether it exists, its effective config and
//! its module map. Each function names the stock code it follows (Frappe 16.66.0).
//!
//! Python fills `frappe.local` from these answers; nothing here holds Python objects, so the
//! rules can be tested without an interpreter. Process environment variables are passed in as a
//! function, so tests do not touch the real environment.

use serde_json::{Map, Number, Value};
use std::collections::VecDeque;
use std::fmt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// `SITE_NAME_PATTERN` (frappe:frappe/__init__.py:80): `^[a-zA-Z0-9._-]+$`.
pub fn is_valid_site_name(site: &str) -> bool {
    !site.is_empty()
        && site
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

/// `frappe.utils.get_sites` (frappe:frappe/utils/__init__.py:815-831): every entry of the sites
/// folder that is a directory, not a symlink, and holds `site_config.json`, sorted.
pub fn get_sites(sites_path: &Path) -> std::io::Result<Vec<String>> {
    let mut sites = Vec::new();
    for entry in std::fs::read_dir(sites_path)? {
        let entry = entry?;
        let path = entry.path();
        let is_link = std::fs::symlink_metadata(&path)
            .map(|m| m.file_type().is_symlink())
            .unwrap_or(false);
        if path.is_dir() && !is_link && path.join("site_config.json").exists() {
            match entry.file_name().into_string() {
                Ok(name) => sites.push(name),
                Err(name) => {
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::InvalidData,
                        format!("site folder name is not UTF-8: {name:?}"),
                    ))
                }
            }
        }
    }
    sites.sort();
    Ok(sites)
}

/// The site of a web request (frappe:frappe/app.py:191, frappe:frappe/utils/__init__.py:700-702,
/// frappe:frappe/utils/data.py:2030-2031): the server's fixed site, else `X-Frappe-Site-Name`,
/// else the request host up to its first colon. Empty values count as absent, as Python's `or`
/// treats them.
pub fn request_site(fixed: Option<&str>, header: Option<&str>, host: Option<&str>) -> String {
    fn present(v: Option<&str>) -> Option<&str> {
        v.filter(|s| !s.is_empty())
    }
    if let Some(site) = present(fixed).or(present(header)) {
        return site.to_string();
    }
    let host = host.unwrap_or("");
    host.split_once(':')
        .map_or(host, |(name, _)| name)
        .to_string()
}

/// What `bench_helper.get_sites` decides (frappe:frappe/utils/bench_helper.py:112-132).
#[derive(Debug, PartialEq, Eq)]
pub enum CommandSites {
    /// `--site all`: every site of the bench.
    All,
    /// One site, from `--site`, `$FRAPPE_SITE` or `default_site`.
    One(String),
    /// None given. `warn_currentsite` is set when `currentsite.txt` names one, which stock
    /// only warns about.
    None { warn_currentsite: Option<String> },
}

/// `--site`, then `$FRAPPE_SITE`, then the common config's `default_site`. `currentsite` is the
/// content of `currentsite.txt`, if the file exists.
pub fn command_sites(
    arg: Option<&str>,
    env_site: Option<&str>,
    default_site: Option<&str>,
    currentsite: Option<&str>,
) -> CommandSites {
    let present = |v: Option<&str>| v.filter(|s| !s.is_empty()).map(str::to_string);
    if arg == Some("all") {
        return CommandSites::All;
    }
    if let Some(site) = present(arg)
        .or_else(|| present(env_site))
        .or_else(|| present(default_site))
    {
        return CommandSites::One(site);
    }
    let warn_currentsite = currentsite
        .filter(|s| !py_strip(s).is_empty())
        .map(str::to_string);
    CommandSites::None { warn_currentsite }
}

/// Python's `str.isspace` for one character: Rust's whitespace plus the four separators
/// U+001C to U+001F, which Python also counts.
fn py_space(c: char) -> bool {
    c.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&c)
}

fn py_strip(s: &str) -> &str {
    s.trim_matches(py_space)
}

/// Python's `str.splitlines()`.
fn py_splitlines(s: &str) -> Vec<&str> {
    let mut lines = Vec::new();
    let mut start = 0;
    let mut chars = s.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        let breaks = matches!(
            c,
            '\n' | '\r'
                | '\u{0b}'
                | '\u{0c}'
                | '\u{1c}'
                | '\u{1d}'
                | '\u{1e}'
                | '\u{85}'
                | '\u{2028}'
                | '\u{2029}'
        );
        if breaks {
            lines.push(&s[start..i]);
            let mut end = i + c.len_utf8();
            if c == '\r' {
                if let Some(&(j, '\n')) = chars.peek() {
                    chars.next();
                    end = j + 1;
                }
            }
            start = end;
        }
    }
    if start < s.len() {
        lines.push(&s[start..]);
    }
    lines
}

/// Errors reading a text or JSON file, kept apart so Python can raise stock's exception.
#[derive(Debug)]
pub enum FileError {
    /// The file could not be read or decoded: Python reopens it to raise stock's own error.
    Unreadable(PathBuf),
    /// The file parsed in Python's `json` but not here (NaN, a lone surrogate, an integer past
    /// 64 bits, a top-level value that is not an object). Never guessed at.
    Unsupported(PathBuf, String),
}

/// `frappe.get_file_items` (frappe:frappe/__init__.py:1106-1148) without `raise_not_found`: a
/// missing file is `None`. Text mode's newline translation is applied first, then stock's
/// strip of U+FEFF and U+200B and of surrounding whitespace, then every non-empty line that does
/// not start with `#`, stripped.
pub fn file_items(path: &Path) -> Result<Option<Vec<String>>, FileError> {
    if !path.exists() {
        return Ok(None);
    }
    let bytes = std::fs::read(path).map_err(|_| FileError::Unreadable(path.into()))?;
    let text = String::from_utf8(bytes).map_err(|_| FileError::Unreadable(path.into()))?;
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let text = text.replace(['\u{feff}', '\u{200b}'], "");
    let content = py_strip(&text);
    if content.is_empty() {
        return Ok(Some(Vec::new()));
    }
    Ok(Some(
        py_splitlines(content)
            .into_iter()
            .filter(|line| !py_strip(line).is_empty() && !line.starts_with('#'))
            .map(|line| py_strip(line).to_string())
            .collect(),
    ))
}

/// An integer literal in JSON text that a 64-bit value cannot hold. serde_json would read it as
/// a float, where Python keeps it exact.
fn has_wide_integer(text: &str) -> bool {
    let bytes = text.as_bytes();
    let mut i = 0;
    let mut in_string = false;
    while i < bytes.len() {
        let b = bytes[i];
        if in_string {
            match b {
                b'\\' => i += 1,
                b'"' => in_string = false,
                _ => {}
            }
            i += 1;
            continue;
        }
        if b == b'"' {
            in_string = true;
            i += 1;
            continue;
        }
        if b == b'-' || b.is_ascii_digit() {
            let start = i;
            i += 1;
            while i < bytes.len()
                && (bytes[i].is_ascii_digit()
                    || matches!(bytes[i], b'.' | b'e' | b'E' | b'+' | b'-'))
            {
                i += 1;
            }
            let token = &text[start..i];
            if !token.contains(['.', 'e', 'E'])
                && token.parse::<i64>().is_err()
                && token.parse::<u64>().is_err()
            {
                return true;
            }
            continue;
        }
        i += 1;
    }
    false
}

/// `frappe.get_file_json` (frappe:frappe/__init__.py:1123-1126) for a config file: the object at
/// its top level, keys in file order, a repeated key keeping its first position and last value
/// as Python's `json` does.
pub fn read_config_file(path: &Path) -> Result<Map<String, Value>, FileError> {
    let bytes = std::fs::read(path).map_err(|_| FileError::Unreadable(path.into()))?;
    let text = String::from_utf8(bytes).map_err(|_| FileError::Unreadable(path.into()))?;
    if has_wide_integer(&text) {
        return Err(FileError::Unsupported(
            path.into(),
            "an integer wider than 64 bits".into(),
        ));
    }
    match serde_json::from_str::<Value>(&text) {
        Ok(Value::Object(map)) => Ok(map),
        Ok(other) => Err(FileError::Unsupported(
            path.into(),
            format!("a top-level {} instead of an object", kind(&other)),
        )),
        Err(_) => Err(FileError::Unreadable(path.into())),
    }
}

fn kind(value: &Value) -> &'static str {
    match value {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}

/// Python truthiness of a JSON value.
pub fn truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|f| f != 0.0),
        Value::String(s) => !s.is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(o) => !o.is_empty(),
    }
}

/// `os.environ.get(var) or config.get(key) or default`, the shape of every override in
/// `frappe/config.py`.
fn first_truthy(env: Option<String>, config: &Map<String, Value>, key: &str) -> Option<Value> {
    if let Some(v) = env.filter(|v| !v.is_empty()) {
        return Some(Value::String(v));
    }
    config.get(key).filter(|v| truthy(v)).cloned()
}

/// `os.environ.get(var) or config.get(key)`: the config's value, falsy or missing (`None`),
/// when the variable is unset or empty.
fn or_last(env: Option<String>, config: &Map<String, Value>, key: &str) -> Value {
    match env.filter(|v| !v.is_empty()) {
        Some(v) => Value::String(v),
        None => config.get(key).cloned().unwrap_or(Value::Null),
    }
}

/// A process environment, injected.
pub type Env<'a> = &'a dyn Fn(&str) -> Option<String>;

/// `_apply_common_env_overrides` (frappe:frappe/config.py:123-129).
pub fn apply_common_env_overrides(config: &mut Map<String, Value>, env: Env) {
    for (key, var, default) in [
        (
            "redis_queue",
            "FRAPPE_REDIS_QUEUE",
            "redis://127.0.0.1:11311",
        ),
        (
            "redis_cache",
            "FRAPPE_REDIS_CACHE",
            "redis://127.0.0.1:13311",
        ),
    ] {
        let value = first_truthy(env(var), config, key).unwrap_or_else(|| default.into());
        config.insert(key.into(), value);
    }
}

/// Why the effective config could not be built.
#[derive(Debug)]
pub enum ConfigError {
    /// `common_site_config.json` could not be read; stock prints a notice and re-raises.
    Common(FileError),
    /// `<site>/site_config.json` could not be read; likewise.
    Site(FileError),
    /// The site has no `site_config.json`: `IncorrectSitePath` with this message.
    NotFound(String),
    /// `frappe.local.<name>` was read but is not set; stock raises `AttributeError`.
    Unbound(&'static str),
    /// `config["db_user"]` was read and is not there; stock raises `KeyError`.
    MissingKey(&'static str),
    /// `int()` of this port value does not give an integer Rust can hold; Python calls `int()`
    /// on it to raise stock's own error.
    Port(Value),
    /// Listing the sites for the not-found message failed.
    Io(std::io::Error),
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ConfigError::Common(e) | ConfigError::Site(e) => write!(f, "{e:?}"),
            ConfigError::NotFound(m) => f.write_str(m),
            ConfigError::Unbound(n) => write!(f, "frappe.local.{n} is not set"),
            ConfigError::MissingKey(k) => write!(f, "{k:?}"),
            ConfigError::Port(v) => write!(f, "db_port {v}"),
            ConfigError::Io(e) => write!(f, "{e}"),
        }
    }
}

/// `_get_common_site_config` (frappe:frappe/config.py:132-144).
pub fn common_site_config(sites_path: &Path, env: Env) -> Result<Map<String, Value>, ConfigError> {
    let file = sites_path.join("common_site_config.json");
    let mut config = if file.exists() {
        read_config_file(&file).map_err(ConfigError::Common)?
    } else {
        Map::new()
    };
    apply_common_env_overrides(&mut config, env);
    Ok(config)
}

/// Python's `int()` of a config value, where it gives a 64-bit integer.
fn py_int(value: &Value) -> Option<i64> {
    match value {
        Value::Bool(b) => Some(i64::from(*b)),
        Value::Number(n) => n.as_i64().or_else(|| {
            n.as_f64()
                .filter(|f| f.is_finite())
                .map(|f| f.trunc() as i64)
        }),
        Value::String(s) => {
            let s = py_strip(s);
            let (sign, digits) = match s.as_bytes().first() {
                Some(b'-') => (-1, &s[1..]),
                Some(b'+') => (1, &s[1..]),
                _ => (1, s),
            };
            let valid = !digits.is_empty()
                && !digits.starts_with('_')
                && !digits.ends_with('_')
                && !digits.contains("__")
                && digits.chars().all(|c| c.is_ascii_digit() || c == '_');
            if !valid {
                return None;
            }
            digits
                .replace('_', "")
                .parse::<i64>()
                .ok()
                .map(|v| v * sign)
        }
        _ => None,
    }
}

/// Default port of a database type (frappe:frappe/config.py:62-72).
fn default_port(db_type: &str) -> i64 {
    if db_type == "postgres" {
        5432
    } else {
        3306
    }
}

/// What `_get_site_config` reads from `frappe.local` when the site has no config file.
pub struct SiteBinding<'a> {
    /// `frappe.local.site`; `None` when it is not set.
    pub site: Option<&'a str>,
    /// `frappe.local.flags.new_site`; `None` when `flags` is not set.
    pub new_site: Option<bool>,
    /// Where `frappe.utils.get_sites()` would look: `frappe.local.sites_path` or `.`.
    pub listing_path: &'a Path,
}

/// `_get_site_config(sites_path, site_path)` up to its `extra_config` hooks
/// (frappe:frappe/config.py:33-92). `common_dir` is where `get_common_site_config` reads, which
/// stock resolves separately from `sites_path`. The hooks are app code and run in Python
/// afterwards (decision 0004).
pub fn site_config(
    sites_path: &str,
    common_dir: &Path,
    site_path: &str,
    binding: &SiteBinding,
    env: Env,
) -> Result<Map<String, Value>, ConfigError> {
    let mut config = Map::new();
    let common = common_site_config(common_dir, env)?;
    if !sites_path.is_empty() {
        config.extend(common.clone());
    }
    if !site_path.is_empty() {
        let file = Path::new(site_path).join("site_config.json");
        if file.exists() {
            config.extend(read_config_file(&file).map_err(ConfigError::Site)?);
        } else {
            let site = binding.site.ok_or(ConfigError::Unbound("site"))?;
            if !site.is_empty() {
                let new_site = binding.new_site.ok_or(ConfigError::Unbound("flags"))?;
                if !new_site {
                    let mut message = format!("{site} does not exist.");
                    if common.get("developer_mode").is_some_and(truthy) {
                        let sites = get_sites(binding.listing_path).map_err(ConfigError::Io)?;
                        message.push_str("\n\nSites on this bench:\n");
                        let listed: Vec<String> = sites.iter().map(|s| format!("* {s}")).collect();
                        message.push_str(&listed.join("\n"));
                    }
                    return Err(ConfigError::NotFound(message));
                }
            }
        }
    }

    apply_common_env_overrides(&mut config, env);

    let db_type =
        first_truthy(env("FRAPPE_DB_TYPE"), &config, "db_type").unwrap_or_else(|| "mariadb".into());
    config.insert("db_type".into(), db_type.clone());

    if let Some(kind @ ("mariadb" | "postgres")) = db_type.as_str() {
        let socket = or_last(env("FRAPPE_DB_SOCKET"), &config, "db_socket");
        config.insert("db_socket".into(), socket);
        let host =
            first_truthy(env("FRAPPE_DB_HOST"), &config, "db_host").unwrap_or("127.0.0.1".into());
        config.insert("db_host".into(), host);
        let port = first_truthy(env("FRAPPE_DB_PORT"), &config, "db_port")
            .unwrap_or_else(|| Value::Number(default_port(kind).into()));
        let port = py_int(&port).ok_or(ConfigError::Port(port))?;
        config.insert("db_port".into(), Value::Number(Number::from(port)));
        let user = first_truthy(env("FRAPPE_DB_USER"), &config, "db_user")
            .or_else(|| config.get("db_name").filter(|v| truthy(v)).cloned());
        // `or config.get("db_name")` keeps the last value even when it is falsy.
        let user = user.unwrap_or_else(|| config.get("db_name").cloned().unwrap_or(Value::Null));
        config.insert("db_user".into(), user);
        let password = or_last(env("FRAPPE_DB_PASSWORD"), &config, "db_password");
        config.insert("db_password".into(), password);
    }

    let db_name = match first_truthy(env("FRAPPE_DB_NAME"), &config, "db_name") {
        Some(name) => name,
        None => config
            .get("db_user")
            .cloned()
            .ok_or(ConfigError::MissingKey("db_user"))?,
    };
    config.insert("db_name".into(), db_name);
    Ok(config)
}

/// The module map (frappe:frappe/__init__.py:1060-1103) for apps in order, each with the path of
/// its `modules.txt`: each app's modules, scrubbed, and the reverse map. A module listed by two
/// apps belongs to the later one; each such case is returned so Python can warn as stock does.
pub struct ModuleMap {
    pub app_modules: Vec<(String, Vec<String>)>,
    pub module_app: Vec<(String, String)>,
    /// (module, earlier app, later app)
    pub clashes: Vec<(String, String, String)>,
}

/// `frappe.scrub` (frappe:frappe/__init__.py:861-863).
pub fn scrub(text: &str) -> String {
    text.replace([' ', '-'], "_").to_lowercase()
}

pub fn module_map(apps: &[(String, PathBuf)]) -> Result<ModuleMap, FileError> {
    let mut app_modules: Vec<(String, Vec<String>)> = Vec::new();
    for (app, modules_txt) in apps {
        let modules: Vec<String> = file_items(modules_txt)?
            .unwrap_or_default()
            .iter()
            .map(|m| scrub(m))
            .collect();
        match app_modules.iter_mut().find(|(a, _)| a == app) {
            Some((_, list)) => list.extend(modules),
            None => app_modules.push((app.clone(), modules)),
        }
    }
    Ok(index_modules(app_modules))
}

/// The reverse map and clashes of an app -> modules map, as `setup_module_map` builds them on a
/// cache hit and a miss alike (frappe:frappe/__init__.py:1091-1103).
pub fn index_modules(app_modules: Vec<(String, Vec<String>)>) -> ModuleMap {
    let mut module_app: Vec<(String, String)> = Vec::new();
    let mut clashes = Vec::new();
    for (app, modules) in &app_modules {
        for module in modules {
            match module_app.iter_mut().find(|(m, _)| m == module) {
                Some((_, owner)) => {
                    clashes.push((module.clone(), owner.clone(), app.clone()));
                    *owner = app.clone();
                }
                None => module_app.push((module.clone(), app.clone())),
            }
        }
    }
    ModuleMap {
        app_modules,
        module_app,
        clashes,
    }
}

/// `get_all_apps` (frappe:frappe/__init__.py:925-941): `sites/apps.txt`, then the site's own
/// `apps.txt` if asked, with `frappe` moved to the front. `Ok(None)` when `sites/apps.txt` is
/// missing, which stock reports as `OSError`.
pub fn all_apps(
    sites_path: &Path,
    site_path: &Path,
    with_internal_apps: bool,
) -> Result<Option<Vec<String>>, FileError> {
    let Some(mut apps) = file_items(&sites_path.join("apps.txt"))? else {
        return Ok(None);
    };
    if with_internal_apps {
        for app in file_items(&site_path.join("apps.txt"))?.unwrap_or_default() {
            if !apps.contains(&app) {
                apps.push(app);
            }
        }
    }
    apps.retain(|a| a != "frappe");
    apps.insert(0, "frappe".into());
    Ok(Some(apps))
}

/// Stock's `site_cache(ttl=60, maxsize=16)` (frappe:frappe/utils/caching.py:111-160), the cache
/// in front of the site config for requests (frappe:frappe/config.py:149-150).
///
/// - No site, no caching: the caller computes every time.
/// - Once the deadline has passed, the whole cache is dropped and a new deadline set.
/// - At `maxsize` entries, the oldest goes first (FIFO).
/// - Errors are never stored.
///
/// The value type is left open so the Python layer can keep its own objects here.
pub struct SiteCache<K, V> {
    ttl: Duration,
    maxsize: usize,
    deadline: Instant,
    entries: VecDeque<(K, V)>,
}

impl<K: PartialEq, V: Clone> SiteCache<K, V> {
    /// The deadline starts when the cache is made, as stock's starts at decoration (import) time.
    pub fn new(ttl: Duration, maxsize: usize, now: Instant) -> Self {
        Self {
            ttl,
            maxsize,
            deadline: now + ttl,
            entries: VecDeque::new(),
        }
    }

    /// Drop everything once the deadline has passed, and set the next one. Stock does this at
    /// the start of every call that has a site. The dropped entries are returned, so a caller
    /// holding a lock can release it before they are dropped.
    pub fn expire(&mut self, now: Instant) -> Vec<(K, V)> {
        if now >= self.deadline {
            self.deadline = now + self.ttl;
            return self.entries.drain(..).collect();
        }
        Vec::new()
    }

    pub fn get(&self, key: &K) -> Option<V> {
        self.entries
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.clone())
    }

    /// At `maxsize`, evict the oldest entry and return it. Stock does this before computing the
    /// missing value, so an entry is evicted even when the computation then fails.
    pub fn make_room(&mut self) -> Option<(K, V)> {
        if self.entries.len() >= self.maxsize {
            self.entries.pop_front()
        } else {
            None
        }
    }

    pub fn insert(&mut self, key: K, value: V) {
        self.entries.retain(|(k, _)| k != &key);
        self.entries.push_back((key, value));
    }

    /// `make_room` then `insert`.
    pub fn put(&mut self, key: K, value: V) -> Option<(K, V)> {
        let evicted = self.make_room();
        self.insert(key, value);
        evicted
    }

    pub fn clear(&mut self) -> Vec<(K, V)> {
        self.entries.drain(..).collect()
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

/// Every importable `frappe` package and every `frappe` distribution on `sys.path` (ARC-02,
/// decision 0004). `cwd` stands in for the empty entry, as Python reads it.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Providers {
    pub packages: Vec<PathBuf>,
    pub distributions: Vec<PathBuf>,
}

/// The normalised project name of a `.dist-info` or `.egg-info` folder, or of a `.egg-link`
/// file (PEP 503: case folded, runs of `-`, `_` and `.` made one `-`).
fn distribution_name(file_name: &str) -> Option<String> {
    let stem = file_name
        .strip_suffix(".dist-info")
        .or_else(|| file_name.strip_suffix(".egg-info"))
        .or_else(|| file_name.strip_suffix(".egg-link"))?;
    let name = stem.split_once('-').map_or(stem, |(name, _)| name);
    let mut out = String::new();
    let mut last_sep = false;
    for c in name.chars() {
        if matches!(c, '-' | '_' | '.') {
            if !last_sep {
                out.push('-');
            }
            last_sep = true;
        } else {
            out.extend(c.to_lowercase());
            last_sep = false;
        }
    }
    Some(out)
}

pub fn find_providers(sys_path: &[String], cwd: &Path) -> Providers {
    let mut found = Providers::default();
    let add = |list: &mut Vec<PathBuf>, path: PathBuf| {
        let real = std::fs::canonicalize(&path).unwrap_or(path);
        if !list.contains(&real) {
            list.push(real);
        }
    };
    for entry in sys_path {
        let dir = if entry.is_empty() {
            cwd.to_path_buf()
        } else {
            PathBuf::from(entry)
        };
        let package = dir.join("frappe");
        if package.join("__init__.py").is_file() {
            add(&mut found.packages, package);
        }
        let Ok(listing) = std::fs::read_dir(&dir) else {
            continue;
        };
        for item in listing.flatten() {
            let name = item.file_name();
            let Some(name) = name.to_str() else { continue };
            if distribution_name(name).as_deref() == Some("frappe") {
                add(&mut found.distributions, item.path());
            }
        }
    }
    found
}

/// Refuse an environment with more than one provider: another importable `frappe` package, or a
/// second `frappe` distribution. `own` is the folder of the package being imported.
pub fn check_single_provider(providers: &Providers, own: &Path) -> Result<(), String> {
    let own = std::fs::canonicalize(own).unwrap_or_else(|_| own.to_path_buf());
    let others: Vec<&PathBuf> = providers.packages.iter().filter(|p| **p != own).collect();
    let mut problems = Vec::new();
    if !others.is_empty() {
        let list: Vec<String> = others.iter().map(|p| p.display().to_string()).collect();
        problems.push(format!(
            "another frappe package is importable at {}",
            list.join(", ")
        ));
    }
    if providers.distributions.len() > 1 {
        let list: Vec<String> = providers
            .distributions
            .iter()
            .map(|p| p.display().to_string())
            .collect();
        problems.push(format!(
            "{} frappe distributions are installed: {}",
            providers.distributions.len(),
            list.join(", ")
        ));
    }
    if problems.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "this environment has more than one provider of the frappe package ({}); \
             RFrappe at {} must be the only one",
            problems.join("; "),
            own.display()
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::collections::HashMap;
    use std::fs;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "frappe-context-{name}-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn env_of(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
        let map: HashMap<String, String> = pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        move |k| map.get(k).cloned()
    }

    fn bind(site: &str, listing: &Path) -> SiteBinding<'static> {
        SiteBinding {
            site: Some(Box::leak(site.to_string().into_boxed_str())),
            new_site: Some(false),
            listing_path: Box::leak(listing.to_path_buf().into_boxed_path()),
        }
    }

    #[test]
    fn bot05_site_names_follow_the_pattern() {
        for ok in ["a", "site1.localhost", "my_site-2.example.com"] {
            assert!(is_valid_site_name(ok), "{ok}");
        }
        for bad in ["", "a/b", "../x", "a b", "ä.localhost", "a\n"] {
            assert!(!is_valid_site_name(bad), "{bad:?}");
        }
    }

    #[test]
    fn bot05_sites_are_config_folders_without_symlinks_sorted() {
        let dir = temp_dir("sites");
        for site in ["b.localhost", "a.localhost"] {
            fs::create_dir(dir.join(site)).unwrap();
            fs::write(dir.join(site).join("site_config.json"), "{}").unwrap();
        }
        fs::create_dir(dir.join("assets")).unwrap();
        fs::write(dir.join("apps.txt"), "frappe\n").unwrap();
        std::os::unix::fs::symlink(dir.join("a.localhost"), dir.join("link.localhost")).unwrap();
        assert_eq!(get_sites(&dir).unwrap(), ["a.localhost", "b.localhost"]);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn bot05_request_site_precedence() {
        assert_eq!(
            request_site(Some("fixed"), Some("hdr"), Some("h:80")),
            "fixed"
        );
        assert_eq!(request_site(None, Some("hdr"), Some("h:80")), "hdr");
        assert_eq!(
            request_site(Some(""), Some(""), Some("h.localhost:8000")),
            "h.localhost"
        );
        assert_eq!(request_site(None, None, Some("[::1]:8000")), "[");
        assert_eq!(request_site(None, None, None), "");
    }

    #[test]
    fn bot05_command_site_precedence() {
        assert_eq!(
            command_sites(Some("all"), Some("e"), None, None),
            CommandSites::All
        );
        assert_eq!(
            command_sites(Some("x"), Some("e"), Some("d"), None),
            CommandSites::One("x".into())
        );
        assert_eq!(
            command_sites(Some(""), Some("e"), Some("d"), None),
            CommandSites::One("e".into())
        );
        assert_eq!(
            command_sites(None, None, Some("d"), None),
            CommandSites::One("d".into())
        );
        assert_eq!(
            command_sites(None, None, None, Some(" \n")),
            CommandSites::None {
                warn_currentsite: None
            }
        );
        assert_eq!(
            command_sites(None, None, None, Some("old\n")),
            CommandSites::None {
                warn_currentsite: Some("old\n".into())
            }
        );
    }

    #[test]
    fn bot05_site_settings_override_common_and_env_overrides_both() {
        let dir = temp_dir("precedence");
        fs::write(
            dir.join("common_site_config.json"),
            r#"{"db_host": "common-host", "lang": "fr", "only_common": 1, "redis_cache": "redis://c:1"}"#,
        )
        .unwrap();
        let site = dir.join("a.localhost");
        fs::create_dir(&site).unwrap();
        fs::write(
            site.join("site_config.json"),
            r#"{"db_name": "a_db", "db_password": "p", "db_host": "site-host", "lang": "de"}"#,
        )
        .unwrap();
        let sp = dir.to_str().unwrap();
        let config = site_config(
            sp,
            &dir,
            site.to_str().unwrap(),
            &bind("a.localhost", &dir),
            &env_of(&[]),
        )
        .unwrap();
        assert_eq!(config["db_host"], "site-host");
        assert_eq!(config["lang"], "de");
        assert_eq!(config["only_common"], 1);
        assert_eq!(config["db_port"], 3306);
        assert_eq!(config["db_user"], "a_db");
        assert_eq!(config["db_type"], "mariadb");
        assert_eq!(config["db_socket"], Value::Null);
        assert_eq!(config["redis_cache"], "redis://c:1");
        assert_eq!(config["redis_queue"], "redis://127.0.0.1:11311");
        let keys: Vec<&str> = config.keys().map(String::as_str).collect();
        assert_eq!(
            keys,
            [
                "db_host",
                "lang",
                "only_common",
                "redis_cache",
                "redis_queue",
                "db_name",
                "db_password",
                "db_type",
                "db_socket",
                "db_port",
                "db_user"
            ]
        );

        let env = env_of(&[
            ("FRAPPE_DB_HOST", "env-host"),
            ("FRAPPE_DB_PORT", " 3307 "),
            ("FRAPPE_REDIS_CACHE", "redis://e:2"),
            ("FRAPPE_DB_NAME", "env_db"),
        ]);
        let config = site_config(
            sp,
            &dir,
            site.to_str().unwrap(),
            &bind("a.localhost", &dir),
            &env,
        )
        .unwrap();
        assert_eq!(config["db_host"], "env-host");
        assert_eq!(config["db_port"], 3307);
        assert_eq!(config["redis_cache"], "redis://e:2");
        assert_eq!(config["db_name"], "env_db");
        assert_eq!(config["db_user"], "a_db");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn bot05_missing_site_is_not_found_and_lists_sites_in_developer_mode() {
        let dir = temp_dir("missing");
        fs::write(
            dir.join("common_site_config.json"),
            r#"{"developer_mode": 1}"#,
        )
        .unwrap();
        fs::create_dir(dir.join("b.localhost")).unwrap();
        fs::write(dir.join("b.localhost/site_config.json"), "{}").unwrap();
        let missing = dir.join("nosuch.localhost");
        let err = site_config(
            dir.to_str().unwrap(),
            &dir,
            missing.to_str().unwrap(),
            &bind("nosuch.localhost", &dir),
            &env_of(&[]),
        )
        .unwrap_err();
        match err {
            ConfigError::NotFound(m) => assert_eq!(
                m,
                "nosuch.localhost does not exist.\n\nSites on this bench:\n* b.localhost"
            ),
            other => panic!("{other:?}"),
        }
        let mut new = bind("nosuch.localhost", &dir);
        new.new_site = Some(true);
        assert!(site_config(
            dir.to_str().unwrap(),
            &dir,
            missing.to_str().unwrap(),
            &new,
            &env_of(&[])
        )
        .is_ok());
        let unbound = SiteBinding {
            site: None,
            new_site: None,
            listing_path: &dir,
        };
        assert!(matches!(
            site_config(
                dir.to_str().unwrap(),
                &dir,
                missing.to_str().unwrap(),
                &unbound,
                &env_of(&[])
            ),
            Err(ConfigError::Unbound("site"))
        ));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn bot05_odd_values_follow_python() {
        let dir = temp_dir("odd");
        fs::write(
            dir.join("common_site_config.json"),
            r#"{"db_port": "3_306", "db_type": "", "db_name": "", "db_user": ""}"#,
        )
        .unwrap();
        let config = site_config(
            dir.to_str().unwrap(),
            &dir,
            "",
            &bind("", &dir),
            &env_of(&[]),
        )
        .unwrap();
        assert_eq!(config["db_port"], 3306);
        assert_eq!(config["db_type"], "mariadb");
        assert_eq!(config["db_user"], "");
        assert_eq!(config["db_name"], "");

        fs::write(dir.join("common_site_config.json"), r#"{"db_port": "x"}"#).unwrap();
        assert!(matches!(
            site_config(
                dir.to_str().unwrap(),
                &dir,
                "",
                &bind("", &dir),
                &env_of(&[])
            ),
            Err(ConfigError::Port(_))
        ));
        fs::write(
            dir.join("common_site_config.json"),
            r#"{"db_type": "sqlite"}"#,
        )
        .unwrap();
        assert!(matches!(
            site_config(
                dir.to_str().unwrap(),
                &dir,
                "",
                &bind("", &dir),
                &env_of(&[])
            ),
            Err(ConfigError::MissingKey("db_user"))
        ));
        fs::write(
            dir.join("common_site_config.json"),
            r#"{"n": 123456789012345678901}"#,
        )
        .unwrap();
        assert!(matches!(
            site_config(
                dir.to_str().unwrap(),
                &dir,
                "",
                &bind("", &dir),
                &env_of(&[])
            ),
            Err(ConfigError::Common(FileError::Unsupported(..)))
        ));
        fs::write(
            dir.join("common_site_config.json"),
            r#"{"a": 1, "b": 2, "a": 3}"#,
        )
        .unwrap();
        let common = common_site_config(&dir, &env_of(&[])).unwrap();
        assert_eq!(
            Value::Object(common),
            json!({"a": 3, "b": 2, "redis_queue": "redis://127.0.0.1:11311", "redis_cache": "redis://127.0.0.1:13311"})
        );
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn bot05_file_items_and_module_map_follow_stock() {
        let dir = temp_dir("modules");
        fs::write(
            dir.join("one.txt"),
            "\u{feff}Core\r\n\n# hidden\n  Website Theme \n  #kept\nCustom-Thing",
        )
        .unwrap();
        fs::write(dir.join("two.txt"), "core\nExtra\n").unwrap();
        assert_eq!(
            file_items(&dir.join("one.txt")).unwrap().unwrap(),
            ["Core", "Website Theme", "#kept", "Custom-Thing"]
        );
        assert_eq!(file_items(&dir.join("none.txt")).unwrap(), None);
        let map = module_map(&[
            ("frappe".into(), dir.join("one.txt")),
            ("other".into(), dir.join("two.txt")),
            ("empty".into(), dir.join("none.txt")),
        ])
        .unwrap();
        assert_eq!(
            map.app_modules[0].1,
            ["core", "website_theme", "#kept", "custom_thing"]
        );
        assert_eq!(map.app_modules[2], ("empty".into(), vec![]));
        assert_eq!(
            map.clashes,
            [("core".into(), "frappe".into(), "other".into())]
        );
        assert!(map.module_app.contains(&("core".into(), "other".into())));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn bot05_all_apps_puts_frappe_first() {
        let dir = temp_dir("apps");
        fs::write(dir.join("apps.txt"), "erpnext\nfrappe\nhrms\n").unwrap();
        fs::create_dir(dir.join("s")).unwrap();
        fs::write(dir.join("s/apps.txt"), "local_app\nhrms\n").unwrap();
        assert_eq!(
            all_apps(&dir, &dir.join("s"), true).unwrap().unwrap(),
            ["frappe", "erpnext", "hrms", "local_app"]
        );
        assert_eq!(
            all_apps(&dir.join("s"), &dir, false).unwrap().unwrap(),
            ["frappe", "local_app", "hrms"]
        );
        assert_eq!(all_apps(&dir.join("nope"), &dir, false).unwrap(), None);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn bot05_site_cache_expires_whole_and_evicts_oldest() {
        let start = Instant::now();
        let mut cache = SiteCache::new(Duration::from_secs(60), 2, start);
        assert!(cache.expire(start).is_empty());
        assert_eq!(cache.get(&"a"), None);
        assert_eq!(cache.put("a", 1), None);
        assert_eq!(cache.put("b", 2), None);
        assert!(cache.expire(start + Duration::from_secs(59)).is_empty());
        assert_eq!(cache.get(&"a"), Some(1));
        assert_eq!(cache.put("c", 3), Some(("a", 1)));
        assert_eq!(cache.get(&"a"), None);
        assert_eq!(cache.get(&"c"), Some(3));
        assert_eq!(cache.expire(start + Duration::from_secs(60)).len(), 2);
        assert!(cache.is_empty());
        assert!(cache.expire(start + Duration::from_secs(61)).is_empty());
    }

    #[test]
    fn arc02_second_provider_is_refused() {
        let dir = temp_dir("providers");
        let one = dir.join("site-packages");
        let two = dir.join("apps");
        for (base, dist) in [
            (&one, "frappe-16.66.0.dist-info"),
            (&two, "Frappe-15.0.0.egg-info"),
        ] {
            fs::create_dir_all(base.join("frappe")).unwrap();
            fs::write(base.join("frappe/__init__.py"), "").unwrap();
            fs::create_dir_all(base.join(dist)).unwrap();
        }
        fs::create_dir_all(one.join("frappe_helper-1.0.dist-info")).unwrap();
        let own = one.join("frappe");
        let single = find_providers(&[one.to_str().unwrap().into()], &dir);
        assert_eq!(single.distributions.len(), 1);
        assert!(check_single_provider(&single, &own).is_ok());
        let both = find_providers(
            &[
                one.to_str().unwrap().into(),
                two.to_str().unwrap().into(),
                "".into(),
            ],
            &one,
        );
        let err = check_single_provider(&both, &own).unwrap_err();
        assert!(
            err.contains("another frappe package is importable at"),
            "{err}"
        );
        assert!(
            err.contains("2 frappe distributions are installed"),
            "{err}"
        );
        fs::remove_dir_all(&dir).unwrap();
    }
}
