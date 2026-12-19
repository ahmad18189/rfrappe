# 0001 HTTP serving and worker hosting

Date: 2026-12-15. Status: adopted; prototype built and probed the same day (see Prototype results).
Participants: `frappe-expert`, `rust-developer` (two rounds, agreement reached).

## Question

Which component accepts HTTP connections and hosts the CPython workers that run app code?

Requirements: ARC-01, ARC-03, ARC-04, ARC-05, ARC-06, API-01, API-03, DBQ-01, JOB-02, NFR-02, NFR-03.

## Decision

Python-hosted workers. A pre-fork WSGI server runs worker processes; each imports the replacement
`frappe` package, whose core is a Rust extension module.

1. `frappe.app:application` stays a Werkzeug WSGI callable and `frappe.app.serve` stays. Apps
   receive a genuine `werkzeug.wrappers.Request` and may return a `werkzeug.wrappers.Response`.
2. Rust state is keyed to the Python context (a handle held in the `ContextVar` behind
   `frappe.local`), not to the process or thread.
3. The connection and its transaction belong to the `Database` object. `frappe.local.db` is
   rebindable and a second `frappe.connect()` in one context is legal. Rust owns the lease and the
   transaction state of each such object.
4. One terminal commit or rollback per request at the reference point, before the body is returned.
   The connection is held until `frappe.destroy`, which runs after the after-response callbacks.
5. The extension is inert at import (no socket, thread, runtime or pool) and safe across fork,
   including fork after use. Workers use a blocking driver; no async runtime in worker processes.
6. Production runs sync workers only. Threaded `bench serve` is kept only once the threaded ERPNext
   test below passes; until then the deviation is recorded.
7. First prototype: the Python driver is the single connection owner, driven by Rust through
   callbacks. A native Rust driver replaces it only after differential comparison (SRS p.16).
8. A Rust panic is caught at the boundary and raised as a Python exception; an abort kills one
   worker, which the master replaces.

## Evidence

Read from the pinned source and re-checked when recording:

- WSGI callable and Werkzeug request: `frappe:frappe/app.py:109-111`, `:190-196`.
- Teardown after the body is sent: `frappe:frappe/app.py:97-104`.
- Commit on unsafe method or `flags.commit`, else rollback: `frappe:frappe/app.py:441-451`.
- `frappe.local` is ContextVar-backed: `frappe:frappe/utils/local.py:1-12`.
- Production launch, no `--threads` or `--worker-class`, with `--preload`:
  `bench:bench/config/templates/supervisor.conf:7`.
- Development server is threaded by default: `frappe:frappe/commands/utils.py:843`,
  `frappe:frappe/app.py:550`.
- CRM returns a Werkzeug `Response`: `crm:crm/integrations/twilio/api.py:8,95,107`; passed through
  by `isinstance`: `frappe:frappe/handler.py:60`.
- A test thread with its own site and transaction beside the main one:
  `erpnext:erpnext/stock/tests/test_utils.py:140-154`.
- Two live `Database` objects swapped through `frappe.local.db`:
  `erpnext:erpnext/accounts/doctype/budget/test_budget.py:784-803`.
- `frappe.db.unbuffered_cursor()` in app code:
  `erpnext:erpnext/accounts/report/accounts_receivable/accounts_receivable.py:157`.
- Fork hooks registered at import: `frappe:frappe/_optimizations.py:53,133,178`.

Cited by the frappe-expert but not re-checked here: `frappe.db.last_query` use in ERPNext tests,
`frappe:frappe/__init__.py:329-335` and `:1643`, `frappe:frappe/utils/caching.py:13`, the systemd
template, and the absence of `db._conn`, `db._cursor`, `pymysql` or `MySQLdb` in the three apps.

## Ruling on ARC-06

Decided by the project owner on 2026-12-15: gunicorn and Werkzeug are allowed third-party
dependencies, not part of "the upstream Frappe server". Both must be listed in the
retained-resource inventory with origin and license (SRS p.4), and pinned in the baseline.

## Rejected alternatives

- **Rust HTTP server embedding CPython.** Apps observe the request and response types, so it would
  have to rebuild Werkzeug objects anyway. One process holding several requests loses crash
  isolation. Its main advantage depends on subinterpreter support in PyO3, which is unverified.
- **Rust front process dispatching to Python workers.** Not needed to satisfy ARC-01, which is
  about who holds state, not who accepts connections. Kept as the fallback if WSGI overhead alone
  is measured to break NFR-02 or NFR-03; the workers would stay as decided here.

## Open

- Whether the reference commits writes made in after-response callbacks: not cited.
- gunicorn: the reference pins its own fork (`frappe:pyproject.toml:49`); the prototype probes ran
  on PyPI gunicorn. Its default worker class is still uncited.
- RQ worker fork path: unverified beyond `frappe:frappe/_optimizations.py:144,155`.
- PyO3 support for free-threaded and subinterpreter use on CPython 3.14: check the PyO3 docs.
- DBQ-01 wording should allow an explicit second connection in one context.

