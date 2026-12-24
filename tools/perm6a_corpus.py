"""The corpus of tools/db-diff for BOT-03 batch 6a (defaults, sharing, user permissions):
`tools/db-diff --corpus perm6a_corpus`.

Same format and rules as tools/desk5b_corpus.py, whose PRELUDE, WARM, normalise, keep and BEFORE_CASE this one
extends. Labels: `b6a ` and the slice (a: frappe.defaults and frappe.db.set_default; b: frappe.share,
clear_doctype_map, role.get_users; c: user permissions). Rows are seeded in the case's own transaction and
rolled back with it.

How a write is compared: its answer or error, every column of the rows it left (`rows6`), the message log, the
writes, locking reads and transaction control by full text (LIFECYCLE, as tools/m5-lifecycle compares a step), and
the shared Redis keys it deleted (`gone6`): the case first plants one key of every kind stock can delete there
(USER_HASHES, the maps, the counts, the persistent keys), under names nobody reads, and lists which are gone after.
Reads compare every statement.
"""

import os as _os
import re as _re
import sys as _sys

_sys.path.insert(0, _os.path.dirname(_os.path.abspath(__file__)))
import desk5b_corpus as _5b  # noqa: E402

SCRATCH = _5b.SCRATCH
LOCK_WAIT = _5b.LOCK_WAIT
DUPLICATE = _5b.DUPLICATE
FORGET = {}
SETUP = {}


def normalise(text):
	"""desk5b_corpus.normalise, and the random names of this batch's new rows inside a text: MandatoryError's
	message, a document's repr, the link to a User Permission, the subject of a delete's Comment."""
	text = _5b.normalise(text)
	kinds = "DefaultValue|User Permission|DocShare"
	text = _re.sub(rf"\[({kinds}), [0-9a-v]{{10}}\]", r"[\1, <hash>]", text)
	text = _re.sub(rf"doctype=({kinds}) [0-9a-v]{{10}}>", r"doctype=\1 <hash>>", text)
	text = _re.sub(r"/desk/user-permission/[0-9a-v]{10}", "/desk/user-permission/<hash>", text)
	return _re.sub(rf"'({kinds}) [0-9a-v]{{10}}'", r"'\1 <hash>'", text)


keep = _5b.keep

PRELUDE = _5b.PRELUDE + '''
NOBODY6 = "q6a-nobody@example.com"
# frappe:frappe/cache_manager.py:59-77
USER_HASHES = ("bootinfo", "user_recent", "roles", "user_doc", "lang", "defaults", "user_permissions", "home_page",
	"linked_with", "desktop_icons", "portal_menu_items", "user_perm_can_read", "has_role:Page", "has_role:Report",
	"allowed_dashboards", "desk_sidebar_items", "contacts")
SINGLE_KEYS = ("q6a_any", "changelog-q6a", "insert_queue_for_q6a", "assignment_rule_map::Q6A", "assignment_rule_map::Q6A Two",
	"milestone_tracker_map::Q6A", "document_naming_rule_map::Q6A", "defaults::q6a-other",
	"frappe.www.sitemap.get_public_pages_from_doctypes::q6a")


def plant6(user):
	"""One key of every kind a write of this batch can delete."""
	r, db = rraw(), frappe.conf.db_name
	junk = pickle.dumps("6a", protocol=5)
	names = []
	if user == NOBODY6:
		for h in USER_HASHES:
			names.append((h, user))
	else:
		# a real user's values are the ones a worker would have read
		frappe.get_roles(user)
		frappe.permissions.get_user_permissions(user)
		names += [(h, user) for h in ("bootinfo", "linked_with", "contacts", "desk_sidebar_items", "roles", "user_permissions")]
	names += [(h, NOBODY6 + "2") for h in ("bootinfo", "roles", "user_permissions")]
	names += [("notification_count:Q6A", user), ("notification_count:Q6A", NOBODY6 + "2")]
	for h, u in names:
		r.hsetnx(f"{db}|{h}", u, junk)
	for k in (*SINGLE_KEYS, f"user:{user}", f"user:{user}:q6a"):
		r.set(f"{db}|{k}", junk)
		names.append((k, None))
	for parent in (user, "__default", "__global"):
		frappe.db.get_defaults(parent=parent)
		names.append((f"defaults::{parent}", None))
	if not r.exists(f"{db}|metadata_version"):
		r.set(f"{db}|metadata_version", junk)
	return names, r.get(f"{db}|metadata_version")


def gone6(fn, user=NOBODY6):
	"""[fn's answer or error, the planted keys it deleted, whether the site's metadata version is a new one]."""
	names, version = plant6(user)
	r, db = rraw(), frappe.conf.db_name
	try:
		a = out(fn)
		gone = [f"{k}[{f}]" if f else k for k, f in names
			if not (r.hexists(f"{db}|{k}", f) if f else r.exists(f"{db}|{k}"))]
		return [a, gone, r.get(f"{db}|metadata_version") != version]
	finally:
		for k, f in names:
			if f and "q6a" in f:
				r.hdel(f"{db}|{k}", f)
			elif f and k in ("bootinfo", "linked_with", "contacts", "desk_sidebar_items", "notification_count:Q6A"):
				r.hdel(f"{db}|{k}", f)
			elif not f and "q6a" in k.lower():
				r.unlink(f"{db}|{k}")
		forget("defaults::" + NOBODY6)


def forget_defaults(*parents):
	for p in parents or ("__default", "__global", NOBODY6, CLERK, OTHER, "Administrator", "Guest"):
		forget("defaults::" + p)


def rows6(where="defkey like 'q6a%%'", table="tabDefaultValue"):
	"""Every column of the rows, in the order they were made."""
	return frappe.db.sql(f"select * from `{table}` where {where} order by creation, name", as_dict=True)


def seed6a():
	"""DefaultValue rows of a clerk, of the site and of `__global`, by SQL; the clerk's User Permissions are the
	fixture's: M5 Perm Ref ref-a (default) and ref-b."""
	rows = [(CLERK, "q6a_one", "v"), (CLERK, "q6a_two", "a"), (CLERK, "q6a_two", "b"), (CLERK, "q6a_two", "a"),
		(CLERK, "q6a_null", None), (CLERK, "q6a_empty", ""), (CLERK, "q6a_zero", "0"), (CLERK, "q6a_first_empty", ""),
		(CLERK, "q6a_first_empty", "x"), (CLERK, "q6a_colon:Key", "c"), (CLERK, "Q6A Upper", "up"), (CLERK, "q6a_scrubbed", "sc"),
		(CLERK, "Q6A Lists", "l1"), (CLERK, "Q6A Lists", "l2"), (CLERK, "q6a_lists", "low"), (CLERK, "q6a_site", "mine"),
		("__default", "q6a_site", "site"), ("__default", "q6a_only_site", "s"), ("__default", "q6a_site_two", "1"),
		("__default", "q6a_site_two", "2"), ("__global", "q6a_global", "g")]
	for i, (parent, key, value) in enumerate(rows):
		ts = f"2026-01-01 00:00:{i:02d}.000000"
		frappe.db.sql("insert into tabDefaultValue (name, creation, modified, owner, modified_by, parent, parenttype, parentfield, defkey, defvalue)"
			" values (%s, %s, %s, 'Administrator', 'Administrator', %s, 'User', 'system_defaults', %s, %s)",
			(f"q6a-{i:02d}", ts, ts, parent, key, value))
	forget_defaults()


def default6(key, *values, parent=CLERK):
	"""Rows for a key that User Permissions restrict."""
	for i, v in enumerate(values):
		frappe.db.sql("insert into tabDefaultValue (name, creation, modified, parent, parenttype, parentfield, defkey, defvalue)"
			" values (%s, %s, now(), %s, 'User', 'system_defaults', %s, %s)", (f"q6ap-{key[:4]}-{i}", f"2026-01-02 00:00:{i:02d}", parent, key, v))
	forget_defaults()


def each6(fn, *args):
	"""fn of every argument tuple, with its error."""
	return [out(lambda a=a: fn(*a)) for a in args]


D = frappe.defaults
import frappe.share as SH
import frappe.permissions as PM
from frappe.core.doctype.user_permission import user_permission as UP

PD, OD, PR, TREE = "M5 Perm Doc", "M5 Owner Doc", "M5 Perm Ref", "M5 Tree"
TREEUSER = "m5-tree@example.com"
SM = OTHER  # a System Manager inside a case: sm6()
WHO = ("Administrator", SM, CLERK, WEB, "Guest")


def sm6():
	"""m5-other@example.com is a System Manager for this case (rolled back; clean6 drops the shared keys)."""
	frappe.db.sql("insert into `tabHas Role` (name, creation, modified, parent, parenttype, parentfield, role)"
		" values ('q6a-sm', '2026-01-01', '2026-01-01', %s, 'User', 'roles', 'System Manager')", SM)
	clean6()


def clean6():
	"""What a case's rollback does not undo: the shared entries read from its rows."""
	for h in ("roles", "user_permissions"):
		forget_hash(h)
	forget_defaults()
	frappe.local.role_permissions = {}
	if getattr(frappe.local, "request_cache", None) is not None:
		frappe.local.request_cache.clear()


def each_user(fn, after=None, users=WHO):
	"""For each user, from the same rows: fn's answer or error, its message log, then `after` as Administrator."""
	r = []
	for u in users:
		frappe.db.savepoint("q6a_user")
		clean6()
		frappe.local.message_log = []
		r.append([u, as_user(u, lambda: [out(fn), mlog()]), after() if after else None])
		frappe.db.rollback(save_point="q6a_user")
	clean6()
	return r


def view6(v):
	"""An answer as compared: a document as its columns."""
	return v.as_dict(no_nulls=False) if isinstance(v, frappe.model.document.Document) else v


def shares(dt=AD, name="q5b-a1"):
	return frappe.db.sql("select * from tabDocShare where share_doctype=%s and share_name=%s order by creation, user", (dt, name), as_dict=True)


def trail6(*names):
	"""What sharing and permission writes leave beside their rows."""
	q = lambda sql: frappe.db.sql(sql, as_dict=True)
	return [q("select comment_type, reference_doctype, reference_name, content, comment_email, comment_by, owner from tabComment where creation > '2026-12-22' and comment_type in ('Shared', 'Unshared') order by creation"),
		q("select for_doctype, for_document, reference_type, status, changes, owner from `tabPermission Log` where creation > '2026-12-22' order by creation"),
		q("select deleted_doctype, owner from `tabDeleted Document` where creation > '2026-12-22' order by creation"),
		q("select user, ref_doctype, ref_docname from `tabDocument Follow` where creation > '2026-12-22' order by creation")]


def allowed6(names, users=("Administrator", CLERK, WEB, "Guest")):
	"""The handler's own check of a method (`frappe.is_whitelisted`), which refuses with 403 over HTTP."""
	return [[n, u, as_user(u, lambda: [frappe.is_whitelisted(frappe.get_attr(n)), mlog()])] for n in names for u in users]


def ups(where="1=1"):
	return frappe.db.sql(f"select * from `tabUser Permission` where {where} order by creation, name", as_dict=True)
'''

