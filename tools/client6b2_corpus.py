"""The corpus of tools/db-diff for BOT-03 batch 6b2 (the client's calls: frappe.client, the document methods, the
file download and the small names): `tools/db-diff --corpus client6b2_corpus`.

Same format and rules as tools/desk5b_corpus.py, whose PRELUDE, WARM, normalise, keep and BEFORE_CASE this one
extends. Labels: `b62 ` and the function. A call goes through `frappe.handler.execute_cmd` inside a request
(`api`), so the whitelist, the HTTP method and the types of the arguments decide first, as over HTTP; what is
compared is its answer or its error, everything it left on the response, the message log and the statements.
A case that writes compares its writes by full text and the rows it left (LIFECYCLE, `rows62`).

The document methods are qa_m5's (`qa_m5.doc_methods`), on a normal, a submittable, a Single and a child DocType.
"""

import os as _os
import sys as _sys

_sys.path.insert(0, _os.path.dirname(_os.path.abspath(__file__)))
import desk5b_corpus as _5b  # noqa: E402
import desk5c_corpus as _5c  # noqa: E402

SCRATCH = _5b.SCRATCH
LOCK_WAIT = _5b.LOCK_WAIT
DUPLICATE = _5b.DUPLICATE
FORGET = {}
SETUP = {}


def normalise(text):
	"""desk5b_corpus.normalise; the frames of an Error Log row's traceback, and stock's hash of them, name each
	implementation's own files (as in desk5c_corpus)."""
	return _5c._FINGERPRINT.sub("'<fingerprint>'", _5c._FRAMES.sub(r"\1 <frames>", _5b.normalise(text)))


keep = _5b.keep

PRELUDE = _5b.PRELUDE + '''
import json
import time
import frappe.apps, frappe.auth, frappe.client, frappe.handler

PD, PI, OD, SD, ST, FLO, ORD = ("M5 Perm Doc", "M5 Perm Item", "M5 Owner Doc", "M5 Select Doc", "M5 Settings",
	"M5 Flow Doc", "M5 Order")
MANAGER = "m5-clerk2@example.com"   # with the role System Manager for one call (`manager62`)
WHO = ("Administrator", CLERK, OTHER, WEB, "Guest", MANAGER)
FILE1 = "/private/files/qa1b.xlsx"


def plain62(v):
	try:
		return json.loads(frappe.as_json(v))
	except Exception as e:
		return ["not JSON", type(v).__name__, type(e).__name__]


def content62(v):
	"""A file's content: the fixture's workbook has each site's own times in it, so it is compared with the file
	of the site itself."""
	with open(frappe.get_site_path("private", "files", "qa1b.xlsx"), "rb") as f:
		return "the fixture's file" if f.read() == v else v


@contextmanager
def manager62():
	"""MANAGER is a System Manager here: the row goes with the case's transaction, the shared copies of his roles now."""
	def forget62():
		for key in ("roles", "user_permissions", "user_doc"):
			frappe.cache.hdel(key, MANAGER)
		frappe.local.role_permissions = {}
	frappe.db.sql("insert ignore into `tabHas Role` (name, parent, parenttype, parentfield, role, creation, modified, owner, modified_by)"
		" values ('b62-manager', %s, 'User', 'roles', 'System Manager', '2026-12-20', '2026-12-20', 'Administrator', 'Administrator')", MANAGER)
	forget62()
	try:
		yield
	finally:
		frappe.db.sql("delete from `tabHas Role` where name='b62-manager'")
		forget62()


def api(cmd, form=None, user="Administrator", http="GET", after=None):
	"""One call as the handler makes it, as `user`: [answer or error, what is on the response, the message log],
	and `after()` if there is one."""
	from werkzeug.test import EnvironBuilder
	from werkzeug.wrappers import Request

	saved = frappe.local.form_dict, frappe.local.response, frappe.local.message_log
	frappe.local.request = Request(EnvironBuilder(method=http, path=f"/api/method/{cmd}").get_environ())
	frappe.local.message_log = []
	if getattr(frappe.local, "request_cache", None) is not None:
		frappe.local.request_cache.clear()

	def run():
		frappe.local.form_dict = frappe._dict(form or {})
		frappe.local.response = frappe._dict({"docs": []})
		r = out(lambda: frappe.handler.execute_cmd(cmd))
		left = {k: content62(v) if isinstance(v, bytes) else v if isinstance(v, (str, int, type(None))) else plain62(v) for k, v in frappe.local.response.items()}
		return [r, left, mlog()]

	try:
		r = as_user(user, run)
		return r if after is None else [r, out(after)]
	finally:
		frappe.local.request = None
		frappe.local.form_dict, frappe.local.response, frappe.local.message_log = saved


def every(cmd, form=None, http="GET", users=WHO):
	return [[u, api(cmd, form, u, http)] for u in users]


_api62 = api


def api(cmd, form=None, user="Administrator", http="GET", after=None):
	if user != MANAGER:
		return _api62(cmd, form, user, http, after)
	with manager62():
		return _api62(cmd, form, user, http, after)


def rows62(dt, name, child=None):
	r = [frappe.db.sql(f"select * from `tab{dt}` where name=%s", name, as_dict=1)]
	if child:
		r.append(frappe.db.sql(f"select * from `tab{child}` where parent=%s order by idx, name", name, as_dict=1))
	return r


def stored(dt, name, /, **over):
	"""A document as a client holds it: read by Administrator, changed, sent back as JSON."""
	d = json.loads(frappe.as_json(frappe.get_doc(dt, name).as_dict()))
	d.update(over)
	return json.dumps(d)


def method62(form, user="Administrator", http="POST", after=None):
	return api("run_doc_method", form, user, http, after)


def file62(name, url=FILE1, private=1, **kw):
	"""One more File row with that URL (the file itself is the fixture's)."""
	values = {"name": name, "file_name": "qa1b.xlsx", "file_url": url, "is_private": private, "is_folder": 0,
		"owner": "Administrator", "modified_by": "Administrator", "creation": "2026-12-20 01:00:00",
		"modified": "2026-12-20 01:00:00", "docstatus": 0, "idx": 0, **kw}
	frappe.db.sql(f"insert into `tabFile` ({', '.join(f'`{k}`' for k in values)}) values ({', '.join(['%s'] * len(values))})",
		tuple(values.values()))


def other62():
	"""A document of Administrator's that is shared with nobody (the fixture's are), and one of the clerk's."""
	for name, owner in (("b62-other", "Administrator"), ("b62-mine", CLERK)):
		frappe.db.sql("insert into `tabM5 Owner Doc` (name, title, amount, owner, modified_by, creation, modified, docstatus, idx)"
			" values (%s, %s, 1, %s, 'Administrator', '2026-12-20 01:00:00', '2026-12-20 01:00:00', 0, 0)", (name, name, owner))


def errors62():
	"""The Error Log rows get_apps wrote. The table's engine has no transactions, so they are deleted here."""
	rows = frappe.db.sql("select method, owner from `tabError Log` where method like '%%has_permission%%' order by creation, name")
	if rows:
		frappe.db.sql("delete from `tabError Log` where method like '%%has_permission%%'")
	return rows


@contextmanager
def screen62(entries):
	"""qa_m5's `add_to_apps_screen` hook for one case."""
	old = frappe.get_hooks
	def hooks(hook=None, default="_KEEP_DEFAULT_LIST", app_name=None):
		if hook == "add_to_apps_screen" and app_name == "qa_m5":
			return [frappe._dict(e) for e in entries]
		return old(hook, default, app_name)
	frappe.get_hooks = hooks
	try:
		yield
	finally:
		frappe.get_hooks = old
'''

if "import contextmanager" not in PRELUDE:
	PRELUDE = "from contextlib import contextmanager\n" + PRELUDE

