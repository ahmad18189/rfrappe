"""Piece 3 scenario for tools/p3-serve: the same scripted calls against stock (m5a + m5c) and
RFrappe (m5b + m5d), tenants interleaved by Host. Each call is a dict:

  step    marker sent as X-QA-Step (the qa_m5 before_request hook writes it to the general log)
  site    "X" (m5a / m5b) or "Y" (m5c / m5d)
  user    "admin" or "clerk": whose API key goes in `Authorization: token key:secret`
  method, path, body
  expect  the status the contract gives (docs/contracts/p3-requests-jobs.md); checked on both sides
  kind    "die" for the ARC-05 call that kills its worker (no response expected); "arc04" for the
          ARC-04 nested save (10 s limit, one commit, connection and site/user checks)
  seek_new_pid  repeat the (read-only) call until a worker that was not alive before "die"
          serves it (ARC-05); each attempt has its own marker, the compared one is the hit
  timeout seconds the call may take; a timeout is a failure

`doc_from` names an earlier step whose response `data` is sent as the `doc` of frappe.client.submit.
"""

ORDER = "/api/resource/M5 Order"


def order(title, amount, **extra):
	return {"title": title, "amount": amount, "items": [{"item": "a", "qty": 1}], **extra}


CALLS = [
	{"step": "probe-0", "site": "X", "user": "admin", "method": "GET", "path": "/api/method/qa_m5.p3.probe", "expect": 200},
	{"step": "insert-x", "site": "X", "user": "admin", "method": "POST", "path": ORDER, "body": order("p3-o1", 1), "expect": 200},
	{"step": "insert-y", "site": "Y", "user": "admin", "method": "POST", "path": ORDER, "body": order("p3-o1", 10), "expect": 200},
	{"step": "get-x", "site": "X", "user": "admin", "method": "GET", "path": ORDER + "/p3-o1", "expect": 200},
	{"step": "put-x", "site": "X", "user": "clerk", "method": "PUT", "path": ORDER + "/p3-o1", "body": {"amount": 2}, "expect": 200, "trace": True},
	{"step": "get-y", "site": "Y", "user": "admin", "method": "GET", "path": ORDER + "/p3-o1", "expect": 200},
	{"step": "submit-x", "site": "X", "user": "clerk", "method": "POST", "path": "/api/method/frappe.client.submit", "doc_from": "put-x", "expect": 200},
	{"step": "cancel-x", "site": "X", "user": "clerk", "method": "POST", "path": "/api/method/frappe.client.cancel", "body": {"doctype": "M5 Order", "name": "p3-o1"}, "expect": 200},
	{"step": "insert-o2", "site": "X", "user": "admin", "method": "POST", "path": ORDER, "body": order("p3-o2", 3), "expect": 200},
	{"step": "delete-o2", "site": "X", "user": "admin", "method": "DELETE", "path": ORDER + "/p3-o2", "expect": 202},
	{"step": "e417-mandatory", "site": "X", "user": "admin", "method": "POST", "path": ORDER, "body": {"amount": 1}, "expect": 417},
	{"step": "e404", "site": "X", "user": "admin", "method": "GET", "path": ORDER + "/p3-missing", "expect": 404},
	{"step": "insert-private", "site": "X", "user": "admin", "method": "POST", "path": ORDER, "body": order("p3-private", 4), "expect": 200},
	{"step": "e403", "site": "X", "user": "clerk", "method": "GET", "path": ORDER + "/p3-private", "expect": 403},
	{"step": "e409", "site": "Y", "user": "admin", "method": "POST", "path": ORDER, "body": order("p3-o1", 11), "expect": 409},
	{"step": "e401", "site": "X", "user": "bad", "method": "GET", "path": ORDER + "/p3-o1", "expect": 401},
	{"step": "reentry-http", "site": "X", "user": "clerk", "method": "POST", "path": ORDER, "body": order("p3-reentry-http", 7), "expect": 200},
	{"step": "arc04-setup-http", "site": "X", "user": "admin", "method": "POST", "path": "/api/method/qa_m5.p3.arc04_setup", "body": {"tag": "http"}, "expect": 200},
	{"step": "arc04-http", "site": "X", "user": "clerk", "method": "PUT", "path": ORDER + "/p3-arc04-http", "body": {"amount": 2}, "expect": 200, "kind": "arc04", "timeout": 10},
	{"step": "arc04-setup-job", "site": "X", "user": "admin", "method": "POST", "path": "/api/method/qa_m5.p3.arc04_setup", "body": {"tag": "job"}, "expect": 200},
	{"step": "enqueue-arc04", "site": "X", "user": "clerk", "method": "POST", "path": "/api/method/qa_m5.p3.enqueue_one", "body": {"step": "arc04-job", "title": "p3-arc04-job", "amount": 2, "method": "save", "timeout": 10}, "expect": 200},
	{"step": "conn-y", "site": "Y", "user": "clerk", "method": "GET", "path": "/api/method/qa_m5.p3.connection", "expect": 200},
	# ARC-03 on the error path: an unhandled exception (500); the checks run right after it.
	{"step": "arc03-500", "site": "X", "user": "admin", "method": "POST", "path": "/api/method/qa_m5.p3.boom", "expect": 500},
	{"step": "die", "site": "X", "user": "admin", "method": "POST", "path": "/api/method/qa_m5.p3.die", "kind": "die"},
	{"step": "after-die", "site": "X", "user": "admin", "method": "GET", "path": ORDER + "/p3-o1", "expect": 200, "seek_new_pid": True},
	{"step": "enqueue", "site": "X", "user": "admin", "method": "POST", "path": "/api/method/qa_m5.p3.enqueue_jobs", "body": {"step": "jobs"}, "expect": 200},
	{"step": "enqueue-trace", "site": "Y", "user": "clerk", "method": "POST", "path": "/api/method/qa_m5.p3.enqueue_one", "body": {"step": "trace", "title": "p3-o1", "amount": 8, "trace": "TRACE", "method": "save"}, "expect": 200},
	{"step": "enqueue-cross", "site": "X", "user": "clerk", "method": "POST", "path": "/api/method/qa_m5.p3.enqueue_one", "body": {"step": "cross", "title": "p3-job-cross", "amount": 9, "queue": "CROSS"}, "expect": 200},
]

