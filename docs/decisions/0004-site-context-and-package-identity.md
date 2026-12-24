# 0004: Site context and package identity

Status: decided 2026-12-20 by debate (frappe-expert and rust-developer agreed in their openings;
the claims on caching and `extra_config` were checked against the source before adoption).
Requirements: BOT-05, ARC-02; ARC-01 (Rust owns site binding).
Builds on D8, decisions 0001 to 0003.

## Question

Who owns site discovery, config precedence, `init`, `connect`, `set_user` and `destroy`, and how
is the `frappe` package identified, given that ERPNext, CRM and HRMS are not modified?

## Decision

**Rust decides which site, whether it exists and what its effective config is. Python keeps
`frappe.local` as stock's open namespace and fills it from Rust's answer.**

1. **Rust (`frappe_core::context`)** owns:
   - the site-name check (`^[a-zA-Z0-9._-]+$`, `frappe:frappe/__init__.py:80,163-164`);
   - the list of sites: folders holding `site_config.json`, symlinks left out, sorted
     (`frappe:frappe/utils/__init__.py:815-831`);
   - choosing the site for a request (the server's fixed site, then `X-Frappe-Site-Name`, then the
     host without its port, `frappe:frappe/app.py:191,515-517`) and for a command (`--site`,
     `all`, `$FRAPPE_SITE`, `default_site`, `frappe:frappe/utils/bench_helper.py:112-132`);
   - reading and merging the config: common, then site, then the `FRAPPE_*` variables and the
     defaults, in stock's order and with stock's fallbacks (`frappe:frappe/config.py:33-144`);
     the missing-site decision (`IncorrectSitePath`, with the list of sites in developer mode,
     `:50-59`);
   - stock's request-only cache of the merged config: 60 s, 16 entries, FIFO, keyed by the site
     and the arguments, the whole cache dropped when it expires, a shallow copy returned
     (`frappe:frappe/config.py:27-28,149-155`, `frappe:frappe/utils/caching.py:126-160`);
   - the module map from `apps.txt` and each app's `modules.txt`
     (`frappe:frappe/__init__.py:925-941,1060-1120`). For a request or a job the installed apps
     are read through a connection of the module map's own, closed at once: `local.db` stays
     unbound and the user unchanged, which is stock's normal path, where the map comes from its
     Redis client cache (`:1068-1070`). Only with that cache cold, after a cache clear, does stock
     read them through `connect()` inside `init`, which leaves the context as Administrator until
     the request authenticates. RFrappe never takes that path: it grants nothing stock's usual
     path does not. (Since batch 6a the connection is opened only when the site's shared defaults
     do not hold the installed apps: decision 0005, its last amendment.)
2. **Python** keeps what the apps touch:
   - `frappe.local` is a `ContextVar` namespace with stock's semantics: any attribute can be set,
     `hasattr` works, `release_local` empties it, and each context and thread has its own
     (`frappe:frappe/utils/local.py`). ERPNext sets attributes of its own on it
     (`erpnext:erpnext/__init__.py:83-118`), and its tests run `init`, `connect` and `destroy` in
     a fresh thread (`erpnext:erpnext/stock/tests/test_utils.py:139-142,400-410`).
   - `frappe.local.conf` is a plain, mutable `_dict` handed over by Rust. Nothing keeps a copy
     taken at `init`: what reads the config reads `frappe.local.conf` at the point of use, as
     stock's Redis prefix does (`frappe:frappe/utils/redis_wrapper.py:70`) and as an ERPNext test
     relies on (`erpnext:.../test_currency_exchange_settings.py:93-105`).
   - `extra_config` hooks are app code, so Rust calls them back in Python at stock's point in
     the merge, inside the cached function; each result is OR-merged, and a failing hook is
     printed and skipped (`frappe:frappe/config.py:94-104`).
   - `init` sets stock's attributes in stock's order, returns early when already initialised and
     releases first on `force` (`frappe:frappe/__init__.py:144-226`); `connect`, `set_user` and
     `destroy` do stock's steps (`:229-394`). `connect` opens no socket: the connection is made on
     the first query, as stock's `Database` does (`frappe:frappe/database/database.py:106-154`).
