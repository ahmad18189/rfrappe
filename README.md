<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/rfrappe-header-dark.svg">
  <img alt="rfrappe (beta): a Rust framework that runs Frappe apps" src="docs/images/rfrappe-header-light.svg">
</picture>

**RFrappe is a beta project.** It is a rebuild of the Frappe framework in Rust that aims to run
ERPNext, CRM, HRMS and other Frappe apps unmodified, behaving the same way stock Frappe does.

## Progress

Updated 2026-12-24, at the end of BOT-03 batch 1c (templates, server scripts, expressions, sign-in
links: the second part of the rest of `frappe.utils`), after batches 5c and 1b.

```text
Milestones to v1   ████████░░░░░░░░░░░░   40%   4 of 10 done (M1, M3, M4, M5)
G1 gate            ██████████████████░░   91%   21 of 23 requirements passed
BOT-03 imports     ███████████████░░░░░   75%   608 of 805 framework names
BOT-03 routes      ███████░░░░░░░░░░░░░   36%   24 of 65 routes the apps call
```

```mermaid
flowchart LR
    M0["M0 Baseline<br/>arm64 only"]:::part --> M1["M1 CLI complete"]:::done --> M2["M2 CLI preview"]:::part
    M3["M3 Size known"]:::done --> M4["M4 Empty site"]:::done --> M5["M5 One DocType"]:::done
    M5 --> M6["M6 ERPNext installs<br/>BOT-03 under way"]:::now --> M7["M7 Three apps"]:::todo
    M7 --> M8["M8 Business use"]:::todo --> M9["M9 First release"]:::todo
    classDef done fill:#2da44e,stroke:#1a7f37,color:#fff
    classDef now fill:#d4a72c,stroke:#9a6700,color:#000
    classDef part fill:#8fd19e,stroke:#2da44e,color:#000
    classDef todo fill:#eaeef2,stroke:#8c959f,color:#57606a
```

Green is done, light green partly done, amber in progress, grey not started. The bars count
names and requirements, not effort: the remaining BOT-03 areas (the rest of core, desk, the
routes, DuckDB) sit on top of what is built so far.

## Status

Beta, and early. Every part is checked against stock Frappe before it counts as done: the same
install, compared table by table and row by row. So far:

- **Building a site works.** A fresh site's 293 tables, metadata and first records match stock
  exactly, and a Rust-built site served by stock Frappe signs in and completes setup as stock does.
- **Nine first-gate requirements recorded here have passed**: BOT-01, BOT-02, BOT-04 and
  BOT-06 (creating a site, its first schema operations, its initial users and setup, and
  recovering an interrupted build) and ARC-01 to ARC-05 (core ownership, package identity,
  process model, re-entry, failure mapping). Each was compared with stock and signed off.
- **Running a site does not work yet.** RFrappe serves requests and runs jobs for a test app,
  but not yet for ERPNext, CRM or HRMS: of the 805 framework names they import, 197 are still
  missing, and so are 41 of the 65 routes they call (BOT-03 fails). Most of `frappe.utils`, the
  query builder, the query engine, permissions, the document lifecycle and part of desk are
  rebuilt and compared with stock.

See [docs/status.md](docs/status.md) for what works today and what doesn't. Don't run it on a
production site.

## Why

Frappe apps keep their Python code. RFrappe takes over the framework underneath them: the
document lifecycle, the database layer, metadata and permissions. The goal is a faster, safer
core without asking app authors to change anything. New apps can also be written fully in Rust.

## Our hope

We built RFrappe as a contribution to the Frappe ecosystem, not a fork that competes with it.
We hope the Frappe team and community find it useful, and that it can one day become part of
Frappe itself. Feedback, issues and reviews from Frappe developers are very welcome.

## How it works

RFrappe works in two stages. Today Rust builds a site and stock Frappe runs it. Later, Rust
moves inside the running site.

### Today: Rust builds the site

```mermaid
flowchart TD
    A["frappe-new-site<br/>folders, config, database, user"]:::rust
    J["App JSON files<br/>DocTypes, records"]:::data
    H["Python helper<br/>reads hooks.py"]:::py
    S["frappe-schema<br/>tables, records, install steps"]:::rust
    D[("MariaDB<br/>same rows as stock")]:::data
    F["Stock Frappe<br/>serves Desk and the REST API"]:::py
    A --> S
    J --> S
    H --> S
    S --> D
    F --> D
    classDef rust fill:#FAECE7,stroke:#993C1D,color:#712B13
    classDef py fill:#EEEDFE,stroke:#534AB7,color:#3C3489
    classDef data fill:#EFEFEF,stroke:#5E5E5E,color:#444444
```

1. **`frappe-new-site`** does what `bench new-site` does: it creates the site's folders,
   `site_config.json`, the database and its user, and also creates the encryption key.
