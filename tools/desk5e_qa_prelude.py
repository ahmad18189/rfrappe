import datetime, io, os, contextlib
from frappe.desk.page.setup_wizard import setup_wizard as sw, install_fixtures as fx
from frappe.desk.doctype.global_search_settings import global_search_settings as gss
from frappe.desk.doctype.event import event as ev
from frappe.desk.doctype.kanban_board import kanban_board as kb
from qa_m5 import trace as trace5e
OTHER, WEB, CLERK2 = "m5-other@example.com", "m5-web@example.com", "m5-clerk2@example.com"
PD5E = "M5 Perm Doc"

def rows5e(dt, *fields, like=None, order="name"):
	"""Rows of a table as the database has them, in the transaction: no cache, no ORM."""
	where, args = ("where name like %s", (like,)) if like else ("", ())
	return [list(r) for r in frappe.db.sql(f"select {', '.join(f'`{f}`' for f in fields)} from `tab{dt}` {where} order by {order}", args)]

def errs5e(before=None):
	"""Error Log rows (a MyISAM table: a rollback keeps them). Without `before` their names; with it the title and the
	traceback's last line of the new ones, which are deleted."""
	if before is None:
		return set(frappe.db.sql("select name from `tabError Log`", pluck=True))
	new = [e for e in frappe.db.sql("select name, method, error, reference_doctype, reference_name from `tabError Log` order by creation, name", as_dict=True) if e.name not in before]
	if new:
		frappe.db.sql("delete from `tabError Log` where name in %s", ([e.name for e in new],))
	return [[e.method, last5e(e.error), e.reference_doctype, e.reference_name] for e in new]

def last5e(text):
	"""The line that names the exception in a traceback, taken from its end; the frames differ between implementations."""
	lines = [l for l in (text or "").strip().splitlines() if l and not l.startswith((" ", "\t"))]
	return next((l for l in reversed(lines) if ":" in l or "." in l), lines[-1:] and lines[-1])

def printed5e(text):
	"""What was printed: every line that is not part of a traceback, and each traceback as its last line."""
	res, block = [], None
	for line in text.splitlines():
		if line.startswith("Traceback (most recent call last)"):
			if block is None:
				block = []
		if block is None:
			if line.strip():
				res.append(line)
		elif line.strip() == "" and block and not block[-1].startswith((" ", "Traceback")):
			res.append(["traceback", block[-1]]); block = None
		else:
			block.append(line) if line.strip() else None
	if block:
		res.append(["traceback", last5e("\n".join(block))])
	return res

def left5e(fn, user="Administrator"):
	"""fn as `user`: [answer or error, what it printed, message log, new Error Log rows]."""
	before = errs5e()
	frappe.local.message_log = []
	try:
		r, text = as_user(user, lambda: out(fn))
		return [r, printed5e(text), mlog(), errs5e(before)]
	finally:
		frappe.local.message_log = []

def mk(records, user="Administrator", **kw):
	return left5e(lambda: sw.make_records(records, **kw), user)

def names5e(dt, title_field, *titles, **extra):
	"""Records in the apps' commonest shape: a DocType, its title field and nothing else."""
	return [{"doctype": dt, title_field: t, **extra} for t in titles]

def tree5e(*roots):
	"""The rows of M5 Tree whose title starts with q5e, as [name, parent, is_group, lft, rgt, old_parent], lft and rgt from the
	first one's lft (the tree already holds others)."""
	r = rows5e("M5 Tree", "name", "parent_m5_tree", "is_group", "lft", "rgt", "old_parent", like="q5e%", order="lft, name")
	base = min([x[3] for x in r if x[3]] or [1]) - 1
	return [[n, p, g, l and l - base, h and h - base, o] for n, p, g, l, h, o in r]

def fired5e(fn):
	"""fn's answer and the events of every DocType's `*` hook, in order."""
	frappe.flags.qa5b_calls = []
	try:
		return [fn(), [[dt, m] for _, dt, m in (c for c in frappe.flags.qa5b_calls if c[0] == "*")]]
	finally:
		frappe.flags.pop("qa5b_calls", None)

def left_over5e():
	"""What the cases must not leave."""
	r, db = rraw(), frappe.conf.db_name
	return {"keys": sorted(k.decode().split("|", 1)[1] for k in r.scan_iter(f"{db}|*q5e*")),
		"rows": [[dt, frappe.db.sql(f"select count(*) from `tab{dt}`")[0][0]] for dt in ("Gender", "Salutation", "Event", "Kanban Board", "UTM Source", "Print Heading", "Email Template",
			"Address Template", "Email Account", "Error Log")] + [[dt, frappe.db.sql(f"select count(*) from `tab{dt}` where name like 'q5e%'")[0][0]] for dt in ("M5 Tree", "M5 Order", "DocShare", "Role")]}

