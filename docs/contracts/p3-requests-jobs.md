# Piece 3 stock contract: requests, jobs and workers (Frappe 16.66.0)

Read from the pinned source by frappe-expert (frappe 16.66.0, rq 2.6.1, Frappe's gunicorn fork at
54b59ca = 23.0.0, werkzeug 3.1.9). Requirements: ARC-01, ARC-03, ARC-04, ARC-05; next to them
API-01 to API-05, JOB-01, JOB-02, JOB-04, JOB-06. Read the cited lines before building.

## 1. HTTP

Routes (frappe:frappe/api/v1.py:146-154, mounted at /api and /api/v1 by frappe:frappe/api/__init__.py:91-100):
- POST /api/resource/<dt> -> create_doc (v1.py:42-45): new_doc(**data).insert().copy_with_fieldlevel_read_permissions().
- GET /api/resource/<dt>/<name> -> read_doc (v1.py:73-87): check_permission("read"), apply_fieldlevel_read_permissions.
- PUT -> update_doc (v1.py:48-63): get_doc(for_update=True), check_permission("write"), drop `flags`, update, save.
- DELETE -> delete_doc (v1.py:66-70): status 202, body {"data":"ok"}.
- POST /api/method/frappe.client.submit {doc} (frappe:frappe/client.py:304-314); frappe.client.cancel {doctype, name}
  (client.py:317-326); POST/PUT only. Dispatch handle_rpc_call (v1.py:33-39) -> frappe:frappe/handler.py:49-89
  (execute_cmd, is_whitelisted, is_valid_http_method, frappe.call(method, **form_dict)); result in response["message"].
- /api/v2 (frappe:frappe/api/v2.py:289-331) uses errors:[...] / messages:[...] (response.py:54-60,212-219): not needed; v1 only.

Order (frappe:frappe/app.py:109-179):
1. init_request (app.py:190-221): init(site, force=True, is_request=True) (release_local first,
   frappe:frappe/__init__.py:157-158); connect(set_admin_as_user=False); maintenance_mode; make_form_dict
   (app.py:341-360: JSON body when is_json, else args+form, `_` popped); HTTPRequest() (frappe:frappe/auth.py:33-51:
   request IP, cookies, LoginManager, lang, CSRF); before_request hooks (frappe:frappe/hooks.py:538-543: recorder,
   monitor.start, rate_limiter.apply, oauth2.set_cors_for_privileged_requests).
2. validate_auth (auth.py:641-664) after HTTPRequest. `Authorization: token key:secret`: validate_auth_via_api_keys
   (auth.py:707-730; Basic = base64 of the pair); validate_api_key_secret (auth.py:733-759): User with api_key, enabled=1;
   secret = get_decrypted_password("User", name, "api_secret") (__Auth encrypted=1, Fernet with site encryption_key,
   frappe:frappe/utils/password.py:23-38,218-223), compared with ==; set_user(user) (__init__.py:381-394), form_dict
   restored (auth.py:757). Bad/missing key -> AuthenticationError 401; two-part header leaving Guest -> 401 (auth.py:656-657).
3. CSRF with token auth: LoginManager resumed the shared Guest session (no sid cookie, auth.py:139-149), no csrf_token,
   validate_csrf_token returns early (auth.py:86-99): no CSRF header needed.
4. Alternative POST /api/method/login (usr, pwd): Session.start writes tabSessions (sha256(sid)) + Redis hash `session`
   (frappe:frappe/sessions.py:295-360), sid cookie; unsafe requests need X-Frappe-CSRF-Token. Not used by the harness.
5. Terminal transaction (app.py:157-163,441-455): success -> sync_database: commit(chain=True) if method in
   UNSAFE_HTTP_METHODS (POST, PUT, DELETE, PATCH; auth.py:29) or flags.commit, else rollback(chain=True) (GET rolls back);
   exception -> handle_exception then db.rollback(chain=True).
