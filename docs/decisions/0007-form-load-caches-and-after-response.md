# 0007: Form load: shared caches, and writes after the response

Status: decided 2026-12-24 by debate (frappe-expert and rust-developer agreed on A and C in their
openings and on B after one rebuttal; the lines the decision rests on were read again before
adoption). QA then tried to break it by reading stock; its findings are in B1 and Known differences.
Compared since: tools/form-cross runs the cases of Tests A, B1 and B2 with stock and RFrappe workers
on one site, tools/p3-serve and tools/desk5c_corpus.py those of C. What differs is in Known
differences.
Requirements: BOT-03 (batch 5c), ARC-01, ARC-03, ARC-04, ARC-06.
Builds on decisions 0001, 0002 and 0005. Extends 0005 (items 2 and 3).

## Question

Stock and RFrappe workers can share one site and one Redis. For `frappe.desk.form.load.getdoc`,
`getdoctype`, `get_meta_bundle` and FormMeta:

- A. `getdoc` overwrites an existing pickled Document under `document_cache::*`
  (frappe:frappe/desk/form/load.py:43-46). What does RFrappe do there?
- B. Stock caches a pickled FormMeta under `doctype_form_meta::{doctype}`
  (frappe:frappe/desk/form/meta.py:32-47). What does RFrappe cache, and what makes it stale?
- C. Where does `commit_after_response` run, and what must be observable?

## Evidence

- A. The overwrite is stock's repair for rows changed without a cache clear: ERPNext sets
  `Serial No.batch_no` with `qb.update` (erpnext:erpnext/stock/serial_batch_bundle.py:696-702) and
  reads it back with `get_cached_value` (erpnext:erpnext/stock/doctype/serial_and_batch_bundle/
  serial_and_batch_bundle.py:4367-4369). The key lives up to an hour otherwise
  (frappe:frappe/model/document.py:4037-4038).
- B. Stock's key is deleted by `delete_keys("*{doctype}*")` from `clear_cache(doctype=)`, for the
  DocType and every parent that embeds it, at once and again after commit and after rollback
  (frappe:frappe/cache_manager.py:141-184), and by the whole-site clear. `clear_global_cache` does
  not delete it (:84-89, 190-196). developer_mode neither reads nor writes it
  (frappe:frappe/desk/form/meta.py:34, 45). The value depends on its first caller: the
  Kanban fields are read under that user's permissions, and a refused read leaves its message in
  the message log (:249-260); the dashboard's labels are in that user's language.
  `masked_fields` is per user and computed on every call (:76-78).
- B. RFrappe's own Meta cache (batch 2b) had a hole, found by both sides by reading. It dropped its
  metas only when `metadata_version` changed. Stock sets a new version once, before COMMIT
  (cache_manager.py:306-308), and after COMMIT repeats only the key deletes (:141-144). An RFrappe
  request between the two reloads the old rows under the new version and keeps them.
- C. A desk form open is a GET, whose transaction is rolled back. `_seen` and the View Log persist
  because they run after the response in their own transaction, each under a savepoint, with one
  commit at the end (frappe:frappe/database/utils.py:196-239; frappe:frappe/model/document.py:
  2097-2140).

## Decision

**A. Delete, never write.** After `check_permission("read")` and before `run_onload`, RFrappe sends
one `UNLINK` for the document's `document_cache` key. If a key was removed, the live document also
goes into the request's document store, as stock's `set_value` does with `frappe.local.cache`.
`clear_document_cache` is not used: it does more than stock's `getdoc`. A caller without read
permission leaves the key alone.

**B1. Meta: one token per DocType, in place of `metadata_version`.**

- Key `doctype_meta::{doctype}::rfrappe`, on the site's prefix, value a random `str`, no TTL.
  Every stock path that deletes `doctype_meta::{doctype}` deletes it too, by the wildcard or the
  prefix. `clear_cache(doctype=)` does so again after commit and after rollback. The name is the
  DocType row's own name, not the caller's spelling.
- A cached meta is stored with the token it was loaded under. On a miss: `SET NX`, then `GET`, then
  read the database. If the `GET` finds nothing, the meta serves that transaction and is not kept.
- The tokens of the site's loaded metas are checked with one `MGET` at the first lookup of each
  transaction: again after a commit, a full rollback and RFrappe's own `clear_cache`. A long job
  therefore sees a change, as stock's client tracking makes it do. A missing or different token
  means reload, so eviction or an unreachable Redis is safe.
- An uncached read (`get_meta(doctype, cached=False)`) replaces the token and deletes stock's
  `doctype_meta::{doctype}`, at once and again after commit and after rollback. Once is not
  enough: another worker could reload the uncommitted change's old rows under the new token and
  keep them. Stock shares the value itself, so its other workers have the new meta at once. The
  reason: stock's uncached read repairs every worker by overwriting that key
  (frappe:frappe/model/meta.py:85-88), and CRM relies on it (crm:crm/api/doc.py:250-255;
  crm:crm/fcrm/doctype/crm_fields_layout/crm_fields_layout.py:65-68).

**B2. FormMeta: a shared value that only RFrappe reads.**

- Key `doctype_form_meta::{doctype}::rfrappe`, no TTL. Stock deletes it whenever it deletes its own.
  Stock's key is never read or written, and is deleted wherever stock deletes it.
- Value: the asset keys only (scripts, templates, print formats, dashboard, workflow documents,
  Kanban fields), and only for DocTypes that are not child tables. Fields come from Meta.
  `masked_fields` is computed per call. The value does not depend on Meta's token, which
  `clear_global_cache` also deletes; stock keeps its FormMeta there.
