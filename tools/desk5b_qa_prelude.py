# QA's batch 5b harness helpers (internal/qa5b-cases.md section 0.3 in Rbench), verbatim; exec'd as part
# of tools/desk5b_corpus.py's PRELUDE, after desk5a's helpers.
OTHER, FOLLOW, OFF, DISABLED = "m5-other@example.com", "m5-follow@example.com", "m5-off@example.com", "m5-disabled@example.com"
WEB, NOMENTION, CLERK2 = "m5-web@example.com", "m5-nomention@example.com", "m5-clerk2@example.com"
AD, AS, PLAIN = "M5 Assign Doc", "M5 Assign Single", "M5 Plain Doc"
USERS5B = ["Administrator", "Guest", CLERK, OTHER, FOLLOW, OFF, DISABLED, WEB, NOMENTION, CLERK2]

def mention(user, label=None, group=False):
	g = ' data-is-group="true"' if group else ""
	return f'<span class="mention" data-id="{user}" data-value="{label or user}"{g}>@{label or user}</span>'

def drows(name, dt=AD):
	"""Everything 5b writes about one reference, random names left out, ordered."""
	q = lambda sql, *a: frappe.db.sql(sql, a, as_dict=True)
	todos = q("select name from tabToDo where reference_type=%s and reference_name=%s", dt, name)
	tn = [t.name for t in todos] or [""]
	return {
	 "todo": q("select allocated_to, assigned_by, status, description, priority, `date`=curdate() as today,"
	           " assignment_rule, owner from tabToDo where reference_type=%s and reference_name=%s order by creation, allocated_to", dt, name),
	 "comment": q("select comment_type, comment_email, comment_by, content, owner from tabComment"
	              " where reference_doctype=%s and reference_name=%s order by creation, comment_type, content", dt, name),
	 "ref": q(f"select _assign, _user_tags, _liked_by, _comments, modified > '2026-01-02' as moved"
	          f"{', assigned_to' if dt == AD else ''} from `tab{dt}` where name=%s", name) if dt != AS else
	        q("select field, value from tabSingles where doctype=%s and field in ('_assign','_liked_by') order by field", dt),
	 "share": q("select user, everyone, `read`, `write`, `share`, submit, owner from tabDocShare"
	            " where share_doctype=%s and share_name=%s order by user", dt, name),
	 "follow": q("select user, ref_doctype, owner from `tabDocument Follow` where ref_doctype=%s and ref_docname=%s order by user", dt, name),
	 "tag_link": q("select tag, title, owner from `tabTag Link` where document_type=%s and document_name=%s order by tag", dt, name),
	 "version": q("select ref_doctype, docname=%s as on_ref, data from tabVersion where docname=%s or docname in %s order by creation, ref_doctype", name, name, tn),
	 "nlog": q("select for_user, from_user, type, subject, title, document_type, document_name, email_content, description,"
	           " `read`, app, link, source_doctype from `tabNotification Log` where document_name=%s order by for_user, type", name),
	 "file": q("select is_private, attached_to_doctype, attached_to_field, content_hash, file_size, file_url like '/private/files/%%' as priv"
	           " from tabFile where attached_to_doctype=%s and attached_to_name=%s order by creation", dt, name),
	 "deleted": q("select deleted_doctype from `tabDeleted Document` where data like %s order by creation", f'%"{name}"%'),
	 "email_queue": q("select count(*) n from `tabEmail Queue` where reference_name=%s or message like %s", name, f"%{name}%"),
	}

def trace5b(fn):
	frappe.flags.qa5b_calls = []
	try:
		return [out(fn), frappe.flags.qa5b_calls]
	finally:
		frappe.flags.pop("qa5b_calls", None)

def at_path(path, fn, form=None, method="POST"):
	"""As desk5a's inreq, but with a chosen request path (is_endpoint_call reads it, assign_to.py:63-69)."""
	from werkzeug.test import EnvironBuilder
	from werkzeug.wrappers import Request
	saved = frappe.local.form_dict
	frappe.local.request = Request(EnvironBuilder(method=method, path=path).get_environ())
	frappe.local.form_dict = frappe._dict(form or {})
	try:
		return out(fn)
	finally:
		frappe.local.request = None
		frappe.local.form_dict = saved

