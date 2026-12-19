//! Build Frappe's core schema on an empty database, in Rust, the way a fresh install does (M4, BOT-02).
//!
//!     frappe-schema <frappe package folder> <database> [--sql-log FILE]
//!     frappe-schema <frappe package folder> <database> --add DOCTYPE.json
//!
//! With --add, the database is kept and only that one DocType is imported into it: its rows,
//! its table and its module, as `import_file_by_path` does for a new file.
//!
//! Steps, in stock's order (`frappe:frappe/installer.py:166-182`, `frappe:frappe/model/sync.py:75-176`):
//! create the database, run Frappe's bootstrap SQL file, create the three fixed tables, then
//! for every DocType create or alter its table and add its controller's keys. Each step is
//! printed as it runs; with --sql-log every statement is written to FILE.
//!
//! Root login from $DB_HOST and $DB_ROOT_PASSWORD. The database name must start with
//! `_rbench_`, and an existing one of that name is dropped first: this is a test tool.

#[path = "frappe_schema/after_install.rs"]
mod after_install;
#[path = "frappe_schema/app_install.rs"]
mod app_install;

use frappe_core::controllers;
use frappe_core::records::{self, Context, Meta, Row};
use frappe_core::schema::{self, CurrentColumn, DocType, Key, TableState};
use md5::{Digest, Md5};
use mysql::prelude::Queryable;
use mysql::{Conn, OptsBuilder};
use serde_json::Value;
use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Instant;

/// name, type, default, index, unique, not_nullable, is_generated
type ColumnRow = (String, String, Option<String>, i64, i64, i64, i64);

pub(crate) struct Db {
    pub(crate) conn: Conn,
    database: String,
    log: Option<std::fs::File>,
    pub(crate) statements: usize,
    rows: usize,
}

impl Db {
    fn run(&mut self, sql: &str) -> Result<(), String> {
        self.statements += 1;
        if let Some(log) = &mut self.log {
            let _ = writeln!(log, "{sql};\n");
        }
        self.conn
            .query_drop(sql)
            .map_err(|e| format!("{e}\n  in: {}", sql.lines().next().unwrap_or("")))
    }

    fn tables(&mut self) -> Vec<String> {
        let db = self.database.clone();
        self.conn
            .exec(
                "select table_name from information_schema.tables where table_schema = ?",
                (db,),
            )
            .unwrap_or_default()
    }

    fn columns(&mut self, table: &str) -> Vec<CurrentColumn> {
        // Stock's get_table_columns_description, frappe:frappe/database/mariadb/mysqlclient.py.
        let db = self.database.clone();
        let rows: Vec<ColumnRow> = self
            .conn
            .exec(
                "select column_name, column_type, column_default,
                    coalesce((select 1 from information_schema.statistics s where s.table_name = c.table_name
                        and s.column_name = c.column_name and s.non_unique = 1 and s.seq_in_index = 1
                        and s.table_schema = c.table_schema limit 1), 0),
                    column_key = 'UNI', is_nullable = 'NO', is_generated = 'ALWAYS'
                 from information_schema.columns c where table_name = ? and table_schema = ?",
                (table, db),
            )
            .unwrap_or_default();
        rows.into_iter()
            .map(
                |(name, column_type, default, index, unique, not_nullable, generated)| {
                    CurrentColumn {
                        name,
                        column_type,
                        default,
                        index: index != 0,
                        unique: unique != 0,
                        not_nullable: not_nullable != 0,
                        is_generated: generated != 0,
                    }
                },
            )
            .collect()
    }

    fn column_names(&mut self, table: &str) -> Vec<String> {
        let db = self.database.clone();
        self.conn
            .exec(
                "select column_name from information_schema.columns where table_schema = ? and table_name = ? order by ordinal_position",
                (db, table),
            )
            .unwrap_or_default()
    }

    fn now(&mut self) -> String {
        self.conn
            .query_first("select cast(now(6) as char)")
            .ok()
            .flatten()
            .unwrap_or_default()
    }

    pub(crate) fn insert(&mut self, row: &Row) -> Result<(), String> {
        let columns: Vec<String> = row.values.iter().map(|(c, _)| format!("`{c}`")).collect();
        let marks = vec!["?"; columns.len()].join(", ");
        let sql = format!(
            "INSERT INTO `tab{}` ({}) VALUES ({marks})",
            row.doctype,
            columns.join(", ")
        );
        let params: Vec<mysql::Value> = row
            .values
            .iter()
            .map(|(_, v)| {
                v.as_ref()
                    .map(|s| mysql::Value::Bytes(s.clone().into_bytes()))
                    .unwrap_or(mysql::Value::NULL)
            })
            .collect();
        self.statements += 1;
        self.rows += 1;
        if let Some(log) = &mut self.log {
            let _ = writeln!(log, "{sql}; -- {:?}\n", row.values);
        }
        self.conn
            .exec_drop(&sql, params)
            .map_err(|e| format!("{e}\n  in: {sql}"))
    }

    pub(crate) fn exists(&mut self, doctype: &str, name: &str) -> bool {
        let found: Option<String> = self
            .conn
            .exec_first(
                format!("select name from `tab{doctype}` where name = ?"),
                (name,),
            )
            .ok()
            .flatten();
        found.is_some()
    }

    fn insert_module(
        &mut self,
        metas: &HashMap<String, Meta>,
        module: &str,
        new_name: &mut dyn FnMut() -> String,
    ) -> Result<(), String> {
        let now = self.now();
        let module_columns = self.column_names("tabModule Def");
        let columns_of = |t: &str| {
            if t == "Module Def" {
                module_columns.clone()
            } else {
                vec![]
            }
        };
        let mut ctx = Context {
            metas,
            columns: &columns_of,
            now,
            user: "Administrator".into(),
            new_name,
        };
        // frappe.local.module_app maps every module of modules.txt to its app: frappe here.
        for row in records::new_rows(
            "Module Def",
            &[
                ("name", module),
                ("module_name", module),
                ("app_name", "frappe"),
            ],
            &mut ctx,
        ) {
            self.insert(&row)?;
        }
        Ok(())
    }

    fn indexes(&mut self, table: &str) -> Vec<(String, bool, String, i64)> {
        let db = self.database.clone();
        self.conn
            .exec(
                "select index_name, non_unique = 0, column_name, seq_in_index from information_schema.statistics
                 where table_schema = ? and table_name = ?",
                (db, table),
            )
            .unwrap_or_default()
    }

    fn has_index(&mut self, table: &str, name: &str) -> bool {
        self.indexes(table).iter().any(|(n, ..)| n == name)
    }

    fn has_unique_constraint(&mut self, table: &str, name: &str) -> bool {
        // frappe:frappe/database/mariadb/mysqlclient.py add_unique: by name, any schema.
        let found: Option<String> = self
            .conn
            .exec_first(
                "select constraint_name from information_schema.table_constraints
                 where table_name = ? and constraint_type = 'UNIQUE' and constraint_name = ? and table_schema = ?",
                (table, name, self.database.clone()),
            )
            .unwrap_or(None);
        found.is_some()
    }
}

