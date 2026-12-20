# 0005: Shared Redis cache tier

Status: decided 2026-12-20 by debate (frappe-expert and rust-developer agreed after one rebuttal
round; the disputed cold-path claim was checked against the source before adoption).
Requirements: ARC-03, JOB-05, ARC-02, ARC-06. Narrows decision 0004 (its cold path stays).

## Question

Should RFrappe reproduce stock's Redis tier of the caches a request or job reads at start, in
stock's own keys and value format, so that a warm request or job opens no extra database
connection, and how do the two implementations share one Redis without corrupting each other?

## Evidence

- p3-serve, two tenants under gunicorn `-w 2`: stock opened 0 extra connections, RFrappe opened
  one short-lived connection per request and job (53 over HTTP, 8 in jobs, 3 on `default`).
- At init stock reads only `installed_app_modules` through Redis (frappe:frappe/__init__.py:223,
  1070, 1089). Key `{db_name}|installed_app_modules` (frappe:frappe/utils/redis_wrapper.py:70, not
  prefixed twice: :572, 606); value pickle protocol 5 of `dict[str, list[str]]`, no TTL (:22, 85,
  88). A stock worker `pickle.loads` whatever is stored (:133).
- Cold cache: `get_installed_apps` calls `connect()` (frappe:frappe/__init__.py:953-954), which
  assigns `local.db` (:269-276); `init_request` then connects again (frappe:frappe/app.py:193,202),
  as do jobs (frappe:frappe/utils/background_jobs.py:308-309). So stock cold is two connections,
  stock warm one. 0004's separate connection on a miss matches the cold count.
- Stock's local tier (10 min, 1024 keys) is kept coherent by `CLIENT TRACKING`
  (redis_wrapper.py:446-452, 557-563, 661-669); stock guarantees nothing tighter than "not
  sub-second" (:498-500).
- System Settings is not read at init. It is loaded lazily by `get_system_settings`
  (frappe:frappe/core/doctype/system_settings/system_settings.py:280-290) through the document
  cache `{db}|document_cache::System Settings::System Settings` (frappe:frappe/model/document.py:
  4058-4059), a pickled Document: class qualname plus `__dict__` (document.py:2361-2372,
  3884-3893). Saving it deletes that key, `system_settings` and `time_zone`
  (system_settings.py:220-222, 293-296); `clear_cache` deletes every site key but the persistent
  ones (frappe:frappe/cache_manager.py:310-327); `clear_global_cache` deletes `global_cache_keys`
  (:22-28, 114-120); install and uninstall clear (frappe:frappe/installer.py:422-424, 500-501, 617).
- RFrappe today writes only `{db}|session` and unlinks `notification_count:<doctype>`; it deletes
  none of the keys above, so after an RFrappe-side save of System Settings a stock worker on the
  same site serves the stale Document indefinitely. An existing bug.

## Decision

1. `installed_app_modules` (and `all_apps`) are read from stock's key and unpickled. On a miss,
   0004's separate connection computes it, and the value is written back only as a protocol-5
   pickle of plain builtins, made by Python's pickle and type-checked first; anything else fails
   visibly and is not written. No Rust local tier for now: reading Redis each time is within
   stock's bound.
2. RFrappe never reads or writes a `document_cache::*` key: pickled Documents are not portable
   between the two Document classes. In an RFrappe process, System Settings is loaded lazily by
   RFrappe's own accessor on the request's own connection and kept on `frappe.local` until
   `release_local` or `clear_cache`. The extra Singles select is a recorded difference.
3. RFrappe deletes every key stock deletes, with the same names, on every path stock deletes them:
   System Settings on_update, `frappe.clear_cache`, `clear_global_cache`, install and uninstall.
4. `frappe.local.http_request` is set for every method except OPTIONS, as frappe:frappe/app.py:
   218-219 does (routing, not cache).

## Tests