3. **Not in this decision**, and failing visibly until their own requirements build them:
   `frappe.qb` (raises), the Redis tier of the module-map and config caches (computed each time),
   request routing, `before_job`/`after_job` hooks and error logs around a job, and Patch Log.
4. **Package identity (ARC-02).**
   - `frappe.__version__`, the distribution's version and the `frappe` app's version are the
     compatibility target, `16.66.0`. CRM evaluates `int(frappe.__version__.split(".")[0]) < 16`
     while its hooks load (`crm:crm/hooks.py:253`); Bench parses the version from the source
     (`bench:bench/utils/app.py:120-121`) and checks the apps' `frappe-dependencies` against it.
   - The build is reported separately: `frappe._core.IMPLEMENTATION_VERSION` and
     `frappe._core.build_info()` (build, target, provider path), and `rbench doctor`.
   - A second provider is refused at `import frappe`, before anything else runs: more than one
     `frappe` distribution on `sys.path`, or an importable `frappe` package anywhere on
     `sys.path` whose real path is not this one. A `.pth` file installed with the wheel puts a
     finder first on `sys.meta_path` that refuses when the path search would load another copy
     first; the full check then runs in `frappe/__init__.py`. The error, `DuplicateProviderError`,
     is a `RuntimeError`, not an `ImportError`, so code that reads `ImportError` as "frappe is not
     installed" fails visibly instead. Stock does no such check; this is an intended difference,
     required by ARC-02, and it fires only where stock would run whichever copy came first.
   - Not covered by the check: a `frappe` inside a zip or egg on `sys.path`, an interpreter
     started with `-S` (no `.pth` files, so the finder is absent; the check in `__init__.py` still
     runs when RFrappe's copy is the one imported), and finders other installers add to
     `sys.meta_path`.

## Evidence

The reference contract (frappe 16.66.0, bench 5.31.1) was read from the pinned source by the
frappe-expert; the citations above are its and were spot-checked. The cache and `extra_config`
claims were confirmed at `frappe:frappe/config.py:27-30,94-106,149-150`.

## Verification

`tools/bot05-context` (BOT-05) runs the same steps in one stock and one RFrappe process: two sites
with their own and common settings, a broken config, a missing site and an invalid name, then
another site in the same process; jobs as a user and with a failing database, then another site;
requests by host, by header, failing, then another site; the config cache; `extra_config` hooks;
a thread; and the command-line site choice. Stock's cache is warm, its normal path; the two
cold-cache steps are compared as stated differences, checked exactly. HTTP is `init_request` up
to its own `connect` (authentication is not built), jobs are `_execute_job`'s context steps in
one process (no RQ worker), and patch execution is not covered: RFrappe has no migrate or patch
runner yet.

`tools/arc02-identity` (ARC-02) installs the wheel into a fresh environment and checks module
origins, distributions, the hooks' identity, the build report, `bench version` (stock Bench on
RFrappe's environment, json and plain), the CLIs' own versions, and seven two-provider cases.

## Rejected

- **A native Rust object as `frappe.local`.** It would have to reimplement attribute creation,
  `hasattr`, release and per-context isolation that ERPNext relies on, for no ownership gain.
- **A straight Python port of `init` and the config.** It breaks ARC-01, and rbench needs the same
  discovery and precedence in Rust anyway, so there would be two copies.
- **`DuplicateProviderError` as an `ImportError`.** Code that tries `import frappe` and treats an
  `ImportError` as "not installed" would carry on without the framework.
- **Reporting the build as `frappe.__version__`.** CRM would switch to its Frappe 15 overrides or
  fail while loading hooks.

## What would reopen it

An app that reads `frappe.local` in a way a `ContextVar` namespace cannot serve; a measured cost
of the provider check at import; a consumer of the config that must see a copy taken at `init`.
