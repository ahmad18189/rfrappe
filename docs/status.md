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

## Not yet

- Serving requests, running jobs and the document lifecycle in Rust: today stock Frappe serves
  the sites that Rust builds.
- Installing ERPNext, CRM and HRMS on a Rust-built site.
- For the first gate (G1): site context (BOT-05), recovery (BOT-06), the runtime architecture
  (ARC) and workspace (ENV) requirements, and the verification cases of BOT-02 and BOT-03.

Don't run RFrappe on a production site.
