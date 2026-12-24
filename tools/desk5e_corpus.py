"""The corpus of tools/db-diff for BOT-03 batch 5e (desk: setup records and fixtures, global search
settings, quick Kanban boards, a User's roles, a DocType's cache clearing): `tools/db-diff --corpus
desk5e_corpus`.

Same format and rules as tools/desk5c_corpus.py, whose PRELUDE, normalise and BEFORE_CASE this one
extends. The cases are QA's independent list (internal/qa5e-cases.md in Rbench, labels `qa5e `, copied
verbatim into tools/desk5e_qa_cases.py) with the builder's own (labels `b5e `). QA's harness helpers (its
section 0.5) are the PRELUDE's last part (tools/desk5e_qa_prelude.py, verbatim). COLD_WARM: a case runs cold
(its SETUP starts with `cold5e()`, a builder's one with `cold5eb()`), then warm (`... [warm]`, without it).

A case that commits, or that calls what commits (stock's `clear_sessions`), runs in `kept5e`: the rows of
the tables it names are put back through a second connection, and read again to check it.
"""

import os as _os
import re as _re
import sys as _sys

_HERE = _os.path.dirname(_os.path.abspath(__file__))
_sys.path.insert(0, _HERE)
import desk5c_corpus as _5c  # noqa: E402
import desk5e_qa_cases as _qa  # noqa: E402

SCRATCH = _5c.SCRATCH
LOCK_WAIT = _5c.LOCK_WAIT
DUPLICATE = _5c.DUPLICATE
FORGET = {}
keep = _5c.keep

# A User's API key or reset key, in any form a record can hold it: a save writes the whole row. No result
# file may have one.
_KEY = _re.compile(r"((?:api_key|reset_password_key)(?:[^0-9A-Za-z]{1,16}(?:null|None|str|NoneType)?){1,6}?)[0-9a-f]{15,64}(?![0-9a-z])")


# `userid` of a user's social login: user.py:998 makes it at random, so the two sites' fixtures differ.
_USERID = _re.compile(r"(?<![0-9A-Za-z])[0-9a-f]{39}(?![0-9A-Za-z])")

# What `__Auth` holds for a Password field: random, and made with the site's own key.
_TOKEN = _re.compile(r"gAAAA[0-9A-Za-z_=-]{40,}")


def normalise(text):
	"""desk5c_corpus.normalise, no keys of a User, no random social user id and no encrypted password."""
	return _TOKEN.sub("<token>", _USERID.sub("<userid>", _KEY.sub(r"\1<key>", _5c.normalise(text))))


with open(_os.path.join(_HERE, "desk5e_qa_prelude.py"), encoding="utf-8") as _f:
	_QA_PRELUDE = _f.read()

