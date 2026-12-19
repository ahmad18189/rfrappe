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

# M4.2: the metadata rows

## Step 7: what stock writes, and what varies

`tools/rows-dump` keys rows by what identifies them: a DocType or Module Def by name, a child
row by (parenttype, parent, parentfield, idx), because child names are random.

    stock install 1: DocType 333, DocField 3808, DocPerm 351, DocType Action 5, DocType Link 52,
                     DocType State 21, Module Def 17, Custom Field 3, Permission Type 1
    stock install 2: the same counts

Columns that differ between the two stock installs (`--volatile`): child `name` (a random
10-character hash), child `modified` (the install time), and `creation` of rows made at install
(Module Def, Custom Field, and MCP Access Role, whose file has no times). Everything else is
equal. These, and only these, are compared by shape instead of value:

    stock vs stock: rows compared 4591, identical 4591; differences: 0

## Step 8: how stock writes a DocType's rows (pinned source)

- `import_doc` inserts the file as a document with validation off
  (`frappe:frappe/modules/import_file.py:214-251`), then puts back the file's `modified` and
  stores `migration_hash`, the md5 of the file (`:164-178`).
- No defaults during an import (`frappe:frappe/model/document.py:1352-1354`). Values pass through
  `get_valid_dict` (`:2611-2694`): Check to 0/1, Int and Float coerced, empty dates to NULL.
- For the DocType tables NULLs are left out of the INSERT (`DOCTYPES_FOR_DOCTYPE`, `:94`), so the
  column default applies, and the columns are the table's own at that moment
  (`frappe:frappe/model/meta.py:258-273`). A row written before its table is widened gets the
  new columns' defaults.
- Children take the parent's creation and owner, and the install time as `modified`
  (`set_user_and_timestamp`, `:1039-1064`).
- Module Def rows come from `make_module_and_roles` during the sync
  (`frappe:frappe/core/doctype/doctype/doctype.py:2092-2124`), the rest from `add_module_defs`
  after it (`frappe:frappe/installer.py:352-366`).

## Step 9: the Rust code and the first comparison

`crates/frappe-core/src/records.rs` (pure: document and current columns in, rows out); the tool
writes each DocType's rows before syncing its table, as stock does.

    [6] done in 30.4s: ... 4951 statements, 4587 rows
    rows: compared 4587, identical 4583; differences: 20

16 differences sat on four DocType rows: Role and Has Role had the column defaults where stock
had the file's values, Form Tour and Form Tour Step the reverse. Stock's own import order
(recorded with the import replaced by a recorder) did not explain it. A MariaDB general query
log of one stock install did: the first file imported is DocType State, not DocField.

The cause is Frappe's `before_install` hook (`frappe:frappe/utils/install.py:13-22`). It reloads
DocType State, DocField, DocPerm, DocType Action, DocType Link, Form Tour Step, Form Tour and
DocType before `sync_for` starts, and the sync then skips them because their hash matches.

## Step 10: final comparison

With that order, plus the Permission Type record and its three Custom Fields (named, placed and
numbered as the Custom Field controller does, `frappe:frappe/custom/doctype/custom_field/custom_field.py:131-193`):

    [6] done in 31.3s: 280 created, 7 altered, 35 keys; 295 tables; 4955 statements, 4591 rows
    tables: reference 293, candidate 293, identical 293; differences: 0
    rows, stock install 1 vs Rust: compared 4591, identical 4591; differences: 0
    rows, stock install 2 vs Rust: compared 4591, identical 4591; differences: 0
    rows, stock install 3 vs Rust: compared 4591, identical 4591; differences: 0

Planted differences, each caught (exit 1):

    DocType ToDo: modified '2024-03-23 16:03:58.758787' != '2024-03-23 16:03:58'
    DocField DocType/ToDo/fields/2: label 'Status' != 'State'
    DocPerm DocType/ToDo/permissions/1: name '7j5h9lf34q' != 'NOT-A-HASH'
    Module Def: missing row Geo

## Step 11: a DocType made in Chrome, then edited

On a stock test site (core-ref3, served by stock bench, developer mode on, signed in as
Administrator) the DocType **M4 Demo Note** was created in Desk as a standard DocType, with six
fields. Stock wrote `frappe/desk/doctype/m4_demo_note/m4_demo_note.json`. Rust imported that
file into its own database with `frappe-schema ... --add FILE`.