struct Indexes(Vec<(String, bool, String, i64)>);

impl TableState for Indexes {
    fn has_plain_index(&self, column: &str) -> bool {
        self.plain_index_name(column).is_some()
    }
    fn plain_index_name(&self, column: &str) -> Option<String> {
        self.0
            .iter()
            .find(|(_, unique, col, seq)| !unique && col == column && *seq == 1)
            .map(|i| i.0.clone())
    }
    fn unique_index_name(&self, column: &str) -> Option<String> {
        self.0
            .iter()
            .find(|(_, unique, col, seq)| *unique && col == column && *seq == 1)
            .map(|i| i.0.clone())
    }
    fn plain_index_names(&self) -> Vec<String> {
        let mut names: Vec<String> = self
            .0
            .iter()
            .filter(|i| !i.1)
            .map(|i| i.0.clone())
            .collect();
        names.dedup();
        names
    }
}

/// DocType JSON files in install order: `before_install`'s reloads, then `sync_for("frappe")`'s fixed first list and
/// `IMPORTABLE_DOCTYPES`, then each module of `modules.txt` in order, its `doctype/*/` folders in directory order,
/// which is the order `os.listdir` gives stock on the same filesystem (frappe:frappe/model/sync.py:83-139,141-143,177-200).
/// Also returns where each module's walk starts in that list, with the module's folder.
fn doctype_files(app: &Path) -> (Vec<PathBuf>, Vec<(usize, PathBuf)>) {
    let mut files: Vec<PathBuf> = Vec::new();
    let mut starts: Vec<(usize, PathBuf)> = Vec::new();
    for p in schema::BEFORE_INSTALL_DOCTYPES
        .iter()
        .chain(schema::FIRST_DOCTYPES)
        .chain(schema::IMPORTABLE_DOCTYPES)
    {
        let leaf = p.rsplit('/').next().unwrap();
        let file = app.join(p).join(format!("{leaf}.json"));
        if !files.contains(&file) {
            files.push(file);
        }
    }
    let modules = std::fs::read_to_string(app.join("modules.txt")).unwrap_or_default();
    for module in modules.lines().map(str::trim).filter(|m| !m.is_empty()) {
        let module_dir = app.join(module.to_lowercase().replace([' ', '-'], "_"));
        starts.push((files.len(), module_dir.clone()));
        let folder = module_dir.join("doctype");
        let names: Vec<String> = std::fs::read_dir(&folder)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.path().is_dir())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        for name in names {
            let file = folder.join(&name).join(format!("{name}.json"));
            if file.exists() && !files.contains(&file) {
                files.push(file);
            }
        }
    }
    (files, starts)
}

/// Stops the run with the error, as `main`'s `fail` does.
fn fail(e: String) -> ! {
    eprintln!("FAILED: {e}");
    std::process::exit(1)
}

/// A module's Permission Type records, in directory order (`os.listdir`, as stock).
fn permission_type_files(module_dir: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(module_dir.join("permission_type"))
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter_map(|dir| {
            let leaf = dir.file_name()?.to_string_lossy().into_owned();
            let file = dir.join(format!("{leaf}.json"));
            file.exists().then_some(file)
        })
        .collect()
}

/// Imports Permission Type records the way stock's module walk does: the record, then its
/// on_update. Stock reaches a module's `permission_type` folder first, before the module's
/// DocTypes (`IMPORTABLE_DOCTYPES` order, frappe:frappe/model/sync.py:18-23,192-200).
fn import_permission_types(
    db: &mut Db,
    metas: &HashMap<String, Meta>,
    mut new_name: &mut dyn FnMut() -> String,
    files: Vec<PathBuf>,
) {
    for file in files {
        let doc: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap_or_default())
            .unwrap_or(Value::Null);
        let Some(perm) = doc.get("perm_type").and_then(Value::as_str) else {
            continue;
        };
        let doc_type = doc
            .get("doc_type")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        // import_doc of the record, then its on_update: a Custom Field per target
        // (frappe:frappe/core/doctype/permission_type/permission_type.py:64-111), made by
        // create_custom_field and named, placed and numbered by the Custom Field controller
        // (frappe:frappe/custom/doctype/custom_field/custom_field.py:131-193,305-322).
        let now = db.now();
        let no_columns = |_: &str| Vec::new();
        let mut ctx = Context {
            metas,
            columns: &no_columns,
            now,
            user: "Administrator".into(),
            new_name: &mut new_name,
        };
        let mut rows = records::import_rows(&doc, &mut ctx);
        for target in schema::PERMISSION_TYPE_TARGETS {
            let field = if target == "DocShare" {
                "share_doctype"
            } else {
                "parent"
            };
            // frappe.as_json: indent 1.
            let depends_on = format!(
                "eval:[\n {}\n].includes(doc.{field})",
                serde_json::to_string(&doc_type).unwrap()
            );
            let last = metas
                .get(target)
                .and_then(|m| m.order.last().cloned())
                .unwrap_or_default();
            let idx = metas
                .get(target)
                .map(|m| m.order.len())
                .unwrap_or(0)
                .to_string();
            let name = format!("{target}-{perm}");
            let mut label = perm.replace('_', " ");
            if let Some(first) = label.get(0..1) {
                label = first.to_uppercase() + &label[1..];
            }
            rows.extend(records::new_rows(
                "Custom Field",
                &[
                    ("name", &name),
                    ("dt", target),
                    ("permlevel", "0"),
                    ("fieldtype", "Check"),
                    ("hidden", "0"),
                    ("is_system_generated", "1"),
                    ("fieldname", perm),
                    ("label", &label),
                    ("insert_after", &last),
                    ("idx", &idx),
                    ("depends_on", &depends_on),
                ],
                &mut ctx,
            ));
        }
        for row in &rows {
            db.insert(row).unwrap_or_else(|e| fail(e));
        }
        println!(
            "    rows   Permission Type {perm}, Custom Field x{}",
            rows.len() - 1
        );
        for target in schema::PERMISSION_TYPE_TARGETS {
            if !db
                .columns(&format!("tab{target}"))
                .iter()
                .any(|c| c.name == perm)
            {
                let sql = schema::custom_check_column(target, perm);
                println!("    alter  {sql}");
                db.run(&sql).unwrap_or_else(|e| fail(e));
            }
        }
    }
}

/// The record files of the module walk, in stock's order: each module of `modules.txt`, its
/// record folders in `RECORD_FOLDERS` order, each folder in directory order (as `os.listdir`),
/// then the app-rooted folders (frappe:frappe/model/sync.py:141-153,177-200).
fn record_files(app: &Path, modules: &[String]) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = Vec::new();
    let walk = |folder: PathBuf, files: &mut Vec<PathBuf>| {
        for entry in std::fs::read_dir(&folder).into_iter().flatten().flatten() {
            let dir = entry.path();
            if !dir.is_dir() {
                continue;
            }
            let leaf = entry.file_name().to_string_lossy().into_owned();
            let file = dir.join(format!("{leaf}.json"));
            if file.exists() && !files.contains(&file) {
                files.push(file);
            }
        }
    };
    for module in modules {
        let module_dir = app.join(module.to_lowercase().replace([' ', '-'], "_"));
        for folder in schema::RECORD_FOLDERS {
            walk(module_dir.join(folder), &mut files);
        }
    }
    for folder in schema::APP_ROOTED_FOLDERS {
        walk(app.join(folder), &mut files);
    }
    files
}