PRELUDE = _5c.PRELUDE + '''

import os
from contextlib import contextmanager
from frappe.desk.page.setup_wizard import install_fixtures, setup_wizard
from frappe.desk.page.setup_wizard.setup_wizard import add_all_roles_to, make_records
from frappe.desk.doctype.global_search_settings import global_search_settings as gss
from frappe.desk.doctype.kanban_board import kanban_board as kb
from frappe.desk.doctype.sidebar.convert_fixtures import export_path

TREE, TOGGLE, ADMIN = "M5 Tree", "M5 Toggle", "Administrator"


def cold5eb():
	"""Really cold for 5e: 5c's, the genders' and boards' metadata, and the search list."""
	cold5c()
	for key in ("active_domains", "installed_apps", "app_hooks", "global_search", "domain_restricted_doctypes"):
		forget_hash(key)
	if getattr(frappe.local, "request_cache", None) is not None:
		frappe.local.request_cache.clear()


def sql5e(query, *args):
	return [list(r) for r in frappe.db.sql(query, args)]


def failures():
	"""The Error Log rows make_records wrote: title, first and last line of the traceback, reference, owner.
	The table's engine has no transactions, so they are deleted here."""
	rows = frappe.db.sql("select method, error, reference_doctype, reference_name, owner, seen from `tabError Log`"
		" where method='Exception during Setup' order by creation, name")
	if rows:
		frappe.db.sql("delete from `tabError Log` where method='Exception during Setup'")
	return [[m, *[(e or "-").strip().splitlines()[i] for i in (0, -1)], dt, dn, o, seen] for m, e, dt, dn, o, seen in rows]


def branch(like="b5e%"):
	"""The nodes a case made: the nested set, who owns them, their rows."""
	return [sql5e("select name, parent_m5_tree, is_group, amount, kind, rgt - lft, old_parent, owner, modified_by, docstatus, idx"
		" from `tabM5 Tree` where name like %s order by lft, name", like),
		sql5e("select * from (select parent, idx, parentfield, parenttype, owner, docstatus from `tabM5 Tree Item`"
			" where parent like %s) t order by parent, idx", like)]


def hooked(fn):
	"""fn's result and every document hook it ran ("*" of qa_m5), then the message log and the callbacks left."""
	frappe.flags.qa5b_calls = []
	try:
		r = out(fn)
		return [r, frappe.flags.qa5b_calls, mlog(), failures()]
	finally:
		frappe.flags.pop("qa5b_calls", None)


def nodes(root="b5e all", **kw):
	"""The records ERPNext's Company makes its departments with (erpnext:erpnext/setup/doctype/company/
	company.py:540-628), on the fixture's tree."""
	return [
		{"doctype": TREE, "title": root, "is_group": 1, "parent_m5_tree": "", "__condition": lambda: not frappe.db.exists(TREE, root), **kw},
		{"doctype": TREE, "title": "b5e Accounts", "parent_m5_tree": root, "kind": "x"},
		{"doctype": TREE, "title": "b5e Research & Development", "parent_m5_tree": root, "kind": "x"},
	]


@contextmanager
def patched(obj, name, value):
	"""An attribute of a module for one case (a hook list, a list of apps)."""
	old = getattr(obj, name)
	setattr(obj, name, value)
	try:
		yield old
	finally:
		setattr(obj, name, old)


# ---- caches -----------------------------------------------------------------------------------------
def seeds5e(dts, reads=()):
	"""Every shape of a shared key that names a DocType, and the site's other keys: (keys, {hash: fields}).
	`reads`: the beginnings of those the function under test reads, which are not seeded."""
	keys = ["notifications::b5e", "is_table", "doctype_modules", "website_page", "website_404", "website_route_rules",
		"website_generator_routes", "sitemap_routes", "page_context", "metadata_version", "bootinfo", "rate-limit-counter-b5e",
		"active_domains", "domain_restricted_doctypes", "domain_restricted_pages", "assignment_rule", "active_modules",
		"db_tables", "information_schema:counts", "server_script_map", "global_search", "users_for_mentions", "enabled_users",
		"document_cache::Notification::x", "defaults::__default", "b5e-other"]
	for dt in dts:
		keys += [f"document_cache::{dt}::{dt}", f"document_cache::{dt}::x::y", f"document_cache::Other::{dt}",
			f"doctype_form_meta::{dt}", f"doctype_form_meta::{dt}::rfrappe", f"table_columns::tab{dt}",
			f"flow_doctype_triggers::{dt}", f"assignment_rule_map::{dt}", f"doctype_has_tags::{dt}",
			f"masked_fields::{dt}::Administrator", f"notification_count:{dt}", f"b5e::{dt}", f"b5e {dt.lower()}",
			f"dynamic_link_map::{dt}::x", f"{dt}"]
	fields = [f for dt in dts for f in (dt, f"{dt}::Administrator", f"{dt}::Guest", f"x{dt}::Administrator")]
	return [k for k in keys if not any(k.startswith(x) for x in reads)], {h: fields for h in ("last_modified", "linked_doctypes", "workflow", "_user_settings", "b5e-hash", "notification_config")}


@contextmanager
def seeded(*dts, reads=()):
	"""Seed them raw; yields a function that lists what is gone and seeds again. All are dropped at the end."""
	r, db = rraw(), frappe.conf.db_name
	keys, hashes = seeds5e(dts, reads)

	modules = dict(frappe.db.sql("select name, module from tabDocType"))
	values = {k: pickle.dumps({"is_table": ["b5e"], "doctype_modules": modules}.get(k, "b5e"), protocol=5) for k in keys}

	def seed():
		for k in keys:
			r.unlink(f"{db}|{k}")
			r.set(f"{db}|{k}", values[k])
		for h, fields in hashes.items():
			r.unlink(f"{db}|{h}")
			value = pickle.dumps({"linked_doctypes": {}, "workflow": ""}.get(h, "{}"), protocol=5)
			r.hset(f"{db}|{h}", mapping={f: value for f in fields})

	def gone():
		left = [k for k in keys if r.get(f"{db}|{k}") != values[k]]
		return [left, {h: [f for f in fields if not r.hexists(f"{db}|{h}", f)] for h, fields in hashes.items()}]

	def report():
		g = gone()
		seed()
		return g

	seed()
	try:
		yield report
	finally:
		for k in (*keys, *hashes):
			forget_hash(k)


def cleared(fn):
	"""What fn published on stock's channel for its processes' own caches (redis_wrapper.py:676-690)."""
	p = rraw().pubsub()
	p.psubscribe("*clear_persistent_cache*")
	p.get_message(timeout=1)
	try:
		r = out(fn)
		msgs = []
		while (m := p.get_message(timeout=0.3)) is not None:
			if m["type"] == "pmessage":
				data = json.loads(m["data"])
				data["site"] = data.get("site") == frappe.local.site
				msgs.append([m["channel"].decode(), data])
		return [r, msgs]
	finally:
		p.close()


def callbacks5e(which):
	"""Run the callbacks a commit or a rollback would run, and nothing else of it."""
	getattr(frappe.db, which).run()


# ---- users ------------------------------------------------------------------------------------------
# No column of a password or an API key, and not the sign-in identifier's value.
_USER_COLUMNS = ("name, email, username, first_name, middle_name, last_name, full_name, enabled, user_type, role_profile_name,"
	" module_profile, time_zone, language, default_app, restrict_ip, user_image, thread_notify, send_me_a_copy, allowed_in_mentions,"
	" new_password, send_welcome_email, owner, modified_by, docstatus, modified > now() - interval 1 day as touched")


def user5e(name):
	"""Everything a User's save writes about it."""
	q = lambda query: [list(r) for r in frappe.db.sql(query, (name,))]
	return {
		"user": q(f"select {_USER_COLUMNS} from tabUser where name=%s"),
		"roles": q("select role, idx, parentfield, parenttype, owner, docstatus from `tabHas Role` where parent=%s order by idx, role"),
		"defaults": q("select defkey, defvalue, parenttype, parentfield, owner from tabDefaultValue where parent=%s order by defkey, defvalue"),
		"settings": q("select enabled, modified_by, owner from `tabNotification Settings` where name=%s"),
		"shares": q("select user, share_name, `read`, `write`, `share`, submit, everyone from tabDocShare where share_doctype='User' and share_name=%s"),
		"permission log": q("select for_doctype, for_document, status, reference_type, reference, changed_by, owner, changes from `tabPermission Log`"
			" where for_document=%s and creation > now() - interval 1 hour order by creation, name"),
		"versions": q("select ref_doctype, owner, data from tabVersion where ref_doctype='User' and docname=%s and data not like '%%api_key%%' and creation > now() - interval 1 hour order by creation, name"),
		"logins": q("select provider, idx, length(userid) from `tabUser Social Login` where parent=%s order by idx"),
		"profiles": q("select role_profile, idx from `tabUser Role Profile` where parent=%s order by idx"),
		"modules": q("select module, idx from `tabBlock Module` where parent=%s order by idx"),
		"sessions": q("select sid from tabSessions where user=%s and sid like 'b5e%%' order by sid"),
	}


def bare5e(*names):
	"""A User's row without its API key and reset key, so that no statement the runner records has one, and
	his roles in the order of their names: the fixture's come from a set, in another order on each site. In
	the case's transaction, except in `kept5e`."""
	for name in names or (ADMIN,):
		frappe.db.sql("update tabUser set api_key=null, api_secret=null, reset_password_key=null where name=%s", name)
		roles = frappe.db.sql("select name from `tabHas Role` where parent=%s and parenttype='User' order by role", name)
		for i, (row,) in enumerate(roles, 1):
			frappe.db.sql("update `tabHas Role` set idx=%s where name=%s", (i, row))
		forget(f"document_cache::User::{name}")


@contextmanager
def kept5e(*tables):
	"""For a case that commits: the rows of (table, where) as they were, put back through another connection
	(its statements are not the case's) and read again. The number of rows of every table of the site is
	checked too: a table the case writes and does not name fails it. No message has a row in it."""
	c = second_conn()
	full = lambda t: t if t.startswith("__") else f"tab{t}"

	def read():
		out = {}
		with c.cursor() as cur:
			for t, where in tables:
				cur.execute(f"select * from `{full(t)}` where {where}")
				cols = [d[0] for d in cur.description]
				out[t, where] = sorted((dict(zip(cols, r)) for r in cur.fetchall()), key=repr)
		return out

	def counts():
		with c.cursor() as cur:
			cur.execute("select table_name from information_schema.tables where table_schema=database() and table_type='BASE TABLE'")
			names = [r[0] for r in cur.fetchall()]
			cur.execute(" union all ".join(f"select '{n}', count(*) from `{n}`" for n in names))
			return dict(cur.fetchall())

	before, had = read(), counts()
	try:
		yield
	finally:
		frappe.db.rollback()
		with c.cursor() as cur:
			for (t, where), rows in before.items():
				cur.execute(f"delete from `{full(t)}` where {where}")
				for row in rows:
					cur.execute(f"insert into `{full(t)}` ({', '.join(f'`{k}`' for k in row)}) values ({', '.join(['%s'] * len(row))})", tuple(row.values()))
		same, now = read() == before, counts()
		c.close()
		assert same, "rows not put back as they were"
		left = {n: (had.get(n), now.get(n)) for n in {*had, *now} if had.get(n) != now.get(n)}
		assert not left, f"a table the case did not name has other rows: {left}"


def usermade(name=ADMIN):
	"""kept5e's tables of a User's save."""
	n = f"'{name}'"
	return (("User", f"name={n}"), ("Has Role", f"parent={n}"), ("DefaultValue", f"parent={n}"), ("Notification Settings", f"name={n}"),
		("DocShare", f"share_doctype='User' and share_name={n}"), ("Permission Log", f"for_document={n}"),
		("Version", f"ref_doctype='User' and docname={n}"), ("User Social Login", f"parent={n}"),
		("Sessions", f"user={n} or sid like 'b5e%'"), ("Block Module", f"parent={n}"), ("User Role Profile", f"parent={n}"),
		("Activity Log", f"user={n}"), ("__Auth", f"doctype='User' and name={n}"), ("Role", "name like 'b5e%'"))


def drop_roles(*roles, user=ADMIN):
	"""A site where the user has not those roles yet."""
	frappe.db.sql("delete from `tabHas Role` where parent=%s and role in %s", (user, roles))
	forget(f"document_cache::User::{user}")


def new_role(name, **kw):
	"""A Role by SQL, in the case's transaction."""
	ins("Role", name, role_name=name, **{"desk_access": 1, "disabled": 0, **kw})
	return name


def user_jobs(fn):
	"""fn, then the jobs that its after-commit callbacks push: name, queue, options and what of the User they carry."""
	import redis
	from rq.job import Job
	before = all_jobs()
	try:
		r = out(fn)
		frappe.db.after_commit.run()
		c, jobs = redis.Redis.from_url(frappe.conf.redis_queue), []
		for q in ("default", "short", "long"):
			for j in queue_ids(q):
				if j in before:
					continue
				job = Job.fetch(j, connection=c)
				kw = dict(job.kwargs)
				inner = dict(kw.pop("kwargs", {}))
				doc = inner.pop("user", None)
				kw["site"] = kw.get("site") == frappe.local.site
				state = {k: v for k, v in (getattr(doc, "__dict__", None) or {}).items()}
				jobs.append([job.func_name, q, job.timeout, kw, inner, type(doc).__module__, type(doc).__qualname__, getattr(doc, "name", doc),
					sorted(k for k in state if k not in ("api_key", "api_secret", "reset_password_key", "modified", "last_active", "last_login", "last_ip"))])
		return [r, jobs]
	finally:
		wipe_jobs(before)


def jobs_seen(before):
	"""[function, queue] of the jobs pushed since."""
	import redis
	from rq.job import Job
	c = redis.Redis.from_url(frappe.conf.redis_queue)
	return [[Job.fetch(j, connection=c).func_name, q] for q in ("default", "short", "long") for j in queue_ids(q) if j not in before]


def wipe_jobs(before):
	import redis
	from rq.job import Job
	c = redis.Redis.from_url(frappe.conf.redis_queue)
	for q in ("default", "short", "long"):
		for j in [j for j in queue_ids(q) if j not in before]:
			c.lrem(f"rq:queue:{frappe.get_conf().get('bench_id')}:{q}", 0, j)
			Job.fetch(j, connection=c).delete()


# ---- boards -----------------------------------------------------------------------------------------
def stored5e(name):
	"""A board's rows."""
	cols = ("name, kanban_board_name, reference_doctype, field_name, filters, fields, private, show_labels, use_kanban_v2, title_field,"
		" image_field, is_standard, module, owner, modified_by, docstatus, idx")
	return [sql5e(f"select {cols} from `tabKanban Board` where name=%s", name),
		*(sql5e(f"select * from (select idx, parentfield, {f}, owner, docstatus from `tab{t}` where parent=%s) t order by parentfield, idx", name)
			for t, f in (("Kanban Board Column", "column_name, status, indicator, `order`"), ("Kanban Board Field", "fieldname, label"),
				("Kanban Board Group Field", "fieldname, label")))]


def whole5e(doc):
	"""A returned document without its times and random child names."""
	d = doc.as_dict()
	drop = ("creation", "modified")
	return [type(doc).__module__, type(doc).__qualname__, {k: ([{x: y for x, y in r.items() if x not in (*drop, "name")} for r in v] if isinstance(v, list) else v)
		for k, v in d.items() if k not in drop}]


def quick(*args, user=ADMIN, **kw):
	"""quick_kanban_board as a user: what it gives, the log, the board as stored."""
	def go():
		r = out(lambda: whole5e(kb.quick_kanban_board(*args, **kw)))
		return [r, mlog()]
	return [as_user(user, go), stored5e(args[1] if len(args) > 1 else kw.get("board_name"))]

''' + _QA_PRELUDE

WARM = _5c.WARM + '''
for _dt in ("M5 Tree", "M5 Tree Item", "M5 Toggle", "Gender", "Salutation", "Global Search Settings", "Global Search DocType",
		"Kanban Board Field", "Kanban Board Group Field", "User", "Has Role", "Role", "DefaultValue", "Permission Log", "Version",
		"Notification Settings", "User Social Login", "User Role Profile", "User Email", "Block Module", "Language", "User Type", "Custom Role",
		"Module Def", "Role Profile", "Module Profile", "Translation"):
	frappe.get_meta(_dt)
	try:
		frappe.model.document.get_controller(_dt)
	except NotImplementedError:
		pass
''' + _qa.WARM

SETUP = {}
COLD_WARM = set()
ALL_STATEMENTS = set()
LIFECYCLE_ = set()

