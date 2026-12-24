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
    ERPNext, CRM and HRMS import, 674 are built and compared and 131 are still missing (784 at M4);
    of the 65 routes they call, 38 are and 27 are missing (`tools/bot03-walk`; first run in
    [evidence/m4](../evidence/m4/README.md), step 21). The walk itself resolves 688 names and 39
    routes: 14 names and 1 route exist but are not counted, because their main use or one that an app
    makes of them is not built, or because they belong to a later batch.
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
    - Batch 4b, documents (rest): the mapper (`get_mapped_doc`, `map_doc`, `map_docs`,
      `map_child_doc`), rename (`rename_doc`, `bulk_rename`, link fields, `rename_field`,
      `update_linked_doctypes`), linked-document checks, workflow (`apply_workflow`,
      `get_transitions`, `get_workflow_name`, workflow state on save and cancel, Workflow
      Action documents), user settings, fetch values, `create_entity_file_map`/`get_doc_files`,
      Comment and `publish_realtime`, `clear_doctype_notifications` over every app's
      `notification_config` (before, any app's config, ERPNext's included, made every save raise),
      26 import names and 5 routes (walk 478 of 805 imports, 9 of 65 routes): `tools/db-diff
      --corpus docs4b_corpus`, 227 cases (97 of the builder, 130 of QA's), 210 the same in each of
      a cold and a warm pass (420 of 454); the 17 others are all expected NotImplementedError,
      with no harness error now that a fault in test code counts as one (shared `workflow`,
      `_user_settings`, `notifications::` and `notification_config` keys per decision 0005's
      batch 4b amendments) ([batch-4b.txt](catalog/batch-4b.txt),
      [deviations](catalog/batch-4b-deviations.txt), 24-49 for QA's cases). Pair C only. Not
      built: safe_eval conditions and expressions, transition tasks, workflow emails, the
      Workflow controller's save, renaming a DocType, autoincrement naming, Report Builder
      rewrites in rename_field, `create_entity_file_map` and `get_doc_files` over Frappe's own
      module files.
    - Batch 5a, desk: query helpers and notification counts: `frappe.desk.reportview`
      (`get`, `execute`, `get_filters_cond`, `delete_items`/`delete_bulk` with stock's RQ
      payload), `frappe.desk.calendar` (`get_event_conditions`, `get_events`), `make_tree_args`,
      `frappe.desk.search` (`search_link`, `search_widget`, `get_std_fields_list`),
      `get_notifications` and `clear_notifications`, Dashboard Chart's `get_result`, Event's
      `get_events`, `frappe.client.get_list` and `/api/resource` lists, with `read_only`,
      `http_cache` (Cache-Control compared over HTTP), `get_user()`/`UserPermissions`,
      `only_for`, `user_query` and the Event, Communication, Workflow Action, Contact and
      Address permission handlers; 17 import names and 3 routes (walk 495 of 805 imports, 12 of
      65 routes), and, from QA's review, the whitelist's argument type validation (stock's
      `validate_argument_types`, pydantic's TypeAdapter, stock's annotations on every whitelisted
      function RFrappe defines) and a 500 that no longer leaves its connection open:
      `tools/db-diff --corpus desk5a_corpus`, 150 cases (QA's 114, 17 request-mode cases, the
      builder's 9, 10 run again warm), 145 the same in each of a cold and a warm pass (290 of
      300), 0 harness errors; `tools/p3-serve`, 70 calls the same, 8 known calls counted as
      differences, no ARC check failing
      (shared `notification_count:`, `user_doc`, `active_domains` and `active_modules` keys per
      decision 0005's batch 5a amendment) ([batch-5a.txt](catalog/batch-5a.txt),
      [deviations](catalog/batch-5a-deviations.txt)). Pair C only. Not built: the
      legacy `DatabaseQuery`, `add_total_row` (DuckDB), `with_link_titles`, `expand`, a
      `respond_as_web_page` page over HTTP (an open question on RFrappe's request cycle), the
      User controller's writes.
    - Batch 5b, desk: assignments, notification log, comments, tags and likes:
      `frappe.desk.form.assign_to` (`add`, `_add`, `remove`, `clear`, `close_all_assignments`,
      `set_status`, `close`), `enqueue_create_notification` (stock's RQ payload) and
      `make_notification_logs`, `notify_mentions`, `add_tag`, `form.utils.add_comment`,
      `EventNotifications`, `share.add_docshare` (its share check as the session user), with the
      ToDo, Notification Log, Notification Settings, Tag, Tag Link, DocShare, Document Follow and
      Version controllers and permission handlers, and on the save path `fetch_from`,
      `_sanitize_content`, `reset_seen`, the shared `global_search_queue`, the delete feed and a
      Comment's website cache clear; 16 import names and 8 routes (walk 511 of 805 imports, 20 of
      65 routes): `tools/db-diff --corpus desk5b_corpus`, 175 cases (QA's 154, the builder's 14
      with 7 run again warm), 169 the same in each of a cold and a warm pass (338 of 350), 0
      harness errors; `tools/p3-serve`, 103 calls the same (all 38 of QA's 5b calls, 5 of them
      known calls whose stock answer is a 5xx), 13 known calls counted as differences with their
      failed checks, make_notification_logs run by the other implementation's worker on both
      sides (decision 0005's batch 5b amendment) ([batch-5b.txt](catalog/batch-5b.txt),
      [deviations](catalog/batch-5b-deviations.txt)). Pair C only. Closes batch 4b's "qa4b
      rename merge assignments". Not built: the notification email (fails visibly when an
      outgoing account exists), File (data URIs in comments), Version's `get_formatted` for
      Time, numeric and Markdown types. Final QA review 2026-12-21: commit-ready, no
      blockers; it reproduced the evidence and found no ARC-03 leak after the 5xx calls (one
      gunicorn worker per side, 0 DB sockets after every call).
    - Batch 5c, desk: form load, docinfo, linked documents, open counts and bulk actions:
      `frappe.desk.form.load` (`getdoc`, `get_docinfo`, `get_attachments`),
      `frappe.desk.form.linked_with` (`get_submitted_linked_docs`, `cancel_all_linked_docs`,
      `get_linked_fields`, `get_child_tables_of_doctypes`), `get_open_count`, `queue_submission`,
      `publish_progress`, the bulk submit, cancel and update route, with the form's meta (scripts,
      print formats, dashboard, workflow), Property Setter and Custom Field rules, permission levels
      and masks on a document, document locks, View Log and the callbacks after a response (shared
      meta and form caches per [decision 0007](decisions/0007-form-load-caches-and-after-response.md));
      12 import names and 3 routes: `tools/db-diff --corpus desk5c_corpus`, 256 cases (QA's 209, the
      builder's 36, 11 run again warm), 237 the same in each of a cold and a warm pass (474 of 512), 0
      harness errors; `tools/p3-serve`, 84 of the batch's 98 calls the same, 14 known calls counted
      as differences (12 of them calls stock answers with a 5xx); `tools/form-cross`, 22 of 22 cases
      with stock and RFrappe on one site and one Redis ([batch-5c.txt](catalog/batch-5c.txt),
      [deviations](catalog/batch-5c-deviations.txt), [evidence](../evidence/bot03-5c/)). Pair C only.
      Not built: the form files of Frappe's own DocTypes, so `getdoctype` and `get_meta_bundle` are
      not counted and the desk form of a core DocType such as ToDo or User does not open; the Error
      Log snapshot of a 5xx answer; `/api/v2`.
    - Batch 1b, the data-and-jobs half of the rest of `frappe.utils`: nested sets (`NestedSet`,
      `rebuild_tree`, `get_descendants_of`), background jobs (`enqueue` with `job_id` and
      `deduplicate`, `is_job_enqueued`), the scheduler's state, global search, `redis_cache`,
      `frappe.cache` with stock's own methods, passwords, xlsx files, goals and formatters, with User
      Permissions on a tree and every statement through one function, so that a lost lock raises
      stock's error; 63 import names and 1 route: `tools/db-diff --corpus utils1b_corpus`, 318 cases,
      302 the same in each of a cold and a warm pass (604 of 636); `tools/cross1b`, one side writes and
      the other reads, 24 of 25; `tools/utils-diff`, 4,869 of 4,869 calls the same; `tools/p3-serve`,
      37 of the batch's 42 calls the same, 5 known calls counted as differences
      ([batch-1b.txt](catalog/batch-1b.txt), [deviations](catalog/batch-1b-deviations.txt),
      [evidence](../evidence/bot03-5c/)). Pair C only. Not counted, because their main use is not
      built: `add_role`, telemetry's `capture`, `FrappeWorker`, `File`, `clear_defaults_cache` and
      `frappe.sessions`.
    - Fix, found while 5c and 1b were merged: a request with deeply nested filters or fields could end
      a web worker, because a Rust function that calls itself has no limit of its own. Those that
      read a value from outside now stop with RecursionError, as Python's do: the query engine's
      readers of filters, fields and child queries, the conversion of JSON, hook and context values,
      and bulk delete. A size or number past its range (a naming series of 65,536 digits, a precision, a
      string length, a date) now raises the error stock raises instead of a panic, and release builds
      check for overflow too. `tools/deep-values` checks the nesting, by HTTP and in process: 1,138 of
      1,162 cases the same, no worker lost (92 cases lost one before), and `tools/utils-diff` and the
      corpora check the sizes ([deep-values.txt](catalog/deep-values.txt)).
    - 5c, 1b and the fix were compared in one run on the merged tree
      ([evidence/bot03-5c](../evidence/bot03-5c/)), on x86-64 under WSL2, with debug builds.
      The release build was covered by the security review's own requests only: deeply nested
      values, a sweep of the endpoints, oversized integers, and a sweep as Guest with `select` and with
      `read` permission, together 136,911 requests with no worker lost and no panic; a part of the
      answers was compared with stock ([deep-values.txt](catalog/deep-values.txt)). In the counted run
      no ARC check fails but the known one on stock's side ("q5c-late-base"). Two more had failed on
      stock's side in a trial run before it: likely cause, not proven, a probe outside the run that
      filled the machine's memory. The earlier batches did not regress.
    - Batch 1c, the second half of the rest of `frappe.utils`: Jinja templates (`render_template`,
      `validate_template`, `get_jenv`) on Jinja2's own sandbox, server scripts and expressions
      (`safe_exec`, `safe_eval`, `get_safe_globals`) on RestrictedPython, sign-in links
      (`get_oauth2_authorize_url`, `get_oauth_keys`), `file_manager.get_file`, `print_language`, the
      checks before a print, and `get_site_config`
      ([decision 0008](decisions/0008-safe-exec-and-templates.md)). An attribute that a stock object
      has and RFrappe's lacks raises NotImplementedError in a script or a template instead of
      looking empty.
      22 import names: `tools/db-diff --corpus utils1c_corpus`, the cases that read, 479 of 542 the
      same over a cold and a warm pass (271 cases); `--corpus utils1c_writes_corpus`, those that
      write, 382 of 478 (239 cases); most of the others raise an expected NotImplementedError;
      `tools/p3-serve`, 24 of the batch's 33 calls the same, 9 known calls counted as differences
      ([batch-1c.txt](catalog/batch-1c.txt), [deviations](catalog/batch-1c-deviations.txt),
      [evidence](../evidence/bot03-1c/)). Pair C only. No PDF was ever rendered: the ten cases that
      need a renderer were not compared. Not counted, because their main use is not built:
      `save_file` and `remove_file` (they need the File document; counted since batch 5d), `get_pdf`, `download_pdf`,
      `get_traceback` and `execute_cmd`. Not built: `frappe.get_print`, the website's router
      (`get_html_for_route`), the Server Script controller.
    - 1c was compared in one run on the tree merged with 5c and 1b
      ([evidence/bot03-1c](../evidence/bot03-1c/)), on x86-64 under WSL2, with debug builds;
      `tools/p3-serve` and `tools/deep-values` ran on a release build too, with the same result step
      by step. The earlier batches did not regress. One more ARC-03 check fails than before the
      merge, on stock's side only.
    - Batch 5d, desk: query reports, prepared reports, and the exports of reports and lists. A gap first:
      "Export in Background", a checkbox of the desk's export dialog, ends in NotImplementedError until
      `frappe.sendmail` is built; no code of ERPNext, CRM or HRMS at the pinned commits asks for it.
      Built: `frappe.desk.query_report` (`get_report_doc`, `get_reference_report`, `run`,
      `get_filtered_data`, `export_query`) for Query, Script, Report Builder, custom and snapshot
      reports, with the filters by user, totals and columns; `reportview.export_query`; CSV and Excel
      files; the timer that turns a slow report into a prepared one, prepared reports with their worker
      job, inserting, saving and deleting a File, virtual fields, the access and permission logs
      ([decision 0009](decisions/0009-reports.md)). 13 import names, `save_file` and `remove_file` of
      batch 1c among them (619 are counted without these two), and 1 route:
      `tools/db-diff --corpus desk5d_corpus`, 531 of 566 the same over a cold and a warm pass (283
      cases); `--corpus desk5d_prepared_corpus`, 155 of 182 (91 cases); all but 6 of the 62 others
      differ in statements only. Batch 1c's cases that waited for File: `utils1c_files_corpus`, 66 of 72, the
      others in statements only. `tools/p3-serve`, 94 of the batch's 108 calls the same, 14 known calls
      counted as differences; stock and RFrappe on one site, one Redis and one queue: `tools/report-cross`,
      22 of 24 (the two are the mail of a background export), and `tools/desk5d_prepared_cross.py`,
      48 of 48; `tools/report-timer`, 8 of 8
      ([batch-5d.txt](catalog/batch-5d.txt), [deviations](catalog/batch-5d-deviations.txt),
      [prepared reports](catalog/batch-5d-prepared.txt) and
      [their deviations](catalog/batch-5d-prepared-deviations.txt), [evidence](../evidence/bot03-5d/)).
      Pair C only. Not built: the scripts and modules of Frappe's own reports, writing a standard
      report's files in developer mode, reading a DuckDB copy, moving a File between public and private,
      thumbnails and unzip. Not compared: a mail that is sent, printing, a real replica.
    - 5d was compared in one run on the tree merged with 5c, 1b and 1c
      ([evidence/bot03-5d](../evidence/bot03-5d/)), on x86-64 under WSL2, with debug builds;
      `tools/p3-serve` and `tools/deep-values` ran on a release build too, with the same result step
      by step. The earlier batches did not regress; one case of `tools/deep-values` (1,140 of 1,162, as
      before) was compared with 14 GB of memory for the container, because stock's process reached the
      limit of 8 GB there. No ARC check fails on RFrappe's side of `tools/p3-serve`; the three that fail on
      stock's side had failed before the merge.
    - Batch 5e, desk: what the apps' own setup calls of Frappe's, and the rest of the calendar's events.
      A gap first. `make_records` is not counted: it raises NotImplementedError at HRMS's Email
      Account record until that controller is built; the Email Templates of ERPNext and HRMS go
      through. `add_all_roles_to` gave the roles to Administrator and Guest only; since batch 6b1,
      which has the Contact controller that saving a user needs, it gives them to any user.
      Built: `install_fixtures._`, `update_genders`, `update_salutations`, `make_records`,
      `add_all_roles_to`, `update_global_search_doctypes`, `quick_kanban_board` and
      `convert_fixtures.export_path`, with the controllers they reach (a User's save, Gender,
      Salutation, Print Heading, UTM Source, Address and Email Template, Global Search Settings,
      Kanban Board), the Password fields of a save, `frappe.clear_cache(doctype=)`, setting and
      clearing defaults, and Event's permission handlers
      ([decision 0005](decisions/0005-shared-redis-cache-tier.md), its batch 5e amendment). 7 import names
      are counted: `tools/db-diff --corpus desk5e_corpus`, 438 of 466 the same over a cold and a warm pass (233
      cases); stock and RFrappe on one site and one Redis: `tools/form-cross --cases
      desk5e_cross_cases`, 30 of 31 (the other is a user with a Contact)
      ([batch-5e.txt](catalog/batch-5e.txt), [deviations](catalog/batch-5e-deviations.txt),
      [evidence](../evidence/bot03-5e/)). Pair C only. Not built: `setup_complete` and the rest of
      the setup wizard, the sidebars, saving an Event, inserting, renaming or deleting a User.
      Not compared: `quick_kanban_board` over HTTP, which no app calls, and records of the apps' own
      DocTypes.
    - 5e was compared in one run on the tree merged with 5d and the batches before it
      ([evidence/bot03-5e](../evidence/bot03-5e/)), on x86-64 under WSL2, with debug builds;
      `tools/p3-serve` and `tools/deep-values` ran on a release build too. The earlier batches did
      not regress: two cases of 5d and one of 1b became the same, one other of 1b differs by a
      statement ([deviations](catalog/batch-5e-deviations.txt), 12). In the release run of
      `tools/deep-values` stock's process reached the limit of 8 GB in one case more, as in 5d.
    - Batch 6a, core: defaults, sharing and user permissions. Built: `frappe.defaults` whole and
      `frappe.db.set_default`; `frappe.share.add`, `remove` and `get_users`; `clear_doctype_map`; the users
      of a role; `add_user_permission`, `remove_user_permission`, `clear_user_permissions_for_doctype` and
      `add_user_permissions` with User Permission's controller and its message to the browser;
      `frappe.get_desk_link` ([decision 0005](decisions/0005-shared-redis-cache-tier.md), its batch 6a
      amendment). 21 import names are counted: `tools/db-diff --corpus perm6a_corpus`, 280 of 284 the same
      over a cold and a warm pass (142 cases), as Administrator, a System Manager, a clerk, a website user
      and Guest; stock and RFrappe on one site and one Redis, one writing and the other reading:
      `tools/perm-cross`, 30 of 30; over HTTP 70 of the 73 calls "q6a-*" of `tools/p3-serve` (the other
      three answer 500) ([batch-6a.txt](catalog/batch-6a.txt),
      [deviations](catalog/batch-6a-deviations.txt), [evidence](../evidence/bot03-6a/)). Pair C only. Not
      built: changing a DocType's permissions (`add_permission`, `update_permission_property`,
      `setup_custom_perms`, `reset_perms`: a later batch), `frappe.share.set_permission`, sharing a chat,
      saving a Role, the list page of User Permission. Not compared over HTTP: a System Manager who is not
      Administrator.
    - 6a was compared in one run on the tree merged with 5e and the batches before it
      ([evidence/bot03-6a](../evidence/bot03-6a/)), on x86-64 under WSL2, with debug builds;
      `tools/p3-serve` and `tools/deep-values` ran on a release build too. The earlier batches did not
      regress: two cases of 1c (`frappe.db.set_default` in a template and in a script) and two refused
      calls of `tools/p3-serve` became the same. In one case of `tools/deep-values` ("main as_json deep")
      stock's process reached the limit of 8 GB in the release run, as in 5e, and both sides' processes
      in one of two debug runs.
    - Batch 6b2, core and the routes: what a client calls. Built and served over HTTP:
      `frappe.client.get_count`, `get_value`, `get_single_value`, `has_permission`, `get_doc_permissions`
      and `save`, `get_logged_user`, `get_apps`, `get_timezones` and `download_file`, 10 routes; the call of a
      document's own whitelisted method, as `run_doc_method` and as
      `/api/v2/document/<doctype>/<name>/method/<method>`; `Document.discard`; answers that are files or CSV;
      and 10 small names (`frappe.N_`, `local_cache`, `safe_encode`, `get_message_log`, `frappe.types.DF`,
      `get_country_info`, `month_map` and others). 11 import names and 10 routes are counted: `tools/db-diff
      --corpus client6b2_corpus`, 1,800 of 1,804 the same over a cold and a warm pass (902 cases), as Administrator, a
      System Manager, two clerks, a website user and Guest: documents of others, documents shared with nobody,
      private files, permlevel and masked fields, child tables, Singles, every form of the filters, methods that
      are not whitelisted, GET where the method takes POST; stock and RFrappe on one site and one Redis:
      `tools/form-cross --cases client6b2_cross_cases`, 8 of 8; over HTTP the 309 calls "q62-*" of
      `tools/p3-serve`, 288 of them the same ([batch-6b2.txt](catalog/batch-6b2.txt),
      [deviations](catalog/batch-6b2-deviations.txt), [evidence](../evidence/bot03-6b2/)). Pair C only. Not
      built: signing in, browser sessions and their csrf token (every call has a token or is Guest's), the answer
      to an error of status 5xx, the rest of `/api/v2`, the condition for lists of File. Not compared: OAuth
      bearer tokens, and the document methods of the apps themselves, whose call shapes the fixture has.
    - 6b2 was compared in one run on the tree merged with 6a and the batches before it
      ([evidence/bot03-6b2](../evidence/bot03-6b2/)), on x86-64 under WSL2, with debug builds;
      `tools/p3-serve` and `tools/deep-values` ran on a release build too. The earlier batches did not
      regress: one case of 1c (`frappe.client.get_value` in a script), one call of `tools/p3-serve` (a
      `cmd` that names no method) and one case of `tools/cross1b` (a job of Frappe's own) became the same.
      In the release run of `tools/p3-serve` one count of the connections at a probe (ARC-03) was one too
      high on RFrappe's side, after "q6a-clear-guest", as four were on stock's; it was not so in the debug
      run, nor in three more runs of batch 6a's calls on the release build.
      `tools/cross1b` and `tools/cache-0005` had started RFrappe by a fixed path, which in 6a's run held an
      older tree; they now take the Python to run and print the code it has, and both ran again here, on
      the tree that has 6a in it.
    - Batch 6b1, core: Contact, Address and Dynamic Link, and what the apps call of them. Built: the
      controllers of Contact, Address, Contact Email, Contact Phone and Dynamic Link; `get_default_contact`,
      `get_full_name`, `get_address_display` and its list, `get_address_templates`, `get_company_address`,
      `get_default_address`, `render_address`, `load_address_and_contact`, `delete_contact_and_address` and
      `deduplicate_dynamic_links`; the routes `get_contact_details`, `get_address_display` and
      `get_default_address`; the save of any User, with the Contact it makes, his Role Profiles, his email
      accounts, and the end of his sessions when he is disabled; child tables that are computed, as a user's
      open sessions; the file of an Attach field; an app's own controller (`override_doctype_class`,
      `extend_doctype_class`); a save's messages in the user's language. 14 import
      names and 3 routes are counted: `tools/db-diff --corpus contacts6b1_corpus`, 198 of 198 the same over a
      cold and a warm pass (99 cases), as Administrator, a System Manager, a sales user, a clerk, a website user
      and Guest; stock and RFrappe on one site and one Redis: `tools/form-cross --cases contacts6b1_cross_cases`,
      18 of 18; over HTTP 66 of the 68 calls "b6b1-*" of `tools/p3-serve` (the other two answer 500)
      ([batch-6b1.txt](catalog/batch-6b1.txt), [deviations](catalog/batch-6b1-deviations.txt),
      [evidence](../evidence/bot03-6b1/)). Pair C only. Not built: inserting, renaming and deleting a User, a new
      password, a user who disables himself, a Contact's card (vCard), sending a Contact to Google, the list of
      addresses on a website page. Not compared: the apps themselves, whose calls are made with the fixture's
      DocTypes in the place of Customer, Supplier, Company and Lead.
    - 6b1 was compared in one run on the tree merged with 6b2 and the batches before it
      ([evidence/bot03-6b1](../evidence/bot03-6b1/)), on x86-64 under WSL2, with debug builds;
      `tools/p3-serve` and `tools/deep-values` ran on a release build too. The earlier batches did not
      regress: 11 cases of 5e and the 5 of 1b's `add_role`, which had waited for the save of a user, give what
      stock gives. One case of 1b (`site_age`) failed its own check, on both sides alike: it takes the
      database's day for the site's, and from 18:30 to 24:00 UTC they are two days. `tools/p3-serve` ran again
      on the same code, after it learned to compare the fields of a document in a queued job; one count of the
      connections at a probe (ARC-03) was one too high on RFrappe's side in the debug run, after
      "b6b1-user-disabled-changed", and not in the release run.
      Known and not closed: a user who saves himself again within 5 ms of the answer to a save that changed
      nothing can get a visible error 500 on the second save (79 of 160 on the release build, 0 of 160 in
      stock); nothing of the refused save is stored, and sent once more it goes through (deviation 11).
    - Next: what is left of desk (the setup wizard, the sidebars), then the rest of core.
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
- Runs on Linux only so far: arm64, and x86-64 under WSL2 since batch 5c.

Don't run RFrappe on a production site.
