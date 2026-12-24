import hashlib
FD, FI, FLB, FL = "M5 Form Doc", "M5 Form Item", "M5 Form Label", "M5 Form Link"
FT, FH, FS, FX, SL = "M5 Form Twin", "M5 Form Hidden", "M5 Form Submit", "M5 Form Exempt", "M5 Sub Link"
DTS5C = (FD, FI, "M5 Form Multi", FLB, FL, FT, FH, FS, "M5 Form Submit Item", FX, SL, "M5 Order", "M5 Perm Doc", "M5 Perm Item", "M5 Flow Doc")
COMMENT_TYPES = ("Comment", "Shared", "Unshared", "Assigned", "Assignment Completed", "Attachment",
	"Attachment Removed", "Info", "Edit", "Label", "Like", "Workflow", "Created", "Deleted")

def at5(i):
	return f"2026-01-02 00:{i // 60:02d}:{i % 60:02d}"

def ins(dt, name, /, **kw):   # positional only: a Custom Field row has a `dt` of its own
	"""One row by SQL: fixed name and times, no controller, no hooks."""
	row = {"name": name, "creation": at5(0), "modified": at5(0), "owner": "Administrator", "modified_by": "Administrator", "docstatus": 0, "idx": 0, **kw}
	frappe.db.sql(f"insert into `tab{dt}` ({', '.join(f'`{c}`' for c in row)}) values ({', '.join(['%s'] * len(row))})", tuple(row.values()))
	return name

def seed_rows(name="q5c-f1", dt=FD):
	"""(doctype, name, values) of everything docinfo reads. p3-serve's seed5c uses the same list."""
	ref = {"reference_doctype": dt, "reference_name": name}
	for i, t in enumerate(COMMENT_TYPES):
		yield "Comment", f"q5c-c{i:02d}", dict(ref, creation=at5(i), owner=CLERK if i % 2 else "Administrator", comment_type=t, comment_email="x@example.com", content=f"q5c *{t}* <b>x</b>", published=i % 2, seen=0)
	for i in range(12):   # stock returns the last 10
		yield "Version", f"q5c-v{i:02d}", {"creation": at5(i), "owner": CLERK, "ref_doctype": dt, "docname": name, "data": json.dumps({"changed": [["secret", "old", f"new-{i}"]]})}
	for i, (status, user) in enumerate((("Open", CLERK), ("Closed", OTHER), ("Cancelled", OTHER), ("Open", None), ("Open", OTHER))):
		yield "ToDo", f"q5c-t{i}", {"creation": at5(i), "status": status, "priority": "Medium", "allocated_to": user, "description": f"q5c {i}", "reference_type": dt, "reference_name": name}
	for i, priv in enumerate((0, 1)):
		yield "File", f"q5c-file{i}", {"creation": at5(i), "file_name": f"q5c{i}.txt", "file_url": f"{'/private' if priv else ''}/files/q5c{i}.txt", "file_type": "TXT", "file_size": 3, "is_private": priv, "folder": "Home/Attachments", "attached_to_doctype": dt, "attached_to_name": name}
	for i, tag in enumerate(("q5c-ta", "q5c-tb")):
		yield "Tag", tag, {}
		yield "Tag Link", f"q5c-tl{i}", {"creation": at5(i), "document_type": dt, "document_name": name, "tag": tag, "title": name}
	for i, v in enumerate(("Open", "Closed")):
		yield "Milestone", f"q5c-ms{i}", {"creation": at5(i), "reference_type": dt, "reference_name": name, "track_field": "state", "value": v}
	yield "DocShare", "q5c-s1", {"user": OTHER, "share_doctype": dt, "share_name": name, "read": 1, "write": 0, "share": 0, "submit": 0, "everyone": 0}
	yield "View Log", "q5c-w1", {"owner": OTHER, "viewed_by": OTHER, "reference_doctype": dt, "reference_name": name}
	yield "Document Follow", "q5c-df1", {"ref_doctype": dt, "ref_docname": name, "user": CLERK}
	mail = {"communication_medium": "Email", "sent_or_received": "Received", "content": "<p>q5c</p>", "sender": "q5c-sender@example.com", "sender_full_name": "Q5C Sender", "status": "Open"}
	yield "Communication", "q5c-m1", dict(mail, **ref, communication_type="Communication", subject="q5c m1", communication_date=at5(1))
	yield "Communication", "q5c-m2", dict(mail, communication_type="Communication", subject="q5c m2 timeline link", communication_date=at5(2))
	yield "Communication Link", "q5c-ml2", {"parent": "q5c-m2", "parenttype": "Communication", "parentfield": "timeline_links", "link_doctype": dt, "link_name": name}
	yield "Communication", "q5c-m3", dict(mail, **ref, communication_type="Automated Message", subject="q5c m3", communication_date=at5(3))
	yield "File", "q5c-mf1", {"creation": at5(9), "file_name": "q5cm.txt", "file_url": "/private/files/q5cm.txt", "file_size": 3, "is_private": 1, "attached_to_doctype": "Communication", "attached_to_name": "q5c-m1"}