WARM = _5b.WARM + '''
for _dt in ("M5 Perm Doc", "M5 Perm Item", "M5 Owner Doc", "M5 Select Doc", "M5 Settings", "M5 Flow Doc", "M5 Order", "M5 Plain Doc",
		"M5 Series Item", "Social Login Key", "Installed Applications", "Installed Application", "File", "DocShare", "Role", "Version"):
	frappe.get_meta(_dt)
for _dt in ("System Settings", "Website Settings"):
	frappe.get_doc(_dt)
for _u in WHO:
	as_user(_u, lambda: [frappe.has_permission(d) for d in (PD, OD, SD, ST, FLO, ORD)])
'''

C = "frappe.client."
CASES = []
LIFECYCLE = set()


def case(label, code, writes=False, setup=None):
	CASES.append((f"b62 {label}", code, "run"))
	if writes:
		LIFECYCLE.add(f"b62 {label}")
	if setup:
		SETUP[f"b62 {label}"] = setup


def users(label, cmd, form, http="GET", setup=None):
	case(label, f"every({cmd!r}, {form!r}, {http!r})", setup=setup)


# ---- get_count ----------------------------------------------------------------------------------------
_COUNT = {
	"no filters": {"doctype": "M5 Perm Doc"},
	"dict": {"doctype": "M5 Perm Doc", "filters": {"ref": "ref-a"}},
	"dict json": {"doctype": "M5 Perm Doc", "filters": '{"ref": "ref-a"}'},
	"dict operator json": {"doctype": "M5 Perm Doc", "filters": '{"amount": [">", 15], "title": ["like", "d%"]}'},
	"list json": {"doctype": "M5 Perm Doc", "filters": '[["M5 Perm Doc", "amount", ">", 15]]'},
	"list": {"doctype": "M5 Perm Doc", "filters": [["amount", ">", 15], ["ref", "is", "set"]]},
	"list with false": {"doctype": "M5 Perm Doc", "filters": '[["M5 Perm Doc", "ref", "=", "ref-a", false]]'},
	"child table filter": {"doctype": "M5 Perm Doc", "filters": '[["M5 Perm Item", "code", "=", "c-1"]]'},
	"child table filter masked like": {"doctype": "M5 Perm Doc", "filters": '[["M5 Perm Item", "code", "like", "c%"]]'},
	"other table filter": {"doctype": "M5 Perm Doc", "filters": '[["User", "name", "=", "Administrator"]]'},
	"permlevel filter": {"doctype": "M5 Perm Doc", "filters": '{"secret": "s-a"}'},
	"masked filter": {"doctype": "M5 Perm Doc", "filters": '{"phone": "5551234567"}'},
	"masked filter like": {"doctype": "M5 Perm Doc", "filters": '{"phone": ["like", "555%"]}'},
	"name string": {"doctype": "M5 Perm Doc", "filters": "d-a"},
	"number string": {"doctype": "M5 Perm Doc", "filters": "12"},
	"true string": {"doctype": "M5 Perm Doc", "filters": "true"},
	"quoted string": {"doctype": "M5 Perm Doc", "filters": '"d-a"'},
	"broken json": {"doctype": "M5 Perm Doc", "filters": '{"ref": '},
	"empty string": {"doctype": "M5 Perm Doc", "filters": ""},
	"null string": {"doctype": "M5 Perm Doc", "filters": "null"},
	"no such field": {"doctype": "M5 Perm Doc", "filters": '{"nofield": 1}'},
	"function in filters": {"doctype": "M5 Perm Doc", "filters": '[["sleep(1)", "=", 0]]'},
	"sql in operator": {"doctype": "M5 Perm Doc", "filters": '[["name", "= 1 or 1", 1]]'},
	"other arguments": {"doctype": "M5 Perm Doc", "distinct": "true", "limit": "2", "fields": '["ref"]', "or_filters": '{"ref": "ref-c"}'},
	"limit": {"doctype": "M5 Perm Doc", "limit": 2},
	"limit zero": {"doctype": "M5 Perm Doc", "limit": 0},
	"distinct child": {"doctype": "M5 Perm Doc", "distinct": "true", "filters": '[["M5 Perm Item", "item", "like", "i%"]]'},
	"with ignore_permissions": {"doctype": "M5 Perm Doc", "ignore_permissions": 1, "user": "Administrator"},
	"debug and cache": {"doctype": "M5 Perm Doc", "cache": 1, "debug": "0"},
	"owner doc": {"doctype": "M5 Owner Doc"},
	"select doc": {"doctype": "M5 Select Doc"},
	"select doc filter": {"doctype": "M5 Select Doc", "filters": '{"hidden": "H30"}'},
	"single": {"doctype": "M5 Settings"},
	"child doctype": {"doctype": "M5 Perm Item"},
	"child doctype with parent": {"doctype": "M5 Perm Item", "parent_doctype": "M5 Perm Doc"},
	"user": {"doctype": "User", "filters": {"name": "Administrator"}},
	"doctype": {"doctype": "DocType", "filters": {"name": "M5 Perm Doc"}},
	"no such doctype": {"doctype": "No Such 6b2"},
	"empty doctype": {"doctype": ""},
	"no doctype": {},
	"doctype list": {"doctype": ["M5 Perm Doc"]},
	"filters number": {"doctype": "M5 Perm Doc", "filters": 5},
	"run sent": {"doctype": "M5 Perm Doc", "run": 0},
	"run sent, no right to read": {"doctype": "M5 Settings", "run": "1"},
	"args sent": {"doctype": "M5 Perm Doc", "args": "1"},
}
for _k, _v in _COUNT.items():
	users(f"get_count {_k}", C + "get_count", _v)
case("get_count post", 'every("frappe.client.get_count", {"doctype": PD}, "POST")')
case("get_count bank statement import", 'every("frappe.client.get_count", {"doctype": ORD, "filters": json.dumps({"docstatus": 0, "title": ["like", "O-%"]})})')
case("reportview get_count", 'every("frappe.desk.reportview.get_count", {"doctype": PD, "filters": json.dumps([[PD, "ref", "=", "ref-a"]]), "fields": "[]", "distinct": "false"})')
case("reportview get_count run sent", 'every("frappe.desk.reportview.get_count", {"doctype": PD, "run": "1"})')
case("reportview get_count no doctype", 'every("frappe.desk.reportview.get_count", {})')
case("get_count direct", '[out(lambda: frappe.client.get_count(PD)), out(lambda: frappe.client.get_count(PD, {"ref": "ref-a"})), frappe.form_dict]')
case("get_safe_filters", 'from frappe.utils import get_safe_filters as g; [out(lambda: g(v)) for v in ("", None, "{}", "5", "5.5", "true", "null", "x", "[1]", \'{"a": 1}\', \'"q"\', 5, 0, [], {}, (1,), {"a": 1}, " 7 ", "1e3", "NaN")]')

