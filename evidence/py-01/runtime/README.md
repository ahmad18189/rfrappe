# PY-01: the symbol ledger (runtime part)

What Frappe code really runs when ERPNext 16.63.0, HRMS 16.60.3 and CRM 16.9.0 are installed and
used, recorded on 19 Dec 2026 in the second stock baseline bench (`baseline/run-2`, Frappe 16.66.0)
on a new site made for it. One run of each scenario; no app and no Frappe file was changed.

## How

`tools/trace-run` starts a Frappe command or a script in the bench's own interpreter with a
`sys.monitoring` tracer (Python 3.14). It records every Frappe function that starts, every call from
ERPNext, HRMS or CRM code to a Frappe callable (with the call site), every hook name read through
`frappe.get_hooks` and every dotted path given to `frappe.get_attr`. Forked work horses of the RQ
worker write their own trace. `tools/runtime-ledger` merges the traces with the static ledger.

[`run-all.sh`](run-all.sh) is the exact sequence:

| Scenario | What ran | Result |
| --- | --- | --- |
| install | `new-site` with ERPNext, HRMS and CRM | ok |
| migrate | `migrate`, twice | ok, ok |
| http | 22 requests through Frappe's WSGI application: login, desk, setup wizard, customer, item, sales invoice submitted and cancelled, form load, print view, General Ledger report, list view, link search, employee, the HRMS and CRM app pages, a CRM lead, logout ([steps](http-steps.json)) | 22 of 22 ok |
| jobs | every enabled Scheduled Job Type, through `ScheduledJobType.execute` ([steps](jobs-steps.json)) | 116 of 116 complete |
| worker | `worker --burst`, draining what the steps above queued | 100 jobs, 50 work horses |
| tests | `run-tests` on ERPNext `test_customer` (28) and `test_item` (85), HRMS `test_leave_application` (44), CRM `test_view_settings` (8) | 164 of 165 ok; one error is `No module named 'freezegun'`, a test dependency the stock bench does not install |

## Result

| | |
| --- | --- |
| Frappe functions that ran (outside tests and patches) | 3,948 in 605 files; 671 modules imported |
| Lines of those functions | **87,398** |
| All Frappe Python outside tests, `test_*.py` files and patches | 195,777 |
| Frappe callables the apps called directly | 320; 90 of them are not in the static ledger |
| Hook names read | 92 |
| Dotted paths resolved at run time with `get_attr` | 355 (Frappe 123, ERPNext 105, CRM 64, HRMS 63) |
| Frappe templates rendered | 96 |

By package, the lines of the functions that ran ([packages.csv](packages.csv)): `frappe.core`
14,671, `frappe.desk` 10,638, `frappe.utils` 9,794, `frappe.model` 9,021, top-level `frappe`
8,331, `frappe.database` 6,739, `frappe.email` 5,685, `frappe.website` 4,522.

What the runtime part adds to the static one:

- **Size.** The static floor was 32,467 lines: the definitions the apps name. What actually runs is
  87,398 lines, 45% of Frappe's 195,777. (The static summary's 251,507 also counts the `test_*.py`
  files beside doctypes; 195,777 is the like-for-like total.) Nothing here exercised email sending,
  file uploads, websockets, the full test suites or most of the business flows, so the real surface
  is larger still.
- **Methods on documents.** 88 of the 90 callables the static scan missed are methods called on
  objects, mostly `Document` (39: `save`, `insert`, `submit`, `cancel`, `db_set`, `append`,
  `reload` and others) and `Meta` (9). A static scan cannot tell that `doc.save()` is Frappe's.
- **The database driver.** The class that runs is `frappe.database.mariadb.mysqlclient.MariaDBDatabase`:
  Frappe 16 uses mysqlclient unless a site sets `use_mysqlclient: 0`, and that PyMySQL path is
  deprecated (`frappe:frappe/database/__init__.py:78-93`). The static ledger now resolves
  `frappe.db` against that class. This is what M3.2 has to match.
- **Hooks.** None of the 22 hooks for which the static scan found no reader was read through
  `get_hooks` in these runs. They are app constants (`DEAL_SUBJECT` and others in CRM) or keys
  nothing in these scenarios looked up.

## Files

| File | Content |
| --- | --- |
| `functions.csv` | every Frappe function that ran: file, line, name, area (framework, tests, patches, templates), the scenarios it ran in |
| `direct.csv` | every Frappe callable the apps called, with apps, scenarios, the static ledger's name for it or `no`, and up to five call sites |
| `hooks.csv` | hook names: set by an app, the static reader, and the scenarios in which `get_hooks` read it |
| `get-attr.csv` | every dotted path resolved through `frappe.get_attr`, with the count and scenarios |
| `packages.csv` | per package: files, lines of the functions that ran, lines in those files |
| `summary.txt` | the counts above |

## Limits

- It covers what these scenarios run, not everything the apps can reach. It is a lower bound of the
  runtime surface; most business flows, email, files, realtime and the full test suites are not in it.
- Line counts are source spans from a function's `def` to its last line with code, merged per file;
  module bodies are counted as imports, not lines.
- Attribute reads that are not calls (`frappe.flags.x`, `doc.name`) are not recorded; calls are.
- Call counts are approximate: a forked work horse starts with a copy of its parent's records. The
  sets (what ran, what was called) are exact.
- One run per scenario, arm64 only.