def seed5c(name="q5c-f1", dt=FD):
	for row_dt, row, values in seed_rows(name, dt):
		ins(row_dt, row, **values)
	forget(f"doctype_has_tags::{dt}")

def forget_form(*dts):
	"""Both implementations' shared FormMeta copies (decision 0007 B2)."""
	for dt in dts or DTS5C:
		forget(f"doctype_form_meta::{dt}")
		rraw().unlink(f"{frappe.conf.db_name}|doctype_form_meta::{dt}::rfrappe")

def fresh_form(dt, fn):
	"""fn with no cached FormMeta of dt before, and none left behind: a case's uncommitted rows must not
	stay in a shared key after the worker's rollback."""
	forget_form(dt)
	try:
		return fn()
	finally:
		forget_form(dt)

def with_ps(rows, fn, *dts):
	"""Property Setter rows by SQL, metas read again uncached (the only way both sides see an uncommitted
	row in the same transaction), fn, then rows removed and metas read again."""
	dts = dts or sorted({r["doc_type"] for r in rows})
	names = [f"q5c-ps{i}" for i in range(len(rows))]
	try:
		for i, r in enumerate(rows):
			ins("Property Setter", names[i], **{"creation": at5(i), "doctype_or_field": "DocField", "property_type": "Data", **r})
		for dt in dts:
			forget_form(dt)
			frappe.get_meta(dt, cached=False)
		return fn()
	finally:
		frappe.db.sql("delete from `tabProperty Setter` where name in %s", (names,))
		for dt in dts:
			forget_form(dt)
			frappe.get_meta(dt, cached=False)

def ps(dt, field, prop, value, ptype="Data", **kw):
	return {"doc_type": dt, "field_name": field, "property": prop, "value": value, "property_type": ptype, **kw}

def cold5c():
	"""Really cold for 5c: Redis and every process tier."""
	cold5b()
	forget_form()
	db, r = frappe.conf.db_name, rraw()
	for dt in DTS5C:
		forget(f"doctype_has_tags::{dt}")
		for k in list(r.scan_iter(f"{db}|masked_fields::{dt}::*")):
			forget(k.decode().split("|", 1)[1])
	forget("automatic_linking_email")
	forget_links()
	forget_hash("notification_config")
	forget_hash("_user_settings")

def with_conf(key, value, fn):
	"""A frappe.conf key for one case, put back after."""
	missing = object()
	old = frappe.conf.get(key, missing)
	frappe.conf[key] = value
	try:
		return fn()
	finally:
		if old is missing:
			frappe.conf.pop(key, None)
		else:
			frappe.conf[key] = old

def plain(x):
	return json.loads(frappe.as_json(x))

def response_of(fn):
	"""fn's result and all it left on a fresh response, with the documents serialised as the HTTP layer does."""
	saved = frappe.local.response
	frappe.local.response = frappe._dict({"docs": []})
	frappe.flags.pop("disable_traceback", None)
	try:
		r = out(fn)
		left = frappe.local.response
		return {"result": r, "keys": list(left), "response": {k: plain(v) for k, v in left.items() if k not in ("docs", "docinfo")},
			"docs": plain(left.get("docs")), "docinfo": info_view(left.get("docinfo")), "log": mlog(),
			"disable_traceback": bool(frappe.flags.get("disable_traceback"))}
	finally:
		frappe.local.response = saved

def info_view(info):
	"""docinfo with its own key order; user_info by user (stock fills it from a set, load.py:521-541)."""
	if not info:
		return info
	d = plain(info)
	d["user_info"] = sorted(d["user_info"].items())
	return [list(info), d]

def gd(dt, name, user="Administrator"):
	from frappe.desk.form.load import getdoc
	return as_user(user, lambda: response_of(lambda: getdoc(dt, name)))

def gi(dt, name, user="Administrator", doc=None):
	from frappe.desk.form.load import get_docinfo
	return as_user(user, lambda: response_of(lambda: get_docinfo(doc, dt, name)))