# ---- get_value ----------------------------------------------------------------------------------------
_VALUE = {
	"by name": {"doctype": "M5 Perm Doc", "filters": "d-a", "fieldname": "amount"},
	"by name json": {"doctype": "M5 Perm Doc", "filters": '{"name": "d-a"}', "fieldname": '["name", "amount", "ref"]'},
	"by dict": {"doctype": "M5 Perm Doc", "filters": {"name": "d-a"}, "fieldname": ["title", "ref"]},
	"list filters": {"doctype": "M5 Perm Doc", "filters": '[["name", "=", "d-a"]]', "fieldname": "title"},
	"user permission": {"doctype": "M5 Perm Doc", "filters": "d-b", "fieldname": "title"},
	"shared": {"doctype": "M5 Perm Doc", "filters": "d-c", "fieldname": "title"},
	"query hidden": {"doctype": "M5 Perm Doc", "filters": "pq-hidden", "fieldname": "title"},
	"hook denied": {"doctype": "M5 Perm Doc", "filters": "hp-denied", "fieldname": "title"},
	"permlevel": {"doctype": "M5 Perm Doc", "filters": "d-a", "fieldname": "secret"},
	"permlevel in list": {"doctype": "M5 Perm Doc", "filters": "d-a", "fieldname": '["name", "secret"]'},
	"permlevel filter": {"doctype": "M5 Perm Doc", "filters": '{"secret": "s-a"}', "fieldname": "name"},
	"permlevel filter like": {"doctype": "M5 Perm Doc", "filters": '{"secret": ["like", "s%"]}', "fieldname": "name"},
	"masked": {"doctype": "M5 Perm Doc", "filters": "d-a", "fieldname": '["phone", "email_addr", "due"]'},
	"masked filter": {"doctype": "M5 Perm Doc", "filters": '{"phone": "5551234567"}', "fieldname": "name"},
	"star": {"doctype": "M5 Perm Doc", "filters": "d-a", "fieldname": "*"},
	"star list": {"doctype": "M5 Perm Doc", "filters": "d-a", "fieldname": '["*"]'},
	"table field": {"doctype": "M5 Perm Doc", "filters": "d-a", "fieldname": "lines"},
	"child column": {"doctype": "M5 Perm Doc", "filters": "d-a", "fieldname": "lines.code"},
	"link column": {"doctype": "M5 Perm Doc", "filters": "d-a", "fieldname": "ref.title"},
	"function": {"doctype": "M5 Perm Doc", "filters": "d-a", "fieldname": "count(name)"},
	"function dict": {"doctype": "M5 Perm Doc", "filters": "d-a", "fieldname": '[{"COUNT": "name", "as": "n"}]'},
	"function sleep": {"doctype": "M5 Perm Doc", "filters": "d-a", "fieldname": "sleep(1)"},
	"alias": {"doctype": "M5 Perm Doc", "filters": "d-a", "fieldname": "title as t"},
	"subquery": {"doctype": "M5 Perm Doc", "filters": "d-a", "fieldname": "(select name from tabUser limit 1)"},
	"no such field": {"doctype": "M5 Perm Doc", "filters": "d-a", "fieldname": "nofield"},
	"no such document": {"doctype": "M5 Perm Doc", "filters": "none-6b2", "fieldname": "title"},
	"no filters": {"doctype": "M5 Perm Doc", "fieldname": "title"},
	"empty filters": {"doctype": "M5 Perm Doc", "filters": "{}", "fieldname": "title"},
	"number filters": {"doctype": "M5 Perm Doc", "filters": "12", "fieldname": "title"},
	"empty fieldname": {"doctype": "M5 Perm Doc", "filters": "d-a", "fieldname": ""},
	"no fieldname": {"doctype": "M5 Perm Doc", "filters": "d-a"},
	"fieldname dict": {"doctype": "M5 Perm Doc", "filters": "d-a", "fieldname": {"COUNT": "name"}},
	"as_dict zero": {"doctype": "M5 Perm Doc", "filters": "d-a", "fieldname": "title", "as_dict": "0"},
	"as_dict zero list": {"doctype": "M5 Perm Doc", "filters": "d-a", "fieldname": '["name", "title"]', "as_dict": 0},
	"debug": {"doctype": "M5 Perm Doc", "filters": "d-a", "fieldname": "title", "debug": "0"},
	"with ignore_permissions": {"doctype": "M5 Perm Doc", "filters": "d-c", "fieldname": "secret", "ignore_permissions": 1, "user": "Administrator"},
	"owner doc own": {"doctype": "M5 Owner Doc", "filters": "own-clerk", "fieldname": "title"},
	"owner doc other": {"doctype": "M5 Owner Doc", "filters": "own-admin", "fieldname": "title"},
	"owner doc hidden": {"doctype": "M5 Owner Doc", "filters": "own-hidden", "fieldname": "title"},
	"select doc": {"doctype": "M5 Select Doc", "filters": "s-1", "fieldname": "title"},
	"select doc hidden": {"doctype": "M5 Select Doc", "filters": "s-1", "fieldname": "hidden"},
	"select doc filter": {"doctype": "M5 Select Doc", "filters": '{"hidden": "H30"}', "fieldname": "name"},
	"single": {"doctype": "M5 Settings", "fieldname": "title"},
	"single list": {"doctype": "M5 Settings", "fieldname": '["title", "limit"]'},
	"single filters": {"doctype": "M5 Settings", "fieldname": "title", "filters": '{"name": "M5 Settings"}'},
	"single filters other": {"doctype": "M5 Settings", "fieldname": "title", "filters": '{"limit": 99}'},
	"single name": {"doctype": "M5 Settings", "fieldname": "title", "filters": "M5 Settings"},
	"single no field": {"doctype": "M5 Settings", "fieldname": "nofield"},
	"single as_dict zero": {"doctype": "M5 Settings", "fieldname": '["title", "limit"]', "as_dict": 0},
	"single star": {"doctype": "M5 Settings", "fieldname": "*"},
	"single table": {"doctype": "M5 Settings", "fieldname": "items"},
	"system settings": {"doctype": "System Settings", "fieldname": "time_zone"},
	"system settings filter": {"doctype": "System Settings", "fieldname": "language", "filters": '[["System Settings", "language", "=", "en"]]'},
	"website settings": {"doctype": "Website Settings", "fieldname": '["app_name", "home_page"]'},
	"child": {"doctype": "M5 Perm Item", "filters": "d-a-1", "fieldname": "item"},
	"child parent": {"doctype": "M5 Perm Item", "filters": "d-a-1", "fieldname": "item", "parent": "M5 Perm Doc"},
	"child parent masked": {"doctype": "M5 Perm Item", "filters": "d-a-1", "fieldname": "code", "parent": "M5 Perm Doc"},
	"child parent masked filter": {"doctype": "M5 Perm Item", "filters": '{"code": "c-1"}', "fieldname": "name", "parent": "M5 Perm Doc"},
	"child parent refused row": {"doctype": "M5 Perm Item", "filters": "d-b-1", "fieldname": "item", "parent": "M5 Perm Doc"},
	"child wrong parent": {"doctype": "M5 Perm Item", "filters": "d-a-1", "fieldname": "item", "parent": "M5 Order"},
	"child parent not stored": {"doctype": "M5 Perm Item", "filters": "d-a-1", "fieldname": "item", "parent": "No Such 6b2"},
	"user keys": {"doctype": "User", "filters": "Administrator", "fieldname": '["name", "enabled", "user_type"]'},
	"user password": {"doctype": "User", "filters": "Administrator", "fieldname": "new_password"},
	"own user": {"doctype": "User", "filters": "m5-clerk@example.com", "fieldname": '["name", "full_name"]'},
	"no such doctype": {"doctype": "No Such 6b2", "filters": "x", "fieldname": "name"},
	"empty doctype": {"doctype": "", "filters": "x", "fieldname": "name"},
	"no doctype": {"fieldname": "name"},
}
for _k, _v in _VALUE.items():
	users(f"get_value {_k}", C + "get_value", _v)
for _n in ("b62-other", "b62-mine"):
	users(f"get_value unshared {_n}", C + "get_value", {"doctype": "M5 Owner Doc", "filters": _n, "fieldname": "title"}, setup="other62()")
	for _p in ("read", "write", "delete", "share"):
		users(f"has_permission unshared {_n} {_p}", C + "has_permission", {"doctype": "M5 Owner Doc", "docname": _n, "perm_type": _p}, setup="other62()")
	users(f"get_doc_permissions unshared {_n}", C + "get_doc_permissions", {"doctype": "M5 Owner Doc", "docname": _n}, setup="other62()")
