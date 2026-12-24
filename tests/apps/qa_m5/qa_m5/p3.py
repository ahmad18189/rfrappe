"""Piece 3 probes: called over HTTP and from jobs by tools/p3-serve, the same code on stock and on
RFrappe. Nothing here returns secrets."""

import os
import signal

import frappe

REENTRY = "p3-reentry"


def _core():
	"""RFrappe's Rust core, or None on stock."""
	return getattr(frappe, "_core", None)


def _step():
	"""The marker of the request or job running now."""
	job = getattr(frappe.local, "job", None)
	if job:
		return (job.get("kwargs") or {}).get("step") or "job"
	return frappe.get_request_header("X-QA-Step") or ""


def _who():
	"""Who, where and on which connection the code runs, for the ARC-04 and ARC-03 checks."""
	conn = frappe.db.sql("select connection_id()")[0][0]
	return f"step={_step()} user={frappe.session.user} site={frappe.local.site} conn={conn}"


def before_request():
	"""A before_request hook (frappe:frappe/app.py:220-221) that marks the request in the general
	log so the harness can cut statements per call."""
	step = frappe.get_request_header("X-QA-Step")
	if step:
		frappe.db.sql("select %s", (f"qa-p3:{step}",))
	_trace_to(frappe.get_request_header("X-QA-Trace"))


def after_request(response=None, request=None):
	"""Names the worker that served the call (ARC-03 pid coverage), then writes the trace."""
	if response is not None:
		response.headers["X-QA-Pid"] = str(os.getpid())
	_trace_out()


def before_job(method=None, kwargs=None, transaction_type=None):
	"""The job twin of before_request (frappe:frappe/utils/background_jobs.py:342-343)."""
	kwargs = kwargs or {}
	frappe.db.sql("select %s", (f"qa-p3:{kwargs.get('step') or 'job'}",))
	_trace_to(kwargs.get("trace"))


def after_job(method=None, kwargs=None, result=None):
	_trace_out()


def _trace_to(path):
	"""ARC-01: RFrappe's Rust core records who owns each step from the start of the request or
	job (RFRAPPE_TRACE, read by Rust); this only names the file. Stock has no such trace."""
	if path and _core() and hasattr(_core(), "trace"):
		frappe.local.qa_p3_trace = path


def _trace_out():
	path = getattr(frappe.local, "qa_p3_trace", None)
	if path:
		with open(path, "w") as f:
			f.write("\n".join(_core().trace()) + "\n")


def reentry(doc, method):
	"""ARC-04 inside a request or a job: the after_insert handler re-enters frappe, reads its
	parent and inserts a note recording who, where and on which connection."""
	if not (doc.doctype == "M5 Order" and (doc.title or "").startswith(REENTRY)):
		return
	again = frappe.get_doc("M5 Order", doc.name)
	frappe.get_doc({"doctype": "M5 Note", "order": doc.name, "note": f"{_who()} amount={again.amount}"}).insert()


ARC04 = "p3-arc04-"


@frappe.whitelist(methods=["POST"])
def arc04_setup(tag):
	"""The documents the ARC-04 step works on: an order to save, a scratch note to delete and a
	third note to save."""
	frappe.flags.qa_arc04_setup = True
	try:
		frappe.get_doc({"doctype": "M5 Order", "title": ARC04 + tag, "amount": 1, "items": [{"item": "a", "qty": 1}]}).insert()
	finally:
		frappe.flags.qa_arc04_setup = False
	for kind in ("scratch", "third"):
		frappe.get_doc({"doctype": "M5 Note", "note": f"{ARC04}{kind}-{tag}"}).insert()


def arc04_on_update(doc, method):
	"""ARC-04 level 1, the SRS case: saving an existing order re-enters frappe from its on_update
	hook, reads the order back and inserts document B."""
	if not (doc.title or "").startswith(ARC04) or frappe.flags.qa_arc04_setup:
		return
	tag = doc.title[len(ARC04):]
	parent = frappe.get_doc("M5 Order", doc.name)
	frappe.get_doc({"doctype": "M5 Note", "order": doc.name, "note": f"{ARC04}B-{tag} {_who()} parent={parent.amount}"}).insert()


def arc04_b_after_insert(doc, method):
	"""ARC-04 level 2: B's after_insert queries, deletes the scratch note, saves the third note,
	then asks for a commit. What the commit does is recorded in one more note."""
	if not (doc.note or "").startswith(ARC04 + "B-"):
		return
	tag = doc.note[len(ARC04 + "B-"):].split(" ", 1)[0]  # B's note: "p3-arc04-B-<tag> step=..."
	seen = frappe.get_all("M5 Note", filters={"note": f"{ARC04}scratch-{tag}"}, pluck="name")
	for name in seen:
		frappe.delete_doc("M5 Note", name)
	third = frappe.get_all("M5 Note", filters={"note": f"{ARC04}third-{tag}"}, pluck="name")
	for name in third:
		t = frappe.get_doc("M5 Note", name)
		t.note = f"{ARC04}third-{tag} {_who()} seen={len(seen)}"
		t.save()
	import warnings

	with warnings.catch_warnings(record=True) as caught:
		warnings.simplefilter("always")
		try:
			frappe.db.commit()
			outcome = "returned"
		except Exception as e:
			outcome = f"raised {type(e).__name__}"
	warned = ",".join(w.category.__name__ for w in caught if "Commit/rollback are disabled" in str(w.message)) or "none"
	# M5 Note.note is Data (140 characters): the category of the transaction-control warning only.
	frappe.get_doc({"doctype": "M5 Note", "note": f"{ARC04}commit-{tag} {_who()} {outcome} warned={warned}"}).insert()