The copy Desk made differs from the imported copy, and that is stock's own behaviour, not Rust's:
Desk creates the table at the first save, before any field exists, and then appends the fields
(column positions differ). A form save also stores '' where an import leaves NULL, and has no
migration_hash. The comparison that matters is stock's importer against Rust's importer on the
same file (`import_file_by_path` on a second stock site):

    create:  table identical 1/1; rows compared 9,  identical 9;  differences: 0

Then a Priority field (Int, default 3) was added in Desk and saved. The first Rust run failed
(duplicate key): Rust had no rule for a DocType already in the database. Stock's rule
(`frappe:frappe/modules/import_file.py:139-178,240-241`, `frappe:frappe/model/delete_doc.py:273-293`):
an equal migration_hash skips the file; otherwise the old row and its child rows are deleted and
the file is inserted again, then the table is altered. With that ported:

    reload M4 Demo Note (old rows deleted)
    alter  ALTER TABLE `tabM4 Demo Note` ADD COLUMN `priority` int(11) NOT NULL DEFAULT 3
    edit:    table identical 1/1; rows compared 10, identical 10; differences: 0
    again:   same   M4 Demo Note (migration_hash unchanged)

Records made and edited in the form were read back with `rbench mariadb` (priority 3 filled in
by the new column's default on both records) and edited with `rbench console` (priority 1,
shown in the form after reload).

## Step 12: harder edits, and migrate through rbench

One Desk save made Title unique with length 200, indexed Status, changed Amount from Currency
to Float and removed Due Date. Stock wrote all of it to the JSON file and to the DocField rows.
Rust ran the same changes as stock's importer:

    alter  ALTER TABLE `tabM4 Demo Note` MODIFY `title` varchar(200), ADD UNIQUE INDEX IF NOT EXISTS `title` (`title`)
    alter  ALTER TABLE `tabM4 Demo Note` ADD INDEX `status_index`(`status`)
    table identical 1/1; rows compared 9, identical 9; differences: 0

(Currency and Float are both decimal(21,9), so no column change; a removed field's column is
kept, in stock and in Rust.)

Then a Category field was added to the JSON file by hand, as a `git pull` would bring it, and
`rbench --site core-ref3.localhost migrate` ran (exit 0, 7.6 s). The migrated site has the
`category varchar(80)` column, the file's modified time and hash, and the field in the form.
Rust on the same file ran `ADD COLUMN category varchar(80)`, and its rows equal the migrated
site's rows:

    rows, stock migrate vs Rust: compared 10, identical 10; differences: 0

The tables differ only in column positions, because Desk created the site's first table (step 11).

## Step 13: initial records, piece 1 (the module record files)

BOT-04 asks for the records a fresh install writes. Stock writes 6,701 rows across 53 tables
(`stock-install-steps.json`, recorded step by step on core-ref4, which equals core-ref row for
row). They fall into five pieces; this step is the first: the record files `sync_for` imports
from each module's folders (frappe:frappe/model/sync.py:18-47,62,75-218), and the Roles that
importing a DocType creates (`make_module_and_roles`,
frappe:frappe/core/doctype/doctype/doctype.py:2092-2130).

A second recorder on core-ref5 logged each record file as it was imported: 89 files (15 Pages,
9 Reports, 3 Web Forms, 1 Website Theme, 23 Web Templates, 9 Workspaces, 14 Sidebars, 9 Sidebar
Item Types, 5 Print Styles, 1 Dock), each writing its own row, its children and one `modified`
update. The 6 Dashboard Charts and 10 Number Cards come from `sync_dashboards`, a later piece.

The first Rust run matched 385 of 558 rows. Every difference was a rule stock applies on the way
in, read from the pinned source and ported in `crates/frappe-core/src/controllers.rs`:

| Rows | Stock rule | Source |
| --- | --- | --- |
| Page `page_name` (2) | `_validate` keeps a `field:` autoname field equal to the name, imports included: file `Print`, name `print` | frappe:frappe/model/document.py:1074-1081,3378-3387 |
| Sidebar Item `item_type`, `link_doctype` (317) | `prepare_for_import` drops old keys, `__setup__` converts old-shape rows, `_validate_links` fills `link_doctype` from the item type's `target_doctype` and the old columns from the new | frappe:frappe/desk/doctype/sidebar/sidebar.py:200-220; frappe:frappe/desk/doctype/sidebar_item/sidebar_item.py:62-183 |
| Workspace `content` (6) | `before_validate` re-serializes the blocks with Python's `json.dumps` and escapes `<` and `>` | frappe:frappe/desk/doctype/workspace/workspace.py:79-83,594-638 |