users("get_count unshared", C + "get_count", {"doctype": "M5 Owner Doc"}, setup="other62()")
case("get_value post", 'every("frappe.client.get_value", {"doctype": PD, "filters": "d-a", "fieldname": "title"}, "POST")')
case("get_value direct", '[out(lambda: frappe.client.get_value(PD, "title", "d-a")), out(lambda: frappe.client.get_value(PD, ["name", "ref"], {"ref": "ref-c"}, as_dict=False)), out(lambda: frappe.client.get_value(PD, "title", 5)), out(lambda: frappe.client.get_value(ST, "limit"))]')
case("get_single_values", '[[u, as_user(u, lambda: [out(lambda: frappe.client.get_single_values(ST, f, x, d)) for f, x, d in ((["title"], None, True), (["title", "limit"], {"limit": 99}, True), (["title"], {"name": ST}, False), (["title"], "M5 Settings", True), (["secret"], None, True), ([], None, True))])] for u in WHO]')
case("_filter_fieldnames", 'f = frappe.client._filter_fieldnames; [out(lambda: f(x)) for x in ({"a": 1, "b": 2}, [["a", "=", 1]], [["D", "a", "=", 1]], [["D", "a", "=", 1, False]], ["a", "=", 1], ["D", "a", "=", 1], [{"a": 1}], [], {}, None, "x", [["a"]], [["a", 1]], [("a", "=", 1)], [["a", "=", 1], "and", ["b", "=", 2]])]')

# ---- get_single_value, has_permission, get_doc_permissions --------------------------------------------
for _k, _v in {
	"m5": {"doctype": "M5 Settings", "field": "title"},
	"m5 limit": {"doctype": "M5 Settings", "field": "limit"},
	"system": {"doctype": "System Settings", "field": "time_zone"},
	"check": {"doctype": "System Settings", "field": "enable_scheduler"},
	"password field": {"doctype": "Social Login Key", "field": "client_secret"},
	"no field": {"doctype": "M5 Settings", "field": "nofield"},
	"table": {"doctype": "M5 Settings", "field": "items"},
	"not single": {"doctype": "M5 Perm Doc", "field": "title"},
	"child": {"doctype": "M5 Perm Item", "field": "item"},
	"no doctype": {"doctype": "No Such 6b2", "field": "title"},
	"empty": {"doctype": "", "field": ""},
	"missing argument": {"doctype": "M5 Settings"},
	"fieldname": {"doctype": "M5 Settings", "fieldname": "title"},
	"list": {"doctype": "M5 Settings", "field": ["title"]},
}.items():
	users(f"get_single_value {_k}", C + "get_single_value", _v)

_DOCS = (("M5 Perm Doc", ("d-a", "d-b", "d-c", "d-empty", "pq-hidden", "hp-denied", "none-6b2")),
	("M5 Owner Doc", ("own-clerk", "own-admin", "own-other", "own-hidden")),
	("M5 Select Doc", ("s-1",)), ("M5 Settings", ("M5 Settings", "x")), ("M5 Perm Item", ("d-a-1", "none")),
	("User", ("m5-clerk@example.com", "Administrator")), ("No Such 6b2", ("x",)), ("M5 Perm Ref", ("ref-a", "ref-b")),
	("M5 Assign Doc", ("q5b-a1", "q5b-a2")))
for _dt, _names in _DOCS:
	for _n in _names:
		for _p in (("read", "write", "delete") if _dt in ("M5 Perm Doc", "M5 Owner Doc") else ("read",)):
			users(f"has_permission {_dt} {_n} {_p}", C + "has_permission", {"doctype": _dt, "docname": _n, "perm_type": _p})
		users(f"get_doc_permissions {_dt} {_n}", C + "get_doc_permissions", {"doctype": _dt, "docname": _n})
for _k, _v in {
	"default": {"doctype": "M5 Perm Doc", "docname": "d-a"},
	"upper": {"doctype": "M5 Perm Doc", "docname": "d-a", "perm_type": "WRITE"},
	"bogus": {"doctype": "M5 Perm Doc", "docname": "d-a", "perm_type": "bogus"},
	"empty type": {"doctype": "M5 Perm Doc", "docname": "d-a", "perm_type": ""},
	"empty name": {"doctype": "M5 Perm Doc", "docname": ""},
	"int name": {"doctype": "M5 Perm Doc", "docname": 5},
	"dict name": {"doctype": "M5 Perm Doc", "docname": {"name": "d-a"}},
	"no name": {"doctype": "M5 Perm Doc"},
	"submit": {"doctype": "M5 Order", "docname": "O-10", "perm_type": "submit"},
	"create": {"doctype": "M5 Order", "docname": "O-10", "perm_type": "create"},
	"select": {"doctype": "M5 Select Doc", "docname": "s-1", "perm_type": "select"},
	"share": {"doctype": "M5 Perm Doc", "docname": "d-c", "perm_type": "share"},
}.items():
	users(f"has_permission {_k}", C + "has_permission", _v)
	users(f"get_doc_permissions {_k}", C + "get_doc_permissions", {k: v for k, v in _v.items() if k != "perm_type"})
case("has_permission type not text", '[api("frappe.client.has_permission", {"doctype": PD, "docname": "d-a", "perm_type": 5}, u, "POST") for u in WHO]')

# ---- save ---------------------------------------------------------------------------------------------
_AFTER = {"M5 Perm Doc": "lambda: rows62(PD, {n!r}, PI)", "M5 Owner Doc": "lambda: rows62(OD, {n!r})",
	"M5 Order": "lambda: rows62(ORD, {n!r}, 'M5 Order Item')", "M5 Select Doc": "lambda: rows62(SD, {n!r})",
	"M5 Settings": "lambda: frappe.db.sql('select field, value from tabSingles where doctype=%s order by field', ST)"}
_ALL = ("Administrator", "CLERK", "OTHER", "WEB", "Guest", "MANAGER")
_TWO = ("Administrator", "CLERK")


def save(label, dt, name, over="", who=_ALL, http="POST", setup=None):
	for u in who:
		q = u if u.isupper() else repr(u)
		case(f"save {label} as {u}", f"api('frappe.client.save', {{'doc': stored({dt!r}, {name!r}{over})}}, {q}, {http!r}, {_AFTER[dt].format(n=name)})", writes=True, setup=setup)