# ---- 1. make_records --------------------------------------------------------------------------------
RECORDS = [
	# company.py:632-634: the root alone, then all of them again under ERPNext's own flag
	("b5e records a company's departments",
	 'recs = nodes()\n'
	 'keys = [sorted(r) for r in recs]\n'
	 'def go():\n'
	 '    make_records(recs[:1])\n'
	 '    frappe.local.flags.ignore_update_nsm = True\n'
	 '    make_records(recs)\n'
	 '    frappe.local.flags.ignore_update_nsm = False\n'
	 '[hooked(go), branch(), [sorted(r) for r in recs] == keys, pending()]', "run"),
	("b5e records twice", '[hooked(lambda: make_records(nodes())), hooked(lambda: make_records(nodes())), branch()]', "run"),
	# install_fixtures.py: a record with rows, a plain one with a name of its own, one more of each
	("b5e records with rows",
	 'recs = [{"doctype": TREE, "title": "b5e Size", "lines": [{"title": "XS"}, {"title": "S"}]},\n'
	 '    {"doctype": "M5 Order", "title": "b5e Colour", "party": "Administrator", "items": [{"item": "RED", "qty": 1}, {"item": "GRE", "qty": 2}]}]\n'
	 '[hooked(lambda: make_records(recs)), sql5e("select title, amount, owner from `tabM5 Order` where title=\'b5e Colour\'"),'
	 ' sql5e("select i.idx, i.item, i.qty, i.owner from `tabM5 Order Item` i join `tabM5 Order` o on o.name=i.parent where o.title=\'b5e Colour\' order by i.idx"),'
	 ' branch(), recs[0]["lines"], recs[1]["items"], type(recs[1]["items"][0]).__name__]', "run"),
	("b5e records as the clerk",
	 '[as_user(u, lambda: hooked(lambda: make_records([{"doctype": TREE, "title": f"b5e of {u}", "owner": "Administrator"}]))) for u in (CLERK, "Guest", WEB)] + branch()', "run"),
	("b5e records that fail",
	 'recs = [{"doctype": TREE, "title": "b5e ok"}, {"doctype": "M5 Order", "amount": 1}, {"doctype": TREE, "title": "b5e orphan", "parent_m5_tree": "b5e nobody"},\n'
	 '    {"doctype": TREE, "title": None}, {"doctype": TREE, "title": "b5e after", "parent_m5_tree": "b5e ok"}]\n'
	 'frappe.msgprint("b5e before")\n'
	 '[hooked(lambda: make_records(recs)), branch(), pending()]', "run"),
	("b5e records a failure without a message",
	 'def gone(doc, method):\n    if doc.doctype == SL and method == "after_insert": raise frappe.ValidationError("b5e no message")\n'
	 'frappe.msgprint("b5e one"); frappe.msgprint("b5e two")\n'
	 'frappe.flags.qa5c_event = gone\n'
	 'try:\n    r = hooked(lambda: make_records([{"doctype": SL, "title": "b5e-sl"}, {"doctype": SL, "title": "b5e-sl2"}]))\n'
	 'finally:\n    frappe.flags.pop("qa5c_event", None)\n'
	 '[r, sql5e("select title from `tabM5 Sub Link` where title like \'b5e%\'")]', "run"),
	("b5e records with an __exception",
	 'seen = []\n'
	 'class Mine(frappe.ValidationError): pass\n'
	 'recs = lambda exc, handler: [{"doctype": TREE, "title": "b5e x", "parent_m5_tree": "b5e nobody", "__exception": {"exception": exc, "handler": handler}}]\n'
	 'def bad():\n    raise frappe.ValidationError("b5e handler")\n'
	 '[hooked(lambda: make_records(recs(e, h))) for e, h in ((frappe.LinkValidationError, lambda: seen.append(1)), (Mine, lambda: seen.append(2)),'
	 ' ((Mine, frappe.ValidationError), lambda: seen.append(3)), (frappe.LinkValidationError, bad))] + [seen, branch()]', "run"),
	("b5e records __condition",
	 'def stop():\n    raise frappe.ValidationError("b5e condition")\n'
	 'rec = lambda n, c: {"doctype": TREE, "title": f"b5e c{n}", "__condition": c}\n'
	 '[hooked(lambda: make_records([rec(i, c) for i, c in enumerate((None, 0, "", lambda: 0, lambda: "", lambda: [1], lambda: None))])),'
	 ' hooked(lambda: make_records([rec(8, lambda: True), rec(9, stop), rec(10, lambda: True)])), branch()]', "run"),
	("b5e records that are none",
	 '[hooked(lambda: make_records(r)) for r in ([], (), iter([{"doctype": TREE, "title": "b5e it"}]), {}, None, 5, [None], ["x"], [{}], [{"doctype": ""}],'
	 ' [{"doctype": TREE, "title": "b5e first"}, {"doctype": "B5E No Such"}, {"doctype": TREE, "title": "b5e never"}])] + [branch()]', "run"),
	("b5e records debug", '[hooked(lambda: make_records([], debug=True)), hooked(lambda: make_records([], True)), hooked(lambda: make_records([], debug=0))]', "run"),
	# a key that exists goes on as if inserted; another unique column is a failure
	("b5e records that exist",
	 'make_records([{"doctype": TREE, "title": "b5e u"}])\n'
	 'frappe.db.sql("update `tabM5 Tree` set title=\'b5e u2\', amount=7 where name=\'b5e u\'")\n'
	 '[hooked(lambda: make_records([{"doctype": TREE, "title": t, "amount": 3}])) for t in ("b5e u", "b5e u2")] + [branch(), pending()]', "run"),
	# the root of a tree may lack its mandatory fields, a node with a parent may not
	("b5e records root and mandatory",
	 'recs = [{"doctype": TREE, "title": "b5e m0"}, {"doctype": TREE, "title": "b5e m1", "parent_m5_tree": ""}, {"doctype": TREE, "title": "b5e m2", "parent_m5_tree": "b5e m0"}, {"doctype": "M5 Tree Own", "title": "b5e m3"}]\n'
	 'with_ps([ps(TREE, "kind", "reqd", "1", "Check"), ps("M5 Tree Own", "reports_to", "reqd", "1", "Check")], lambda: [hooked(lambda: make_records(recs)), branch()])', "run"),
	("b5e records statements",
	 'make_records([{"doctype": TREE, "title": "b5e st"}, {"doctype": TREE, "title": "b5e st2", "parent_m5_tree": "b5e gone"}, {"doctype": TREE, "title": "b5e st"}])', "run"),
	# what hrms/setup.py:598 and install_fixtures.py:482 give for an Email Template: its owner is the session's user
	("b5e records replaced handler",
	 'calls = []\n'
	 'with patched(setup_wizard, "show_document_insert_error", lambda: calls.append(1)):\n'
	 '    r = hooked(lambda: make_records([{"doctype": TREE, "title": None}]))\n'
	 '[r, calls]', "run"),
	("b5e records in another language",
	 'frappe.local.lang = "de"\n'
	 'try:\n    r = hooked(lambda: make_records([{"doctype": "M5 Order", "amount": 1}, {"doctype": TREE, "title": "b5e de", "parent_m5_tree": "b5e keins"}]))\n'
	 'finally:\n    frappe.local.lang = "en"\n'
	 'r', "run"),
]
COLD_WARM |= {"b5e records a company's departments"}

# ---- 2. genders and salutations ---------------------------------------------------------------------
_EMPTY = 'frappe.db.sql("delete from tabGender"); frappe.db.sql("delete from tabSalutation")'
_NAMES = 'names = lambda dt, f: sql5e(f"select name, {f}, owner, modified_by, docstatus, idx from `tab{dt}` order by creation, name")\n'
FIXTURES = [
	("b5e fixtures _", '[install_fixtures._(x) for x in ("Mr", "", None, 5, ["a"])] + [out(lambda: install_fixtures._()), out(lambda: install_fixtures._("a", "b")), out(lambda: install_fixtures._(string="x"))]', "run"),
	("b5e fixtures on an empty site", _NAMES +
	 '[hooked(install_fixtures.update_genders), hooked(install_fixtures.update_salutations), names("Gender", "gender"), names("Salutation", "salutation"), pending()]', "run"),
	("b5e fixtures again", _NAMES +
	 '[hooked(f) for f in (install_fixtures.update_genders, install_fixtures.update_genders, install_fixtures.update_salutations, install_fixtures.update_salutations)]'
	 ' + [names("Gender", "gender"), names("Salutation", "salutation")]', "run"),
	("b5e fixtures as others and in German", _NAMES +
	 'def go(user, lang):\n'
	 '    frappe.db.sql("delete from tabGender where name in (\'Female\', \'Other\')"); frappe.db.sql("delete from tabSalutation where name=\'Dr\'")\n'
	 '    frappe.local.lang = lang\n'
	 '    try:\n        return as_user(user, lambda: [hooked(install_fixtures.update_genders), hooked(install_fixtures.update_salutations), names("Gender", "gender")])\n'
	 '    finally:\n        frappe.local.lang = "en"\n'
	 '[go(u, l) for u, l in ((CLERK, "de"), ("Guest", "en"), (ADMIN, "de"))]', "run"),
	("b5e fixtures statements", 'install_fixtures.update_genders(); install_fixtures.update_salutations()', "run"),
	("b5e fixtures documents",
	 'def go(dt, f, v):\n'
	 '    d = frappe.new_doc(dt); d.set(f, v)\n'
	 '    r = [out(lambda: d.insert().name), mlog()]\n'
	 '    return [*r, type(d).__module__, type(d).__qualname__, out(lambda: frappe.rename_doc(dt, v, v + "2")), out(lambda: frappe.delete_doc(dt, "b5e g2")), mlog()]\n'
	 '[go("Gender", "gender", "b5e g"), go("Salutation", "salutation", "b5e g"), go("Gender", "gender", None)]', "run"),
]
SETUP |= {"b5e fixtures on an empty site": _EMPTY, "b5e fixtures statements": _EMPTY}
COLD_WARM |= {"b5e fixtures on an empty site"}

