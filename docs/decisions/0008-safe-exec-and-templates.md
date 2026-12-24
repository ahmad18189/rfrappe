# 0008: Scripts, expressions and templates

Status: decided 2026-12-24 by debate (frappe-expert and rust-developer chose the same option in their
openings; the one claim they disagreed on, writes from templates, was settled from stock's source,
see Evidence). Corrected the same day, before anything was built on it, after the batch 1c case list was
checked against stock: which renders are flagged, one namespace per script, and Rust functions named by
a hook. Built and compared in batch 1c (docs/catalog/batch-1c.txt).
Requirements: BOT-03 (batch 1c), ARC-01, ARC-03, ARC-04, ARC-05.
Builds on decisions 0002, 0003, 0005 and 0006. Closes the open item "safe_eval in Rust or Python"
(batch 4b deviations, item 3).

## Question

`frappe.safe_eval`, `safe_exec` and `render_template` run code and templates that users write. Which
parts are Rust and which are Python: (1) keep RestrictedPython and Jinja2, the third-party libraries
stock calls, with Frappe's own part rebuilt around them; (2) evaluate `safe_eval`'s expressions in
Rust and keep RestrictedPython for scripts; (3) port the sandbox and the template engine?

## Evidence

- Stock pins both libraries (frappe:pyproject.toml:18, 32).
- ERPNext uses Jinja2 itself: it builds a `SandboxedEnvironment`, passes it to Frappe's `set_filters`
  and walks `jinja2.nodes` (erpnext:erpnext/setup/doctype/terms_and_conditions/
  terms_and_conditions.py:13-14, 63-66, 109-115), and catches `jinja2.TemplateError`
  (erpnext:erpnext/controllers/accounts_controller.py:918-926).
- Expressions work on live Python objects, documents and functions included
  (erpnext:erpnext/controllers/stock_controller.py:1711-1712;
  erpnext:erpnext/controllers/status_updater.py:266-276), and ERPNext reads the text of CPython's
  NameError (erpnext:erpnext/stock/doctype/quality_inspection/quality_inspection.py:466-471).
- Salary formulas do not use `safe_eval`. HRMS calls `eval` itself and takes only
  `UNSAFE_ATTRIBUTES` from Frappe (hrms:hrms/payroll/utils.py:118-160).
- Stock checks each statement that the query builder sends while a server script or a flagged render runs
  (frappe:frappe/query_builder/utils.py:229-256); `safe_render_flags` sets the flag
  (frappe:frappe/utils/jinja.py:271-283). The order of a document's statements
  can be observed in the open transaction (frappe:frappe/model/document.py:913-925, 2944-2949).
- `safe_exec` builds a new namespace for each script and writes into it
  (frappe:frappe/utils/safe_exec.py:113-131).
- Stock collects an app's `jinja` hooks with `isfunction` and by `__module__`
  (frappe:frappe/utils/jinja.py:252-260). A function exported from Rust fails that test and would
  disappear from templates without an error. An app's hook may name one of Frappe's own functions.

## Decision

**Option 1.** RestrictedPython and Jinja2 stay, called where stock calls them, as PyPika is (0006).
CPython compiles and evaluates.

- **Rust:** the guards' decisions (`_getattr_` for scripts and for expressions, `_getitem_`, `_write_`),
  the document attribute filter, the check for blocked syntax, the SQL check, removal of excluded
  utilities, argument scrubbing, URL checks, the enable flags, the order of steps in
  `render_template`, and the bodies of `jinja_globals`. Exception classes and texts are stock's.
- **Python:** the subclasses of library classes (`FrappeTransformer`, `FrappePrintCollector`, the
  sandbox environment, the request adapters), `NamespaceDict`, `SafeDoc`, the name tables and
  namespace builders, the frames that call `eval` and `exec` under stock's file names
  (`<serverscript>`, `<safe_eval>`), and the flag counters in a `finally`. Every function Frappe's
  own `jinja` hook names is a Python `def`. When an app's hook names a function that is a plain
  function in stock and Rust in RFrappe, RFrappe's collector delivers it under stock's name; what
  stock drops (classes, builtins, imported functions) stays dropped.

**Writes while a script or template runs.** One check in one place answers for every write, whatever
builds its SQL. It refuses what stock refuses, at the same statement and in the same order, and the flag
is set where stock sets it. Each kind of write is compared with stock.

**What the guards see on Rust objects.** The public names of every class a script or template can
reach are a subset of stock's. A tool walks both namespaces through the script guard and through
Jinja's own lookup and fails on any path that only RFrappe has. RFrappe's `Meta` is not a
`BaseDocument`, so the document filter names it explicitly.

**Names not built yet** are placeholders in the namespace only, never in the module they imitate, or
the walk would count them. A placeholder raises NotImplementedError and first records its name in
Rust and in the log, because a script can swallow an exception and `render_template` rewrites its
message; the comparison harness fails on any record. A reachable Rust class raises
NotImplementedError for a stock name it lacks. `get_safe_globals` is not counted as done while a
name the apps' scripts, templates or expressions use is a placeholder.

**Caches.** Per site, on stock's keys, times and sizes: the loader, the base environment and compiled
code. Per request, on `frappe.local`: the template environments and the namespace in them, which
holds methods bound to that request's database. Each script gets a new namespace, so that one script
cannot change the next. Nothing is held in Rust across `eval`, `exec` or `render` (ARC-04).

## Tests

- The refusals: each known way out of the sandbox is refused on both sides with the same class and
  text (dunder attributes, items and filters, format strings, generator frames, imports, writes to
  classes and modules).
- Writes from a script, from a function in it and from each kind of render, through the query builder and
  through documents, with table fields, trees, comments and tags: the same answer and the same rows as in
  stock.
- An app's hook that names a Rust function: delivered as in stock.
- Two scripts in one request, the first with `restrict_commit_rollback`: the second has `commit`.
- The namespace walk described above.
- The expression and template forms the apps use, and ERPNext's 63 and HRMS's 8 Jinja print formats
  as far as they can be rendered without the apps installed.
- Two tenants alternating in one worker; a render that starts another render, on one connection.
- `server_script_enabled` set only in the site's own config: refused, as in stock.

## Rejected alternatives

- Expressions in Rust: every operand is a Python object, so each step calls CPython anyway; the
  error texts are read by an app; and two sandboxes would have to be kept equal. The measured saving
  is at most about 22 microseconds an expression, of which most is stock's repeated syntax check.
- A Rust template engine and sandbox: ERPNext uses Jinja2 directly.
- Leaving a missing name out of the namespace: scripts get `None` and templates get an empty text,
  so the gap would not show.

## Known differences

- A database method used after its request has ended: stock reconnects, RFrappe raises.

## What would reopen it

A measured `safe_eval` cost that matters on a real operation; a process without CPython that must
evaluate a condition; RestrictedPython dropping the Python version in use; or an owner decision that
the all-Rust rule also covers third-party libraries, which would reopen 0006 too.
