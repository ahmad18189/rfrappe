//! Build Frappe's core schema on an empty database, in Rust, the way a fresh install does (M4, BOT-02).
//!
//!     frappe-schema <frappe package folder> <database> [--sql-log FILE]
//!
//! Steps, in stock's order (`frappe:frappe/installer.py:166-182`, `frappe:frappe/model/sync.py:75-176`):
//! create the database, run Frappe's bootstrap SQL file, create the three fixed tables, then
//! for every DocType create or alter its table and add its controller's keys. Each step is
//! printed as it runs; with --sql-log every statement is written to FILE.
//!
//! Root login from $DB_HOST and $DB_ROOT_PASSWORD. The database name must start with
//! `_rbench_`, and an existing one of that name is dropped first: this is a test tool.

use frappe_core::schema::{self, CurrentColumn, DocType, Key, TableState};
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

/// DocType JSON files in `sync_for("frappe")` order: the fixed first list, then each module of
/// `modules.txt` in order, its `doctype/*/` folders by name (stock uses `os.listdir` order).
fn doctype_files(app: &Path) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = schema::FIRST_DOCTYPES
        .iter()
        .map(|p| {
            let leaf = p.rsplit('/').next().unwrap();
            app.join(p).join(format!("{leaf}.json"))
        })
        .collect();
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
    };
    let started = Instant::now();
    let fail = |e: String| -> ! {
        eprintln!("FAILED: {e}");
        std::process::exit(1)
    };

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

    let files = doctype_files(&app);
    println!("[4] DocType sync: {} files", files.len());
    let mut synced: HashMap<String, String> = HashMap::new();
    let (mut created, mut altered, mut unchanged, mut no_table, mut keys) = (0, 0, 0, 0, 0);
    for file in &files {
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
    let modules = std::fs::read_to_string(app.join("modules.txt")).unwrap_or_default();
    for module in modules.lines().map(str::trim).filter(|m| !m.is_empty()) {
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
    let tables = db.tables().len();
    println!(
        "[6] done in {:.1}s: {created} created, {altered} altered, {unchanged} unchanged, {no_table} without a table, {keys} keys; {tables} tables; {} statements",
        started.elapsed().as_secs_f64(),
        db.statements
    );
}
