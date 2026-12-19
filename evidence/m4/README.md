# M4.1 and M4.2: Frappe's core schema and metadata rows built in Rust

Part of M4 (empty site, G1 exit). Requirement: BOT-02 ("Record the first schema operations on an
empty database. Compare the resulting metadata"). The process, step by step with real output, is in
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

## M4.2: the metadata rows

The same run writes the rows a sync writes: DocType, DocField, DocPerm, DocType Action,
DocType Link, DocType State, Module Def, and the Permission Type record with its three Custom
Fields. **4,591 of 4,591 rows identical** against each of three stock installs
([rows-compare-final.txt](rows-compare-final.txt)).

`tools/rows-dump` keys child rows by (parenttype, parent, parentfield, idx), because their names
are random. The columns that differ between two stock installs (child names, install times)
are checked by shape, not value; every other column must be equal. Planted differences are
caught.

- `crates/frappe-core/src/records.rs`, pure: a DocType file and the table's current columns in,
  rows out, following `import_doc` and `get_valid_dict` (citations in STEPS.md, steps 8-10).
- The import order includes Frappe's `before_install` reloads
  (`frappe:frappe/utils/install.py:13-22`). Without them four DocTypes got different values.
- `frappe-schema ... --add FILE` imports one DocType file into an existing database, the way
  `migrate` does: an equal `migration_hash` skips it; otherwise the old rows are deleted, the
  file is inserted again and the table altered.

Checked in a browser on a stock site (steps 11-12): a DocType created in Desk, edited
(new field, unique key, index, length, type change, removed field) and changed in its file
then migrated with `rbench migrate`. Each time, Rust on the same file gave the same table and
rows as stock's importer (9/9 and 10/10 rows, identical tables, same ALTER statements).

## M4.3: initial records, piece 1

The 89 record files in Frappe's module folders (Pages, Reports, Web Forms and Templates, the
Website Theme, Workspaces, Sidebars, Sidebar Item Types, Print Styles, the Dock) and the 29 Roles
that importing the DocTypes creates: 558 of 558 rows identical to two stock installs, with the
4,591 M4.2 rows still identical (`records-compare-final.txt`, steps in `STEPS.md` step 13).
Three stock rules applied on the way in are ported in `crates/frappe-core/src/controllers.rs`.
Known gap: the HTML sanitizer (nh3) that runs on Workspace strings is not ported; it changes
nothing in Frappe's own Workspaces.

## M4.3: initial records, piece 2

Country 250, Currency 150, Language 82 and Patch Log 326, from Frappe's data files and
`patches.txt`: 808 of 808 rows identical to two stock installs, with pieces 1 and M4.2 still
identical (`data-compare-final.txt`, `STEPS.md` step 14).

## M4.3: initial records, piece 3

The values of the 34 Single DocTypes `init_singles` saves, and the 69 defaults System Settings
writes: 503 of 503 Singles rows and 69 of 69 defaults identical to two stock snapshots taken
right after that step (`singles-compare-final.txt`, `STEPS.md` step 15).

## M4.3: initial records, piece 4

`after_install`'s users and basic records: user types, Administrator and Guest with their roles
and notification settings, workflow states and actions, the home folders, the admin password,
the setup-wizard default, navbar items, notification types and templates. 83 of 83 rows
identical to two stock installs, `__Auth` the same shape with a password that verifies, and all
6,040 rows of M4.2 and pieces 1-4 identical (`users-compare-final.txt`, `STEPS.md` step 16).

## M4.3: initial records, piece 5

The rest of `install_app` and `_new_site`: the installed-apps record, Flow's built-in tools and
skill, 43 scheduled job types, the dashboards and the scheduler switch. 86 of 86 rows identical
to two stock installs; all 6,126 compared rows, all Singles and defaults, and the row count of
every one of the 295 tables equal (`install-compare-final.txt`, `STEPS.md` step 17).

## BOT-01: site creation

`frappe-new-site` creates a site's folders, config, database and database user as stock does,
with the encryption key BOT-01 asks for. Two sites get different keys, each site's user is shut
out of the other's database, and a repeated creation is refused with the site's files and
database unchanged (`site-create-final.txt`, `STEPS.md` step 18).

## BOT-02, BOT-03 and BOT-06: their own cases

- **BOT-02:** stock and Rust run the same 359 schema operations, in the same order, on an empty
  database (`bot02-final.txt`, `STEPS.md` step 20).
