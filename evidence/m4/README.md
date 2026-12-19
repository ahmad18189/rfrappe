# M4.1: Frappe's core schema built in Rust

Part of M4 (empty site, G1 exit). Requirement: BOT-02, first half ("Record the first schema
operations on an empty database"). The process, step by step with real output, is in
[STEPS.md](STEPS.md).

## Result

On an empty MariaDB 11.8 database, the Rust tool `frappe-schema` builds Frappe 16.66.0's
schema. The result is the same as a fresh stock install: **293 of 293 tables identical, 0
differences.** Two stock installs also give the same schema, so the reference is stable.

| | Stock `bench new-site` | Rust `frappe-schema` |
| --- | --- | --- |
| Tables | 293 | 293 |
| Columns | 5,415 | 5,415 |
| Indexes | 782 | 782 |
| Sequences | 2 | 2 (same settings) |
| Differences against stock | 0 (second install) | 0 |

What was compared: engine, row format and collation per table; position, type, nullability,
default, extra, collation and generation expression per column; name, uniqueness, type,
columns and prefix lengths per index; the settings of each sequence. Planted differences of
each kind are caught.

## How the Rust side does it

- `crates/frappe-core/src/schema.rs`, pure: a DocType definition in, SQL out. It ports stock's
  type map, column rules, CREATE TABLE, the ALTER of an existing table and `field_order`
  ordering. The keys Frappe's controllers add after a sync are held as data, each with its
  `repo:path:line`; under D8 those controllers are rebuilt in Rust.
- `crates/frappe-core/src/bin/frappe-schema.rs` runs stock's order:
  1. the database;
  2. Frappe's own bootstrap SQL file, reused as is;
  3. three fixed tables;
  4. the 333 DocType files, in `sync_for` order;
  5. the Permission Type records.

  It uses a native MariaDB client, the `mysql` crate. That crate sits behind the `db` feature,
  so the Python extension carries no driver.

Run it:

    cargo build -p frappe-core --features db --bin frappe-schema
    frappe-schema <bench>/apps/frappe/frappe _rbench_m4 --sql-log rust.sql
    tools/schema-dump _rbench_m4 rust.json
    tools/schema-dump --compare stock.json rust.json

## Files

- [STEPS.md](STEPS.md): each step with its command and output.
- [run.log](run.log): the final run, one line per DocType.
- [rust-statements.sql.gz](rust-statements.sql.gz): every statement the Rust side ran, in order.
- [stock-schema.json.gz](stock-schema.json.gz), [rust-schema.json.gz](rust-schema.json.gz):
  both schemas, in `tools/schema-dump` form.
- [first-compare-by-table.txt](first-compare-by-table.txt),
  [first-compare-not-position.txt](first-compare-not-position.txt): the first comparison,
  1,233 differences, and what was not column order.

## Not covered yet

- **Rows:** the DocType, DocField, DocPerm and Module Def records a sync writes. That is the
  second half of BOT-02, "Compare the resulting metadata".
- **Anything beyond the schema:** the site directory, its config and encryption key (BOT-01);
  Administrator, Guest, roles and settings (BOT-04). M4 is done only when the whole site
  matches.
- **ALTER on a table with data:** truncation checks, filling nulls, primary-key changes. A
  fresh install never reaches these; `migrate` does (M6).
- **Other apps' DocTypes and keys:** ERPNext, CRM and HRMS. The key table covers Frappe's
  controllers only.
- **Speed:** a debug build took 25.7 s against stock's 15.7 s for the whole site. Most of that
  is information_schema lookups after each DocType. No speed claim is made yet.

## The estimate

From 07:45:56 UTC to the match at 07:56 was about 10 minutes. That is Claude's time, on the
easiest kind of piece there is: pure, declarative, and checked against an exact oracle. It is
not an engineer's rate, so the M3.5 estimate is not rerun from it. To correct the estimate, the
pieces to time are an engineer's work on a stateful one. The document lifecycle (M5) is the
first.