# ---- 3. global search settings ----------------------------------------------------------------------
_ROWS = '\nrows = lambda: sql5e("select idx, document_type, parentfield, parenttype, parent, owner, docstatus from `tabGlobal Search DocType` order by idx")\n'
_HOOKS = (
	'def with_hooks(by_app, fn, domains=()):\n'
	'    """Those hooks of those apps alone, and those active domains, for one call."""\n'
	'    frappe.get_hooks("doc_events")   # both have read the hooks before there is an app that is none\n'
	'    with patched(frappe, "get_active_domains", lambda: list(domains)):\n'
	'        return with_gs5e(by_app, True, fn)\n'
)
SEARCH = [
	("b5e search reset", _ROWS +
	 'rraw().hset(f"{frappe.conf.db_name}|global_search", mapping={"search_priorities": pickle.dumps(["x"], protocol=5), "other": pickle.dumps(1, protocol=5)})\n'
	 '[realtime(lambda: hooked(gss.update_global_search_doctypes)), rows(), rstate("global_search"), gss.get_doctypes_for_global_search(), rstate("global_search"),'
	 ' sql5e("select field, value from tabSingles where doctype=\'Global Search Settings\' and field not in (\'modified\', \'creation\') order by field")]', "run"),
	# HRMS puts three at 19 to 21, in front of ERPNext's (hrms/hooks.py global_search_doctypes)
	("b5e search order of the apps", _ROWS + _HOOKS +
	 'd = lambda dt, i=None: {"doctype": dt} if i is None else {"doctype": dt, "index": i}\n'
	 'go = lambda by_app, domains=(): [with_hooks(by_app, lambda: hooked(gss.update_global_search_doctypes), domains), rows()]\n'
	 '[go({"a": {"Default": [d("Note", 0), d("ToDo", 1), d("Event", 2)]}, "b": {"Default": [d("M5 Order", 1), d("M5 Note", 1)]}}),\n'
	 ' go({"a": {"Default": [d("Note", 5), d("B5E Gone", 0), d("ToDo", -1), d("Event")]}, "b": {}, "c": None, "": {"Default": [d("M5 Order")]}}),\n'
	 ' go({"a": {"Default": [d("Note", 0)], "Education": [d("ToDo", 0)], "Retail": [d("Event", 0)]}}, ("Education", "", None)),\n'
	 ' go({"a": {"Default": [d("Note", 0)], "Default ": [d("ToDo", 0)]}}), go({"a": {"Other": [d("Note", 0)]}}), go({})]', "run"),
	("b5e search refused", _ROWS + _HOOKS +
	 'go = lambda *dts: [with_hooks({"a": {"Default": [{"doctype": dt} for dt in dts]}}, lambda: hooked(gss.update_global_search_doctypes)), rows(), mlog(), rstate("global_search")]\n'
	 '[go("Note", "User", "DocType", "User"), go("Note", "ToDo", "Note", "Note", "ToDo"), go("Note", None), out(lambda: with_hooks({"a": {"Default": [{"index": 1}, {}]}}, gss.update_global_search_doctypes)),'
	 ' out(lambda: with_hooks({"a": {"Default": [{"doctype": "Note", "index": "1"}]}}, gss.update_global_search_doctypes))]', "run"),
	("b5e search as others and in German", _ROWS +
	 'def go(user, lang, fn):\n'
	 '    frappe.local.lang = lang\n'
	 '    try:\n        return realtime(lambda: seen.append([user, as_user(user, lambda: [out(fn), mlog()]), rows()]))\n'
	 '    finally:\n        frappe.local.lang = "en"\n'
	 'seen = []\n'
	 '[go(u, l, gss.update_global_search_doctypes) for u, l in ((CLERK, "de"), ("Guest", "en"))] + [go(u, "en", gss.reset_global_search_settings_doctypes) for u in (ADMIN, CLERK, "Guest")] + seen', "run"),
	("b5e search settings saved", _ROWS +
	 'def go(*dts):\n'
	 '    frappe.clear_messages()\n'
	 '    s = frappe.get_doc("Global Search Settings"); s.allowed_in_global_search = []\n'
	 '    for dt in dts: s.append("allowed_in_global_search", {"document_type": dt})\n'
	 '    rraw().hset(f"{frappe.conf.db_name}|global_search", "search_priorities", pickle.dumps(["x"], protocol=5)); frappe.local.cache.clear()\n'
	 '    return [out(lambda: s.save().name), mlog(), rows(), rstate("global_search")]\n'
	 '[go("Note", "ToDo"), go("Note", "Note", "User"), go("ToDo", "Note", "ToDo", "Note"), go(), go("Has Role"), go("B5E Gone"), go(None)]', "run"),
	("b5e search show_message",
	 '[realtime(lambda: gss.show_message(p, m)) for p, m in ((1, "x"), (3, None), ("a", "ä<b>"))] + [as_user(CLERK, lambda: realtime(lambda: gss.show_message(2, "y")))]', "run"),
	("b5e search statements", 'gss.update_global_search_doctypes()', "run"),
]
COLD_WARM |= {"b5e search reset", "b5e search statements"}

# ---- the step of a save that a User's keys need: Password fields (document.py:3486-3506) -------------
PASSWORDS = [
	("b5e a password field saved, changed, left and emptied",
	 'auth = lambda: [list(r) for r in frappe.db.sql("select doctype, name, fieldname, encrypted, length(password) > 20 from `__Auth` where name like %s order by name, fieldname", ("b5e pw%",))]\n'
	 'held = lambda d: [d.secret, out(lambda: d.get_password("secret", raise_exception=False)), frappe.db.sql("select secret from `tabM5 Form Doc` where name=%s", d.name), auth()]\n'
	 'd = frappe.get_doc({"doctype": "M5 Form Doc", "title": "b5e pw", "secret": "made up one"}).insert()\n'
	 'r = [held(d)]\n'
	 'for v in ("*" * 11, "made up two", "", None, "x"):\n'
	 '    d = frappe.get_doc("M5 Form Doc", "b5e pw"); d.secret = v; d.save(); r.append(held(d))\n'
	 'd = frappe.get_doc({"doctype": "M5 Form Doc", "title": "b5e pw none"}).insert(); r.append([held(d), out(lambda: d.get_password("secret"))])\n'
	 'frappe.delete_doc("M5 Form Doc", "b5e pw"); r.append(auth())\nr', "run"),
	("b5e a password field and the flags of the save",
	 'auth = lambda: [list(r) for r in frappe.db.sql("select doctype, name, fieldname, encrypted from `__Auth` where name like %s order by name, fieldname", ("b5e pw%",))]\n'
	 'r = []\n'
	 'for flag in ("ignore_save_passwords", "in_import"):\n'
	 '    for value in (True, ["secret"], ["other"]):\n'
	 '        d = frappe.get_doc({"doctype": "M5 Form Doc", "title": f"b5e pw {len(r)}", "secret": "made up"}); d.flags[flag] = value\n'
	 '        r.append([flag, value, out(d.insert) and d.secret, auth()])\nr', "run"),
]

# ---- 6. export_path ---------------------------------------------------------------------------------
PATHS = [
	("b5e export_path",
	 'short = lambda p: p.replace(os.path.dirname(frappe.__file__), "<frappe>", 1).split("/apps/")[-1]\n'
	 'go = lambda *a, **k: out(lambda: short(export_path(*a, **k)))\n'
	 '[go("Core"), go("QA M5"), go("Desk", "My Side Bar"), go("QA M5", title="Leave-Man AGE"), go("QA M5", ""), go("QA M5", None), go("qa m5"), go("B5E Gone"), go(""), go(None), go("QA M5", "ä/../b"),'
	 ' go("QA M5", 5), go(), go("Core", "a", "b")]', "run"),
]

# ---- 4. get_events: the cases batch 5a did not have ---------------------------------------------------
_EVENTS = (
	'from frappe.desk.doctype.event.event import get_events\n'
	'def event5eb(name, starts, ends=None, **kw):\n'
	'    ins("Event", f"b5e-{name}", subject=f"b5e {name}", starts_on=starts, ends_on=ends, **{"event_type": "Public", "status": "Open", "repeat_this_event": 0, "send_reminder": 0, **kw})\n'
	'def show(*a, **kw):\n'
	'    r = get_events(*a, **kw)\n'
	'    return [type(r).__name__, [[type(e).__name__, list(e.items())] for e in r if e.name.startswith("b5e")]]\n'
	'def when(*a, **kw):\n'
	'    return [[e.name[4:], str(e.starts_on), str(e.ends_on), str(e.original_starts_on), str(e.original_ends_on)] for e in get_events(*a, **kw) if e.name.startswith("b5e")]\n'
	'rep = lambda on, **kw: {"repeat_this_event": 1, "repeat_on": on, **kw}\n'
)
EVENTS = [
	("b5e events one of each", _EVENTS +
	 'event5eb("plain", "2026-03-10 09:00:00", "2026-03-11 10:30:00", color="#fff", description="<b>d</b>", all_day=1); event5eb("open end", "2026-03-10 09:00:00")\n'
	 'event5eb("daily", "2026-03-01 08:15:00", "2026-03-01 09:00:00", **rep("Daily", repeat_till="2026-03-12"))\n'
	 '[show("2026-03-10", "2026-03-11"), [e.starts for e in get_events("2026-03-10", "2026-03-10") if e.name.startswith("b5e")]]', "run"),
	("b5e events repeated", _EVENTS +
	 'for on in ("Daily", "Weekly", "Monthly", "Quarterly", "Half Yearly", "Yearly", "Hourly", None, ""):\n'
	 '    event5eb(f"{on}", "2025-08-31 22:30:00", "2025-09-02 01:00:00", **rep(on, monday=1, thursday=1))\n'
	 '    event5eb(f"{on} no end", "2026-01-30 00:00:00", **rep(on, sunday=1))\n'
	 '[[r, when(*r)] for r in (("2026-02-01", "2026-03-31"), ("2026-02-28", "2026-02-28"), ("2025-08-31", "2025-08-31"), ("2025-09-01", "2025-12-31"),'
	 ' ("2026-08-30", "2026-09-02"), ("2028-02-01", "2028-03-02"), ("2025-08-01", "2025-08-30"), ("2026-03-31", "2026-02-01"))]', "run"),
	("b5e events repeat_till", _EVENTS +
	 'for on in ("Daily", "Weekly", "Monthly", "Yearly"):\n'
	 '    for till in ("2026-03-09", "2026-03-10", "2026-03-11", "2026-03-15", None):\n'
	 '        event5eb(f"{on} {till}", "2026-02-10 10:00:00", "2026-02-13 11:00:00", **rep(on, tuesday=1, wednesday=1, repeat_till=till))\n'
	 '[[r, when(*r)] for r in (("2026-03-10", "2026-03-20"), ("2026-03-01", "2026-03-10"), ("2026-03-15", "2026-03-15"))]', "run"),
	("b5e events the edges of the range", _EVENTS +
	 'for i, (a, b) in enumerate((("2026-03-09 23:59:59", "2026-03-10 00:00:00"), ("2026-03-01 00:00:00", "2026-03-31 00:00:00"), ("2026-03-12 00:00:00", None), ("2026-03-12 23:59:59", "2026-03-20 00:00:00"),'
	 ' ("2026-03-13 00:00:00", "2026-03-14 00:00:00"), ("2026-03-01 00:00:00", None), ("2026-03-11 10:00:00", "2026-03-10 09:00:00"))):\n'
	 '    event5eb(i, a, b); event5eb(f"{i} closed", a, b, status="Closed")\n'
	 'import datetime\n'
	 '[when("2026-03-10", "2026-03-12"), when(datetime.date(2026, 3, 10), datetime.datetime(2026, 3, 12, 5)), when("2026-03-10 23:00:00", "2026-03-12"), when("2026-03-12", "2026-03-10"), when(None, None)]', "run"),
	("b5e events who sees them", _EVENTS +
	 'for user in (ADMIN, CLERK, OTHER):\n'
	 '    for kind in ("Public", "Private", "Cancelled"):\n'
	 '        event5eb(f"{kind} {user}", "2026-03-10 09:00:00", event_type=kind, owner=user)\n'
	 'event5eb("shared", "2026-03-10 10:00:00", event_type="Private"); ins("DocShare", "b5e-ds1", share_doctype="Event", share_name="b5e-shared", user=CLERK, read=0, write=0)\n'
	 'event5eb("everyone", "2026-03-10 11:00:00", event_type="Private"); ins("DocShare", "b5e-ds2", share_doctype="Event", share_name="b5e-everyone", everyone=1, read=1)\n'
	 'event5eb("invited", "2026-03-10 12:00:00", event_type="Private"); ins("Event Participants", "b5e-ep", parent="b5e-invited", parenttype="Event", parentfield="event_participants", idx=1, email=CLERK)\n'
	 'names = lambda **kw: [e[0] for e in when("2026-03-10", "2026-03-10", **kw)]\n'
	 '[[u, as_user(u, lambda: [names(), *([out(lambda: names(user=x)), mlog()] for x in (u, ADMIN, CLERK, "nobody@example.com", ""))])] for u in (ADMIN, CLERK, OTHER, "Guest")]', "run"),
	("b5e events for_reminder and filters", _EVENTS +
	 'for i in range(4):\n'
	 '    event5eb(i, f"2026-03-1{i} 09:00:00", send_reminder=i % 2, color="red" if i > 1 else None, event_category="Meeting" if i else "Event")\n'
	 'ins("Event Participants", "b5e-ep1", parent="b5e-1", parenttype="Event", parentfield="event_participants", idx=1, email=CLERK, reference_doctype="User", reference_docname=CLERK)\n'
	 'go = lambda **kw: out(lambda: [e[0] for e in when("2026-03-01", "2026-03-31", **kw)])\n'
	 '[go(for_reminder=r) for r in (True, 1, "0", 0, None)] + [go(filters=f) for f in ([["Event", "color", "=", "red"]], json.dumps({"event_category": "Meeting"}), {"color": ["is", "set"]}, "[]", "", {},'
	 ' [["Event Participants", "email", "=", CLERK]], [["Event", "event_category", "in", ["Event"]], ["Event", "send_reminder", "=", 0]], "junk", [["Event", "b5e", "=", 1]])]'
	 ' + [as_user(CLERK, lambda: go(filters={"color": "red"})), as_user("Guest", lambda: go(filters={"color": "red"}))]', "run"),
	("b5e events statements", 'from frappe.desk.doctype.event.event import get_events\n'
	 '[get_events("2026-03-10", "2026-03-11"), get_events("2026-03-10", "2026-03-11", for_reminder=True), get_events("2026-03-10", "2026-03-11", filters={"color": "red"}), as_user(CLERK, lambda: get_events("2026-03-10", "2026-03-11"))]', "run"),
	("b5e events headers",
	 'def go(path, method, **form):\n'
	 '    frappe.local.response_headers = None\n'
	 '    r = at_path(path, lambda: len(frappe.call("frappe.desk.doctype.event.event.get_events", **frappe.form_dict)) >= 0, form, method)\n'
	 '    h = getattr(frappe.local, "response_headers", None)\n'
	 '    return [r, h.get("Cache-Control") if h else None]\n'
	 '_P = "/api/method/frappe.desk.doctype.event.event.get_events"\n'
	 '[go(p, m, start="2026-03-10", end="2026-03-11") for p in (_P, "/api/v2/method/" + _P[12:], "/api/v2/method/Event/get_events") for m in ("GET", "POST")]', "run"),
]
ALL_STATEMENTS |= {"b5e events statements"}