2. **`frappe-schema`** reads Frappe's own DocType and record JSON files. It creates every table
   and writes the records a fresh install starts with: roles, countries, settings, the
   Administrator, scheduled jobs and the rest. It follows stock Frappe's install order.
3. **The Python helper** is a short script that only reads each app's `hooks.py`. Hooks are
   Python code, so only Python can evaluate them
   ([decision 0003](docs/decisions/0003-app-hooks.md)). Everything after that is Rust.
4. **The result** is a database that matches a stock install table by table and row by row,
   except for timestamps and random IDs ([evidence/m4](evidence/m4/README.md)).
5. **Stock Frappe** then serves the site: Desk, sign-in, sessions, the REST API and tokens. A
   site built by Rust signs in and completes its setup exactly as a stock site does.

### Later: Rust runs inside the site

```mermaid
flowchart TD
    R["HTTP request"]:::data
    subgraph W["Python worker, same process model as Frappe"]
        A["App code<br/>ERPNext, CRM, HRMS, unchanged"]:::py
        P["Thin frappe package<br/>the names apps import"]:::py
        C["frappe._core in Rust<br/>metadata, documents, transactions, permissions"]:::rust
        A --> P --> C
    end
    D[("MariaDB")]:::data
    R --> A
    C --> D
    classDef rust fill:#FAECE7,stroke:#993C1D,color:#712B13
    classDef py fill:#EEEDFE,stroke:#534AB7,color:#3C3489
    classDef data fill:#EFEFEF,stroke:#5E5E5E,color:#444444
```

- **App code stays as it is.** ERPNext, CRM, HRMS and other apps keep their Python and are
  never changed.
- **A thin `frappe` package** gives apps the names they import today, such as `frappe.get_doc`
  and `Document`, so they work as before.
- **`frappe._core`** is the Rust engine, loaded into each Python worker
  ([decision 0001](docs/decisions/0001-http-and-worker-hosting.md)). It owns metadata, the order
  of a document's steps, transactions and permissions. At each step it calls back into the app's
  Python object, so an app's overrides still run
  ([decision 0002](docs/decisions/0002-document-lifecycle-ownership.md)).

A small prototype of this already works: one document insert inside one transaction that Rust
owns, checked by 25 Python probes. Serving requests, the REST API, tokens and the full document
lifecycle are not built yet.

## Repository layout

```
rfrappe/
├── crates/
│   ├── frappe-core/            the Rust engine
│   │   └── src/
│   │       ├── schema.rs        DocType JSON → tables and columns
│   │       ├── records.rs       record files → rows
│   │       ├── controllers.rs   the parts of Frappe's controllers an install needs
│   │       ├── password.rs      password hashes in stock Frappe's format
│   │       ├── site.rs          site folders, config, database, user
│   │       ├── txn.rs           transaction state
│   │       └── bin/
│   │           ├── frappe-schema.rs + frappe_schema/   builds a site's database
│   │           └── frappe-new-site.rs                  creates a site
│   ├── frappe-py/              frappe._core: the Rust engine as a Python module (PyO3)
│   └── bench-protocol/         shared operation record, a copy of rbench's crate
├── python/
│   ├── frappe/                 the thin frappe package apps will import
│   └── tests/                  the Python probes
├── docs/
│   ├── status.md               what works today and what doesn't
│   └── decisions/              the recorded Python/Rust boundary decisions
├── evidence/                   every comparison against stock Frappe
│   ├── m3-2, m3-4, m3-5        driver checks, reuse inventory, size estimate
│   ├── py-01                   which Frappe names ERPNext, CRM and HRMS use
│   └── m4                      the empty-site work, step by step with outputs
├── tools/                      rows-dump, schema-dump, singles-compare, proto-test, upstream
├── baseline.json, baseline/    the pinned Frappe 16.66.0 reference
├── .claude/                    the agent personas and skills used to build it
└── Dockerfile, compose.yaml    the development stack
```

Each result counts only after it has been compared with stock Frappe at the pinned commits.
The comparisons and their outputs are kept in `evidence/`.

## Try it

RFrappe is developed in Docker. `docker compose up -d`, then:

```bash
docker compose exec dev cargo test --workspace
```

```bash
docker compose exec dev tools/proto-test
```

The comparisons in `evidence/` read a stock reference bench, installed with
[rbench](https://github.com/ahmad18189/rbench)'s `tools/baseline-install`. The command-line
side, `rbench`, is the Bench replacement that drives RFrappe.

## Not affiliated

RFrappe is an independent project. It is not made, endorsed or supported by Frappe
Technologies. "Frappe", "ERPNext" and their logos are trademarks of Frappe Technologies Pvt.
Ltd. Rust is a trademark of the Rust Foundation.

## License

GPL-3.0-or-later, the same as rbench. See [LICENSE](LICENSE).