/// `import_file_by_path` for one record file (frappe:frappe/modules/import_file.py:124-153), with
/// what the record's controller changes on the way in. The DocType, if it was imported.
pub(crate) fn import_record(
    db: &mut Db,
    metas: &HashMap<String, Meta>,
    new_name: &mut dyn FnMut() -> String,
    file: &Path,
) -> Result<Option<String>, String> {
    let mut doc: Value = serde_json::from_str(&std::fs::read_to_string(file).unwrap_or_default())
        .map_err(|e| format!("{}: {e}", file.display()))?;
    let doctype = doc
        .get("doctype")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    if !metas.contains_key(&doctype) {
        return Err(format!("{}: no DocType {doctype:?}", file.display()));
    }
    let name = doc
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let name = name.as_str();
    if db.exists(&doctype, name) {
        // import_file_by_path (frappe:frappe/modules/import_file.py:124-153): a record whose
        // row is not older than its file is left alone. Otherwise import_doc replaces it.
        let stored: Option<String> = db
            .conn
            .exec_first(
                format!("select cast(`modified` as char) from `tab{doctype}` where `name` = ?"),
                (name,),
            )
            .unwrap_or(None);
        let file_modified = doc.get("modified").and_then(Value::as_str).unwrap_or("");
        if stored.as_deref().is_some_and(|m| file_modified <= m) {
            return Ok(None);
        }
        db.conn
            .exec_drop(
                format!("delete from `tab{doctype}` where `name` = ?"),
                (name,),
            )
            .map_err(|e| e.to_string())?;
        let children: Vec<String> = metas[&doctype]
            .tables
            .iter()
            .map(|(_, c)| c.clone())
            .collect();
        for child in children {
            db.conn
                .exec_drop(
                    format!("delete from `tab{child}` where `parenttype` = ? and `parent` = ?"),
                    (doctype.clone(), name),
                )
                .map_err(|e| e.to_string())?;
        }
    }
    // What the controllers and `Document.insert` change on the way in (controllers.rs).
    match doctype.as_str() {
        "Sidebar" => {
            let types: Vec<(String, Option<String>)> = db
                .conn
                .query("select `name`, `target_doctype` from `tabSidebar Item Type`")
                .map_err(|e| e.to_string())?;
            controllers::prepare_sidebar(&mut doc, &types.into_iter().collect());
        }
        "Workspace" => {
            let markup = controllers::sanitize_workspace(&mut doc);
            if !markup.is_empty() {
                println!(
                    "    note  Workspace {name}: {} string(s) with markup kept as is; \
                     sanitize_html (nh3) is not ported",
                    markup.len()
                );
            }
        }
        _ => {}
    }
    controllers::sync_autoname_field(&mut doc, &metas[&doctype])?;
    let now = db.now();
    let no_columns = |_: &str| Vec::new();
    let mut ctx = Context {
        metas,
        columns: &no_columns,
        now,
        user: "Administrator".into(),
        new_name,
    };
    let rows = records::import_rows(&doc, &mut ctx);
    for row in &rows {
        db.insert(row)?;
    }
    Ok(Some(doctype))
}