def bundle(dt, *keys, user="Administrator"):
	"""get_meta_bundle(dt): per DocType its name and the asset keys (or the chosen ones), kanban fields sorted."""
	from frappe.desk.form.load import get_meta_bundle
	def go():
		res = []
		for d in plain(get_meta_bundle(dt)):
			if isinstance(d.get("__kanban_column_fields"), list):
				d["__kanban_column_fields"].sort()
			res.append({"name": d.get("name"), **{k: v for k, v in d.items() if (k in keys if keys else k.startswith("__") or k == "masked_fields")}})
		return res
	return as_user(user, lambda: out(go))

def by_depth(result, depths):
	"""get_submitted_linked_docs' answer: exact between depths, sorted within one (the order inside a depth is a set's)."""
	docs = [(d["doctype"], d["name"], d["docstatus"]) for d in result["docs"]]
	groups, i = [], 0
	for n in depths:
		groups.append(sorted(docs[i:i + n]))
		i += n
	return [groups, docs[i:], result["count"], result["truncated"], type(result).__name__]

def bulk_links(n, order, prefix="q5c-b", depth_of=None):
	"""n submitted M5 Sub Link rows on one M5 Order in one INSERT."""
	rows = ", ".join(f"('{prefix}{i:04d}', '{at5(0)}', '{at5(0)}', 'Administrator', 'Administrator', 1, 0, '{prefix}{i:04d}', {frappe.db.escape(order)})" for i in range(n))
	frappe.db.sql(f"insert into `tabM5 Sub Link` (name, creation, modified, owner, modified_by, docstatus, idx, title, `order`) values {rows}")
	return [f"{prefix}{i:04d}" for i in range(n)]

def ds(*pairs):
	"""docstatus of (doctype, name) pairs, straight from the table."""
	return [[dt, n, (frappe.db.sql(f"select docstatus from `tab{dt}` where name=%s", n) or [[None]])[0][0]] for dt, n in pairs]

def pending():
	"""The queues a savepoint cannot restore (linked_with.py:716-727)."""
	return {"log": len(frappe.local.message_log), "before_commit": len(frappe.db.before_commit), "after_commit": len(frappe.db.after_commit),
		"before_rollback": len(frappe.db.before_rollback), "after_rollback": len(frappe.db.after_rollback),
		"realtime": len(getattr(frappe.local, "_realtime_log", None) or []), "saving": list(frappe.flags.currently_saving or [])}

def timeout_now():
	return float(frappe.db.sql("select @@session.max_statement_time")[0][0])

def events_on(fn):
	"""Run fn with qa_m5's event hook set to record [doctype, name, method]."""
	seen = []
	frappe.flags.qa5c_event = lambda doc, method: seen.append([doc.doctype, doc.name, method])
	try:
		return [out(fn), seen]
	finally:
		frappe.flags.pop("qa5c_event", None)

def deferred(fn):
	"""fn as inside a request whose after-response queue is held back. COMMITS: group C only.
	Returns [fn's response, callbacks waiting, rows before they run, rows after]."""
	from frappe.utils import CallbackManager
	from werkzeug.test import EnvironBuilder
	from werkzeug.wrappers import Request
	req = Request(EnvironBuilder(method="GET", path="/api/method/frappe.desk.form.load.getdoc").get_environ())
	req.after_response = CallbackManager()
	saved, frappe.local.request = getattr(frappe.local, "request", None), req
	try:
		r = response_of(fn)
		frappe.db.rollback()          # what sync_database does on a GET (app.py:441-455)
		waiting, before = len(req.after_response), viewed()
		req.after_response.run()
		return [r, waiting, before, viewed()]
	finally:
		frappe.local.request = saved

def forget_links():
	"""Which DocTypes a Dynamic Link points at is cached for 12 h, and rows added by raw SQL do not refresh it
	(frappe:model/dynamic_links.py:68-84). Without this the cancel check does not see tree5c's dynamic rows."""
	forget(f"dynamic_link_map::{SL}::ref_type")
	frappe.local.dynamic_link_map = None

