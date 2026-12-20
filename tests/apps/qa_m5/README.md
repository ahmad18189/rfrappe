# qa_m5

A test app, not for production. It defines "M5 Order" (submittable, named by its title, a Link
to User, a child table "M5 Order Item") with every controller hook and a `doc_events` hook for
each event, all recording into `qa_m5.trace.EVENTS`. Its controller also overrides five steps
(`check_if_latest`, `run_before_save_methods`, `db_insert`, `submit`, `cancel`); each override
records itself and calls `super()`. `tools/m5-lifecycle` installs it on two
stock sites and runs the same scenario under stock Frappe and RFrappe.

Piece 3 (`tools/p3-serve`): `qa_m5.p3` holds the whitelisted probes and the jobs the request
and worker comparison calls, a `before_request`/`before_job` hook that writes
`select 'qa-p3:<step>'` to the general log, an `after_insert` handler that re-enters `frappe` for
orders titled `p3-reentry*` (ARC-04), the SRS ARC-04 case for orders titled `p3-arc04-*` (an
`on_update` that reads the order and inserts note B, whose `after_insert` queries, deletes a scratch
note, saves a third note and asks for a commit), an `after_request` hook that names the serving pid
in `X-QA-Pid`, the Guest `probe` that lists `frappe.local`, and the ARC-05 calls that SIGKILL their
own worker or horse. On RFrappe the ARC-01 trace is started by Rust (`RFRAPPE_TRACE`); the hooks
only write it to the file the `X-QA-Trace` header or `trace` kwarg names.
`qa_m5.trace.has_permission` refuses orders titled `p3-private` to the clerk (the 403 call).
