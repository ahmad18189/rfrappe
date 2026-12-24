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

## Amendment, 2026-12-21 (BOT-03 batch 4a, dynamic link map)

RFrappe also reads and writes stock's `dynamic_link_map::{doctype}::{fieldname}`
(`_dynamic_link_map_key`, frappe:frappe/model/dynamic_links.py:64-65): for each non-Single
DocType with a Dynamic Link field, the `list[str]` of DocType names its rows link to, from
`select distinct `{fieldname}` from `tab{doctype}`` with `pluck=True`, written through
`frappe.cache.set_value` with `expires_in_sec=12 * 60 * 60` (:68-84), protocol 5, read through
`frappe.cache.get_value` (local tier `frappe.local.cache`, then Redis) by `get_dynamic_link_map`
(:28-52). RFrappe: crates/frappe-py/src/model.rs `fetch_distinct_link_doctypes`, same key,
statement text, value type and TTL, through crates/frappe-py/src/cache.rs `get_value` and
`set_value_ex` (plain-data check of item 1).

Every stock path that deletes the key, and RFrappe's:

1. A save meets a Dynamic Link whose DocType is not in the cached list: `_validate_links`
   (frappe:frappe/model/document.py:1496-1507) -> `get_invalid_links` (:3124-3131) ->
   `_get_link_doctype` (:3160-3171) -> `invalidate_distinct_link_doctypes(df.parent, df.options,
   doctype)` (frappe:frappe/model/dynamic_links.py:87-100). If the key holds a list without the
   DocType: `frappe.cache.delete_value(key)` now (local tier and Redis), `frappe.local.
   dynamic_link_map = None`, and `frappe.db.after_commit.add(...)` deletes the key again after
   commit (not after rollback); a missing key or a non-list does nothing. RFrappe:
   crates/frappe-py/src/model.rs `invalidate_distinct_link_doctypes`, called from
   crates/frappe-py/src/doc.rs `get_invalid_links` at the same point (after the "must be set
   first" check, before the target DocType's metadata), with the same three effects through
   cache.rs `delete_value` and `frappe.db.after_commit`. Compared: tools/db-diff --corpus
   docs_corpus "dynamic link ..." cases; across processes, tools/cache-0005
   dynamic_link_map_rfrappe_insert_invalidates_stock (stock warms the key, RFrappe's insert
   deletes it, a stock rebuild during RFrappe's open transaction is deleted again by RFrappe's
   commit).
2. The whole-site `frappe.clear_cache()` (frappe:frappe/cache_manager.py:311-317): every site key
   but `persistent_cache_keys` (frappe:frappe/hooks.py:621-631, which do not match). RFrappe:
   crates/frappe-py/src/cache.rs `clear_site_cache`, the same set. Reached also from install and
   uninstall (item 3).
3. `frappe.clear_cache(doctype=dt)` -> `clear_doctype_cache(dt)` ->
   `_clear_doctype_cache_from_redis` (frappe:frappe/cache_manager.py:132-164): `frappe.client_cache.delete_keys(f"*{dt}*")` for
   `dt` and for every DocType with a Table field of `dt` (:166-184), now and after commit or
   rollback (:141-144); it matches every key whose name contains `dt`, this one included.
   RFrappe: `frappe.clear_cache(doctype=)` raises NotImplementedError (python/frappe/
   __init__.py), so no delete is missed; when it is built it must delete these keys as stock.
   `clear_doctype_cache()` with no DocType (from `clear_global_cache`, :114-121) does not delete
   them: its wildcard list (:85-89) does not name them.
4. A database restore: `frappe.cache.delete_keys("")` (frappe:frappe/database/db_manager.py:106),
   every site key. RFrappe has no `frappe.database.db_manager`; a restore under RFrappe fails at
   import.
5. An asset build: `frappe.cache.flushdb()` (frappe:frappe/bundler.py:267-268), the whole Redis
   database, whichever implementation serves the sites.
6. Expiry after 12 hours (:82).

Stock writes the key from rows its own transaction can see, rolled back or not, and evicts rather
than updates it (comment at :97); RFrappe does the same, so both serve the same possibly stale
list for at most 12 hours. Recorded for QA's check against the pinned source.

## Amendment, 2026-12-21 (BOT-03 batch 4b: workflow, user settings, notifications)

RFrappe also reads and writes three more of stock's shared keys, with stock's key names, value
types, pickle protocol 5 and no TTL. Each value passes the plain-data check of item 1 (`str`,
`None`, or a `list` of `frappe._dict` of `str`).

- `workflow` (hash): field the DocType, value the name of its active Workflow or "" for none.
  Stock: `get_workflow_name` (frappe:frappe/model/workflow.py:35-41), `frappe.cache.hget` then
  `frappe.db.get_value("Workflow", {"document_type": dt, "is_active": 1}, "name")` and `hset`
  of the name or "". Every save reaches it (`Document.validate_workflow`,
  frappe:frappe/model/document.py:1137-1147, frappe:frappe/model/workflow.py:252-300), as does every `on_update`, `on_cancel`,
  `on_trash` and `on_update_after_submit` (the `doc_events["*"]` handler `process_workflow_actions`,
  frappe:frappe/hooks.py:221-252). RFrappe: crates/frappe-py/src/workflow.rs `get_workflow_name`,
  same statement, through cache.rs `hget`/`hset` (local tier `frappe.local.cache`, then Redis).
  It replaces RFrappe's earlier per-save predicate query (`ACTIVE_WORKFLOW`).
- `_user_settings` (hash): field `{doctype}::{user}`, value the settings as a JSON `str`, or
  `None` after a rename rewrote them in the database. Stock: `get_user_settings`,
  `update_user_settings`, `sync_user_settings` (`hgetall`), `update_user_settings_data`
  (frappe:frappe/model/utils/user_settings.py:13-116). RFrappe: crates/frappe-py/src/
  model_utils.rs, same fields and statements.
- `notifications::{doctype}` (client-cache key): the `list` of enabled Notifications of the
  DocType (`frappe.get_all("Notification", fields=["name", "event", "method"], filters=...)`).
  Stock: `Document.run_notifications` (frappe:frappe/model/document.py:1597-1651) through
  `frappe.client_cache.get_value(..., generator=)`. RFrappe: crates/frappe-py/src/doc.rs kernel
  `run_notifications`, through cache.rs `get_shared`/`set_shared` (no local tier, item 2): the
  same statement on a miss, no statement on a hit. A DocType with an enabled Notification still
  fails as not built (evaluate_alert). This replaces RFrappe's per-call predicate query.

`cache.rs delete_shared` (the `client_cache.delete_value` of the harness and of `forget`) now also
drops the key from `frappe.local.cache`, as stock's `RedisWrapper.delete_value`
(frappe:frappe/utils/redis_wrapper.py:176-194) does under `client_cache.delete_value` (:649-653).

Every stock path that deletes these keys, and RFrappe's:

1. The whole-site `frappe.clear_cache()` (frappe:frappe/cache_manager.py:311-317): every site key
   but `persistent_cache_keys` (frappe:frappe/hooks.py:622-631, which match none of the three).
   RFrappe: cache.rs `clear_site_cache`, the same set. `rename_doc` ends with it
   (frappe:frappe/model/rename_doc.py:213), in both.
2. `frappe.clear_cache(doctype=dt)` -> `_clear_doctype_cache_from_redis(dt)`
   (frappe:frappe/cache_manager.py:146-198): `hdel_names(doctype_cache_keys, dt)` (:161), which
   deletes the `workflow` field of `dt` (`doctype_cache_keys`, :79-83), `client_cache.delete_keys
   (f"*{dt}*")` (:160), which deletes `notifications::{dt}`, and `clear_notification_cache()`
   (:198), which deletes every `notifications::` key. Callers include the Workflow controller
   (`on_trash`, `create_custom_field_for_workflow_state`, frappe:frappe/workflow/doctype/
   workflow/workflow.py:40-48), DocType and Custom Field saves, Kanban Board `on_change`. RFrappe:
   `frappe.clear_cache(doctype=)` raises NotImplementedError, and the Workflow controller's
   `validate`, `on_update` and `on_trash` raise NotImplementedError (python/frappe/workflow/
   doctype/workflow/workflow.py), so no delete is missed; each must delete these keys when built.
3. `clear_doctype_cache()` with no DocType, from `clear_global_cache` (frappe:frappe/
   cache_manager.py:114-121) and `clear_user_cache()` with no user (:92-106; e.g.
   `clear_permissions_cache`, frappe:frappe/core/doctype/doctype/doctype.py:1960-1967): deletes
   the whole `workflow` hash (`to_del += doctype_cache_keys`, :193) and every `notifications::`
   key (:198). RFrappe builds neither function.
4. A Notification's `validate`, `clear_cache` and `on_trash` (frappe:frappe/email/doctype/
   notification/notification.py:191, 196, 790): `clear_notification_cache()` (:798-799), every
   `notifications::` key. RFrappe has no Notification controller: saving one fails as not built.
   A stock process that saves one deletes the keys RFrappe reads, and RFrappe keeps no local tier
   of them (item 2), so RFrappe sees the change on its next read.