- arc03_warm_no_extra_connection: warm Threads_connected and Connections deltas over requests and
  jobs on both tenants match stock; p3-serve has zero unmarked connections.
- arc03_cold_then_warm: after clear-cache, the first request's connection count matches stock's.
- job05_rfrappe_written_key_loads_in_stock: an RFrappe-written value loads with stock's own
  `pickle.loads` in a stock process and equals stock's computed value.
- arc02_stock_install_seen_by_rfrappe: after stock changes the installed apps and clears, the
  next RFrappe request sees the new modules.
- arc06_rfrappe_ss_save_invalidates_stock: stock warm; RFrappe saves System Settings; stock's next
  `get_system_settings` returns the new value; no `document_cache` key is written by RFrappe.
- arc03_system_settings_attr and arc01_http_request_attr: attribute presence and type compared
  with stock; the `_dict` versus Document type difference recorded.

## Rejected alternatives

- Keep 0004 unchanged (compute each time): leaves a measurable extra connection on every warm
  request and job that operators see, and does not fix the stale System Settings bug.
- A Rust process-local tier: without client tracking it would serve stale module maps across
  processes.
- Share pickled Documents through `document_cache`: unsound unless both Document classes match
  field for field.

## What would reopen it

A stock change to the value shape of these keys; a profile showing the per-request Redis read
matters for NFR-02 or NFR-03 (then add tracking); evidence that apps read
`frappe.local.system_settings` as a Document rather than through `.get`; or a project choice that
stock and RFrappe never share a site's Redis.

## Amendment, 2026-12-20 (BOT-03 batch 1a)

The plain-data rule of item 1 also admits `frappe._dict`: both implementations define it as
`frappe.types.frappedict._dict`, a `dict` subclass with no state of its own, so its pickle names
the same class path and carries only the dict items (type check in crates/frappe-py/src/cache.rs).
On that basis RFrappe shares three more of stock's plain-data entries: `defaults::{parent}`, the
`user_permissions` hash and the `merged_translations` hash, plus stock's per-connection
`value_cache` for `frappe.db.get_value(cache=True)`. The same rules apply: stock's key and value
format, and RFrappe deletes them wherever stock does. Documents stay unshared: the Language and
User records are cached per request on `frappe.local`, which costs one select each per request
(recorded differences).

## Amendment, 2026-12-20 (BOT-03 batch 3)

RFrappe also shares stock's `roles` hash: `frappe.cache.hget("roles", user, generator)`, a plain
`list[str]` per user (frappe:frappe/permissions.py:548-582). Stock deletes it through
`user_cache_keys` (frappe:frappe/cache_manager.py:62) in `clear_user_cache`, reached from
`frappe.clear_cache(user=...)`, a User save and the whole-site clear. RFrappe's whole-site clear
deletes it too; `clear_cache(user=...)` raises NotImplementedError and RFrappe cannot yet save
User, Has Role or Role records, so no stock delete is missed. When those are built they must
delete the key wherever stock does. Checked by QA against the pinned source on 2026-12-20.

## Amendment, 2026-12-20 (BOT-03 batch 3, table caches)

RFrappe also reads and writes stock's `db_tables` (`list[str]`,
frappe:frappe/database/mariadb/database.py:498-510), `table_columns::{table}` (`list[str]`,
frappe:frappe/database/database.py:1411-1431) and `estimate_count::{table}` (`int`, TTL 3600 s,
frappe:frappe/database/database.py:1371-1383), with stock's key names, pickle protocol 5 and TTL.
It deletes `db_tables` before every `create`/`drop` statement, as stock does
(frappe:frappe/database/database.py:520-523), and deletes all three in the whole-site
clear_cache. The other stock deletes of `table_columns::*` (schema alter, `trim_table`,
`clear_cache(doctype=)`) are in paths RFrappe does not build yet; each must delete the key when
it is built. Checked by QA against the pinned source on 2026-12-20.
