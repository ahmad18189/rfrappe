import datetime, decimal, gzip, os
from frappe.desk import query_report as qr
PD, OD, PR, SD = "M5 Perm Doc", "M5 Owner Doc", "M5 Perm Ref", "M5 Search Doc"
XRV = "frappe.desk.reportview.export_query"
XQR = "frappe.desk.query_report.export_query"

def col5d(fieldname, fieldtype="Data", options=None, **kw):
	d = {"fieldname": fieldname, "label": fieldname.replace("_", " ").title(), "fieldtype": fieldtype}
	if options:
		d["options"] = options
	return {**d, **kw}

CUSTOM_COLS = [col5d("name", "Link", PD), col5d("amount", "Int"), col5d("gone", "Data"),
	{**col5d("email_addr"), "doctype": PD, "link_field": {"fieldname": "name", "names": {}}, "insert_after_index": 1, "custom": 1}]
QUERY = "select name as `Name:Link/M5 Perm Doc:120`, ref as `Ref:Link/M5 Perm Ref`, amount as `Amount:Int`, phone from `tabM5 Perm Doc` where name in ('d-a', 'd-b', 'd-c', 'd-empty') order by name"

# name: (values, roles, filters, columns). Child rows are named <report>-<table>-<idx>.
REPORTS = {
	"Q5D Script": ({"is_standard": "Yes", "report_type": "Script Report"}, (), (), ()),
	"Q5D Total": ({"is_standard": "Yes", "report_type": "Script Report", "add_total_row": 1}, (), (), ()),
	"Q5D Styled": ({"is_standard": "Yes", "report_type": "Script Report"}, (), (), ()),
	"Q5D Prepared": ({"is_standard": "Yes", "report_type": "Script Report", "prepared_report": 1}, (), (), ()),
	"Q5D Nofile": ({"is_standard": "Yes", "report_type": "Script Report"}, (), (), ()),
	"Q5D Query": ({"report_type": "Query Report", "query": QUERY}, (), (), ()),
	"Q5D Query Cols": ({"report_type": "Query Report", "add_total_row": 1,
		"query": "select name, ref, amount from `tabM5 Perm Doc` where amount >= %(least)s and name like 'd-%%' order by name"}, (),
		(("least", "Int", None), ("ref", "Link", PR)), (("name", "Link", PD, 120), ("ref", "Link", PR, 0), ("amount", "Int", None, 80))),
	"Q5D Noquery": ({"report_type": "Query Report"}, (), (), ()),
	"Q5D Stored": ({"report_type": "Script Report", "report_script": "data = [['Name:Data', 'Amount:Int'], [['a', 1], ['b', filters.get('n')]]]"}, (), (), ()),
	"Q5D Stored Result": ({"report_type": "Script Report", "report_script": "result = [{'name': 'a', 'amount': 1}]"}, (), (), (("name", "Data", None, 0), ("amount", "Int", None, 0))),
	"Q5D Builder": ({"report_type": "Report Builder", "json": '{"fields": [["name", "M5 Perm Doc"], ["amount", "M5 Perm Doc"]], "filters": [["M5 Perm Doc", "amount", ">", 15]], "sort_by": "M5 Perm Doc.name", "sort_order": "asc", "add_totals_row": 1}'}, (), (), ()),
	"Q5D Custom": ({"report_type": "Custom Report", "reference_report": "Q5D Script", "json": json.dumps({"columns": CUSTOM_COLS, "filters": {"note": "saved"}})}, (), (), ()),
	"Q5D Custom Chain": ({"report_type": "Custom Report", "reference_report": "Q5D Custom", "json": json.dumps({"columns": [col5d("ref", "Link", PR)]})}, (), (), ()),
	"Q5D Custom Bare": ({"report_type": "Custom Report", "reference_report": "Q5D Script"}, (), (), ()),
	"Q5D Custom Prepared": ({"report_type": "Custom Report", "reference_report": "Q5D Script", "prepared_report": 1}, (), (), ()),
	"Q5D Custom Gone": ({"report_type": "Custom Report", "reference_report": "Q5D Missing"}, (), (), ()),
	"Q5D Loop A": ({"report_type": "Custom Report", "reference_report": "Q5D Loop B"}, (), (), ()),
	"Q5D Loop B": ({"report_type": "Custom Report", "reference_report": "Q5D Loop A"}, (), (), ()),
	"Q5D Disabled": ({"report_type": "Query Report", "query": QUERY, "disabled": 1}, (), (), ()),
	"Q5D Custom Of Disabled": ({"report_type": "Custom Report", "reference_report": "Q5D Disabled"}, (), (), ()),
	"Q5D Custom Disabled": ({"report_type": "Custom Report", "reference_report": "Q5D Query", "disabled": 1}, (), (), ()),
	"Q5D Role SM": ({"report_type": "Query Report", "query": QUERY}, ("System Manager",), (), ()),
	"Q5D Role Clerk": ({"report_type": "Query Report", "query": QUERY}, ("M5 Clerk",), (), ()),
	"Q5D Role Opened": ({"report_type": "Query Report", "query": QUERY}, ("System Manager",), (), ()),
	"Q5D Role Shut": ({"report_type": "Query Report", "query": QUERY}, ("M5 Clerk",), (), ()),
	"Q5D Role Empty": ({"report_type": "Query Report", "query": QUERY}, ("System Manager",), (), ()),
	"Q5D Custom Of SM": ({"report_type": "Custom Report", "reference_report": "Q5D Role SM"}, ("M5 Clerk",), (), ()),
	"Q5D Custom SM": ({"report_type": "Custom Report", "reference_report": "Q5D Query"}, ("System Manager",), (), ()),
	"Q5D Owner": ({"report_type": "Query Report", "ref_doctype": OD, "query": "select name as `Name:Link/M5 Owner Doc`, amount, owner from `tabM5 Owner Doc` order by name"}, (), (), ()),
	# a Custom Report that names another DocType than its reference
	"Q5D Custom Other": ({"report_type": "Custom Report", "ref_doctype": PR, "reference_report": "Q5D Query"}, (), (), ()),
}
# Custom Role: report -> roles
CUSTOM_ROLES = {"Q5D Role Opened": ("M5 Clerk",), "Q5D Role Shut": ("System Manager",), "Q5D Role Empty": ()}