5. `_user_settings`: `clear_user_settings_cache(doctype)` (frappe:frappe/model/utils/
   user_settings.py:46-55, `hdel` of the DocType's fields; from Kanban Board `on_change`,
   frappe:frappe/desk/doctype/kanban_board/kanban_board.py:81-83), and the overwrite by
   `update_user_settings_data` with `None` (user_settings.py:116). RFrappe: the overwrite in
   model_utils.rs `update_user_settings_data`, as stock; `clear_user_settings_cache` and the
   Kanban Board controller are not built (NotImplementedError). Desktop Icon's write
   (frappe:frappe/desk/doctype/desktop_icon/desktop_icon.py:472) is not built either.
6. A database restore (`frappe.cache.delete_keys("")`, frappe:frappe/database/db_manager.py:106)
   and an asset build (`flushdb`, frappe:frappe/bundler.py:267-268), as for the batch 4a keys.

The two `notification_count:` and `events` writes RFrappe makes in this batch are not cache
entries: `notification_count:Workflow Action` is deleted as stock's
`clear_doctype_notifications("Workflow Action")` deletes it (frappe:frappe/desk/notifications.py:
165-176, frappe:frappe/core/notifications.py:7-16, workflow_action.py:105), and `frappe.publish_realtime` publishes stock's JSON payload on
the bench's `redis_queue` channel `events` (frappe:frappe/realtime/__init__.py:107-122).
Compared: tools/db-diff --corpus docs4b_corpus (cold and warm passes, FORGET of each key).
Recorded for QA's check against the pinned source.