def tree5c(exempt=False):
	"""q5c-o1 <- q5c-a, q5c-b (Link), q5c-s1 (child row) <- q5c-c (dynamic, on a), q5c-s2 (on s1) <- q5c-d (dynamic, on c).
	Not in the tree: q5c-e (draft), q5c-g (cancelled), q5c-x1 (exempt, only on request: it blocks the root), q5c-n1 (not submittable), q5c-am (amended_from)."""
	ins("M5 Order", "q5c-o1", title="q5c-o1", docstatus=1)
	for n, st, kw in (("a", 1, {"order": "q5c-o1"}), ("b", 1, {"order": "q5c-o1"}), ("c", 1, {"ref_type": SL, "ref_name": "q5c-a"}), ("d", 1, {"ref_type": SL, "ref_name": "q5c-c"}),
			("e", 0, {"order": "q5c-o1"}), ("g", 2, {"order": "q5c-o1"}), ("am", 1, {"amended_from": "q5c-a"}), ("z", 1, {})):
		ins(SL, f"q5c-{n}", title=f"q5c-{n}", docstatus=st, **kw)
	ins(FS, "q5c-s1", title="q5c-s1", docstatus=1)
	ins("M5 Form Submit Item", "q5c-s1-1", parent="q5c-s1", parenttype=FS, parentfield="rows", idx=1, item="i", order_ref="q5c-o1", docstatus=1)
	ins(FS, "q5c-s2", title="q5c-s2", docstatus=1, parent_submit="q5c-s1")
	if exempt:
		ins(FX, "q5c-x1", title="q5c-x1", docstatus=1, order="q5c-o1")
	ins("M5 Note", "q5c-n1", order="q5c-o1", note="q5c")
	forget_links()

ALL5C = [("M5 Order", "q5c-o1"), *((SL, f"q5c-{n}") for n in ("a", "b", "c", "d", "e", "g", "am", "z")), (FS, "q5c-s1"), (FS, "q5c-s2"), (FX, "q5c-x1")]

def linked(dt="M5 Order", name="q5c-o1", **kw):
	from frappe.desk.form.linked_with import get_submitted_linked_docs
	return get_submitted_linked_docs(dt, name, **kw)

def items5c(*names):
	return [{"doctype": FS if n.startswith("s") else FX if n.startswith("x") else SL, "name": f"q5c-{n}", "docstatus": 1} for n in names]

def cancel5c(docs, root=True, user="Administrator", ignore=None):
	"""cancel_all_linked_docs, then every docstatus, the log and the queues it left."""
	from frappe.desk.form.linked_with import cancel_all_linked_docs as f
	args = {"root_doctype": "M5 Order", "root_name": "q5c-o1"} if root else {}
	r = as_user(user, lambda: out(lambda: f(docs, ignore_doctypes_on_cancel_all=ignore, **args)))
	return [r, ds(*ALL5C), mlog()]

def second_conn():
	"""Another connection of the site's own database user. Its settings are never printed."""
	import pymysql
	c = frappe.conf
	return pymysql.connect(host=c.db_host, user=c.get("db_user") or c.db_name, password=c.db_password, database=c.db_name, autocommit=True,
		init_command="set session lock_wait_timeout=5")

def setting5c(field, value, fn):
	"""with_setting for a case that COMMITS: the old value is written back and committed."""
	old = frappe.db.sql("select value from tabSingles where doctype='System Settings' and field=%s", field)
	assert old, f"System Settings.{field} has no row, so the case would not reach the code"
	try:
		return with_setting(field, value, fn)
	finally:
		frappe.db.rollback()
		with_setting(field, old[0][0], frappe.db.commit)

FORM5C = (FD, FI, "M5 Form Multi")   # the fixture's rows (tools/perm_fixture.py) that a committed save of q5c-f1 writes

def _of5c(t):
	return f"from `tab{t}` where {'name' if t == FD else 'parent'} like 'q5c%'"

def form5c():
	return {t: frappe.db.sql(f"select * {_of5c(t)}", as_dict=True) for t in FORM5C}

def restore_form5c(saved):
	"""Put form5c()'s rows back and commit."""
	frappe.db.rollback()
	for t, rows in saved.items():
		frappe.db.sql(f"delete {_of5c(t)}")
		for row in rows:
			frappe.db.sql(f"insert into `tab{t}` ({', '.join(f'`{c}`' for c in row)}) values ({', '.join(['%s'] * len(row))})", tuple(row.values()))
	frappe.db.commit()

def changed5c():
	"""The fixture's form rows that are not as it wrote them: `modified` = `creation`, q5c-f1 saved by the clerk and the rest by Administrator."""
	left = {}
	for t, n in zip(FORM5C, (6, 2, 1)):
		rows = [list(r) for r in frappe.db.sql(f"select name, modified_by, modified = creation {_of5c(t)} order by name")]
		bad = [r for r in rows if r[1:] != [CLERK if r[0] == "q5c-f1" else "Administrator", 1]]
		if bad or len(rows) != n:
			left[t] = [len(rows), bad]
	return left

