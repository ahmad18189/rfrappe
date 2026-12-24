"""Piece 3 scenario for tools/p3-serve: the same scripted calls against stock (m5a + m5c) and
RFrappe (m5b + m5d), tenants interleaved by Host. Each call is a dict:

  step    marker sent as X-QA-Step (the qa_m5 before_request hook writes it to the general log)
  site    "X" (m5a / m5b) or "Y" (m5c / m5d)
  user    "admin" or "clerk": whose API key goes in `Authorization: token key:secret`
  method, path, body
  expect  the status the contract gives (docs/contracts/p3-requests-jobs.md); checked on both sides
  kind    "die" for the ARC-05 call that kills its worker (no response expected); "arc04" for the
          ARC-04 nested save (10 s limit, one commit, connection and site/user checks); "late" for
          the 5c call whose after-response callback may end its worker
  seek_new_pid  repeat the (read-only) call until a worker that was not alive before "die"
          serves it (ARC-05); each attempt has its own marker, the compared one is the hit
  timeout seconds the call may take; a timeout is a failure
  raw     the JSON body as text, where `body` cannot say it (a body nested too deep for json.dumps)
  quoted  the path is percent-encoded already
  deep    the call may not cost a worker, whatever its answer
  before_hooks  the call is refused before the before_request hook that writes the marker, so p3-serve
          finds its connections by their time

`doc_from` names an earlier step whose response `data` is sent as the `doc` of frappe.client.submit.
"""

import json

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
	# The same job asked for twice with `deduplicate`: one is made, and the other side's worker runs it (batch 1b).
	{"step": "enqueue-cross-dedupe", "site": "X", "user": "clerk", "method": "POST", "path": "/api/method/qa_m5.p3.enqueue_one", "body": {"step": "cross-dedupe", "title": "p3-job-cross-dedupe", "amount": 9, "queue": "CROSS", "dedupe": True}, "expect": 200},
]