# Job ids the scenario enqueues (qa_m5.p3.enqueue_jobs / enqueue_one), without the "{site}||" prefix.
JOBS = {
	"X": ["p3-jobs-0-insert", "p3-jobs-1-reentry", "p3-jobs-2-fail", "p3-jobs-3-die", "p3-jobs-4-insert", "p3-jobs-after-commit", "p3-arc04-job", "p3-cross"],
	"Y": ["p3-trace"],
}


# ---- BOT-03 batch 5a (QA's route calls, internal/qa5a-cases.md in Rbench, CALLS_5A) ---------------
# Run after CALLS on the same servers. "guest" sends no Authorization. QA's last call (delete_bulk
# enqueued by dotted string and drained by the other side's worker) is not here: qa_m5.p3's
# enqueue_one sends only its own job_* methods; the queued payload of delete_bulk is compared in
# tools/desk5a_corpus.py ("qa5a delete_bulk enqueue payload", "b5a delete_items enqueue").
SEARCH = "/api/method/frappe.desk.search.search_link"
GET = "/api/method/frappe.desk.reportview.get"

CALLS_5A = [
 # search_link (crm:frontend/src/components/Controls/Link.vue:139-143 GET; hrms:frontend/src/components/Link.vue:55-60 POST)
 {"step": "q5a-sl-get", "site": "X", "user": "admin", "method": "GET", "path": SEARCH + "?doctype=M5 Search Doc&txt=al", "expect": 200},        # Cache-Control: private,max-age=60,stale-while-revalidate=300
 {"step": "q5a-sl-get-filters", "site": "X", "user": "clerk", "method": "GET", "path": SEARCH + '?doctype=M5 Search Doc&txt=&filters={"kind":"A"}', "expect": 200},
 {"step": "q5a-sl-post", "site": "X", "user": "clerk", "method": "POST", "path": SEARCH, "body": {"doctype": "M5 Search Doc", "txt": "al", "filters": {"kind": "A"}}, "expect": 200},   # no Cache-Control from http_cache
 {"step": "q5a-sl-v2", "site": "X", "user": "admin", "method": "GET", "path": "/api/v2/method/frappe.desk.search.search_link?doctype=M5 Search Doc&txt=al", "expect": 200},   # path contains the name
 {"step": "q5a-sl-guest", "site": "X", "user": "guest", "method": "GET", "path": SEARCH + "?doctype=M5 Search Doc&txt=al", "expect": 403},   # not allow_guest; no Cache-Control
 {"step": "q5a-sl-404-page", "site": "X", "user": "admin", "method": "GET", "path": SEARCH + "?doctype=M5 Search Doc&txt=a&query=qa_m5.search.query_nowl", "expect": 404},   # HTML page; compare Content-Type, Cache-Control (http_cache vs local.no_cache), title text
 {"step": "q5a-sl-dataerror", "site": "X", "user": "admin", "method": "GET", "path": SEARCH + "?doctype=M5 Search Doc&txt=a&searchfield=name`", "expect": 417},
 # QA B1: the whitelist's argument type validation over HTTP (frappe:frappe/utils/typing_validations.py).
 {"step": "q5a-sl-iup-string", "site": "X", "user": "clerk", "method": "GET", "path": SEARCH + "?doctype=M5 Perm Ref&txt=&ignore_user_permissions=0&reference_doctype=M5 Search Doc&link_fieldname=other_ref", "expect": 200},
 {"step": "q5a-sl-bad-page-length", "site": "X", "user": "admin", "method": "GET", "path": SEARCH + "?doctype=M5 Search Doc&txt=&page_length=abc", "expect": 417},
 {"step": "q5a-sl-user", "site": "X", "user": "clerk", "method": "GET", "path": SEARCH + "?doctype=User&txt=m5", "expect": 200},             # user_query (frappe:frappe/hooks.py:219)
 {"step": "q5a-sl-image", "site": "X", "user": "admin", "method": "POST", "path": SEARCH, "body": {"doctype": "M5 Search Doc", "txt": "al", "include_image": 1, "page_length": "5", "start": "0"}, "expect": 200},
 {"step": "q5a-sl-missing-doctype", "site": "X", "user": "admin", "method": "GET", "path": SEARCH + "?doctype=Nope&txt=a", "expect": 404},   # DoesNotExistError from get_meta: compare status
 {"step": "q5a-sl-crm-contact", "site": "X", "user": "admin", "method": "POST", "path": SEARCH, "body": {"txt": "", "doctype": "Contact"}, "expect": 200},  # crm:frontend/src/pages/Deal.vue:620
 # reportview.get (hrms:frontend/src/components/ListView.vue:218-224, 357-370: POST, 4-element filters, docstatus "!=" "2")
 {"step": "q5a-get-hrms-form", "site": "X", "user": "clerk", "method": "POST", "path": GET, "body": {"doctype": "M5 Search Doc", "fields": ["name", "label_text", "_assign"], "order_by": "`tabM5 Search Doc`.modified desc",
   "page_length": 50, "start": 0, "filters": [["M5 Search Doc", "docstatus", "!=", "2"], ["M5 Search Doc", "enabled", "=", 1]]}, "expect": 200},   # keys/values/user_info, user_info for m5-clerk only (nobody@ missing)
 {"step": "q5a-get-empty", "site": "X", "user": "admin", "method": "POST", "path": GET, "body": {"doctype": "M5 Search Doc", "fields": ["name"], "filters": [["M5 Search Doc", "name", "=", "zz"]]}, "expect": 200},   # message == [] (compress returns data, :374-375)
 {"step": "q5a-get-json-strings", "site": "X", "user": "admin", "method": "GET", "path": GET + '?doctype=M5 Search Doc&fields=["name","amount"]&filters={"enabled":1}&start=1&page_length=2&order_by=name asc', "expect": 200},
 {"step": "q5a-get-disallowed", "site": "X", "user": "clerk", "method": "POST", "path": GET, "body": {"doctype": "M5 Search Doc", "fields": ["name", "ref"], "ignore_permissions": 1, "user": "Administrator", "view": "Report", "join": "x", "cmd": "y"}, "expect": 417},   # stripped (:315-318); ref-c row absent
 {"step": "q5a-get-report-hide", "site": "X", "user": "admin", "method": "POST", "path": GET, "body": {"doctype": "M5 Search Doc", "fields": ["name", "hidden_rep"], "view": "Report"}, "expect": 200},   # view stripped first: hidden_rep KEPT
 {"step": "q5a-get-permlevel", "site": "X", "user": "clerk", "method": "POST", "path": GET, "body": {"doctype": "M5 Search Doc", "fields": ["name", "secret"]}, "expect": 200},   # secret removed silently
 {"step": "q5a-get-wildcard", "site": "X", "user": "clerk", "method": "POST", "path": GET, "body": {"doctype": "M5 Search Doc", "fields": "*", "page_length": 1, "order_by": "name asc"}, "expect": 200},
 {"step": "q5a-get-invalid-field", "site": "X", "user": "admin", "method": "POST", "path": GET, "body": {"doctype": "M5 Search Doc", "fields": ["nope"]}, "expect": 417},   # "Field not permitted in query: nope"
 {"step": "q5a-get-indexerror", "site": "X", "user": "admin", "method": "POST", "path": GET, "body": {"doctype": "M5 Search Doc", "fields": ["now()"]}, "expect": 500},
 {"step": "q5a-get-aggregate", "site": "X", "user": "admin", "method": "POST", "path": GET, "body": {"doctype": "M5 Search Doc", "fields": ["kind"], "group_by": "kind", "aggregate_function": "count", "aggregate_on_doctype": "M5 Search Doc", "aggregate_on_field": "name", "order_by": "kind asc"}, "expect": 200},
 {"step": "q5a-get-comment-count", "site": "X", "user": "admin", "method": "POST", "path": GET, "body": {"doctype": "M5 Search Doc", "fields": ["name"], "with_comment_count": 1, "filters": {"name": "s-alpha"}}, "expect": 200},
 {"step": "q5a-get-link-titles", "site": "X", "user": "admin", "method": "POST", "path": GET, "body": {"doctype": "User", "fields": ["name", "language"], "filters": {"name": "Administrator"}, "with_link_titles": 1}, "expect": 200},   # top-level _link_titles {"Language::en": ...}
 {"step": "q5a-get-total-row", "site": "X", "user": "admin", "method": "POST", "path": GET, "body": {"doctype": "M5 Search Doc", "fields": ["name", "amount"], "add_total_row": 1, "order_by": "name asc"}, "expect": 500},   # needs query_report.add_total_row
 {"step": "q5a-get-guest", "site": "X", "user": "guest", "method": "POST", "path": GET, "body": {"doctype": "M5 Search Doc"}, "expect": 403},
 {"step": "q5a-get-user-settings", "site": "X", "user": "clerk", "method": "POST", "path": GET, "body": {"doctype": "M5 Note", "fields": ["name"], "user_settings": "{\"x\": 1}"}, "expect": 200},   # _user_settings field written on cold, never updated
 {"step": "q5a-get-y-tenant", "site": "Y", "user": "admin", "method": "GET", "path": GET + "?doctype=M5 Search Doc&fields=[\"name\"]", "expect": 200},   # Y has no rows: [] ; tenant isolation of the lru/meta caches
 # frappe.client.get_list and /api/resource (frappe:frappe/api/v1.py:10-30)
 {"step": "q5a-client-get-list", "site": "X", "user": "clerk", "method": "POST", "path": "/api/method/frappe.client.get_list", "body": {"doctype": "M5 Search Doc", "fields": ["name", "ref"], "limit_page_length": 0}, "expect": 200},
 {"step": "q5a-client-get-list-get", "site": "X", "user": "admin", "method": "GET", "path": "/api/method/frappe.client.get_list?doctype=M5 Search Doc&as_dict=0&limit_page_length=2", "expect": 200},   # as_dict "0" through whitelist type coercion: compare shape
 {"step": "q5a-resource-list", "site": "X", "user": "clerk", "method": "GET", "path": "/api/resource/M5 Search Doc?fields=[\"name\",\"secret\"]&limit=2", "expect": 200},
 {"step": "q5a-client-get-list-expand", "site": "X", "user": "admin", "method": "POST", "path": "/api/method/frappe.client.get_list", "body": {"doctype": "M5 Search Doc", "fields": ["name", "party"], "expand": ["party"], "filters": {"name": "s-alpha"}}, "expect": 200},
 # calendar.get_events (erpnext task_calendar.js:22 etc.)
 {"step": "q5a-get-events", "site": "X", "user": "clerk", "method": "GET", "path": "/api/method/frappe.desk.calendar.get_events?doctype=M5 Search Doc&start=2026-11-30&end=2026-12-31&field_map={\"start\":\"starts_on\",\"end\":\"ends_on\",\"title\":\"label_text\"}", "expect": 200},
 {"step": "q5a-get-events-bad-field", "site": "X", "user": "admin", "method": "POST", "path": "/api/method/frappe.desk.calendar.get_events", "body": {"doctype": "M5 Search Doc", "start": "2026-11-30", "end": "2026-12-31", "field_map": "{\"start\":\"nope\",\"end\":\"ends_on\"}"}, "expect": 417},
 # notifications
 {"step": "q5a-get-notifications", "site": "X", "user": "clerk", "method": "GET", "path": "/api/method/frappe.desk.notifications.get_notifications", "expect": 200},   # needs setup complete on m5a/m5b (fixture) and event.get_events
 {"step": "q5a-get-notifications-guest", "site": "X", "user": "guest", "method": "GET", "path": "/api/method/frappe.desk.notifications.get_notifications", "expect": 403},
]