def report_rows5d():
	"""(doctype, name, values) of every report. tools/p3-serve's seed uses the same list."""
	for name, (values, roles, filters, columns) in REPORTS.items():
		yield "Report", name, {"report_name": name, "ref_doctype": PD, "module": "QA M5", "is_standard": "No", **values}
		up = {"parent": name, "parenttype": "Report"}
		for i, role in enumerate(roles, 1):
			yield "Has Role", f"{name}-roles-{i}", {**up, "parentfield": "roles", "idx": i, "role": role}
		for i, (f, t, o) in enumerate(filters, 1):
			yield "Report Filter", f"{name}-filters-{i}", {**up, "parentfield": "filters", "idx": i, "fieldname": f, "label": f.title(), "fieldtype": t, "options": o}
		for i, (f, t, o, w) in enumerate(columns, 1):
			yield "Report Column", f"{name}-columns-{i}", {**up, "parentfield": "columns", "idx": i, "fieldname": f, "label": f.title(), "fieldtype": t, "options": o, "width": w}
	for name, roles in CUSTOM_ROLES.items():
		yield "Custom Role", f"q5d-cr-{name}", {"report": name, "ref_doctype": PD}
		for i, role in enumerate(roles, 1):
			yield "Has Role", f"q5d-cr-{name}-{i}", {"parent": f"q5d-cr-{name}", "parenttype": "Custom Role", "parentfield": "roles", "idx": i, "role": role}

def seed5d():
	"""Every report, in the case's own transaction, and none of its cached copies from the case before."""
	drop5d()
	for dt, name, values in report_rows5d():
		ins(dt, name, **values)

def drop5d():
	"""The keys and files a case can leave: reports are rolled back, their cached copies are not."""
	r, db = rraw(), frappe.conf.db_name
	for k in list(r.scan_iter(f"{db}|document_cache::Report::Q5D*")):
		forget_hash(k.decode().split("|", 1)[1])
		forget(k.decode().split("|", 1)[1])
	for f in r.hkeys(f"{db}|report_execution_time"):
		if f.startswith(b"Q5D"):
			r.hdel(f"{db}|report_execution_time", f)
	r.unlink(f"{db}|has_role:Report")
	folder = frappe.get_site_path("private", "files")
	for n in os.listdir(folder):
		if n.startswith("q5d-"):
			os.remove(os.path.join(folder, n))

