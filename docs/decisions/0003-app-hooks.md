# 0003: How the Rust framework gets each app's hooks

Status: decided 2026-12-19 by debate (frappe-expert and rust-developer agreed in round 1).
Requirements: HOK-01, HOK-05, HOK-06; needed first by BOT-04 (Scheduled Job Type rows from
`scheduler_events`, records from `after_install` and `after_app_install`).
Builds on D8 (all of Frappe in Rust, thin Python layer only where the apps import or subclass
it) and D9 (Rust owns the order of the document steps).

## Question

Every app declares its hooks in `hooks.py`. ERPNext, CRM and HRMS are not modified. How does the
Rust framework get those values, and who merges and caches them?

## Decision

**Python reads `hooks.py`; Rust does everything after that.**

1. **One evaluator, in Python.** A single function does exactly what stock does for one app:
   import `<app>.hooks`, keep every member that is not a module, function or class and whose
   name does not start with `_`, in `inspect.getmembers` order, which is alphabetical
   (`frappe:frappe/__init__.py:991-1000`). Helper constants stay in, because apps read them as
   hooks (`erpnext:erpnext/hooks.py:406`, read at `erpnext:erpnext/controllers/queries.py:1104`).
   Values travel as a tagged tree (None, Bool, Int, Float, Str, List, Tuple, ordered Dict with
   any key), so tuples and tuple keys survive (`erpnext:erpnext/hooks.py:437,514-528,621`). Any
   other value type fails visibly, naming the app, the hook and the type.
2. **Where the evaluator runs.**
   - In processes that already host Python (web, workers), it runs in-process, so import-time
     behaviour is stock's.
   - Rust-native commands (the `rbench` CLI, install planning, a Rust-hosted scheduler) read a
     cached copy: one file per app, written by running the same function as
     `env/bin/python -m frappe._export_hooks`. The key is the app's git HEAD, a digest of
     uncommitted changes in the app package, and the Python and Frappe versions. The file is
     rebuilt on a key mismatch and by get-app, update, install-app, uninstall-app, migrate,
     build and clear-cache. It is never used in developer_mode, and never the source of truth.
3. **Rust resolves.** Rust (`frappe-core`) takes the app order from the site's installed apps,
   does stock's `append_hook` merge including its `TypeError` on a type clash
   (`frappe:frappe/__init__.py:1003-1006,1039-1057`), expands tuple keys in `doc_events`
   (`:966-980`), and keeps stock's three cache tiers (`:1022-1031`) with stock's invalidation
   points (`frappe:frappe/installer.py:424`, `frappe:frappe/cache_manager.py:24`), scoped to site
   and code revision (HOK-06). While `in_install_db` is set the result is empty (`:951`).
4. **`frappe.get_hooks` stays a patchable Python name.** In a Python-hosted process, a Rust
   consumer of a hook checks whether `frappe.get_hooks` is still the original function; if it
   has been replaced, Rust calls the current one. ERPNext's tests patch it and expect Frappe's
   own code to see the patch: `erpnext:erpnext/projects/doctype/project/costing/test_project_costing.py:226`
   patches `override_doctype_dashboards`, which Frappe's `Meta` reads
   (`frappe:frappe/model/meta.py:784`), and `Meta` is Rust under D8.
5. **Frappe's own hooks** are rebuilt as Rust data (D8). The Sentry condition in stock's file
   (`frappe:frappe/hooks.py:556-562`) is evaluated at process start. Our `frappe` package must
   report a 16.x `__version__`, because CRM switches overrides on it (`crm:crm/hooks.py:253-255`).

Hook values that name functions are dotted-path strings; Rust stores and orders them, and they
are resolved in Python when called.

## Evidence

- None of the four `hooks.py` files is plain literals: imports and an environment check in
  Frappe (`frappe:frappe/hooks.py:1,3,556-562`), a version branch in CRM
  (`crm:crm/hooks.py:1,253-255`), comprehensions, computed and tuple keys and helper lists in
  ERPNext (`erpnext:erpnext/hooks.py:406,437,533-536,621`).
- No environment-dependent value in the three apps' files (searched for `os.`, `getenv`,
  `environ`; only comments match). So a copy keyed by code revision and Frappe version loses
  nothing for the apps.
- Imported in the baseline bench, every value in the four files is str, number, bool, None, list
  or dict; no callables. Only tuple keys fall outside JSON.
- The apps reach the hooks module directly only in a test that reads it
  (`crm:crm/integrations/erpnext/test_utils.py:18,24`); the module stays importable unmodified.

These are readings of the pinned source, not test results. Nothing is "compatible" until the
probes below pass.

## Rejected

- **A. Rust parses `hooks.py`.** It cannot evaluate imports and `if` blocks, so it would fail on
  CRM, a required app, every time.
- **D. Static parse with a Python fallback.** The fallback fires for all four files; it is the
  decision above plus a second evaluator that can disagree.
- **Pure B, importing in Python on every read.** Every CLI command that needs hooks would start
  Python and import every app. It is kept where Python already runs (point 2).
- **Pure C, a snapshot as the only source.** Patches to `frappe.get_hooks` in tests would be
  invisible to Rust consumers (point 4), and Frappe's own environment check would freeze.

## Probes (to build with HOK-01)

- `get_hooks()` dump compared with stock per installation profile, after a worker restart and an
  app update: order, values, helper constants (`period_closing_doctypes` merged ERPNext then
  HRMS, `hrms:hrms/hooks.py:287`), CRM's constants.
- The cached copy compared with the in-process result for each profile; any difference makes the
  CLI command fail visibly.
- `get_hooks("scheduler_events")` during `in_install_db` returns `[]`.
- ERPNext's `test_project_costing` passes unmodified.

## What would reopen this

- A hook value that cannot be serialised, or one that changes between calls in the apps.
- An app that changes hook module attributes at run time outside tests.
- A measured cost of the exporter on the first CLI command that is not acceptable.
- A new app version whose `hooks.py` reads the environment.