/// Statements of Frappe's bootstrap SQL file, comments dropped.
fn bootstrap_statements(app: &Path) -> Vec<String> {
    let text = std::fs::read_to_string(app.join("database/mariadb/framework_mariadb.sql"))
        .expect("framework_mariadb.sql");
    let body: String = text
        .lines()
        .filter(|l| !l.trim_start().starts_with("--"))
        .collect::<Vec<_>>()
        .join("\n");
    body.split(";\n")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.trim_end_matches(';').to_string())
        .collect()
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() < 2 {
        eprintln!("usage: frappe-schema <frappe package folder> <database> [--sql-log FILE] [--python PYTHON --admin-password-file FILE] [--site-path SITE]");
        std::process::exit(2);
    }
    let app = PathBuf::from(&args[0]);
    let database = args[1].clone();
    if !database.starts_with("_rbench_")
        || !database
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_')
    {
        eprintln!("refusing database {database:?}: the name must start with _rbench_ (it is dropped first)");
        std::process::exit(2);
    }
    let log = args
        .iter()
        .position(|a| a == "--sql-log")
        .and_then(|i| args.get(i + 1))
        .map(|p| std::fs::File::create(p).expect("sql log"));
    let opts = OptsBuilder::new()
        .ip_or_hostname(Some(
            std::env::var("DB_HOST").unwrap_or_else(|_| "127.0.0.1".into()),
        ))
        .user(Some("root"))
        .pass(std::env::var("DB_ROOT_PASSWORD").ok());
    let conn = Conn::new(opts).unwrap_or_else(|e| {
        eprintln!("cannot connect to MariaDB: {e}");
        std::process::exit(1)
    });
    let mut db = Db {
        conn,
        database: database.clone(),
        log,
        statements: 0,
        rows: 0,
    };
    let started = Instant::now();

    let add: Option<PathBuf> = args
        .iter()
        .position(|a| a == "--add")
        .and_then(|i| args.get(i + 1))
        .map(PathBuf::from);
    if add.is_some() {
        db.run(&format!("use `{database}`"))
            .unwrap_or_else(|e| fail(e));
        println!("[1-3] keeping database {database}");
    } else {
        println!("[1] database {database}");
        db.run(&format!("drop database if exists `{database}`"))
            .unwrap_or_else(|e| fail(e));
        db.run(&format!(
            "create database `{database}` character set utf8mb4 collate utf8mb4_unicode_ci"
        ))
        .unwrap_or_else(|e| fail(e));
        db.run(&format!("use `{database}`"))
            .unwrap_or_else(|e| fail(e));

        let statements = bootstrap_statements(&app);
        println!("[2] bootstrap SQL: {} statements", statements.len());
        for sql in &statements {
            db.run(sql).unwrap_or_else(|e| fail(e));
        }
        println!("    tables now: {}", db.tables().join(", "));

        println!("[3] fixed tables: __Auth, __global_search, __UserSettings");
        for sql in schema::FIXED_TABLES {
            let skip = sql.starts_with("create table __global_search")
                && db.tables().iter().any(|t| t == "__global_search");
            if !skip {
                db.run(sql).unwrap_or_else(|e| fail(e));
            }
        }
    }

    let (files, module_starts) = doctype_files(&app);
    let mut metas: HashMap<String, Meta> = HashMap::new();
    for file in &files {
        if let Ok(doc) =
            serde_json::from_str::<Value>(&std::fs::read_to_string(file).unwrap_or_default())
        {
            if doc.get("doctype").and_then(Value::as_str) == Some("DocType") {
                metas.insert(
                    doc["name"].as_str().unwrap_or_default().to_string(),
                    Meta::from_json(&doc),
                );
            }
        }
    }
    let module_names: Vec<String> = std::fs::read_to_string(app.join("modules.txt"))
        .unwrap_or_default()
        .lines()
        .map(str::trim)
        .filter(|m| !m.is_empty())
        .map(String::from)
        .collect();
    let mut seed = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos() as u64
        | 1;
    let mut new_name = move || {
        // A 10-character lowercase base-36 name, like stock's child names.
        let mut out = String::new();
        for _ in 0..10 {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            out.push(std::char::from_digit((seed % 36) as u32, 36).unwrap());
        }
        out
    };
    println!(
        "[4] DocType sync: {} files (rows, then table, then module)",
        files.len()
    );
    let mut synced: HashMap<String, String> = HashMap::new();
    let (mut created, mut altered, mut unchanged, mut no_table, mut keys) = (0, 0, 0, 0, 0);
    if add.is_some() {
        let existing: Vec<(String, Option<String>)> = db
            .conn
            .query("select name, autoname from `tabDocType`")
            .unwrap_or_default();
        for (name, autoname) in existing {
            synced.insert(name, autoname.unwrap_or_default());
        }
    }
    let sync_files: Vec<PathBuf> = match &add {
        Some(file) => {
            let doc: Value =
                serde_json::from_str(&std::fs::read_to_string(file).unwrap_or_default())
                    .unwrap_or_else(|e| fail(format!("{}: {e}", file.display())));
            metas.insert(
                doc["name"].as_str().unwrap_or_default().to_string(),
                Meta::from_json(&doc),
            );
            synced.remove(doc["name"].as_str().unwrap_or_default());
            vec![file.clone()]
        }
        None => files.clone(),
    };
    // Each module's walk starts with its Permission Type records (not when one DocType is added).
    let mut next_module = 0;
    let mut ptype_count = 0;
    for (i, file) in sync_files.iter().enumerate() {
        while add.is_none()
            && next_module < module_starts.len()
            && module_starts[next_module].0 <= i
        {
            let ptypes = permission_type_files(&module_starts[next_module].1);
            ptype_count += ptypes.len();
            import_permission_types(&mut db, &metas, &mut new_name, ptypes);
            next_module += 1;
        }
        let Ok(doc) = std::fs::read_to_string(file)
            .map_err(|_| ())
            .and_then(|t| serde_json::from_str::<Value>(&t).map_err(|_| ()))
        else {
            println!("    skip {} (not readable JSON)", file.display());
            continue;
        };
        let Some(dt) = DocType::from_json(&doc) else {
            continue;
        };
        if synced.contains_key(&dt.name) {
            continue;
        }
        // A DocType already in the database (import_file_by_path,
        // frappe:frappe/modules/import_file.py:139-153): an equal migration_hash skips the
        // file; otherwise delete_old_doc removes the row and its child rows (`:240-241`,
        // frappe:frappe/model/delete_doc.py:273-293) and the file is inserted again.
        let file_hash = format!("{:x}", Md5::digest(std::fs::read(file).unwrap_or_default()));
        let has_hash_column = db
            .column_names("tabDocType")
            .iter()
            .any(|c| c == "migration_hash");
        let stored: Option<(Option<String>, Option<String>)> = if has_hash_column {
            db.conn
                .exec_first(
                    "select cast(`modified` as char), `migration_hash` from `tabDocType` where `name` = ?",
                    (dt.name.clone(),),
                )
                .unwrap_or_else(|e| fail(e.to_string()))
        } else {
            None
        };
        let mut db_is_newer = false;
        if let Some((db_modified, stored_hash)) = &stored {
            if stored_hash.as_deref() == Some(file_hash.as_str()) {
                println!("    same   {} (migration_hash unchanged)", dt.name);
                synced.insert(dt.name.clone(), dt.autoname.clone());
                continue;
            }
            // is_db_timestamp_latest (`:125-127`); the fixed-width text compares as time.
            let file_modified = doc.get("modified").and_then(Value::as_str).unwrap_or("");
            db_is_newer = db_modified
                .as_deref()
                .is_some_and(|m| !file_modified.is_empty() && file_modified <= m);
            db.conn
                .exec_drop(
                    "delete from `tabDocType` where `name` = ?",
                    (dt.name.clone(),),
                )
                .unwrap_or_else(|e| fail(e.to_string()));
            let children: Vec<String> = metas
                .get("DocType")
                .map(|m| m.tables.iter().map(|(_, c)| c.clone()).collect())
                .unwrap_or_default();
            for child in children {
                db.conn
                    .exec_drop(
                        format!(
                            "delete from `tab{child}` where `parenttype` = 'DocType' and `parent` = ?"
                        ),
                        (dt.name.clone(),),
                    )
                    .unwrap_or_else(|e| fail(e.to_string()));
            }
            println!("    reload {} (old rows deleted)", dt.name);
        }
        // import_doc: the DocType's rows first, into the columns that exist now.
        let now = db.now();
        let column_cache: HashMap<String, Vec<String>> = records::DOCTYPES_FOR_DOCTYPE
            .iter()
            .map(|t| (t.to_string(), db.column_names(&format!("tab{t}"))))
            .collect();
        let columns = |t: &str| column_cache.get(t).cloned().unwrap_or_default();
        let rows = {
            let mut ctx = Context {
                metas: &metas,
                columns: &columns,
                now,
                user: "Administrator".into(),
                new_name: &mut new_name,
            };
            records::import_rows(&doc, &mut ctx)
        };
        for row in &rows {
            db.insert(row).unwrap_or_else(|e| fail(e));
        }
        if has_hash_column {
            db.conn
                .exec_drop(
                    "update `tabDocType` set `migration_hash` = ? where `name` = ?",
                    (file_hash.clone(), dt.name.clone()),
                )
                .unwrap_or_else(|e| fail(e.to_string()));
        }
        if db_is_newer {
            // The hash changed but the file is not newer: stock stamps the time now (`:174-178`).
            db.conn
                .exec_drop(
                    "update `tabDocType` set `modified` = now(6) where `name` = ?",
                    (dt.name.clone(),),
                )
                .unwrap_or_else(|e| fail(e.to_string()));
        }
        let autonames = synced.clone();
        let uuid_link = move |target: &str| autonames.get(target).is_some_and(|a| a == "UUID");
        if !dt.has_table() {
            no_table += 1;
        } else if !db.tables().contains(&dt.table_name()) {
            for sql in schema::create_table(&dt, &uuid_link) {
                db.run(&sql).unwrap_or_else(|e| fail(e));
            }
            created += 1;
            println!(
                "    create {} ({} columns)",
                dt.table_name(),
                dt.columns.len()
            );
        } else {
            let current = db.columns(&dt.table_name());
            let state = Indexes(db.indexes(&dt.table_name()));
            let alters = schema::alter_table(&dt, &current, &state, &uuid_link);
            if alters.is_empty() {
                unchanged += 1;
                println!("    keep   {}", dt.table_name());
            } else {
                altered += 1;
                for sql in &alters {
                    println!("    alter  {}", sql);
                    db.run(sql).unwrap_or_else(|e| fail(e));
                }
            }
        }
        synced.insert(dt.name.clone(), dt.autoname.clone());
        // make_module_and_roles (frappe:frappe/core/doctype/doctype/doctype.py:2092-2124): the
        // module's row, once its table exists.
        let module = doc
            .get("module")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        if !module.is_empty()
            && db.tables().iter().any(|t| t == "tabModule Def")
            && !db.exists("Module Def", &module)
        {
            db.insert_module(&metas, &module, &mut new_name)
                .unwrap_or_else(|e| fail(e));
            println!("    module {module}");
        }
        // ...and a Role for each role in its permissions and each automatic role, once Role's
        // table exists (`:2122-2130`): `new_doc("Role")`, so with Role's defaults, then Role's
        // validate, which takes desk access from Guest (frappe:frappe/core/doctype/role/role.py:59-62).
        if db.tables().iter().any(|t| t == "tabRole") {
            let mut roles: Vec<String> = doc
                .get("permissions")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|p| p.get("role").and_then(Value::as_str).map(String::from))
                .collect();
            roles.extend(schema::AUTOMATIC_ROLES.iter().map(|r| r.to_string()));
            roles.dedup();
            let mut made = Vec::new();
            for role in roles {
                if made.contains(&role) || db.exists("Role", &role) {
                    continue;
                }
                let now = db.now();
                let no_columns = |_: &str| Vec::new();
                let mut ctx = Context {
                    metas: &metas,
                    columns: &no_columns,
                    now,
                    user: "Administrator".into(),
                    new_name: &mut new_name,
                };
                let desk_access = if role == "Guest" { "0" } else { "1" };
                let rows = records::new_doc_rows(
                    "Role",
                    &[
                        ("name", &role),
                        ("role_name", &role),
                        ("desk_access", desk_access),
                    ],
                    &mut ctx,
                )
                .unwrap_or_else(|e| fail(e));
                for row in &rows {
                    db.insert(row).unwrap_or_else(|e| fail(e));
                }
                made.push(role);
            }
            if !made.is_empty() {
                println!("    roles  {}", made.join(", "));
            }
        }
        if dt.has_table() {
            let table = dt.table_name();
            if dt.name == "Automation Trigger Queue" {
                if !db.columns(&table).iter().any(|c| c.name == "dedup_key") {
                    db.run(schema::TRIGGER_QUEUE_DEDUP[0])
                        .unwrap_or_else(|e| fail(e));
                }
                if !db.has_index(&table, "unique_dedup_key") {
                    db.run(schema::TRIGGER_QUEUE_DEDUP[1])
                        .unwrap_or_else(|e| fail(e));
                }
                println!("    key    {table}: dedup_key, unique_dedup_key");
            }
            for (doctype, key, name, columns) in schema::DOCTYPE_UPDATE_KEYS
                .iter()
                .filter(|k| k.0 == dt.name)
            {
                let name = name.map(str::to_string).unwrap_or_else(|| match key {
                    Key::Index => schema::index_name(columns),
                    Key::Unique => schema::unique_name(columns),
                });
                let exists = match key {
                    Key::Index => db.has_index(&table, &name),
                    Key::Unique => db.has_unique_constraint(&table, &name),
                };
                if !exists {
                    db.run(&schema::key_sql(doctype, *key, &name, columns))
                        .unwrap_or_else(|e| fail(e));
                    keys += 1;
                    println!("    key    {table}: {name}({})", columns.join(", "));
                }
            }
        }
    }
    while add.is_none() && next_module < module_starts.len() {
        let ptypes = permission_type_files(&module_starts[next_module].1);
        ptype_count += ptypes.len();
        import_permission_types(&mut db, &metas, &mut new_name, ptypes);
        next_module += 1;
    }
    println!("[5] Permission Type records: {ptype_count}, each at the start of its module's walk");
    // The records `sync_for` imports from the module folders (Page, Report, Workspace, ...) and,
    // at the top of the app, the Dock and Sidebar files (frappe:frappe/model/sync.py:136-218).
    // Stock interleaves them with the DocTypes, module by module; their rows do not depend on
    // when they are written, apart from install times, so they are written here, in that order.
    let record_files = if add.is_some() {
        Vec::new()
    } else {
        record_files(&app, &module_names)
    };
    println!("[5b] records from module folders: {}", record_files.len());
    let mut imported: Vec<(String, usize)> = Vec::new();
    for file in record_files {
        let imported_doctype =
            import_record(&mut db, &metas, &mut new_name, &file).unwrap_or_else(|e| fail(e));
        if let Some(doctype) = imported_doctype {
            match imported.iter_mut().find(|(d, _)| *d == doctype) {
                Some((_, n)) => *n += 1,
                None => imported.push((doctype, 1)),
            }
        }
    }
    for (doctype, n) in &imported {
        println!("    import {doctype} x{n}");
    }
    // add_module_defs("frappe") after the sync (frappe:frappe/installer.py:352-366,807-817).
    for module in module_names.iter().filter(|_| add.is_none()) {
        if !db.exists("Module Def", module) {
            db.insert_module(&metas, module, &mut new_name)
                .unwrap_or_else(|e| fail(e));
            println!("    module {module} (add_module_defs)");
        }
    }
    // init_singles, after add_module_defs (frappe:frappe/installer.py:606-616,631-645).
    if add.is_none() {
        init_singles(&mut db, &metas, &mut new_name).unwrap_or_else(|e| fail(e));
    }
    // What only Python can evaluate (decision 0003): the hooks, the version, Flow's tools and
    // skills. A full run needs the bench's Python.
    let flag = |name: &str| {
        args.iter()
            .position(|a| a == name)
            .and_then(|i| args.get(i + 1))
            .cloned()
            .unwrap_or_else(|| fail(format!("installing Frappe needs {name}")))
    };
    let site_path: Option<PathBuf> = args
        .iter()
        .position(|a| a == "--site-path")
        .and_then(|i| args.get(i + 1))
        .map(PathBuf::from);
    if let Some(site) = &site_path {
        if !site.join("site_config.json").exists() {
            fail(format!(
                "{}: no site_config.json (create the site with frappe-new-site)",
                site.display()
            ));
        }
    }
    let inputs = if add.is_none() {
        install_inputs(&flag("--python"), &app).unwrap_or_else(|e| fail(e))
    } else {
        Value::Null
    };
    // add_to_installed_apps and Portal Settings.sync_menu (frappe:frappe/installer.py:368-371).
    if add.is_none() {
        let mut install = app_install::Install {
            db: &mut db,
            metas: &metas,
            new_name: &mut new_name,
            app: &app,
            app_name: "frappe",
            inputs: &inputs,
            site_path: site_path.as_deref(),
            written: Vec::new(),
        };
        install.add_to_installed_apps().unwrap_or_else(|e| fail(e));
        install.sync_portal_menu().unwrap_or_else(|e| fail(e));
        let summary: Vec<String> = install
            .written
            .iter()
            .map(|(d, n)| format!("{d} x{n}"))
            .collect();
        println!("    apps   {}", summary.join(", "));
    }
    // after_install (BOT-04 piece 4): needs the hooks, which Python evaluates (decision 0003), and
    // the Administrator password, read from a file so it is never on a command line.
    if add.is_none() {
        let password_file = flag("--admin-password-file");
        let password = std::fs::read_to_string(&password_file)
            .map(|s| s.trim_end_matches(['\n', '\r']).to_string())
            .unwrap_or_else(|e| fail(format!("{password_file}: {e}")));
        if password.is_empty() {
            fail(format!("{password_file} is empty"));
        }
        let users = after_install::Inputs {
            hooks: &inputs["hooks"],
            admin_password: &password,
        };
        after_install::after_install(&mut db, &metas, &app, &mut new_name, &users)
            .unwrap_or_else(|e| fail(e));
        // The other after_install hooks: Flow's role, tools and skills (BOT-04 piece 5).
        let mut install = app_install::Install {
            db: &mut db,
            metas: &metas,
            new_name: &mut new_name,
            app: &app,
            app_name: "frappe",
            inputs: &inputs,
            site_path: site_path.as_deref(),
            written: Vec::new(),
        };
        install.flow_after_install().unwrap_or_else(|e| fail(e));
        let summary: Vec<String> = install
            .written
            .iter()
            .map(|(d, n)| format!("{d} x{n}"))
            .collect();
        println!("    flow   {}", summary.join(", "));
    }
    // after_install's geo data and languages, then set_all_patches_as_completed (BOT-04 piece 2).
    if add.is_none() {
        install_data(&mut db, &metas, &app, &mut new_name).unwrap_or_else(|e| fail(e));
    }
    // after_app_install, sync_jobs, fixtures, customizations, dashboards (frappe:frappe/installer.py:
    // 379-388), then _new_site's toggle_scheduler (`:115`) (BOT-04 piece 5).
    if add.is_none() {
        let mut install = app_install::Install {
            db: &mut db,
            metas: &metas,
            new_name: &mut new_name,
            app: &app,
            app_name: "frappe",
            inputs: &inputs,
            site_path: site_path.as_deref(),
            written: Vec::new(),
        };
        install.after_app_install().unwrap_or_else(|e| fail(e));
        install.sync_jobs().unwrap_or_else(|e| fail(e));
        install
            .fixtures_and_customizations(&module_names)
            .unwrap_or_else(|e| fail(e));
        install
            .sync_dashboards(&module_names)
            .unwrap_or_else(|e| fail(e));
        install.toggle_scheduler().unwrap_or_else(|e| fail(e));
        let summary: Vec<String> = install
            .written
            .iter()
            .map(|(d, n)| format!("{d} x{n}"))
            .collect();
        println!("    tail   {}", summary.join(", "));
    }
    let tables = db.tables().len();
    println!(
        "[6] done in {:.1}s: {created} created, {altered} altered, {unchanged} unchanged, {no_table} without a table, {keys} keys; {tables} tables; {} statements, {} rows",
        started.elapsed().as_secs_f64(),
        db.statements,
        db.rows
    );
}