def cold5d():
	"""Really cold for 5d: the keys of 5c, and what a report reads."""
	cold5c()
	drop5d()

def report5d(name, **values):
	"""Other values on a seeded report, by SQL."""
	frappe.db.sql(f"update tabReport set {', '.join(f'`{k}`=%s' for k in values)} where name=%s", (*values.values(), name))

def with_perm(changes, fn):
	"""DocPerm flags set by SQL for one case, {(DocType, role): {flag: value}}: metas read again uncached (the only
	way both sides see an uncommitted row in the same transaction), fn, then everything put back and read again."""
	dts, saved = sorted({dt for dt, _ in changes}), []
	def write(flags, dt, role):
		frappe.db.sql(f"update tabDocPerm set {', '.join(f'`{k}`=%s' for k in flags)} where parent=%s and role=%s and permlevel=0", (*flags.values(), dt, role))
	def again():
		for dt in dts:
			frappe.get_meta(dt, cached=False)
		frappe.local.role_permissions = {}
		frappe.local.request_cache.clear()   # has_unrestricted_read_access keeps its answer for the request
	try:
		for (dt, role), flags in changes.items():
			old = frappe.db.sql(f"select {', '.join(f'`{k}`' for k in flags)} from tabDocPerm where parent=%s and role=%s and permlevel=0", (dt, role), as_dict=True)
			assert len(old) == 1, f"{role} has {len(old)} rows on {dt}"
			saved.append((dict(old[0]), dt, role))
			write(flags, dt, role)
		again()
		return fn()
	finally:
		for old in saved:
			write(*old)
		again()

def with_role5d(user, role, fn):
	"""fn while `user` also has `role`, with no trace in the shared role caches."""
	def again():
		frappe.cache.hdel("roles", user)
		frappe.local.role_permissions = {}
		for k in list(rraw().scan_iter(f"{frappe.conf.db_name}|user:{user}:has_role:*")):
			rraw().unlink(k)
	ins("Has Role", "q5d-extra-role", parent=user, parenttype="User", parentfield="roles", idx=99, role=role)
	again()
	try:
		return fn()
	finally:
		frappe.db.sql("delete from `tabHas Role` where name='q5d-extra-role'")
		again()

EXPORT = {(PD, "M5 Clerk"): {"export": 1}}   # the clerk may export M5 Perm Doc, for one case

def errs5d(before=None):
	"""Error Log rows (a MyISAM table: a rollback keeps them). Without `before` their names; with it the new ones'
	title and last line, and they are deleted."""
	if before is None:
		return set(frappe.db.sql("select name from `tabError Log`", pluck=True))
	new = [e for e in frappe.db.sql("select name, method, error, reference_doctype, reference_name from `tabError Log` order by creation, name", as_dict=True) if e.name not in before]
	if new:
		frappe.db.sql("delete from `tabError Log` where name in %s", ([e.name for e in new],))
	return [[e.method, (e.error or "").strip().splitlines()[-1:], e.reference_doctype, e.reference_name] for e in new]

def show5d(v):
	"""An answer as it is compared: a document as its fields, the run's time as its type and sign."""
	if isinstance(v, frappe.model.document.Document):
		return {"doctype": v.doctype, **{k: v.get(k) for k in ("name", "owner", "report_name", "status", "filters", "error_message")}}
	if isinstance(v, dict):
		v = {k: show5d(x) if k == "doc" else x for k, x in v.items()}
		if "execution_time" in v:
			v["execution_time"] = [type(v["execution_time"]).__name__, v["execution_time"] > 0]
	return v

def left5d(fn):
	"""[fn's answer or error, the response fields it left, the message log, the new Error Log rows]."""
	before = errs5d()
	saved, frappe.local.response = frappe.local.response, frappe._dict(docs=[])
	frappe.local.message_log = []
	try:
		r = show5d(out(fn)[0])
		return [r, {k: v for k, v in frappe.local.response.items() if k != "docs"}, mlog(), errs5d(before)]
	finally:
		frappe.local.response = saved
		frappe.local.message_log = []

