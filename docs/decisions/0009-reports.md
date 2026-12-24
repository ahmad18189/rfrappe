# 0009: Desk reports

Status: decided 2026-12-24, compared the same day on pair C (docs/catalog/batch-5d.txt).
Options A1, B1, D1 and E1, and C as in its table. No debate was held, because every chosen option
is stock's own behaviour.
Requirements: BOT-03 (batch 5d), ARC-01, ARC-03, ARC-04, ARC-06, JOB-05.
Builds on decisions 0001, 0002, 0005, 0007 and 0008. Extends 0005 (items 2 and 3).

## Question

For `frappe.desk.query_report` (`run`, `export_query`, `get_report_doc`, `get_filtered_data`) and
the Report and Prepared Report controllers:

- A. A Script Report that runs longer than 15 seconds is switched to "prepared" while it still runs,
  by a thread with its own connection. Does RFrappe do the same, and who starts the thread?
- B. Who runs Script Reports and Query Reports, on which connection, given `@read_only()`?
- C. `report_execution_time` and the other shared keys this batch meets.
- D. `get_latest_complete_sync` comes from the DuckDB module, which RFrappe has not built.
- E. Prepared Report jobs that a stock worker may run, and results either side must read.

## Evidence

- A. `execute_script_report` starts a `threading.Timer` of 15 s unless the report is already prepared or
  has `disable_prepared_report_automation`, and cancels it in a `finally`
  (frappe:frappe/core/doctype/report/report.py:199-224). The function it calls does `init`, `connect`,
  `set_value`, `commit`, `destroy` (:545-550). It changes the row while the report runs, so the next
  open is prepared even when the server kills the slow request. It is the only such timer in a request.
- A. Decision 0001 already requires a thread with its own context and connection beside the main one, and
  probes it. A new thread starts with an empty context, so its `frappe.local` is its own.
- B. `Report.execute_query_report` checks the text with `check_safe_sql_query`, then calls
  `frappe.db.sql(query, filters)` (report.py:186-197). No transaction, no second connection. A script is an
  app's Python function, called with `frappe._dict(filters)` (:231-241).
- B. `read_only` sets no read-only transaction. It swaps `frappe.local.db` for the replica when
  `read_from_replica` is set, once for nested calls (frappe:frappe/__init__.py:283-313, 514-539).
- B. ERPNext adds a User Permission and then calls `run` in the same open transaction
  (erpnext:erpnext/accounts/report/trial_balance_simple/test_trial_balance_simple.py:26-33); another
  connection would not see it. It also replaces `frappe.db.begin` and `frappe.db.rollback` there. A
  report opens an unbuffered cursor on `frappe.db`
  (erpnext:erpnext/accounts/report/accounts_receivable/accounts_receivable.py:157).
- C. `report_execution_time` is a hash, field the report's name, value a pickled `float`, no TTL. One
  writer, after a Script Report ended without an error (report.py:227). Two readers
  (frappe:frappe/desk/query_report.py:197, 260). No deletion by name: it is in none of the lists of
  frappe:frappe/cache_manager.py:22-89, and not persistent (frappe:frappe/hooks.py:622-632).
- D. `get_latest_complete_sync(doctype)` is one query-builder select on two MariaDB tables
  (frappe:frappe/database/duckdb/database.py:96-109). `get_latest_sync` opens the DuckDB file only if
  that finds a row (:89-93). ERPNext's snapshot reports import `get_latest_sync` inside
  `execute_snapshot_report` (erpnext:erpnext/accounts/report/general_ledger/general_ledger.py:869-878), so
  their modules load without it.
- E. `PreparedReport.after_insert` queues the function `generate_report` on `long` with
  `prepared_report=<name>` (frappe:frappe/core/doctype/prepared_report/prepared_report.py:78-87). The
  result is `frappe.as_json(...)`, gzipped, saved as a private File attached to the document (:325-346) and
  read back by `get_prepared_data` (:89-104). A prepared result is found by the exact text of the
  `filters` column (:246-280). ERPNext calls `create_json_gz_file` for its own documents
  (erpnext:erpnext/stock/doctype/stock_closing_entry/stock_closing_entry.py:8).

## Options and decision

**A. The slow report.**

1. *Stock's `threading.Timer`, started by RFrappe's step.* Chosen.
2. Measure the time and set the flag when the report ends. A request that the server kills never gets
   there, and that is the case the timer exists for.
3. A Rust thread. It would need CPython and a connection all the same, and 0001 keeps the extension
   free of threads.

Rust starts the Timer and cancels it on every way out, a panic included. `enable_prepared_report` stays a
Python function under stock's name. No Rust lock is held while the report runs (ARC-04), so the thread can
take the interpreter whenever the report waits for the database.

**B. Running a report.**

1. *Stock's: the caller's connection and transaction.* Chosen. Rust owns the steps of `_run` and
   `generate_report_result` and calls `execute_script_report`, `execute_query_report`, `execute_module`
   and `is_permitted` on the document, so an override of Report runs (0002). A Script Report is the app's
   function, called by CPython. A Query Report goes through `frappe.db.sql` after `check_safe_sql_query`,
   the Rust check of 0008. `read_only` stays the decorator it is.
2. A second connection in a read-only transaction. Safer against a report that writes, but it hides the
   caller's own uncommitted rows, and a report may write.

A script stored in the Report row runs in `safe_exec` (0008), looked up by its name in
`frappe.utils.safe_exec`. A NotImplementedError raised there or inside an app's script reaches the caller of
`run`; it is never turned into an empty report.