WARM = _5b.WARM + '''
for _dt in ("DefaultValue", "User Permission", "DocShare", "Role", "Has Role", "Permission Log"):
	frappe.get_meta(_dt)
'''

LIFECYCLE_QA = set()
COLD_WARM = set()
_READS, _WRITES = [], []


def read(label, code, setup=""):
	_READS.append(label)
	SETUP[label] = "\n".join(x for x in ("seed6a()", setup) if x)
	return (label, code, "run")


def write(label, code, setup=""):
	LIFECYCLE_QA.add(label)
	SETUP[label] = "\n".join(x for x in ("seed6a()", setup) if x)
	return (label, code, "run")


# ---- a: frappe.defaults ---------------------------------------------------------------------------------------
KEYS = ('"q6a_one", "q6a_two", "q6a_null", "q6a_empty", "q6a_zero", "q6a_first_empty", "q6a_colon:Key", "Q6A Upper", "Q6A Scrubbed",'
	' "Q6A Lists", "q6a_lists", "q6a_site", "q6a_only_site", "q6a_site_two", "q6a_global", "q6a_missing", "Q6A Missing", "Q6A colon:Key", "user", "owner", ""')
A = [
	read("b6a a get_defaults of each user",
	 '[as_user(u, lambda: {k: v for k, v in D.get_defaults().items() if k.lower().startswith("q6a") or k in ("user", "owner")}) for u in ("Administrator", CLERK, OTHER, WEB, "Guest")]'
	 ' + [{k: v for k, v in D.get_defaults(u).items() if k.lower().startswith("q6a") or k in ("user", "owner")} for u in (CLERK, "nobody", "", None, "__global")]'),
	read("b6a a get_defaults whole", '[D.get_defaults(), type(D.get_defaults()).__name__, frappe.db.get_defaults() == D.get_defaults_for()]'),
	read("b6a a get_defaults, attributes and changes of the caller",
	 'd = D.get_defaults(CLERK)\nd["q6a_one"] = "changed"; d.pop("q6a_two")\n'
	 '[d.q6a_one, d.q6a_missing, D.get_defaults(CLERK).q6a_one, D.get_defaults(user=CLERK).get("q6a_two"), (D.get_defaults() or {}).get("q6a_site")]'),
	read("b6a a get_defaults_for", '[D.get_defaults_for(p) for p in (CLERK, "__global", "nobody")] + [D.get_defaults_for().get("q6a_site_two"), out(lambda: D.get_defaults_for(None)), out(lambda: D.get_defaults_for(5))]'),
	read("b6a a the shared entries", 'D.get_defaults(CLERK)\n[rstate("defaults::" + CLERK, "defaults::nobody"), rstate("defaults::__default")[0][:3]]'),
	read("b6a a no session", 's = frappe.local.session\ntry:\n    frappe.local.session = None\n    r = [out(lambda: D.get_defaults().get("user")), out(lambda: D.get_user_default("q6a_one")), out(lambda: D.get_global_default("q6a_site"))]\nfinally:\n    frappe.local.session = s\nr'),
	read("b6a a get_user_default every key", f'[[k, D.get_user_default(k, CLERK), as_user(CLERK, lambda: D.get_user_default(k)), D.get_user_default(k)] for k in ({KEYS})]'),
	read("b6a a get_user_default_as_list every key", f'[[k, D.get_user_default_as_list(k, CLERK), as_user(CLERK, lambda: D.get_user_default_as_list(k)), D.get_user_default_as_list(k, user=None)] for k in ({KEYS})]'),
	read("b6a a get_global_default every key", f'[[k, as_user(CLERK, lambda: D.get_global_default(k)), D.get_global_default(k), as_user("Guest", lambda: D.get_global_default(k))] for k in ({KEYS})]'),
	read("b6a a db readers every key", f'[[k, frappe.db.get_default(k), frappe.db.get_default(k, CLERK), frappe.db.get_global(k), frappe.db.get_defaults(k, CLERK)] for k in ({KEYS}) if k]'),
	read("b6a a a key that is no text", 'each6(D.get_user_default, (None,), (5,), (("a",),)) + each6(D.get_user_default_as_list, (None,), (5,)) + each6(D.get_global_default, (None,), (5,))'
	 ' + each6(D.is_a_user_permission_key, ("a b",), ("A",), ("a",), ("a:B",), (None,), (5,))'),
]
_PERM_READS = ('[[k, f(k, CLERK), as_user(CLERK, lambda: f(k)), f(k)] for f in (D.get_user_default, D.get_user_default_as_list) for k in ("M5 Perm Ref", "m5_perm_ref", "M5 perm ref", "company")]'
	' + [[k, as_user(CLERK, lambda: D.get_global_default(k)), D.get_global_default(k)] for k in ("M5 Perm Ref", "m5_perm_ref")]')