def rp(report, filters=None, user="Administrator", **kw):
	"""query_report.run as `user`, and all it left."""
	return as_user(user, lambda: left5d(lambda: qr.run(report, filters, **kw)))

def says(answer, report="Q5D Script", filters=None, user="Administrator", **kw):
	"""The same, with the script answering `answer` (a value, or a function of the filters)."""
	frappe.flags.q5d = answer
	try:
		return rp(report, filters, user, **kw)
	finally:
		frappe.flags.pop("q5d", None)

def rd(name, user="Administrator"):
	"""get_report_doc as `user`: [class, name, type, what it puts on the document], or the error; the message log; new Error Log rows."""
	def view():
		d = qr.get_report_doc(name)
		return [type(d).__name__, d.name, d.report_type, *(d.get(k) for k in ("custom_report", "is_custom_report", "custom_columns", "custom_filters", "prepared_report", "disabled"))]
	r = as_user(user, lambda: left5d(view))
	return [r[0], r[2], r[3]]

def table(r):
	"""Only the columns' fieldnames and the rows of rp's result, or its error."""
	r = r[0]
	return [[c.get("fieldname") for c in r["columns"]], r["result"]] if isinstance(r, dict) else r

def times5d():
	"""The execution-time hash as Redis has it: [report, pickled type, positive]."""
	h = rraw().hgetall(f"{frappe.conf.db_name}|report_execution_time")
	return sorted([f.decode(), type(pickle.loads(v)).__name__, pickle.loads(v) > 0] for f, v in h.items() if f.startswith(b"Q5D"))

def prep5d(name, report, data=None, owner="Administrator", filters="{}", status="Completed", i=0, raw=None, ext=".json.gz", **kw):
	"""A Prepared Report row by hand, with its result file on disk (removed by drop5d) when data or raw is given."""
	ins("Prepared Report", name, creation=at5(i), owner=owner, report_name=report, status=status, filters=filters, **kw)
	if data is not None or raw is not None:
		body = raw if raw is not None else gzip.compress(json.dumps(data, separators=(",", ":")).encode(), mtime=0)
		with open(frappe.get_site_path("private", "files", f"{name}{ext}"), "wb") as f:
			f.write(body)
		ins("File", f"{name}-file", file_name=f"{name}{ext}", file_url=f"/private/files/{name}{ext}", is_private=1, file_size=len(body),
			attached_to_doctype="Prepared Report", attached_to_name=name, folder="Home/Attachments")
	return name

RESULT = {"result": [{"name": "d-a", "amount": 1}], "columns": [{"fieldname": "name", "label": "Name", "fieldtype": "Link", "options": PD}, {"fieldname": "amount", "label": "Amount", "fieldtype": "Int"}], "message": "stored"}

def fd(dt, columns, data, user=CLERK, session=None):
	"""get_filtered_data for `user`, called by `session` (the same user unless given)."""
	return as_user(session or user, lambda: out(lambda: qr.get_filtered_data(dt, columns, data, user))[0])

def pr(name, filters=None, user="Administrator", report="Q5D Prepared", **kw):
	"""run with a stored result asked by name (or none): the answer without the document's own fields repeated."""
	f = dict(filters or {})
	if name:
		f["prepared_report_name"] = name
	return rp(report, f, user, **kw)

def short(r):
	"""Of a prepared answer: [the document's name, its first row or the error, columns' labels, flags], or the error with its log."""
	a = r[0]
	if not isinstance(a, dict):
		return [a, [m.get("message") for m in r[2]], r[3]]
	rows = a.get("result")
	return [a["doc"] and a["doc"]["name"], rows[0] if rows else rows, a.get("error"), [c.get("label") if isinstance(c, dict) else c for c in a.get("columns") or []],
		sorted(a), a.get("add_total_row"), r[1], [m.get("message") for m in r[2]], r[3]]