# ---- clear_cache(doctype=), which a Kanban Board's on_change calls ------------------------------------
_CLEARS = 'from frappe.model.utils.user_settings import clear_user_settings_cache\n'
CLEARS = [
	("b5e clear_cache of a child table",
	 'with seeded("M5 Order Item", "M5 Order", "M5 Toggle") as gone:\n    r = [cleared(lambda: frappe.clear_cache(doctype="M5 Order Item")), gone()]\nr', "run"),
	("b5e clear_cache of a parent",
	 'with seeded("M5 Order", "M5 Order Item", "M5 Toggle") as gone:\n    r = [cleared(lambda: frappe.clear_cache(doctype="M5 Order")), gone()]\nr', "run"),
	("b5e clear_cache of other names",
	 'r = []\n'
	 'for dt in ("DocType", "User", "Kanban Board", "Has Role", "B5E Gone", "m5 order", "M5 Order*", "M5 ?rder", "[MN]5 Order"):\n'
	 '    with seeded("M5 Order", "M5 Order Item", "User", "DocType", "Kanban Board") as gone:\n        r.append([dt, cleared(lambda: frappe.clear_cache(doctype=dt)), gone()])\nr', "run"),
	("b5e clear_cache in a Custom Field's table",
	 'ins("Custom Field", "b5e-cf", dt="M5 Toggle", fieldname="b5e_rows", fieldtype="Table", options="M5 Order Item", label="x")\n'
	 'def go():\n    with seeded("M5 Order Item", "M5 Toggle") as gone:\n        return [cleared(lambda: frappe.clear_cache(doctype="M5 Order Item")), gone()]\n'
	 'r = [go()]\nfrappe.flags.in_install = "b5e"\ntry:\n    r.append(go())\nfinally:\n    frappe.flags.in_install = None\nr', "run"),
	# again when the transaction ends, either way; and with what was filled in between
	("b5e clear_cache and the transaction's end",
	 'r = []\n'
	 'for which in ("after_commit", "after_rollback"):\n'
	 '    with seeded("M5 Order Item", "M5 Order", "M5 Toggle") as gone:\n'
	 '        frappe.clear_cache(doctype="M5 Order Item"); first = gone(); n = pending()\n'
	 '        r.append([which, first, n, cleared(lambda: callbacks5e(which)), gone(), cleared(lambda: callbacks5e(which)), gone(), pending()])\n'
	 '    getattr(frappe.db, "after_commit").reset(); getattr(frappe.db, "after_rollback").reset()\nr', "run"),
	("b5e clear_cache in the process",
	 'class Fake: pass\n'
	 'r = []\n'
	 'for dt in ("M5 Toggle", "DocType"):\n'
	 '    frappe.get_meta("M5 Toggle"); frappe.get_doc(dict(doctype="M5 Toggle")); l = frappe.local\n'
	 '    l.role_permissions = {"x": 1}; l.system_settings = "x"; l.website_settings = "x"; l.valid_columns = {"M5 Toggle": ["x"], "M5 Order": ["y"]}; l.request_cache["b5e"] = {"x": 1}\n'
	 '    before = frappe.get_meta("M5 Toggle"); n = frappe.client_cache.get_value("metadata_version")\n'
	 '    r.append([out(lambda: frappe.clear_cache(doctype=dt)), l.role_permissions, hasattr(l, "system_settings") and l.system_settings == "x", hasattr(l, "website_settings") and l.website_settings == "x",'
	 ' sorted(l.valid_columns), "b5e" in l.request_cache, frappe.get_meta("M5 Toggle") is before, "M5 Toggle" in frappe.controllers.get(l.site, {}), "M5 Order" in frappe.controllers.get(l.site, {}),'
	 ' len(frappe.client_cache.get_value("metadata_version")), frappe.client_cache.get_value("metadata_version") == n])\n'
	 '    l.valid_columns = {}\nr', "run"),
	("b5e clear_cache sees a new row",
	 'frappe.get_meta("M5 Toggle")\n'
	 'ins("Property Setter", "b5e-ps", doc_type="M5 Toggle", doctype_or_field="DocType", property="title_field", property_type="Data", value="b5e")\n'
	 'try:\n'
	 '    r = [frappe.get_meta("M5 Toggle").title_field]\n'
	 '    frappe.clear_cache(doctype="M5 Toggle"); r.append(frappe.get_meta("M5 Toggle").title_field)\n'
	 'finally:\n'
	 '    frappe.db.sql("delete from `tabProperty Setter` where name=\'b5e-ps\'"); frappe.clear_cache(doctype="M5 Toggle")\n'
	 'r + [frappe.get_meta("M5 Toggle").title_field]', "run"),
	("b5e clear_cache statements", 'frappe.clear_cache(doctype="M5 Order Item")', "run"),
	("b5e clear_doctype_cache alone",
	 'from frappe.cache_manager import clear_controller_cache, clear_doctype_cache, doctype_cache_keys, reset_metadata_version\n'
	 'def go(fn):\n    with seeded("M5 Order Item", "M5 Order") as gone:\n        return [cleared(fn), gone()]\n'
	 '[doctype_cache_keys, go(lambda: clear_doctype_cache("M5 Order Item")), go(lambda: clear_controller_cache("M5 Order")), go(lambda: len(reset_metadata_version())),'
	 ' go(lambda: frappe.client_cache.erase_persistent_caches(doctype="x")), go(lambda: frappe.client_cache.erase_persistent_caches()), go(lambda: frappe.client_cache.delete_keys("document_cache::M5 Order"))]', "run"),
	("b5e clear_user_settings_cache", _CLEARS +
	 'r = []\n'
	 'for dt in ("M5 Order", "M5 Order Item", "B5E Gone", "", "M5 Order::Administrator", None):\n'
	 '    with seeded("M5 Order", "M5 Order Item") as gone:\n        r.append([dt, out(lambda: clear_user_settings_cache(dt)), gone()[1]["_user_settings"]])\n'
	 'r + [out(lambda: clear_user_settings_cache("M5 Order")), sql5e("select count(*) from __UserSettings where doctype=\'M5 Order\'") == sql5e("select count(*) from __UserSettings where doctype=\'M5 Order\'")]', "run"),
]
ALL_STATEMENTS |= {"b5e clear_cache statements"}