for _name, _setup in (
	("no stored value", ""),
	("a permitted value", 'default6("m5_perm_ref", "ref-b")'),
	("a value outside the permissions", 'default6("m5_perm_ref", "ref-zzz")'),
	("two values", 'default6("m5_perm_ref", "ref-zzz", "ref-b")'),
	("two permitted values", 'default6("m5_perm_ref", "ref-b", "ref-a")'),
	("a value under the DocType's name", 'default6("M5 Perm Ref", "ref-b")'),
	("two values under the DocType's name", 'default6("M5 Perm Ref", "ref-b", "ref-a")'),
	("a site value", 'default6("m5_perm_ref", "ref-b", parent="__default")'),
	("a site value outside the permissions", 'default6("m5_perm_ref", "ref-zzz", parent="__default"); default6("M5 Perm Ref", "ref-yyy", parent="__default")'),
	("no default among the permissions", 'frappe.db.sql("update `tabUser Permission` set is_default=0 where user=%s", CLERK); forget_hash("user_permissions"); default6("m5_perm_ref", "ref-b")'),
	("no default and no value", 'frappe.db.sql("update `tabUser Permission` set is_default=0 where user=%s", CLERK); forget_hash("user_permissions")'),
):
	_l = f"b6a a user permissions and {_name}"
	A.append(read(_l, _PERM_READS + ("" if "no default" not in _name else "\n"), _setup))
	if "no default" in _name:
		# the changed permissions must not stay in the shared hash
		A[-1] = (_l, f'try:\n    r = {_PERM_READS}\nfinally:\n    forget_hash("user_permissions")\nr', "run")
A += [
	read("b6a a get_user_permission_default and not_in_user_permission",
	 '[D.get_user_permission_default(k, d, u) for k in ("M5 Perm Ref", "m5_perm_ref", "Company") for d in ({}, {"M5 Perm Ref": "ref-b"}) for u in (CLERK, None)]'
	 ' + [D.not_in_user_permission(k, v, u) for k in ("M5 Perm Ref", "m5_perm_ref", "company") for v in ("ref-a", "zz", None, ["ref-a"]) for u in (CLERK, "Administrator", None)]'
	 ' + [D.get_user_permissions(CLERK) == frappe.permissions.get_user_permissions(CLERK), D.get_user_permissions(), D.get_user_permissions("Guest")]'),
	read("b6a a names of the module", 'import inspect\n[[n, str(inspect.signature(getattr(D, n)))] for n in ("set_user_default", "add_user_default", "get_user_default", "get_user_permission_default",'
	 ' "get_user_default_as_list", "is_a_user_permission_key", "not_in_user_permission", "get_user_permissions", "get_defaults", "clear_user_default", "set_global_default", "add_global_default",'
	 ' "get_global_default", "set_default", "add_default", "clear_default", "get_defaults_for", "_clear_cache")] + [D.common_default_keys, D.cstr(None), D.clear_defaults_cache.__name__]'),
]

VALUES = '"a text", 5, 0, 1.5, True, False, "", "0", "ü €", "x" * 200, "1\\n2"'
_AFTER = 'rows6("defkey like \'q6a%%\' and parent=%r" % {p}), frappe.db.get_default("q6a_w", {p})'


def _write(label, call, parent="NOBODY6", setup=""):
	"""A write as [its answer, the planted keys it deleted], the rows of the parent and the value read back."""
	return write(f"b6a a {label}", f'[gone6(lambda: {call}, {parent if parent == "NOBODY6" or parent == "CLERK" else "NOBODY6"}), rows6("defkey like \'q6a%%%%\' and parent=\'" + {parent} + "\'"), frappe.db.get_default("q6a_w", {parent})]', setup)


