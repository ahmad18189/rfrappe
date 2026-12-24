//! Creating a site (BOT-01): its folder, file roots and `site_config.json`, and with the `db`
//! feature its database and database user. Stock does this in `_new_site`, `make_site_dirs`,
//! `make_site_config` and `setup_database` (frappe:frappe/installer.py:40-119,674-805;
//! frappe:frappe/database/mariadb/setup_db.py; frappe:frappe/database/db_manager.py).
//!
//! Differences from stock, each on purpose:
//! - `encryption_key` is written at creation, as BOT-01 requires. Stock writes the same kind of
//!   key, a Fernet key, the first time one is needed (frappe:frappe/utils/password.py:240-251).
//! - Everything that can refuse is checked before anything is written: an existing site folder
//!   (as stock), an existing database (stock checks it only after creating the folder, the
//!   config and the user), and a site name that is not a single folder name.
//! - If a later step fails, what this run created is removed; stock asks first.

use crate::controllers::py_dumps_indented;
use serde_json::{Map, Value};
use std::fs::{File, OpenOptions};
use std::io::Read;
use std::path::{Path, PathBuf};

/// The folders `make_site_dirs` makes in every site (frappe:frappe/installer.py:795-804).
pub const SITE_DIRS: &[&str] = &[
    "public/files",
    "private/backups",
    "private/files",
    "locks",
    "logs",
];

pub fn random_bytes(n: usize) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    bytes
        .try_reserve_exact(n)
        .map_err(|e| format!("{n} random bytes: {e}"))?;
    bytes.resize(n, 0);
    File::open("/dev/urandom")
        .and_then(|mut f| f.read_exact(&mut bytes))
        .map_err(|e| format!("/dev/urandom: {e}"))?;
    Ok(bytes)
}

/// `frappe.utils.random_string`: letters and digits, each equally likely.
pub fn random_string(length: usize) -> Result<String, String> {
    const ALPHABET: &[u8] = b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";
    let mut out = String::new();
    while out.len() < length {
        for b in random_bytes(length.saturating_mul(2))? {
            // 248 = 4 * 62: larger bytes would favour the first letters.
            if b < 248 && out.len() < length {
                out.push(ALPHABET[(b % 62) as usize] as char);
            }
        }
    }
    Ok(out)
}

/// `frappe.generate_hash(length=...)`: lower-case hex.
pub fn generate_hash(length: usize) -> Result<String, String> {
    let hex: String = random_bytes(length.div_ceil(2))?
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    Ok(hex[..length].to_string())
}

/// `Fernet.generate_key()`: 32 random bytes, URL-safe base64 with padding.
pub fn fernet_key() -> Result<String, String> {
    Ok(urlsafe_b64(&random_bytes(32)?))
}