pub(crate) fn new_ctx<'a>(
    db: &mut Db,
    metas: &'a HashMap<String, Meta>,
    columns: &'a dyn Fn(&str) -> Vec<String>,
    new_name: &'a mut dyn FnMut() -> String,
) -> Context<'a> {
    Context {
        metas,
        columns,
        now: db.now(),
        user: "Administrator".into(),
        new_name,
    }
}

/// The records `after_install` loads from Frappe's data files, and the Patch Log rows
/// `install_app` writes once the app is in (frappe:frappe/installer.py:620-628).
fn install_data(
    db: &mut Db,
    metas: &HashMap<String, Meta>,
    app: &Path,
    new_name: &mut dyn FnMut() -> String,
) -> Result<(), String> {
    let no_columns = |_: &str| Vec::new();
    let read = |path: PathBuf| {
        std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))
    };

    // import_country_and_currency (frappe:frappe/geo/doctype/country/country.py:40-90): one
    // Country per entry of country_info.json and one Currency per currency not seen before, in
    // file order, through bulk_insert, which runs no hooks and no defaults
    // (frappe:frappe/model/document.py:3772-3833); `insert ignore` skips one already there.
    let geo: Value = serde_json::from_str(&read(app.join("geo/country_info.json"))?)
        .map_err(|e| format!("country_info.json: {e}"))?;
    let geo = geo
        .as_object()
        .ok_or("country_info.json is not an object")?;
    let text = |v: &Value, key: &str| -> Option<String> { v.get(key).and_then(records::scalar) };
    let (mut countries, mut currencies) = (0, 0);
    let mut seen: Vec<String> = Vec::new();
    for (name, country) in geo {
        let zones: Vec<&str> = country
            .get("timezones")
            .and_then(Value::as_array)
            .map(|z| z.iter().filter_map(Value::as_str).collect())
            .unwrap_or_default();
        let zones = zones.join("\n");
        let date_format = text(country, "date_format").filter(|s| !s.is_empty());
        let time_format = text(country, "time_format").filter(|s| !s.is_empty());
        let code = text(country, "code");
        let mut values: Vec<(&str, &str)> = vec![
            ("name", name),
            ("country_name", name),
            (
                "date_format",
                date_format.as_deref().unwrap_or("dd-mm-yyyy"),
            ),
            ("time_format", time_format.as_deref().unwrap_or("HH:mm:ss")),
            ("time_zones", &zones),
        ];
        if let Some(code) = &code {
            values.push(("code", code));
        }
        if !db.exists("Country", name) {
            let mut ctx = new_ctx(db, metas, &no_columns, new_name);
            for row in records::new_rows("Country", &values, &mut ctx) {
                db.insert(&row)?;
            }
            countries += 1;
        }
        let Some(currency) = text(country, "currency").filter(|s| !s.is_empty()) else {
            continue;
        };
        if seen.contains(&currency) {
            continue;
        }
        seen.push(currency.clone());
        let fields = [
            ("fraction", "currency_fraction"),
            ("symbol", "currency_symbol"),
            ("fraction_units", "currency_fraction_units"),
            (
                "smallest_currency_fraction_value",
                "smallest_currency_fraction_value",
            ),
            ("number_format", "number_format"),
        ];
        let given: Vec<(&str, String)> = fields
            .iter()
            .filter_map(|(field, key)| text(country, key).map(|v| (*field, v)))
            .collect();
        let mut values: Vec<(&str, &str)> = vec![("name", &currency), ("currency_name", &currency)];
        values.extend(given.iter().map(|(f, v)| (*f, v.as_str())));
        if !db.exists("Currency", &currency) {
            let mut ctx = new_ctx(db, metas, &no_columns, new_name);
            for row in records::new_rows("Currency", &values, &mut ctx) {
                db.insert(&row)?;
            }
            currencies += 1;
        }
    }
    // enable_default_currencies (frappe:frappe/geo/doctype/currency/currency.py:7,46-47):
    // set_value, which also stamps modified and modified_by.
    let enabled = [
        "INR", "USD", "GBP", "EUR", "AED", "AUD", "JPY", "CNY", "CHF",
    ];
    let now = db.now();
    db.conn
        .exec_drop(
            format!(
                "update `tabCurrency` set `enabled` = 1, `modified` = ?, `modified_by` = 'Administrator' \
                 where `name` in ({})",
                vec!["?"; enabled.len()].join(", ")
            ),
            std::iter::once(now.clone())
                .chain(enabled.iter().map(|s| s.to_string()))
                .collect::<Vec<_>>(),
        )
        .map_err(|e| e.to_string())?;
    db.statements += 1;
    println!("    data   Country x{countries}, Currency x{currencies} (country_info.json)");

    // sync_languages (frappe:frappe/core/doctype/language/language.py:85-95): new_doc, update
    // with the CSV row, insert. Language.validate checks the code (:48-49,75-80); on_update
    // only touches the defaults of users with that language, and there are none yet.
    let csv = read(app.join("geo/languages.csv"))?;
    let mut lines = csv.lines();
    let header: Vec<&str> = lines.next().unwrap_or("").split(',').collect();
    if header != ["language_code", "language_name", "enabled"] {
        return Err(format!("languages.csv: unexpected header {header:?}"));
    }
    let mut languages = 0;
    for line in lines.filter(|l| !l.is_empty()) {
        let cells: Vec<&str> = line.split(',').collect();
        if cells.len() != 3 || line.contains('"') {
            return Err(format!(
                "languages.csv: quoted or odd row not supported: {line:?}"
            ));
        }
        let (code, name, enabled) = (cells[0], cells[1], cells[2]);
        let valid = {
            // ^[a-zA-Z]+[-_]*[a-zA-Z]+$
            let b = code.as_bytes();
            let lead = b.iter().take_while(|c| c.is_ascii_alphabetic()).count();
            let mid = b[lead..]
                .iter()
                .take_while(|c| matches!(c, b'-' | b'_'))
                .count();
            let tail = &b[lead + mid..];
            let ok_tail = !tail.is_empty() && tail.iter().all(u8::is_ascii_alphabetic);
            lead >= 1 && (ok_tail || (mid == 0 && lead >= 2))
        };
        if !valid {
            return Err(format!("Language Code {code:?} fails Language.validate"));
        }
        if db.exists("Language", code) {
            continue;
        }
        let mut ctx = new_ctx(db, metas, &no_columns, new_name);
        let rows = records::new_doc_rows(
            "Language",
            &[
                ("name", code),
                ("language_code", code),
                ("language_name", name),
                ("enabled", enabled),
            ],
            &mut ctx,
        )?;
        for row in &rows {
            db.insert(row)?;
        }
        languages += 1;
    }
    println!("    data   Language x{languages} (languages.csv)");

    // set_all_patches_as_completed: every patch of the app, pre_model_sync then
    // post_model_sync (frappe:frappe/modules/patch_handler.py:112-153), one Patch Log each.
    let patches = patch_lines(&read(app.join("patches.txt"))?)?;
    let logged: Vec<String> = db
        .conn
        .query("select `patch` from `tabPatch Log`")
        .map_err(|e| e.to_string())?;
    let mut written = 0;
    for patch in &patches {
        if logged.contains(patch) {
            continue;
        }
        let mut ctx = new_ctx(db, metas, &no_columns, new_name);
        let name = (ctx.new_name)();
        let rows =
            records::new_doc_rows("Patch Log", &[("name", &name), ("patch", patch)], &mut ctx)?;
        for row in &rows {
            db.insert(row)?;
        }
        written += 1;
    }
    println!("    patch  Patch Log x{written} (patches.txt)");
    Ok(())
}