# Job ids the scenario enqueues (qa_m5.p3.enqueue_jobs / enqueue_one), without the "{site}||" prefix.
CROSS = ("p3-cross", "p3-cross-dedupe")  # run by the other side's worker
JOBS = {
	"X": ["p3-jobs-0-insert", "p3-jobs-1-reentry", "p3-jobs-2-fail", "p3-jobs-3-die", "p3-jobs-4-insert", "p3-jobs-after-commit", "p3-arc04-job", "p3-cross", "p3-cross-dedupe"],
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
 # the parameter missing: 10 rows; empty or null: refused by the whitelist's type check before the search
 *({"step": f"b5a-{name}-page-length-{kind}", "site": "X", "user": "admin", "method": "POST", "path": "/api/method/frappe.desk.search." + method,
    "body": {"doctype": "Country", "txt": "", **more}, "expect": 417 if more else 200}
   for name, method in (("sl", "search_link"), ("sw", "search_widget"))
   for kind, more in (("missing", {}), ("empty", {"page_length": ""}), ("null", {"page_length": None}))),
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


# ---- BOT-03 batch 5c (QA's route calls, internal/qa5c-cases.md in Rbench, section 2) --------------
# Run after CALLS_5B on the same servers. p3-serve seeds the X site before the calls (SEED5C: the rows
# docinfo reads on q5c-f1, two submitted orders, a submitted M5 Sub Link and drafts of M5 Form Submit)
# and wipes every q5c row of both sites before and after. Y has the fixture only. Per call p3-serve also
# compares the rows of both tenants (rows5c: views, `_seen`, docstatus, subjects, new Error Logs,
# Submission Queue), the order of the answer's keys, the jobs pushed onto `default`, `short` and `long`
# and the realtime messages.
LOAD = "/api/method/frappe.desk.form.load."
LINKED = "/api/method/frappe.desk.form.linked_with."
COUNT = "/api/method/frappe.desk.notifications.get_open_count"
BULK = "/api/method/frappe.desk.doctype.bulk_update.bulk_update.submit_cancel_or_update_docs"
F1 = "doctype=M5 Form Doc&name=q5c-f1"

def c5(step, user, method, path, expect, site="X", **kw):
	return {"step": f"q5c-{step}", "site": site, "user": user, "method": method, "path": path, "expect": expect, **kw}

CALLS_5C = [
 # getdoc: desk's GET, form-encoded POST, JSON POST; every argument as a string; an extra argument
 c5("getdoc-desk", "clerk", "GET", LOAD + "getdoc?" + F1, 200),
 c5("getdoc-form", "clerk", "POST", LOAD + "getdoc", 200, form={"doctype": "M5 Form Doc", "name": "q5c-f1"}),
 c5("getdoc-json", "admin", "POST", LOAD + "getdoc", 200, body={"doctype": "M5 Form Doc", "name": "q5c-f1"}),
 c5("getdoc-extra", "clerk", "GET", LOAD + "getdoc?" + F1 + "&cached_timestamp=1&ignore_permissions=1&flags={}", 200),
 c5("getdoc-put", "clerk", "PUT", LOAD + "getdoc", 200, body={"doctype": "M5 Form Doc", "name": "q5c-f1"}),
 # 403, not the case list's 200: d-a is refused to the clerk on stock too (desk5c_qa_cases.py D16)
 c5("getdoc-perm-fields", "clerk", "GET", LOAD + "getdoc?doctype=M5 Perm Doc&name=d-a", 403),
 c5("getdoc-denied", "clerk", "GET", LOAD + "getdoc?doctype=M5 Perm Doc&name=hp-denied", 403),
 c5("getdoc-denied-ignore", "clerk", "POST", LOAD + "getdoc", 403, body={"doctype": "M5 Perm Doc", "name": "hp-denied", "ignore_permissions": True}),
 c5("getdoc-denied-case", "clerk", "GET", LOAD + "getdoc?doctype=M5 Perm Doc&name=HP-DENIED", 403),
 c5("getdoc-pq-hidden", "clerk", "GET", LOAD + "getdoc?doctype=M5 Perm Doc&name=pq-hidden", 200),
 c5("getdoc-select-only", "clerk", "GET", LOAD + "getdoc?doctype=M5 Select Doc&name=s-1", 403),
 c5("getdoc-missing", "clerk", "GET", LOAD + "getdoc?doctype=M5 Perm Doc&name=q5c-nope", 200),
 c5("getdoc-missing-other", "clerk", "GET", LOAD + "getdoc?doctype=M5 Form Hidden&name=q5c-nope", 403),
 # 500, not the case list's 404: get_doc imports the controller of the unknown DocType first (ImportError)
 c5("getdoc-missing-doctype", "clerk", "GET", LOAD + "getdoc?doctype=M5 Nope&name=x", 500),
 c5("getdoc-guest", "guest", "GET", LOAD + "getdoc?doctype=M5 Perm Doc&name=d-a", 403),
 c5("getdoc-bad-key", "bad", "GET", LOAD + "getdoc?" + F1, 401),
 c5("getdoc-name-dict", "clerk", "POST", LOAD + "getdoc", 417, body={"doctype": "M5 Perm Doc", "name": {"title": "hp-denied"}}),
 c5("getdoc-name-list", "clerk", "POST", LOAD + "getdoc", 417, body={"doctype": "M5 Perm Doc", "name": ["d-a"]}),
 c5("getdoc-name-null", "clerk", "POST", LOAD + "getdoc", 417, body={"doctype": "M5 Perm Doc", "name": None}),
 c5("getdoc-int", "admin", "POST", LOAD + "getdoc", 200, body={"doctype": "M5 Auto Doc", "name": 900001}),
 c5("getdoc-int-string", "admin", "GET", LOAD + "getdoc?doctype=M5 Auto Doc&name=900001", 200),
 c5("getdoc-v2", "clerk", "GET", "/api/v2/method/frappe.desk.form.load.getdoc?" + F1, 200),
 c5("getdoc-y-tenant", "admin", "GET", LOAD + "getdoc?doctype=M5 Form Doc&name=q5c-f1", 200, site="Y"),
 c5("getdoc-empty-name", "admin", "GET", LOAD + "getdoc?doctype=M5 Form Doc&name=", 500),
 c5("getdoc-no-args", "admin", "GET", LOAD + "getdoc", 500),
 # after-response writes: the view is not in its own answer, but in the next one (poll, do not sleep once)
 c5("view-first", "clerk2", "GET", LOAD + "getdoc?doctype=M5 Form Doc&name=q5c-f2", 200),
 c5("view-second", "clerk2", "GET", LOAD + "getdoc?doctype=M5 Form Doc&name=q5c-f2", 200),
 c5("view-poll", "admin", "QUERY", LOAD + "get_docinfo", 200, form={"doctype": "M5 Form Doc", "name": "q5c-f2"}),
 c5("view-then-fail", "admin", "GET", LOAD + "getdoc?doctype=M5 Form Doc&name=q5c-fail", 417),
 c5("view-hookfail", "clerk", "GET", LOAD + "getdoc?doctype=M5 Form Doc&name=q5c-hookfail", 200),
 c5("view-refused", "clerk", "GET", LOAD + "getdoc?doctype=M5 Form Doc&name=q5c-denied", 403),
 # get_docinfo: not in the walk, but whitelisted and polled by desk's sidebar
 c5("info-query", "clerk", "QUERY", LOAD + "get_docinfo", 200, form={"doctype": "M5 Form Doc", "name": "q5c-f1"}),
 c5("info-get", "clerk", "GET", LOAD + "get_docinfo?" + F1, 200),
 c5("info-json", "clerk", "POST", LOAD + "get_docinfo", 200, body={"doctype": "M5 Form Doc", "name": "q5c-f1", "doc": ""}),
 c5("info-denied", "clerk", "QUERY", LOAD + "get_docinfo", 403, form={"doctype": "M5 Perm Doc", "name": "hp-denied"}),
 c5("info-missing", "clerk", "GET", LOAD + "get_docinfo?doctype=M5 Perm Doc&name=q5c-nope", 404),
 c5("info-guest", "guest", "GET", LOAD + "get_docinfo?" + F1, 403),
 c5("info-doc-string", "clerk", "GET", LOAD + 'get_docinfo?doc={"doctype":"M5 Perm Doc","name":"hp-denied"}', 500),
 c5("info-doc-dict", "clerk", "POST", LOAD + "get_docinfo", 500, body={"doc": {"doctype": "M5 Perm Doc", "name": "hp-denied"}}),
 c5("info-doc-and-name", "clerk", "POST", LOAD + "get_docinfo", 500, body={"doc": "x", "doctype": "M5 Perm Doc", "name": "hp-denied"}),
 c5("attachments-not-public", "clerk", "GET", LOAD + "get_attachments?dt=M5 Form Doc&dn=q5c-f1", 403),
 c5("bundle-not-public", "clerk", "GET", LOAD + "get_meta_bundle?doctype=M5 Form Doc", 403),
 # getdoctype: desk GET, crm JSON POST with a null timestamp, erpnext banking
 c5("doctype-desk", "clerk", "GET", LOAD + "getdoctype?doctype=M5 Form Doc&with_parent=1&cached_timestamp=2026-01-02 00:00:00", 200),
 c5("doctype-crm", "clerk", "POST", LOAD + "getdoctype", 200, body={"doctype": "M5 Form Doc", "with_parent": 1, "cached_timestamp": None}),
 c5("doctype-child", "clerk", "POST", LOAD + "getdoctype", 200, body={"doctype": "M5 Form Item", "with_parent": True}),
 c5("doctype-child-string", "clerk", "POST", LOAD + "getdoctype", 200, form={"doctype": "M5 Form Item", "with_parent": "1"}),
 c5("doctype-child-zero", "clerk", "POST", LOAD + "getdoctype", 200, form={"doctype": "M5 Form Item", "with_parent": "0"}),
 c5("doctype-parent-junk", "clerk", "POST", LOAD + "getdoctype", 417, form={"doctype": "M5 Form Item", "with_parent": "yes please"}),
 c5("doctype-noperm", "clerk", "GET", LOAD + "getdoctype?doctype=M5 Form Hidden", 200),
 c5("doctype-guest", "guest", "GET", LOAD + "getdoctype?doctype=M5 Form Doc", 403),
 # 403, not the case list's 404: stock says that a document is missing only to who may read its DocType
 c5("doctype-missing", "clerk", "GET", LOAD + "getdoctype?doctype=M5 Nope", 403),
 c5("doctype-list", "clerk", "POST", LOAD + "getdoctype", 417, body={"doctype": ["M5 Form Doc"]}),
 c5("doctype-y-tenant", "admin", "GET", LOAD + "getdoctype?doctype=M5 Form Doc", 200, site="Y"),
 c5("doctype-no-args", "admin", "GET", LOAD + "getdoctype", 500),
 # get_open_count: desk GET with items as JSON; the child-table path as clerk
 c5("count-desk", "clerk", "GET", COUNT + '?' + F1 + '&items=["M5 Form Link","M5 Sub Link"]', 200),
 c5("count-no-items", "admin", "GET", COUNT + "?" + F1, 200),
 c5("count-json-list", "admin", "POST", COUNT, 200, body={"doctype": "M5 Form Doc", "name": "q5c-f1", "items": ["M5 Form Link"]}),
 c5("count-hidden", "clerk", "GET", COUNT + '?' + F1 + '&items=["M5 Form Hidden"]', 403),
 c5("count-extra", "admin", "GET", COUNT + "?" + F1 + "&cached_timestamp=1", 200),
 c5("count-denied", "clerk", "GET", COUNT + "?doctype=M5 Form Doc&name=q5c-denied", 403),
 c5("count-guest", "guest", "GET", COUNT + "?" + F1, 403),
 c5("count-items-dict", "admin", "POST", COUNT, 417, body={"doctype": "M5 Form Doc", "name": "q5c-f1", "items": {"a": 1}}),
 c5("count-missing", "admin", "GET", COUNT + "?doctype=M5 Form Doc&name=q5c-nope", 404),
 c5("count-items-junk", "admin", "GET", COUNT + "?" + F1 + "&items=M5 Form Link", 500),
 c5("count-items-empty", "admin", "GET", COUNT + "?" + F1 + "&items=", 500),
 c5("count-no-name", "admin", "GET", COUNT + "?doctype=M5 Form Doc", 500),
 # linked documents: not walked as routes, but these are what the form's Cancel sends
 c5("linked-desk", "admin", "POST", LINKED + "get_submitted_linked_docs", 200, form={"doctype": "M5 Order", "name": "q5c-o1"}),
 c5("linked-ignore", "admin", "POST", LINKED + "get_submitted_linked_docs", 200, form={"doctype": "M5 Order", "name": "q5c-o1", "ignore_doctypes_on_cancel_all": '["M5 Sub Link"]'}),
 c5("linked-noread", "clerk", "POST", LINKED + "get_submitted_linked_docs", 403, form={"doctype": "M5 Form Exempt", "name": "q5c-x1"}),
 c5("linked-guest", "guest", "POST", LINKED + "get_submitted_linked_docs", 403, form={"doctype": "M5 Order", "name": "q5c-o1"}),
 c5("cancel-clerk", "clerk", "POST", LINKED + "cancel_all_linked_docs", 403, form={"docs": '[{"doctype":"M5 Sub Link","name":"q5c-sl1","docstatus":1}]', "root_doctype": "M5 Order", "root_name": "q5c-o1"}),
 c5("cancel-no-root", "admin", "POST", LINKED + "cancel_all_linked_docs", 417, form={}),
 c5("cancel-get", "admin", "GET", LINKED + "cancel_all_linked_docs?docs=[]", 200),
 c5("cancel-desk", "admin", "POST", LINKED + "cancel_all_linked_docs", 200, form={"docs": '[{"doctype":"M5 Sub Link","name":"q5c-sl1","docstatus":1}]', "ignore_doctypes_on_cancel_all": "[]", "root_doctype": "M5 Order", "root_name": "q5c-o1"}),
 c5("cancel-discovery", "clerk", "POST", LINKED + "cancel_all_linked_docs", 200, body={"root_doctype": "M5 Order", "root_name": "q5c-o2"}),
 # bulk: crm JSON, desk form-encoded with docnames as JSON text
 c5("bulk-crm", "clerk", "POST", BULK, 200, body={"doctype": "M5 Form Doc", "docnames": ["q5c-f1", "q5c-f2"], "action": "update", "data": {"subject": "q5c bulk"}}),
 c5("bulk-desk", "clerk", "POST", BULK, 200, form={"doctype": "M5 Form Doc", "docnames": '["q5c-f1"]', "action": "update", "data": '{"subject": "q5c desk"}', "freeze": "true", "task_id": "q5c-task"}),
 c5("bulk-permlevel", "clerk", "POST", BULK, 200, body={"doctype": "M5 Form Doc", "docnames": ["q5c-f1"], "action": "update", "data": {"secret": "stolen"}}),
 c5("bulk-denied", "clerk", "POST", BULK, 200, body={"doctype": "M5 Form Doc", "docnames": ["q5c-denied", "q5c-f2"], "action": "update", "data": {"subject": "q5c no"}}),
 c5("bulk-submit", "clerk", "POST", BULK, 200, form={"doctype": "M5 Form Submit", "docnames": '["q5c-s1", "q5c-s2"]', "action": "submit"}),
 c5("bulk-cancel", "clerk", "POST", BULK, 200, form={"doctype": "M5 Form Submit", "docnames": '["q5c-s1", "q5c-s3"]', "action": "cancel"}),
 c5("bulk-20", "clerk", "POST", BULK, 200, body={"doctype": "M5 Form Doc", "docnames": [f"q5c-n{i}" for i in range(20)], "action": "update", "data": {"subject": "x"}}),
 c5("bulk-501", "clerk", "POST", BULK, 417, body={"doctype": "M5 Form Doc", "docnames": [f"q5c-n{i}" for i in range(501)], "action": "update"}),
 c5("bulk-guest", "guest", "POST", BULK, 403, body={"doctype": "M5 Form Doc", "docnames": ["q5c-f1"], "action": "update"}),
 c5("bulk-get", "admin", "GET", BULK + '?doctype=M5 Form Doc&docnames=["q5c-f1"]', 403),
 c5("bulk-put", "admin", "PUT", BULK, 403, body={"doctype": "M5 Form Doc", "docnames": ["q5c-f1"]}),
 c5("bulk-delete", "admin", "DELETE", BULK + '?doctype=M5 Form Doc&docnames=["q5c-f1"]', 403),
 c5("bulk-missing", "admin", "POST", BULK, 404, body={"doctype": "M5 Form Doc", "docnames": ["q5c-f1", "q5c-nope", "q5c-f2"], "action": "update", "data": {"subject": "q5c partial"}}),
 c5("bulk-names-int", "admin", "POST", BULK, 417, body={"doctype": "M5 Form Doc", "docnames": [1], "action": "update"}),
 c5("bulk-names-text", "admin", "POST", BULK, 500, form={"doctype": "M5 Form Doc", "docnames": "q5c-f1", "action": "update"}),
 c5("bulk-no-names", "admin", "POST", BULK, 500, form={"doctype": "M5 Form Doc", "action": "update"}),
]

# The builder's calls (decision 0007, C, and the jobs of both implementations).
CALLS_5C += [
 # two tenants in turn, each with a view and a `_seen` of its own after the response
 *[c5(f"alt-{i}", "admin", "GET", LOAD + "getdoc?doctype=M5 Form Doc&name=q5c-f2", 200, site="XY"[i % 2]) for i in range(4)],
 # a callback of commit_after_response that ends with a BaseException after it locked and changed a row:
 # the connection is gone and the row is free for the next call, which has 10 s
 c5("late-base", "admin", "GET", "/api/method/qa_m5.p3.late_callback?name=q5c-f1", 200, kind="late"),
 c5("late-after", "admin", "POST", BULK, 200, body={"doctype": "M5 Form Doc", "docnames": ["q5c-f1"], "action": "update", "data": {"subject": "q5c after"}}, timeout=10),
 # the job runs in the other implementation's worker (FORWARD_5C)
 c5("bulk-cross", "clerk", "POST", BULK, 200, body={"doctype": "M5 Form Doc", "docnames": ["q5c-f1", "q5c-f2"] * 10, "action": "update", "data": {"subject": "q5c cross"}}),
]

# Stock answers 5xx (an Error Log snapshot, not built: batch-5a-deviations.txt 25). Run last, as KNOWN_5A.
LAST_5C = {f"q5c-{s}" for s in ("getdoc-empty-name", "getdoc-no-args", "info-doc-string", "info-doc-dict", "info-doc-and-name",
	"doctype-no-args", "count-items-junk", "count-items-empty", "count-no-name", "bulk-names-text", "bulk-no-names",
	"getdoc-missing-doctype", "getdoc-v2")}
KNOWN_5C = {s: "5a deviation 25: a 5xx response (Error Log snapshot) not built" for s in sorted(LAST_5C)}
KNOWN_5C["q5c-getdoc-v2"] = "5a deviation 25: /api/v2 not built"
KNOWN_5C["q5c-late-base"] = "stock leaves the connection open after a BaseException; RFrappe closes it (decision 0007, C)"
# The jobs run by the other implementation's worker: step -> (queue, job name).
FORWARD_5C = {
	"q5c-bulk-cross": ("short", "frappe.desk.doctype.bulk_update.bulk_update._bulk_action"),
	"q5c-cancel-discovery": ("long", "frappe.desk.form.linked_with.process_linked_docs_in_background"),
}


# ---- batch 1b: QA's independent route calls (internal/qa1b-cases.md section 2), copied verbatim ----
from json import dumps as _dumps

GOAL_ROUTE = "/api/method/frappe.utils.goal.get_monthly_goal_graph_data"
SEARCH_ROUTE = "/api/method/frappe.utils.global_search.search"
REBUILD_ROUTE = "/api/method/frappe.utils.nestedset.rebuild_tree_for_doctype"


def goal_args(**over):
	"""The dashboard's arguments; a value of None leaves the argument out."""
	args = {"doctype": "M5 Goal", "docname": "q1b-g1", "title": "Sales", "goal_value_field": "target",
		"goal_total_field": "total", "goal_history_field": "history", "goal_doctype": "M5 Goal Entry",
		"goal_doctype_link": "goal", "goal_field": "amount", "date_field": "posting_date", "aggregation": "count"} | over
	return {k: v for k, v in args.items() if v is not None}


def goal_get(**over):
	return GOAL_ROUTE + "?" + "&".join(f"{k}={v}" for k, v in goal_args(**over).items())


CALLS_1B = [
 # the desk's own form
 {"step": "q1b-goal-desk", "site": "X", "user": "admin", "method": "GET", "path": goal_get(aggregation="sum", filters=_dumps({"docstatus": 0, "kind": ["!=", "B"]})), "expect": 200},   # sum of a quoted name: 0.0 per month (0.1)
 {"step": "q1b-goal-desk-count", "site": "X", "user": "clerk", "method": "GET", "path": goal_get(filters=_dumps({"kind": "A"})), "expect": 200},   # the real numbers: count is right
 {"step": "q1b-goal-query", "site": "X", "user": "clerk", "method": "QUERY", "path": GOAL_ROUTE, "form": goal_args(), "expect": 200},   # the desk's other reads use QUERY (auth.py:28)
 {"step": "q1b-goal-form", "site": "X", "user": "clerk", "method": "POST", "path": GOAL_ROUTE, "form": goal_args(filters=_dumps({"kind": "B"})), "expect": 200},
 {"step": "q1b-goal-json", "site": "X", "user": "clerk", "method": "POST", "path": GOAL_ROUTE, "body": goal_args(filters={"kind": ["in", ["A"]]}), "expect": 200},   # an object: used as it is
 {"step": "q1b-goal-json-text-filters", "site": "X", "user": "clerk", "method": "POST", "path": GOAL_ROUTE, "body": goal_args(filters='{"kind": "B"}'), "expect": 200},
 {"step": "q1b-goal-json-null-filters", "site": "X", "user": "clerk", "method": "POST", "path": GOAL_ROUTE, "body": goal_args() | {"filters": None}, "expect": 200},
 {"step": "q1b-goal-junk-filters", "site": "X", "user": "clerk", "method": "GET", "path": goal_get(filters="{kind"), "expect": 200},   # ignored, no message
 {"step": "q1b-goal-link-overrides", "site": "X", "user": "clerk", "method": "POST", "path": GOAL_ROUTE, "body": goal_args(filters={"goal": "q1b-g3"}), "expect": 200},   # goal.py:100-101 replaces the client's own link filter: g1's rows
 {"step": "q1b-goal-extra-args", "site": "X", "user": "clerk", "method": "GET", "path": goal_get(nonsense="1", ignore_permissions="1"), "expect": 200},   # unknown names are dropped
 # the stored history
 {"step": "q1b-goal-history", "site": "X", "user": "clerk", "method": "GET", "path": goal_get(docname="q1b-g2"), "expect": 200},   # no goal: no yMarkers, one summary entry
 {"step": "q1b-goal-history-bad-aggregation", "site": "X", "user": "clerk", "method": "GET", "path": goal_get(docname="q1b-g2", aggregation="nope"), "expect": 200},   # never looked at
 {"step": "q1b-goal-junk-history", "site": "X", "user": "clerk", "method": "GET", "path": goal_get(docname="q1b-g3"), "expect": 200},   # falls back to the query
 # refused
 {"step": "q1b-goal-bad-aggregation", "site": "X", "user": "clerk", "method": "GET", "path": goal_get(aggregation="sleep"), "expect": 417},
 {"step": "q1b-goal-bad-field", "site": "X", "user": "clerk", "method": "GET", "path": goal_get(goal_field="amount) from tabUser -- "), "expect": 417},
 {"step": "q1b-goal-bad-date-field", "site": "X", "user": "clerk", "method": "GET", "path": goal_get(date_field="nope"), "expect": 417},
 {"step": "q1b-goal-filter-field", "site": "X", "user": "clerk", "method": "GET", "path": goal_get(filters=_dumps({"nope": 1})), "expect": 403},   # an unknown filter field is a PermissionError naming it, not 417 or a database error
 {"step": "q1b-goal-filter-field-admin", "site": "X", "user": "admin", "method": "GET", "path": goal_get(filters=_dumps({"nope": 1})), "expect": 403},
 {"step": "q1b-goal-int-aggregation", "site": "X", "user": "clerk", "method": "POST", "path": GOAL_ROUTE, "body": goal_args(aggregation=5), "expect": 417},
 {"step": "q1b-goal-int-docname", "site": "X", "user": "clerk", "method": "POST", "path": GOAL_ROUTE, "body": goal_args(docname=5), "expect": 417},
 {"step": "q1b-goal-list-filters", "site": "X", "user": "clerk", "method": "POST", "path": GOAL_ROUTE, "body": goal_args(filters=[["kind", "=", "A"]]), "expect": 417},
 {"step": "q1b-goal-missing-doc", "site": "X", "user": "clerk", "method": "GET", "path": goal_get(docname="q1b-none", aggregation="nope"), "expect": 404},
 # access
 {"step": "q1b-goal-doc-refused", "site": "X", "user": "clerk", "method": "GET", "path": goal_get(doctype="Role", docname="M5 Clerk"), "expect": 403},   # the document itself
 # the builder's: the same refusal of a document whose controller RFrappe has
 {"step": "b1b-goal-doc-refused", "site": "X", "user": "clerk", "method": "GET", "path": goal_get(doctype="System Settings", docname="System Settings"), "expect": 403},
 {"step": "q1b-goal-entries-refused", "site": "X", "user": "clerk", "method": "GET", "path": goal_get(goal_doctype="Error Log", goal_doctype_link="name", goal_field="name", date_field="creation"), "expect": 403},   # SECURITY: may read the goal, not the rows counted
 {"step": "q1b-goal-entries-refused-history", "site": "X", "user": "clerk", "method": "GET", "path": goal_get(docname="q1b-g2", goal_doctype="Error Log", goal_doctype_link="name", goal_field="name", date_field="creation"), "expect": 200},   # answered from the stored history
 {"step": "q1b-goal-guest", "site": "X", "user": "guest", "method": "GET", "path": goal_get(), "expect": 403},
 {"step": "q1b-goal-guest-no-args", "site": "X", "user": "guest", "method": "POST", "path": GOAL_ROUTE, "body": {}, "expect": 403},   # not the 500 of a missing argument
 {"step": "q1b-goal-y-tenant", "site": "Y", "user": "admin", "method": "GET", "path": goal_get(), "expect": 200},   # Y's own rows
 # the two other routes among the 46 names' modules
 {"step": "q1b-search-desk", "site": "X", "user": "admin", "method": "QUERY", "path": SEARCH_ROUTE, "form": {"start": "0", "limit": "20", "text": "quokkaword", "doctype": ""}, "expect": 200},   # search_utils.js:518-521
 {"step": "q1b-search-clerk", "site": "X", "user": "clerk", "method": "QUERY", "path": SEARCH_ROUTE, "form": {"start": "0", "limit": "20", "text": "quokkaword", "doctype": ""}, "expect": 200},   # SECURITY: fewer rows than the admin's answer
 {"step": "q1b-search-clerk-doctype", "site": "X", "user": "clerk", "method": "QUERY", "path": SEARCH_ROUTE, "form": {"start": "0", "limit": "20", "text": "quokkaword", "doctype": "M5 Perm Doc"}, "expect": 200},   # SECURITY: the admin's answer has two rows of it
 {"step": "q1b-search-bad-limit", "site": "X", "user": "clerk", "method": "GET", "path": SEARCH_ROUTE + "?text=quokkaword&limit=abc", "expect": 417},
 {"step": "q1b-search-guest", "site": "X", "user": "guest", "method": "GET", "path": SEARCH_ROUTE + "?text=quokkaword", "expect": 403},
 {"step": "q1b-rebuild-clerk", "site": "X", "user": "clerk", "method": "POST", "path": REBUILD_ROUTE, "form": {"doctype": "M5 Tree"}, "expect": 403},   # SECURITY: only_for before anything is read
 {"step": "q1b-rebuild-guest", "site": "X", "user": "guest", "method": "POST", "path": REBUILD_ROUTE, "form": {"doctype": "M5 Tree"}, "expect": 403},
 {"step": "q1b-rebuild-not-a-tree", "site": "X", "user": "admin", "method": "POST", "path": REBUILD_ROUTE, "form": {"doctype": "M5 Goal"}, "expect": 417},
 {"step": "q1b-rebuild-desk", "site": "X", "user": "admin", "method": "POST", "path": REBUILD_ROUTE, "form": {"doctype": "M5 Tree"}, "expect": 200},   # treeview.js:484-488
 # 5xx: run last (KNOWN_1B)
 {"step": "q1b-goal-missing-args", "site": "X", "user": "clerk", "method": "POST", "path": GOAL_ROUTE, "body": {"doctype": "M5 Goal", "docname": "q1b-g1"}, "expect": 500},   # a TypeError naming the missing arguments
 {"step": "q1b-goal-list-text-filters", "site": "X", "user": "clerk", "method": "GET", "path": goal_get(filters='[["kind","=","A"]]'), "expect": 500},   # valid JSON, not an object: TypeError at goal.py:101
 {"step": "q1b-goal-missing-doctype", "site": "X", "user": "clerk", "method": "GET", "path": goal_get(doctype="M5 Nope"), "expect": 500},   # an ImportError, not 404
 {"step": "q1b-search-no-text", "site": "X", "user": "admin", "method": "GET", "path": SEARCH_ROUTE, "expect": 500},
]
KNOWN_1B = {
	"q1b-goal-missing-args": "5a deviation 25: the same TypeError is raised, but the answer to a 5xx (Error Log snapshot) is not built",
	"q1b-goal-list-text-filters": "5a deviation 25: the same TypeError is raised, but the answer to a 5xx (Error Log snapshot) is not built",
	"q1b-goal-missing-doctype": "5a deviation 25: the same ImportError is raised, but the answer to a 5xx (Error Log snapshot) is not built",
	"q1b-search-no-text": "5a deviation 25: the same TypeError is raised, but the answer to a 5xx (Error Log snapshot) is not built",
}

# ---- batch 1c: QA's route calls (internal/qa1c-cases.md section 2), copied verbatim --------------
from urllib.parse import quote as _q

DOWNLOAD = "/api/method/frappe.utils.print_format.download_pdf"


def pdf_get(doctype="M5 Order", name="O-10", **over):
	"""Always names wkhtmltopdf: with a broken permission check on either side, the server must not go and fetch a browser."""
	args = {"doctype": doctype, "name": name, "format": "Standard", "no_letterhead": "0", "pdf_generator": "wkhtmltopdf"} | over
	return DOWNLOAD + "?" + "&".join(f"{k}={v}" for k, v in args.items() if v is not None)


CALLS_1C = [
 # refused before any renderer is looked for
 {"step": "q1c-pdf-guest", "site": "X", "user": "guest", "method": "GET", "path": pdf_get(), "expect": 403},   # allow_guest=True: the document's permission decides, not the whitelist
 {"step": "q1c-pdf-guest-key", "site": "X", "user": "guest", "method": "GET", "path": pdf_get(key="qa1c-not-a-key"), "expect": 403},   # a wrong share key
 {"step": "q1c-pdf-clerk-refused", "site": "X", "user": "clerk", "method": "GET", "path": pdf_get("Role", "M5 Clerk"), "expect": 403},
 {"step": "q1c-pdf-missing", "site": "X", "user": "clerk", "method": "GET", "path": pdf_get(name="qa1c-none"), "expect": 404},
 {"step": "q1c-pdf-missing-guest", "site": "X", "user": "guest", "method": "GET", "path": pdf_get(name="qa1c-none"), "expect": 404},
 {"step": "q1c-pdf-bad-generator", "site": "X", "user": "clerk", "method": "GET", "path": pdf_get(pdf_generator="nope"), "expect": 417},   # Literal[...] in the signature
 {"step": "q1c-pdf-doc-argument", "site": "X", "user": "guest", "method": "POST", "path": DOWNLOAD, "form": {"doctype": "M5 Order", "name": "O-10", "pdf_generator": "wkhtmltopdf", "doc": '{"doctype": "ToDo", "owner": "Guest"}'}, "expect": 417},   # SECURITY: `doc` from a client is text, not a Document, so it cannot stand in for the one that is checked
 # private files over HTTP: the file made by 1b's fixture (row qa1b-xlsx)
 {"step": "q1c-file-guest", "site": "X", "user": "guest", "method": "GET", "path": "/private/files/qa1b.xlsx", "expect": 403},
 {"step": "q1c-file-clerk", "site": "X", "user": "clerk", "method": "GET", "path": "/private/files/qa1b.xlsx", "expect": 403},   # not the owner, not attached to anything
 {"step": "q1c-file-clerk-fid", "site": "X", "user": "clerk", "method": "GET", "path": "/private/files/qa1b.xlsx?fid=Home", "expect": 403},   # another row's id does not open it
 {"step": "q1c-file-unknown", "site": "X", "user": "admin", "method": "GET", "path": "/private/files/qa1c-none.txt", "expect": 403},   # 403, not 404
 {"step": "q1c-file-dots", "site": "X", "user": "admin", "method": "GET", "path": "/private/files/" + _q("../files/", safe="") + "qa1b.xlsx", "expect": 403},   # the same file by another path: no row has that URL. A harmless target on purpose
]
# Its path is percent-encoded already; p3-serve sends it as it is.
next(c for c in CALLS_1C if c["step"] == "q1c-file-dots")["quoted"] = True
# The status over HTTP (frappe:frappe/app.py:363); the list's 404 came from `execute_cmd` in one process.
next(c for c in CALLS_1C if c["step"] == "q1c-pdf-missing-guest")["expect"] = 403

# The builder's: functions nested in `fields`, in the JSON body (`raw`) and as form text, as Guest and
# as a signed-in user. orjson refuses more than 1024 containers in one another (frappe:frappe/app.py:341-347),
# so from 1300 levels a body is a 417. Text is read by `frappe.parse_json` (frappe:frappe/api/v1.py:12),
# whose ValueError is a 500. 500 levels pass orjson, the most a body can hold is 511; there the two answers
# differ (docs/catalog/batch-1c-deviations.txt 7). No call may take its worker down: p3-serve counts that
# whatever the step (`deep`).
# p3-serve gives Guest `select`, and no `read`, on this DocType for the time of the calls (seed1c: the
# DocType's own permissions copied to Custom DocPerm, as Customize Form's Role Permissions Manager
# does, and one row for Guest), and takes it back (clean1c), as crm's form builder gives it
# (crm:crm/api/form.py:292).
GUEST_SELECT = "M5 Plain Doc"


def nested_function(levels):
	return '{"IFNULL":[' * levels + '"name"' + ',"x"]}' * levels


def deep_call(user, levels, expect, text=False):
	call = {"step": f"b1c-deep-{'text' if text else 'json'}-{levels}-{user}", "site": "X", "user": user, "method": "GET",
			"path": f"/api/resource/{GUEST_SELECT}", "expect": expect, "deep": True, "before_hooks": expect == 417}
	fields = f"[{nested_function(levels)}]"
	return call | ({"form": {"fields": fields}} if text else {"raw": '{"fields":' + fields + "}"})


CALLS_1C += [
 # the grant works: Guest reads the names, and only them (`select`)
 {"step": "b1c-guest-select", "site": "X", "user": "guest", "method": "GET", "path": f"/api/resource/{GUEST_SELECT}", "expect": 200},
 {"step": "b1c-guest-select-one", "site": "X", "user": "guest", "method": "GET", "path": f"/api/resource/{GUEST_SELECT}?fields=[{nested_function(1)}]", "expect": 403},
 *[deep_call(user, levels, expect) for levels, expect in ((100, 403), (1300, 417), (3000, 417), (20000, 417)) for user in ("guest", "clerk")],
 *[deep_call(user, 100, 403, text=True) for user in ("guest", "clerk")],
 # what a script or a page calls the client's methods for
 {"step": "b1c-ping", "site": "X", "user": "guest", "method": "GET", "path": "/api/method/frappe.ping", "expect": 200},
 {"step": "b1c-client-insert", "site": "X", "user": "clerk", "method": "POST", "path": "/api/method/frappe.client.insert", "form": {"doc": _dumps({"doctype": "M5 Order"} | order("p3-c1", 5))}, "expect": 200},
 {"step": "b1c-client-set-value", "site": "X", "user": "clerk", "method": "POST", "path": "/api/method/frappe.client.set_value", "form": {"doctype": "M5 Order", "name": "p3-c1", "fieldname": "amount", "value": "6"}, "expect": 200},
 {"step": "b1c-client-set-value-many", "site": "X", "user": "clerk", "method": "POST", "path": "/api/method/frappe.client.set_value", "body": {"doctype": "M5 Order", "name": "p3-c1", "fieldname": {"amount": 7}}, "expect": 200},
 {"step": "b1c-client-delete-guest", "site": "X", "user": "guest", "method": "POST", "path": "/api/method/frappe.client.delete", "form": {"doctype": "M5 Order", "name": "p3-c1"}, "expect": 403},
 {"step": "b1c-client-delete", "site": "X", "user": "admin", "method": "POST", "path": "/api/method/frappe.client.delete", "form": {"doctype": "M5 Order", "name": "p3-c1"}, "expect": 200},
 # 5xx: run last (KNOWN_1C)
 deep_call("guest", 500, 500),
 deep_call("guest", 1300, 500, text=True), deep_call("clerk", 20000, 500, text=True),
]
_5XX = "5a deviation 25: the same error is raised, but the answer to a 5xx (Error Log snapshot) is not built"
KNOWN_1C = {
	**{f"q1c-file-{c}": "waits for the File batch: /private/files (frappe:frappe/app.py:139, utils/response.py:294-306) is not built" for c in ("guest", "clerk", "clerk-fid", "unknown", "dots")},
	"b1c-deep-json-500-guest": "the two count the levels of a value differently (docs/catalog/batch-1c-deviations.txt 7)",
	"b1c-deep-text-1300-guest": _5XX, "b1c-deep-text-20000-clerk": _5XX,
}


# ---- BOT-03 batch 5d (QA's route calls, internal/qa5d-cases.md in Rbench, section 2) --------------
# Copied verbatim, but for `run-loop`, which QA wants last. Run after CALLS_1B on the same servers. p3-serve
# seeds the X site before the calls (SEED5D: the reports of tools/desk5d_qa_prelude.py and two stored results)
# and takes everything off again. Y has none. Per call p3-serve also compares, for both tenants, the titles of
# new Error Logs, the reports in `report_execution_time` and the type of their time, the deferred Access Log
# entries, and the jobs pushed, which are taken off again and not run. A CSV is compared by its bytes, an XLSX
# by its cells.
QR = "/api/method/frappe.desk.query_report."
LISTX = "/api/method/frappe.desk.reportview.export_query"

def c5d(step, user, method, path, expect, site="X", **kw):
	return {"step": f"q5d-{step}", "site": site, "user": user, "method": method, "path": path, "expect": expect, **kw}

def xq(step, user, expect, /, **form):   # as desk's export button posts it (query_report.js:2041)
	return c5d(step, user, "POST", QR + "export_query", expect, form={"file_format_type": "CSV", "filters": "{}", "custom_columns": "[]", "visible_idx": "[]", "include_indentation": "0", "include_filters": "0", **form})

def xl(step, user, expect, /, **form):   # as desk's list export posts it (report_view.js:1787)
	return c5d(step, user, "POST", LISTX, expect, form={"doctype": "M5 Perm Doc", "file_format_type": "CSV", "title": "Q5D", "fields": '["`tabM5 Perm Doc`.`name`","`tabM5 Perm Doc`.`amount`"]', "filters": "[]", "order_by": "`tabM5 Perm Doc`.`name` asc", "start": "0", "page_length": "20", "view": "Report", "with_comment_count": "1", **form})

CALLS_5D = [
 # run: desk's GET with every argument as text, form-encoded and JSON POST, the other methods it answers to
 c5d("run-desk", "clerk", "GET", QR + "run?report_name=Q5D Query&filters={}&ignore_prepared_report=false&is_tree=false&parent_field=&are_default_filters=false", 200),
 c5d("run-form", "clerk", "POST", QR + "run", 200, form={"report_name": "Q5D Query Cols", "filters": '{"least": 15}'}),
 c5d("run-json", "admin", "POST", QR + "run", 200, body={"report_name": "Q5D Query Cols", "filters": {"least": 15}, "ignore_prepared_report": True, "are_default_filters": False}),
 c5d("run-put", "clerk", "PUT", QR + "run", 200, body={"report_name": "Q5D Query"}),
 c5d("run-delete", "clerk", "DELETE", QR + "run?report_name=Q5D Query", 200),
 c5d("run-query", "clerk", "QUERY", QR + "run", 200, form={"report_name": "Q5D Query"}),
 c5d("run-script", "admin", "GET", QR + "run?report_name=Q5D Script", 200),
 c5d("run-script-clerk", "clerk", "GET", QR + "run?report_name=Q5D Script", 200),
 c5d("run-total", "clerk", "GET", QR + "run?report_name=Q5D Total", 200),
 c5d("run-lists", "clerk", "GET", QR + 'run?report_name=Q5D Total&filters={"q5d":"lists"}', 200),
 c5d("run-empty", "clerk", "GET", QR + 'run?report_name=Q5D Total&filters={"q5d":"empty"}', 200),
 c5d("run-none", "clerk", "GET", QR + 'run?report_name=Q5D Script&filters={"q5d":"none"}', 200),
 c5d("run-custom", "clerk", "GET", QR + "run?report_name=Q5D Custom", 200),
 c5d("run-builder", "clerk", "GET", QR + "run?report_name=Q5D Builder", 200),
 c5d("run-user-param", "clerk", "GET", QR + "run?report_name=Q5D Script&user=Administrator", 200),
 c5d("run-extra", "clerk", "GET", QR + "run?report_name=Q5D Query&ignore_permissions=1&flags={}&cached_timestamp=1", 200),
 c5d("run-columns-json", "admin", "POST", QR + "run", 200, body={"report_name": "Q5D Script", "custom_columns": [{"fieldname": "title", "fieldtype": "Data", "label": "Title", "doctype": "M5 Perm Doc", "link_field": {"fieldname": "name", "names": {}}, "insert_after_index": 0}]}),
 c5d("run-columns-text", "admin", "GET", QR + 'run?report_name=Q5D Script&custom_columns=[{"fieldname":"title"}]', 500),
 c5d("run-filter-refused", "clerk", "GET", QR + 'run?report_name=Q5D Query Cols&filters={"least":0,"ref":"ref-c"}', 417),
 c5d("run-filter-missing", "clerk", "GET", QR + 'run?report_name=Q5D Query Cols&filters={"least":0,"ref":"ref-nope"}', 404),
 c5d("run-js-filter", "clerk", "POST", QR + "run", 417, form={"report_name": "Q5D Script", "filters": '{"ref": "ref-c"}', "js_filters": '[{"fieldname": "ref", "fieldtype": "Link", "options": "M5 Perm Ref"}]'}),
 c5d("run-role", "clerk", "GET", QR + "run?report_name=Q5D Role SM", 403),
 c5d("run-custom-role", "clerk", "GET", QR + "run?report_name=Q5D Role Opened", 200),
 c5d("run-owner", "clerk", "GET", QR + "run?report_name=Q5D Owner", 403),
 c5d("run-guest", "guest", "GET", QR + "run?report_name=Q5D Query", 403),
 c5d("run-bad-key", "bad", "GET", QR + "run?report_name=Q5D Query", 401),
 c5d("run-missing", "clerk", "GET", QR + "run?report_name=Q5D Missing", 404),
 c5d("run-disabled", "clerk", "GET", QR + "run?report_name=Q5D Disabled", 417),
 c5d("run-noquery", "admin", "GET", QR + "run?report_name=Q5D Noquery", 417),
 c5d("run-fail", "clerk", "GET", QR + 'run?report_name=Q5D Script&filters={"q5d":"fail"}', 417),
 c5d("run-stored", "clerk", "GET", QR + "run?report_name=Q5D Stored", 403),
 c5d("run-filters-list", "clerk", "POST", QR + "run", 417, body={"report_name": "Q5D Query", "filters": []}),
 c5d("run-name-list", "clerk", "POST", QR + "run", 417, body={"report_name": ["Q5D Query"]}),
 c5d("run-y-tenant", "admin", "GET", QR + "run?report_name=Q5D Query", 404, site="Y"),
 # stored results (the seed: q5d-p1 of Administrator, q5d-p2 of the clerk)
 c5d("prepared-own", "clerk", "GET", QR + "run?report_name=Q5D Prepared&filters={}", 200),
 c5d("prepared-name", "clerk", "GET", QR + 'run?report_name=Q5D Prepared&filters={"prepared_report_name":"q5d-p2"}', 200),
 c5d("prepared-other", "clerk", "GET", QR + 'run?report_name=Q5D Prepared&filters={"prepared_report_name":"q5d-p1"}', 403),
 c5d("prepared-other-report", "clerk", "GET", QR + 'run?report_name=Q5D Custom Prepared&filters={"prepared_report_name":"q5d-p2"}', 403),
 c5d("prepared-gone", "clerk", "GET", QR + 'run?report_name=Q5D Prepared&filters={"prepared_report_name":"q5d-nope"}', 403),  # QA's list says 404; stock refuses the DocType first
 c5d("prepared-none", "clerk", "GET", QR + 'run?report_name=Q5D Prepared&filters={"a":1}', 200),
 c5d("prepared-live", "clerk", "GET", QR + "run?report_name=Q5D Prepared&ignore_prepared_report=true", 200),
 # names that are not public
 c5d("doc-not-public", "admin", "GET", QR + "get_report_doc?report_name=Q5D Query", 403),
 c5d("reference-not-public", "admin", "GET", QR + "get_reference_report?report=Q5D Query", 403),
 c5d("filtered-not-public", "admin", "GET", QR + "get_filtered_data?ref_doctype=M5 Perm Doc&columns=[]&data=[]&user=Administrator", 403),
 # query_report.export_query
 xq("export-csv", "admin", 200, report_name="Q5D Script", visible_idx="[2,0]"),
 xq("export-csv-params", "admin", 200, report_name="Q5D Query", csv_delimiter=";", csv_quoting="0", csv_decimal_sep=","),
 xq("export-excel", "admin", 200, report_name="Q5D Styled", file_format_type="Excel", include_indentation="1", include_filters="1", applied_filters='{"Note": "x"}'),
 xq("export-total", "admin", 200, report_name="Q5D Query Cols", filters='{"least": 15}'),
 xq("export-name", "admin", 200, report_name="Q5D Script", filters='{"note": "ü/ä b"}', include_filters="1"),
 xq("export-hidden", "admin", 200, report_name="Q5D Script", include_hidden_columns="1"),
 xq("export-clerk-denied", "clerk", 403, report_name="Q5D Query"),
 xq("export-clerk", "clerk", 200, report_name="Q5D Custom Other"),
 xq("export-guest", "guest", 403, report_name="Q5D Query"),
 xq("export-format", "admin", 417, report_name="Q5D Query", file_format_type="PDF"),
 xq("export-no-columns", "admin", 200, report_name="Q5D Builder"),
 xq("export-prepared-none", "admin", 200, report_name="Q5D Prepared", filters='{"a": 1}'),
 xq("export-prepared", "admin", 200, report_name="Q5D Prepared"),
 xq("export-missing", "admin", 404, report_name="Q5D Missing"),
 xq("export-role", "clerk", 403, report_name="Q5D Role SM"),
 xq("export-disabled", "admin", 417, report_name="Q5D Disabled"),
 c5d("export-get", "admin", "GET", QR + "export_query?report_name=Q5D Query&file_format_type=CSV&filters={}", 200),
 c5d("export-json", "admin", "POST", QR + "export_query", 200, body={"report_name": "Q5D Script", "file_format_type": "CSV", "filters": {}, "visible_idx": [1], "export_in_background": 0}),
 xq("export-background", "admin", 200, report_name="Q5D Query", export_in_background="1"),
 xq("export-background-clerk", "clerk", 200, report_name="Q5D Custom Other", export_in_background="1"),
 xq("export-background-denied", "clerk", 403, report_name="Q5D Query", export_in_background="1"),
 # reportview.export_query
 xl("list-csv", "admin", 200),
 xl("list-excel", "admin", 200, file_format_type="Excel", add_totals_row="1"),
 xl("list-selected", "admin", 200, selected_items='["d-b","d-a"]'),
 xl("list-visible", "admin", 200, visible_names='["d-c","d-a"]'),
 xl("list-clerk-denied", "clerk", 403),
 xl("list-clerk", "clerk", 200, doctype="M5 Perm Ref", fields='["name"]', order_by="name asc"),
 xl("list-clerk-ignore", "clerk", 200, doctype="M5 Perm Ref", fields='["name"]', order_by="name asc", ignore_permissions="1", user="Administrator"),
 xl("list-guest", "guest", 403),
 xl("list-bad-field", "admin", 417, fields='["nope"]'),
 xl("list-missing", "admin", 404, doctype="M5 Nope"),
 xl("list-title", "admin", 200, title="Q5D ü/ä"),
 c5d("list-get", "admin", "GET", LISTX + '?doctype=M5 Perm Doc&file_format_type=CSV&fields=["name"]', 200),
 # CRM (frontend/src/components/ViewControls.vue:815 grouped, :833 flat): a link the browser opens
 c5d("list-crm", "admin", "GET", LISTX + '?file_format_type=Excel&title=M5 Perm Doc&doctype=M5 Perm Doc&fields=["name","title","amount"]&filters={}&order_by=modified desc&page_length=20&start=0&view=Report&with_comment_count=1', 200),
 c5d("list-crm-selected", "admin", "GET", LISTX + '?file_format_type=CSV&title=M5 Perm Doc&doctype=M5 Perm Doc&fields=["name","title","amount"]&filters={}&order_by=modified desc&page_length=20&start=0&view=Report&with_comment_count=1&selected_items=["d-b"]', 200),
 xl("list-background", "admin", 200, export_in_background="1"),
 xl("list-background-clerk", "clerk", 200, export_in_background="1"),
]
# The builder's: the whitelisted methods of Prepared Report, which QA's list leaves to the corpus. They change the seed's
# stored results, so they come after every call that reads one.
PREP = "/api/method/frappe.core.doctype.prepared_report.prepared_report."
CALLS_5D += [
 c5d("b-queued", "clerk", "GET", PREP + "get_reports_in_queued_state?report_name=Q5D Prepared&filters={}", 200),
 c5d("b-download", "admin", "GET", PREP + "download_attachment?dn=q5d-p2", 200),
 c5d("b-download-clerk", "clerk", "GET", PREP + "download_attachment?dn=q5d-p2", 417),
 c5d("b-download-guest", "guest", "GET", PREP + "download_attachment?dn=q5d-p2", 403),
 c5d("b-download-missing", "admin", "GET", PREP + "download_attachment?dn=q5d-nope", 404),
 c5d("b-csv", "admin", "POST", PREP + "enqueue_json_to_csv_conversion", 200, form={"prepared_report_name": "q5d-p2"}),
 c5d("b-csv-clerk", "clerk", "POST", PREP + "enqueue_json_to_csv_conversion", 403, form={"prepared_report_name": "q5d-p2"}),
 c5d("b-stop-clerk", "clerk", "POST", PREP + "stop_prepared_report", 403, form={"report_name": "q5d-p2"}),
 c5d("b-make", "clerk", "POST", PREP + "make_prepared_report", 200, form={"report_name": "Q5D Prepared", "filters": '{"b": 1, "a": "x"}'}),
 c5d("b-make-json", "admin", "POST", PREP + "make_prepared_report", 200, body={"report_name": "Q5D Prepared", "filters": {}}),
 c5d("b-make-role", "clerk", "POST", PREP + "make_prepared_report", 403, form={"report_name": "Q5D Role SM", "filters": "{}"}),
 c5d("b-make-guest", "guest", "POST", PREP + "make_prepared_report", 403, form={"report_name": "Q5D Prepared", "filters": "{}"}),
 c5d("b-delete-clerk", "clerk", "POST", PREP + "delete_prepared_reports", 403, form={"reports": '[{"name": "q5d-p1"}]'}),
 c5d("b-delete-missing", "admin", "POST", PREP + "delete_prepared_reports", 404, form={"reports": '[{"name": "q5d-nope"}]'}),
 c5d("b-delete-none", "admin", "POST", PREP + "delete_prepared_reports", 200, form={"reports": "[]"}),
 c5d("b-delete", "admin", "POST", PREP + "delete_prepared_reports", 200, form={"reports": '[{"name": "q5d-p2"}]'}),
]
# stock answers 5xx: run last, compare status, rows and ARC-03 only (as KNOWN_5C)
CALLS_5D += [
 c5d("run-no-args", "admin", "GET", QR + "run", 500),
 c5d("run-nofile", "admin", "GET", QR + "run?report_name=Q5D Nofile", 500),
 c5d("run-filters-junk", "admin", "GET", QR + "run?report_name=Q5D Query&filters=junk", 500),
 xq("export-missing-clerk", "clerk", 500, report_name="Q5D Missing"),
 xq("export-background-word", "admin", 500, report_name="Q5D Query", export_in_background="true"),
 xq("export-idx-junk", "admin", 500, report_name="Q5D Script", visible_idx="junk"),
 xl("list-format", "admin", 500, file_format_type="PDF"),
 c5d("list-no-format", "admin", "GET", LISTX + '?doctype=M5 Perm Doc&fields=["name"]', 500),
 xl("list-report-name", "admin", 500, report_name="Q5D Builder"),
 xl("list-background-word", "admin", 500, export_in_background="true"),
 c5d("run-loop", "admin", "GET", QR + "run?report_name=Q5D Loop A", 500),   # last: it can end its worker
]

# Stock answers 5xx: run last, as KNOWN_5C.
LAST_5D = {c["step"] for c in CALLS_5D if c["expect"] == 500}
KNOWN_5D = {s: "5a deviation 25: a 5xx response (Error Log snapshot) not built" for s in sorted(LAST_5D)}
KNOWN_5D |= {
	"q5d-export-no-columns": "5a deviation 11: responses of type page not built",
	"q5d-export-prepared-none": "5a deviation 11: responses of type page not built",
}

# ---- batch 6a: defaults, shares, user permissions (p3-serve puts back the rows of each call: rows6a) ----
SH6, UP6 = "/api/method/frappe.share.", "/api/method/frappe.core.doctype.user_permission.user_permission."
FOLLOW6 = "m5-follow@example.com"

def c6a(step, user, method, path, expect, site="X", **kw):
	return {"step": f"q6a-{step}", "site": site, "user": user, "method": method, "path": path, "expect": expect, **kw}

def sh6(step, user, expect, /, how="form", **over):   # as the share dialog posts it (share.js:127)
	return c6a(step, user, "POST", SH6 + "add", expect, **{how: {"doctype": "M5 Owner Doc", "name": "own-admin", "user": FOLLOW6, "read": "1", "share": "0", "write": "0", "submit": "0", "notify": "0", **over}})

def up6(step, user, expect, /, how="form", **over):   # as the list view's dialog posts it (user_permission_list.js:39)
	data = {"user": FOLLOW6, "doctype": "M5 Perm Ref", "docname": "ref-a", "apply_to_all_doctypes": 1, "is_default": 0, "hide_descendants": 0, "applicable_doctypes": [], **over}
	return c6a(step, user, "POST", UP6 + "add_user_permissions", expect, **{how: {"data": json.dumps(data) if how == "form" else data}})

CALLS_6A = [
 sh6("add-desk", "admin", 200), sh6("add-write", "admin", 200, write="1", share="1"),
 sh6("add-json", "admin", 200, how="body", read=1, write=True, share=0, submit=0, notify=0),
 sh6("add-everyone", "admin", 200, user="", everyone="1"), sh6("add-notify", "admin", 200, notify="1"),
 sh6("add-again", "admin", 200, user="m5-clerk@example.com", write="1"),
 c6a("add-get", "admin", "GET", SH6 + "add?doctype=M5 Owner Doc&name=own-admin&user=" + FOLLOW6, 200),
 sh6("add-clerk-refused", "clerk", 403), sh6("add-clerk-noshare", "clerk", 403, doctype="M5 Perm Doc", name="d-a"),
 sh6("add-clerk-flags", "clerk", 403, how="body", flags={"ignore_share_permission": True, "ignore_permissions": True}),
 sh6("add-clerk-ignore", "clerk", 403, ignore_permissions="1"),
 sh6("add-guest", "guest", 403), sh6("add-bad-key", "bad", 401), sh6("add-y-tenant", "admin", 404, name="nope"),
 sh6("add-no-doctype", "admin", 500, doctype="Nope"), sh6("add-no-user", "admin", 417, user="nobody@example.com"),
 sh6("add-odd", "admin", 417, how="body", read=[1]), c6a("add-no-name", "admin", "POST", SH6 + "add", 500, form={"doctype": "M5 Owner Doc"}),
 *(c6a(f"users-{u}", u, "GET", SH6 + "get_users?doctype=M5 Owner Doc&name=own-admin", e) for u, e in (("admin", 200), ("clerk", 200), ("guest", 403))),
 c6a("users-post", "admin", "POST", SH6 + "get_users", 200, form={"doctype": "M5 Owner Doc", "name": "own-other"}),
 c6a("users-noread", "clerk2", "GET", SH6 + "get_users?doctype=M5 Owner Doc&name=own-admin", 200),
 c6a("users-missing", "admin", "GET", SH6 + "get_users?doctype=M5 Owner Doc&name=nope", 404),
 up6("up-all", "admin", 200), up6("up-json", "admin", 200, how="body"),
 up6("up-two", "admin", 200, apply_to_all_doctypes=0, applicable_doctypes=["M5 Perm Doc", "M5 Order"]),
 up6("up-default", "admin", 200, is_default=1), up6("up-to-all", "admin", 200, user="m5-clerk@example.com", docname="ref-b"),
 up6("up-there", "admin", 200, user="m5-clerk@example.com"), up6("up-missing", "admin", 417, docname="nope"),
 up6("up-no-user", "admin", 417, user="nobody@example.com"), up6("up-clerk", "clerk", 403), up6("up-guest", "guest", 403), up6("up-bad-key", "bad", 401),
 c6a("up-junk", "admin", "POST", UP6 + "add_user_permissions", 500, form={"data": "junk"}),
 *(c6a(f"check-{u}", u, "GET", UP6 + "check_applicable_doc_perm?user=m5-clerk@example.com&doctype=M5 Perm Ref&docname=ref-b", e) for u, e in (("admin", 200), ("clerk", 403), ("guest", 403))),
 *(c6a(f"clear-{u}", u, "POST", UP6 + "clear_user_permissions", e, form={"user": "m5-clerk@example.com", "for_doctype": "M5 Perm Ref"}) for u, e in (("admin", 200), ("clerk", 403), ("guest", 403))),
 c6a("clear-none", "admin", "POST", UP6 + "clear_user_permissions", 200, form={"user": FOLLOW6, "for_doctype": "M5 Perm Ref"}),
 c6a("clear-get", "admin", "GET", UP6 + "clear_user_permissions?user=m5-clerk@example.com&for_doctype=M5 Perm Ref", 200),
 *(c6a(f"mine-{u}", u, "GET", UP6 + "get_current_user_permissions", e) for u, e in (("admin", 200), ("clerk", 200), ("clerk2", 200), ("guest", 403))),
]
# the names stock does not whitelist
_NOT_OVER_HTTP = {
	"defaults": ("get_defaults", "get_user_default", "get_user_default_as_list", "get_global_default", "set_default", "set_global_default", "set_user_default", "clear_default", "clear_user_default"),
	"share": ("remove", "add_docshare"), "cache_manager": ("clear_doctype_map",), "core.doctype.role.role": ("get_users",),
	"permissions": ("add_user_permission", "remove_user_permission", "clear_user_permissions_for_doctype"),
	"core.doctype.user_permission.user_permission": ("insert_user_perm", "remove_applicable", "remove_apply_to_all", "update_applicable", "get_user_permissions"),
}
CALLS_6A += [c6a(f"refused-{m.rsplit('.', 1)[-1]}-{n}", "admin", "POST", f"/api/method/frappe.{m}.{n}", 403,
	form={"key": "q6a_x", "value": "x", "parent": "__default", "doctype": "M5 Owner Doc", "name": "own-admin", "user": FOLLOW6, "role": "M5 Clerk"}) for m, ns in _NOT_OVER_HTTP.items() for n in ns]
CALLS_6A += [c6a("refused-clerk", "clerk", "POST", "/api/method/frappe.permissions.add_user_permission", 403, form={"doctype": "M5 Perm Ref", "name": "ref-a", "user": FOLLOW6}),
	c6a("refused-desk-link", "admin", "GET", "/api/method/frappe.get_desk_link?doctype=User&name=Administrator", 403),
	c6a("refused-guest", "guest", "GET", "/api/method/frappe.defaults.get_defaults", 403),
	c6a("db-set-default", "admin", "POST", "/api/method/frappe.db.set_default", 417, form={"key": "q6a_x", "val": "x"})]
LAST_6A = {c["step"] for c in CALLS_6A if c["expect"] == 500}   # stock answers 5xx: as KNOWN_5D
KNOWN_6A = {s: "5a deviation 25: a 5xx response (Error Log snapshot) not built" for s in sorted(LAST_6A)}


KNOWN = KNOWN_5A | KNOWN_5B | KNOWN_5C | KNOWN_1B | KNOWN_1C | KNOWN_5D | KNOWN_6A
# The order p3-serve sends them in: every known call after every other one.
_BATCHES = ((CALLS_5A, KNOWN_5A), (CALLS_5B, KNOWN_5B), (CALLS_5C, LAST_5C), (CALLS_1B, KNOWN_1B), (CALLS_1C, KNOWN_1C),
	(CALLS_5D, LAST_5D), (CALLS_6A, LAST_6A))
ALL_CALLS = (CALLS + [c for calls, known in _BATCHES for c in calls if c["step"] not in known]
	+ [c for calls, known in _BATCHES for c in calls if c["step"] in known])
# The stock make_notification_logs job of this step is forwarded to RFrappe's worker, and RFrappe's
# to stock's (p3-serve: forward5b, on the cross queue).
FORWARD_5B = "q5b-add-desk"