## First prototype and probes

Extension module with a context handle and one `Database` object over the Python driver, then:

- a controller hook that re-enters `frappe` and inserts, completing in one transaction (ARC-04);
- connection-ID equality across Python, Rust and query-builder paths (DBQ-01);
- import, fork, and assert one thread and no open sockets in the parent (fork inertness);
- a deliberate abort followed by a clean request on a new worker (ARC-05);
- the threaded bin-lock test and the two-connection budget test from ERPNext, unmodified;
- replay of a Twilio voice webhook and an Exotel callback, diffing status, headers and body;
- boundary-crossing cost per call, and p95 on a read/save mix against pair A.

## Prototype results

Built as `crates/frappe-py` (extension `frappe._core`, PyO3 0.30.1) plus `python/frappe`, and run
with `tools/proto-test` in the dev container: CPython 3.14.11, MariaDB 11.8.9, PyMySQL 1.1.2,
Werkzeug 3.1.9, Linux arm64. 13 of 13 probes pass. These show the prototype's own behaviour; none
is a comparison against the reference, so no requirement changes status.

| Probe | Result |
| --- | --- |
| Hook re-enters `frappe`, reads its parent, inserts a child; one connection, no extra commit (ARC-04) | pass |
| Ordered trace of Rust steps and Python callbacks across a nested save (ARC-01) | pass |
| Python SQL and Rust-originated SQL report the same connection id (DBQ-01) | pass |
| Hook raises after a child write: original class reaches the caller, nothing visible elsewhere (SRS p.15) | pass |
| Duplicate insert raises `frappe.DuplicateEntryError`, connection stays usable (ARC-05) | pass |
| Savepoint rolls back only later work (TXN-03) | pass |
| DDL refused while writes are pending | pass |
| Two `Database` objects in one context, `frappe.local.db` rebound (budget test pattern) | pass |
| Thread with its own context and transaction beside the main one (bin-lock test pattern) | pass |
| Import opens no socket and starts no thread | pass |
| Forked child is refused the parent's connection; parent's transaction intact | pass |
| gunicorn `--preload`: aborted worker replaced, next request clean (ARC-05) | pass |
| GET rolls back, POST commits, destroy after the body | pass |

Boundary cost, 3,000 calls each, one run, same container, indicative only:

| Operation | Raw PyMySQL | Through Rust |
| --- | --- | --- |
| `select 1` | 96 us | 113 us |
| single-row insert (through Rust: full document insert) | 110 us | 127 us |

Not done from the probe list above: the unmodified ERPNext tests themselves (only their patterns
were reproduced), the Twilio and Exotel replays, the query-builder path of DBQ-01, and p95 against
pair A. A Rust panic surfaces as PyO3's `PanicException`, which derives from `BaseException`, so
`except Exception` in app code will not catch it; whether that is acceptable for ARC-05 is open.

## Reopen if

The ARC-06 ruling above is withdrawn; measurement shows WSGI overhead alone prevents
the NFR targets; or PyO3 gains dependable subinterpreter support on 3.14.

## Correction, 2026-12-15: the default driver is mysqlclient, not PyMySQL

Found while running the all-commands comparison: a traceback from stock Frappe went through
`MySQLdb`, not `pymysql`.

- `frappe:frappe/database/__init__.py:78-95`: `get_db` uses `frappe.database.mariadb.mysqlclient`
  unless site config sets `use_mysqlclient: 0`; the PyMySQL path prints a deprecation warning.
- `frappe:pyproject.toml:26,29`: both `PyMySQL==1.1.2` and `mysqlclient==2.2.7` are pinned.

This decision and the prototype assumed PyMySQL as the single connection owner. The architecture
(Python-hosted workers, one connection per `Database` object, Python driver as transitional owner)
does not depend on which driver it is, but these parts are now unverified and must be redone
against mysqlclient before DBQ-01 work starts:

- the prototype probes and the boundary-cost figures (measured with PyMySQL);
- exception classes and error codes surfaced to apps (`MySQLdb.*`, not `pymysql.*`);
- type conversion, escaping and fork behaviour, which mysqlclient does in C (libmariadb).

### Redone on mysqlclient, 2026-12-19 (M3.2)

The prototype now picks the driver as stock does and gives each the stock connection settings and
conversions; the Rust core reads `IntegrityError` from the connection it holds, so it names no
driver. Results in [evidence/m3-2](../../evidence/m3-2/README.md):

- the probes pass on both drivers (25: 12 each, plus the import probe);
- 28 query cases through stock `frappe.db.sql` and the prototype give the same values, types,
  exception classes and MariaDB codes, on mysqlclient and on PyMySQL;
- the boundary adds about 10 to 20 microseconds a call on mysqlclient, the same order as before.

The three items above are done at the driver level. The architecture stands; nothing here reopens
the decision.