# ---- defaults, which a User's save sets --------------------------------------------------------------
_DEF = (
	'import frappe.defaults as fd\n'
	'rows = lambda: sql5e("select parent, parenttype, parentfield, defkey, defvalue, owner from tabDefaultValue where defkey like \'b5e%\' or parent like \'b5e%\' order by parent, defkey, defvalue, parenttype")\n'
)
DEFAULTS = [
	("b5e defaults set", _DEF +
	 'go = lambda *a, **k: [out(lambda: fd.set_default(*a, **k)), rows()]\n'
	 '[go("b5e_a", "1", CLERK), go("b5e_a", "2", CLERK), go("b5e_a", "2", CLERK), go("b5e_a", None, CLERK), go("b5e_a", "3", CLERK, "User"), go("b5e_a", 5, "__default"), go("b5e_a", "", "__default"),'
	 ' go("b5e B", "x", "__global"), go("b5e_a", None, "__default"), go("b5e_a", "4", CLERK, None), go("b5e_a")]', "run"),
	("b5e defaults add and clear", _DEF +
	 'def go(**kw):\n'
	 '    frappe.db.sql("delete from tabDefaultValue where defkey like \'b5e%\'")\n'
	 '    for key, value, parent, ptype in (("b5e_a", "1", CLERK, None), ("b5e_a", "2", CLERK, "User Permission"), ("b5e_b", "1", CLERK, None), ("b5e_a", "1", OTHER, None), ("b5e_a", "1", "__default", None)):\n'
	 '        fd.add_default(key, value, parent, ptype)\n'
	 '    before = rows()\n'
	 '    return [before, kw, out(lambda: fd.clear_default(**kw)), rows()]\n'
	 '[go(**kw) for kw in (dict(key="b5e_a"), dict(key="b5e_a", parent=CLERK), dict(key="b5e_a", value="1"), dict(key="b5e_a", parenttype="User Permission"), dict(key="b5e_a", parent=["x"]), dict(name="b5e"), dict(), dict(value="b5e v"),'
	 ' dict(key="b5e_b", parent=CLERK, value="1", parenttype="__default"))]', "run"),
	("b5e defaults and the caches", _DEF +
	 'k = rraw(); db = frappe.conf.db_name\n'
	 'hashes = ("roles", "user_permissions", "bootinfo", "home_page"); keys = [f"defaults::{x}" for x in (CLERK, OTHER, "__default", "__global")]; own = [f"user:{x}:b5e" for x in (CLERK, OTHER)]\n'
	 'def left(): return [[h, sorted(f.decode() for f in k.hkeys(f"{db}|{h}") if f.decode() in (CLERK, OTHER))] for h in hashes] + [[x, b"b5e-old" in (k.get(f"{db}|{x}") or b"")] for x in (*keys, *own)]\n'
	 '# the real values with a mark: a clearing of the whole site reads some of them again\n'
	 'def mark(x):\n    frappe.db.get_default("b5e", x.split("::")[1]); v = pickle.loads(k.get(f"{db}|{x}")); v["b5e-old"] = "1"; forget(x); k.set(f"{db}|{x}", pickle.dumps(v, protocol=5))\n'
	 'r = []\n'
	 'for fn in (lambda: fd.set_default("b5e_a", "1", CLERK), lambda: fd.set_default("b5e_a", "1", CLERK), lambda: fd.add_default("b5e_a", "1", CLERK), lambda: fd.clear_default("b5e_a", parent=CLERK), lambda: fd.clear_default("b5e_none", parent=CLERK),'
	 ' lambda: fd.set_default("b5e_a", "1", "__default"), lambda: fd.clear_default("b5e_a", parent="__default"), lambda: fd.set_default("b5e_a", "1", "__global"), lambda: fd.clear_default("b5e_a"), lambda: fd._clear_cache(CLERK), lambda: fd._clear_cache("__default")):\n'
	 '    [k.hset(f"{db}|{h}", u, pickle.dumps({}, protocol=5)) for h in hashes for u in (CLERK, OTHER)]; [k.set(f"{db}|{x}", pickle.dumps("b5e-old", protocol=5)) for x in own]; [mark(x) for x in keys]\n'
	 '    try:\n        r.append([left(), out(fn), left()])\n'
	 '    finally:\n        [forget_hash(x) for x in (*hashes, *own)]; [forget(x) for x in keys]\nr', "run"),
	("b5e defaults statements", _DEF + 'fd.set_default("b5e_a", "1", CLERK); fd.set_default("b5e_a", "2", CLERK); fd.add_default("b5e_a", "2", CLERK, "x"); fd.clear_default("b5e_a", parent=CLERK); fd.clear_default("b5e_a", "2", CLERK, None, "x")', "run"),
]

# ---- 7. quick_kanban_board --------------------------------------------------------------------------
KANBAN = [
	# project.py:926: quick_kanban_board("Task", board_name, "status", project.name)
	("b5e board of a project", '[quick("ToDo", "b5e p", "status", "PROJ-0001"), quick("M5 Form Doc", "b5e p2", "state", \'a"b\'), quick("M5 Search Doc", "b5e p3", "kind", "")]', "run"),
	("b5e board fields",
	 '[quick(dt, f"b5e {dt} {f}", f) for dt, f in (("ToDo", "status"), ("ToDo", "priority"), ("Note", "public"), ("Event", "event_type"), ("User", "user_type"), ("M5 Order", "party"), ("M5 Order", "items"), ("M5 Order", "b5e"),'
	 ' ("M5 Form Doc", "state"), ("M5 Tree", "kind"), ("Communication", "status"), ("M5 Settings", "x"))]', "run"),
	("b5e board that is wrong",
	 'def go(*a, **k):\n    frappe.clear_messages(); return quick(*a, **k)\n'
	 '[go("ToDo", "b5e same", "status"), go("ToDo", "b5e same", "priority"), go("B5E Gone", "b5e g", "status"), go("ToDo", "", "status"), go("ToDo", None, "status"), go("ToDo", "b5e n", None), go(None, "b5e n2", "status"),'
	 ' go("ToDo", "b5e <b>x</b>", "status"), go("ToDo", "b5e " + "x" * 150, "status"), go(doctype="Note", board_name="b5e kw", field_name="notify_on_login")]', "run"),
	("b5e board as others",
	 'def go(u, dt):\n    frappe.clear_messages(); return quick(dt, f"b5e {u} {dt}", "status" if dt == "ToDo" else "state", user=u)\n'
	 '[go(u, dt) for u in (CLERK, OTHER, "Guest", WEB) for dt in ("ToDo", "M5 Form Doc")]', "run"),
	("b5e board hooks and callbacks",
	 'r = [hooked(lambda: kb.quick_kanban_board("ToDo", "b5e h", "status").name), pending()]\nr', "run"),
	("b5e board clears the caches",
	 'r = []\n'
	 'READS = ("server_script_map", "defaults::", "db_tables", "active_domains", "domain_restricted", "assignment_rule", "active_modules", "global_search", "table_columns", "flow_doctype", "doctype_has_tags", "masked_fields", "dynamic_link_map", "notification_count", "doctype_form_meta")\n'
	 'with seeded("M5 Form Doc", "M5 Form Item", "ToDo", reads=READS) as gone:\n'
	 '    doc = [None]\n'
	 '    def make(): doc[0] = kb.quick_kanban_board("M5 Form Doc", "b5e c", "state")\n'
	 '    r.append([cleared(make), gone()])\n'
	 '    def save():\n        doc[0].show_labels = 1; doc[0].save()\n'
	 '    r.append([cleared(save), gone()])\n'
	 '    r.append([cleared(lambda: doc[0].save()), gone()])\n'
	 '    r.append([cleared(lambda: doc[0].delete()), gone()])\nr', "run"),
	("b5e board default fields",
	 'dts = ("ToDo", "Note", "Event", "User", "Communication", "File", "M5 Order", "M5 Order Item", "M5 Form Doc", "M5 Tree", "M5 Toggle", "M5 Search Doc", "DocType", "Kanban Board", "Role", "Contact", "M5 Settings", "Language")\n'
	 '[[dt, *(out(lambda: f(dt)) for f in (kb.default_title_field, kb.default_image_field, kb.default_card_fieldnames, kb.default_preview_fieldnames, kb.default_group_by_fieldnames))] for dt in dts]', "run"),
	("b5e board document",
	 'def go(insert=True, **kw):\n'
	 '    frappe.clear_messages()\n'
	 '    d = frappe.new_doc("Kanban Board"); d.update({"reference_doctype": "M5 Form Doc", "field_name": "state", **kw})\n'
	 '    return [out(lambda: whole5e(d.insert())), mlog()]\n'
	 '[go(kanban_board_name="b5e d1"), go(kanban_board_name="b5e d2", title_field="amount", image_field="x", card_fields=[{"fieldname": "party", "label": "P"}], columns=[{"column_name": "a", "status": "Archived", "indicator": "Red"}]),'
	 ' go(kanban_board_name="b5e d3", columns=[{"column_name": ""}]), go(kanban_board_name="b5e d4", reference_doctype=None), go(kanban_board_name="b5e d5", reference_doctype="B5E Gone"),'
	 ' go(kanban_board_name="b5e d6", is_standard="Yes", module="QA M5"), go(kanban_board_name="b5e d7", use_kanban_v2=0, private=1), go(kanban_board_name="b5e d8", filters="junk")]', "run"),
	("b5e board in_import",
	 'frappe.flags.in_import = 1\ntry:\n'
	 '    d = frappe.new_doc("Kanban Board"); d.update({"kanban_board_name": "b5e i", "reference_doctype": "ToDo", "field_name": "status"}); r = [out(lambda: whole5e(d.insert())), mlog()]\n'
	 'finally:\n    frappe.flags.in_import = None\nr', "run"),
	("b5e board standard",
	 'def board(name, **kw):\n'
	 '    ins("Kanban Board", name, **{"kanban_board_name": name, "reference_doctype": "ToDo", "field_name": "status", "is_standard": "Yes", "module": "QA M5", "use_kanban_v2": 1, "private": 0, **kw}); return frappe.get_doc("Kanban Board", name)\n'
	 'def go(fn):\n    frappe.clear_messages(); return [out(fn), mlog()]\n'
	 'def change(d, **kw):\n    d.update(kw); d.save(); return whole5e(d)\n'
	 'r = [go(lambda: change(board("b5e s1"), show_labels=1)), go(lambda: change(board("b5e s2"), is_standard="No")), go(lambda: change(board("b5e s3", is_standard="No"), is_standard="Yes")),'
	 ' go(lambda: board("b5e s4").delete()), go(lambda: board("b5e s5", is_standard="No").delete()), go(lambda: frappe.rename_doc("Kanban Board", board("b5e s6").name, "b5e s6b")),'
	 ' go(lambda: frappe.rename_doc("Kanban Board", board("b5e s7", is_standard="No").name, "b5e s7b"))]\n'
	 # with in_migrate the checks run, and nothing is written, as the site is not in developer mode
	 'frappe.flags.in_migrate = True\ntry:\n'
	 '    r += [go(lambda: change(board("b5e m1"), show_labels=1)), go(lambda: change(board("b5e m2", is_standard="No"), is_standard="Yes")), go(lambda: change(board("b5e m3"), module=None)), go(lambda: change(board("b5e m4"), private=1)),'
	 ' go(lambda: change(board("b5e m5"), use_kanban_v2=0)), go(lambda: change(board("b5e m6"), is_standard="No")), go(lambda: board("b5e m7").delete())]\n'
	 'finally:\n    frappe.flags.in_migrate = False\nr', "run"),
	("b5e board who may",
	 'ins("Kanban Board", "b5e w1", kanban_board_name="b5e w1", reference_doctype="ToDo", field_name="status", private=1, owner=CLERK)\n'
	 'ins("Kanban Board", "b5e w2", kanban_board_name="b5e w2", reference_doctype="ToDo", field_name="status", private=0, owner=OTHER)\n'
	 '[[u, as_user(u, lambda: [out(lambda: sorted(d.name for d in frappe.get_list("Kanban Board", filters={"name": ["like", "b5e%"]}))),'
	 ' *([frappe.has_permission("Kanban Board", p, n) for p in ("read", "write", "create", "delete")] for n in ("b5e w1", "b5e w2"))])] for u in (ADMIN, CLERK, OTHER, "Guest", WEB)]'
	 ' + [out(lambda: kb.get_permission_query_conditions(u)) for u in (ADMIN, CLERK, "", None, "a\'b")]'
	 ' + [out(lambda: kb.has_permission(frappe._dict(private=p, owner=o), "read", u)) for p in (0, 1, "0", None) for o, u in ((CLERK, CLERK), (CLERK, OTHER), (CLERK, ADMIN))]', "run"),
	("b5e board statements", 'kb.quick_kanban_board("M5 Form Doc", "b5e st", "state", "P").name', "run"),
	("b5e board in German", 'frappe.local.lang = "de"\ntry:\n    r = quick("ToDo", "b5e de", "status")\nfinally:\n    frappe.local.lang = "en"\nr', "run"),
]
COLD_WARM |= {"b5e board of a project", "b5e board statements"}

