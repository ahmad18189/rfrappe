# Baseline (G0)

What the reference is, exactly, and what two installs of it agree on. Recorded 15 Dec 2026.

**State: frozen for Linux arm64 in Docker. Not frozen for the specification's profile, Linux
x86-64**: the wheels below are arm64 builds and no install with a database has run on x86-64.
Until that run exists, and the open items at the end are settled, no requirement can be `passed`.

## What is pinned

| What | Where |
| --- | --- |
| The five upstream commits | `baseline.json`, `repositories` |
| Base images by digest (Python, Node, Rust, MariaDB, Redis) | `Dockerfile`, `compose.yaml`; repeated in `baseline.json`, `profile.images` |
| Tool and library versions found in the image | `baseline.json`, `profile` |
| Every Python distribution in a bench with the four apps (231) | `python-lock.txt` |
| The wheel tag of each (43 are arm64 builds, 188 are pure Python) | `wheel-tags.txt` |
| Every `package.json` and JS lock file in the four apps, by digest | `js-lock.json` |

Not pinned: the Debian packages `apt` installs into the image (versions of the libraries the apps
link against are recorded, but `apt` does not read from a snapshot), and a browser and fonts, which
are not installed yet and are needed from G3.

## Two reference installs

`tools/baseline-install <label> <work dir> <out dir>` installs with stock Bench 5.31.1 only: `init`,
`get-app` for ERPNext, HRMS and CRM from local mirrors at the pinned commits, one site with all four
apps, `build`, `migrate`. It then writes a manifest. `run-1` and `run-2` are two such installs, made
one after the other into different folders and different databases.

`tools/baseline-install --compare run-1 run-2`: every compared part is the same.

| Part | Content | Two runs |
| --- | --- | --- |
| `commits.txt` | commit and branch of each app | same |
| `python-lock.txt`, `wheel-tags.txt` | 231 distributions | same |
| `js-lock.json`, `js-tree-changes.txt` | lock files; tracked files a build changed | same |
| `assets-normalized.txt` | 536 built asset files, see rule 2 | same |
| `schema.txt` | 1,007 tables: every column, type, default and index | same |
| `patches.txt` | 1,006 patches recorded as run | same |
| `row-counts.txt` | rows in each table after install | same |
| `versions.txt`, `installed-apps.txt` | what Bench and the site report | same |

The installs took 877 s and 638 s; the first shared the machine with another job. Times are not a
measurement.

## Comparison rules

What two runs of the same inputs disagree on is not a property of the software. A later comparison
(pair B, C or D against this reference) must follow these rules, found by comparing the two runs:

1. **Compare installs made from the same commits, image and lock.** A different pin is a new
   baseline and needs its own two runs.
2. **Built assets are compared with path-dependent parts removed.** Source maps hold the bench's
   absolute path, and the bundler's file-name hash covers the map. So `.map` files, the hash in
   bundle names, the `sourceMappingURL` line, and `assets.json`/`assets-rtl.json` (which list the
   hashed names) differ between two benches in different folders: 100 of 903 raw files did.
   With those removed all 536 files are byte-identical. `assets-files.txt` keeps the raw list.
3. **Row counts are comparable on a fresh install; row contents are not** without more rules:
   names, creation times, password hashes and session data differ by design. Rules for document
   content are still to be written, per doctype, when DOC and DBQ work starts.
4. **Command output is compared whole** (stdout, stderr, exit status) except for values that change
   on every run and are listed with the evidence that found them: memory addresses, timings,
   progress lines that appear only when a step is slow.
5. **One run proves nothing about stability.** A result counts when two runs agree.

## Baseline defects

Things stock software does at the pinned commits that a comparison must expect. Sources are in
`docs/cli-differences.md` and the evidence folders.

| Where | What |
| --- | --- |
| ERPNext 16.63.0 | every asset build rewrites the tracked file `islands/yarn.lock`, so the next `bench update` is refused for local changes (seen in both runs, `js-tree-changes.txt`) |
| ERPNext 16.63.0, `regional/italy.js` | posts to `frappe.core.doctype.file.file.download_file`, which Frappe 16.66.0 no longer has (it is `frappe.handler.download_file`); found by the symbol ledger, not run |
| HRMS 16.60.3, frontend `translationsPlugin.js` | without Desk's boot messages, calls `frappe.translate.load_all_translations`, which Frappe 16.66.0 does not have; found by the symbol ledger, not run |
| Bench 5.31.1 `init` | on a folder that is already a bench: prints an error and exits 0 |
| Bench 5.31.1 `drop` | run from another folder, deletes a bench that still has sites |
| Bench 5.31.1 `config set-common-config` | crashes on a value such as a URL |
| Bench 5.31.1 `migrate-env` | on failure leaves the bench without an environment; `--no-backup` fails |

## Inventories

- `frappe-symbols.csv`: the first pass, Python only (`tools/symbol-inventory`). Superseded by the
  symbol ledger in [evidence/py-01](../evidence/py-01/README.md), which adds hooks, strings,
  templates and browser RPC and resolves each name in stock Frappe.
- Commands: the 99 framework and app commands and Bench's 39 are listed in `evidence/pair-b-all`.

## Still open before G0 can be called done

| Item | Who settles it |
| --- | --- |
| The same two installs on a real Linux x86-64 host, giving the x86-64 wheel list | needs a host |
| Approval of the MariaDB 11.8 and x86-64 profile | project owner |
| The lower-version upgrade fixture (which older site is upgraded to this baseline) | project owner |
| Workload and recovery targets confirmed (SRS p.28, before G0) | deployment owner |
| Inventory of whitelisted methods, hooks and the critical business tests | QA |
| A pinned apt snapshot, browser and fonts | release engineering |