W = 'D.set_default("q6a_w", "old", NOBODY6)'
A += [
	_write("set_default new", 'D.set_default("q6a_w", "v", NOBODY6)'),
	_write("set_default unchanged", 'D.set_default("q6a_w", "old", NOBODY6)', setup=W),
	_write("set_default changed", 'D.set_default("q6a_w", "new", NOBODY6)', setup=W),
	_write("set_default None with a row", 'D.set_default("q6a_w", None, NOBODY6)', setup=W),
	_write("set_default None without a row", 'D.set_default("q6a_w", None, NOBODY6)'),
	_write("set_default over two rows", 'D.set_default("q6a_w", "b", NOBODY6)', setup='default6("q6a_w", "old", "b", parent=NOBODY6)'),
	_write("set_default first of two rows", 'D.set_default("q6a_w", "old", NOBODY6)', setup='default6("q6a_w", "old", "b", parent=NOBODY6)'),
	_write("set_default parenttype by position", 'D.set_default("q6a_w", "v", NOBODY6, "User")'),
	_write("set_default for the site", 'D.set_default("q6a_w", "v", "__default")', '"__default"'),
	_write("set_default for __global", 'D.set_default("q6a_w", "v", "__global", parenttype=None)', '"__global"'),
	_write("set_default None for the site", 'D.set_default("q6a_site", None, "__default")', '"__default"'),
	_write("set_user_default of a user", 'D.set_user_default("q6a_w", "v", CLERK)', "CLERK"),
	_write("set_user_default with a parenttype", 'D.set_user_default("q6a_w", "v", CLERK, "User")', "CLERK"),
	_write("add_user_default twice", '[D.add_user_default("q6a_w", "v", CLERK), D.add_user_default("q6a_w", "w", CLERK, "User")]', "CLERK"),
	_write("set_global_default", 'D.set_global_default("q6a_w", "v")', '"__default"'),
	_write("add_global_default", '[D.add_global_default("q6a_w", "v"), D.add_global_default("q6a_w", "v")]', '"__default"'),
	_write("add_default", 'D.add_default("q6a_w", "v", NOBODY6)'),
	_write("clear_user_default", 'D.clear_user_default("q6a_two", CLERK)', "CLERK"),
	_write("clear_user_default of a key without rows", 'D.clear_user_default("q6a_missing", CLERK)', "CLERK"),
	_write("clear_default by key", 'D.clear_default("q6a_site")', '"__default"'),
	_write("clear_default by key and value, as Company does", 'D.clear_default("q6a_two", value="a")', "CLERK"),
	_write("clear_default by key and parent, as CRM does", 'D.clear_default("q6a_two", parent=CLERK)', "CLERK"),
	_write("clear_default by name", 'D.clear_default("ignored", name="q6a-01")', "CLERK"),
	_write("clear_default by parent", 'D.clear_default(parent=CLERK)', "CLERK"),
	_write("clear_default by parenttype", 'D.clear_default(parenttype="Q6A")', '"__default"', setup='D.add_default("q6a_w", "v", "__default", "Q6A")'),
	_write("clear_default by all", 'D.clear_default("q6a_two", "b", CLERK, None, "User")', "CLERK"),
	_write("clear_default of __global", 'D.clear_default("q6a_global", parent="__global")', '"__global"'),
	_write("clear_default without a key", 'D.clear_default()', '"__default"'),
	_write("clear_default without a key, empty texts", 'D.clear_default("", "", "", "", "")', '"__default"'),
	_write("db.set_default", 'frappe.db.set_default("q6a_w", "v")', '"__default"'),
	_write("db.set_default of a user", 'frappe.db.set_default("q6a_w", "v", CLERK, "User")', "CLERK"),
	_write("db.set_default by name", 'frappe.db.set_default(key="q6a_w", val="v", parent=NOBODY6, parenttype=None)'),
	_write("db.set_default None", 'frappe.db.set_default("q6a_site", None)', '"__default"'),
	_write("db.add_default", '[frappe.db.add_default("q6a_w", "v"), frappe.db.add_default("q6a_w", "w", NOBODY6)]', '"__default"'),
	_write("db.set_global", '[frappe.db.set_global("q6a_w", "v"), frappe.db.get_global("q6a_w"), frappe.db.set_global("q6a_w", "w", NOBODY6)]', '"__global"'),
	write("b6a a set_default, every type of value",
	 f'def go(v):\n    r = out(lambda: D.set_default("q6a_w", v, NOBODY6)); return [r, [x.defvalue for x in rows6("defkey=\'q6a_w\'")], frappe.db.get_default("q6a_w", NOBODY6)]\n[go(v) for v in ({VALUES})]'),
	write("b6a a set_default, values that are no plain text",
	 'import datetime, decimal\ndef go(v):\n    r = out(lambda: D.set_default("q6a_w", v, NOBODY6)); return [r, [x.defvalue for x in rows6("defkey=\'q6a_w\'")]]\n'
	 '[go(v) for v in (datetime.datetime(2026, 1, 2, 3, 4, 5), datetime.date(2026, 1, 2), datetime.timedelta(hours=1), decimal.Decimal("1.50"), json.dumps(["a", "b"]), ["a", "b"], ["a"], [], {"a": 1}, ("a", "b"), b"by")]'),
	write("b6a a set_default, odd keys and parents",
	 'def go(*a):\n    r = out(lambda: D.set_default(*a)); return [r, rows6("parent like \'q6a%%\' or defvalue=\'q6av\'")]\n'
	 '[go(*a) for a in (("", "q6av", NOBODY6), (None, "q6av", NOBODY6), (5, "q6av", NOBODY6), ("k" * 200, "q6av", NOBODY6), ("q6a_w", "q6av", ""), ("q6a_w", "q6av", None), ("q6a_w", "q6av", 5), ("q6a_w", "q6av", "p" * 200))]'),
	write("b6a a set_default inside an install",
	 'def go(v):\n    frappe.flags.in_install = v\n    D.set_default("q6a_w", "v" + v, "__default"); D.clear_defaults_cache()\n'
	 '[gone6(lambda: go(v)) for v in ("frappe", "erpnext")] + [rows6("defkey=\'q6a_w\'")]'),
	write("b6a a clear_defaults_cache",
	 '[gone6(lambda: D.clear_defaults_cache(*a)) for a in ((), (None,), ("",), (NOBODY6,), ("__global",))]'),
	write("b6a a a caller's own functions are called",
	 'calls = []\nsaved = {n: getattr(D, n) for n in ("add_default", "_clear_cache", "clear_defaults_cache", "get_defaults", "get_user_permissions")}\n'
	 'def spy(n):\n    def f(*a, **k):\n        calls.append([n, a, k]); return saved[n](*a, **k)\n    return f\n'
	 'try:\n    [setattr(D, n, spy(n)) for n in saved]\n    D.set_default("q6a_w", "v", NOBODY6); D.set_default("q6a_w", None, NOBODY6); D.clear_default("q6a_w", parent=NOBODY6); D.get_user_default("q6a_one", CLERK); D.get_global_default("q6a_site")\n'
	 'finally:\n    [setattr(D, n, f) for n, f in saved.items()]\ncalls'),
	write("b6a a a clerk writes",
	 '[as_user(u, lambda: [out(lambda: D.set_user_default("q6a_w", u)), D.get_user_default("q6a_w"), out(lambda: D.set_global_default("q6a_w", u)), D.get_global_default("q6a_w"), out(lambda: D.clear_user_default("q6a_w")), D.get_user_default("q6a_w"), mlog()])'
	 ' for u in (CLERK, WEB, "Guest")] + [rows6()]'),
	write("b6a a what a write shows the next read",
	 'r = []\nfor step in (lambda: D.set_user_default("q6a_w", "1", CLERK), lambda: D.add_user_default("q6a_w", "2", CLERK), lambda: D.set_global_default("q6a_w", "site"), lambda: D.clear_user_default("q6a_w", CLERK), lambda: D.clear_default("q6a_w")):\n'
	 '    step(); r.append([D.get_user_default("q6a_w", CLERK), D.get_user_default_as_list("q6a_w", CLERK), D.get_global_default("q6a_w"), frappe.db.get_default("q6a_w"), as_user(CLERK, lambda: D.get_defaults().q6a_w), rstate("defaults::" + CLERK)[0][1:3]])\nr'),
	write("b6a a is_pos as a POS Profile does",
	 '[D.clear_default("q6a_is_pos"), [D.set_user_default("q6a_is_pos", 1, u) for u in (CLERK, OTHER)], D.set_global_default("q6a_is_pos", 1), rows6("defkey=\'q6a_is_pos\'"), D.get_user_default("q6a_is_pos", CLERK)]'),
	write("b6a a CRM's demo keys",
	 'k = "q6a_demo"\n[frappe.db.set_default(k, json.dumps([{"n": 1}, "ü"])), json.loads(frappe.db.get_default(k)), frappe.db.set_default(k, None), frappe.db.get_default(k), frappe.db.set_default(k, None), rows6("defkey=\'q6a_demo\'")]'),
	write("b6a a the module's names called by path",
	 '[route(f"frappe.defaults.{n}", {"key": "q6a_one", "value": "x", "parent": CLERK}, user=u) for n in ("get_user_default", "set_default", "set_user_default", "clear_default", "get_defaults") for u in ("Administrator", CLERK, "Guest")]'),
	read("b6a a the module's names are refused over HTTP", 'allowed6([f"frappe.defaults.{n}" for n in ("get_defaults", "get_user_default", "get_user_default_as_list", "get_global_default", "set_default", "set_global_default", "set_user_default", "clear_default", "clear_user_default")])', "frappe._('Method Not Allowed')"),
]


# ---- b: frappe.share, clear_doctype_map, role.get_users ---------------------------------------------------------
def shared(label, code, setup=""):
	LIFECYCLE_QA.add(label)
	SETUP[label] = "\n".join(x for x in ("sm6()", setup) if x)
	return (label, code, "run")


def seen(label, code, setup=""):
	SETUP[label] = "\n".join(x for x in ("sm6()", setup) if x)
	return (label, code, "run")