def xlsx5d(content):
	"""An .xlsx as its cells: [value, type, number format, then only what is not the default: bold, italic, underline, colour,
	fill, alignment, indent, wrap, border]; widths; sheet name; frozen panes."""
	import io
	from openpyxl import load_workbook
	ws = load_workbook(io.BytesIO(content)).active
	def rgb(c):
		return c.rgb if c is not None and c.type == "rgb" else None
	def cell(c):
		more = {"b": c.font.b, "i": c.font.i, "u": c.font.u, "color": rgb(c.font.color), "fill": rgb(c.fill.fgColor) if c.fill.fill_type else None,
			"h": c.alignment.horizontal, "v": c.alignment.vertical, "indent": int(c.alignment.indent or 0), "wrap": c.alignment.wrap_text,
			"top": c.border.top.style if c.border.top else None, "bottom": c.border.bottom.style if c.border.bottom else None}
		more = {k: v for k, v in more.items() if v}
		return [c.value, c.data_type, c.number_format, *([more] if more else [])]
	return {"sheet": ws.title, "size": ws.dimensions, "frozen": ws.freeze_panes, "rows": [[cell(c) for c in row] for row in ws.iter_rows()],
		"widths": sorted((k, round(d.width, 4)) for k, d in ws.column_dimensions.items() if d.customWidth)}

def file5d(r):
	"""The response of an export, its file readable: CSV as the exact text, XLSX as cells."""
	r = dict(r)
	c = r.get("filecontent")
	if isinstance(c, bytes):
		r["filecontent"] = xlsx5d(c) if c[:2] == b"PK" else c.decode("utf-8")
		r["bytes"] = type(c).__name__
	return r

ACCESS5D = "insert_queue_for_Access Log"

def queued_access(fn):
	"""fn's result, and what it pushed on the deferred insert queue of Access Log (decoded, then taken off again)."""
	r, key = rraw(), f"{frappe.conf.db_name}|{ACCESS5D}"
	n = r.llen(key)
	try:
		v = fn()
	finally:
		new = [json.loads(x) for x in r.lrange(key, n, -1)]
		for x in range(len(new)):
			r.rpop(key)
	drop = ("name", "creation", "modified", "timestamp")
	return [v, [{k: x for k, x in d.items() if k not in drop and x is not None} | {"timestamps": sorted(k for k in drop if d.get(k))} for d in (y[0] if isinstance(y, list) else y for y in new)]]

def job5d(jid):
	"""A queued export as the worker gets it: rq's fields, the arguments with their classes, the pickle's class references."""
	import pickletools, redis, zlib
	from rq.job import Job
	c = redis.Redis.from_url(frappe.conf.redis_queue)
	job = Job.fetch(jid, connection=c)
	names, strs = set(), []
	for op, arg, _ in pickletools.genops(zlib.decompress(c.hget(f"rq:job:{jid}", "data"))):
		if op.name in ("SHORT_BINUNICODE", "BINUNICODE", "UNICODE"):
			strs.append(arg)
		if op.name == "GLOBAL":
			names.add(arg.replace(" ", "."))
		if op.name == "STACK_GLOBAL":
			names.add(".".join(strs[-2:]))
	kw = dict(job.kwargs)
	inner = {k: [f"{type(v).__module__}.{type(v).__qualname__}", dict(v) if isinstance(v, dict) else v] for k, v in dict(kw.pop("kwargs", {})).items()}
	kw["site"] = "<site>" if kw.get("site") == frappe.local.site else kw.get("site")
	return {"func": job.func_name, "queue": job.origin.split(":")[-1], "timeout": job.timeout, "kwargs": kw, "inner": inner, "globals": sorted(names)}

def xp(form, user="Administrator", method=XQR):
	"""An export as the handler makes it: only form_dict. [error or None, the response with its file, message log, new Error
	Log rows, Access Log entries queued, jobs pushed, form_dict's keys after]. The jobs are taken off the queue again."""
	import redis
	from rq.job import Job
	assert not rq_workers_on("long"), "an rq worker listens on long"
	before, left = set(queue_ids("long")), []
	def go():
		frappe.local.form_dict = frappe._dict(form)   # after set_user, which empties it
		try:
			return left5d(lambda: frappe.get_attr(method)())
		finally:
			left.extend(sorted(frappe.local.form_dict))
	try:
		(r, resp, log, errors), access = queued_access(lambda: as_user(user, go))
		return [r, file5d(resp), log, errors, access, [job5d(j) for j in queue_ids("long") if j not in before], left]
	finally:
		c = redis.Redis.from_url(frappe.conf.redis_queue)
		for j in [j for j in queue_ids("long") if j not in before]:
			c.lrem(f"rq:queue:{frappe.get_conf().get('bench_id')}:long", 0, j)
			Job.fetch(j, connection=c).delete()