save("own", "M5 Perm Doc", "d-a", ", amount=11")
save("not allowed ref", "M5 Perm Doc", "d-b", ", amount=11")
save("shared for read", "M5 Perm Doc", "d-c", ", amount=11", ("CLERK", "OTHER"))
save("query hidden", "M5 Perm Doc", "pq-hidden", ", amount=11", ("CLERK",))
save("hook denied", "M5 Perm Doc", "hp-denied", ", amount=11", ("CLERK",))
save("hook denied by a new title", "M5 Perm Doc", "hp-denied", ", title='x'", ("CLERK",))
save("ref to a refused one", "M5 Perm Doc", "d-a", ", ref='ref-c'", ("CLERK",))
save("permlevel", "M5 Perm Doc", "d-b", ", secret='changed'", _TWO)
save("masked as shown", "M5 Perm Doc", "d-b", ", phone='XXXXXX', email_addr='XXXXXX', due='XX-XX-XXXX'", ("CLERK",))
save("masked changed", "M5 Perm Doc", "d-b", ", phone='777'", _TWO)
save("child added", "M5 Perm Doc", "d-b", ", lines=[{'item': 'n', 'code': 'c-9', 'name': 'b62-row', '__islocal': 1, 'doctype': 'M5 Perm Item'}]", _TWO)
save("children removed", "M5 Perm Doc", "d-b", ", lines=[]", _TWO)
save("child of another document", "M5 Perm Doc", "d-b", ", lines=[{'item': 'n', 'name': 'd-a-1', 'doctype': 'M5 Perm Item'}]", _TWO)
save("other owner", "M5 Perm Doc", "d-b", ", owner='m5-other@example.com', creation='2020-01-01 00:00:00'", _TWO)
save("flags sent", "M5 Perm Doc", "hp-denied", ", amount=11, flags={'ignore_permissions': 1}, ignore_permissions=1", ("CLERK",))
save("stale", "M5 Perm Doc", "d-b", ", modified='2020-01-01 00:00:00'", _TWO)
save("no modified", "M5 Perm Doc", "d-b", ", modified=None", _TWO)
save("renamed", "M5 Perm Doc", "d-b", ", name='none-6b2'", _TWO)
save("mandatory", "M5 Perm Doc", "d-b", ", title=''", _TWO)
save("bad link", "M5 Perm Doc", "d-b", ", other_ref='no-ref'", _TWO)
save("unknown keys", "M5 Perm Doc", "d-b", ", nofield='x', __onload={'a': 1}, save='x'", _TWO)
save("unchanged", "M5 Perm Doc", "d-b", "", _TWO)
save("own document", "M5 Owner Doc", "own-clerk", ", amount=5")
save("other's document", "M5 Owner Doc", "own-admin", ", amount=5")
save("other's document as mine", "M5 Owner Doc", "own-admin", ", amount=5, owner='m5-clerk@example.com'", ("CLERK",))
save("unshared document", "M5 Owner Doc", "b62-other", ", amount=5", setup="other62()")
save("unshared document as mine", "M5 Owner Doc", "b62-other", ", amount=5, owner='m5-clerk@example.com'", ("CLERK",), setup="other62()")
save("unshared document as new", "M5 Owner Doc", "b62-other", ", amount=5, owner='m5-clerk@example.com', __islocal=1", ("CLERK",), setup="other62()")
save("mine", "M5 Owner Doc", "b62-mine", ", amount=5", setup="other62()")
save("everyone's document", "M5 Owner Doc", "own-other", ", amount=5", ("CLERK", "OTHER"))
save("select only", "M5 Select Doc", "s-1", ", code='x'", ("CLERK",))
save("single", "M5 Settings", "M5 Settings", ", title='b62'")
save("single other name", "M5 Settings", "M5 Settings", ", title='b62', name='x'", ("Administrator",))
save("draft", "M5 Order", "O-10", ", amount=5", _TWO)
save("draft submitted", "M5 Order", "O-10", ", docstatus=1", _TWO)
save("draft cancelled", "M5 Order", "O-10", ", docstatus=2", ("Administrator",))
save("by put", "M5 Perm Doc", "d-a", ", amount=11", ("Administrator", "CLERK", "Guest"), "PUT")
save("by get", "M5 Perm Doc", "d-a", ", amount=11", ("Administrator", "CLERK", "Guest"), "GET")
save("by delete", "M5 Perm Doc", "d-a", ", amount=11", ("Administrator",), "DELETE")
for _k, _v in {
	"dict": "{'doc': {'doctype': PD, 'name': 'b62-new', 'title': 'b62-new', '__islocal': 1}}",
	"new with name": "{'doc': json.dumps({'doctype': PD, 'name': 'b62-new', 'title': 'b62-new', '__islocal': 1})}",
	"missing with name": "{'doc': json.dumps({'doctype': PD, 'name': 'b62-new', 'title': 'b62-new'})}",
	"no doctype": "{'doc': json.dumps({'name': 'd-a'})}",
	"unknown doctype": "{'doc': json.dumps({'doctype': 'No Such 6b2', 'name': 'x'})}",
	"child row alone": "{'doc': stored(PI, 'd-a-1', item='alone')}",
	"list": "{'doc': json.dumps([{'doctype': PD, 'name': 'd-a'}])}",
	"text": "{'doc': json.dumps('d-a')}",
	"two names": "{'doc': json.dumps([PD, 'd-a'])}",
	"broken json": "{'doc': '{'}",
	"empty": "{'doc': ''}",
	"none": "{}",
	"number": "{'doc': 5}",
	"filters": "{'doc': json.dumps({'doctype': PD, 'name': {'like': 'd%'}})}",
	"project task": "{'doc': {**json.loads(stored(PD, 'd-a')), **{'amount': 3, 'ref': 'ref-b'}}}",
}.items():
	for _u in _TWO:
		case(f"save {_k} as {_u}", f"api('frappe.client.save', {_v}, {_u if _u.isupper() else repr(_u)}, 'POST', lambda: [rows62(PD, 'b62-new'), rows62(PD, 'd-a', PI)])", writes=True)

# ---- the routes without a document --------------------------------------------------------------------
for _h in ("GET", "POST"):
	users(f"get_logged_user {_h}", "frappe.auth.get_logged_user", {}, _h)
	users(f"get_timezones {_h}", "frappe.core.doctype.user.user.get_timezones", {}, _h)
	users(f"get_apps {_h}", "frappe.apps.get_apps", {}, _h)
	users(f"get_logged_user arguments {_h}", "frappe.auth.get_logged_user", {"user": "Administrator", "x": 1}, _h)
case("get_apps direct", "[as_user(u, lambda: [out(frappe.apps.get_apps), out(frappe.apps.get_apps)]) for u in WHO]")
for _k, _v in {
	"entry": "{'name': 'qa_m5', 'title': 'QA', 'route': '/qa', 'logo': '/l.png'}",
	"entry without title": "{'name': 'qa_m5'}",
	"two entries": "{'name': 'a', 'title': 'A', 'route': '/a'}, {'name': 'b', 'title': 'B', 'route': '/app/b'}",
	"permission yes": "{'name': 'qa_m5', 'title': 'QA', 'route': '/qa', 'has_permission': 'frappe.utils.now'}",
	"permission missing": "{'name': 'qa_m5', 'title': 'QA', 'route': '/qa', 'has_permission': 'frappe.utils.nosuch62.x'}",
	"permission refuses": "{'name': 'qa_m5', 'title': 'QA', 'route': '/qa', 'has_permission': 'qa_m5.perm.app_no'}",
	"permission of a user": "{'name': 'qa_m5', 'title': 'QA', 'route': '/qa', 'has_permission': 'qa_m5.perm.app_clerk'}",
	"permission breaks": "{'name': 'qa_m5', 'title': 'QA', 'route': '/qa', 'has_permission': 'qa_m5.perm.app_broken'}, {'title': 'second', 'route': '/b'}",
	"setup wizard text": "{'title': 'QA', 'route': '/qa', 'setup_wizard_text': 'Setup'}",
	"permission raises": "{'name': 'qa_m5', 'title': 'QA', 'route': '/qa', 'has_permission': 'frappe.throw'}",
}.items():
	case(f"get_apps {_k}", f"with screen62([{_v}]):\n\tr = every('frappe.apps.get_apps')\n[r, errors62()]", writes=True)

# ---- download_file ------------------------------------------------------------------------------------
D = "frappe.core.doctype.file.file.download_file"
for _k, _v in {
	"private": {"file_url": "/private/files/qa1b.xlsx"},
	"lost": {"file_url": "/private/files/qa1b-lost.xlsx"},
	"unknown": {"file_url": "/private/files/none-6b2.txt"},
	"dots": {"file_url": "/private/files/../files/qa1b.xlsx"},
	"site config": {"file_url": "/private/files/../../site_config.json"},
	"remote": {"file_url": "https://example.com/none-6b2.txt"},
	"like": {"file_url": "%"},
	"empty": {"file_url": ""},
	"none": {},
	"list": {"file_url": ["/private/files/qa1b.xlsx"]},
	"dict": {"file_url": {"like": "%"}},
	"operator json": {"file_url": '["like", "%"]'},
	"number": {"file_url": 5},
	"other arguments": {"file_url": "/private/files/qa1b.xlsx", "fid": "Home", "ignore_permissions": 1},
}.items():
	users(f"download_file {_k}", D, _v)
	if _k in ("private", "unknown"):
		users(f"download_file short {_k}", "download_file", _v)
		users(f"download_file post {_k}", D, _v, "POST")
		users(f"download_file handler {_k}", "frappe.handler.download_file", _v)
