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