/// `parse_as_configfile` for a patches.txt with sections: `ConfigParser(allow_no_value=True,
/// delimiters="\n")`, keys as written. Only the shapes Frappe's file uses are accepted: full-line
/// `#` or `;` comments, blank lines and one patch per line. A continuation line, a duplicate
/// or a file without sections fails rather than being read differently from stock.
fn patch_lines(text: &str) -> Result<Vec<String>, String> {
    let mut sections: Vec<(String, Vec<String>)> = Vec::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with(';') {
            continue;
        }
        if line.starts_with([' ', '\t']) {
            return Err(format!(
                "patches.txt: continuation line not supported: {line:?}"
            ));
        }
        if let Some(name) = trimmed.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
            sections.push((name.to_string(), Vec::new()));
            continue;
        }
        let Some((_, patches)) = sections.last_mut() else {
            return Err("patches.txt has no sections; the old format is not ported".into());
        };
        if patches.iter().any(|p| p == trimmed) {
            return Err(format!("patches.txt: duplicate patch {trimmed:?}"));
        }
        patches.push(trimmed.to_string());
    }
    let mut out = Vec::new();
    for wanted in ["pre_model_sync", "post_model_sync"] {
        let (_, patches) = sections
            .iter()
            .find(|(name, _)| name == wanted)
            .ok_or_else(|| format!("patches.txt: no [{wanted}] section"))?;
        out.extend(patches.iter().cloned());
    }
    Ok(out)
}