6. after_request hooks (app.py:182-187; monitor.stop, flow.launcher.add_to_page); errors logged and swallowed.
7. log_request (only enable_frappe_logger); process_response (app.py:262-292): Cache-Control
   no-store,no-cache,must-revalidate,max-age=0; rate-limit headers; X-Frappe-Request-Id only with conf.monitor
   (frappe:frappe/monitor.py:25-27,42-45); CORS, response_headers, cookies.
8. Body (response.py:91-156): orjson of frappe.local.response, application/json; empty `docs` removed;
   http_status_code popped into the status line; _make_logs_v1 (response.py:190-209): _server_messages (JSON list of JSON
   strings), _error_message; exc, _exc_source, _debug_messages only if traceback allowed.
9. Errors (app.py:363-438, response.py:39-78): /api/ with Accept not starting with `text` -> JSON report_error(status).
   Status from exception http_status_code (frappe:frappe/exceptions.py): ValidationError 417, AuthenticationError 401,
   PermissionError 403, DoesNotExistError 404, NameError/duplicate 409, CSRFTokenError 400, rate limit 429, else 500.
   Body always exc_type; `exception` only if is_traceback_allowed() (response.py:68-78: _dev_server, or System Settings
   allow_error_traceback for a system user; not developer_mode). Status >= 500 or developer_mode: log_error_snapshot,
   Error Log via defer_insert to Redis (frappe:frappe/utils/error.py:205-212). werkzeug HTTPException -> werkzeug response.
10. after_response_wrapper ClosingIterator (app.py:91-106): after the body, rate_limiter.update, recorder.dump, deferred
    callbacks, then frappe.destroy (__init__.py:329-335: db.close(), release_local).
11. Other writes per request: sync_database queues session_obj.update (app.py:454-455); with token auth set_user emptied
    session.data so the update branch always runs (sessions.py:448-487): UPDATE tabSessions WHERE sid='Guest' (0 rows),
    UPDATE tabUser SET last_active, last_ip for the API user, a second commit after the response, HSET session Guest.
    User.last_active changes on every successful token request, GET included (from the code; to probe). API Request Log
    (deferred) only with log_api_requests (api/__init__.py:47-56). No Access Log on this path.

## 2. Jobs

1. enqueue (frappe:frappe/utils/background_jobs.py:124-258): job id "{site}||{uuid4}" or "{site}||{job_id with ':'->'|'}"
   (bj.py:777-789); queue "{bench_id}:{qtype}" (bj.py:750-757), bench_id from common config or bench path with '/'->'-'
   (frappe:frappe/utils/__init__.py:662-663), shared by the bench; timeouts short/default 300, long 1500 (bj.py:102-121);
   q.enqueue_call("frappe.utils.background_jobs.execute_job", kwargs={site, user, method, event, job_name, is_async,
   kwargs}, timeout, at_front, job_id, failure_ttl=7d, result_ttl=600, on_failure=Callback(truncate_failed_registry))
   (bj.py:225-251); rq:job:<id> `data` = pickle(HIGHEST_PROTOCOL) of (func_name, instance, args, kwargs)
   (rq:rq/job.py:161,569-570, rq:rq/serializers.py:16-18); list rq:queue:<qname> (rq:rq/queue.py:81); now=True ->
   frappe.call directly (bj.py:200-202); enqueue_after_commit -> frappe.db.after_commit or defer_enqueue_after_commit
   scope (bj.py:253-256,56-98); rollback dropping it: unverified.
2. Worker: bench worker [--queue] [--burst] (frappe:frappe/commands/scheduler.py:195-211) -> start_worker
   (bj.py:409-450): plain rq.Worker (fork a work-horse per job), with_scheduler=False; FrappeWorker/NoFork only for
   worker-pool (bj.py:472-580). Horse: main_work_horse -> perform_job -> os._exit(0/1) (rq:rq/worker.py:1496-1512).
3. _execute_job (bj.py:303-406): init(site, force=True, is_job=True), connect() (Administrator), set_user(user);
   frappe.local.job; before_job hooks (recorder, monitor.start); method(**kwargs); success commit; generic exception:
   rollback, log_error (Error Log row), commit, re-raise (RQ marks failed, on_failure); deadlock / lock timeout /
   RetryBackgroundJobError: rollback, destroy, sleep(retry+1), up to 5 retries; finally after_job hooks (recorder dump,
   monitor.stop, release_document_locks), after_job callbacks, destroy().