`sanitize_content` first runs `sanitize_html` (nh3) on each string. That is not ported. On the
pinned Frappe it changes none of the 118 strings in the 9 shipped Workspaces (checked by calling
it on core-ref); Rust prints a note for each Workspace whose strings carry markup (Flow, 2
strings) and keeps them as they are. An app whose Workspace markup nh3 would change will differ
until the sanitizer is ported.

`py_dumps` was checked against CPython's `json.dumps` on the same document (spacing, `\uXXXX`
escapes, surrogate pairs, `1.0`, `1e+16`, `1e-05`).

Volatile columns, as before, are names of child rows and times set at install; two records whose
files carry no times (DocType `MCP Access Role`, Workspace `Flow`) are compared without them.
Role is created at install, so its times are volatile too.

    records-compare-final.txt (both stock references):
    piece 1 tables:  rows compared 558, identical 558; differences: 0
    Has Role rows from Pages and Reports: stock 25, Rust 25, all equal
    M4.2 tables:     rows compared 4591, identical 4591; differences: 0

Planted checks: a Sidebar Item `item_type` set to None, and one space removed from Workspace
Build's content, were each reported as one difference.

Not in this piece: Has Role rows of the Administrator and Guest users (their order is random in
stock, since roles come from `list(set(...))`; piece 4 compares them as a set), the data files
and Patch Log (piece 2), singles and defaults (3), users (4), and hook-driven records (5).

## Step 14: initial records, piece 2 (data files and the patch log)

The second piece is 808 rows that stock writes from files rather than from module folders:

| Rows | Stock code | Source |
| --- | --- | --- |
| Country 250, Currency 150 | `import_country_and_currency`: one Country per entry of `geo/country_info.json`, one Currency per currency not seen before, through `bulk_insert`, which runs no hooks and fills no defaults; then `enable_default_currencies` sets 9 currencies enabled with `set_value` | frappe:frappe/geo/doctype/country/country.py:40-90; frappe:frappe/model/document.py:3772-3833; frappe:frappe/geo/doctype/currency/currency.py:7,46-47 |
| Language 82 | `sync_languages`: `new_doc`, the CSV row, `insert`; `Language.validate` checks the code | frappe:frappe/core/doctype/language/language.py:48-49,75-95 |
| Patch Log 326 | `set_all_patches_as_completed`: one Patch Log per line of `patches.txt`, `[pre_model_sync]` then `[post_model_sync]` | frappe:frappe/installer.py:620-628; frappe:frappe/modules/patch_handler.py:112-153 |

`Language.on_update` updates the defaults of users who have that language; on a fresh install
there are none yet, so it writes nothing (piece 4 covers users). Rust reads `patches.txt` only
in the shape Frappe's file has (sections, one patch per line, full-line comments) and fails on a
continuation line, a duplicate or the old format without sections, rather than reading them
differently from stock's `configparser`.

`tools/rows-dump` gained the four tables. Patch Log is named by a random hash, so its rows are
keyed by `patch`; the times are install times. Stock against stock gives 808 of 808 identical
with these rules. The time shape was checked separately: in stock and in Rust, exactly the 9
enabled currencies have `modified` later than `creation`, and every row's owner and
`modified_by` is Administrator.

    data-compare-final.txt:
    stock core-ref vs Rust:    rows compared 808, identical 808; differences: 0
    stock core-ref4 vs Rust:   rows compared 808, identical 808; differences: 0
    (piece 1: 558/558 and M4.2: 4,591/4,591 still identical against both)

Planted checks: Currency USD `symbol_on_right` set to 1, Language pt-BR `date_format` set to
NULL, and one Patch Log line renamed were reported as 4 differences (the renamed line counts as
one missing and one extra).

## Step 15: initial records, piece 3 (Single settings and their defaults)

`init_singles` makes every Single DocType that has no stored values with `new_doc` and saves it,
with `ignore_mandatory` and `ignore_validate` (frappe:frappe/installer.py:631-645). A new
Single's save is an insert (frappe:frappe/model/document.py:677-766): `update_single` stores
`get_valid_dict()`, one `tabSingles` row per field (`:733-734,1022-1034`), then `on_update` runs.

