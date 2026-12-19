# M3.4: what the replacement reuses from stock Frappe

SRS p.4: "The release inventory must identify any reused Desk assets, templates, core definitions
and small support modules, including origin and license. A hidden copy of the original server
fails acceptance." This is that inventory for the pinned Frappe 16.66.0 (`e3c5247`), made on
19 Dec 2026 with `tools/reuse-inventory` on the second baseline bench. Every file git tracks is
listed with a planned treatment, its size, SHA-256, licence and origin. Third-party packages come
from stock Frappe's own SBOM collector (`frappe:frappe/utils/sbom/collector.py:83`,
`frappe:frappe/utils/sbom/spdx.py:20`), run unchanged.

The treatments are the plan, not a measurement. They follow SRS p.4 (application controllers stay
Python; Desk assets, templates and core definitions may be reused) and the ledgers in
[evidence/py-01](../py-01/README.md).

## Files

| File | Content |
| --- | --- |
| `inventory.csv` | every tracked file: path, category, treatment, bytes, lines, sha256, licence, origin |
| `third-party.csv` | the 1,023 packages stock Frappe's SBOM lists, with version, ecosystem and licence |
| `frappe-sbom.spdx.json` | that SBOM as SPDX, exactly as stock Frappe writes it |
| `summary.txt` | the counts below |

## Result

6,149 tracked files.

| Treatment | Files | What |
| --- | --- | --- |
| **Rewrite**: Rust core under a new Python package | 1,388 | all of Frappe's Python: 215,913 lines (195,777 in the `frappe` package, 20,136 in `flow/`) |
| Rewrite or retire, decided with the upgrade work | 256 | patches, 8,221 lines |
| **Reused as is** | 3,306 | below |
| Not shipped | 1,198 | tests (791, which become the comparison suite), repository tooling and docs (406), the SQLite seed (outside the supported profile, D1) |
| Shipped with the reused files | 1 | `LICENSE` |

What is reused as is:

| Category | Files | Size |
| --- | --- | --- |
| Desk and frontend code (JS, TS, Vue, including form scripts beside doctypes) | 1,808 | 299,538 lines |
| Desk and frontend styles | 169 | 40,693 lines |
| Desk client templates | 40 | 1,679 lines |
| Server templates (Jinja: `templates/`, `www/`, print and email templates) | 232 | 10,284 lines |
| Core definitions: DocType 334, Web Template 23, Page 15, Sidebar 14, Report 11, Number Card 10, Desktop Icon 10, Workspace 9, Sidebar Item Type 9, Dashboard Chart 6, Print Style 5, Web Form 3, and 3 others | 452 | 1 MiB |
| Translations and seed data | 47 | 68 MiB |
| Images, icons, fonts, sounds | 501 | 12 MiB |
| Other data, code boilerplate | 21 | |
| Frontend build configuration (`package.json`, `yarn.lock`, build scripts) | 36 | |

So the replacement rewrites the Python and keeps the client, the templates and the data. No stock
Python module is planned for reuse, so there is no "small support module" to declare yet; any one
the work later keeps must be added here with its origin.

### Licences of the tracked files

All MIT except Font Awesome's font files (6, SIL OFL 1.1) and Leaflet 1.2.0 (3, BSD-2-Clause). MIT
files with their own copyright: `flow/harness` (289), flag-icons (251), Leaflet plugins, FullCalendar,
jQuery 2.2.4, FingerprintJS 3.4.2, jSignature. Frappe's own files are under its `LICENSE`
(MIT, Frappe Technologies). Each vendored file's origin is in `inventory.csv`.

### Third-party packages (stock SBOM)

1,023: 816 npm, 205 PyPI, 2 GitHub. Licences: MIT 645, ISC 53, BSD-3-Clause 39, Apache-2.0 39,
BSD-2-Clause 14, others; 202 declare none (157 npm, 44 PyPI, 1 GitHub) and need checking by hand
before a release.

Copyleft and weak-copyleft packages worth a decision:

| Package | Ecosystem | Licence | Note |
| --- | --- | --- | --- |
| mysqlclient 2.2.7 | PyPI | GPL-2.0-or-later | the default database driver (M3.2); installed, not bundled |
| ldap3 2.9.1 | PyPI | LGPL-3.0-only | installed |
| pycountry 24.6.1 | PyPI | LGPL-2.1-only | installed |
| pyphen 0.19.0 | PyPI | GPL-2.0+ or LGPL-2.1+ or MPL-1.1 | installed |
| qz-tray 2.2.3 | npm | LGPL-2.1 | bundled into the built Desk assets |
| lightningcss 1.33.0 | npm | MPL-2.0 | build tool only |
| bidict, certifi, orjson, tqdm | PyPI | MPL-2.0 (some dual) | installed |
| dompurify 3.4.18 | npm | MPL-2.0 or Apache-2.0 | bundled; Apache-2.0 can be chosen |

These are what stock Frappe already ships; reusing the client unchanged inherits them. rbench
itself is GPL-3.0, which is compatible with each of them.

## Limits

- Only the Frappe repository. ERPNext, HRMS and CRM are not reused by the replacement; they run
  unchanged on it, as the SRS requires.
- The treatment column is the plan; it becomes a fact only when the release is built and this
  inventory is compared with it (a "hidden copy" check: no rewritten file may appear unchanged).
- Licences of tracked files are read from licence files and Frappe's vendored list, not from each
  file's header. The 202 packages without a declared licence are not resolved.
