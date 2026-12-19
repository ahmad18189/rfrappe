# M4 step log

What was run at each step of M4 (an empty site whose core tables match stock), with its real
output, so the process can be followed and debugged. Newest step last.

## Step 1: stock reference site (19 Dec 2026, 07:46 UTC)

Stock bench 5.31.1 on the second baseline bench, Frappe 16.66.0 only:

    bench new-site core-ref.localhost --mariadb-root-password *** --admin-password ***
    real 0m15.691s, exit 0

Site config keys: db_name, db_password, db_type, db_user, flow_server_secret, installed_apps.
No encryption_key: stock v16 writes it only when first needed (to check for BOT-01).

Schema, from information_schema (`tools/schema-dump`):

    293 tables, 5415 columns, 782 indexes, 2 sequences
    not from a DocType: __Auth, __UserSettings, __global_search
    InnoDB/Dynamic 283, InnoDB/Compressed 7, MyISAM/Dynamic 3; all utf8mb4_unicode_ci

This is the target.

The odd tables, which the Rust side must reproduce exactly:

    ROW_FORMAT=COMPRESSED: tabCommunication, tabDeleted Document, tabEmail Queue, tabVersion,
                           tabView Log, tabWeb Page View, tabWebhook Request Log
    ENGINE=MyISAM:         __global_search, tabData Import Log, tabError Log

## Step 2: how stock builds the tables (read from the pinned source)

Order, from `frappe:frappe/installer.py:166-182` and `frappe:frappe/model/sync.py:75-176`:

1. `setup_database`: create the database and user.
2. `bootstrap_database`: load `frappe/database/mariadb/framework_mariadb.sql`, 11 hand-written
   tables (DocField, DocPerm, DocType Action, DocType Link, DocType, Series, Sessions, Singles,
   __Auth, File, DefaultValue).
3. `create_auth_table`, `create_global_search_table` (MyISAM, fulltext),
   `create_user_settings_table`: fixed SQL in `frappe/database/mariadb/mysqlclient.py`.
4. `sync_for("frappe")`: imports every DocType JSON. The core ones come first (docfield, docperm,
   doctype_action, doctype_link, doctype_state, role, has_role, doctype, mcp_access_role, then
   user, docshare, custom_docperm, permission_type, custom_field, property_setter, the web and
   desk ones), then each module folder in order. Each import creates or alters the table.
5. After each DocType is synced, its controller's `on_doctype_update()` runs: 23 of them in Frappe
   add composite indexes and unique keys (e.g. `frappe:frappe/desk/doctype/todo/todo.py:145-146`,
   `reference_type_reference_name_index`).

A table from a DocType (`frappe:frappe/database/mariadb/schema.py:10-73`):

- `name varchar(140) primary key` (`bigint` if autoname is autoincrement, `uuid` if UUID), then
  creation, modified, modified_by, owner, docstatus, idx;
- one column per field with a value, typed by `type_map` (`mysqlclient.py:209-247`), with
  NOT NULL and DEFAULT rules from `DbColumn.get_definition` (`schema.py:212-262`);
- `_user_tags, _comments, _assign, _liked_by` on non-child tables, `_seen` if track_seen;
- index per `search_index` field; `index creation`, plus `index modified` if sorted by modified;
  child tables get parent, parentfield, parenttype and `index parent`;
- engine, row format and `utf8mb4_unicode_ci` from the DocType.

The table step is pure: DocType JSON in, SQL out. That is the first piece to build in Rust.

## Step 3: the Rust code

- `crates/frappe-core/src/schema.rs`: a pure translation, DocType JSON in, SQL out. Type map,
  column definitions, CREATE TABLE, ALTER for a table that exists, `field_order`, sequence
  names, escaping, plus the keys Frappe's controllers add after a sync (as data, each with its
  `repo:path:line`). 10 unit tests.
- `crates/frappe-core/src/bin/frappe-schema.rs`: runs stock's steps on an empty database with a
  native MariaDB client (the `mysql` crate, behind the `db` feature, so the Python extension
  carries no driver), printing each step. The database name must start with `_rbench_`.

## Step 4: first run and first comparison

    frappe-schema /benches/baseline/b/apps/frappe/frappe _rbench_m4 --sql-log rust.sql
    [6] done in 20.3s: 280 created, 7 altered, 46 without a table, 34 keys; 293 tables

    schema-dump --compare stock.json rust.json
    tables: reference 293, candidate 293, identical 176; differences: 1233

1,229 were column order ([first-compare-by-table.txt](first-compare-by-table.txt)), 4 were not
([first-compare-not-position.txt](first-compare-not-position.txt)). Causes, all found in the
pinned source:

| Difference | Cause | Fix |
| --- | --- | --- |
| column order on 117 tables | stock orders fields by the file's `field_order`, not by `fields` (`frappe:frappe/core/doctype/doctype/doctype.py:889-909`) | ported `prepare_for_import` |
| `impersonate` missing on DocPerm, Custom DocPerm, DocShare | a Permission Type record (`frappe/core/permission_type/user_impersonate`) adds a Custom Field (`frappe:frappe/core/doctype/permission_type/permission_type.py:64-111`) | records read after the DocTypes, Check column added |
| `unique_email_group_email` missing | a second hook, `after_doctype_insert` (`frappe:frappe/email/doctype/email_group_member/email_group_member.py:31-32`), the only one in Frappe | added to the key table |

## Step 5: final comparison

    [6] done in 25.7s: 280 created, 7 altered, 0 unchanged, 46 without a table, 35 keys; 295 tables; 364 statements
    stock vs stock (two fresh installs): identical 293; differences: 0
    stock vs Rust:                       identical 293; differences: 0

Compared per table: engine, row format, collation; per column: position, type, nullability,
default, extra, collation, generation expression; per index: name, unique, type, columns and
prefix lengths; per sequence: start, min, max, increment, cycle, cache. "295 tables" counts the
2 sequences.

Planted differences, to show the comparison catches them (each exits 1):

    tabToDo.status: default "'Open'" != "'Closed'"
    tabToDo: index reference_type_reference_name_index ... 'type': 'BTREE' ... != ... 'HASH'
    tabNote.notify_on_login: position 10 != 9

## Step 6: time and the estimate

Started 07:45:56 UTC, schema matched at 07:56, write-up after. This is Claude's time on the
easiest kind of piece (pure, declarative, with an exact oracle), so it is not an engineer's rate
and the M3.5 estimate is not rerun from it. See the README.