Later install steps rewrite some Singles, so the final database cannot show what this step
wrote. `record_singles.py` runs a stock `new-site` and saves `tabSingles` and `tabDefaultValue`
the moment `init_singles` returns, changing nothing in Frappe on disk. It ran twice (core-ref6,
core-ref7): 34 Singles saved, 503 Singles rows, 69 new `__default` defaults each time.

What the 34 Singles' controllers do on this save, read from the pinned source:

| Single | Effect on the database | Source |
| --- | --- | --- |
| System Settings | `set_defaults`: every set value field as a `__default` default; `has_value_changed` is true on a new record | frappe:frappe/core/doctype/system_settings/system_settings.py:220-235; frappe:frappe/model/document.py:941-948; frappe:frappe/defaults.py:153-197 |
| Customize Form | deletes its own values and every Customize Form Field | frappe:frappe/custom/doctype/customize_form/customize_form.py:101-103 |
| Security Settings | its virtual field `security_txt` is stored, computed by a property: default policy, contact and language, expiring a year from now | frappe:frappe/core/doctype/security_settings/security_settings.py:41-81 |
| Permission Inspector, System Health Report | virtual Singles: nothing stored | frappe:frappe/model/document.py:1024-1025 |
| Domain Settings | acts on the `domains` hook, which Frappe does not set | frappe:frappe/core/doctype/domain_settings/domain_settings.py:32-73 |
| 8 others with `on_update` | clear caches, or act on a changed value a new record does not have | (on_update of each) |

Frappe's `doc_events` for `*` also run; the steps recorder shows this step writes only Singles
and DefaultValue rows. Rust does not run them, so an app whose `doc_events` write rows here is
not covered yet.

Two details found by the first comparison:

- A Float stored in `tabSingles` is `0`, not `0.0`: MySQLdb sends a Python float as a literal
  such as `0.0e0` and MariaDB writes the double into the text column in its own form. Rust now
  sends a double and lets MariaDB do the same.
- `security_txt` uses `get_system_timezone`, which is Asia/Kolkata until System Settings has a
  time zone (frappe:frappe/utils/data.py:389-391). Rust adds the year on Kolkata's wall clock
  (UTC+05:30, no daylight saving) and fails on any other time zone.

`tools/singles-compare` compares Singles and the `__default` DefaultValue rows. Between the two
stock installs exactly these differ: every Single's `modified`, the `Expires:` time in
`security_txt`, and every DefaultValue row's `name`, `creation` and `modified`. Those are
volatile; everything else must be equal.

    singles-compare-final.txt:
    stock core-ref6 vs stock core-ref7: Singles rows compared 503, DefaultValue rows compared 69; differences: 0
    stock core-ref6 vs Rust:            Singles rows compared 503, DefaultValue rows compared 69; differences: 0
    stock core-ref7 vs Rust:            Singles rows compared 503, DefaultValue rows compared 69; differences: 0
    (pieces 1-2 and M4.2: 5,982 of 5,982 rows still identical)

Planted checks: System Settings `date_format` changed, Print Settings `font_size` written as
`0.0`, and the `backup_limit` default removed were reported as 3 differences.

The `__global` `installed_apps` default and the Singles written by later steps
(`add_to_installed_apps`, `after_install`, `_new_site`) belong to pieces 4 and 5.

## Step 16: initial records, piece 4 (users and `after_install`)

The rest of Frappe's `after_install` (frappe:frappe/utils/install.py:25-65), without the geo data
and languages of step 14. `record_after_install.py` ran a stock `new-site` (core-ref8) and
recorded every insert, update and delete this step makes, with the sub-step and controller that
made it (`stock-after-install-writes.json`; table names are cut at the first space).