for _k, _s in {
	"attached readable": "file62('b62-f1', attached_to_doctype=PD, attached_to_name='d-a')",
	"attached refused": "file62('b62-f1', attached_to_doctype=PD, attached_to_name='hp-denied')",
	"attached own": "file62('b62-f1', attached_to_doctype=OD, attached_to_name='own-clerk')",
	"attached other's": "other62(); file62('b62-f1', attached_to_doctype=OD, attached_to_name='b62-other')",
	"attached shared": "file62('b62-f1', attached_to_doctype=OD, attached_to_name='own-admin')",
	"attached permlevel": "file62('b62-f1', attached_to_doctype=PD, attached_to_name='d-a', attached_to_field='secret')",
	"attached missing document": "file62('b62-f1', attached_to_doctype=PD, attached_to_name='none-6b2')",
	"attached twice": "file62('b62-f0', attached_to_doctype=PD, attached_to_name='hp-denied'); file62('b62-f1', attached_to_doctype=PD, attached_to_name='d-a')",
	"own": "file62('b62-f1', owner=CLERK)",
	"public row": "file62('b62-f1', private=0)",
	"no doctype": "file62('b62-f1', attached_to_doctype='No Such 6b2', attached_to_name='x')",
}.items():
	users(f"download_file {_k}", D, {"file_url": "/private/files/qa1b.xlsx"}, setup=_s)
users("download_file folder", D, {"file_url": "/private/files/b62"}, setup="file62('b62-f1', url='/private/files/b62', private=0, is_folder=1)")
users("download_file quoted name", D, {"file_url": "/files/b62 a%20b.txt"}, setup="file62('b62-f1', url='/files/b62 a%20b.txt', private=0)")


# ---- run_doc_method -----------------------------------------------------------------------------------
def runs(label, form, who=_ALL, http="POST", after="None", setup=None):
	for u in who:
		q = u if u.isupper() else repr(u)
		case(f"run_doc_method {label} as {u}", f"method62({form}, {q}, {http!r}, {after})", writes=True, setup=setup)


def dt(name, method, dt="PD", **more):
	return "{'dt': %s, 'dn': %r, 'method': %r%s}" % (dt, name, method, "".join(f", {k!r}: {v}" for k, v in more.items()))


def docs(name, method, dt="PD", over="", **more):
	return "{'docs': stored(%s, %r%s), 'method': %r%s}" % (dt, name, over, method, "".join(f", {k!r}: {v}" for k, v in more.items()))


for _shape in (dt, docs):
	_s = _shape.__name__
	runs(f"{_s} plain", _shape("d-b", "qa_plain"))
	runs(f"{_s} refused row", _shape("d-a", "qa_plain"))
	runs(f"{_s} shared", _shape("d-c", "qa_plain"), ("CLERK", "OTHER"))
	runs(f"{_s} hook denied", _shape("hp-denied", "qa_plain"), ("CLERK", "OTHER"))
	runs(f"{_s} query hidden", _shape("pq-hidden", "qa_plain"), ("CLERK",))
	runs(f"{_s} owner doc", _shape("own-admin", "qa_plain", "OD"), _TWO)
	runs(f"{_s} owner doc own", _shape("own-clerk", "qa_plain", "OD"), _TWO)
	runs(f"{_s} unshared", _shape("b62-other", "qa_plain", "OD"), setup="other62()")
	runs(f"{_s} unshared saves", _shape("b62-other", "qa_save", "OD", args="{'value': 5}"), setup="other62()", after="lambda: rows62(OD, 'b62-other')")
	runs(f"{_s} mine", _shape("b62-mine", "qa_plain", "OD"), setup="other62()")
	runs(f"{_s} single", _shape("M5 Settings", "qa_plain", "ST"))
	runs(f"{_s} child row", _shape("d-a-1", "qa_plain", "PI"))
	runs(f"{_s} not whitelisted", _shape("d-b", "qa_private"))
	runs(f"{_s} base not whitelisted", _shape("d-b", "db_set", args="json.dumps({'fieldname': 'amount', 'value': 9})"))
	for _m in ("_save", "__class__", "__init__", "nomethod", "title", "meta.as_dict", "qa_property", "qa_static", "qa_class", "qa_post", "qa_refuse",
			"qa_nothing", "qa_empty"):
		runs(f"{_s} method {_m}", _shape("d-b", _m), _TWO)
	runs(f"{_s} guest method", _shape("d-b", "qa_guest"))
	runs(f"{_s} post only by get", _shape("d-b", "qa_post"), _TWO, "GET")
	runs(f"{_s} get only by post", _shape("d-b", "qa_get"), _TWO)
	runs(f"{_s} get only by get", _shape("d-b", "qa_get"), _TWO, "GET")
	runs(f"{_s} csv", _shape("d-b", "qa_rows", as_csv="1"), _TWO)
	runs(f"{_s} csv zero", _shape("d-b", "qa_rows", as_csv="'0'"), _TWO)
	runs(f"{_s} csv of a dict", _shape("d-b", "qa_plain", as_csv="1"), _TWO)
	runs(f"{_s} saves", _shape("d-b", "qa_save", args="json.dumps({'value': 21})"), after="lambda: rows62(PD, 'd-b', PI)")
	runs(f"{_s} changes a hidden field", _shape("d-b", "qa_change", args="{'field': 'secret', 'value': 'x'}"), _TWO)
	runs(f"{_s} changes a masked field", _shape("d-b", "qa_change", args="{'field': 'phone', 'value': '999'}"), _TWO)
	for _k, _a in {
		"named": ("qa_named", "json.dumps({'a': 1, 'b': [2]})"),
		"named dict": ("qa_named", "{'a': 1}"),
		"named missing": ("qa_named", "'{}'"),
		"named unknown": ("qa_named", "{'a': 1, 'c': 2}"),
		"named positional": ("qa_named", "'text'"),
		"named list": ("qa_named", "json.dumps([1, 2])"),
		"named number": ("qa_named", "'5'"),
		"named broken": ("qa_named", "'{\"a\": '"),
		"named none": ("qa_named", "None"),
		"named method": ("qa_named", "{'a': 1, 'method': 'qa_private'}"),
		"typed": ("qa_typed", "{'amount': '5', 'note': 'x'}"),
		"typed wrong": ("qa_typed", "{'amount': 'five'}"),
		"args": ("qa_args", "json.dumps({'a': 1})"),
		"args text": ("qa_args", "'text'"),
		"args none": ("qa_args", "None"),
		"free": ("qa_free", "{'a': 1, 'b': 2}"),
		"free list": ("qa_free", "'[1]'"),
		"plain with arguments": ("qa_plain", "{'a': 1}"),
	}.items():
		runs(f"{_s} {_k}", _shape("d-b", _a[0], args=_a[1]), ("Administrator",))
	runs(f"{_s} arg", _shape("d-b", "qa_named", arg="json.dumps({'a': 1})"), ("Administrator",))
	runs(f"{_s} arg and args", _shape("d-b", "qa_named", arg="json.dumps({'a': 1})", args="json.dumps({'a': 2})"), ("Administrator",))
	# Document's own whitelisted methods
	for _m in ("submit", "cancel", "discard"):
		runs(f"{_s} order {_m}", _shape("O-10", _m, "ORD"), after="lambda: rows62(ORD, 'O-10', 'M5 Order Item')")
		runs(f"{_s} order {_m} by get", _shape("O-10", _m, "ORD"), ("Administrator",), "GET", "lambda: rows62(ORD, 'O-10', 'M5 Order Item')")
	runs(f"{_s} discard not submittable", _shape("d-b", "discard"), _TWO, after="lambda: rows62(PD, 'd-b')")
	runs(f"{_s} add_comment", _shape("d-b", "add_comment", args="{'comment_type': 'Comment', 'text': 'b62'}"), ("CLERK", "OTHER"),
		after="lambda: frappe.get_all('Comment', filters={'reference_name': 'd-b', 'content': 'b62'}, fields=['content', 'owner', 'comment_type'])")
