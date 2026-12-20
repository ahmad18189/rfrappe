# 0006: Query builder and query engine

Status: decided 2026-12-20 by debate (frappe-expert and rust-developer agreed in their openings;
the app-usage counts were rechecked against the mirrors before adoption).
Requirements: BOT-03 (batch 2), ARC-01, ARC-04, DBQ-01; SRS p.10 (apps unmodified), p.29.
Builds on D8 and decisions 0001 and 0005.

## Question

How does RFrappe provide `frappe.qb`, `frappe.query_builder` and the query engine behind
`frappe.get_all`/`get_list`, given that the apps compose query objects themselves: (A) keep
Frappe's PyPika fork as the third-party SQL renderer and rebuild Frappe's layer on it in Rust,
(B) a Rust SQL builder with PyPika-compatible Python classes, or (C) something else? And duckdb
and sqlglot?

## Evidence

- Stock pins Frappe's PyPika fork (frappe:pyproject.toml:28, PyPika 0.51.1 at 7ef6e40). Every
  `get_all`, `get_value`, `exists`, `count` and `frappe.qb…run()` statement is PyPika's `get_sql`
  output (frappe:frappe/database/query.py:327-360; frappe:frappe/query_builder/utils.py:229-256,
  `NamedParameterWrapper`: only `str` values become `%(paramN)s`, numbered in render order,
  frappe:frappe/query_builder/terms.py:31,61-64), passed with its params to the driver's
  `cursor.execute` (frappe:frappe/database/database.py:393), which interpolates them: the general
  log shows the driver's text.
- The apps import from `pypika` directly in 112 lines (ERPNext 99, CRM 7, HRMS 6 in the pinned
  mirrors): ExistsCriterion, Criterion, Bracket, LiteralValue, ValueWrapper, Case, Order,
  analytics.RowNumber, functions, CustomFunction, EmptyCriterion, DatePart; they mix these with
  `frappe.qb` trees through operators. CRM subclasses `pypika.Function`
  (crm:crm/api/dashboard.py:17). Apps call `get_sql(quote_char=…, with_namespace=…,
  secondary_quote_char=…)` (crm:crm/permissions/org_hierarchy.py:65,70;
  erpnext:erpnext/controllers/queries.py:303) and `.walk()` (erpnext:erpnext/stock/utils.py:344-347).
  No `isinstance` checks against PyPika classes. About 4,000 `frappe.qb` sites; `get_query` 62.
- Frappe's layer: builder.py:32-92 (`Base`, `DocType`, `MariaDB._builder` with
  `ParameterizedValueWrapper`), utils.py:259-305 `patch_all` (run → execute_query, walk →
  prepare_query, Base.max/min/avg/sum, Base.get_query → Engine, Term.like → LikeCriterion),
  utils.py:145-179 (child queries, masking, injected `name` stripped via the query object's
  `__dict__`), terms.py, functions.py, custom.py; frappe/database/query.py `Engine` (2,657 lines,
  class at :252) with filters, operator map, link and child fields, field and user permissions,
  permission query and match conditions; `frappe.get_list` reaches it through
  frappe.model.qb_query (frappe:frappe/__init__.py:1400-1402).
- RFrappe's present `crates/frappe-py/src/query.rs` writes its own SQL with positional `%s`, so
  its statement text already differs from stock's; M5 and piece 3 compare statements by kind and
  table, which did not show it.
- sqlglot: only the SQLite backend (frappe:frappe/database/sqlite/database.py:11-15). duckdb:
  `get_duckdb` (frappe:frappe/database/__init__.py:100-112), the DuckDB sync DocTypes and
  `DuckDBConnection` (database/duckdb/database.py:112-157); ERPNext uses it in 9 files (general
  ledger, balance sheet, profit and loss, trial balance, stock balance snapshot and their tests).

## Decision

1. Option A. Frappe's PyPika fork, at stock's pinned commit, is the only SQL renderer for
   `frappe.qb` and the query engine. RFrappe never writes that SQL text itself.
2. Frappe's own layer is rebuilt in Rust: the `Engine` (fields, filters, operator map, link and
   child fields, permissions, permission query and match conditions), `patch_all`'s
   `execute_query`/`prepare_query` (including the safe-exec check), `Base`/`MariaDB` builder
   rules, `RawCriterion`, `OPERATOR_MAP`, and the `frappe.db` state and helpers. The Engine
   returns real PyPika objects, because callers chain onto them.
3. Classes that subclass PyPika classes (`ParameterizedValueWrapper`, `NamedParameterWrapper`,
   the `functions` and `custom` Function subclasses, `SubQuery`, `PseudoColumnMapper`) stay
   Python classes, since a PyO3 class cannot subclass a Python class; each method body is one
   call into `frappe._core`. Review holds them to that.
4. Statement text and params go unchanged to the same driver stock uses (decision 0001 item 7);
   no native driver until it can reproduce the driver's interpolation exactly.
5. `query.rs`'s hand-written SQL is replaced by the Engine, so `get_all`, `exists`, `get_value`
   and `count` emit stock's text.
6. duckdb and sqlglot are third-party libraries called where stock calls them. Frappe's wrappers
   (`get_duckdb`, sync, `DuckDBTable`, `DuckDBConnection`) are rebuilt behind the same names in a
   batch of their own; until then those names stay unresolved in the BOT-03 walk (no placeholder
   counts). The SQLite backend is out of scope (no pair uses it).

## Tests

- Per name, a corpus from the apps' call sites, run on stock and RFrappe: `prepare_query`
  output (text and params) compared as exact strings, results compared as typed values.
- The MariaDB general log of the same corpus on both, diffed by full statement text with only
  connection ids and times normalised, including transaction statements and savepoints.
- Probes: `ExistsCriterion(frappe.qb…)` inside `.where()` then `.walk()`; CRM's
  `TimestampDiff(...).get_sql()`; `get_list` with a child-table filter and a child field;
  `Engine().get_user_permission_conditions(...)` combined with `&`.
- M5 and piece 3 comparisons tightened to full statement text once the Engine replaces query.rs.

## Rejected alternatives

- B, a Rust SQL builder: it would reimplement a third-party library, including its module paths,
  class hierarchy, subclassing hooks and exact rendering, and drift with every PyPika change;
  nothing in ARC-01 needs it, since PyPika makes no decisions.
- Placeholder duckdb names raising NotImplementedError: they would resolve the walk without
  providing the behaviour ERPNext's reports use.

## What would reopen it

App code that depends on PyPika internals the fork changes in a way that cannot be called
through; a measured Engine overhead above about 10% of request time on an ERPNext list view
(then Rust text for the Engine's closed grammar only, behind a byte-exact gate against PyPika);
stock `get_all` text that is not PyPika's.