| Sub-step | Rows | Rule ported | Source |
| --- | --- | --- | --- |
| `create_user_type` | User Type 2 | standard System User and Website User | install.py:68-73 |
| `install_basic_docs` | User 2, Has Role 2, Notification Settings 2, Workflow State 3, Workflow Action Master 3, Email Unsubscribe 2 | `User.validate` for these users: `new_password` stored empty, email trimmed and lower-cased, user type from the roles' desk access, full name, free username from the first name; `after_insert` makes the Notification Settings | install.py:76-130; frappe:frappe/core/doctype/user/user.py:228-278,391-392,445-482,864-890 |
| `make_home_folder` | File 2 | a folder is named after its path and stores an empty `file_url` | frappe:frappe/core/doctype/file/utils.py:26-39; frappe:frappe/core/doctype/file/file.py:94-124 |
| `add_roles` | Has Role 28 | every Role to Administrator | install.py:40-41 |
| `update_password` | `__Auth` 1 | passlib `pbkdf2_sha256`, 29,000 rounds, 16-byte salt (`frappe_core::password`, tested against passlib's own hashes) | frappe:frappe/utils/password.py:15-20,137-170 |
| setup wizard | DefaultValue 1 | `desktop:home_page` = `setup-wizard` | install.py:46-49 |
| `add_standard_navbar_items` | Navbar Item 3 | the `standard_navbar_items` and `standard_help_items` hooks | install.py:173-189 |
| notification types and templates | Notification Type 5, Notification 2, Notification Recipient 2 | built-in types; templates from `email/doctype/notification/templates` | frappe:frappe/desk/doctype/notification_type/notification_type.py:14-20,48-60; frappe:frappe/email/doctype/notification/notification.py:976-1045 |

The navbar items are the first values read from hooks. As decision 0003 says, Python evaluates
`hooks.py` (`--python`, the bench's interpreter) and Rust uses the result; with Frappe alone
there is nothing to merge. The Administrator password is read from a file
(`--admin-password-file`), never from the command line, and is not printed.

The rules that fail rather than guess: User with a role profile, restricted IPs, a username,
middle or last name, markup in a name, a non-standard user type or a taken username; File that
is not a folder.

Saving Print Settings and Navbar Settings again leaves their values as they were except
`modified`, so Rust does not rewrite them: all 37 of their Singles values equal stock's.
`toggle_notifications`, cache clears and the `doc_events` hooks write nothing here.

`tools/rows-dump` gained the piece 4 tables. A user's Has Role rows are keyed by role, since
`add_roles` adds them in random order (`list(set(...))`), so `idx` is volatile there; records
made at install have install times.

    users-compare-final.txt:
    stock core-ref vs Rust, piece 4 tables:   rows compared 83, identical 83; differences: 0
    stock core-ref4 vs Rust, piece 4 tables:  rows compared 83, identical 83; differences: 0
    stock vs Rust, all rows-dump tables:       6,040 of 6,040 identical (both references)
    stock core-ref vs stock core-ref4:         6,040 of 6,040 identical
    __Auth: same row shape in stock and Rust; the admin password verifies with passlib in both
    DefaultValue: equal, except `__global installed_apps`, which is piece 5
    Print Settings and Navbar Settings: 37 of 37 values equal

Planted checks: Guest's user type set to System User, Administrator's System Manager role
removed, and a help item's route changed were reported as 3 differences.

## Step 17: initial records, piece 5 (the rest of `install_app` and `_new_site`)

The last writes of a stock `new-site`. `record_writes.py` ran one more stock install (core-ref9)
and recorded every insert, update and delete with the install step and controller that made it
(`stock-install-writes.json`). After the users of step 16, these wrote rows:

| Step | Rows | Rule ported | Source |
| --- | --- | --- | --- |
| `add_to_installed_apps` | DefaultValue 1, Installed Application 1 | `installed_apps` global default; `update_versions`: version from `__version__`, branch from git, setup wizard flags; `setup_complete` written with `set_single_value` (with `modified_by`) | frappe:frappe/installer.py:368,402-413; frappe:frappe/core/doctype/installed_applications/installed_applications.py:29-70; frappe:frappe/utils/change_log.py:105-164 |
| `sync_builtin_assistant` (an `after_install` hook, run again by `sync_assistant_skills`) | Flow Tool 25, Flow Skill 1 | Flow's built-in tools as Imported tools; the app's `skills/*/SKILL.md`; the Assistant agent needs an enabled Flow Model, which a new site has none of | frappe:frappe/flow/assistant/assistant.py:96-132; frappe:frappe/flow/tools/builtins.py:1367-1372; frappe:frappe/flow/lib/agent.py:173-238; frappe:frappe/flow/doctype/flow_skill/flow_skill.py:164-225 |
| `sync_jobs` | Scheduled Job Type 43 | one per `scheduler_events` method that resolves; frequency from the event name, `create_log` for all but All and Cron | frappe:frappe/core/doctype/scheduled_job_type/scheduled_job_type.py:55-58,224-315 |
| `sync_dashboards` | Dashboard Chart 6, Number Card 10 | imported like the record files of step 13 (the import is now one function for both) | frappe:frappe/utils/dashboard.py:96-127 |
| `toggle_scheduler` | Singles | `enable_scheduler` 0: the site did not exist before | frappe:frappe/installer.py:26-37,73-77,115 |

Python evaluates what only Python can (`install_inputs.py`, decision 0003): the hooks, Frappe's
`__version__`, the built-in tools' definitions (each is a Python object), whether each scheduler
method resolves, and the skill's frontmatter, read with Flow's own loader. Rust writes the rows.

Hooks that write nothing on a new Frappe site are checked for it, and the tool stops if their
inputs would make them write: `Portal Settings.sync_menu` (no `standard_portal_menu_items`),
`ensure_flow_role` (Flow User exists), `create_desktop_icons_for_app` (Desktop Settings is not on
Desktop Icons), Studio's `after_app_install` (no exported Studio apps), `sync_agents`,
`sync_tools` and `sync_triggers` (no hooks), `sync_fixtures`, `sync_customizations` and
`after_sync` (no folders or hooks). One install hook is not about records:
`frappe.flow.daemon.lifecycle.after_install` writes `flow_server_secret` to `site_config.json`
(site files, BOT-01) and starts the flow daemon (a process). The tool prints that it skips it.

`tools/rows-dump` gained the piece 5 tables. Scheduled Job Type is named by hash, so it is keyed
by its method.

    install-compare-final.txt:
    stock core-ref vs Rust, piece 5 tables:   rows compared 86, identical 86; differences: 0
    stock core-ref4 vs Rust, piece 5 tables:  rows compared 86, identical 86; differences: 0
    stock vs Rust, all rows-dump tables:       6,126 of 6,126 identical (both references)
    DefaultValue: 71 of 71 equal; Singles of the four doctypes written here: 121 of 121 equal
    all Singles and __default defaults:        503 and 70 equal (both references)
    row count of every table:                  295 tables, all equal (both references)
    stock core-ref vs stock core-ref4:         6,126 of 6,126 identical

Planted checks: a job's frequency changed, a Flow Tool removed and the Installed Application's
branch changed were reported as 3 differences.

With this step every table of a Rust-built Frappe database has the same number of rows as a
stock install's, and every compared row is identical.

## Step 18: site creation (BOT-01)

`frappe-new-site <sites folder> <site>` creates a site as stock `new-site` does before it
installs anything (frappe:frappe/installer.py:40-119,122-160,674-805;
frappe:frappe/database/mariadb/setup_db.py:15-46; frappe:frappe/database/db_manager.py:14-44):

- the site folder with `public/files`, `private/backups`, `private/files`, `locks` and `logs`;
- `site_config.json` with `db_name` (`_` and 16 hex characters unless given), a 16-character
  `db_password`, `db_type`, `db_host`/`db_port`/`db_socket` when given, and `db_user` (the
  database name unless given), written as `json.dumps(indent=1, sort_keys=True)`;
- a database user scoped to the host the root connection comes from (or
  `--mariadb-user-host-login-scope`), a utf8mb4_unicode_ci database, ALL PRIVILEGES on it, and a
  flush; the `bench_new_site` lock is held the way stock's `filelock` holds it (`flock`).

An existing site is refused unless `--force` is given, and `--force` keeps the existing config,
as stock does. The root password comes from a file or `DB_ROOT_PASSWORD`; no password or key is
printed.

Differences from stock, each on purpose (`crates/frappe-core/src/site.rs`):

- `encryption_key` is written at creation, because BOT-01 asks for it and its pass condition
  needs it. Stock writes the same kind of key, a Fernet key, the first time one is needed
  (frappe:frappe/utils/password.py:240-251); both sites' keys work with Frappe's Fernet library.
- Every refusal is checked before anything is written. Stock checks an existing database only
  after it has made the folder, the config and the user, and leaves them behind.
- A site name must be one folder name.
- A run that fails part-way removes what it created; stock asks first.

The files stock has after a whole `new-site` and Rust does not have yet are written by the
install, not by site creation: `locks/site_config.lock` (from install-time config updates, the
`installed_apps` and `flow_server_secret` keys) and `logs/database.log*` (Frappe's SQL log).

`site-create.sh` creates two sites in a test sites folder, builds Frappe into the first with
`frappe-schema`, and runs `site-check.py`:

    site-create-final.txt:
    1. two sites: encryption keys differ, database passwords differ; each site's user opens its
       own database and is refused the other's
    2. repeating the creation of site a is refused; its files and its database (295 tables) are
       unchanged. A new site naming site a's database is refused, leaves no folder, and site a is
       unchanged
    3. against stock core-ref9: the same config keys plus encryption_key, the same value shapes
       and file format, the same folders and modes, the same user host scope and grants, the
       same charset and collation

Planted checks: a file added to site a and a row changed in its database each changed the
fingerprint; undoing them restored it. Without `--db-name` the database is named `_` and 16 hex
characters, as stock names it.

## Step 19: M4 exit check, a whole site built by Rust

`frappe-new-site` created `rust-g1.localhost` in bench b's sites folder, and `frappe-schema`
built Frappe into it with `--site-path`, which now also writes the install-time config:
`installed_apps` (`_sync_installed_apps_to_site_config`, frappe:frappe/installer.py:413,713-718)
and `flow_server_secret` (`provision_site`, frappe:frappe/flow/daemon/lifecycle.py:96-99), each
under the `site_config` lock. Its config then has stock's keys after an install, plus the
encryption key of step 18. A stock `new-site` made `stock-g1.localhost` as the reference.
Stock Frappe's development server served both sites.

BOT-04's pass condition ("Sign in, complete setup and reload. Inspect Guest restrictions and
confirm the setup flow does not repeat") ran over HTTP on both sites with the same steps
(`g1-flow.py`): Guest's requests, Administrator's sign-in, `setup_complete` with the same
answers, a fresh sign-in, the settings and users it left, and Guest again.

    g1-compare-final.txt:
    BOT-04 flow: 20 of 20 outcomes the same. Guest gets 403 for who-am-I and the User list,
    before and after setup; Administrator signs in; setup completes and sets Egypt, EGP,
    Africa/Cairo and English; setup_complete goes from 0 to 1; the setup's user is a System User
    Desk boot data: home_page "setup-wizard" before setup (stock core-ref4 and Rust rust-g1b),
    "desktop" after it (stock-g1 and rust-g1), so the setup flow does not repeat
    databases after the same setup: 6,148 of 6,158 rows identical; the 10 others are the times
    of the two runs (last login, last active, creation of the setup's rows) and the random
    social-login id; all 503 Singles values and 75 defaults equal; every table's row count equal

A Rust-built site is served by stock Frappe, signs in, completes setup and boots into Desk the
same way a stock site does. The login page renders in a browser
(`http://rust-g1.localhost:8016/login`).

Where the G1 gate stands (SRS p.29 lists ARC, BOT, CLI and ENV): CLI-01 to CLI-06 are
implemented; BOT-01 and BOT-04 now pass against stock, and BOT-02 and BOT-03's metadata and
records are identical to stock (steps 1-17) but their own verification cases (recording the
first schema operations; walking Link targets, imports and routes) have not been run; BOT-05
(site context), BOT-06 (recovery), ARC-01 to ARC-06 and ENV-01 to ENV-06 are not done. M4's own
exit ("the new framework creates a site whose core tables match stock Frappe's") is met.

A correction to the paragraph above: "BOT-01 and BOT-04 now pass" was too strong. They are
candidates; nothing passes before the owner signs it off (QA-04). And ENV-01 to ENV-06 are G1
requirements (SRS p.6), done in rbench's M1; they are not "not done". rbench's
`requirements/g1-results.md` has where every G1 requirement stands.

## Step 20: BOT-02's own case, the first schema operations

BOT-02's pass condition: "Record the first schema operations on an empty database. Compare the
resulting metadata with a fresh reference site." `bot02-check.sh` turns on MariaDB's general
log, runs stock `bench new-site bot02-ref.localhost`, and takes every CREATE, ALTER and DROP
from the log (`bot02_ops.py`). It then builds `_rbench_bot02` with `frappe-schema --sql-log`
and takes the same from its log.

The first comparison found two differences in order:
- the Rust side sorted each module's DocType folders, where stock takes them in directory order;
- it imported Permission Type records after every DocType, where stock does it at the start of
  each module's walk (`frappe:frappe/model/sync.py:18-47,83-143`).

`schema::IMPORTABLE_DOCTYPES` and the change to `frappe-schema` fix both.

    bot02-final.txt:
    seed: frappe e3c5247, 363 DocType files, digest 393feb4fec5ba258
    schema operations: stock 359, Rust 359 (alter 54, create 294, drop 11, each the same)
    whole sequence: all 359 schema operations the same, in the same order
    rows: compared 4587, identical 4587; tables: 293 identical

Swapping operations 83 and 86 in the Rust record is caught ("DIFFERENT from operation 83").

## Step 21: BOT-03's own case, walking what the apps need

BOT-03's pass condition: "Walk Link targets, imports and route dependencies. Fail for every
unresolved required framework object." `bot03_walk.py` takes what ERPNext, CRM and HRMS need
from the framework:
- the framework DocTypes their Link fields point to;
- the `frappe.*` names they import or read (the py-01 ledger, `py-import` and `py-attribute`);
- the whitelisted methods they call by route, following `override_whitelisted_methods`.

It fails for each one the framework under test does not provide. It runs first on stock as a
control.

    bot03-final.txt:
    control, stock Frappe 16.66.0:    link targets 28/0 unresolved, imports 805/0, routes 65/0: pass
    replacement, Rust DB + /rfrappe:  link targets 28/0, imports 805/784, routes 65/65: FAIL

The DocTypes are all there (step 1 to 17), but the Python package is still the prototype: 21 of
the 805 names resolve. Deleting Contact from `_rbench_bot02` is caught as an unresolved link
target. Four targets belong to other apps (Loan, Loan Product, Loan Repayment, Payment Gateway)
and are listed apart. BOT-03 stays failing until the runtime (M5 to M8) provides the package.

## Step 22: recovery (BOT-06)

BOT-06 asks: "Journal provisioning stages outside the new schema. Quarantine partial sites and
provide a retry or a scoped cleanup plan that preserves unrelated databases and files." Its
case: "Interrupt seed synchronization. Verify the site is unavailable, recover it and compare
the other site's fingerprint."

`frappe-new-site --install FRAPPE_PACKAGE` (`site::provision`) builds the site in
`sites/.provisioning/<site>/`. The journal `sites/.provisioning/<site>.journal.json` records the
stages `files`, `database`, `seed` (`frappe-schema`) and `publish`, and what the run created. It
is written durably before each stage acts. The finished site moves into `sites/` with one rename.

A site is quarantined because it isn't there: stock lists and serves only folders of `sites/`
that hold a `site_config.json` (`frappe:frappe/utils/__init__.py:815-831`,
`frappe:frappe/app.py:190-197`). `--recover` prints the journal's plan. `--recover --retry`
resumes from the first unfinished stage. `--recover --cleanup` drops the database and user
recorded in the journal, and the staging folder, never a database another site's config names.
A lock stops a retry or cleanup from running while the build is still going.

`bot06-check.sh` builds site A, kills B's build with SIGKILL during the seed, recovers B with
`--retry`, then kills C's and cleans it up. `bot06_fp.py` takes A's fingerprint (every file's
mode and SHA-256, `CHECKSUM TABLE` of every table, the user's grants). `bot06_available.py` asks
stock Frappe 16.66.0 whether each site is listed and opens.

    bot06-final.txt:
    B killed during the seed, with 70 of 295 tables built
      B in the sites folder: no; staged: yes; journal: yes
      b.localhost: listed by get_sites False; init and connect: refused (IncorrectSitePath)
      a new creation of B: refused, pointing to --recover
    after --recover --retry: B opens (333 DocTypes); rows 6126/6126 and tables 293/293 identical to A
      A's fingerprint unchanged: yes
    C killed with 62 of 295 tables built, then --recover --cleanup:
      database absent; staged folder absent; journal absent; in the sites folder no
      A's fingerprint unchanged: yes; B's: yes

The first run with the availability check reported A's fingerprint as changed. The only
difference was an empty `logs/database.log`, which stock Frappe makes the first time it opens a
site. The check now opens A once before taking the baseline.

Stock, for reference (`bot06-stock.sh`), killed the same way:

    bot06-stock-final.txt:
    stock bench new-site killed (SIGKILL) during the seed, with 61 of 295 tables built
      site folder: present; site_config.json: present
      bot06-stock.localhost: listed by get_sites True; init and connect: opens (53 DocTypes)
      a record of what the killed run created: none (stock keeps no journal)

Stock's rollback runs only after a Python exception, and only if someone at a terminal confirms
it (`frappe:frappe/commands/site.py:150-157`, `frappe:frappe/installer.py:81-82,167-168`). After a
kill, stock serves a site with 53 of 333 DocTypes. The replacement serves nothing until the site
is whole.