# Calls whose answer goes through a path RFrappe has not built (a 5xx response's Error Log
# snapshot, a web page, /api/v2, RPC through the body's cmd, with_link_titles, expand, argument
# type coercion): run last, so the connection a failed RFrappe response leaves open until its
# worker collects it does not show in the calls after it. Each is a recorded deviation
# (docs/catalog/batch-5a-deviations.txt): its differences and checks are printed, not counted.
KNOWN_5A = {
	"arc03-500": "deviation 25: a 5xx response (Error Log snapshot) not built; ARC-03 checked",
	"q5a-sl-v2": "deviation 25: /api/v2 not built",
	"q5a-sl-404-page": "deviation 11: respond_as_web_page over HTTP, the open question",
	"q5a-get-disallowed": "deviation 25: RPC through form_dict.cmd not built",
	"q5a-get-indexerror": "deviation 25: a 5xx response (Error Log snapshot) not built",
	"q5a-get-link-titles": "deviation 5: with_link_titles not built",
	"q5a-get-total-row": "deviation 4 and 25: stock's TypeError, as a 5xx response",
	"q5a-client-get-list-expand": "deviation 6: expand not built",
	}
CALLS_5A = [c for c in CALLS_5A if c["step"] not in KNOWN_5A] + [c for c in CALLS_5A if c["step"] in KNOWN_5A]