pub fn urlsafe_b64(bytes: &[u8]) -> String {
    const TABLE: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let n = (chunk[0] as u32) << 16
            | (*chunk.get(1).unwrap_or(&0) as u32) << 8
            | *chunk.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(TABLE[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// What `bench new-site` is given that shapes the site's files.
#[derive(Debug, Clone, Default)]
pub struct NewSite {
    pub sites_dir: PathBuf,
    pub site: String,
    pub db_name: Option<String>,
    pub db_user: Option<String>,
    pub db_host: Option<String>,
    pub db_port: Option<u16>,
    pub db_socket: Option<String>,
    /// stock's `--force`: go on with an existing site, keeping its config.
    pub force: bool,
}

impl NewSite {
    pub fn path(&self) -> PathBuf {
        self.sites_dir.join(&self.site)
    }

    /// Refusals that need no database: a bad name, or an existing site without `--force`.
    pub fn check(&self) -> Result<(), String> {
        let name = self.site.as_str();
        if name.is_empty() || name == "." || name == ".." || name.contains(['/', '\\', '\0']) {
            return Err(format!(
                "{name:?} is not a site name: it must be one folder name"
            ));
        }
        if !self.sites_dir.is_dir() {
            return Err(format!(
                "{}: no such sites folder",
                self.sites_dir.display()
            ));
        }
        if self.path().exists() && !self.force {
            // frappe:frappe/installer.py:64-66
            return Err(format!(
                "Site {name} already exists, use `--force` to proceed anyway"
            ));
        }
        Ok(())
    }

    /// The config `make_site_config` writes (frappe:frappe/installer.py:674-710,773-784), plus
    /// the encryption key. With `--force` an existing config is kept, as stock keeps it.
    pub fn config(&self) -> Result<Map<String, Value>, String> {
        let file = self.path().join("site_config.json");
        if file.exists() {
            let text =
                std::fs::read_to_string(&file).map_err(|e| format!("{}: {e}", file.display()))?;
            let mut config: Map<String, Value> =
                serde_json::from_str(&text).map_err(|e| format!("{}: {e}", file.display()))?;
            if !config.contains_key("encryption_key") {
                config.insert("encryption_key".into(), fernet_key()?.into());
            }
            return Ok(config);
        }
        let db_name = match &self.db_name {
            Some(n) => n.clone(),
            None => format!("_{}", generate_hash(16)?),
        };
        let mut config = Map::new();
        config.insert("db_name".into(), db_name.clone().into());
        config.insert("db_password".into(), random_string(16)?.into());
        config.insert("db_type".into(), "mariadb".into());
        if let Some(socket) = &self.db_socket {
            config.insert("db_socket".into(), socket.clone().into());
        }
        if let Some(host) = &self.db_host {
            config.insert("db_host".into(), host.clone().into());
        }
        if let Some(port) = self.db_port {
            config.insert("db_port".into(), port.into());
        }
        config.insert(
            "db_user".into(),
            self.db_user.clone().unwrap_or(db_name).into(),
        );
        config.insert("encryption_key".into(), fernet_key()?.into());
        Ok(config)
    }
}

/// Holds `locks/<name>.lock` the way stock's `filelock` does (an exclusive `flock`), so a stock
/// process and this one never write the same site at once.
pub struct SiteLock {
    /// Closing the file releases the lock.
    _file: File,
}

impl SiteLock {
    pub fn take(site_path: &Path, name: &str) -> Result<SiteLock, String> {
        let file = site_path.join("locks").join(format!("{name}.lock"));
        let handle = OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(&file)
            .map_err(|e| format!("{}: {e}", file.display()))?;
        // LOCK_EX | LOCK_NB: stock gives up after its timeout rather than waiting forever.
        if unsafe { flock(std::os::fd::AsRawFd::as_raw_fd(&handle), 2 | 4) } != 0 {
            return Err(format!("{} is held by another process", file.display()));
        }
        Ok(SiteLock { _file: handle })
    }
}

extern "C" {
    fn flock(fd: i32, operation: i32) -> i32;
}

/// Writes the config as `_update_config_file` does: `json.dumps(indent=1, sort_keys=True)` to a
/// temporary file, then renamed over the old one (frappe:frappe/installer.py:721-763).
pub fn write_config(site_path: &Path, config: &Map<String, Value>) -> Result<(), String> {
    let file = site_path.join("site_config.json");
    let temp = site_path.join(format!("site_config.json.{}.tmp", std::process::id()));
    std::fs::write(&temp, py_dumps_indented(&Value::Object(config.clone()), 1))
        .map_err(|e| format!("{}: {e}", temp.display()))?;
    std::fs::rename(&temp, &file).map_err(|e| format!("{}: {e}", file.display()))
}

/// `update_site_config(key, value)`, under the `site_config` lock.
pub fn update_config(site_path: &Path, key: &str, value: Value) -> Result<(), String> {
    let _lock = SiteLock::take(site_path, "site_config")?;
    let file = site_path.join("site_config.json");
    let text = std::fs::read_to_string(&file).map_err(|e| format!("{}: {e}", file.display()))?;
    let mut config: Map<String, Value> =
        serde_json::from_str(&text).map_err(|e| format!("{}: {e}", file.display()))?;
    config.insert(key.into(), value);
    write_config(site_path, &config)
}

/// What a creation run made, so a failure can remove exactly that.
#[derive(Debug, Default)]
pub struct Created {
    pub site_dir: bool,
    pub config: bool,
}

/// The folder, file roots and config. `check` must have passed.
pub fn create_files(spec: &NewSite, config: &Map<String, Value>) -> Result<Created, String> {
    let path = spec.path();
    let mut created = Created {
        site_dir: !path.exists(),
        ..Created::default()
    };
    for dir in SITE_DIRS {
        let dir = path.join(dir);
        std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    if !path.join("site_config.json").exists() {
        created.config = true;
    }
    write_config(&path, config)?;
    Ok(created)
}

/// Removes what `create_files` made in a run that failed later.
pub fn remove_created(spec: &NewSite, created: &Created) {
    let path = spec.path();
    if created.site_dir {
        let _ = std::fs::remove_dir_all(&path);
    } else if created.config {
        let _ = std::fs::remove_file(path.join("site_config.json"));
    }
}

/// BOT-06: provisioning a whole site, journalled and quarantined until it is complete.
///
/// A site is built in `<sites>/.provisioning/<site>/` and moved to `<sites>/<site>` only when
/// every stage has finished. Stock lists and serves only folders of `<sites>` that hold a
/// `site_config.json` (frappe:frappe/utils/__init__.py:815-831, frappe:frappe/app.py:190-197),
/// so a site whose build was interrupted is not available. The journal,
/// `<sites>/.provisioning/<site>.journal.json`, lives outside the new database and the site:
/// it records each stage as it starts and ends, and what the run created, so that recovery can
/// retry the build or remove exactly that and nothing else.
pub mod provision {
    use serde_json::{json, Map, Value};
    use std::fs::File;
    use std::path::{Path, PathBuf};

    pub const STAGING: &str = ".provisioning";
    /// In order. `publish` is the move into the sites folder.
    pub const STAGES: &[&str] = &["files", "database", "seed", "publish"];

    pub fn staging_root(sites_dir: &Path) -> PathBuf {
        sites_dir.join(STAGING)
    }

    pub fn staging_path(sites_dir: &Path, site: &str) -> PathBuf {
        staging_root(sites_dir).join(site)
    }

    /// Held for the whole of a provisioning run, and by recovery, so the two never overlap: an
    /// exclusive `flock` on `<sites>/.provisioning/<site>.lock`. A killed run releases it.
    pub fn lock(sites_dir: &Path, site: &str) -> Result<File, String> {
        let file = staging_root(sites_dir).join(format!("{site}.lock"));
        let handle = std::fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(&file)
            .map_err(|e| format!("{}: {e}", file.display()))?;
        if unsafe { super::flock(std::os::fd::AsRawFd::as_raw_fd(&handle), 2 | 4) } != 0 {
            return Err(format!(
                "{} is held: a provisioning run for this site is still going",
                file.display()
            ));
        }
        Ok(handle)
    }

    pub fn journal_path(sites_dir: &Path, site: &str) -> PathBuf {
        staging_root(sites_dir).join(format!("{site}.journal.json"))
    }

    fn now() -> u64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0)
    }

    /// Writes `bytes` to `file` so that a crash leaves either the old or the new content: a
    /// temporary file, synced, renamed over the old one, then the folder synced.
    pub fn write_durably(file: &Path, bytes: &[u8]) -> Result<(), String> {
        let dir = file.parent().ok_or("no parent folder")?;
        let temp = dir.join(format!(
            ".{}.{}.tmp",
            file.file_name().unwrap_or_default().to_string_lossy(),
            std::process::id()
        ));
        let mut f = File::create(&temp).map_err(|e| format!("{}: {e}", temp.display()))?;
        std::io::Write::write_all(&mut f, bytes).map_err(|e| format!("{}: {e}", temp.display()))?;
        f.sync_all()
            .map_err(|e| format!("{}: {e}", temp.display()))?;
        std::fs::rename(&temp, file).map_err(|e| format!("{}: {e}", file.display()))?;
        sync_dir(dir)
    }

    pub fn sync_dir(dir: &Path) -> Result<(), String> {
        File::open(dir)
            .and_then(|d| d.sync_all())
            .map_err(|e| format!("{}: {e}", dir.display()))
    }

    /// The journal of one site's provisioning.
    #[derive(Debug, Clone, PartialEq)]
    pub struct Journal {
        pub file: PathBuf,
        pub data: Map<String, Value>,
    }

    impl Journal {
        /// A new journal for `site`, with what the run will need to retry it: no secrets, only
        /// where they are read from.
        pub fn start(sites_dir: &Path, site: &str, plan: Map<String, Value>) -> Journal {
            let mut data = Map::new();
            data.insert("site".into(), site.into());
            data.insert("state".into(), "in progress".into());
            data.insert("started".into(), now().into());
            data.insert("pid".into(), std::process::id().into());
            data.insert("plan".into(), Value::Object(plan));
            data.insert("created".into(), json!({}));
            data.insert("stages".into(), json!([]));
            Journal {
                file: journal_path(sites_dir, site),
                data,
            }
        }

        pub fn load(sites_dir: &Path, site: &str) -> Result<Option<Journal>, String> {
            let file = journal_path(sites_dir, site);
            match std::fs::read_to_string(&file) {
                Ok(text) => {
                    let data = serde_json::from_str(&text)
                        .map_err(|e| format!("{}: {e}", file.display()))?;
                    Ok(Some(Journal { file, data }))
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
                Err(e) => Err(format!("{}: {e}", file.display())),
            }
        }

        pub fn save(&self) -> Result<(), String> {
            let text = serde_json::to_string_pretty(&Value::Object(self.data.clone()))
                .map_err(|e| e.to_string())?;
            write_durably(&self.file, text.as_bytes())
        }

        fn stages(&mut self) -> &mut Vec<Value> {
            if !matches!(self.data.get("stages"), Some(Value::Array(_))) {
                self.data.insert("stages".into(), json!([]));
            }
            match self.data.get_mut("stages") {
                Some(Value::Array(a)) => a,
                _ => unreachable!(),
            }
        }

        /// Records that `stage` starts, and saves before the stage does anything.
        pub fn begin(&mut self, stage: &str) -> Result<(), String> {
            self.stages()
                .push(json!({"stage": stage, "started": now(), "done": false}));
            self.save()
        }

        /// Records that the last begun `stage` finished.
        pub fn finish(&mut self, stage: &str) -> Result<(), String> {
            let at = now();
            if let Some(entry) = self.stages().iter_mut().rev().find(|s| s["stage"] == stage) {
                entry["done"] = true.into();
                entry["ended"] = at.into();
            }
            self.save()
        }

        pub fn done(&self, stage: &str) -> bool {
            self.data
                .get("stages")
                .and_then(Value::as_array)
                .is_some_and(|a| a.iter().any(|s| s["stage"] == stage && s["done"] == true))
        }

        /// The first stage not finished, if any.
        pub fn next_stage(&self) -> Option<&'static str> {
            STAGES.iter().copied().find(|s| !self.done(s))
        }

        /// Records something this run created (`database`, `user`, `folder`), saving at once.
        pub fn created(&mut self, what: &str, value: Value) -> Result<(), String> {
            if !matches!(self.data.get("created"), Some(Value::Object(_))) {
                self.data.insert("created".into(), json!({}));
            }
            self.data["created"][what] = value;
            self.save()
        }

        pub fn created_value(&self, what: &str) -> Option<&Value> {
            self.data.get("created").and_then(|c| c.get(what))
        }

        pub fn plan(&self, key: &str) -> Option<&str> {
            self.data
                .get("plan")
                .and_then(|p| p.get(key))
                .and_then(Value::as_str)
        }

        pub fn set_state(&mut self, state: &str, detail: Option<&str>) -> Result<(), String> {
            self.data.insert("state".into(), state.into());
            match detail {
                Some(d) => self.data.insert("detail".into(), d.into()),
                None => self.data.remove("detail"),
            };
            self.save()
        }

        pub fn remove(&self) -> Result<(), String> {
            std::fs::remove_file(&self.file)
                .map_err(|e| format!("{}: {e}", self.file.display()))?;
            if let Some(dir) = self.file.parent() {
                sync_dir(dir)?;
            }
            Ok(())
        }
    }

    /// Moves the finished site from staging into the sites folder: one rename, so the site
    /// appears complete or not at all. Refuses if a site of that name appeared meanwhile.
    pub fn publish(sites_dir: &Path, site: &str) -> Result<(), String> {
        let from = staging_path(sites_dir, site);
        let to = sites_dir.join(site);
        if to.exists() {
            return Err(format!("{}: a site of that name exists", to.display()));
        }
        std::fs::rename(&from, &to).map_err(|e| format!("{}: {e}", from.display()))?;
        sync_dir(&staging_root(sites_dir))?;
        sync_dir(sites_dir)
    }

    /// Database names other sites in the sites folder use, so recovery never drops one.
    pub fn databases_of_other_sites(sites_dir: &Path, site: &str) -> Vec<(String, String)> {
        let mut out = Vec::new();
        for entry in std::fs::read_dir(sites_dir).into_iter().flatten().flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name == site {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(entry.path().join("site_config.json")) else {
                continue;
            };
            let Ok(Value::Object(config)) = serde_json::from_str::<Value>(&text) else {
                continue;
            };
            if let Some(db) = config.get("db_name").and_then(Value::as_str) {
                out.push((name, db.to_string()));
            }
        }
        out
    }
}

#[cfg(feature = "db")]
pub mod db {
    //! The database and its user (frappe:frappe/database/mariadb/setup_db.py:15-46,
    //! frappe:frappe/database/db_manager.py:14-44).

    use mysql::prelude::Queryable;
    use mysql::{Conn, OptsBuilder};

    pub struct Root {
        pub conn: Conn,
    }

    /// A MariaDB string literal for an account name or password.
    fn literal(text: &str) -> String {
        format!("'{}'", text.replace('\\', "\\\\").replace('\'', "\\'"))
    }

    fn ident(text: &str) -> String {
        format!("`{}`", text.replace('`', "``"))
    }

    impl Root {
        pub fn connect(
            host: Option<&str>,
            port: Option<u16>,
            socket: Option<&str>,
            user: &str,
            password: &str,
        ) -> Result<Root, String> {
            let mut opts = OptsBuilder::new().user(Some(user)).pass(Some(password));
            opts = match socket {
                Some(s) => opts.socket(Some(s)),
                None => opts
                    .ip_or_hostname(Some(host.unwrap_or("localhost")))
                    .tcp_port(port.unwrap_or(3306)),
            };
            Conn::new(opts)
                .map(|conn| Root { conn })
                .map_err(|e| format!("database root connection: {e}"))
        }

        pub fn database_exists(&mut self, name: &str) -> Result<bool, String> {
            let list: Vec<String> = self
                .conn
                .query("SHOW DATABASES")
                .map_err(|e| e.to_string())?;
            Ok(list.iter().any(|d| d == name))
        }

        /// The host part of `user()`: the address the database sees this connection from, which
        /// stock scopes the site's user to (`get_current_host`).
        pub fn current_host(&mut self) -> Result<String, String> {
            let user: Option<String> = self
                .conn
                .query_first("select user()")
                .map_err(|e| e.to_string())?;
            user.and_then(|u| u.split_once('@').map(|(_, h)| h.to_string()))
                .ok_or_else(|| "select user() gave no host".into())
        }

        /// `setup_database` with the refusal moved first: the user, a new database with
        /// utf8mb4_unicode_ci, all privileges on it, then a flush.
        pub fn setup(
            &mut self,
            db_name: &str,
            db_user: &str,
            db_password: &str,
            host: &str,
            force: bool,
        ) -> Result<(), String> {
            if !force && self.database_exists(db_name)? {
                return Err(format!(
                    "Database {db_name} already exists, please drop it manually or pass `--force`."
                ));
            }
            let run =
                |conn: &mut Conn, sql: String| conn.query_drop(sql).map_err(|e| e.to_string());
            let account = format!("{}@{}", literal(db_user), literal(host));
            run(
                &mut self.conn,
                format!(
                    "CREATE USER IF NOT EXISTS {account} IDENTIFIED BY {}",
                    literal(db_password)
                ),
            )?;
            run(
                &mut self.conn,
                format!("DROP DATABASE IF EXISTS {}", ident(db_name)),
            )?;
            run(
                &mut self.conn,
                format!(
                    "CREATE DATABASE {} CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci",
                    ident(db_name)
                ),
            )?;
            run(
                &mut self.conn,
                format!("GRANT ALL PRIVILEGES ON {}.* TO {account}", ident(db_name)),
            )?;
            run(&mut self.conn, "FLUSH PRIVILEGES".into())
        }

        /// `drop_user_and_database`, for a run that failed after creating them.
        pub fn drop(&mut self, db_name: &str, db_user: &str, host: &str) {
            let _ = self
                .conn
                .query_drop(format!("DROP DATABASE IF EXISTS {}", ident(db_name)));
            let _ = self.conn.query_drop(format!(
                "DROP USER IF EXISTS {}@{}",
                literal(db_user),
                literal(host)
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_sites(tag: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("rbench-site-test-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn random_values_have_stock_shapes() {
        assert!(random_bytes(usize::MAX).is_err());
        assert!(random_string(usize::MAX).is_err());
        let s = random_string(16).unwrap();
        assert_eq!(s.len(), 16);
        assert!(s.chars().all(|c| c.is_ascii_alphanumeric()));
        let h = generate_hash(16).unwrap();
        assert!(
            h.len() == 16
                && h.chars()
                    .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
        );
        let k = fernet_key().unwrap();
        assert_eq!(k.len(), 44);
        assert!(k.ends_with('='));
        // base64.urlsafe_b64encode(bytes(range(32))) in Python
        let fixed: Vec<u8> = (0..32).collect();
        assert_eq!(
            urlsafe_b64(&fixed),
            "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8="
        );
    }

    #[test]
    fn creates_the_files_and_refuses_a_second_time() {
        let sites = temp_sites("create");
        let spec = NewSite {
            sites_dir: sites.clone(),
            site: "one.localhost".into(),
            db_host: Some("mariadb".into()),
            ..NewSite::default()
        };
        spec.check().unwrap();
        let config = spec.config().unwrap();
        create_files(&spec, &config).unwrap();
        for dir in SITE_DIRS {
            assert!(spec.path().join(dir).is_dir(), "{dir}");
        }
        let text = std::fs::read_to_string(spec.path().join("site_config.json")).unwrap();
        let keys: Vec<String> = serde_json::from_str::<Map<String, Value>>(&text)
            .unwrap()
            .keys()
            .cloned()
            .collect();
        assert_eq!(
            keys,
            [
                "db_host",
                "db_name",
                "db_password",
                "db_type",
                "db_user",
                "encryption_key"
            ]
        );
        assert!(text.starts_with("{\n \"db_host\": \"mariadb\",\n"));
        assert_eq!(config["db_user"], config["db_name"]);
        let err = spec.check().unwrap_err();
        assert_eq!(
            err,
            "Site one.localhost already exists, use `--force` to proceed anyway"
        );
        // --force keeps the existing config, as stock does.
        let forced = NewSite {
            force: true,
            ..spec.clone()
        };
        forced.check().unwrap();
        assert_eq!(forced.config().unwrap(), config);
        let other = NewSite {
            site: "two.localhost".into(),
            ..spec.clone()
        };
        assert_ne!(
            other.config().unwrap()["encryption_key"],
            config["encryption_key"]
        );
        for bad in ["", "..", "a/b"] {
            assert!(
                NewSite {
                    site: bad.into(),
                    ..spec.clone()
                }
                .check()
                .is_err(),
                "{bad}"
            );
        }
        std::fs::remove_dir_all(&sites).unwrap();
    }

    #[test]
    fn bot06_journal_records_stages_and_what_was_created() {
        use provision::*;
        let sites = temp_sites("journal");
        std::fs::create_dir_all(staging_root(&sites)).unwrap();
        let mut plan = Map::new();
        plan.insert("db_name".into(), "_rbench_x".into());
        let mut j = Journal::start(&sites, "x.localhost", plan);
        j.save().unwrap();
        assert_eq!(j.next_stage(), Some("files"));
        j.begin("files").unwrap();
        j.created("folder", true.into()).unwrap();
        j.finish("files").unwrap();
        j.begin("database").unwrap();
        // An interruption here: the journal on disk says files is done, database is not.
        let read = Journal::load(&sites, "x.localhost").unwrap().unwrap();
        assert_eq!(read, j);
        assert!(read.done("files") && !read.done("database"));
        assert_eq!(read.next_stage(), Some("database"));
        assert_eq!(read.created_value("folder"), Some(&Value::Bool(true)));
        assert_eq!(read.plan("db_name"), Some("_rbench_x"));
        // Nothing is left beside it from the durable write.
        let leftovers: Vec<_> = std::fs::read_dir(staging_root(&sites))
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().ends_with(".tmp"))
            .collect();
        assert!(leftovers.is_empty());
        read.remove().unwrap();
        assert!(Journal::load(&sites, "x.localhost").unwrap().is_none());
        std::fs::remove_dir_all(&sites).unwrap();
    }

    #[test]
    fn bot06_publish_moves_the_site_whole_and_keeps_other_sites() {
        use provision::*;
        let sites = temp_sites("publish");
        std::fs::create_dir_all(sites.join("other.localhost")).unwrap();
        std::fs::write(
            sites.join("other.localhost/site_config.json"),
            "{\"db_name\": \"_other\"}",
        )
        .unwrap();
        let staged = staging_path(&sites, "new.localhost");
        std::fs::create_dir_all(staged.join("locks")).unwrap();
        std::fs::write(staged.join("site_config.json"), "{\"db_name\": \"_new\"}").unwrap();
        // While staged, the sites folder has no site of that name: stock does not see it.
        assert!(!sites.join("new.localhost").exists());
        assert_eq!(
            databases_of_other_sites(&sites, "new.localhost"),
            [("other.localhost".to_string(), "_other".to_string())]
        );
        publish(&sites, "new.localhost").unwrap();
        assert!(sites.join("new.localhost/site_config.json").exists());
        assert!(!staged.exists());
        // A second publish of the same name is refused.
        std::fs::create_dir_all(&staged).unwrap();
        assert!(publish(&sites, "new.localhost").is_err());
        std::fs::remove_dir_all(&sites).unwrap();
    }
}