# ---- 8. add_all_roles_to, and as much of the User controller as a save reaches ------------------------
_VIEW = (
	'def view(d):\n'
	'    """What a User document holds, without its keys and random parts."""\n'
	'    f = ("name", "email", "username", "full_name", "first_name", "last_name", "enabled", "user_type", "role_profile_name", "module_profile", "time_zone", "language", "default_app", "restrict_ip", "thread_notify",'
	' "send_me_a_copy", "allowed_in_mentions", "new_password")\n'
	'    return [{k: d.get(k) for k in f}, [[r.idx, r.role] for r in d.roles], [[r.idx, r.role_profile] for r in d.role_profiles], [[r.idx, r.module] for r in d.block_modules],'
	' [[r.idx, r.provider, len(r.userid or "")] for r in d.social_logins], sorted(d.flags)]\n'
	'def valid(name, **kw):\n'
	'    """User.validate() alone, on fields set as a caller sets them."""\n'
	'    frappe.clear_messages(); d = frappe.get_doc("User", name); d.load_doc_before_save()\n'
	'    for k, v in kw.items(): d.set(k, v)\n'
	'    return [kw, out(d.validate), mlog(), view(d)]\n'
)
USERS = [
	("b5e roles there are", '[sorted(setup_wizard._get_default_roles()), type(setup_wizard._get_default_roles()).__name__, sorted(setup_wizard.AUTOMATIC_ROLES)]', "run"),
	# erpnext/setup/utils.py:235: a role of an app that Administrator has not yet
	("b5e roles for Administrator",
	 'new_role("b5e Role"); new_role("b5e Off", disabled=1); new_role("b5e Website", desk_access=0); drop_roles("Accounts User", "Workspace Manager", "Script Manager")\n'
	 '[out(lambda: add_all_roles_to(ADMIN)), mlog(), user5e(ADMIN), out(lambda: add_all_roles_to(ADMIN)), user5e(ADMIN)["roles"], pending()]', "run"),
	("b5e roles for Administrator, none new", 'add_all_roles_to(ADMIN); frappe.db.sql("delete from `tabPermission Log`"); [out(lambda: add_all_roles_to(ADMIN)), mlog(), user5e(ADMIN)]', "run"),
	("b5e roles hooks", 'new_role("b5e Role")\n[hooked(lambda: add_all_roles_to(ADMIN))]', "run"),
	# erpnext/setup/install.py:32: in after_install, where the job runs at once and no Permission Log is made
	("b5e roles during install",
	 'new_role("b5e Role")\nfrappe.flags.in_install = "erpnext"\n'
	 'try:\n    r = [user_jobs(lambda: add_all_roles_to(ADMIN)), mlog(), user5e(ADMIN)]\nfinally:\n    frappe.flags.in_install = None\nr', "run"),
	("b5e roles jobs", 'new_role("b5e Role")\n[user_jobs(lambda: add_all_roles_to(ADMIN)), user_jobs(lambda: add_all_roles_to("Guest"))]', "run"),
	("b5e roles for others", 'def go(name, user=ADMIN):\n    frappe.clear_messages(); return as_user(user, lambda: [name, user, out(lambda: add_all_roles_to(name)), mlog(), user5e(name)["roles"] if name else None])\n'
	 '[go("Guest"), go("b5e nobody"), go(None), go(""), go(ADMIN, CLERK), go(ADMIN, "Guest"), go(ADMIN, OTHER)]', "run"),
	("b5e roles and the caches",
	 'new_role("b5e Role")\nr = []\n'
	 'mine = {"user:Administrator": 1, "user:Administrator::x": 1, "user:Guest::x": 1, "document_cache::User::b5e": 1, "users_for_mentions": [], "enabled_users": []}\n'
	 'real = [f"defaults::{u}" for u in (ADMIN, CLERK, "__default", "__global")]\n'
	 'hashes = {"bootinfo": {}, "user_recent": [], "roles": ["x"], "user_doc": {}, "lang": "en", "defaults": {}, "user_permissions": {}, "home_page": "x", "linked_with": {}, "desktop_icons": [], "portal_menu_items": [], "user_perm_can_read": [],'
	 ' "has_role:Page": {}, "has_role:Report": {}, "allowed_dashboards": [], "desk_sidebar_items": [], "contacts": []}\n'
	 'k, db = rraw(), frappe.conf.db_name\n'
	 'def seed():\n'
	 '    [k.unlink(f"{db}|{x}") for x in (*mine, *hashes)]; [k.set(f"{db}|{x}", pickle.dumps(v, protocol=5)) for x, v in mine.items()]\n'
	 '    [k.hset(f"{db}|{h}", u, pickle.dumps(v, protocol=5)) for h, v in hashes.items() for u in (ADMIN, CLERK)]\n'
	 '    frappe.local.role_permissions = {}; [(forget(x), frappe.db.get_default("b5e", x.split("::")[1])) for x in real]\n'
	 'gone = lambda: [[x for x in (*mine, *real) if not k.exists(f"{db}|{x}")], [[h, u] for h in hashes for u in (ADMIN, CLERK) if not k.hexists(f"{db}|{h}", u)]]\n'
	 'try:\n'
	 '    seed(); r.append([gone(), cleared(lambda: add_all_roles_to(ADMIN)), gone()])\n'
	 '    before = all_jobs(); seed(); r.append([cleared(lambda: frappe.db.after_commit.run()), gone(), jobs_seen(before)]); wipe_jobs(before)\n'
	 'finally:\n'
	 '    [k.unlink(f"{db}|{x}") for x in (*mine, *hashes)]; [forget(x) for x in real]\n'
	 'r', "run"),
	("b5e roles statements", 'new_role("b5e Role"); add_all_roles_to(ADMIN)', "run"),
	# a type that changes ends the sessions, and stock commits there
	("b5e roles when the type changes",
	 'with kept5e(*usermade(), ("Role", "name like \'b5e%\'")):\n'
	 '    before = all_jobs()\n'
	 '    bare5e(); frappe.db.sql("update tabUser set user_type=\'Website User\' where name=\'Administrator\'")\n'
	 '    for i, u in enumerate((ADMIN, ADMIN, CLERK)):\n'
	 '        frappe.db.sql("insert into tabSessions (user, sid, sessiondata, lastupdate, status) values (%s, %s, \'{}\', now(), \'Active\')", (u, f"b5e-s{i}"))\n'
	 '    new_role("b5e Role")\n'
	 '    r = [realtime(lambda: seen.append(out(lambda: add_all_roles_to(ADMIN)))) for seen in ([],)] + [mlog(), user5e(ADMIN), sql5e("select sid from tabSessions where sid like \'b5e%\'"), pending()]\n'
	 '    frappe.db.sql("delete from tabSessions where sid like \'b5e%\'"); frappe.db.commit(); wipe_jobs(before)\n'
	 'forget("document_cache::User::Administrator")\nr', "run"),
	("b5e roles committed",
	 'with kept5e(*usermade(), ("Role", "name like \'b5e%\'")):\n'
	 '    before = all_jobs(); bare5e(); new_role("b5e Role"); drop_roles("Accounts User"); frappe.db.commit()\n'
	 '    try:\n'
	 '        r = [realtime(lambda: [add_all_roles_to(ADMIN), frappe.db.commit()]), user5e(ADMIN), pending(), [[j[0], j[1]] for j in jobs_seen(before)]]\n'
	 '    finally:\n        wipe_jobs(before)\n'
	 'frappe.clear_cache(user=ADMIN); forget("document_cache::User::Administrator")\nr', "run"),
	("b5e User append add and remove roles", _VIEW +
	 'd = frappe.get_doc("User", ADMIN); n = len(d.roles); d.append_roles("b5e x", "b5e x", d.roles[0].role, None); r = [[x.role for x in d.roles[n:]], [x.idx for x in d.roles[n:]]]\n'
	 'new_role("b5e 1"); new_role("b5e 2")\n'
	 'd = frappe.get_doc("User", ADMIN); r += [out(lambda: d.add_roles("b5e 1", "b5e 2")), user5e(ADMIN)["permission log"], out(lambda: d.remove_roles("b5e 1", "b5e nope")), user5e(ADMIN)["permission log"], [x.role for x in d.roles if x.role.startswith("b5e")]]\n'
	 'r + [out(lambda: d.add_roles("b5e nope")), mlog()]', "run"),
	("b5e User save of Administrator", _VIEW +
	 'def go(**kw):\n'
	 '    frappe.clear_messages(); d = frappe.get_doc("User", ADMIN)\n'
	 '    for k, v in kw.items(): d.set(k, v)\n'
	 '    return [kw, out(lambda: d.save() and None), mlog(), user5e(ADMIN), view(d)]\n'
	 '[go(), go(first_name=" <b>Ad</b>min ", middle_name="<script>x</script>M", last_name="<i>"), go(enabled=0), go(language="de"), go(language=None), go(language="Loading..."), go(time_zone="Asia/Kolkata"), go(time_zone=None),'
	 ' go(allowed_in_mentions=0), go(email=" ADMIN@B5E.example.com "), go(email="x@y.invalid"), go(email="junk"), go(username="m5-clerk"), go(username=" @b5e admin "), go(restrict_ip=" 10.0.0.1 ,10.0.0.2"), go(user_image="x" * 2001),'
	 ' go(default_app="b5e"), go(default_app="frappe"), go(role_profile_name="b5e none"), go(module_profile="b5e none"), go(user_type="b5e none"), go(roles=[]), go(roles=[{"role": "System Manager"}, {"role": "System Manager"}, {"role": None}])]', "run"),
	# the File of a picture is not built in RFrappe; stock says in its Error Log when it cannot make one
	("b5e User picture",
	 'd = frappe.get_doc("User", ADMIN); d.user_image = "/files/b5e none.png"; before = errs5e()\n'
	 '[out(lambda: d.save() and None), errs5e(before)]', "run"),
	("b5e User validate of others", _VIEW +
	 'off = new_role("b5e Off", disabled=1)\n'
	 '[valid(n, **kw) for n, kw in ((CLERK, {}), (OTHER, {}), (WEB, {}), ("Guest", {}), (DISABLED, {}), (CLERK, {"enabled": 0, "thread_notify": 1, "send_me_a_copy": 1}), (DISABLED, {"enabled": 1}), (CLERK, {"roles": []}), (CLERK, {"roles": [{"role": "b5e Off"}, {"role": "M5 Clerk"}]}),'
	 ' (WEB, {"roles": [{"role": "System Manager"}]}), ("Guest", {"roles": [{"role": "System Manager"}, {"role": "Guest"}]}), ("Guest", {"enabled": 0}), (CLERK, {"email": "other@example.com"}), (CLERK, {"social_logins": [{"provider": "frappe", "userid": "x"}, {"provider": "frappe", "userid": "y"}, {"provider": "b5e", "userid": "z"}]}),'
	 ' (CLERK, {"social_logins": []}), (CLERK, {"language": "de", "time_zone": ""}), (CLERK, {"default_app": "qa_m5"}))]', "run"),
	("b5e User usernames", _VIEW +
	 'frappe.db.sql("update tabUser set username=\'b5e_u\' where name=%s", OTHER); frappe.db.sql("update tabUser set username=\'b5e-3\' where name=%s", FOLLOW)\n'
	 'r = [valid(n, **kw) for n, kw in ((CLERK, {"username": "b5e_u"}), (CLERK, {"username": "b5e_u", "first_name": "b5e", "last_name": "u"}), (CLERK, {"username": "b5e_u", "first_name": "B5E U", "last_name": None}), (WEB, {"username": "b5e_u"}), (CLERK, {"username": "@@ "}), (CLERK, {"username": ""}))]\n'
	 'd = frappe.get_doc("User", CLERK)\n'
	 'r + [out(lambda: d.free_username(x)) for x in ("b5e", "b5e_u", "b5e-3", "b5e%")] + [out(lambda: d.username_exists(x)) for x in ("b5e_u", "b5e", None)] + [out(d.suggest_username), mlog()]', "run"),
	("b5e User profiles", _VIEW +
	 'for i, roles in enumerate((("M5 Clerk", "System Manager"), ("System Manager", "Accounts User"))):\n'
	 '    ins("Role Profile", f"b5e rp{i}", role_profile=f"b5e rp{i}")\n'
	 '    [ins("Has Role", f"b5e-hr{i}{j}", parent=f"b5e rp{i}", parenttype="Role Profile", parentfield="roles", idx=j + 1, role=x) for j, x in enumerate(roles)]\n'
	 'ins("Module Profile", "b5e mp", module_profile_name="b5e mp"); [ins("Block Module", f"b5e-bm{i}", parent="b5e mp", parenttype="Module Profile", parentfield="block_modules", idx=i + 1, module=m) for i, m in enumerate(("Core", "Desk"))]\n'
	 'try:\n'
	 '    r = [valid(n, **kw) for n, kw in ((CLERK, {"module_profile": "b5e mp"}), (ADMIN, {"role_profiles": [{"role_profile": "b5e rp0"}]}), (ADMIN, {"role_profile_name": "b5e rp0"}))]\n'
	 'finally:\n    [forget(f"document_cache::Role Profile::b5e rp{i}") for i in range(2)]\nr', "run"),
	("b5e User other methods",
	 'from frappe.core.doctype.user import user as um\n'
	 'd = frappe.get_doc("User", CLERK); a = frappe.get_doc("User", ADMIN)\n'
	 'r = [out(lambda: um.get_restricted_ip_list(frappe._dict(restrict_ip=x))) for x in (None, "", "1.1.1.1", " 1.1.1.1 , 2 ,", " ")]\n'
	 'r += [out(d.has_desk_access), out(a.has_desk_access) != [0, ""], out(d.share_with_self), user5e(CLERK)["shares"], out(a.share_with_self), user5e(ADMIN)["shares"], out(lambda: d.validate_email_type("x")), out(lambda: d.validate_email_type("x@example.com")), mlog()]\n'
	 'r += [out(lambda: d.validate_email_domain(x)) for x in ("a@b.invalid", "a@example.com")] + [out(lambda: a.validate_email_domain("a@b.invalid")), out(a.get_permission_log_options), out(d.password_strength_test), out(lambda: d.set_new_password(None)), out(lambda: d.send_password_notification(None))]\n'
	 'd.roles = []; r += [out(d.has_desk_access), out(d.set_system_user), d.user_type, out(d.check_roles_added)]\n'
	 'd.set("user_emails", [{"email_account": "x"}, {"email_account": "x"}]); r += [out(d.validate_user_email_inbox), mlog()]\nr', "run"),
	("b5e User notification settings",
	 'from frappe.desk.doctype.notification_settings.notification_settings import toggle_notifications as t\n'
	 'q = lambda u: sql5e("select enabled, modified_by, owner from `tabNotification Settings` where name=%s", u)\n'
	 'go = lambda u, by=ADMIN, **kw: as_user(by, lambda: [u, by, kw, out(lambda: t(u, **kw)), mlog(), q(u)])\n'
	 '[go(CLERK), go(CLERK, enable=1), go(CLERK, enable=True), go(CLERK, enable=1, by=CLERK), go(CLERK, by=OTHER), go(CLERK, by=OTHER, ignore_permissions=True), go("b5e nobody"), go("b5e nobody", enable=1), go(DISABLED, enable=0)]', "run"),
]
_BARE = {"b5e roles for Administrator", "b5e roles for Administrator, none new", "b5e roles hooks", "b5e roles during install", "b5e roles jobs", "b5e roles for others", "b5e roles and the caches",
	"b5e roles statements", "b5e User append add and remove roles", "b5e User save of Administrator"}