# ---- BOT-03 batch 5b (QA's route calls, internal/qa5b-cases.md in Rbench, CALLS_5B) ---------------
# Run after CALLS_5A on the same servers. p3-serve seeds the X site before the calls (seed5b: the
# comments q5b-c-admin and q5b-c-clerk on q5b-a1, an assignment of m5-other on q5b-a2, the tag
# q5b-t1 on q5b-a1 and q5b-a2) and wipes every q5b row before and after (clean5b). "form" bodies go
# form-encoded, as frappe's desk sends them; "clerk2" is m5-clerk2 (User Permissions on User).
# Per call p3-serve also compares the 5b rows (rows5b), the jobs the call pushed onto `default`
# (read from Redis, then dropped so the default phase sees only its delete_dynamic_links jobs) and
# the realtime messages it published (the `events` channel).
ASSIGN = "/api/method/frappe.desk.form.assign_to."
CALLS_5B = [
 # assign_to.add: frappe desk xcall sends form-encoded with assign_to JSON-stringified; frappe-ui call sends JSON
 {"step": "q5b-add-desk", "site": "X", "user": "admin", "method": "POST", "path": ASSIGN + "add", "form": {"doctype": "M5 Assign Doc", "name": "q5b-a1", "assign_to": '["m5-clerk@example.com"]', "description": "q5b r1"}, "expect": 200},
 {"step": "q5b-add-crm", "site": "X", "user": "admin", "method": "POST", "path": ASSIGN + "add", "body": {"doctype": "M5 Assign Doc", "name": "q5b-a1", "assign_to": ["m5-follow@example.com"]}, "expect": 200},   # follow toast in _server_messages
 {"step": "q5b-add-dup", "site": "X", "user": "admin", "method": "POST", "path": ASSIGN + "add", "body": {"doctype": "M5 Assign Doc", "name": "q5b-a1", "assign_to": ["m5-clerk@example.com"]}, "expect": 200},   # "Already in ..." msgprint, not alert
 {"step": "q5b-add-share", "site": "X", "user": "admin", "method": "POST", "path": ASSIGN + "add", "body": {"doctype": "M5 Assign Doc", "name": "q5b-a3", "assign_to": ["m5-other@example.com"]}, "expect": 200},   # DocShare row
 {"step": "q5b-add-clerk-noshare", "site": "X", "user": "clerk", "method": "POST", "path": ASSIGN + "add", "body": {"doctype": "M5 Assign Doc", "name": "q5b-a1", "assign_to": ["m5-other@example.com"]}, "expect": 403},  # SECURITY: no DocShare, no ToDo (rolled back)
 {"step": "q5b-add-clerk-noread", "site": "X", "user": "clerk", "method": "POST", "path": ASSIGN + "add", "body": {"doctype": "M5 Assign Doc", "name": "q5b-a2", "assign_to": ["m5-clerk@example.com"]}, "expect": 403},
 {"step": "q5b-add-clerk2-hidden", "site": "X", "user": "clerk2", "method": "POST", "path": ASSIGN + "add", "body": {"doctype": "M5 Assign Doc", "name": "q5b-a1", "assign_to": ["m5-other@example.com"]}, "expect": 417},   # validate_assignees on the route: "Could not find Allocated To: ..."
 {"step": "q5b-add-args-string", "site": "X", "user": "admin", "method": "POST", "path": ASSIGN + "add", "form": {"args": '{"doctype": "M5 Assign Doc", "name": "q5b-a1", "assign_to": ["m5-clerk@example.com"]}'}, "expect": 417},   # dict annotation: FrappeTypeError on a str
 {"step": "q5b-add-plain-string", "site": "X", "user": "admin", "method": "POST", "path": ASSIGN + "add", "form": {"doctype": "M5 Assign Doc", "name": "q5b-a1", "assign_to": "m5-clerk@example.com"}, "expect": 500},  # orjson decode error; compare status as stock answers; ARC-03 after
 {"step": "q5b-add-guest", "site": "X", "user": "guest", "method": "POST", "path": ASSIGN + "add", "body": {"doctype": "M5 Assign Doc", "name": "q5b-a1", "assign_to": ["m5-clerk@example.com"]}, "expect": 403},
 {"step": "q5b-add-y-tenant", "site": "Y", "user": "admin", "method": "POST", "path": ASSIGN + "add", "body": {"doctype": "M5 Assign Doc", "name": "q5b-a1", "assign_to": ["m5-clerk@example.com"]}, "expect": 200},   # Y has no q5b rows; nothing written on X. QA expected 404; stock answers 200 (p3-serve, 2026-12-21), so the contract is 200; the rows it leaves on Y are compared (rows5b)
 # add_multiple (crm AssignmentModal.vue:160; frappe bulk_operations.js:251)
 {"step": "q5b-addm-crm", "site": "X", "user": "admin", "method": "POST", "path": ASSIGN + "add_multiple", "body": {"doctype": "M5 Assign Doc", "name": '["q5b-a1","q5b-a3"]', "assign_to": ["m5-other@example.com"], "bulk_assign": True, "re_assign": True}, "expect": 200},   # message null
 {"step": "q5b-addm-clerk", "site": "X", "user": "clerk", "method": "POST", "path": ASSIGN + "add_multiple", "body": {"doctype": "M5 Assign Doc", "name": '["q5b-a1","q5b-a2"]', "assign_to": ["m5-clerk@example.com"]}, "expect": 403},   # whole request rolled back: no ToDo on q5b-a1
 {"step": "q5b-addm-noname", "site": "X", "user": "admin", "method": "POST", "path": ASSIGN + "add_multiple", "body": {"doctype": "M5 Assign Doc", "assign_to": ["m5-clerk@example.com"]}, "expect": 500},   # KeyError 'name'
 # remove / close / remove_multiple
 {"step": "q5b-remove", "site": "X", "user": "admin", "method": "POST", "path": ASSIGN + "remove", "form": {"doctype": "M5 Assign Doc", "name": "q5b-a1", "assign_to": "m5-clerk@example.com"}, "expect": 200},   # returns remaining assignees
 {"step": "q5b-remove-clerk-other", "site": "X", "user": "clerk", "method": "POST", "path": ASSIGN + "remove", "body": {"doctype": "M5 Assign Doc", "name": "q5b-a1", "assign_to": "m5-follow@example.com"}, "expect": 200},   # read suffices
 {"step": "q5b-remove-missing", "site": "X", "user": "admin", "method": "POST", "path": ASSIGN + "remove", "body": {"doctype": "M5 Assign Doc", "name": "q5b-nope", "assign_to": "m5-clerk@example.com"}, "expect": 404},
 {"step": "q5b-close-not-assignee", "site": "X", "user": "clerk", "method": "POST", "path": ASSIGN + "close", "body": {"doctype": "M5 Assign Doc", "name": "q5b-a3", "assign_to": "m5-other@example.com"}, "expect": 417},
 {"step": "q5b-removem-crm", "site": "X", "user": "clerk", "method": "POST", "path": ASSIGN + "remove_multiple", "body": {"doctype": "M5 Assign Doc", "names": '["q5b-a3"]', "ignore_permissions": True}, "expect": 200},   # ignore_permissions dropped; clerk can read a3
 {"step": "q5b-removem-noread", "site": "X", "user": "clerk", "method": "POST", "path": ASSIGN + "remove_multiple", "body": {"doctype": "M5 Assign Doc", "names": '["q5b-a2"]', "ignore_permissions": True}, "expect": 403},   # the seed assigns q5b-a2; remove() checks read as the clerk: ignore_permissions is not honoured
 {"step": "q5b-removem-list", "site": "X", "user": "admin", "method": "POST", "path": ASSIGN + "remove_multiple", "body": {"doctype": "M5 Assign Doc", "names": ["q5b-a3"]}, "expect": 417},   # names: str, a JSON list -> FrappeTypeError
 # add_comment (erpnext sales_order.js:1855 form-encoded; frappe footer.js:60) and update_comment
 {"step": "q5b-comment-erpnext", "site": "X", "user": "clerk", "method": "POST", "path": "/api/method/frappe.desk.form.utils.add_comment", "form": {"reference_doctype": "M5 Assign Doc", "reference_name": "q5b-a1", "content": "Reason for hold: q5b", "comment_email": "spoof@example.com", "comment_by": "Spoof"}, "expect": 200},   # comment_email m5-clerk in the returned doc
 {"step": "q5b-comment-mention", "site": "X", "user": "admin", "method": "POST", "path": "/api/method/frappe.desk.form.utils.add_comment", "body": {"reference_doctype": "M5 Assign Doc", "reference_name": "q5b-a1", "content": "<p>q5b <span class=\"mention\" data-id=\"m5-other@example.com\" data-value=\"M5 Other\">@M5 Other</span></p>", "comment_email": "x", "comment_by": "x"}, "expect": 200},   # Mention job on default
 {"step": "q5b-comment-get", "site": "X", "user": "admin", "method": "GET", "path": "/api/method/frappe.desk.form.utils.add_comment?reference_doctype=M5 Assign Doc&reference_name=q5b-a1&content=x&comment_email=x&comment_by=x", "expect": 403},   # methods=POST,PUT. QA expected 405; stock answers 403 (the method check raises PermissionError, frappe:frappe/handler.py:102-113)
 {"step": "q5b-comment-put", "site": "X", "user": "admin", "method": "PUT", "path": "/api/method/frappe.desk.form.utils.add_comment", "body": {"reference_doctype": "M5 Assign Doc", "reference_name": "q5b-a1", "content": "q5b put", "comment_email": "x", "comment_by": "x"}, "expect": 200},
 {"step": "q5b-comment-noread", "site": "X", "user": "clerk", "method": "POST", "path": "/api/method/frappe.desk.form.utils.add_comment", "body": {"reference_doctype": "M5 Assign Doc", "reference_name": "q5b-a2", "content": "q5b", "comment_email": "x", "comment_by": "x"}, "expect": 403},
 {"step": "q5b-comment-missing-arg", "site": "X", "user": "admin", "method": "POST", "path": "/api/method/frappe.desk.form.utils.add_comment", "body": {"reference_doctype": "M5 Assign Doc", "reference_name": "q5b-a1", "content": "q5b"}, "expect": 500},   # comment_email/comment_by are required parameters. QA expected 417; stock answers 500 (a TypeError from the call, not a validation error)
 {"step": "q5b-comment-guest", "site": "X", "user": "guest", "method": "POST", "path": "/api/method/frappe.desk.form.utils.add_comment", "body": {"reference_doctype": "M5 Assign Doc", "reference_name": "q5b-a1", "content": "q5b", "comment_email": "x", "comment_by": "x"}, "expect": 403},
 {"step": "q5b-comment-nodataid", "site": "X", "user": "admin", "method": "POST", "path": "/api/method/frappe.desk.form.utils.add_comment", "body": {"reference_doctype": "M5 Assign Doc", "reference_name": "q5b-a1", "content": "<span class=\"mention\">@x</span>", "comment_email": "x", "comment_by": "x"}, "expect": 500},   # KeyError in after_insert; rolled back; ARC-03 after
 {"step": "q5b-update-comment-other", "site": "X", "user": "clerk", "method": "POST", "path": "/api/method/frappe.desk.form.utils.update_comment", "body": {"name": "q5b-c-admin", "content": "x"}, "expect": 403},   # seed step inserts q5b-c-admin owned by Administrator
 {"step": "q5b-update-comment-own", "site": "X", "user": "clerk", "method": "POST", "path": "/api/method/frappe.desk.form.utils.update_comment", "body": {"name": "q5b-c-clerk", "content": "<p>q5b edited</p>"}, "expect": 200},   # message null; Version row
 # toggle_like (crm ViewControls.vue:1851 add "Yes"/"No"; frappe ui/like.js)
 {"step": "q5b-like-yes", "site": "X", "user": "clerk", "method": "POST", "path": "/api/method/frappe.desk.like.toggle_like", "body": {"doctype": "M5 Assign Doc", "name": "q5b-a1", "add": "Yes"}, "expect": 200},
 {"step": "q5b-like-bool", "site": "X", "user": "clerk", "method": "POST", "path": "/api/method/frappe.desk.like.toggle_like", "body": {"doctype": "M5 Assign Doc", "name": "q5b-a1", "add": True}, "expect": 200},   # True != "Yes": unlike; Deleted Document row
 {"step": "q5b-like-noread", "site": "X", "user": "clerk", "method": "POST", "path": "/api/method/frappe.desk.like.toggle_like", "body": {"doctype": "M5 Assign Doc", "name": "q5b-a2", "add": "Yes"}, "expect": 403},
 {"step": "q5b-like-nocol", "site": "X", "user": "admin", "method": "POST", "path": "/api/method/frappe.desk.like.toggle_like", "body": {"doctype": "M5 NoCols", "name": "q5b-n1", "add": "Yes"}, "expect": 500},   # OperationalError 1054, no DDL; ARC-03 after
 # get_tagged_docs (erpnext request_for_quotation.js:562, GET)
 {"step": "q5b-tagged-get", "site": "X", "user": "clerk", "method": "GET", "path": "/api/method/frappe.desk.doctype.tag.tag.get_tagged_docs?doctype=M5 Assign Doc&tag=%25q5b-t1%25", "expect": 200},   # [[name], ...]: q5b-a2 included (stock)
 {"step": "q5b-tagged-guest", "site": "X", "user": "guest", "method": "GET", "path": "/api/method/frappe.desk.doctype.tag.tag.get_tagged_docs?doctype=M5 Assign Doc&tag=%25", "expect": 403},
 {"step": "q5b-add-tag-route", "site": "X", "user": "clerk", "method": "POST", "path": "/api/method/frappe.desk.doctype.tag.tag.add_tag", "body": {"tag": 123, "dt": "M5 Assign Doc", "dn": "q5b-a1"}, "expect": 417},   # tag: str, JSON number -> FrappeTypeError
]