for _k, _f in {
	"dt without dn": "{'dt': PD, 'method': 'qa_plain'}",
	"dt single without dn": "{'dt': ST, 'method': 'qa_plain'}",
	"dt missing document": dt("none-6b2", "qa_plain"),
	"dt unknown doctype": "{'dt': 'No Such 6b2', 'dn': 'x', 'method': 'qa_plain'}",
	"dn dict": "{'dt': PD, 'dn': {'name': 'd-b'}, 'method': 'qa_plain'}",
	"dn list": "{'dt': PD, 'dn': ['d-b'], 'method': 'qa_plain'}",
	"dn json": "{'dt': PD, 'dn': '{\"name\": \"hp-denied\"}', 'method': 'qa_plain'}",
	"dn int": "{'dt': PD, 'dn': 5, 'method': 'qa_plain'}",
	"dn true": "{'dt': PD, 'dn': True, 'method': 'qa_plain'}",
	"dt dict": "{'dt': {'doctype': PD, 'name': 'hp-denied', 'title': 'x'}, 'dn': 'd-a', 'method': 'qa_plain'}",
	"dt dict without dn": "{'dt': {'doctype': PD, 'name': 'hp-denied', 'title': 'x'}, 'method': 'qa_plain'}",
	"dt list": "{'dt': [PD], 'dn': 'd-a', 'method': 'qa_plain'}",
	"dt json": "{'dt': json.dumps({'doctype': PD, 'name': 'd-a'}), 'dn': 'd-a', 'method': 'qa_plain'}",
	"dt and docs": "{'dt': PD, 'dn': 'd-a', 'docs': stored(PD, 'd-c'), 'method': 'qa_plain'}",
	"nothing": "{'method': 'qa_plain'}",
	"no method": "{'dt': PD, 'dn': 'd-b'}",
	"docs new": "{'docs': json.dumps({'doctype': PD, 'name': 'b62-new', 'title': 'x', '__islocal': 1}), 'method': 'qa_plain'}",
	"docs new unsaved": "{'docs': json.dumps({'doctype': PD, 'title': 'x', 'ref': 'ref-a', 'secret': 'sent', 'phone': '123', '__islocal': 1}), 'method': 'qa_plain'}",
	"docs new refused ref": "{'docs': json.dumps({'doctype': PD, 'title': 'x', 'ref': 'ref-c', '__islocal': 1}), 'method': 'qa_plain'}",
	"docs marked new": "{'docs': stored(PD, 'hp-denied', __islocal=1, title='x'), 'method': 'qa_plain'}",
	"docs marked new refused ref": "{'docs': stored(PD, 'd-b', __islocal=1, ref='ref-a'), 'method': 'qa_plain'}",
	"docs new title": "{'docs': stored(PD, 'hp-denied', title='x'), 'method': 'qa_plain'}",
	"docs new ref": "{'docs': stored(PD, 'd-b', ref='ref-a'), 'method': 'qa_plain'}",
	"docs as mine": "{'docs': stored(OD, 'own-admin', owner=CLERK), 'method': 'qa_plain'}",
	"docs new as mine": "{'docs': stored(OD, 'own-admin', owner=CLERK, __islocal=1), 'method': 'qa_plain'}",
	"docs stale": "{'docs': stored(PD, 'd-b', modified='2020-01-01 00:00:00'), 'method': 'qa_plain'}",
	"docs without modified": "{'docs': json.dumps({'doctype': PD, 'name': 'd-b'}), 'method': 'qa_plain'}",
	"docs missing document": "{'docs': json.dumps({'doctype': PD, 'name': 'none-6b2', 'modified': '2020-01-01'}), 'method': 'qa_plain'}",
	"docs other docstatus": "{'docs': stored(ORD, 'O-10', docstatus=1), 'method': 'qa_plain'}",
	"docs dict": "{'docs': json.loads(stored(PD, 'd-b')), 'method': 'qa_plain'}",
	"docs list": "{'docs': json.dumps([PD, 'd-c']), 'method': 'qa_plain'}",
	"docs text": "{'docs': json.dumps('M5 Settings'), 'method': 'qa_plain'}",
	"docs list of one": "{'docs': json.dumps([json.loads(stored(PD, 'd-b'))]), 'method': 'qa_plain'}",
	"docs broken": "{'docs': '{', 'method': 'qa_plain'}",
	"docs empty": "{'docs': '', 'method': 'qa_plain'}",
	"docs number": "{'docs': '5', 'method': 'qa_plain'}",
	"docs no doctype": "{'docs': '{\"name\": \"d-a\"}', 'method': 'qa_plain'}",
	"docs unknown doctype": "{'docs': '{\"doctype\": \"No Such 6b2\"}', 'method': 'qa_plain'}",
	"docs flags": "{'docs': stored(PD, 'hp-denied', flags={'ignore_permissions': 1}), 'method': 'qa_plain'}",
	"docs saves a hidden field": "{'docs': stored(PD, 'd-b', secret='changed', phone='777'), 'method': 'qa_save', 'args': '{\"value\": 7}'}",
	"docs method in the document": "{'docs': stored(PD, 'd-b', qa_plain='x', qa_private='y'), 'method': 'qa_plain'}",
	"docs new saves": "{'docs': json.dumps({'doctype': PD, 'name': 'b62-new', 'title': 'x', 'ref': 'ref-a', '__islocal': 1}), 'method': 'qa_save', 'args': '{\"value\": 7}'}",
	"docs new user permission": "{'docs': json.dumps({'doctype': 'User Permission', 'user': OTHER, 'allow': 'User', 'for_value': OTHER, '__islocal': 1}), 'method': 'add_comment', 'args': '{\"text\": \"x\"}'}",
}.items():
	runs(_k, _f, ("Administrator", "CLERK", "Guest") if _k.startswith(("docs marked", "docs new")) else _TWO,
		after="lambda: [rows62(PD, 'd-b', PI), rows62(PD, 'b62-new'), rows62(PD, 'hp-denied')]")
for _k, _over in {"as mine": "owner=CLERK", "new as mine": "owner=CLERK, __islocal=1", "new": "__islocal=1", "changed": "title='x'"}.items():
	runs(f"docs unshared {_k}", "{'docs': stored(OD, 'b62-other', %s), 'method': 'qa_save', 'args': {'value': 5}}" % _over, _TWO, setup="other62()",
		after="lambda: rows62(OD, 'b62-other')")
case("run_doc_method handler path", "[api('frappe.handler.run_doc_method', %s, u, 'POST') for u in WHO]" % dt("d-a", "qa_plain"), writes=True)
case("run_doc_method direct", "frappe.local.form_dict = frappe._dict(); [out(lambda: frappe.handler.run_doc_method('qa_named', dt=PD, dn='d-a', args={'a': 1})), frappe.response.get('message'), out(lambda: frappe.handler.run_doc_method('qa_plain'))]", writes=True)
case("run_doc_method opportunity lost", "api('run_doc_method', {'dt': PD, 'dn': 'd-b', 'method': 'qa_free', 'args': {'lost_reasons_list': [{'x': 1}], 'competitors': [], 'detailed_reason': ''}}, CLERK, 'POST')", writes=True)