def route(method, form, user="Administrator"):
	"""A whitelisted call the way the handler makes it: request path /api/method/<method>,
	form_dict = form (string values as the browser sends them), frappe.call(**form_dict),
	argument types validated. Returns [result, form_dict after the call, message log]."""
	def run():
		return frappe.call(method, **frappe.local.form_dict)
	def go():
		r = at_path(f"/api/method/{method}", run, form)
		return [r, mlog()]
	return as_user(user, go)

def with_setting(field, value, fn):
	"""A System Settings value for one case. The SQL is rolled back by the worker, but the
	cached copies are not, so they are dropped before and after."""
	def drop():
		forget_hash("document_cache::System Settings::System Settings")
		# Stock's own delete, which drops this process's copy at once. After a raw UNLINK that copy goes when the
		# invalidation thread runs (frappe:frappe/utils/redis_wrapper.py:501-502): too late on a busy machine.
		forget("document_cache::System Settings::System Settings")
		frappe.local.system_settings = None
	frappe.db.sql("update tabSingles set value=%s where doctype='System Settings' and field=%s", (value, field))
	drop()
	try:
		return fn()
	finally:
		drop()

def cold5b():
	"""Really cold for 5b: Redis keys and every process tier these paths read."""
	db = frappe.conf.db_name
	r = rraw()
	forget_hash("notification_config")
	for dt in ("ToDo", "Comment", "Tag", "Tag Link", "Notification Log", "DocShare", "Document Follow", "Version", "File", AD):
		forget(f"flow_doctype_triggers::{dt}")
		forget(f"assignment_rule_map::{dt}")
	forget(f"doctype_has_tags::{AD}")
	for u in USERS5B:
		r.hdel(f"{db}|user_permissions", u)
		r.hdel(f"{db}|roles", u)
		r.unlink(f"{db}|document_cache::User::{u}", f"{db}|document_cache::Notification Settings::{u}")
	frappe.local.fullnames = {}                         # get_fullname (frappe:frappe/utils/__init__.py:62-77)
	frappe.local.user_perms = None
	frappe.local.system_settings = None
	if getattr(frappe.local, "request_cache", None) is not None:
		frappe.local.request_cache.clear()

def queue_ids(q="default"):
	import redis
	c = redis.Redis.from_url(frappe.conf.redis_queue)
	return [x.decode() for x in c.lrange(f"rq:queue:{frappe.get_conf().get('bench_id')}:{q}", 0, -1)]

def jobview(jid):
	"""A queued job as a stock worker would see it: rq fields, kwargs, and the pickle's class
	references (GLOBAL / STACK_GLOBAL), so a frappe._dict that is not stock's class shows up."""
	import pickletools, zlib, redis
	from rq.job import Job
	c = redis.Redis.from_url(frappe.conf.redis_queue)
	job = Job.fetch(jid, connection=c)
	raw = zlib.decompress(c.hget(f"rq:job:{jid}", "data"))
	names, strs = set(), []
	for op, arg, _ in pickletools.genops(raw):
		if op.name in ("SHORT_BINUNICODE", "BINUNICODE", "UNICODE"):
			strs.append(arg)
		if op.name == "GLOBAL":
			names.add(arg.replace(" ", "."))
		if op.name == "STACK_GLOBAL" and len(strs) >= 2:
			names.add(f"{strs[-2]}.{strs[-1]}")
	kw = dict(job.kwargs)
	inner = dict(kw.pop("kwargs", {}))
	doc = inner.get("doc")
	inner["doc"] = [f"{type(doc).__module__}.{type(doc).__qualname__}", sorted((doc or {}).items())]
	inner["users"] = sorted(map(str, inner.get("users") or []))
	kw["site"] = "<site>" if kw.get("site") == frappe.local.site else kw.get("site")
	return {"func_name": job.func_name, "origin": job.origin.split(":")[-1], "timeout": job.timeout,
		"result_ttl": job.result_ttl, "failure_ttl": job.failure_ttl, "on_failure": job._failure_callback_name,
		"kwargs": kw, "inner": inner, "globals": sorted(names), "id_shape": jid.split("||")[0] == frappe.local.site}