Security: the order of the checks is stock's and part of this decision. Link filters first
(`validate_filters_permissions`), then the report (roles, permission on the reference DocType, disabled),
then the prepared result's owner, then rows, then masks. A step that RFrappe cannot do refuses the report;
it never returns rows that were not filtered. What `run` stores or logs (an Error Log, a prepared result)
holds no more than stock's does.

**C. Shared keys** (0005: stock's names, types and deletions).

| Key | RFrappe | Stock's deletions, and RFrappe's |
| --- | --- | --- |
| `report_execution_time` (hash, `float`) | reads and writes as stock | the whole-site `clear_cache` (cache_manager.py:311-317), a restore, an asset build; `clear_cache(doctype=)` only by its wildcard, for a DocType whose name is part of the key. RFrappe's whole-site clear deletes it already. |
| `user:{user}:has_role:Report` (`dict` of `dict`, 6 h) | writes, as `get_allowed_reports()` does for Prepared Report's permission handlers (frappe:frappe/desk/desk_views.py:90-91, 140-175) | `clear_user_cache(user)` deletes `user:{user}*` (cache_manager.py:101), the whole-site clear. Both built. |
| `bootinfo` (hash) | deletes only, when a Report is saved or deleted (report.py:121-130) | same |
| `sidebar_computed_base` (hash) | deletes the module's field only (frappe:frappe/desk/doctype/sidebar/sidebar.py:1557-1574) | same |
| `insert_queue_for_Access Log` (list) | pushes, as 5c does for View Log | `save_to_db`, run by either side's scheduler, empties it |

`document_cache::Report::*` follows 0005, item 2: never read or written, deleted where stock deletes it.
RFrappe reads the row where stock uses `get_cached_value`.

**D. DuckDB.**

1. *`frappe.database.duckdb.database` with `get_latest_complete_sync` and `get_latest_sync`.*
   Chosen. The first is the select. The second returns None where stock does, and raises
   NotImplementedError naming DuckDB when a complete sync exists. Every other name of the module raises.
   Without a sync ERPNext's snapshot reports then answer with their own "requires ... to be synced".
2. Refuse every report with `snapshot_report`. It would fail reports that stock answers without DuckDB.

**E. Prepared reports.**

1. *Stock's contract, both ways.* Chosen. The same rows, the same job
   (`frappe.core.doctype.prepared_report.prepared_report.generate_report`, `long`, stock's arguments), the
   same file format and the same `filters` text. Either side's worker runs a job of the other, and either
   side reads the result. RFrappe's worker needs `File.insert` for content that code supplies: this batch
   builds that part of File (private or public, on disk, no thumbnail) and `File.get_content`, also for
   `frappe.utils.file_manager.save_file`. A PDF is searched for scripts with pypdf, and a JPEG loses its Exif
   data with Pillow, stock's libraries and versions. A file whose transaction rolls back is removed where
   stock removes it. The rest of File keeps raising.
2. RFrappe queues but does not run them. A site with only RFrappe workers could never open a report that
   the timer of A switched.
3. A store of RFrappe's own. Stock could not read it.

A NotImplementedError while a prepared report is generated is stored on the document as its error, with its
text, as stock stores any exception (batch-5c-deviations.txt, 9). While a result is read it is raised again,
not shown as "render failed".

## Tests

- A: a Script Report that sleeps 17 s: `prepared_report` is 1 on another connection before it ends; one
  that ends early, one already prepared and one with the automation off leave the row alone. The
  thread's connection is closed. The same over HTTP with a worker killed at 16 s. No thread and no
  connection is left when the report raises, when the client disconnects, and when two slow reports of two
  sites run in one gthread worker.
- B: `run` sees the caller's uncommitted User Permission; a Script Report that calls `run`; one that
  raises after a write; a Query Report with a write, `INTO OUTFILE` and `__Auth`; `frappe.db.begin`
  replaced by a mock. `read_from_replica` pointed at the same server: one swap, primary restored.
- C: each side reads the other's `report_execution_time`; after stock's and RFrappe's whole-site clear
  both read 0.
- D: no sync, a pending one, a complete one, two complete ones.
- E: a transaction that rolls back after the file was written; four directions (queued by, run by, read by), the
  file's JSON equal; a result of another user; an error; a job that a stock worker runs for a DocType only RFrappe
  changed.
- Permissions: Has Role, Custom Role, reference DocType, User Permissions on Link columns, owner only,
  shares, masks, filters on unreadable values, export permission; each as Administrator, clerk and Guest.

Run by tools/db-diff --corpus desk5d_corpus, tools/report-timer (A), tools/report-cross (C, E) and tools/p3-serve.

## Questions the case list raised (2026-12-24)

1. RFrappe answers as stock does. Behaviour that equals stock's is not listed here.
2. Two Custom Reports that point at each other. Stock recurses until Python stops it. RFrappe raises the same
   RecursionError, perhaps after fewer calls, through its guard (crates/frappe-py/src/recursion.rs), so the number of
   statements differs. The transaction is rolled back as after any error, and the worker lives.

## Known differences

- `get_cached_value` of a Report or a User costs a select where stock's document cache is warm.
- `peak_memory_usage` of a prepared report is the worker's own.
- An export in the background (a report's or a list's) does not work yet in RFrappe's worker. The job is queued with
  stock's arguments, so a stock worker finishes it. RFrappe's makes the file, then raises NotImplementedError naming
  `frappe.sendmail`; the File row and the file are taken back, and an Error Log says so.

## What would reopen it

A report that must not share the caller's transaction; a stock change to the result file; a site where
`read_from_replica` is used with RFrappe under load; the DuckDB batch.