def mailed5d(fn):
	"""An export job's function with its File really made and only frappe.sendmail recorded: [answer or error, message log,
	the mails, the new File rows with their content]. The File removes its own file when the case is rolled back."""
	had, mails, real = set(frappe.db.sql("select name from tabFile", pluck=True)), [], vars(frappe).get("sendmail")  # RFrappe has none yet
	frappe.sendmail = lambda *a, **k: mails.append([list(a), k])
	frappe.local.message_log = []
	try:
		r = [out(fn)[0], mlog()]
	finally:
		if real:
			frappe.sendmail = real
		else:
			del frappe.sendmail
	files = [f for f in frappe.db.sql("select name, owner, file_name, file_url, is_private, is_folder, folder, attached_to_doctype, attached_to_name, attached_to_field, file_size from tabFile order by creation, name", as_dict=True) if f.name not in had]
	ids = {f.name: f"<file {i}>" for i, f in enumerate(files)}
	def plain(v):
		for k, x in ids.items():
			v = v.replace(k, x) if isinstance(v, str) else v
		return v
	shown = []
	for f in files:
		c = None if f.is_folder else frappe.get_doc("File", f.name).get_content()
		if isinstance(c, bytes) and c[:2] == b"PK":
			c, f["file_size"] = xlsx5d(c), f.file_size > 0
		shown.append([{k: plain(v) for k, v in f.items()}, c])
	return [*r, [[a, {k: plain(v) for k, v in m.items()}] for a, m in mails], shown]

def xs(answer, form=None, user="Administrator", report="Q5D Script", fmt="CSV", whole=False):
	"""query_report's export with the script answering `answer`: the response, or [error, log] when it failed."""
	frappe.flags.q5d = answer
	try:
		r = xp({"report_name": report, "file_format_type": fmt, "filters": "{}", **(form or {})}, user)
	finally:
		frappe.flags.pop("q5d", None)
	return r if whole or r[0] is not None else r[1]

def xv(form, user="Administrator", whole=True):
	"""reportview's export of M5 Perm Doc unless `doctype` says otherwise."""
	r = xp({"doctype": PD, "file_format_type": "CSV", "fields": '["name", "amount"]', "order_by": "name asc", **form}, user, XRV)
	return r if whole else r[1]

def common5d(fn, **extra):
	"""fn with keys in common_site_config.json's place (only that file enables server scripts)."""
	real, orig = dict(frappe.get_common_site_config(cached=True)), frappe.get_common_site_config
	frappe.get_common_site_config = lambda *a, **k: frappe._dict({**real, **extra})
	try:
		return fn()
	finally:
		frappe.get_common_site_config = orig

def scripts5d(fn):
	return common5d(fn, server_script_enabled=1)

def with_formats(fn, **settings):
	"""fn with other System Settings, and the request's own copies of the date and time format set to them (CSV reads those,
	Excel the settings)."""
	def drop():
		frappe.local.user_date_format = frappe.local.user_time_format = None
	def go():
		frappe.local.user_date_format, frappe.local.user_time_format = settings.get("date_format"), settings.get("time_format")
		return fn()
	for k, v in settings.items():
		go = (lambda inner, k, v: lambda: with_setting(k, v, inner))(go, k, v)
	try:
		return go()
	finally:
		drop()

def in_lang(lang, fn):
	old, frappe.local.lang = frappe.local.lang, lang
	try:
		return fn()
	finally:
		frappe.local.lang = old

def left_over5d():
	"""What the cases must not leave: keys, files, jobs, rows."""
	r, db = rraw(), frappe.conf.db_name
	return {"keys": sorted(k.decode().split("|", 1)[1] for k in r.scan_iter(f"{db}|*Q5D*")), "times": times5d(),
		"files": sorted(n for n in os.listdir(frappe.get_site_path("private", "files")) if n.startswith("q5d-")), "access": r.llen(f"{db}|{ACCESS5D}"),
		"rows": [[dt, frappe.db.sql(f"select count(*) from `tab{dt}` where name like 'q5d%'")[0][0]] for dt in ("Report", "Has Role", "Custom Role", "Prepared Report", "File", "Error Log")]}