_ADD = 'view6(SH.add({}))'
B = [
	shared("b6a b add, each user", f'each_user(lambda: {_ADD.format("AD, \'q5b-a1\', FOLLOW")}, lambda: [shares(), trail6()])'),
	shared("b6a b add write and share, each user", f'each_user(lambda: {_ADD.format("AD, \'q5b-a1\', FOLLOW, read=1, write=1, share=1, notify=0")}, lambda: [shares(), trail6()])'),
	shared("b6a b add on a document the clerk may only read, each user", f'each_user(lambda: {_ADD.format("PD, \'d-c\', FOLLOW, write=1")}, lambda: shares(PD, "d-c"), users=("Administrator", SM, CLERK, TREEUSER, WEB, "Guest"))'),
	shared("b6a b add on the caller's own document, each user", f'each_user(lambda: {_ADD.format("OD, \'own-admin\', FOLLOW")}, lambda: shares(OD, "own-admin"))'),
	shared("b6a b add for everyone, each user", f'each_user(lambda: {_ADD.format("AD, \'q5b-a1\', None, everyone=1")}, lambda: [shares(), trail6()])'),
	shared("b6a b add for the session's user", f'each_user(lambda: [{_ADD.format("AD, \'q5b-a3\'")}, {_ADD.format("AD, \'q5b-a3\', user=None, write=1")}, {_ADD.format("AD, \'q5b-a3\', \'\'")}], lambda: shares(name="q5b-a3"))'),
	shared("b6a b add of a user the caller may not see",
	 'each_user(lambda: [out(lambda u=u: view6(SH.add(AD, "q5b-a1", u))) for u in (OTHER, FOLLOW, CLERK2, "nobody@example.com", "", None)], shares, users=(CLERK2, CLERK, "Administrator"))'),
	shared("b6a b add again changes the share",
	 '[view6(SH.add(AD, "q5b-a1", FOLLOW, write=1, share=1)), view6(SH.add(AD, "q5b-a1", FOLLOW)), view6(SH.add(AD, "q5b-a1", FOLLOW, 0, "1", 0, "0")), view6(SH.add(AD, "q5b-a1", everyone="1")), view6(SH.add(AD, "q5b-a1", CLERK, everyone=1, write=1)), shares(), trail6()]'),
	shared("b6a b add submit",
	 '[out(lambda: view6(SH.add("M5 Order", "O-10", FOLLOW, submit=1))), out(lambda: view6(SH.add(AD, "q5b-a1", FOLLOW, submit=1))), shares("M5 Order", "O-10"), shares(), mlog()]'),
	shared("b6a b add of things that are not there",
	 'each6(lambda *a: view6(SH.add(*a)), (AD, "nope", FOLLOW), ("Nope", "x", FOLLOW), (AD, None, FOLLOW), (AD, "", FOLLOW), (AD, 5, FOLLOW), ("", "", FOLLOW), (AD, "q5b-a1", "nobody@example.com"), (AD, "q5b-a1", 5), ("M5 Assign Single", "M5 Assign Single", FOLLOW), ("M5 Perm Item", "x", FOLLOW)) + [mlog()]'),
	shared("b6a b add with other arguments",
	 '[view6(SH.add(AD, "q5b-a1", FOLLOW, nothing=1, cancel=1)), as_user(CLERK, lambda: out(lambda: view6(SH.add(PD, "d-c", FOLLOW, write=1, flags={"ignore_share_permission": True})))), out(lambda: SH.add(AD)), out(lambda: SH.add(AD, "q5b-a1", FOLLOW, ptype="x", custom_perms=1)), shares(PD, "d-c")]'),
	shared("b6a b add as Territory, Task and Job Card do",
	 '[view6(SH.add(TREE, "t-a", WEB, notify=0)), view6(SH.add(AD, "q5b-a2", "Guest", read=1, notify=0)), view6(SH.add("M5 Order", "O-10", CLERK2, read=1)), as_user(WEB, lambda: [frappe.has_permission(TREE, "read", "t-a"), frappe.has_permission(TREE, "read", "t-b"), frappe.has_permission(TREE, "write", "t-a")]),'
	 ' as_user("Guest", lambda: frappe.has_permission(AD, "read", "q5b-a2")), trail6()]'),
	shared("b6a b add with a notification",
	 'c = []\nreal = SH.enqueue_create_notification\nSH.enqueue_create_notification = lambda *a: c.append(a)\ntry:\n    r = [view6(SH.add(AD, "q5b-a1", FOLLOW, notify=n)) for n in (1, "1", 0, "0")] + [view6(SH.add(AD, "q5b-a1", None, everyone=1, notify=1))]\nfinally:\n    SH.enqueue_create_notification = real\n[len(r), c]'),
	shared("b6a b add when sharing is turned off", 'with_setting("disable_document_sharing", "1", lambda: each_user(lambda: view6(SH.add(AD, "q5b-a1", FOLLOW)), shares))'),
	shared("b6a b add of a User", '[view6(SH.add("User", CLERK2, FOLLOW, share=1)), view6(SH.add("User", FOLLOW, FOLLOW)), shares("User", CLERK2), shares("User", FOLLOW)]'),
	shared("b6a b add to a user who follows shared documents",
	 'frappe.db.sql("update tabUser set follow_shared_documents=1, document_follow_notify=1 where name=%s", FOLLOW); frappe.clear_document_cache("User", FOLLOW)\ntry:\n    r = [view6(SH.add(AD, "q5b-a1", FOLLOW)), trail6()]\nfinally:\n    frappe.db.sql("update tabUser set follow_shared_documents=0 where name=%s", FOLLOW); frappe.clear_document_cache("User", FOLLOW)\nr'),
	shared("b6a b route add, each user, strings",
	 '[[u, frappe.db.savepoint("q6a_r"), route("frappe.share.add", {"doctype": AD, "name": "q5b-a1", "user": FOLLOW, "read": "1", "write": "1", "submit": "0", "share": "1", "notify": "0"}, user=u), shares(), frappe.db.rollback(save_point="q6a_r")] for u in WHO]'),
	shared("b6a b route add, odd arguments",
	 '[route("frappe.share.add", {"doctype": AD, "name": "q5b-a1", "user": FOLLOW, **x}, user=u) for x in ({"flags": {"ignore_share_permission": 1}, "doctype": PD, "name": "d-c", "write": 1}, {"ignore_permissions": 1}, {"read": [1]}, {"write": "x"}, {"write": 1.5}, {"user": 5}, {"doctype": 5}, {"name": None}, {"everyone": "1"}, {"cmd": "x", "nothing": "y"}) for u in (CLERK, "Administrator")] + [shares(), shares(PD, "d-c")]'),
	shared("b6a b remove, each user", 'each_user(lambda: SH.remove(AD, "q5b-a1", FOLLOW), lambda: [shares(), trail6()])', 'SH.add_docshare(AD, "q5b-a1", FOLLOW, write=1)'),
	shared("b6a b remove one's own share, each user", 'each_user(lambda: SH.remove(OD, "own-admin", CLERK), lambda: shares(OD, "own-admin"))'),
	shared("b6a b remove as CRM does", 'each_user(lambda: SH.remove(AD, "q5b-a1", FOLLOW, flags={"ignore_share_permission": True, "ignore_permissions": True}), lambda: [shares(), trail6()])', 'SH.add_docshare(AD, "q5b-a1", FOLLOW, write=1)'),
	shared("b6a b remove, one flag alone", '[each_user(lambda: SH.remove(AD, "q5b-a1", FOLLOW, f), shares) for f in ({"ignore_share_permission": True}, {"ignore_permissions": True}, {}, None)]', 'SH.add_docshare(AD, "q5b-a1", FOLLOW, write=1)'),
	shared("b6a b remove what is not there",
	 '[each6(SH.remove, (AD, "q5b-a1", FOLLOW), (AD, "nope", FOLLOW), ("Nope", "x", FOLLOW), (AD, "q5b-a1", None), (AD, "q5b-a1", ""), (OD, "own-other", None), (OD, "own-other", CLERK), (OD, "own-admin", CLERK, None)), shares(OD, "own-other"), shares(OD, "own-admin"), mlog()]'),
	shared("b6a b remove a share of a chat", 'each_user(lambda: [SH.remove("Flow Session", "q6a-chat", FOLLOW, {"ignore_share_permission": True, "ignore_permissions": True}), len(frappe.db.after_commit._functions)], lambda: shares("Flow Session", "q6a-chat"), users=("Administrator", CLERK))',
	 'frappe.db.sql("insert into `tabFlow Session` (name, owner, creation, modified) values (\'q6a-chat\', %s, \'2026-01-01\', \'2026-01-01\')", CLERK); frappe.db.sql("insert into tabDocShare (name, owner, creation, modified, user, share_doctype, share_name, `read`) values (\'q6a-chat-share\', %s, \'2026-01-01\', \'2026-01-01\', %s, \'Flow Session\', \'q6a-chat\', 1)", (CLERK, FOLLOW))'),
	shared("b6a b remove by name, twice", '[SH.remove(doctype=AD, name="q5b-a1", user=FOLLOW, flags=None), shares(), SH.remove(AD, "q5b-a1", FOLLOW), trail6()]', 'SH.add_docshare(AD, "q5b-a1", FOLLOW); SH.add_docshare(AD, "q5b-a1", CLERK2)'),
	shared("b6a b the shared keys a share deletes", '[gone6(lambda: view6(SH.add(AD, "q5b-a1", FOLLOW, write=1)), FOLLOW), gone6(lambda: view6(SH.add(AD, "q5b-a1", FOLLOW)), FOLLOW), gone6(lambda: SH.remove(AD, "q5b-a1", FOLLOW), FOLLOW)]'),
	seen("b6a b get_users, each user", '[[dt, n, each_user(lambda: SH.get_users(dt, n))] for dt, n in ((OD, "own-admin"), (PD, "d-c"), (OD, "own-other"), (AD, "q5b-a1"))]'),
	seen("b6a b get_users as Project does", '[set([d.user for d in SH.get_users(OD, "own-admin")]), [type(d).__name__ for d in SH.get_users(doctype=OD, name="own-other")]]'),
	seen("b6a b get_users of things that are not there", 'each6(SH.get_users, (OD, "nope"), ("Nope", "x"), (OD, None), ("M5 Assign Single", "M5 Assign Single"), ("M5 Perm Item", "x"), (OD, 5)) + [mlog()]'),
	seen("b6a b get_users of a DocType's own document", 'SH.get_users("DocType", "User")'),
	shared("b6a b get_users after add and remove", '[len(SH.get_users(AD, "q5b-a1")), view6(SH.add(AD, "q5b-a1", FOLLOW)), SH.get_users(AD, "q5b-a1"), SH.remove(AD, "q5b-a1", FOLLOW), SH.get_users(AD, "q5b-a1")]'),
	seen("b6a b route get_users, each user", '[route("frappe.share.get_users", {"doctype": dt, "name": n}, user=u) for dt, n in ((OD, "own-admin"), (PD, "d-c"), (OD, "nope")) for u in WHO] + [route("frappe.share.get_users", {"doctype": OD, "name": 5}), route("frappe.share.get_users", {"doctype": OD, "name": ["a"]})]'),
	shared("b6a b the module's other names called by path", '[route(f"frappe.share.{n}", {"doctype": AD, "name": "q5b-a1", "user": FOLLOW}, user=u) for n in ("remove", "add_docshare", "get_shared", "_get_users") for u in ("Administrator", CLERK, "Guest")]'),
	seen("b6a b which names HTTP refuses", 'allowed6(["frappe.share.add", "frappe.share.get_users", "frappe.share.remove", "frappe.cache_manager.clear_doctype_map", "frappe.core.doctype.role.role.get_users"])'),
	shared("b6a b clear_doctype_map",
	 'from frappe.cache_manager import clear_doctype_map as f, get_doctype_map_key as k, doctype_map_keys, doctypes_for_mapping\n'
	 '[gone6(lambda: f(*a)) for a in (("Assignment Rule",), ("Assignment Rule", "Q6A"), ("Assignment Rule", "Q6A Two"), ("Document Naming Rule", "Q6A"), ("Milestone Tracker", "*"), ("Assignment Rule", "nope"), ("Q6A Other",), ("Assignment Rule", ""), ("Assignment Rule", None), (None,), (5,))]'
	 ' + [gone6(lambda: f(doctype="Document Naming Rule", name="Q6A")), k("Assignment Rule", "Issue"), k("X"), sorted(doctype_map_keys), sorted(doctypes_for_mapping)]'),
	seen("b6a b role.get_users",
	 'from frappe.core.doctype.role.role import get_users as f\n[[r, out(lambda: sorted(f(r)))] for r in ("M5 Clerk", "System Manager", "All", "Nope", "", None, 5, ["in", ["M5 Clerk"]])] + [as_user(u, lambda: sorted(f("M5 Clerk"))) for u in (CLERK, "Guest")] + [type(f("M5 Clerk")).__name__, "Administrator" in f(role="System Manager")]'),
	seen("b6a b role.get_users over HTTP and a Role document",
	 '[route("frappe.core.doctype.role.role.get_users", {"role": "M5 Clerk"}, user=u) for u in ("Administrator", CLERK, "Guest")] + [frappe.get_doc("Role", "M5 Clerk").role_name, frappe.get_doc("Role", "M5 Clerk").desk_access, type(frappe.get_doc("Role", "M5 Clerk")).__name__, frappe.core.doctype.role.role.STANDARD_ROLES]'),
	seen("b6a b names of the modules", 'import inspect\nfrom frappe.core.doctype.role import role\nfrom frappe import cache_manager as cm\n[[n, str(inspect.signature(getattr(m, n)))] for m, ns in ((SH, ("add", "remove", "get_users")), (role, ("get_users",)), (cm, ("clear_doctype_map", "get_doctype_map_key", "clear_defaults_cache"))) for n in ns]'),
]

