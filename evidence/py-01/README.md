# PY-01: the symbol ledger (static part)

The runtime part is in [runtime/](runtime/README.md).

What ERPNext 16.63.0, HRMS 16.60.3 and CRM 16.9.0 use from `frappe`, scanned on 19 Dec 2026 in the
first stock baseline bench (`baseline/run-1`, Frappe 16.66.0) and resolved by importing each name in
that bench's stock Frappe. One run.

```
<bench>/env/bin/python tools/symbol-ledger <bench> <out dir>
```

## Files

| File | Content |
| --- | --- |
| `ledger.csv` | one row per server-side symbol: kinds, uses per app (code, patch, test), status, type, defining module, signature, size in lines, whitelisted, coverage, up to three callers as `app:path:line` |
| `hooks.csv` | every hook name the three apps set in `hooks.py`, and who reads it |
| `modules.csv` | each Frappe module reached directly, with its size and the size of the definitions used |
| `js-client.csv` | `frappe.x` chains in browser code (the Desk JavaScript API), counted but not resolved |
| `summary.txt` | the counts below |

What was scanned: every file git tracks in the three apps (so no build output and no installed
packages), and the `src/` of the frappe-ui copy the CRM frontend was built with. Python by syntax
tree; browser code, templates and hook values by pattern.

## Result

| | |
| --- | --- |
| Server-side symbols | 1,061 distinct: 579 imports, 487 attribute chains, 63 browser RPC paths, 52 dotted paths in Python strings, 40 template names (a symbol can be several kinds) |
| Resolved in stock Frappe | 868, of which 814 are defined in Frappe and 54 in libraries it re-exports (pypika 35, werkzeug 8, others); one browser path through a redirect in Frappe's `override_whitelisted_methods` |
| Set per request or job | 186: members of `frappe.flags` (79), `frappe.local` (59), `form_dict`, `conf`, `session`, `response` |
| Not resolved | 5, plus 2 test-only imports that need a site to import; see below |
| Used only in tests | 177 |
| Hooks | 117 names set; 75 read by Frappe, 20 read only by one of the apps, 22 with no reader found |
| Browser RPC paths | 63, every one that resolves is whitelisted |
| Desk JavaScript API chains | 403, not resolved: the Desk client is reused as it is |

Most used: `frappe.get_doc` 5,831, `frappe.db.get_value` 4,068, `frappe.throw` 3,286,
`frappe._dict` 2,869, `frappe.qb.DocType` 2,270, `frappe.get_all` 2,152. By package the uses fall on
`frappe.database` (11,053), `frappe.utils` (10,386), `frappe.model` (10,241), the top-level
`frappe` module (7,778) and `frappe.query_builder` (4,280).

### Size (M3)

| | Lines of Python |
| --- | --- |
| The definitions the apps name directly (functions and classes, each counted once) | 32,467 |
| The 186 Frappe modules those definitions live in | 93,965 |
| All of Frappe outside tests and patches (this count includes the `test_*.py` files beside doctypes; without them it is 195,777) | 251,507 |

The first line is a floor, not an estimate: each definition calls more of Frappe, and that closure
was not followed. The runtime part measured what actually runs: 87,398 lines. The surface a replacement must match lies between the first and the last line.
The biggest single piece is `frappe.model.document` (3,500 of its 4,134 lines are in definitions
the apps use), then `frappe.utils.data`, `frappe.database.database` and the MariaDB database class (`frappe.db` resolves against the mysqlclient class, Frappe 16's
default driver).

### Not resolved

| Symbol | Where | What it is |
| --- | --- | --- |
| `frappe.translate.load_all_translations` | HRMS `frontend/src/plugins/translationsPlugin.js` | A fallback for when the page has no boot data. No such method in Frappe 16.66.0: on the demo site the call fails exactly as a made-up method name does (`Failed to get method for command`, HTTP 417). Not reached in normal use: the production page and the development page both set the boot data with the translations first (`frontend/index.html`, `frontend/src/main.js`). Fixed on HRMS `develop` by frappe/hrms#5148, which calls an endpoint that Frappe 16 does not have |
| `frappe.config.get_modules_from_all_apps_for_user` | CRM `crm/api/__init__.py` | behind `is_frappe_version("15")`; not reached on v16 |
| `frappe.uploaded_file` | ERPNext `bank_transaction_upload.py` | read through `getattr(frappe, "uploaded_file", None)`; absent is handled |
| `frappe.Document` | an ERPNext test | a return type written as a string; never evaluated |
| `frappe.datetime.str_to_user` | HRMS `attendance_warnings.html` | a browser template with `{{ }}`, scanned as a server template by mistake |
| `frappe.contacts…test_contact.create_contact`, `frappe.tests.test_translate.verify_translation_files` | ERPNext tests | test modules that read `frappe.local` when imported; resolvable with a site |

PY-01 asks that unresolved reachable entries fail. On the stock reference one name can be reached,
and only in a fallback that normal use does not hit; the replacement must fail it the same way.

A correction: the first version of this ledger also listed ERPNext's Italy e-invoice download
(`frappe.core.doctype.file.file.download_file`) as a missing method. It is not: Frappe 16 redirects
that old path to `frappe.handler.download_file` through `override_whitelisted_methods` in its own
`hooks.py`. On the demo site the call reaches `download_file`. The ledger now follows these
redirects.

## Limits

- Static only (the runtime part is in [runtime/](runtime/README.md)). PY-01 also asks to watch names resolved at run time under install, migrate, HTTP,
  jobs and tests. Names built from strings at run time (`frappe.get_attr(variable)`, hooks read
  through a variable, `getattr(frappe, name)`) are not seen.
- Template and browser code are read by pattern, not parsed: one browser template was misread
  (above), and a call written in an unusual form may be missed.
- Hook readers are found by text search for the hook's name in quotes; a hook read through a
  constant is reported as "not found".
- The closure of what each definition calls is not computed, so the size is a floor.
- Signatures are as Python reports them; runtime types of values and of `frappe.local` members
  are not recorded.