- Format: a protocol-5 pickle of plain builtins, `frappe._dict` and standard date types, checked
  before it is written. Not JSON: an ERPNext test reads `creation` from `__print_formats` as a
  datetime. Workflow documents are stored as `as_dict` and rebuilt with `get_doc`. If an app's
  dashboard returns any other type, the bundle is built on each call and not stored.
- developer_mode and `cached=False` neither read nor write it. With Redis down, or when the key holds
  a value that RFrappe cannot read or did not write, it is built and stored again.
- The first caller's language and permissions, the refused Kanban read's message on the cold call
  only, and the unguarded write after a miss stay as in stock.

**C. Stock's structure.** One manager per request on `request.commit_after_response`; its `run` is
queued on `request.after_response`, which RFrappe's Rust request cycle already drains (ARC-01).
Order: the request's own commit or rollback, the body, this manager, `session.update`,
`frappe.destroy`. Without a request, or under `frappe.in_test`, the function runs at once, with no
savepoint and no commit, and its errors reach the caller. A failed request still drains the queue.
No Rust borrow or lock is held across a callback (ARC-04). The closing iterator runs
`frappe.destroy` in a `finally`, so a callback that panics cannot leave its transaction open
(ARC-03).

## Tests

- A: stock warms a document's cache; its row is changed without a clear; RFrappe opens the form; a
  new stock process reads the new value. As a user without read, the key survives.
- B1: stock saves a Property Setter and holds the transaction open; RFrappe serves a request; stock
  commits; RFrappe's next request sees the change. The same through a parent of a changed child
  table. An uncached read in one worker is seen by another, also when a third request falls between
  that read and its commit. A long job sees a change after its commit.
- B2: the same with a Client Script and `getdoctype`. A user without Desk User calls it twice: the
  message comes on the cold call only.
- C: GET `getdoc` on a DocType with `track_views` and `track_seen` and a View Log hook that fails:
  the body arrives first, the Error Log and `_seen` are committed. A callback that panics leaves no
  connection and no row lock. Two tenants alternate in one worker.

## Rejected alternatives

- Leave `document_cache` alone: stock workers would keep a stale document that stock's own form open
  repairs.
- Write a pickle stock can load, for A or B: a pickled Document carries one implementation's class
  and state (0005, item 2).
- Build FormMeta on every call: simplest, and the rust-developer's first position. It repeats the
  Kanban message for every user without the role, where stock shows it to the first caller only; it
  serves new form scripts after a bare `git pull` while the old Python still runs; and every warm
  call sends statements stock does not.
- A FormMeta held per process under a token: a recycled worker would rebuild from disk while stock
  reads Redis, and workers would disagree on the parts that depend on the caller.
- Keep `metadata_version` for Meta: it is set before COMMIT.

## Known differences

- After `getdoc`, stock's next cached read of that document is one cold load.
- Stock and RFrappe hold separate FormMeta copies, which can be filled at different times by
  different first callers.
- After `clear_global_cache`, RFrappe's bundle has fresh fields where stock's FormMeta keeps its old
  ones.
- Only while stock and RFrappe workers serve the same site: a change that stock makes without a
  cache clear and repairs with its own uncached read stays unseen by RFrappe until something else
  clears that DocType or the worker restarts, because stock overwrites its key and deletes
  nothing. Two such paths are known: CRM's quick filters (crm:crm/api/doc.py:249-255), and
  `sync_customizations`, which `bench migrate` runs after its last whole-site clear
  (frappe:frappe/modules/utils.py:145-251; frappe:frappe/migrate.py:88, 189). For the owner to
  accept; closing it needs Redis client tracking of stock's keys in every RFrappe process.
- The whole-site `clear_cache()` is not repeated after commit
  (frappe:frappe/cache_manager.py:311-324), and renaming a DocType uses it before its commit
  (frappe:frappe/model/rename_doc.py:212-213). A request in between can keep the old rows. Stock
  has the same race.
- The new tokens after such a transaction can find no Redis. The worker remembers them and sends
  them before it next asks Redis for a token. Until then, or for good if the worker ends first (an
  rq work-horse ends with its job), a worker that reloaded the old rows in between keeps them, and
  so does stock's key. Stock loses the deletes that `clear_cache(doctype=)` repeats after the commit
  in the same case, and does not try again (frappe:frappe/utils/redis_wrapper.py:159-168, 191-194).
- Stock's `clear_cache(doctype=)` also tells every process of the bench to forget that DocType's
  controller and lazy class (it publishes `clear_persistent_cache`: frappe:frappe/cache_manager.py:
  132-134; frappe:frappe/utils/redis_wrapper.py:676-690, 700-711). RFrappe does not listen: a worker
  keeps the classes it resolved until it restarts. That is wrong for a custom DocType that is made a
  tree (its documents stay plain Documents, which keep no `lft` and `rgt`) or that moves to another
  module, and for a new table field on a lazy document (it has no loader). A restart clears it.
- Inside one long transaction a change made by another worker is seen only after the next commit or
  rollback. Stock's client tracking drops its copy at once.
- A request whose snapshot is older than stock's commit can store old rows under a fresh token.
  Stock has the same race and writes the result to the shared key.

## What would reopen it

An app that tests for a `document_cache` key's existence; a stock path, beyond the two listed above,
that changes metadata and deletes neither `*{doctype}*` nor `doctype_meta::*`, where stock itself is
not stale; the owner not accepting those two; or a measured cost of the `MGET` per transaction on
real requests.