/// `init_singles` (frappe:frappe/installer.py:631-645): every Single DocType with no stored values
/// is made with `new_doc` and saved, with `ignore_mandatory` and `ignore_validate`. Saving a new
/// Single is an insert (frappe:frappe/model/document.py:677-766): `update_single` stores its
/// values, then `on_update` runs. Of the Single controllers in Frappe, only these write rows here:
///
/// - System Settings stores each set field as a `__default` default (`set_defaults`,
///   frappe:frappe/core/doctype/system_settings/system_settings.py:220-235); `has_value_changed`
///   is true for every field of a new record (frappe:frappe/model/document.py:941-948).
/// - Customize Form deletes its own values and every Customize Form Field
///   (frappe:frappe/custom/doctype/customize_form/customize_form.py:101-103).
///
/// The other `on_update` methods clear caches or act on a changed value that a new Single does
/// not have; Domain Settings acts on the `domains` hook, which Frappe does not set
/// (frappe:frappe/core/doctype/domain_settings/domain_settings.py:32-73). Virtual Singles store
/// nothing (`update_single`, frappe:frappe/model/document.py:1024-1025).
fn init_singles(
    db: &mut Db,
    metas: &HashMap<String, Meta>,
    new_name: &mut dyn FnMut() -> String,
) -> Result<(), String> {
    let no_columns = |_: &str| Vec::new();
    let mut singles: Vec<&String> = metas
        .iter()
        .filter(|(_, m)| m.issingle)
        .map(|(n, _)| n)
        .collect();
    singles.sort();
    let (mut saved, mut stored, mut defaults) = (0, 0, 0);
    let mut virtual_ = Vec::new();
    for name in singles {
        let meta = &metas[name];
        let has: Option<i64> = db
            .conn
            .exec_first(
                "select count(*) from `tabSingles` where `doctype` = ?",
                (name,),
            )
            .map_err(|e| e.to_string())?;
        if has.unwrap_or(0) > 0 {
            continue;
        }
        saved += 1;
        if meta.is_virtual {
            virtual_.push(name.clone());
            continue;
        }
        let values = records::new_doc_values(meta, &[])?;
        let pairs: Vec<(&str, &str)> = values
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_str()))
            .collect();
        let ctx = new_ctx(db, metas, &no_columns, new_name);
        let mut rows = records::single_values(meta, &pairs, &ctx);
        drop(ctx);
        // Virtual fields are stored too, as the controller computes them.
        for field in &meta.virtual_fields {
            match (name.as_str(), field.as_str()) {
                ("Security Settings", "security_txt") => {
                    rows.push((field.clone(), Some(security_txt(db)?)));
                }
                _ => {
                    return Err(format!(
                        "{name}.{field} is a virtual field; computing it is not ported"
                    ))
                }
            }
        }
        db.conn
            .exec_drop("delete from `tabSingles` where `doctype` = ?", (name,))
            .map_err(|e| e.to_string())?;
        db.statements += 1;
        for (field, value) in &rows {
            // MySQLdb sends a Python float as a literal such as `0.0e0`, and MariaDB stores the
            // double in the text column in its own form (`0`): sending a double does the same.
            let fieldtype = meta.fields.get(field).map(|f| f.0.as_str()).unwrap_or("");
            let value = match value.as_deref().map(str::parse::<f64>) {
                Some(Ok(f)) if records::FLOAT_LIKE.contains(&fieldtype) => mysql::Value::Double(f),
                _ => value.clone().into(),
            };
            db.conn
                .exec_drop(
                    "insert into `tabSingles` (doctype, field, value) values (?, ?, ?)",
                    (name, field, value),
                )
                .map_err(|e| e.to_string())?;
            db.statements += 1;
            db.rows += 1;
        }
        stored += 1;
        match name.as_str() {
            "System Settings" => {
                for field in &meta.order {
                    let fieldtype = meta.fields.get(field).map(|f| f.0.as_str()).unwrap_or("");
                    if schema::NO_VALUE_FIELDS.contains(&fieldtype) {
                        continue;
                    }
                    let Some((_, value)) = values.iter().find(|(k, _)| k == field) else {
                        continue;
                    };
                    defaults += set_default(db, metas, new_name, field, value, "__default")?;
                }
            }
            "Customize Form" => {
                db.conn
                    .exec_drop(
                        "delete from `tabSingles` where `doctype` = 'Customize Form'",
                        (),
                    )
                    .map_err(|e| e.to_string())?;
                db.conn
                    .exec_drop("delete from `tabCustomize Form Field`", ())
                    .map_err(|e| e.to_string())?;
                db.statements += 2;
                stored -= 1;
            }
            _ => {}
        }
    }
    println!(
        "    single {saved} saved, {stored} stored, virtual {}; {defaults} System Settings defaults",
        virtual_.join(", ")
    );
    Ok(())
}

