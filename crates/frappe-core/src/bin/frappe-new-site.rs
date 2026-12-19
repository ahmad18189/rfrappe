//! `frappe-new-site <sites folder> <site> [options]`.
//!
//! Without `--install` (BOT-01): creates a site's folder, file roots, config, database and
//! database user the way stock `new-site` does (frappe_core::site).
//!
//! With `--install FRAPPE_PACKAGE` (BOT-06): provisions the whole site, journalled and
//! quarantined. It is built in `<sites>/.provisioning/<site>/`, seeded by `frappe-schema`, and
//! moved into the sites folder only once every stage has finished (frappe_core::site::provision).
//!
//! With `--recover`: reads the journal of an interrupted provisioning and prints what it created
//! and the two ways out. `--retry` resumes from the first unfinished stage; `--cleanup` removes
//! what that run created and nothing else, and never a database another site uses.
//!
//! The database root password is read from `--db-root-password-file`, or the `DB_ROOT_PASSWORD`
//! environment variable, and is never printed or journalled; nor are the site's password and key.

use frappe_core::site::provision::{self, Journal};
use frappe_core::site::{self, db::Root, NewSite, SiteLock};
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};
use std::process::Command;

const USAGE: &str =
    "usage: frappe-new-site <sites folder> <site> [--db-name NAME] [--db-user USER] \
[--db-host HOST] [--db-port PORT] [--db-socket PATH] [--db-root-username USER] \
[--db-root-password-file FILE] [--mariadb-user-host-login-scope HOST] [--force]
       frappe-new-site <sites folder> <site> --install FRAPPE_PACKAGE --python PYTHON \
--admin-password-file FILE [--frappe-schema BIN] [database options]
       frappe-new-site <sites folder> <site> --recover [--retry | --cleanup] \
[--db-root-username USER] [--db-root-password-file FILE]";

const VALUE_OPTIONS: &[&str] = &[
    "--db-name",
    "--db-user",
    "--db-host",
    "--db-port",
    "--db-socket",
    "--db-root-username",
    "--db-root-password-file",
    "--mariadb-user-host-login-scope",
    "--install",
    "--python",
    "--admin-password-file",
    "--frappe-schema",
];

fn main() {
    if let Err(e) = run() {
        eprintln!("frappe-new-site: {e}");
        std::process::exit(1);
    }
}

struct Args {
    sites_dir: PathBuf,
    site: String,
    options: Vec<(String, String)>,
    flags: Vec<String>,
}

impl Args {
    fn opt(&self, name: &str) -> Option<String> {
        self.options
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.clone())
    }
    fn flag(&self, name: &str) -> bool {
        self.flags.iter().any(|f| f == name)
    }
}

fn parse() -> Result<Args, String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut positional = Vec::new();
    let mut options = Vec::new();
    let mut flags = Vec::new();
    let mut i = 0;
    while i < args.len() {
        let a = &args[i];
        if VALUE_OPTIONS.contains(&a.as_str()) {
            let v = args
                .get(i + 1)
                .ok_or(format!("{a} needs a value\n{USAGE}"))?;
            options.push((a.clone(), v.clone()));
            i += 1;
        } else if ["--force", "--recover", "--retry", "--cleanup"].contains(&a.as_str()) {
            flags.push(a.clone());
        } else if a.starts_with("--") {
            return Err(format!("unknown option {a}\n{USAGE}"));
        } else {
            positional.push(a.clone());
        }
        i += 1;
    }
    let [sites_dir, site] = positional.as_slice() else {
        return Err(USAGE.into());
    };
    Ok(Args {
        sites_dir: PathBuf::from(sites_dir),
        site: site.clone(),
        options,
        flags,
    })
}

fn run() -> Result<(), String> {
    let args = parse()?;
    if args.flag("--recover") {
        return recover(&args);
    }
    if args.flag("--retry") || args.flag("--cleanup") {
        return Err(format!("--retry and --cleanup go with --recover\n{USAGE}"));
    }
    if args.opt("--install").is_some() {
        return provision_site(&args);
    }
    create(&args)
}