- **BOT-03 fails:** walking what ERPNext, CRM and HRMS need from the framework finds every
  DocType, but 784 of 805 Python names and all 65 routes missing from the prototype package
  (`bot03-final.txt`, step 21).
- **BOT-06:** an interrupted build is quarantined, retried or cleaned up, and another site's
  fingerprint stays the same (`bot06-final.txt`, `bot06-stock-final.txt`, step 22).

## M4 exit: a whole site built by Rust

A site created and built by Rust is served by stock Frappe. Over HTTP it behaves as a stock
site does in all 20 outcomes of BOT-04's check (Guest restrictions, sign-in, setup, reload),
Desk boots into the setup wizard before setup and into the desktop after it, and after the
same setup the two databases differ only in run times and a random id
(`g1-compare-final.txt`, `STEPS.md` step 19).

## Files

- [STEPS.md](STEPS.md): each step with its command and output.
- [run.log](run.log): the final run, one line per DocType.
- [rust-statements.sql.gz](rust-statements.sql.gz): every statement the Rust side ran, in order.
- [stock-schema.json.gz](stock-schema.json.gz), [rust-schema.json.gz](rust-schema.json.gz):
  both schemas, in `tools/schema-dump` form.
- [first-compare-by-table.txt](first-compare-by-table.txt),
  [first-compare-not-position.txt](first-compare-not-position.txt): the first comparison,
  1,233 differences, and what was not column order.
- [records-run.log](records-run.log), [records-compare.sh](records-compare.sh),
  [records-compare-final.txt](records-compare-final.txt): M4.3 piece 1, the run and its comparison.
- [data-run.log](data-run.log), [data-compare.sh](data-compare.sh),
  [data-compare-final.txt](data-compare-final.txt): M4.3 piece 2.
- [record_singles.py](record_singles.py), [singles-run.log](singles-run.log),
  [singles-compare.sh](singles-compare.sh), [singles-compare-final.txt](singles-compare-final.txt),
  [stock-singles-6.json.gz](stock-singles-6.json.gz), [stock-singles-7.json.gz](stock-singles-7.json.gz),
  [rust-singles.json.gz](rust-singles.json.gz): M4.3 piece 3.
- [record_after_install.py](record_after_install.py),
  [stock-after-install-writes.json](stock-after-install-writes.json), [users-run.log](users-run.log),
  [users-compare.sh](users-compare.sh), [users-check.py](users-check.py),
  [users-compare-final.txt](users-compare-final.txt): M4.3 piece 4.
- [record_writes.py](record_writes.py), [stock-install-writes.json](stock-install-writes.json),
  [install-run.log](install-run.log), [install-compare.sh](install-compare.sh),
  [install-check.py](install-check.py), [install-compare-final.txt](install-compare-final.txt):
  M4.3 piece 5.
- [site-create.sh](site-create.sh), [site-check.py](site-check.py),
  [site-create-final.txt](site-create-final.txt): BOT-01.
- [g1-flow.py](g1-flow.py), [g1-boot.py](g1-boot.py), [g1-build.log](g1-build.log),
  [g1-compare-final.txt](g1-compare-final.txt): the M4 exit check.
- [bot02-check.sh](bot02-check.sh), [bot02_ops.py](bot02_ops.py), [bot02_compare.py](bot02_compare.py),
  [bot02-final.txt](bot02-final.txt), [bot02-ops-stock.json](bot02-ops-stock.json),
  [bot02-ops-rust.json](bot02-ops-rust.json): BOT-02.
- [bot03-check.sh](bot03-check.sh), [bot03_walk.py](bot03_walk.py), [bot03-final.txt](bot03-final.txt),
  [bot03-stock.json](bot03-stock.json), [bot03-rust.json](bot03-rust.json): BOT-03.
- [bot06-check.sh](bot06-check.sh), [bot06-stock.sh](bot06-stock.sh), [bot06_fp.py](bot06_fp.py),
  [bot06_available.py](bot06_available.py), [bot06-final.txt](bot06-final.txt),
  [bot06-stock-final.txt](bot06-stock-final.txt): BOT-06.
- [stock-rows.json.gz](stock-rows.json.gz), [rust-rows.json.gz](rust-rows.json.gz): the rows,
  in `tools/rows-dump` form; [rows-run.log](rows-run.log): the run that wrote them.
- [rows-compare-history.txt](rows-compare-history.txt): the three rows comparisons in order
  (20 differences, then 4, then 0); [rows-compare-final.txt](rows-compare-final.txt).
- [m4_demo_note.json](m4_demo_note.json): the DocType made in Desk, as stock last wrote it.

## Not covered yet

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