@frappe.whitelist()
def connection():
	"""This request's own connection id, for the ARC-03 'different connection' check."""
	return frappe.db.sql("select connection_id()")[0][0]


@frappe.whitelist(allow_guest=True)
def probe(hold=None, types=None):
	"""ARC-03: what a request finds when it starts. Every frappe.local attribute present (the
	names are compared between implementations), the values that would show a leak from the
	previous request on this worker, and the user and site this request sees."""
	local = frappe.local
	names = sorted(k for k, _ in local)
	session_obj = getattr(local, "session_obj", None)
	out = {
		"user": frappe.session.user,
		"site": local.site,
		"local_user": getattr(local, "user", None),
		"flags_commit": bool(local.flags.commit),
		"job": getattr(local, "job", None),
		"qa_p3_trace": getattr(local, "qa_p3_trace", None),
		"session_obj": None if session_obj is None else {"sid": session_obj.sid, "user": session_obj.user},
		"form_dict": dict(local.form_dict),
		"locked_documents": list(getattr(local, "locked_documents", []) or []),
		"local_attributes": names,
		"pid": os.getpid(),
		"threads": int(frappe.db.sql("show status like 'Threads_connected'")[0][1]),
	}
	if types:
		# tools/cache-0005 (arc01_http_request_attr, arc03_system_settings_attr): what the two
		# attributes are, which p3-serve does not compare (decision 0005 records the difference).
		out["types"] = {n: type(getattr(local, n)).__qualname__ for n in ("http_request", "system_settings") if hasattr(local, n)}
	if hold:
		# Keeps this worker busy so a probe sent meanwhile reaches the other one (tools/p3-serve).
		import time

		time.sleep(float(hold))
	return out


@frappe.whitelist(methods=["POST"])
def boom():
	"""ARC-03 on the error path: write, then raise an unhandled exception (a 500). The write must
	be rolled back and the request's connection closed, as after any other request."""
	frappe.get_doc({"doctype": "M5 Note", "note": "p3-boom-request"}).insert()
	raise ZeroDivisionError("p3 boom")


@frappe.whitelist(methods=["POST"])
def die():
	"""ARC-05: write, then SIGKILL this worker before the response."""
	frappe.get_doc({"doctype": "M5 Note", "note": "p3-die-request"}).insert()
	os.kill(os.getpid(), signal.SIGKILL)


class LateStop(BaseException):
	"""What a Rust panic is to Python code: a BaseException that `except Exception` does not catch."""


@frappe.whitelist()
def late_callback(name):
	"""BOT-03 batch 5c (decision 0007, C): a callback of commit_after_response that changes a row, so
	holds its lock, and then ends with a BaseException. The connection must close with the request."""
	from frappe.database.utils import commit_after_response

	def callback():
		frappe.db.sql("update `tabM5 Form Doc` set subject='q5c late' where name=%s", name)
		raise LateStop("q5c late callback")

	commit_after_response(callback)
	return name


@frappe.whitelist(methods=["POST"])
def enqueue_jobs(step):
	"""Enqueue the job scenario from inside a request (frappe:frappe/utils/background_jobs.py:124)."""
	ids = []
	for name, kwargs in (
		("insert", {"title": "p3-job-1", "amount": 3}),
		("reentry", {"title": REENTRY + "-job", "amount": 4}),
		("fail", {}),
		("die", {}),
		("insert", {"title": "p3-job-after-die", "amount": 5}),
	):
		job_id = f"p3-{step}-{len(ids)}-{name}"
		frappe.enqueue(f"qa_m5.p3.job_{name}", queue="short", job_id=job_id, step=f"{step}-{len(ids)}", **kwargs)
		ids.append(job_id)
	frappe.enqueue("qa_m5.p3.job_insert", queue="short", enqueue_after_commit=True,
		job_id=f"p3-{step}-after-commit", step=f"{step}-after-commit", title="p3-job-after-commit", amount=6)
	return ids


@frappe.whitelist(methods=["POST"])
def enqueue_one(step, title, amount, trace=None, queue="short", method="insert", timeout=None, dedupe=None):
	"""One job: an insert (the cross-implementation payload phase) or a save of the existing order
	named `title` (the ARC-01 job trace, the ARC-04 job step). `dedupe` asks for it twice."""
	job_id = f"p3-{step}"
	kwargs = {"trace": trace} if trace else {}
	if timeout:
		kwargs["timeout"] = int(timeout)
	if dedupe:
		# frappe:frappe/utils/background_jobs.py:165-176: the second finds the first one queued.
		kwargs["deduplicate"] = True
		return [frappe.enqueue(f"qa_m5.p3.job_{method}", queue=queue, job_id=job_id, step=step, title=title, amount=amount, **kwargs) is not None for _ in range(2)]
	frappe.enqueue(f"qa_m5.p3.job_{method}", queue=queue, job_id=job_id, step=step, title=title, amount=amount, **kwargs)
	return job_id


def job_save(title, amount, step=None, trace=None):
	"""Save an existing order: the ARC-01 job trace and the ARC-04 job step."""
	doc = frappe.get_doc("M5 Order", title)
	doc.amount = int(amount)
	doc.save()


def job_insert(title, amount, step=None, trace=None):
	frappe.get_doc({"doctype": "M5 Order", "title": title, "amount": amount}).insert()


def job_reentry(title, amount, step=None, trace=None):
	job_insert(title, amount)


def job_fail(step=None):
	frappe.get_doc({"doctype": "M5 Note", "note": "p3-job-fail"}).insert()
	frappe.throw("p3 job fails on purpose")


def job_die(step=None):
	frappe.get_doc({"doctype": "M5 Note", "note": "p3-job-die"}).insert()
	os.kill(os.getpid(), signal.SIGKILL)