def bulk5c(user, *args, read=(FD, "subject"), setup=None, **kw):
	"""The bulk route's function, which commits per document: run it, roll back what it left open (as a failing
	request does), read what is committed, then restore. Returns [result, log, progress events, rows, docstatus, errors, jobs]."""
	from frappe.desk.doctype.bulk_update.bulk_update import submit_cancel_or_update_docs as f
	box, before = {}, all_jobs()
	saved = form5c()
	if setup:
		setup()
	frappe.db.commit()
	frappe.clear_messages()
	try:
		events = realtime(lambda: box.update(r=as_user(user, lambda: out(lambda: f(*args, **kw)))))
		log = mlog()
		frappe.db.rollback()
		rows = frappe.db.sql(f"select name, {', '.join(f'`{c}`' for c in read[1:])} from `tab{read[0]}` where name like 'q5c%' order by name")
		stat = frappe.db.sql("select name, docstatus from `tabM5 Form Submit` where name like 'q5c%' order by name")
		errors = frappe.db.sql("select method, substring_index(trim(trailing '\n' from error), '\n', -1) from `tabError Log` where method='Bulk action failed' order by creation")
		return [box["r"], log, events, rows, stat, errors, jobs_since(before)]
	finally:
		restore_form5c(saved)
		wipe5c(before)

def drafts5c(*names, docstatus=0, **kw):
	return lambda: [ins(FS, n, title=n, docstatus=docstatus, amount=1, **kw) for n in names]

def viewed(like="q5c%"):
	return [frappe.db.sql("select reference_doctype, reference_name, viewed_by, owner from `tabView Log` where reference_name like %s order by creation, name", like),
		frappe.db.sql("select name, _seen from `tabM5 Form Doc` where name like %s and _seen is not null order by name", like),
		frappe.db.sql("select method from `tabError Log` where method like 'Error executing commit%%' or method='Bulk action failed' order by creation")]

def jobs_since(before, queues=("default", "short", "long")):
	return sorted((jobview(j) for q in queues for j in queue_ids(q) if j not in before), key=repr)

def all_jobs():
	return {j for q in ("default", "short", "long") for j in queue_ids(q)}

def committed5c(fn):
	"""Group C: run fn, commit, return [result, jobs pushed, realtime messages]; drop the jobs and wipe the rows."""
	before, box = all_jobs(), {}
	def run():
		box["r"] = out(fn)
		frappe.db.commit()
	try:
		msgs = realtime(run)
		return [box.get("r"), jobs_since(before), msgs]
	finally:
		wipe5c(before)

TRAIL5C = (("View Log", "reference_name like 'q5c%'"), ("Comment", "reference_name like 'q5c%'"), ("Version", "docname like 'q5c%'"),
	("Submission Queue", "ref_docname like 'q5c%'"), ("Notification Log", "subject like '%linked documents%'"),
	("Error Log", "method='Bulk action failed' or method like 'Error executing commit%'"), ("M5 Sub Link", "name like 'q5c%'"),
	("M5 Form Submit", "name like 'q5c%'"), ("M5 Form Submit Item", "parent like 'q5c%'"), ("M5 Order Item", "parent like 'q5c%'"), ("M5 Note", "name like 'q5c%'"), ("M5 Form Exempt", "name like 'q5c%'"), ("M5 Order", "name like 'q5c%'"), ("Client Script", "name like 'q5c%'"))

def trail5c():
	t = {dt: frappe.db.sql(f"select name from `tab{dt}` where {where}", pluck=True) for dt, where in TRAIL5C}
	t["seen"] = frappe.db.sql("select name from `tabM5 Form Doc` where _seen is not null", pluck=True)
	return t

def assert_clean5c():
	left = {k: v for k, v in trail5c().items() if v} | changed5c()
	assert not left, f"5c rows left from an earlier run: {left}"
	for q in ("default", "short", "long"):
		assert not rq_workers_on(q), f"an rq worker listens on {q}"

def wipe5c(jobs_before=()):
	import redis
	from rq.job import Job
	from frappe.utils import file_lock
	frappe.db.rollback()
	for n in ("q5c-s1", "q5c-s2", "q5c-s3"):   # queue_submission locks the document with a file
		file_lock.delete_lock(hashlib.sha224(f"{FS}:{n}".encode()).hexdigest())
	c = redis.Redis.from_url(frappe.conf.redis_queue)
	for q in ("default", "short", "long"):
		for j in [j for j in queue_ids(q) if j not in jobs_before]:
			c.lrem(f"rq:queue:{frappe.get_conf().get('bench_id')}:{q}", 0, j)
			Job.fetch(j, connection=c).delete()
	for dt, where in TRAIL5C:
		frappe.db.sql(f"delete from `tab{dt}` where {where}")
	frappe.db.sql("update `tabM5 Form Doc` set _seen=null, modified=creation where name like 'q5c%'")
	frappe.db.commit()
	cold5c()