## Amendment, 2026-12-21 (BOT-03 batch 4b, QA review: `notification_config`)

RFrappe now reads and writes one more of stock's shared keys, with stock's name, value type,
pickle protocol 5 and no TTL:

- `notification_config` (hash): field the session user ("Guest" without one), value a
  `frappe._dict` with `for_doctype`, `for_module`, `for_other` and `targets`, each a `dict` merged
  from every app's `notification_config` hook (Frappe's own, frappe:frappe/hooks.py:100 and
  frappe:frappe/core/notifications.py:7-16, first), keys `str`, values `str`, `int` or `dict` of
  those. Stock: `get_notification_config` (frappe:frappe/desk/notifications.py:205-231) through
  `frappe.cache.hget("notification_config", user, _get)` (frappe:frappe/utils/redis_wrapper.py:
  264-289), reached by `clear_doctype_notifications` (:165-176), which every `on_update`,
  `on_cancel`, `on_trash` and `after_rename` runs (`doc_events["*"]`, frappe:frappe/hooks.py:
  221-269) and process_workflow_actions runs for "Workflow Action". On a miss `_get` reads
  `get_subscribed_documents` (frappe:frappe/desk/doctype/notification_settings/
  notification_settings.py:145-158: `frappe.db.exists("Notification Settings", user)`, then the
  document). RFrappe: crates/frappe-py/src/notifications.rs, through cache.rs `hget`/`hset`
  (local tier `frappe.local.cache`, then Redis), the same statements, then
  `notification_count:{doctype}` deleted for a DocType in `for_doctype` (as before for Frappe's
  five DocTypes, now for every app's).

This replaces the earlier rule (amendment above, and batch 2's kernel) under which RFrappe
deleted `notification_count:{doctype}` for Frappe's five DocTypes without reading the hash and
raised NotImplementedError on every save when an app defined `notification_config` (ERPNext
does, erpnext/hooks.py:116).

Stock paths that delete `notification_config`, and RFrappe's:
1. `clear_notification_config(user)` (frappe:frappe/desk/notifications.py:157-158, `hdel`), from
   Notification Settings `on_update` (notification_settings.py:35-38). RFrappe: that controller
   loads, and its `on_update` raises NotImplementedError, so no delete is missed.
2. The whole-site `frappe.clear_cache()` (frappe:frappe/cache_manager.py:311-317; not a
   persistent key): RFrappe's cache.rs `clear_site_cache`, the same set.
3. A database restore and an asset build, as above.
`clear_notifications(user)` (notifications.py:139-154, from `clear_user_cache`) reads the hash and
deletes counts only; RFrappe does not build it.

Compared: tools/db-diff --corpus docs4b_corpus, "qa4b notification_config clears counts on save"
and "qa4b notification_config warm hash" (the hash read back with a plain Redis client, qa_m5's
notification_config hook merged in), and every save in every corpus.

## Amendment, 2026-12-21 (BOT-03 batch 5a: notification counts, user_doc, domains)

RFrappe now reads and writes four more of stock's shared keys, with stock's names, value types,
pickle protocol 5 and no TTL. Each value passes the plain-data check of item 1, except `user_doc`
(below).

- `notification_count:{group}` (hash, one per DocType or module of `for_doctype`/`for_module`):
  field the session user, value an `int` (a count) or what the configured function returned.
  Stock: `get_notifications` reads it (frappe:frappe/desk/notifications.py:37-45, `hget` with no
  generator) and `get_notifications_for_doctypes` writes it (:51-84, `hset`). RFrappe:
  crates/frappe-py/src/desk_user.rs `notifications_get_notifications` / `notifications_for_doctypes`,
  through cache.rs `hget`/`hset` (local tier `frappe.local.cache`, then Redis).
- `user_doc` (hash): field the user, value `frappe.get_doc("User", name).as_dict()` (a
  `frappe._dict` with `datetime` values and the child rows as `frappe._dict`s), or `None` when
  the User does not exist. Stock: `UserPermissions.setup_user` (frappe:frappe/utils/user.py:
  49-66), `hget` with a generator, reached by every `frappe.get_user()`. RFrappe: desk_user.rs
  `user_perms_init`, through cache.rs `hget` with the same generator (the same statements on a
  miss: the User row, its child tables, and `active_sessions`, the Sessions read, user.py:160-195).
  The value is stock's own pickle of a `frappe._dict`, as 4a's document cache is (amendment,
  batch 4a): not plain data, read and written with stock's classes on both sides.
- `active_domains` (plain key): a `list` of `str` (the Has Domain rows of Domain Settings, then
  ""). Stock: `get_active_domains` (frappe:frappe/core/doctype/domain_settings/domain_settings.py:
  76-91), `frappe.cache.get_value` with a generator. RFrappe: desk_user.rs
  `domain_settings_get_active_domains`, cache.rs `get_value_or`.
- `active_modules` (plain key): a `list` of `str`. Stock: `get_active_modules` (:94-105).
  RFrappe: desk_user.rs `domain_settings_get_active_modules`, cache.rs `get_value_or`.

Stock paths that delete them, and RFrappe's:
1. `clear_notifications(user)` (frappe:frappe/desk/notifications.py:139-154): `hdel_names` of
   every `notification_count:{group}` for the user, or `delete_value` of them all. RFrappe:
   desk_user.rs `notifications_clear_notifications`, cache.rs `hdel_names` / `delete_values`,
   compared ("qa5a clear_notifications *").
2. `delete_notification_count_for(doctype)` from `clear_doctype_notifications` (:161-176), on every
   save of a DocType in `for_doctype`: RFrappe notifications.rs, as in batch 4b.
3. `clear_user_cache(user)` (frappe:frappe/cache_manager.py:92-106): `clear_notifications(user)`,
   then `hdel_names(user_cache_keys, user)` with `user_doc` among them (:59-79); without a user
   `delete_key(user_cache_keys)` and `clear_global_cache` (`global_cache_keys`, :23-57, with
   `active_domains` and `active_modules`). Stock reaches it from User `on_update`, `on_trash` and
   rename, session login and logout, and role changes. RFrappe: the User controller's save, delete
   and rename raise NotImplementedError (python/frappe/core/doctype/user/user.py), sessions are
   batch 3's (no `clear_user_cache` on login is built: the login route is not built), and
   `frappe.clear_cache(user=)` raises NotImplementedError; so no delete is missed, each path that
   would need one fails visibly.
4. Domain Settings `on_update` (domain_settings.py:32-41) calls `frappe.clear_cache()`. RFrappe:
   the controller is not built (getting it raises NotImplementedError), so the save fails.
5. The whole-site `frappe.clear_cache()` (cache_manager.py:297-339): RFrappe's cache.rs
   `clear_site_cache` deletes every key of the site but the persistent ones, so these four too.
6. A database restore and an asset build (flushall of the site's keys), as above.
7. `frappe.sessions.clear` (frappe:frappe/sessions.py:43-48, whitelisted): `clear_user_cache` of
   the session user. RFrappe: frappe.sessions is not built (no module; the route is not in
   serve.rs BUILT_METHODS, so the call fails visibly).
8. DocType `on_update` (frappe:frappe/core/doctype/doctype/doctype.py:603, with
   `delete_notification_count_for`, `frappe.clear_cache(doctype=)` and `clear_user_cache`):
   RFrappe has no DocType controller module (saving a DocType is not built) and
   `frappe.clear_cache(doctype=)` raises NotImplementedError.
9. `clear_permissions_cache(doctype)` (doctype.py:1961-1967: `frappe.clear_cache(doctype=)`,
   `delete_notification_count_for`, `clear_user_cache()`), from the permission manager
   (frappe:frappe/core/page/permission_manager/permission_manager.py:182, `reset`, and its other
   writers): the permission manager is not built, and `frappe.clear_cache(doctype=)` raises.
10. `frappe.defaults._clear_cache(parent)` (frappe:frappe/defaults.py:276-279), on every default
    set or cleared: `frappe.clear_cache(user=)`. RFrappe: frappe.defaults is not built (no
    module), and `frappe.clear_cache(user=)` raises NotImplementedError.
11. Login (frappe:frappe/auth.py:159, `frappe.clear_cache(user=self.user)`): the login route is
    not built (serve.rs, "login (/api/method/login)").
12. Website Settings, Website Script and Portal Settings saves (frappe:frappe/website/doctype/
    website_settings/website_settings.py:147, website_script/website_script.py:24,
    portal_settings/portal_settings.py:78, `frappe.clear_cache(user="Guest")`): RFrappe has no
    frappe.website package, so their controllers are not built and `frappe.clear_cache(user=)`
    raises in any case.
13. Migrate (frappe:frappe/migrate.py:106, `clear_notifications()` after the schema update):
    RFrappe has no frappe.migrate (rbench's migrate is not built on an RFrappe site);
    `clear_notifications` itself is built (path 1).
14. Built with this amendment's QA review: `delete_notification_count_for(doctype)`
    (notifications.py:161-162, `delete_key`, both tiers) and `clear_notification_config(user)`
    (:157-158, `hdel`) as callable names, through cache.rs `delete_value` and `hdel_names`
    ("b5a notifications helpers").

`_user_settings` (batch 4b) gains readers: `reportview.execute` and `frappe.client.get_list` with
`save_user_settings` (stock's reportview uses the qb DatabaseQuery, frappe:frappe/desk/
reportview.py:19, and its `save_user_settings` tail with `_save_user_settings`, frappe:frappe/
model/qb_query.py:239-306, through engine.rs `save_user_settings_of`), the same fields and
swallowed errors.

Compared: tools/db-diff --corpus desk5a_corpus, the cases "qa5a clear_notifications *",
"qa5a get_notifications *", "qa5a notification_count cross read" (the hash read back with a plain
Redis client and a count written by a plain client read by RFrappe), "b5a user_doc written by
get_user", "qa5a get_can_read A C G" (active_domains, active_modules) and "qa5a execute
save_user_settings", cold and warm (evidence/bot03-5a/db-diff-desk5a_corpus.txt).

## Amendment, 2026-12-21 (BOT-03 batch 5b: assignments, notification logs, tags, comments)

RFrappe now reads, writes or deletes these of stock's shared keys, with stock's names, value
types, pickle protocol 5 and no TTL. Each value passes the plain-data check of item 1.

- `doctype_modules` (plain key): a `dict` of DocType name to Module Def name. Read with a
  generator by `get_doctype_module` (frappe:frappe/modules/utils.py:293-303), which
  `_resolve_app_for_doctype` calls for every new Notification Log's `app`. RFrappe:
  crates/frappe-py/src/desk_assign.rs (`get_doctype_module`), cache.rs `get_value_or`, the same
  `SELECT name, module FROM tabDocType` on a miss. Deleted by stock in
  `_clear_doctype_cache_from_redis` (frappe:frappe/cache_manager.py:152), reached from
  `frappe.clear_cache(doctype=)` (raises NotImplementedError in RFrappe) and the whole-site
  clear (cache.rs `clear_site_cache` deletes every non-persistent key, this one too).
- `doctype_has_tags::{doctype}` (client-cache key): a `str` (the Tag Link name) or `None`, from
  `has_tags` (frappe:frappe/desk/doctype/tag_link/tag_link.py:48-54), read by Tag Link's
  `clear_cache` (:25-28), which deletes it with `client_cache.delete_value` when it is set.
  RFrappe: desk_form.rs `tag_link_has_tags` / `tag_link_clear_cache`, cache.rs `get_shared`,
  `set_shared` and `delete_shared`. Stock's ClientCache keeps the value it set in its process
  tier, `None` included, so a second read in the same request does not go to Redis
  (frappe:frappe/utils/redis_wrapper.py:567-620); RFrappe keeps it for the request in
  `frappe.local.cache` under the same key (`delete_shared` drops it), so the reads match
  ("qa5b add_tag doctype_has_tags key"). A `None` in Redis is a miss on both sides.
- `notification_config` (hash; batch 4b amendment): Notification Settings `on_update`
  (frappe:frappe/desk/doctype/notification_settings/notification_settings.py:49-51) now runs, as
  `clear_notification_config(session user)` (`hdel` of the session user's field, :157-158).
  RFrappe: desk_assign.rs `notification_settings_on_update`.
- `user_groups` (plain key): deleted (`delete_key`) by User Group `after_insert` and `on_trash`
  (frappe:frappe/core/doctype/user_group/user_group.py:23-27). RFrappe: desk_form.rs
  `user_group_clear_cache`, cache.rs `delete_values` (the site key, both tiers). RFrappe does not
  read it (`get_names_for_mentions`, frappe:frappe/desk/search.py:563-580, is not built).
- `global_search_queue` (list, a persistent key, frappe:frappe/hooks.py:622-632): `update_global_search`
  (frappe:frappe/utils/global_search.py:244-289, `sync_value_in_queue` :444-451) LPUSHes the
  `json.dumps` of {doctype, name, content, published, title, route} for every saved document with
  an indexed field (ToDo and Comment have them). RFrappe: doc.rs `update_global_search`, cache.rs
  `lpush`, the same value text (`get_formatted_value` :358-370: Text and Text Editor unescaped and
  stripped of script/style, then every tag removed; the title cut to `frappe.db.VARCHAR_LEN`). The reader
  is stock's scheduled `sync_global_search` (:373-441); RFrappe has no scheduler, so on a site
  served by RFrappe the queue is drained only by a stock scheduler. A website-published document
  of a DocType with `allow_guest_to_view` (the `published` and route branch, :273-281) raises
  NotImplementedError. Without Redis, stock writes the row directly (`sync_value`, :449-451):
  RFrappe raises NotImplementedError there.
- The website cache of a commented document's `route` (Comment `on_update` with a route,
  frappe:frappe/core/doctype/comment/comment.py:298-299, `frappe.website.utils.clear_cache(path)`,
  frappe:frappe/website/utils.py:408-441): deleted, as stock does, `home_page`
  (`clear_routing_cache`, frappe:frappe/website/router.py:323), the `website_redirects` hash's
  field for the path, `website_page::{path}`, and `website_generator_routes`, `website_pages`,
  `website_full_index`, `languages_with_name`, `languages`, `website_404`; then the
  `website_clear_cache` hooks. RFrappe: comment.rs `website_clear_cache`, cache.rs
  `delete_value`, `hdel_names`, `delete_values`. `clear_routing_cache` also clears four
  per-process `site_cache` tables of functions RFrappe does not build (none to clear). RFrappe
  reads none of these keys.
- `flow_doctype_triggers::{doctype}` and `assignment_rule_map::{doctype}` (client-cache keys,
  read by stock on every save of a ToDo, Comment, Tag, Tag Link, Notification Log, DocShare,
  Document Follow and Version): RFrappe does not read or write them; its save checks each with
  its own `SELECT ... LIMIT 1` (decision 0002, batch 4a deviations). Listed because
  tools/desk5b_corpus.py `cold5b()` drops them on both sides.

Document cache reads (stock's `document_cache::{doctype}::{name}`, which RFrappe does not read
or write: decision 0005 item 2, batch-4a-deviations.txt 8). Each 5b site where stock reads the
document cache, and RFrappe reads the row once per request instead (its request row cache):
`get_cached_value("User", session user, "full_name")` in `_add` (frappe:frappe/desk/form/
assign_to.py); `get_cached_value("User", user, "follow_shared_documents")` in `add_docshare`
(frappe:frappe/share.py); `get_cached_value("User", ..., "follow_commented_documents" /
"follow_liked_documents")` in `add_comment` and `toggle_like` (frappe:frappe/desk/form/utils.py,
frappe:frappe/desk/like.py); `get_cached_doc("Notification Settings", user)` in
`is_email_notifications_enabled_for_type` (notification_settings.py:70-98);
`get_cached_doc("User Group", ...)` in `notify_mentions` (frappe:frappe/desk/notifications.py);
`get_cached_value("User", user, "email")` in `get_email_address` (frappe:frappe/utils/
__init__.py:82-90); `frappe.db.get_value("User", user, "document_follow_notify", cache=True)` in
`_follow_document` (frappe:frappe/desk/form/document_follow.py); `get_cached_value(ref_doctype,
ref_name, "route")` in Comment `on_update` (comment.py:296-299); `is_system_user`'s
`get_cached_value("User", user, "user_type")` (frappe:frappe/permissions.py:920-921) for a user
other than the session's. The corpus warms these on both sides where a case's window would
otherwise depend on an earlier case (SETUP of "qa5b follow conditions" and "qa5b nlog get_list C").

Compared: tools/db-diff --corpus desk5b_corpus, cold and warm, including the Redis state of
the cases that read it back ("qa5b add_tag doctype_has_tags key", "qa5b nsettings on_update
clears notification_config", the group C jobs and realtime messages)
(evidence/bot03-5b/db-diff-desk5b_corpus.txt), and tools/p3-serve's 5b calls.

## Amendment, 2026-12-24 (BOT-03 batch 1b: `frappe.cache` and `@redis_cache` for the apps)

`frappe.cache` is now stock's RedisWrapper, so app code chooses what goes into the shared cache.
Stock pickles whatever it is given (frappe:frappe/utils/redis_wrapper.py:85, 239;
frappe:frappe/utils/caching.py:202). The plain-data rule of item 1 is extended for these values to
standard-library types that both implementations define alike: `datetime.date`, `datetime`, `time`,
`timedelta`, `Decimal`, `UUID`, `bytes`, `tuple`, `set` and `frozenset`. A `datetime` or `time` with a
time zone is admitted only when that is a `datetime.timezone` or a `zoneinfo.ZoneInfo`.

- The type is checked exactly, at every depth, dict keys included. A subclass, an app's own class or
  a Document is refused with NotImplementedError naming the key and the type, and nothing is written.
- The same rule holds for reading: the unpickler admits only these classes. A value that a stock
  worker wrote with another class is refused by name, not taken for a miss, because loading it would
  put one implementation's state into the other's class (item 2).
- Item 2 stands: `document_cache::*` is not read or written.

What the apps store, read from their pinned sources and not from running apps: `None`, `bool`, `int`,
`float`, `str`, `date`, `list`, `dict`, `frappe._dict` and `frozenset`, for example ERPNext's
`fiscal_years` (erpnext:erpnext/accounts/utils.py:147-168) and `doctypes_with_active_sla`
(erpnext:erpnext/support/doctype/service_level_agreement/service_level_agreement.py:500-514) and
HRMS's `get_payroll_period` (hrms:hrms/payroll/doctype/payroll_period/payroll_period.py:82-98). No app
was found to store a Document or a class of its own.

`@redis_cache` keys are stock's, Python's `hash()` of the arguments included
(frappe:frappe/utils/caching.py:170-224). The hash of a text differs between processes unless
PYTHONHASHSEED is set, so in production stock's own workers share few entries whose arguments hold
text. RFrappe copies that and does not improve on it. Sharing with text arguments was compared with
equal seeds only.

New shared key: hash `global_search`, field `search_priorities`, a list of `str`
(frappe:frappe/desk/doctype/global_search_settings/global_search_settings.py:53). Stock deletes it when
Global Search Settings is saved (:45), which RFrappe cannot do yet, and on a whole-site clear, which
RFrappe does.

`frappe.clear_cache(user=...)` is built. The notes in the amendments above that say it raises
NotImplementedError describe the state at their dates.

Rejected: pickling anything, as stock does (item 2); separate RFrappe keys for app values, which would
break the shared deletes of item 3, for example
`frappe.cache.delete_keys("currency_exchange_rate_")`
(erpnext:erpnext/accounts/doctype/currency_exchange_settings/currency_exchange_settings.py:47).

Compared: tools/cross1b (one side writes, the other reads and deletes; a refused write and a refused
read) and the `redis_cache` and RedisWrapper cases of tools/utils1b_corpus.py. Details and call sites
that were not run: docs/catalog/batch-1b-deviations.txt.

## Amendment, 2026-12-24 (BOT-03 batch 1c: four keys of `frappe.utils`)

Decided before they were built; the comparisons below are still to be run. All four hold plain data
that the rules above allow. RFrappe reads and writes each as stock does, with stock's key, value and
expiry.

- `frappe_oauth_login:<state>`, per site: a `str`, the page to return to, for 600 seconds
  (frappe:frappe/utils/oauth.py:98-118). Either implementation may serve the return from the provider,
  so the one must find what the other wrote, and reading it deletes it.
- `assets_json`, one for the bench: a `dict` of `str` to `str` (frappe:frappe/utils/__init__.py:
  1093-1111). Not used when `developer_mode` is on. It is deleted by stock's asset build
  (frappe:esbuild/esbuild.js:501-518), `clear_global_cache` and a whole-site clear
  (frappe:frappe/cache_manager.py:120, 317). RFrappe deletes it wherever it builds one of those paths
  (item 3).
- `utm_<source>_<medium>_<campaign>`, one for the bench: a `tuple` of three `str` or `None`
  (frappe:frappe/utils/data.py:3015-3019), without an expiry, as in stock.
- `thumbnail_base64`, per site, one hash field for each file: a `dict` of `str` and `int`, or `None`
  (frappe:frappe/utils/data.py:1753-1801). Deleted only with the whole site cache, so a replaced file
  keeps its old thumbnail, as in stock.

Rejected: reading the two asset files on each call instead of the `assets_json` key. A page asks for the
list once for each bundle, and a list that stock keeps until the key is deleted would differ. Rejected
too: NotImplementedError for `add_trackers_to_url` with a source, since nothing about the value prevents
building it.

To compare for each key: one side writes and the other reads, in both directions; the expiry; and the
deletes named above.

## Amendment, 2026-12-24 (BOT-03 batch 5c and 1c: the remaining keys)

Keys that these two batches read or write and that no amendment above names. Each has stock's name,
value and expiry.

- `linked_doctypes` and `linked_doctypes_without_ignore_user_permissions_enabled`, per site: hashes with
  one field for each DocType, a `dict` of plain values (frappe:frappe/desk/form/linked_with.py:917-936).
  A whole-site clear deletes both, a user's clear neither. Stock also deletes the DocType's field of the
  first in `clear_cache(doctype=)` (frappe:frappe/cache_manager.py:79-83) and the whole second hash in
  `clear_linked_doctype_cache` (frappe:frappe/core/doctype/doctype/doctype.py:2152-2153). RFrappe has
  neither path yet: the first raises NotImplementedError, the module of the second is not there.
- `automatic_linking_email`, per site: a `str` or `None`
  (frappe:frappe/email/doctype/email_account/email_account.py:1168-1174), deleted by stock when an Email
  Account is saved (:354-356).
- `insert_queue_for_{doctype}`, per site: a list of JSON texts, which stock's scheduled `save_to_db`
  empties (frappe:frappe/deferred_insert.py:16-60). It is a queue and not a cache: a whole-site clear
  leaves it alone (frappe:frappe/hooks.py:624).
- The results of `@redis_cache` on `get_modules_from_app` (frappe:frappe/utils/modules.py:147-149) and
  `is_wkhtmltopdf_valid` (frappe:frappe/utils/pdf.py:503-510), under the names of batch 1b's amendment.
  `wkhtmltopdf_version` is no shared key: stock asks `hset` and `hget` for a field of None, and both
  return before they reach Redis.
- `server_script_map`, per site, since batch 3: a `dict` of `dict`, `list` and `str`
  (frappe:frappe/core/doctype/server_script/server_script_utils.py:52-88), deleted by stock when a Server
  Script is saved or deleted, and by a whole-site clear.

RFrappe's own two keys, `doctype_meta::{doctype}::rfrappe` and `doctype_form_meta::{doctype}::rfrappe`,
are decision 0007's.

## Amendment, 2026-12-24 (BOT-03 batch 5d: desk reports)

Decision 0009, C, lists the shared keys of this batch with stock's deletions. RFrappe reads and writes them in
stock's own names and formats:

- `report_execution_time` (hash; the reference report's name to a pickled `float`, no TTL). Written after a Script
  Report ended without an error (frappe:frappe/core/doctype/report/report.py:227) and read by `run` and `get_script`
  (frappe:frappe/desk/query_report.py:197, 260). Stock deletes no field of it; only a whole-site clear does.
  RFrappe: crates/frappe-py/src/report_doc.rs, report.rs.
- `insert_queue_for_Access Log` (list): `reportview.export_query` pushes the JSON of a row before it reads anything,
  so a refused export leaves one too (frappe:frappe/desk/reportview.py:545). RFrappe: report_export.rs.
  Every `insert_queue_for_<DocType>` list is emptied by `frappe.deferred_insert.save_to_db`, which the scheduler of either
  side runs (frappe:frappe/deferred_insert.py:28-52): it takes rows from the head and puts those to be tried again back
  there. RFrappe also puts back a row whose insert it has not built, and raises, so that stock's scheduler writes it.
  Compared by tools/report-cross, "qa5d X11", in both directions.
- `bootinfo` (hash) and `sidebar_computed_base` (hash, the module's field): deleted when a Report is saved or
  deleted (report.py:121-130, frappe:frappe/desk/doctype/sidebar/sidebar.py:1557-1574), and neither read nor written.

Document cache reads that RFrappe replaces by one read per request (item 2): `get_cached_value("Report", name,
"ref_doctype")` in `export_query` (query_report.py:480), so a changed report counts at the next request on both sides
(tools/report-cross, "qa5d X9"); `get_cached_value("User", user, "email")` of both exports in the background; the User
and System Settings documents that roles, formats and messages read.

## Amendment, 2026-12-24 (BOT-03 batch 5e: `clear_cache(doctype=)`, a user's save, Kanban Board)

`frappe.clear_cache(doctype=X)`, `clear_user_settings_cache(X)`, `frappe.defaults`' writers and a save of the User
Administrator are built, and so is the Kanban Board controller. Where an amendment above says that one of them raises,
this one replaces it: batch 3 (table caches), 4a item 3, 4b items 2 and 5, 5a items 8 to 10, 5b and "5c and 1c".

What `frappe.clear_cache(doctype=X)` deletes, in stock (frappe:frappe/cache_manager.py) and in RFrappe
(crates/frappe-py/src/doctype_cache.rs). For X, for every DocType with a Table or Table MultiSelect field of X
among DocField's rows and, but during an installation, among Custom Field's (:166-184):

| Keys | Stock |
| --- | --- |
| `document_cache::{X}::*` | :157, frappe:frappe/__init__.py `clear_document_cache` |
| every key whose name contains the DocType's (`*{X}*`): `doctype_meta::`, `doctype_form_meta::`, both with `::rfrappe` too (0007), `table_columns::tab`, `masked_fields::`, `doctype_has_tags::`, `flow_doctype_triggers::`, `dynamic_link_map::`, `assignment_rule_map::`, `estimate_count::`, `notification_count:` and what else holds the name | :160 |
| the DocType's field of the hashes `last_modified`, `linked_doctypes` and `workflow` | :79-83, :161 |

and once: `notification_count:{X}` (:187), every `notifications::` key (:198), `is_table` and `doctype_modules` (:149,
:199). All of these go at once, again after the commit and again after a rollback (:141-143). Then a new `metadata_version`
(:342-346) and the routing caches with `home_page` (frappe:frappe/website/router.py:313-323). For X = "DocType" the
process's site caches go too. Before the deletes stock publishes `clear_persistent_cache` with the DocType and the site
(frappe:frappe/utils/redis_wrapper.py:676-690), on which every stock process drops its controller class of X. RFrappe
publishes the same message and does not listen to it (0007, known differences). The hash `_user_settings` is not touched.

- `clear_user_settings_cache(X)` (frappe:frappe/model/utils/user_settings.py:46-55): the fields `X::*` of `_user_settings`.
  Called by Kanban Board's `on_change` with `clear_cache(doctype=)`.
- `frappe.defaults.set_default`, `add_default`, `clear_default` (frappe:frappe/defaults.py:153-279): `defaults::{parent}`,
  `defaults::__default` and `defaults::__global`, and for a user his other caches (`clear_user_cache`, batch 1b).
- A User's save (frappe:frappe/core/doctype/user/user.py, `on_update`) and `add_all_roles_to`: that user's caches, and
  `users_for_mentions` and `enabled_users` where stock deletes them. RFrappe saves Administrator and Guest only.
- `global_search`'s field `search_priorities` (hash; `list[str]`, no TTL;
  frappe:frappe/desk/doctype/global_search_settings/global_search_settings.py:39-55): deleted by the save of Global Search
  Settings on both sides.

Still not built, and raising: `clear_doctype_cache()`, `clear_user_cache()` and `clear_defaults_cache()` without a name (every
DocType, every user), `clear_global_cache`, the DocType and Custom Field controllers, the permission manager.

Compared by tools/desk5e_corpus.py ("b5e clear_cache *", "b5e board clears the caches", each shared key seeded in stock's
shape, once at once and once after the commit's and the rollback's callbacks) and by tools/form-cross with
tools/desk5e_cross_cases.py in both directions: one side fills, the other clears ("b5e X1" to "X5", "X7"), the same with a
transaction held open, a long-lived stock process that hears RFrappe's message ("b5e X6"), and defaults set and cleared
by the other ("b5e X8").

One difference, 0007's: while a transaction that changed a DocType and cleared it is open, RFrappe writes nothing to the
DocType's shared metadata keys, and stock's readers may fill them until the commit clears them ("b5e X2").

## Amendment, 2026-12-24 (BOT-03 batch 6a: defaults, user permissions, the maps of a DocType)

`frappe.defaults` is whole, the writers of user permissions and User Permission's controller are built. Where an amendment above
says that one of them raises, this one replaces it: 5a item 10, and in 5e's "Still not built" `clear_defaults_cache()`.

- `defaults::{parent}` (client-cache key; `_dict` of key to text or list of texts, no TTL; frappe:frappe/defaults.py:241-273): read
  and filled by both, one entry for each user, `__default` and `__global`. Deleted by stock in `clear_defaults_cache(user)`
  (frappe:frappe/cache_manager.py:124-129: the user's, `__default`'s and `__global`'s; without a user every `defaults::` key),
  which `set_default`, `add_default`, `clear_default` and `clear_user_cache` call, and by the clear of the site. RFrappe:
  crates/frappe-py/src/defaults.rs and cache_manager.rs, the same keys at the same moments.
  Stock's clear of the site reads the installed apps at once and so leaves `defaults::__global` filled (frappe:frappe/
  __init__.py:957, 987); RFrappe's does the same, and the next request reads the installed apps for its module map
  there, without the separate connection of decision 0004.
- For a user, `defaults._clear_cache(parent)` (:276-279) clears his other caches too: `clear_user_cache(user)`, as in 1b. For
  `__default` and `__global` it clears the site.
- `user_permissions` (hash, field: the user; `dict` of DocType to a list of `_dict`; frappe:frappe/core/doctype/user_permission/
  user_permission.py:95-150): read and filled by both since batch 3. Deleted by the save and the delete of a User Permission
  (:38-44: the user's field) and, with the whole site's, by `clear_user_permissions` (:233-248). RFrappe: crates/frappe-py/
  src/user_permission.rs. Both publish `update_user_permissions` to the user's room after the commit.
- `assignment_rule_map::*`, `milestone_tracker_map::*`, `document_naming_rule_map::*` (client-cache keys of `get_doctype_map`):
  deleted by `clear_doctype_map(doctype, name="*")` (:222-223), a pattern: `*` for every name. RFrappe deletes them, neither
  reads nor fills them (5b).
- A share deletes no shared key of its own.

Compared by tools/perm6a_corpus.py (each write starts from one planted key of every kind that stock can delete there and
lists which are gone) and tools/perm-cross in both directions: one side writes, the other reads, with a read between the
write and the commit, a rollback, and a reader that keeps the entry in stock's client cache.