# ---- c: user permissions ---------------------------------------------------------------------------------------
_UPS = "lambda: [ups('user=\\'m5-follow@example.com\\''), trail6()]"
C = [
	shared("b6a c add_user_permission, each user", f'each_user(lambda: PM.add_user_permission(PR, "ref-a", FOLLOW), {_UPS})'),
	shared("b6a c add_user_permission ignoring permissions, each user", f'each_user(lambda: PM.add_user_permission(PR, "ref-a", FOLLOW, ignore_permissions=True), {_UPS})'),
	shared("b6a c add_user_permission, every argument",
	 '[PM.add_user_permission(PR, "ref-a", FOLLOW, True, PD, 1, 1), PM.add_user_permission(PR, "ref-b", FOLLOW, applicable_for="M5 Order"), PM.add_user_permission(TREE, "t-a", FOLLOW, hide_descendants=1), PM.add_user_permission(TREE, "t-b", FOLLOW, is_default=1), PM.add_user_permission("User", FOLLOW, FOLLOW),'
	 ' ups("user=%r" % FOLLOW), PM.get_user_permissions(FOLLOW), trail6()]'),
	shared("b6a c add_user_permission twice",
	 '[out(lambda a=a, k=k: PM.add_user_permission(*a, **k)) for a, k in (((PR, "ref-a", FOLLOW), {}), ((PR, "ref-a", FOLLOW), {}), ((PR, "ref-a", FOLLOW), {"applicable_for": PD}), ((PR, "ref-a", FOLLOW), {"applicable_for": PD}), ((PR, "ref-a", FOLLOW), {"applicable_for": "M5 Order", "is_default": 1}), ((TREE, "t-a", FOLLOW), {}), ((TREE, "t-a1", FOLLOW), {}))]'
	 ' + [ups("user=%r" % FOLLOW)]'),
	shared("b6a c add_user_permission of things that are not there",
	 'each6(PM.add_user_permission, (PR, "nope", FOLLOW), ("Nope", "x", FOLLOW), (PR, "ref-a", "nobody@example.com"), (PR, None, FOLLOW), (PR, "", FOLLOW), (PR, 5, FOLLOW), (None, "x", FOLLOW), (PR, "ref-a", None), (PR, "ref-a", ""), (PR, "ref-a", "Administrator"), (PR, "ref-a", "Guest"), (PR, "ref-a", FOLLOW, False, "Nope")) + [mlog(), ups("creation > \'2026-12-22\' and user!=%r" % CLERK)]'),
	shared("b6a c a second default",
	 '[out(lambda a=a: PM.add_user_permission(*a)) for a in ((PR, "ref-a", FOLLOW, True, None, 1), (PR, "ref-b", FOLLOW, True, None, 1), (PR, "ref-b", FOLLOW, True, PD, 1), (PR, "ref-b", FOLLOW, True, PD, 0), (TREE, "t-a", FOLLOW, True, None, 1))]'
	 ' + [_re.sub(r"user-permission/[^\\"]+|User Permission \\\\w+", "<rule>", json.dumps(mlog())), ups("user=%r" % FOLLOW)]', "import re as _re"),
	shared("b6a c a second default, each for one DocType",
	 '[out(lambda a=a: PM.add_user_permission(*a)) for a in ((PR, "ref-a", FOLLOW, True, PD, 1), (PR, "ref-b", FOLLOW, True, "M5 Order", 1), (PR, "ref-c", FOLLOW, True, PD, 0))] + [ups("user=%r" % FOLLOW)]'),
	shared("b6a c a User Permission saved as a document",
	 'def go(**v):\n    d = frappe.get_doc({"doctype": "User Permission", "user": FOLLOW, "allow": PR, "for_value": "ref-a", **v})\n    return out(lambda: view6(d.insert()))\n'
	 'r = [go(), go(), go(apply_to_all_doctypes=0, applicable_for=PD), go(user=None), go(allow=None), go(for_value=None), go(for_value="nope"), go(allow="Nope")]\n'
	 'd = frappe.get_doc("User Permission", {"user": FOLLOW, "apply_to_all_doctypes": 1}); d.for_value = "ref-b"; d.save(); r += [view6(d), d.get_permission_log_options(), PM.get_user_permissions(FOLLOW)]\nd.delete(); r + [ups("user=%r" % FOLLOW), PM.get_user_permissions(FOLLOW), trail6(), mlog()]'),
	shared("b6a c the shared hash and the browser's message",
	 'def gone(fn):\n    PM.get_user_permissions(FOLLOW); PM.get_user_permissions(CLERK); fn(); h = f"{frappe.conf.db_name}|user_permissions"; return [rraw().hexists(h, FOLLOW), rraw().hexists(h, CLERK)]\n'
	 '[gone(lambda: PM.add_user_permission(PR, "ref-a", FOLLOW)), gone(lambda: PM.add_user_permission(PR, "ref-a", FOLLOW)), gone(lambda: PM.remove_user_permission(PR, "ref-a", FOLLOW)), gone(lambda: PM.clear_user_permissions_for_doctype(PR, CLERK)), gone(lambda: PM.clear_user_permissions_for_doctype(PR, CLERK)), gone(lambda: UP.clear_user_permissions(CLERK, "Nope"))]'),
	shared("b6a c the shared keys a rule deletes",
	 '[gone6(f, FOLLOW) for f in (lambda: PM.add_user_permission(PR, "ref-a", FOLLOW), lambda: PM.add_user_permission(PR, "ref-a", FOLLOW), lambda: PM.remove_user_permission(PR, "ref-a", FOLLOW), lambda: UP.add_user_permissions({"user": FOLLOW, "doctype": PR, "docname": "ref-b", "apply_to_all_doctypes": 0, "applicable_doctypes": [PD, "M5 Order"]}), lambda: PM.clear_user_permissions_for_doctype(PR, FOLLOW))]'),
	shared("b6a c what a rule does to the next read",
	 'def view(): return as_user(FOLLOW, lambda: [sorted(frappe.get_list(PD, pluck="name")), D.get_user_default("M5 Perm Ref"), UP.get_permitted_documents(PR), UP.get_current_user_permissions(), frappe.has_permission(PD, "read", "d-b")])\n'
	 'r = [view()]\nfor step in (lambda: PM.add_user_permission(PR, "ref-a", FOLLOW), lambda: PM.add_user_permission(PR, "ref-b", FOLLOW, is_default=1), lambda: PM.remove_user_permission(PR, "ref-a", FOLLOW), lambda: PM.clear_user_permissions_for_doctype(PR)):\n    step(); r.append(view())\nr'),
	shared("b6a c user_permission_exists",
	 '[UP.user_permission_exists(u, a, v, *f) for u in (CLERK, CLERK2, "Administrator", None) for a, v in ((PR, "ref-a"), (PR, "ref-b"), (PR, "x"), ("User", CLERK2), ("Nope", "x")) for f in ((), (PD,), (None,), ("",))]'),
	shared("b6a c remove_user_permission, each user", f'each_user(lambda: PM.remove_user_permission(PR, "ref-a", FOLLOW), {_UPS})', "PM.add_user_permission(PR, 'ref-a', FOLLOW); PM.add_user_permission(PR, 'ref-b', FOLLOW)"),
	shared("b6a c remove_user_permission ignoring permissions, each user", f'each_user(lambda: PM.remove_user_permission(PR, "ref-a", FOLLOW, ignore_permissions=True), {_UPS})', "PM.add_user_permission(PR, 'ref-a', FOLLOW)"),
	shared("b6a c remove_user_permission of one that is not there",
	 'each6(PM.remove_user_permission, (PR, "nope", FOLLOW), ("Nope", "x", FOLLOW), (PR, "ref-a", None), (None, None, None), (PR, "ref-a", CLERK), (PR, "ref-a", CLERK)) + [mlog(), ups("user=%r" % CLERK)]'),
	shared("b6a c clear_user_permissions_for_doctype, each user", f'each_user(lambda: PM.clear_user_permissions_for_doctype(PR), {_UPS})', "PM.add_user_permission(PR, 'ref-a', FOLLOW); PM.add_user_permission(TREE, 't-a', FOLLOW)"),
	shared("b6a c clear_user_permissions_for_doctype of a user",
	 'each6(PM.clear_user_permissions_for_doctype, (PR, FOLLOW), ("Nope",), (PR, "nobody"), (PR, ""), (None,)) + [PM.clear_user_permissions_for_doctype(doctype="User", user=CLERK2), ups(), trail6()]', "PM.add_user_permission(PR, 'ref-a', FOLLOW); PM.add_user_permission(TREE, 't-a', FOLLOW)"),
]


