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

struct Db {
    conn: Conn,
    database: String,
    log: Option<std::fs::File>,
    statements: usize,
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

    fn insert(&mut self, row: &Row) -> Result<(), String> {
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

    fn exists(&mut self, doctype: &str, name: &str) -> bool {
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

/// DocType JSON files in install order: `before_install`'s reloads, then `sync_for("frappe")`'s fixed first list, then each module of
/// `modules.txt` in order, its `doctype/*/` folders by name (stock uses `os.listdir` order).
fn doctype_files(app: &Path) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = Vec::new();
    for p in schema::BEFORE_INSTALL_DOCTYPES
        .iter()
        .chain(schema::FIRST_DOCTYPES)
    {
        let leaf = p.rsplit('/').next().unwrap();
        let file = app.join(p).join(format!("{leaf}.json"));
        if !files.contains(&file) {
            files.push(file);
        }
    }
    let modules = std::fs::read_to_string(app.join("modules.txt")).unwrap_or_default();
    for module in modules.lines().map(str::trim).filter(|m| !m.is_empty()) {
        let folder = app
            .join(module.to_lowercase().replace([' ', '-'], "_"))
            .join("doctype");
        let mut names: Vec<String> = std::fs::read_dir(&folder)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.path().is_dir())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        for name in names {
            let file = folder.join(&name).join(format!("{name}.json"));
            if file.exists() && !files.contains(&file) {
                files.push(file);
            }
        }
    }
    files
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
        eprintln!("usage: frappe-schema <frappe package folder> <database> [--sql-log FILE]");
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
    let fail = |e: String| -> ! {
        eprintln!("FAILED: {e}");
        std::process::exit(1)
    };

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

    let files = doctype_files(&app);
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
    for file in &sync_files {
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
    // Frappe's Permission Type records, imported in the module walk after the DocTypes.
    let mut ptypes: Vec<PathBuf> = Vec::new();
    let skip_frappe_records = add.is_some();
    let modules = std::fs::read_to_string(app.join("modules.txt")).unwrap_or_default();
    for module in modules
        .lines()
        .map(str::trim)
        .filter(|m| !m.is_empty() && !skip_frappe_records)
    {
        let folder = app
            .join(module.to_lowercase().replace([' ', '-'], "_"))
            .join("permission_type");
        let mut names: Vec<PathBuf> = std::fs::read_dir(&folder)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .collect();
        names.sort();
        for dir in names {
            let leaf = dir.file_name().unwrap().to_string_lossy().into_owned();
            let file = dir.join(format!("{leaf}.json"));
            if file.exists() {
                ptypes.push(file);
            }
        }
    }
    println!("[5] Permission Type records: {}", ptypes.len());
    for file in ptypes {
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
            metas: &metas,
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
        let mut doc: Value =
            serde_json::from_str(&std::fs::read_to_string(&file).unwrap_or_default())
                .unwrap_or_else(|e| fail(format!("{}: {e}", file.display())));
        let doctype = doc
            .get("doctype")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        if !metas.contains_key(&doctype) {
            fail(format!("{}: no DocType {doctype:?}", file.display()));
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
                continue;
            }
            db.conn
                .exec_drop(
                    format!("delete from `tab{doctype}` where `name` = ?"),
                    (name,),
                )
                .unwrap_or_else(|e| fail(e.to_string()));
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
                    .unwrap_or_else(|e| fail(e.to_string()));
            }
        }
        // What the controllers and `Document.insert` change on the way in (controllers.rs).
        match doctype.as_str() {
            "Sidebar" => {
                let types: Vec<(String, Option<String>)> = db
                    .conn
                    .query("select `name`, `target_doctype` from `tabSidebar Item Type`")
                    .unwrap_or_else(|e| fail(e.to_string()));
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
        controllers::sync_autoname_field(&mut doc, &metas[&doctype]).unwrap_or_else(|e| fail(e));
        let now = db.now();
        let no_columns = |_: &str| Vec::new();
        let mut ctx = Context {
            metas: &metas,
            columns: &no_columns,
            now,
            user: "Administrator".into(),
            new_name: &mut new_name,
        };
        let rows = records::import_rows(&doc, &mut ctx);
        for row in &rows {
            db.insert(row).unwrap_or_else(|e| fail(e));
        }
        match imported.iter_mut().find(|(d, _)| *d == doctype) {
            Some((_, n)) => *n += 1,
            None => imported.push((doctype, 1)),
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
    let tables = db.tables().len();
    println!(
        "[6] done in {:.1}s: {created} created, {altered} altered, {unchanged} unchanged, {no_table} without a table, {keys} keys; {tables} tables; {} statements, {} rows",
        started.elapsed().as_secs_f64(),
        db.statements,
        db.rows
    );
}