def cold5e():
	cold5c()
	for h in ("global_search",):
		forget_hash(h)
	forget("active_domains")

in_lang5e = lambda lang, fn: _in_lang5e(lang, fn)
def _in_lang5e(lang, fn):
	old, frappe.local.lang = frappe.local.lang, lang
	try:
		return fn()
	finally:
		frappe.local.lang = old

# erpnext:erpnext/hooks.py:747-776 and hrms:hrms/hooks.py:321-333
ERPNEXT_GS = {"Default": [{"doctype": d, "index": i} for i, d in enumerate(("Customer", "Supplier", "Item", "Sales Invoice", "Purchase Invoice", "Sales Order", "Purchase Order", "Quotation",
	"Delivery Note", "Purchase Receipt", "Payment Entry", "Journal Entry", "Lead", "Opportunity", "Supplier Quotation", "Material Request", "Stock Entry", "Work Order", "BOM", "Project", "Task",
	"Issue", "Asset", "Serial No", "Batch", "Employee"))]}
HRMS_GS = {"Default": [{"doctype": d, "index": i} for d, i in (("Salary Slip", 19), ("Leave Application", 20), ("Expense Claim", 21), ("Employee Grade", 37), ("Job Opening", 39),
	("Job Applicant", 40), ("Job Offer", 41), ("Salary Structure Assignment", 42), ("Appraisal", 43))]}

def stand5e(*lists):
	"""The apps' lists with a DocType of this site in the place of each of theirs, the indexes kept."""
	have = iter(sorted(r[0] for r in frappe.db.sql("select name from tabDocType where module='QA M5'")))
	return [{"Default": [{**d, "doctype": next(have)} for d in l["Default"]]} for l in lists]

def with_gs5e(lists, alone, fn):
	"""fn with the global_search_doctypes hook of other apps: `lists` by app name, installed after the site's own, whose
	lists count too unless `alone`."""
	real_hooks, real_apps = frappe.get_hooks, frappe.get_installed_apps
	def hooks(hook=None, default="_KEEP_DEFAULT_LIST", app_name=None, **kw):
		if hook == "global_search_doctypes" and (alone or app_name in lists):
			return frappe._dict(lists[app_name]) if lists.get(app_name) is not None else None
		return real_hooks(hook, default, app_name, **kw)
	frappe.get_hooks = hooks
	frappe.get_installed_apps = lambda *a, **k: [*real_apps(*a, **k), *lists]
	try:
		return fn()
	finally:
		frappe.get_hooks, frappe.get_installed_apps = real_hooks, real_apps

def gs5e(lists=None, alone=False):
	"""update_global_search_doctypes as the session's user: [what left5e says, the DocTypes it wrote in order, idx counts from 1]."""
	r = left5e(lambda: with_gs5e(lists or {}, alone, gss.update_global_search_doctypes), frappe.session.user)
	if r[0] is not None:
		return r
	rows = rows5e("Global Search DocType", "idx", "document_type", order="idx")
	return [r, [d for _, d in rows], [i for i, _ in rows] == list(range(1, len(rows) + 1))]

def prios5e():
	"""The priorities as the search reads them, then what Redis has."""
	return [gss.get_doctypes_for_global_search(), rstate("global_search")]

def rcall5e(method, verb="GET", path=None, **kw):
	"""A whitelisted function as the HTTP handler calls it: the verb checked, the arguments as strings."""
	# changed: handler.py:102-113 written out, as RFrappe's server has it in Rust and no function of it
	def is_valid_http_method(f):
		if frappe.local.request.method not in frappe.allowed_http_methods_for_whitelisted_func[f]:
			frappe.throw_permission_error()
	def go():
		f = frappe.get_attr(method)
		frappe.is_whitelisted(f)
		is_valid_http_method(f)
		return frappe.call(f, **kw)
	return inreq(go, verb)[0]

def ev5e(name, starts, ends=None, days=(), **kw):
	"""An Event row by SQL: public, open and Administrator's unless `kw` says otherwise."""
	at = lambda t: t and (f"{t} 10:00:00" if len(t) == 10 else t)
	ins("Event", name, subject=f"about {name}", event_type=kw.pop("event_type", "Public"), status=kw.pop("status", "Open"), starts_on=at(starts), ends_on=at(ends),
		repeat_this_event=1 if "repeat_on" in kw else 0, **{d: 1 for d in days}, **kw)
	return name

def ge5e(start, end, me="Administrator", raw=False, **kw):
	"""get_events with `me` in the session: each event as [name, starts_on, ends_on], expanded ones with the stored start; or the error."""
	r = as_user(me, lambda: out(lambda: ev.get_events(start, end, **kw))[0])
	if raw or (r and r[0] == "raised"):
		return r
	return [[e.name, str(e.starts_on), str(e.ends_on) if e.ends_on else None, *([str(e.original_starts_on)] if "original_starts_on" in e else [])] for e in r]

