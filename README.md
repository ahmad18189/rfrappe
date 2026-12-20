<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/rfrappe-header-dark.svg">
  <img alt="rfrappe (beta): a Rust framework that runs Frappe apps" src="docs/images/rfrappe-header-light.svg">
</picture>

**RFrappe is a beta project.** It is a rebuild of the Frappe framework in Rust that aims to run
ERPNext, CRM, HRMS and other Frappe apps unmodified, behaving the same way stock Frappe does.

## Status

Beta, and early. Every part is checked against stock Frappe before it counts as done: the same
install, compared table by table and row by row. So far:

- **Building a site works.** A fresh site's 293 tables, metadata and first records match stock
  exactly, and a Rust-built site served by stock Frappe signs in and completes setup as stock does.
- **Four first-gate requirements have passed** (BOT-01, BOT-02, BOT-04, BOT-06): creating a
  site, its first schema operations, its initial users and setup, and recovering a build that
  was interrupted. Each was compared with stock and signed off.
- **Running a site does not work yet.** RFrappe serves requests and runs jobs for a test app,
  but not yet for ERPNext, CRM or HRMS: of the 805 framework names they import, 417 are still
  missing, and so are all 65 routes they call (BOT-03 fails). `frappe.utils`, the query builder
  and the query engine are rebuilt and compared with stock; permissions are being built.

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