def committed5b(fn):
	"""Group C: run fn, commit, and return [result, the jobs the commit pushed, the realtime
	messages it published, drows]. Then drop the jobs and wipe the rows (finally). SETUP asserts
	that no rq worker listens on `default` (rq:workers:<bench>), so no job is drained before it is read."""
	before = set(queue_ids())
	box = {}
	def run():
		box["r"] = out(fn)
		frappe.db.commit()
	try:
		msgs = realtime(run)
		new = [j for j in queue_ids() if j not in before]
		jobs = [jobview(j) for j in new]
		return [box.get("r"), sorted(jobs, key=repr), msgs]
	finally:
		drop_jobs([j for j in queue_ids() if j not in before])
		wipe5b()

def drop_jobs(ids):
	import redis
	from rq.job import Job
	c = redis.Redis.from_url(frappe.conf.redis_queue)
	for j in ids:
		c.lrem(f"rq:queue:{frappe.get_conf().get('bench_id')}:default", 0, j)
		Job.fetch(j, connection=c).delete()

def trail5b():
	"""Rows any 5b case may leave once committed; every committed SETUP asserts this is empty."""
	s = lambda sql: frappe.db.sql(sql, pluck=True)
	return {
	 "todo": s("select name from tabToDo where reference_name like 'q5b-%' or reference_type in ('M5 Assign Single')"),
	 "comment": s("select name from tabComment where reference_name like 'q5b-%' or reference_doctype='M5 Assign Single'"),
	 "tag": s("select name from tabTag where name like 'q5b%' or name like 'Q5B%'"),
	 "tag_link": s("select name from `tabTag Link` where document_name like 'q5b-%'"),
	 "nlog": s("select name from `tabNotification Log` where document_name like 'q5b-%' or subject like '%q5b%'"),
	 "share": s("select name from tabDocShare where share_name like 'q5b-%'"),
	 "follow": s("select name from `tabDocument Follow` where ref_docname like 'q5b-%'"),
	 "file": s("select name from tabFile where attached_to_name like 'q5b-%'"),
	 "deleted": s("select name from `tabDeleted Document` where data like '%q5b-%'"),
	 "email": s("select name from `tabEmail Queue` where message like '%q5b-%'"),
	 "ref": s("select name from `tabM5 Assign Doc` where coalesce(_assign,'') not in ('', '[]') or coalesce(_user_tags,'')!=''"
	          " or coalesce(_liked_by,'') not in ('', '[]') or assigned_to is not null"),
	 "seen": s("select name from `tabNotification Settings` where seen=0 and name in ('m5-other@example.com','m5-follow@example.com')"),
	}

def assert_clean5b():
	left = {k: v for k, v in trail5b().items() if v}
	assert not left, f"5b rows left from an earlier run: {left}"   # a built-in in test code: harness error

def wipe5b():
	"""Undo a committed case: rows, reference columns, files on disk, Redis keys. Then commit."""
	import os
	for f in frappe.db.sql("select file_url from tabFile where attached_to_name like 'q5b-%'", pluck=True):
		p = frappe.utils.get_files_path(f.rsplit("/", 1)[-1].split("?")[0], is_private=f.startswith("/private"))
		if os.path.exists(p):
			os.remove(p)
	t = trail5b()
	for dt, key in (("ToDo", "todo"), ("Comment", "comment"), ("Tag", "tag"), ("Tag Link", "tag_link"),
			("Notification Log", "nlog"), ("DocShare", "share"), ("Document Follow", "follow"), ("File", "file"),
			("Deleted Document", "deleted"), ("Email Queue", "email")):
		if t[key]:
			# Sorted (a change to QA's draft): trail5b's reads have no ORDER BY, so each site's row
			# order made the IN list differ.
			frappe.db.sql(f"delete from `tab{dt}` where name in %s", (sorted(t[key]),))
	frappe.db.sql("delete from tabVersion where docname like 'q5b-%' or ref_doctype='ToDo'")
	frappe.db.sql("update `tabM5 Assign Doc` set _assign=null, _user_tags=null, _liked_by=null, _comments=null, assigned_to=null")
	frappe.db.sql("delete from tabSingles where doctype='M5 Assign Single' and field in ('_assign','_liked_by')")
	frappe.db.sql("update `tabNotification Settings` set seen=1 where name in %s", (USERS5B,))
	frappe.db.commit()
	cold5b()