def days5e(r):
	"""Of ge5e's answer only the days, by event."""
	d = {}
	for e in r:
		d.setdefault(e[0], []).append(e[1][:10])
	return d

def share5e(name, user, **kw):
	return ins("DocShare", f"q5e-share-{name}-{user or 'all'}", share_doctype="Event", share_name=name, user=user, **{"read": 1, **kw})

def people5e():
	"""One day's events in each relation a user can have to them."""
	ev5e("q5e-public", "2026-03-10")
	ev5e("q5e-mine", "2026-03-10 11:00:00", event_type="Private", owner=CLERK)
	ev5e("q5e-others", "2026-03-10 12:00:00", event_type="Private", owner=OTHER)
	for i, (n, u, kw) in enumerate((("read", CLERK, {}), ("write", CLERK, {"read": 0, "write": 1}), ("everyone", None, {"everyone": 1}), ("tothem", OTHER, {}))):
		ev5e(f"q5e-share-{n}", f"2026-03-10 13:0{i}:00", event_type="Private")
		share5e(f"q5e-share-{n}", u, **kw)
	ev5e("q5e-invited", "2026-03-10 14:00:00", event_type="Private")
	ins("Event Participants", "q5e-part", parent="q5e-invited", parenttype="Event", parentfield="event_participants", idx=1, reference_doctype="User", reference_docname=CLERK, email=CLERK)

def board5e(dt, name, field, project=None, user="Administrator"):
	"""quick_kanban_board as `user`: [the board as its fields, or the error; message log]."""
	frappe.local.message_log = []
	def go():
		d = kb.quick_kanban_board(dt, name, field, project)
		return shown5e(d)
	try:
		return as_user(user, lambda: [out(go)[0], mlog()])
	finally:
		frappe.local.message_log = []

TIMES5E = ("creation", "modified")
def shown5e(doc):
	"""A document as_dict without its times, child rows without their random names."""
	d = doc.as_dict()
	def clean(x, child=False):
		return {k: ([clean(r, True) for r in v] if isinstance(v, list) else v) for k, v in x.items() if k not in TIMES5E and not (child and k == "name")}
	return clean(d)

def brief5e(r):
	"""Of a board only what quick_kanban_board and before_insert decide."""
	b = r[0]
	if not isinstance(b, dict):
		return r
	return [b["name"], b["reference_doctype"], b["field_name"], b.get("filters"), b["private"], b["use_kanban_v2"], b["title_field"], b.get("image_field"), [c["column_name"] for c in b["columns"]],
		*[[[f["fieldname"], f["label"]] for f in b[t]] for t in ("card_fields", "preview_fields", "group_by_fields")], r[1]]

def roles5e(user):
	return sorted(r[0] for r in frappe.db.sql("select role from `tabHas Role` where parent=%s and parenttype='User'", user))

def roles_after5e(name, user="Administrator", extra=()):
	"""add_all_roles_to(name) as `user`, frappe.enqueue recorded: [error or None, log, the jobs asked for, the roles added and taken away, user_type]."""
	was, jobs, real = roles5e(name), [], frappe.enqueue
	frappe.enqueue = lambda m, *a, **k: jobs.append([m if isinstance(m, str) else m.__name__, list(a), {x: (v.name if hasattr(v, "doctype") else v) for x, v in k.items()}])
	try:
		r = left5e(lambda: sw.add_all_roles_to(name), user)
	finally:
		frappe.enqueue = real
	now = roles5e(name)
	return [r, jobs, sorted(set(now) - set(was)), sorted(set(was) - set(now)), len(now) == len(set(now)), frappe.db.sql("select user_type from tabUser where name=%s", name)]

def with_role5e(user, role, fn):
	"""fn while `user` also has `role`, with no trace in the shared role caches."""
	def again():
		frappe.cache.hdel("roles", user)
		frappe.local.role_permissions = {}
		for k in list(rraw().scan_iter(f"{frappe.conf.db_name}|user:{user}:has_role:*")):
			rraw().unlink(k)
	ins("Has Role", "q5e-extra-role", parent=user, parenttype="User", parentfield="roles", idx=99, role=role)
	again()
	try:
		return fn()
	finally:
		frappe.db.sql("delete from `tabHas Role` where name='q5e-extra-role'")
		again()

from frappe.desk.doctype.sidebar import convert_fixtures as cf5e

def path5e(module, *title):
	"""export_path below the apps' folder, or its error."""
	r = out(lambda: cf5e.export_path(module, *title))[0]
	# changed: RFrappe's frappe package lies outside the bench's apps
	own = os.path.dirname(os.path.dirname(frappe.__file__)) + "/"
	return r.replace(own, "/apps/frappe/", 1).split("/apps/", 1)[1] if isinstance(r, str) else r
