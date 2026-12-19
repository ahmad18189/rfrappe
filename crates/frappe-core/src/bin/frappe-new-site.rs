//! `frappe-new-site <sites folder> <site> [options]`: BOT-01, creating a site's folder, file
//! roots, config, database and database user the way stock `new-site` does (frappe_core::site).
//! The database root password is read from `--db-root-password-file`, or the `DB_ROOT_PASSWORD`
//! environment variable, and is never printed; nor are the site's password and key.

use frappe_core::site::{self, db::Root, NewSite, SiteLock};
use serde_json::Value;
use std::path::PathBuf;

const USAGE: &str =
    "usage: frappe-new-site <sites folder> <site> [--db-name NAME] [--db-user USER] \
[--db-host HOST] [--db-port PORT] [--db-socket PATH] [--db-root-username USER] \
[--db-root-password-file FILE] [--mariadb-user-host-login-scope HOST] [--force]";

fn main() {
    if let Err(e) = run() {
        eprintln!("frappe-new-site: {e}");
        std::process::exit(1);
    }
}

fn run() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut positional = Vec::new();
    let mut options: Vec<(String, String)> = Vec::new();
    let mut force = false;
    let mut i = 0;
    while i < args.len() {
        let a = &args[i];
        match a.as_str() {
            "--force" => force = true,
            "--db-name"
            | "--db-user"
            | "--db-host"
            | "--db-port"
            | "--db-socket"
            | "--db-root-username"
            | "--db-root-password-file"
            | "--mariadb-user-host-login-scope" => {
                let v = args
                    .get(i + 1)
                    .ok_or(format!("{a} needs a value\n{USAGE}"))?;
                options.push((a.clone(), v.clone()));
                i += 1;
            }
            other if other.starts_with("--") => {
                return Err(format!("unknown option {other}\n{USAGE}"))
            }
            _ => positional.push(a.clone()),
        }
        i += 1;
    }
    let [sites_dir, site_name] = positional.as_slice() else {
        return Err(USAGE.into());
    };
    let opt = |name: &str| {
        options
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.clone())
    };
    let sites_dir = PathBuf::from(sites_dir);

    // frappe.conf: the common config supplies the database host and port when not given.
    let common: serde_json::Map<String, Value> =
        std::fs::read_to_string(sites_dir.join("common_site_config.json"))
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default();
    let spec = NewSite {
        sites_dir: sites_dir.clone(),
        site: site_name.clone(),
        db_name: opt("--db-name"),
        db_user: opt("--db-user"),
        db_host: opt("--db-host"),
        db_port: opt("--db-port")
            .map(|p| p.parse().map_err(|_| format!("--db-port {p}: not a port")))
            .transpose()?,
        db_socket: opt("--db-socket"),
        force,
    };
    spec.check()?;
    let config = spec.config()?;
    let text = |k: &str| config.get(k).and_then(Value::as_str).map(String::from);
    let db_name = text("db_name").ok_or("site_config has no db_name")?;
    let db_user = text("db_user").unwrap_or_else(|| db_name.clone());
    let db_password = text("db_password").ok_or("site_config has no db_password")?;

    let root_password = match opt("--db-root-password-file") {
        Some(file) => std::fs::read_to_string(&file)
            .map(|s| s.trim_end_matches(['\n', '\r']).to_string())
            .map_err(|e| format!("{file}: {e}"))?,
        None => std::env::var("DB_ROOT_PASSWORD").map_err(|_| {
            "the database root password is needed: --db-root-password-file or DB_ROOT_PASSWORD"
        })?,
    };
    let host = text("db_host").or_else(|| {
        common
            .get("db_host")
            .and_then(Value::as_str)
            .map(String::from)
    });
    let port = config
        .get("db_port")
        .or_else(|| common.get("db_port"))
        .and_then(Value::as_u64)
        .map(|p| p as u16);
    let root_user = opt("--db-root-username").unwrap_or_else(|| "root".into());
    let mut root = Root::connect(
        host.as_deref(),
        port,
        text("db_socket").as_deref(),
        &root_user,
        &root_password,
    )?;
    // Refuse before writing anything.
    if !force && root.database_exists(&db_name)? {
        return Err(format!(
            "Database {db_name} already exists, please drop it manually or pass `--force`."
        ));
    }
    let scope = match opt("--mariadb-user-host-login-scope") {
        Some(h) => h,
        None => root.current_host()?,
    };

    let created = site::create_files(&spec, &config)?;
    let result = (|| {
        let _lock = SiteLock::take(&spec.path(), "bench_new_site")?;
        root.setup(&db_name, &db_user, &db_password, &scope, force)
    })();
    if let Err(e) = result {
        if !force {
            root.drop(&db_name, &db_user, &scope);
        }
        site::remove_created(&spec, &created);
        return Err(format!("{e} (what this run created was removed)"));
    }
    println!(
        "created site {}: folders {}, site_config.json, database {db_name}, user {db_user}@{scope}",
        spec.path().display(),
        site::SITE_DIRS.join(", ")
    );
    Ok(())
}
