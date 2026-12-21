# Status

RFrappe is beta and early. Nothing here is "compatible" until it has been compared with stock
Frappe 16.66.0 (the commits pinned in [baseline.json](../baseline.json)); each result below links
to its evidence. RFrappe was split out of [rbench](https://github.com/ahmad18189/rbench), the
Rust Bench CLI, on 2026-12-19, with its history.

## Done

- **Python boundary (M3).** All of Frappe is rebuilt in Rust, with a thin Python layer where the
  apps import or subclass it. Rust owns the order of the document steps and calls each back
  through the Python object, so app overrides still run
  ([decision 0002](decisions/0002-document-lifecycle-ownership.md)). Python reads `hooks.py`
  and Rust does everything after that ([decision 0003](decisions/0003-app-hooks.md)). The
  prototype runs on mysqlclient and PyMySQL with the same results as stock `frappe.db.sql`
  ([evidence/m3-2](../evidence/m3-2/README.md)).
- **An empty site (M4).** On an empty database, Rust builds the same 293 tables and 4,591
  metadata rows as a stock install, and all of Frappe's install-time records: every table has as
  many rows as stock's, and every compared row is identical. `frappe-new-site` creates the
  site's folders, config, encryption key, database and user. A site created and built by Rust,
  served by stock Frappe, signs in, completes setup and boots into Desk as a stock site does
  ([evidence/m4](../evidence/m4/README.md)).
- **Recovery (BOT-06).** `frappe-new-site --install` builds a site out of sight in
  `sites/.provisioning/`, keeps a journal of each stage beside it, and moves the site in only
  when it is whole. A build killed halfway is invisible to Frappe; `--recover --retry` finishes
  it and `--recover --cleanup` removes only what it made, leaving other sites untouched. Stock
  Frappe, killed the same way, leaves a half-built site that it opens with 53 of 333 DocTypes
  ([evidence/m4](../evidence/m4/README.md), step 22).
- **The first gate (G1), first part.** BOT-01 (site creation), BOT-02 (the first schema
  operations: the same 359 as stock, in the same order), BOT-04 (Administrator, Guest and setup)
  and BOT-06 (recovery) have passed: each compared with stock, recorded and signed off by the
  project owner on 2026-12-19. rbench's
  [G1 results](https://github.com/ahmad18189/rbench/blob/main/requirements/g1-results.md) have
  where every G1 requirement stands.

## Not yet

- Serving requests and running jobs in Rust: today stock Frappe serves the sites that Rust
  builds. The document lifecycle of one DocType runs in Rust (M5, below).
- Installing ERPNext, CRM and HRMS on a Rust-built site.
- For G1:
  - **BOT-03 fails.** Every DocType the apps link to is there. Of the 805 framework names
    ERPNext, CRM and HRMS import, 353 are still missing (784 at M4), and so are 61 of the 65
    routes they call (`tools/bot03-walk`; first run in [evidence/m4](../evidence/m4/README.md), step 21).
    It is being built area by area, each batch compared call by call with stock (SQL text and
    parameters, typed results, full database log):
    - Batch 1a, 131 `frappe.utils` names: `tools/utils-diff`, 4,408 of 4,408 calls the same
      ([docs/catalog/batch-1a.txt](catalog/batch-1a.txt)).
    - Batch 2a, 111 query builder and `frappe.db` names on Frappe's own PyPika fork
      ([decision 0006](decisions/0006-query-builder.md)): `tools/db-diff`, 182 of 182 the same
      ([batch-2a.txt](catalog/batch-2a.txt), [deviations](catalog/batch-2a-deviations.txt)).
    - Batch 2b, the query engine behind `get_all`, `get_list` and `get_value`: `tools/query-diff`,
      161 of 166 the same at the time ([batch-2b.txt](catalog/batch-2b.txt),
      [deviations](catalog/batch-2b-deviations.txt)).
    - Batch 3, permissions (roles, Custom DocPerm, owner rules, user permissions with strict
      mode, sharing, permission levels, masking, the permission hooks) in the engine and
      `frappe.get_list`: `tools/query-diff`, 249 of 249 the same as Administrator, a restricted
      user and Guest, on a cold and a warm cache ([batch-3.txt](catalog/batch-3.txt),
      [deviations](catalog/batch-3-deviations.txt)).
    - Batch 4a, documents (core): naming (all 12 `frappe.model.naming` names, series counters
      and their revert), document load and save of Singles and by filters, lazy child tables,
      cached documents and values, copy, bulk insert, precision, the dynamic link map, the model
      constants and `frappe.client` get/insert/set_value/delete, 43 names: `tools/db-diff
      --corpus docs_corpus`, 276 of 276 the same over a cold and a warm pass (138 cases, QA's 52
      among them; shared `dynamic_link_map::` key per decision 0005's batch 4a amendment), and
      `tools/m5-lifecycle` and `tools/p3-serve` now compare statements by full text, both the same
      ([batch-4a.txt](catalog/batch-4a.txt), [deviations](catalog/batch-4a-deviations.txt)).
      Pair C only. Not resolved: `frappe.client.get_list`, the legacy
      `frappe.model.db_query.DatabaseQuery`, `frappe.model.trace.traced_field_context`.
    - Next: DuckDB, the rest of documents, and desk.
  - Site context (BOT-05) and package identity (ARC-02) are recorded (2026-12-20,
    [decision 0004](decisions/0004-site-context-and-package-identity.md),
    [evidence/bot-05](../evidence/bot-05/summary.txt), [evidence/arc-02](../evidence/arc-02/summary.txt)),
    ARC-02 passed, signed off by the owner on 2026-12-20. BOT-05 is not signed off: it does not
    cover patch execution yet.
  - M5, one DocType's lifecycle driven by Rust (decision 0002), matches stock Frappe 16.66.0
    on 33 of 33 steps ([evidence/m5-r3](../evidence/m5-r3/summary.txt), stock contract in
    [contracts/m5-lifecycle.md](contracts/m5-lifecycle.md)).
  - Piece 3 serves requests through Frappe's gunicorn fork and runs jobs through rq, with the
    request cycle and job execution in Rust ([contracts/p3-requests-jobs.md](contracts/p3-requests-jobs.md),
    decision 0005 for the shared Redis cache). `tools/p3-serve` compares two stock and two RFrappe
    tenants with 0 differences ([evidence/p3-r2](../evidence/p3-r2/run.txt)). ARC-01, ARC-03,
    ARC-04 and ARC-05 passed, signed off by the owner on 2026-12-20 (pair C).
  - ARC-06 (independence) needs the runtime. What RFrappe does not
    build yet on the lifecycle path raises NotImplementedError where stock would act.
  - Pair C, stock `bench new-site` creating a replacement site, needs `frappe.commands` in
    Python, which comes with the runtime.
- Runs on Linux arm64 only so far.

Don't run RFrappe on a production site.