def data(**kw):
	return {"user": "m5-follow@example.com", "doctype": "M5 Perm Ref", "docname": "ref-a", "apply_to_all_doctypes": 1, "applicable_doctypes": [], "is_default": 0, "hide_descendants": 0, **kw}


_ALL, _TWO, _ONE = data(), data(apply_to_all_doctypes=0, applicable_doctypes=["M5 Perm Doc", "M5 Order"]), data(apply_to_all_doctypes=0, applicable_doctypes=["M5 Order"])
C += [
	shared("b6a c add_user_permissions for all, each user", f'each_user(lambda: UP.add_user_permissions({_ALL!r}), {_UPS})'),
	shared("b6a c add_user_permissions for two DocTypes, each user", f'each_user(lambda: UP.add_user_permissions(json.dumps({_TWO!r})), {_UPS})'),
	shared("b6a c add_user_permissions from one kind to the other",
	 f'[[UP.add_user_permissions(x), ups("user=%r" % FOLLOW), PM.get_user_permissions(FOLLOW)] for x in ({_ALL!r}, {_ALL!r}, {_TWO!r}, {_ONE!r}, {_ONE!r}, {_TWO!r}, {_ALL!r}, {_ONE!r})] + [trail6()]'),
	shared("b6a c add_user_permissions, a tree and a default",
	 f'[UP.add_user_permissions({data(doctype="M5 Tree", docname="t-a", is_default=1)!r}), UP.add_user_permissions({data(doctype="M5 Tree", docname="t-b", hide_descendants=1)!r}), out(lambda: UP.add_user_permissions({data(doctype="M5 Tree", docname="t-c", is_default=1)!r})) and None, ups("user=%r" % FOLLOW), PM.get_user_permissions(FOLLOW)]'),
	shared("b6a c add_user_permissions, odd data",
	 'def go(x):\n    frappe.db.savepoint("q6a_d"); r = [out(lambda: UP.add_user_permissions(x)), ups("user=%r" % FOLLOW), mlog()]; frappe.db.rollback(save_point="q6a_d"); frappe.local.message_log = []; clean6(); return r\n'
	 f'[go(x) for x in ({data(apply_to_all_doctypes=0)!r}, {data(apply_to_all_doctypes="1")!r}, {data(apply_to_all_doctypes=True)!r}, {data(apply_to_all_doctypes="1", applicable_doctypes=["M5 Order"])!r}, {data(applicable_doctypes=None, apply_to_all_doctypes=0)!r},'
	 f' {data(applicable_doctypes="M5 Order", apply_to_all_doctypes=0)!r}, {data(docname="nope")!r}, {data(user="nobody@example.com")!r}, {data(user=None)!r}, {data(doctype="Nope")!r}, {data(applicable_doctypes=["Nope"], apply_to_all_doctypes=0)!r}, {{}}, "", "not json", "[]", "5", None, 5, [["user", FOLLOW]])]'),
	shared("b6a c route add_user_permissions, each user, as the desk posts it",
	 f'[[u, frappe.db.savepoint("q6a_r"), route("frappe.core.doctype.user_permission.user_permission.add_user_permissions", {{"data": json.dumps(x)}}, user=u), ups("user=%r" % FOLLOW), frappe.db.rollback(save_point="q6a_r"), clean6()] for x in ({_ALL!r}, {_ONE!r}) for u in WHO]'),
	shared("b6a c route add_user_permissions, other arguments", f'[route("frappe.core.doctype.user_permission.user_permission.add_user_permissions", x) for x in ({{}}, {{"data": {_ALL!r}}}, {{"data": 5}}, {{"data": ["x"]}}, {{"data": "x", "more": 1}})]'),
	shared("b6a c check_applicable_doc_perm and clear_user_permissions, each user",
	 '[each_user(lambda: [out(lambda a=a: sorted(UP.check_applicable_doc_perm(*a), key=str)) for a in ((CLERK, PR, "ref-a"), (CLERK, PR, "ref-b"), (CLERK, PR, "x"), (CLERK2, "User", CLERK2))]), each_user(lambda: [UP.clear_user_permissions(CLERK, PR), UP.clear_user_permissions(CLERK, PR)], lambda: ups("user=%r" % CLERK))]'),
	shared("b6a c clear_user_permissions, the shared keys", '[gone6(lambda: UP.clear_user_permissions(CLERK, PR), CLERK), gone6(lambda: UP.clear_user_permissions(CLERK, PR), CLERK)]'),
	shared("b6a c route the other whitelisted names, each user",
	 '[route("frappe.core.doctype.user_permission.user_permission." + n, f, user=u) for n, f in (("get_current_user_permissions", {}), ("check_applicable_doc_perm", {"user": CLERK, "doctype": PR, "docname": "ref-b"}), ("clear_user_permissions", {"user": "nobody", "for_doctype": PR})) for u in WHO]'),
	shared("b6a c the other names called by path",
	 '[route(n, {"doctype": PR, "name": "ref-a", "user": FOLLOW}, user=u) for n in ("frappe.permissions.add_user_permission", "frappe.permissions.remove_user_permission", "frappe.permissions.clear_user_permissions_for_doctype", "frappe.core.doctype.user_permission.user_permission.insert_user_perm", "frappe.core.doctype.user_permission.user_permission.get_user_permissions") for u in ("Administrator", CLERK, "Guest")]'),
	seen("b6a c which names HTTP refuses",
	 'allowed6(["frappe.permissions.add_user_permission", "frappe.permissions.remove_user_permission", "frappe.permissions.clear_user_permissions_for_doctype"] + ["frappe.core.doctype.user_permission.user_permission." + n for n in ("add_user_permissions", "get_current_user_permissions", "check_applicable_doc_perm", "clear_user_permissions", "insert_user_perm", "get_user_permissions", "get_permitted_documents", "user_permission_exists", "remove_applicable", "remove_apply_to_all", "update_applicable")])'),
	shared("b6a c the helpers",
	 '[UP.insert_user_perm(FOLLOW, PR, "ref-a"), UP.insert_user_perm(FOLLOW, PR, "ref-b", 0, 0, apply_to_all=None, applicable=PD), UP.insert_user_perm(FOLLOW, PR, "ref-b", applicable="M5 Order"), UP.update_applicable([PD, "M5 Order", "x"], ["M5 Order"], FOLLOW, PR, "ref-b"), ups("user=%r" % FOLLOW), UP.remove_apply_to_all(FOLLOW, PR, "ref-a"), UP.remove_applicable(["M5 Order"], FOLLOW, PR, "ref-b"), ups("user=%r" % FOLLOW)]'),
	seen("b6a c get_desk_link", 'each6(lambda *a, **k: frappe.get_desk_link(*a), (PR, "ref-a"), (PR, "ref-a", True), (PR, "ref-a", True, True), (PR, "nope"), ("User", CLERK, True), ("User Permission", "x y/z"), (AD, "q5b-html"), (AD, "q5b-html", True))'),
	seen("b6a c get_desk_link as ERPNext and HRMS call it",
	 'L = frappe.get_desk_link\nr = [out(f) for f in (lambda: L(PR, "ref-a", open_in_new_tab=True), lambda: L(AD, "q5b-a1", show_title_with_name=True), lambda: L(AD, "q5b-a1", show_title_with_name=True, open_in_new_tab=True), lambda: L(doctype=TREE, name="t-a"), lambda: L(TREE, "t-a", 1, 1),'
	 ' lambda: L(PR, None), lambda: L(PR, ""), lambda: L(PR, 5), lambda: L(PR, ["ref-a"]), lambda: L(PR, "ref-ü/&\\"\'<b>", True), lambda: L(None, "x"), lambda: L("Nope", "x"), lambda: L("System Settings", "System Settings"), lambda: L("User", "Administrator"), lambda: L("User", "Guest", show_title_with_name="0"))]\n'
	 'r += [as_user(u, lambda: L(PD, "d-c")) for u in (CLERK, WEB, "Guest")]\nlang = frappe.local.lang\ntry:\n    frappe.local.lang = "de"; r += [L("User", CLERK, True), L("Role", "System Manager"), type(L("Role", "Guest")).__name__]\nfinally:\n    frappe.local.lang = lang\nr + [mlog()]', 'frappe._("x"); frappe._("x", "de"); [frappe.get_meta(d) for d in (AD, TREE, PR, PD, "User", "Role", "System Settings")]'),
	seen("b6a c names of the modules", 'import inspect\n[[n, str(inspect.signature(getattr(m, n)))] for m, ns in ((PM, ("add_user_permission", "remove_user_permission", "clear_user_permissions_for_doctype")), (UP, ("get_current_user_permissions", "get_user_permissions", "user_permission_exists", "get_permitted_documents", "check_applicable_doc_perm", "clear_user_permissions", "add_user_permissions", "insert_user_perm", "remove_applicable", "remove_apply_to_all", "update_applicable")), (frappe, ("get_desk_link",))) for n in ns]'),
]

CASES = [*A, *B, *C]
assert len({c[0] for c in CASES}) == len(CASES), "duplicate label"

BEFORE_CASE = _5b.BEFORE_CASE
AFTER_CASE = "clean6()"
LIFECYCLE = LIFECYCLE_QA