/// `frappe.defaults.set_default` (frappe:frappe/defaults.py:153-197): a value equal to the stored
/// one is left alone, a different one replaced, and a new one added with `add_default`, a
/// DefaultValue inserted as a document. Returns the number of rows written.
pub(crate) fn set_default(
    db: &mut Db,
    metas: &HashMap<String, Meta>,
    new_name: &mut dyn FnMut() -> String,
    key: &str,
    value: &str,
    parent: &str,
) -> Result<usize, String> {
    let current: Vec<Option<String>> = db
        .conn
        .exec(
            "select `defvalue` from `tabDefaultValue` where `defkey` = ? and `parent` = ?",
            (key, parent),
        )
        .map_err(|e| e.to_string())?;
    if let Some(stored) = current.first() {
        if stored.as_deref().unwrap_or("") == value {
            return Ok(0);
        }
        db.conn
            .exec_drop(
                "delete from `tabDefaultValue` where `defkey` = ? and `parent` = ?",
                (key, parent),
            )
            .map_err(|e| e.to_string())?;
        db.statements += 1;
    }
    let no_columns = |_: &str| Vec::new();
    let mut ctx = new_ctx(db, metas, &no_columns, new_name);
    let name = (ctx.new_name)();
    let rows = records::new_doc_rows(
        "DefaultValue",
        &[
            ("name", &name),
            ("parent", parent),
            ("parenttype", "__default"),
            ("parentfield", "system_defaults"),
            ("defkey", key),
            ("defvalue", value),
        ],
        &mut ctx,
    )?;
    for row in &rows {
        db.insert(row)?;
    }
    Ok(rows.len())
}

/// `SecuritySettings.security_txt` for a new record, which has no policy, contacts, languages or
/// expiry of its own (frappe:frappe/core/doctype/security_settings/security_settings.py:41-81):
/// the default sections, expiring one year from now in the system time zone, given in UTC.
/// `get_system_timezone` falls back to Asia/Kolkata when System Settings has no time zone
/// (frappe:frappe/utils/data.py:389-391); Kolkata is UTC+05:30 with no daylight saving, so the
/// year is added on its wall clock with a fixed offset. MariaDB's `interval 1 year` moves 29
/// February to 28 February, as `add_years` (relativedelta) does.
fn security_txt(db: &mut Db) -> Result<String, String> {
    let zone: Option<String> = db
        .conn
        .query_first(
            "select `value` from `tabSingles` where `doctype` = 'System Settings' and `field` = 'time_zone'",
        )
        .map_err(|e| e.to_string())?;
    if let Some(zone) = zone.filter(|z| !z.is_empty() && z != "Asia/Kolkata") {
        return Err(format!("security_txt: time zone {zone} is not ported"));
    }
    let expires: Option<String> = db
        .conn
        .query_first(
            "select date_format(utc_timestamp() + interval 330 minute + interval 1 year \
             - interval 330 minute, '%Y-%m-%dT%H:%i:%sZ')",
        )
        .map_err(|e| e.to_string())?;
    let expires = expires.ok_or("security_txt: no time from the database")?;
    Ok(format!(
        "# Read our security policy before reporting an issue\nPolicy: https://frappe.io/security\n\n\
         # Our security address\nContact: https://security.frappe.io\n\n\
         # We prefer talking in\nPreferred-Languages: en\n\n\
         Expires: {expires}\n"
    ))
}

/// What installing the app needs that only Python can evaluate, from `install_inputs.py` run
/// with the bench's Python (decision 0003).
fn install_inputs(python: &str, app: &Path) -> Result<Value, String> {
    let apps_dir = app
        .parent()
        .and_then(Path::parent)
        .ok_or("the app folder has no apps folder")?;
    let name = app
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or("the app folder has no name")?;
    let out = std::process::Command::new(python)
        .args(["-I", "-c", include_str!("frappe_schema/install_inputs.py")])
        .arg(apps_dir)
        .arg(name)
        .current_dir(std::env::temp_dir())
        .output()
        .map_err(|e| format!("{python}: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "install_inputs.py failed: {}",
            String::from_utf8_lossy(&out.stderr)
                .lines()
                .last()
                .unwrap_or("")
        ));
    }
    let text = String::from_utf8_lossy(&out.stdout);
    serde_json::from_str(text.lines().last().unwrap_or(""))
        .map_err(|e| format!("install_inputs.py output: {e}"))
}