/// frappe.conf: the common config supplies the database host and port when not given.
fn common_config(sites_dir: &Path) -> Map<String, Value> {
    std::fs::read_to_string(sites_dir.join("common_site_config.json"))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

fn root_password(args: &Args) -> Result<String, String> {
    match args.opt("--db-root-password-file") {
        Some(file) => std::fs::read_to_string(&file)
            .map(|s| s.trim_end_matches(['\n', '\r']).to_string())
            .map_err(|e| format!("{file}: {e}")),
        None => std::env::var("DB_ROOT_PASSWORD").map_err(|_| {
            "the database root password is needed: --db-root-password-file or DB_ROOT_PASSWORD"
                .into()
        }),
    }
}

fn text(config: &Map<String, Value>, k: &str) -> Option<String> {
    config.get(k).and_then(Value::as_str).map(String::from)
}

/// Where the database is, from the site's config, then the common config.
fn db_address(
    config: &Map<String, Value>,
    common: &Map<String, Value>,
) -> (Option<String>, Option<u16>, Option<String>) {
    let host = text(config, "db_host").or_else(|| text(common, "db_host"));
    let port = config
        .get("db_port")
        .or_else(|| common.get("db_port"))
        .and_then(Value::as_u64)
        .map(|p| p as u16);
    (host, port, text(config, "db_socket"))
}

fn spec(args: &Args, sites_dir: PathBuf) -> Result<NewSite, String> {
    Ok(NewSite {
        sites_dir,
        site: args.site.clone(),
        db_name: args.opt("--db-name"),
        db_user: args.opt("--db-user"),
        db_host: args.opt("--db-host"),
        db_port: args
            .opt("--db-port")
            .map(|p| p.parse().map_err(|_| format!("--db-port {p}: not a port")))
            .transpose()?,
        db_socket: args.opt("--db-socket"),
        force: args.flag("--force"),
    })
}

/// The database name, user and password of a config.
fn db_identity(config: &Map<String, Value>) -> Result<(String, String, String), String> {
    let db_name = text(config, "db_name").ok_or("site_config has no db_name")?;
    let db_user = text(config, "db_user").unwrap_or_else(|| db_name.clone());
    let db_password = text(config, "db_password").ok_or("site_config has no db_password")?;
    Ok((db_name, db_user, db_password))
}

/// BOT-01: the site's files, database and user, as stock `new-site` makes them.
fn create(args: &Args) -> Result<(), String> {
    let force = args.flag("--force");
    let spec = spec(args, args.sites_dir.clone())?;
    spec.check()?;
    if provision::journal_path(&args.sites_dir, &args.site).exists() {
        return Err(interrupted(&args.sites_dir, &args.site));
    }
    let config = spec.config()?;
    let (db_name, db_user, db_password) = db_identity(&config)?;
    let (host, port, socket) = db_address(&config, &common_config(&args.sites_dir));
    let root_user = args
        .opt("--db-root-username")
        .unwrap_or_else(|| "root".into());
    let mut root = Root::connect(
        host.as_deref(),
        port,
        socket.as_deref(),
        &root_user,
        &root_password(args)?,
    )?;
    // Refuse before writing anything.
    if !force && root.database_exists(&db_name)? {
        return Err(format!(
            "Database {db_name} already exists, please drop it manually or pass `--force`."
        ));
    }
    let scope = match args.opt("--mariadb-user-host-login-scope") {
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

fn interrupted(sites_dir: &Path, site: &str) -> String {
    format!(
        "{site} has an interrupted provisioning ({}): run `frappe-new-site {} {site} --recover` \
         to see what it created and retry or clean it up",
        provision::journal_path(sites_dir, site).display(),
        sites_dir.display()
    )
}

/// BOT-06: the whole site, staged and journalled.
fn provision_site(args: &Args) -> Result<(), String> {
    if args.flag("--force") {
        return Err(
            "--force is not used with --install: an interrupted build is recovered with --recover"
                .into(),
        );
    }
    let sites_dir = &args.sites_dir;
    let site = &args.site;
    let need = |name: &str| {
        args.opt(name)
            .ok_or(format!("--install needs {name}\n{USAGE}"))
    };
    let package = args.opt("--install").unwrap_or_default();
    let python = need("--python")?;
    let admin_password_file = need("--admin-password-file")?;
    let frappe_schema = match args.opt("--frappe-schema") {
        Some(b) => b,
        None => std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|d| d.join("frappe-schema")))
            .map(|p| p.display().to_string())
            .ok_or("cannot find frappe-schema next to this program: pass --frappe-schema")?,
    };
    // Refuse before writing anything: an existing site, an unfinished one, an existing database.
    spec(args, sites_dir.clone())?.check()?;
    if provision::journal_path(sites_dir, site).exists() {
        return Err(interrupted(sites_dir, site));
    }
    let staged_dir = provision::staging_path(sites_dir, site);
    if staged_dir.exists() {
        return Err(format!(
            "{} exists without a journal: remove it first",
            staged_dir.display()
        ));
    }
    std::fs::create_dir_all(provision::staging_root(sites_dir))
        .map_err(|e| format!("{}: {e}", provision::staging_root(sites_dir).display()))?;
    let _run = provision::lock(sites_dir, site)?;
    let staged = spec(args, provision::staging_root(sites_dir))?;
    let config = staged.config()?;
    let (db_name, db_user, _) = db_identity(&config)?;
    let (host, port, socket) = db_address(&config, &common_config(sites_dir));
    let root_user = args
        .opt("--db-root-username")
        .unwrap_or_else(|| "root".into());
    let password = root_password(args)?;
    let mut root = Root::connect(
        host.as_deref(),
        port,
        socket.as_deref(),
        &root_user,
        &password,
    )?;
    if root.database_exists(&db_name)? {
        return Err(format!(
            "Database {db_name} already exists, please drop it manually or pass `--force`."
        ));
    }
    let scope = match args.opt("--mariadb-user-host-login-scope") {
        Some(h) => h,
        None => root.current_host()?,
    };
    let mut plan = Map::new();
    for (k, v) in [
        ("db_name", Some(db_name)),
        ("db_user", Some(db_user)),
        ("db_user_host", Some(scope)),
        ("db_host", host),
        ("db_port", port.map(|p| p.to_string())),
        ("db_socket", socket),
        ("db_root_username", Some(root_user)),
        ("install", Some(package)),
        ("python", Some(python)),
        ("admin_password_file", Some(admin_password_file)),
        ("frappe_schema", Some(frappe_schema)),
    ] {
        if let Some(v) = v {
            plan.insert(k.into(), v.into());
        }
    }
    let mut journal = Journal::start(sites_dir, site, plan);
    journal.save()?;
    println!(
        "provisioning {site} in {} (journal {})",
        staged_dir.display(),
        journal.file.display()
    );
    stages(
        &mut journal,
        sites_dir,
        site,
        &mut root,
        &password,
        Some(config),
    )
}

/// Runs the stages the journal has not finished, in order.
fn stages(
    journal: &mut Journal,
    sites_dir: &Path,
    site: &str,
    root: &mut Root,
    root_password: &str,
    fresh_config: Option<Map<String, Value>>,
) -> Result<(), String> {
    let staged_dir = provision::staging_path(sites_dir, site);
    let plan = |k: &str| journal.plan(k).map(String::from);
    let db_name = plan("db_name").ok_or("journal has no db_name")?;
    let db_user = plan("db_user").ok_or("journal has no db_user")?;
    let scope = plan("db_user_host").ok_or("journal has no db_user_host")?;
    let package = plan("install").ok_or("journal has no install")?;
    let python = plan("python").ok_or("journal has no python")?;
    let admin_file = plan("admin_password_file").ok_or("journal has no admin_password_file")?;
    let schema_bin = plan("frappe_schema").ok_or("journal has no frappe_schema")?;
    let db_host = plan("db_host");
    let others = provision::databases_of_other_sites(sites_dir, site);
    if let Some((other, _)) = others.iter().find(|(_, d)| *d == db_name) {
        return Err(format!(
            "database {db_name} belongs to site {other}: not touched"
        ));
    }
    // A retry whose first run stopped before writing the config makes it again with the names
    // the journal recorded.
    let staged = NewSite {
        sites_dir: provision::staging_root(sites_dir),
        site: site.into(),
        db_name: Some(db_name.clone()),
        db_user: Some(db_user.clone()),
        db_host: db_host.clone(),
        ..NewSite::default()
    };
    while let Some(stage) = journal.next_stage() {
        journal.begin(stage)?;
        println!("  stage {stage}");
        let result: Result<(), String> = match stage {
            "files" => {
                journal.created("folder", staged_dir.display().to_string().into())?;
                let config = match &fresh_config {
                    Some(c) => c.clone(),
                    None => staged.config()?,
                };
                site::create_files(&staged, &config).map(|_| ())
            }
            "database" => {
                let config = staged.config()?;
                let (_, _, db_password) = db_identity(&config)?;
                // Recorded before they exist, so recovery knows they may.
                journal.created("database", db_name.clone().into())?;
                journal.created("user", json!([db_user, scope]))?;
                let _lock = SiteLock::take(&staged_dir, "bench_new_site")?;
                // The database, if one exists, was made by this run (it did not exist when the
                // run began, and no other site uses it), so it is replaced.
                root.setup(&db_name, &db_user, &db_password, &scope, true)
            }
            "seed" => {
                let log = staged_dir.join("logs").join("provision-seed.log");
                let out =
                    std::fs::File::create(&log).map_err(|e| format!("{}: {e}", log.display()))?;
                let err = out.try_clone().map_err(|e| e.to_string())?;
                let mut cmd = Command::new(&schema_bin);
                cmd.args([&package, &db_name, "--python", &python])
                    .args(["--admin-password-file", &admin_file])
                    .arg("--site-path")
                    .arg(&staged_dir)
                    .env("DB_ROOT_PASSWORD", root_password)
                    .stdout(out)
                    .stderr(err);
                if let Some(h) = &db_host {
                    cmd.env("DB_HOST", h);
                }
                let status = cmd.status().map_err(|e| format!("{schema_bin}: {e}"))?;
                if status.success() {
                    Ok(())
                } else {
                    Err(format!(
                        "the seed (frappe-schema) failed with {status}; see {}",
                        log.display()
                    ))
                }
            }
            "publish" => {
                let to = sites_dir.join(site);
                if !staged_dir.exists() && to.join("site_config.json").exists() {
                    // An earlier run moved it and stopped before recording it.
                    Ok(())
                } else {
                    provision::publish(sites_dir, site)
                }
            }
            _ => unreachable!(),
        };
        if let Err(e) = result {
            journal.set_state("failed", Some(&format!("{stage}: {e}")))?;
            return Err(format!(
                "{stage}: {e}\nthe site is quarantined in {}; {}",
                staged_dir.display(),
                interrupted(sites_dir, site)
            ));
        }
        journal.finish(stage)?;
    }
    journal.remove()?;
    let _ = std::fs::remove_file(provision::staging_root(sites_dir).join(format!("{site}.lock")));
    println!(
        "provisioned site {}: database {db_name}, user {db_user}@{scope}",
        sites_dir.join(site).display()
    );
    Ok(())
}

/// BOT-06: what an interrupted provisioning created, and the way out.
fn recover(args: &Args) -> Result<(), String> {
    let sites_dir = &args.sites_dir;
    let site = &args.site;
    let mut journal = Journal::load(sites_dir, site)?
        .ok_or_else(|| format!("{site}: no interrupted provisioning (no journal)"))?;
    let _run = provision::lock(sites_dir, site)?;
    let staged_dir = provision::staging_path(sites_dir, site);
    let plan = |k: &str| journal.plan(k).map(String::from);
    let db_name = plan("db_name").ok_or("journal has no db_name")?;
    let (db_user, scope) = (
        plan("db_user").unwrap_or_default(),
        plan("db_user_host").unwrap_or_default(),
    );
    let root_user = plan("db_root_username").unwrap_or_else(|| "root".into());
    let password = root_password(args)?;
    let port = plan("db_port").and_then(|p| p.parse().ok());
    let mut root = Root::connect(
        plan("db_host").as_deref(),
        port,
        plan("db_socket").as_deref(),
        &root_user,
        &password,
    )?;
    let others = provision::databases_of_other_sites(sites_dir, site);
    let owner = others
        .iter()
        .find(|(_, d)| *d == db_name)
        .map(|(s, _)| s.clone());
    let db_exists = root.database_exists(&db_name)?;
    let stage_list: Vec<String> = journal
        .data
        .get("stages")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .map(|s| {
                    format!(
                        "{}{}",
                        s["stage"].as_str().unwrap_or("?"),
                        if s["done"] == true {
                            ""
                        } else {
                            " (not finished)"
                        }
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    println!(
        "{site}: provisioning {} (journal {})",
        journal
            .data
            .get("state")
            .and_then(Value::as_str)
            .unwrap_or("?"),
        journal.file.display()
    );
    if let Some(d) = journal.data.get("detail").and_then(Value::as_str) {
        println!("  failed at: {d}");
    }
    println!(
        "  stages: {}",
        if stage_list.is_empty() {
            "none".into()
        } else {
            stage_list.join(", ")
        }
    );
    println!(
        "  next stage: {}",
        journal.next_stage().unwrap_or("none (finish the record)")
    );
    println!(
        "  available as a site: {}",
        sites_dir.join(site).join("site_config.json").exists()
    );
    println!(
        "  staging folder {}: {}",
        staged_dir.display(),
        if staged_dir.exists() {
            "present"
        } else {
            "absent"
        }
    );
    println!(
        "  database {db_name}: {}{}",
        if db_exists { "present" } else { "absent" },
        match &owner {
            Some(o) => format!(", used by site {o}: never touched"),
            None => String::new(),
        }
    );
    println!("  database user {db_user}@{scope}");
    println!(
        "  other sites, not touched: {}",
        if others.is_empty() {
            "none".into()
        } else {
            others
                .iter()
                .map(|(s, d)| format!("{s} ({d})"))
                .collect::<Vec<_>>()
                .join(", ")
        }
    );
    if owner.is_some() {
        return Err(format!(
            "database {db_name} belongs to another site: recover by hand"
        ));
    }
    if args.flag("--cleanup") {
        if journal.created_value("database").is_some() && db_exists {
            root.drop(&db_name, &db_user, &scope);
            println!("  dropped database {db_name} and user {db_user}@{scope}");
        } else if journal.created_value("user").is_some() {
            root.drop("", &db_user, &scope);
            println!("  dropped user {db_user}@{scope}");
        }
        if staged_dir.exists() {
            std::fs::remove_dir_all(&staged_dir)
                .map_err(|e| format!("{}: {e}", staged_dir.display()))?;
            println!("  removed {}", staged_dir.display());
        }
        journal.remove()?;
        let _ =
            std::fs::remove_file(provision::staging_root(sites_dir).join(format!("{site}.lock")));
        println!("cleaned up {site}: nothing else was touched");
        return Ok(());
    }
    if args.flag("--retry") {
        journal.set_state("in progress", None)?;
        journal.data.insert("pid".into(), std::process::id().into());
        journal.save()?;
        println!(
            "retrying {site} from stage {}",
            journal.next_stage().unwrap_or("none")
        );
        return stages(&mut journal, sites_dir, site, &mut root, &password, None);
    }
    println!(
        "to resume the build:  frappe-new-site {} {site} --recover --retry",
        sites_dir.display()
    );
    println!(
        "to remove what it created:  frappe-new-site {} {site} --recover --cleanup",
        sites_dir.display()
    );
    Ok(())
}