4. Horse SIGKILL (rq:rq/worker.py:1662-1686): non-zero waitpid, job not FINISHED -> ended_at, handle_work_horse_killed,
   handle_job_failure exc_string 'Work-horse terminated unexpectedly; waitpid returned 9 (signal 9); ' -> FailedJobRegistry;
   worker IDLE, takes the next job (worker.py:1697). No Error Log; uncommitted transaction dies with the connection.
   Whether the failure callback runs on this path: unverified (worker.py:1462-1467).
5. Whole worker dies: job stays in StartedJobRegistry; another worker's run_maintenance_tasks (worker.py:966-979) ->
   StartedJobRegistry.cleanup -> Failed with AbandonedJobError after heartbeat expiry (rq:rq/registry.py:255-301).

## 3. gunicorn

1. Production (bench:bench/config/templates/supervisor.conf:7): gunicorn -b 127.0.0.1:<port> -w N --max-requests M
   --max-requests-jitter J -t <http_timeout> --graceful-timeout 30 frappe.app:application --preload; sync workers.
2. bench serve = werkzeug run_simple with DEV_SERVER (frappe:frappe/commands/utils.py:846, app.py:506-520): changes
   traceback exposure and request IP; not the comparison target.
3. Worker abort mid-request: reaped by the arbiter (gunicorn:arbiter.py:511-540), replacement forked from the preloaded
   master (arbiter.py:566-636). Client gets no HTTP response (connection closed/reset; 502 behind nginx; inferred).
   A Python exception never reaches gunicorn (application always returns a response); only one escaping the app gives
   gunicorn's own 500 (workers/base.py:206-267).
4. The open transaction dies with the connection; the next request on the new worker starts fresh.

## 4. Two tenants in one process

1. Each request/job: init(force=True) -> release_local; local.* rebuilt per site (__init__.py:157-226).
2. DB: one connection per request/job in connect, no pool; destroy closes it (__init__.py:270,329-335).
3. Process globals shared by sites: frappe.cache Redis client (keys "{db_name}|key", frappe:frappe/utils/redis_wrapper.py:60-70);
   client_cache, @site_cache, lru_cache (e.g. get_queues_timeout), cached site config (cached=is_request, __init__.py:199);
   the RQ connection.
4. Must not survive: everything under frappe.local (db, session, session_obj, form_dict, flags, request, job,
   locked_documents, response_headers, cookie_manager, login_manager, monitor) and the DB connection.
5. Stock forks a work-horse per job (parent isolated by construction); only the NoFork pool relies on init/destroy.

## 5. Harness

- gunicorn as in 3.1 with -w 1 or 2 and --preload; no DEV_SERVER; developer_mode 0, allow_error_traceback 0; monitor,
  log_api_requests, enable_frappe_logger off.
- Auth: Authorization: token <api_key>:<api_secret>, Accept and Content-Type application/json; no cookies, no CSRF.
- Endpoints on M5 Order: POST resource (200), GET (200), PUT (200), frappe.client.submit, frappe.client.cancel, DELETE a
  draft (202); errors 417, 404, 403, 409, 401. Compare DB rows after each call, not only the response.
- Jobs: enqueue(method, queue="short", job_id=...), then a burst worker on that queue; check rq:job:<site>||<id>
  (status, exc_info), the FailedJobRegistry, Error Log rows, committed rows. ARC-05: a job that SIGKILLs itself, then a
  normal job in the same burst; a stock-enqueued payload loads in RFrappe's worker and the reverse.
- Normalise: hash names, creation, modified; job uuid, enqueued_at/started_at/ended_at, worker names; Date, Server,
  rate-limit headers, Set-Cookie (check whether Guest cookies are set); User.last_active, last_ip; parse _server_messages.
- Deferred-insert Error Log / API Request Log reach the DB only when flushed: flush explicitly or exclude.