# ---- Document.is_whitelisted, discard, get_doc's arguments, a command's name --------------------------
case("is_whitelisted", "d = frappe.get_doc(PD, 'd-a'); [[u, as_user(u, lambda: [out(lambda: d.is_whitelisted(m)) for m in ('qa_plain', 'qa_private', 'nomethod', 'qa_guest', 'submit', 'qa_property', 'title', '__class__', 'secret', '')])] for u in WHO]")
for _k, _c in {
	"draft": "d = frappe.get_doc(ORD, 'O-10')",
	"submitted": "d = frappe.get_doc(ORD, 'O-10'); d.db_set('docstatus', 1)",
	"cancelled": "d = frappe.get_doc(ORD, 'O-10'); d.db_set('docstatus', 2)",
	"refused": "d = frappe.get_doc(PD, 'hp-denied')",
	"ignoring permissions": "d = frappe.get_doc(PD, 'hp-denied'); d.flags.ignore_permissions = True",
	"changed fields": "d = frappe.get_doc(ORD, 'O-10'); d.amount = 77",
	"stale": "d = frappe.get_doc(ORD, 'O-10'); d.modified = '2020-01-01'",
}.items():
	for _u in _TWO:
		case(f"discard {_k} as {_u}", f"{_c}; frappe.flags.qa5b_calls = []; [as_user({_u if _u.isupper() else repr(_u)}, lambda: out(d.discard)), d.docstatus, d.get('_action'), hasattr(d, '_action'), rows62(ORD, 'O-10'), rows62(PD, 'hp-denied'), mlog()]", writes=True)
case("get_doc arguments", "[(lambda r: r if isinstance(r[0], list) else type(r[0]).__name__)(out(lambda: frappe.get_doc(*a, **k))) for a, k in (((PD, 'd-a'), {}), (({'doctype': PD}, 'd-a'), {}), ((PD, 'd-a', 'x'), {}), (({'doctype': PD},), {}), ((frappe.get_doc(PD, 'd-a'), 'x'), {}))]")
for _c in ("os", "ping", "frappe.handler.ping", "is_whitelisted", "nosuch62", "_", "execute_cmd", "get_attr", "run_doc_method.x", "frappe.handler.get_attr", "add_data_to_monitor",
		"find_file_by_url", "ALLOWED_MIMETYPES", "__builtins__", "frappe.client.nosuch62", "frappe.nosuch62.x", "frappe.db.sql", "frappe.client.get_single_values",
		"frappe.client._filter_fieldnames", "cint", "get_files_path"):
	users(f"cmd {_c}", _c, {}, "POST")

# ---- the small names ----------------------------------------------------------------------------------
case("N_", "from frappe.utils.translations import N_ as n; [out(lambda: frappe.N_(*a)) for a in (('x',), ('Name', 'ctx'), (None,), (5,), ())] + [n is frappe.N_, frappe.N_.__module__]")
case("get_desk_link", "L = frappe.get_desk_link; [[u, as_user(u, lambda: [out(lambda: L(*a, **k)) for a, k in (((PD, 'd-a'), {}), ((PD, 'none-6b2'), {}), ((ORD, 'O-10'), {'show_title_with_name': True}), (('User', 'Administrator'), {}), (('User', 'Administrator'), {'show_title_with_name': True}), (('User', 'Administrator'), {'open_in_new_tab': True}), (('No Such 6b2', 'x'), {}), ((ST, ST), {}), ((PD, 'a <b> & \"c\"/ü'), {}), ((PD, 5), {}), ((PD, None), {}))])] for u in ('Administrator', OTHER)]")
case("get_message_log", "frappe.local.message_log = []; frappe.msgprint('a'); frappe.msgprint('b', title='t', indicator='red'); l = frappe.get_message_log(); l.append(1); m = frappe.get_message_log(); m[0]['x'] = 1; [[{k: v for k, v in x.items() if k != '__frappe_exc_id'} for x in m], len(frappe.local.message_log), type(l).__name__, frappe.local.message_log[0].get('x')]")
case("local_cache", "n = []; g = lambda: n.append(1) or (len(n) if len(n) > 1 else None); frappe.local.cache.pop('b62', None); [frappe.local_cache('b62', 'k', g), frappe.local_cache('b62', 'k', g), frappe.local_cache('b62', 'k', g, regenerate_if_none=True), frappe.local_cache('b62', 'k', g, True), frappe.local_cache('b62', 'other', lambda: 0), frappe.local.cache.pop('b62'), len(n), out(lambda: frappe.local_cache('b62', [], g)), frappe.local.cache.pop('b62')]")
case("safe_encode", "[out(lambda: frappe.safe_encode(*a)) for a in (('é',), ('é', 'latin-1'), ('é', 'ascii'), (b'x',), (5,), (None,), ('é', 'nocodec'), (bytearray(b'x'),))]")
case("DF", "from frappe.types import DF; [[k, str(getattr(DF, k))] for k in sorted(dir(DF)) if not k.startswith('_')]")
case("ALLOWED_MIMETYPES", "from frappe.handler import ALLOWED_MIMETYPES as a; [type(a).__name__, a]")
case("realtime rooms", "import frappe.realtime as r; [r.get_site_room(), r.get_doctype_room('A b'), r.get_doc_room('A', 'x y'), r.get_doc_room('A', 5), r.get_user_room('u@x'), r.get_task_progress_room('t'), r.get_website_room(), frappe.realtime is r, r.publish_realtime is frappe.publish_realtime]")
case("get_country_info", "from frappe.geo.country_info import get_country_info as g; [out(lambda: g(c)) for c in ('India', 'Kuwait', 'United States', 'No Land', None, '', 5)] + [type(g('India')).__name__, g('India') is g('India')]")
case("get_country_info all", "from frappe.geo.country_info import get_country_info as g, get_all as a; [[c, list(g(c)), g(c).date_format, g(c).time_format] for c in a()]")
case("get_country_info changed", "from frappe.geo.country_info import get_country_info as g; x = g('India'); x['timezones'].append('X'); y = g('India'); r = y['timezones'][:]; x['timezones'].remove('X'); r")
case("month_map", "import frappe.automation.doctype.auto_repeat.auto_repeat as a; [a.month_map, a.day_map, a.week_map, list(a.month_map), 'Monthly' in a.month_map]")
_I = "import frappe.core.doctype.installed_applications.installed_applications as i; "
case("setup wizard apps", _I + "[i.get_setup_wizard_completed_apps(), i.get_setup_wizard_not_required_apps()]")
case("setup wizard apps changed", _I + "d = frappe.get_doc('Installed Applications'); [r.db_set({'has_setup_wizard': n % 2, 'is_setup_complete': n % 3}) for n, r in enumerate(d.installed_applications)]; frappe.clear_document_cache('Installed Applications', 'Installed Applications'); time.sleep(0.3); r = [i.get_setup_wizard_completed_apps(), i.get_setup_wizard_not_required_apps()]; frappe.clear_document_cache('Installed Applications', 'Installed Applications'); time.sleep(0.3); r", writes=True)

assert len({c[0] for c in CASES}) == len(CASES), "duplicate label"
BEFORE_CASE = _5b.BEFORE_CASE + (
	"; frappe.flags.currently_saving = []; frappe.local.locked_documents = []"
	"; frappe.flags.pop('disable_traceback', None); frappe.flags.pop('error_message', None); frappe.local.message_log = []"
	"; frappe.local.request_cache.clear() if getattr(frappe.local, 'request_cache', None) is not None else None"
)