SETUP |= {k: 'bare5e(ADMIN, "Guest")' for k in _BARE}
# those that commit do it inside `kept5e`; the others must not come to a commit, which stock's end of a session is
SETUP |= {c[0]: 'bare5e(ADMIN, CLERK, OTHER, WEB, CLERK2, "Guest"); frappe.db.sql("delete from tabSessions")'
	for c in (*_qa.ROLES, *USERS) if c[0] not in (*_BARE, "b5e roles when the type changes", "b5e roles committed")}
COLD_WARM |= {"b5e roles for Administrator", "b5e roles statements"}

# QA's cases that also run warm in the same process
COLD_WARM |= {c[0] for g in (_qa.MAKE_RECORDS, _qa.SHAPES, _qa.GLOBAL_SEARCH, _qa.GET_EVENTS, _qa.KANBAN, _qa.ROLES) for c in g
	if c[0].split()[1] in ("MR1", "MR11", "MR27", "GN1", "SL1", "GS1", "GE1", "GE20", "QK1", "QK2", "RL2")}
# These six read a user, his roles or the settings from an empty cache, where RFrappe's own statements
# differ (System Settings, Server Script, User, Has Role, Language): their writes and results are compared.
ALL_STATEMENTS |= {c[0] for c in _qa.GET_EVENTS if c[0].split()[1] not in ("GE4", "GE17", "GE20", "GE22", "GE24", "GE28")}

# The functions of this batch that a request must not reach: `execute_cmd` (handler.py:69-89) by their dotted names.
REQUESTS = [
	("b5e functions that are not whitelisted", 'from frappe.handler import execute_cmd\n'
	 'NOT_FOR_REQUESTS = """desk.page.setup_wizard.install_fixtures._ desk.page.setup_wizard.install_fixtures.update_genders desk.page.setup_wizard.install_fixtures.update_salutations\n'
	 'desk.page.setup_wizard.setup_wizard.make_records desk.page.setup_wizard.setup_wizard.add_all_roles_to desk.doctype.global_search_settings.global_search_settings.update_global_search_doctypes\n'
	 'desk.doctype.sidebar.convert_fixtures.export_path defaults.set_default core.doctype.user.user.create_contact desk.doctype.kanban_board.kanban_board.default_card_fieldnames\n'
	 'desk.doctype.notification_settings.notification_settings.toggle_notifications cache_manager.clear_doctype_cache""".split()\n'
	 'def asked(name):\n'
	 '    frappe.clear_messages()\n'
	 '    try: execute_cmd("frappe." + name)\n'
	 '    except Exception as e: return [name, type(e).__name__, getattr(e, "http_status_code", None), str(e), mlog()]\n'
	 'r = [as_user(u, lambda: [asked(n) for n in NOT_FOR_REQUESTS]) for u in (ADMIN, CLERK, "Guest")]\n'
	 'assert all(x and x[1:3] == ["PermissionError", 403] for y in r for x in y), r\nr', "run"),
]
_GROUPS = (RECORDS, FIXTURES, SEARCH, PASSWORDS, PATHS, EVENTS, CLEARS, DEFAULTS, KANBAN, USERS, REQUESTS,
	_qa.MAKE_RECORDS, _qa.SHAPES, _qa.GLOBAL_SEARCH, _qa.GET_EVENTS, _qa.EVENT_RIGHTS, _qa.KANBAN, _qa.ROLES, _qa.SIDEBAR_FILES)
CASES = []
for _label, _code, _mode in (c for g in _GROUPS for c in g):
	_own = SETUP.get(_label, "")
	SETUP[_label] = "\n".join(filter(None, ("cold5e()" if _label.startswith("qa5e") else "cold5eb()", _own, "metas5c()")))
	CASES.append((_label, _code, _mode))
	if _label not in ALL_STATEMENTS:
		LIFECYCLE_.add(_label)
	if _label in COLD_WARM:
		warm = f"{_label} [warm]"
		CASES.append((warm, _code, _mode))
		if _own:
			SETUP[warm] = _own
		(ALL_STATEMENTS if _label in ALL_STATEMENTS else LIFECYCLE_).add(warm)
assert len({c[0] for c in CASES}) == len(CASES), "duplicate label"

BEFORE_CASE = _5c.BEFORE_CASE + (
	"; [frappe.flags.pop(k, None) for k in ('in_import', 'ignore_update_nsm')]; frappe.local.lang = 'en'"
)

LIFECYCLE = LIFECYCLE_ - ALL_STATEMENTS