# The calls whose stock answer is a 5xx (an Error Log snapshot, not built: batch-5a-deviations.txt
# 25). Run last, as KNOWN_5A.
KNOWN_5B = {
	"q5b-add-plain-string": "5a deviation 25: a 5xx response (Error Log snapshot) not built",
	"q5b-addm-noname": "5a deviation 25: a 5xx response (Error Log snapshot) not built",
	"q5b-comment-nodataid": "5a deviation 25: a 5xx response (Error Log snapshot) not built",
	"q5b-like-nocol": "5a deviation 25: a 5xx response (Error Log snapshot) not built",
	"q5b-comment-missing-arg": "5a deviation 25: a 5xx response (Error Log snapshot) not built",
	}
KNOWN = KNOWN_5A | KNOWN_5B
# The order p3-serve sends them in: every known call after every other one.
ALL_CALLS = (CALLS + [c for c in CALLS_5A if c["step"] not in KNOWN_5A] + [c for c in CALLS_5B if c["step"] not in KNOWN_5B]
	+ [c for c in CALLS_5A if c["step"] in KNOWN_5A] + [c for c in CALLS_5B if c["step"] in KNOWN_5B])
# The stock make_notification_logs job of this step is forwarded to RFrappe's worker, and RFrappe's
# to stock's (p3-serve: forward5b, on the cross queue).
FORWARD_5B = "q5b-add-desk"
