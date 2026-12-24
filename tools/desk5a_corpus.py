"""The corpus of tools/db-diff for BOT-03 batch 5a (desk: query helpers and notification counts):
`tools/db-diff --corpus desk5a_corpus`.

Same format and rules as tools/docs4b_corpus.py, whose PRELUDE (with tools/docs4b_qa_cases.py's
helpers) this one extends. The cases are QA's independent list (internal/qa5a-cases.md in Rbench,
labels `qa5a `) with the builder's own (labels `b5a `). Changes from QA's drafts, each for a
reason given at the case or here:
- COLD_WARM: each such case runs twice, cold (its SETUP's `cold5a(...)` forgets the keys and the
  process tiers) and, straight after, warm (the same SETUP without `cold5a`, no FORGET), labelled
  `... [warm]`.
- `count_notes`' "ddl" mode raises qa_m5.notifications.QaDDLError(1412, ...), a test-app class,
  where QA's draft raised a bare Exception: a built-in exception raised in test code is a harness
  error (tools/db_diff_worker.py TestFaults).
- Every case that seeds or writes the notification count keys forgets them after (`fin`).
- delete_bulk commits: SETUP asserts nothing is left (`committed`), the case cleans up in
  `finally` (`wipe`).

Statements: read cases compare every statement; cases in LIFECYCLE (document writes) compare
writes, locking reads and transaction control (`keep`). `normalise` is docs4b_corpus's
(timestamps, hash names, the site's host) plus nothing else.
"""

import os as _os
import re as _re
import sys as _sys

_sys.path.insert(0, _os.path.dirname(_os.path.abspath(__file__)))
import docs4b_corpus as _4b  # noqa: E402

SCRATCH = _4b.SCRATCH
LOCK_WAIT = _4b.LOCK_WAIT
DUPLICATE = _4b.DUPLICATE


def normalise(text):
	"""docs4b_corpus.normalise, and the order of a user's roles inside `role` IN (...): stock reads
	them from Has Role with no ORDER BY (frappe:frappe/permissions.py:560-570), so their order is
	the table's row order, which differs between the two sites (random row names)."""
	text = _4b.normalise(text)

	def roles(m):
		items = _re.findall(r"'(?:[^'\\]|\\.)*'", m.group(2))
		return m.group(1) + ",".join(sorted(items)) + ")"

	text = _re.sub(r"(`role` IN \()((?:'(?:[^'\\]|\\.)*',?)+)\)", roles, text)
	# An M5 Note named by hash in LinkExistsError's link (delete_bulk): the href and the text.
	return _re.sub(r"(/desk/m5-note/|>)[0-9a-v]{10}(?=\\*\"|</a>)", r"\1<hash>", text)


keep = _4b.keep

PRELUDE = _4b.PRELUDE + '''
import json, pickle
from frappe.desk import reportview as _reportview


def inreq(fn, method="GET", form=None):
	"""Run fn as inside a request: frappe.local.request set (stock's _in_request_or_test,
	frappe:frappe/__init__.py:428-435, turns on the whitelist's argument type validation) and,
	if given, the request's form_dict. Both are put back after."""
	from werkzeug.test import EnvironBuilder
	from werkzeug.wrappers import Request

	saved = frappe.local.form_dict
	frappe.local.request = Request(EnvironBuilder(method=method, path="/api/method/qa").get_environ())
	if form is not None:
		frappe.local.form_dict = frappe._dict(form)
	try:
		return out(fn)
	finally:
		frappe.local.request = None
		frappe.local.form_dict = saved


def rcall(method, **kw):
	"""A whitelisted call as the HTTP handler makes it: frappe.call with the request's string
	arguments, inside a request."""
	return inreq(lambda: frappe.call(method, **kw))

COUNT_KEYS = [f"notification_count:{d}" for d in ("Error Log", "Communication", "ToDo", "Event", "Workflow Action",
	"M5 Order", "M5 Note", "QA M5", "Other")]


def cold5a(*hashes):
	"""Really cold: Redis and every process-memory tier this batch reads."""
	for h in hashes:
		forget_hash(h)
	frappe.local.user_perms = None
	if getattr(frappe.local, "request_cache", None) is not None:
		frappe.local.request_cache.clear()
	if hasattr(_reportview.extract_fieldnames, "cache_clear"):
		_reportview.extract_fieldnames.cache_clear()


def warned(fn):
	"""fn's result plus the warnings it raised (qb_query.py:155-181 deprecations)."""
	import warnings
	with warnings.catch_warnings(record=True) as w:
		warnings.simplefilter("always")
		r = out(fn)
	return [r, sorted({(type(x.message).__name__, str(x.message).split("note:")[-1].strip()) for x in w})]


def resp():
	"""What a call left on the response (respond_as_web_page, http_cache)."""
	r = frappe.local.response
	h = getattr(frappe.local, "response_headers", None)
	return [sorted(k for k in r if k != "docs"), r.get("_link_titles"), r.get("type"), r.get("route"),
		r.get("http_status_code"), (r.get("context") or {}).get("indicator_color"),
		getattr(frappe.local, "message_title", None), getattr(frappe.local, "message", None),
		h.get("Cache-Control") if h else None]


def mlog():
	"""The message log without its random exception ids."""
	return [{k: v for k, v in m.items() if k != "__frappe_exc_id"} for m in frappe.local.message_log]


def committed(prefix):
	"""Rows a case committed."""
	return frappe.db.sql("select name from `tabM5 Order` where title like %s union all "
		"select name from `tabM5 Note` where note like %s", (prefix + "%", prefix + "%"), pluck=True)


def wipe(prefix):
	frappe.db.sql("delete from `tabM5 Note` where note like %s", (prefix + "%",))
	frappe.db.sql("delete from `tabM5 Order Item` where parent like %s", (prefix + "%",))
	frappe.db.sql("delete from `tabM5 Order` where title like %s", (prefix + "%",))
	frappe.db.commit()


def seed_counts():
	r = rraw()
	db = frappe.conf.db_name
	for k in COUNT_KEYS:
		for u in ("Administrator", CLERK):
			r.hset(f"{db}|{k}", u, pickle.dumps(5, protocol=5))
	frappe.local.cache.clear()


def fin(value):
	"""Forget the count keys after a case, so no later case inherits them; return value."""
	for k in COUNT_KEYS:
		forget_hash(k)
	return value


def setup_complete():
	frappe.db.sql("update `tabInstalled Application` set is_setup_complete=1 where app_name='frappe'")
	frappe.local.request_cache.clear()
	# tools/cache-0005 runs on m5b only; a row it left behind would change m5b's M5 Order count.
	# Inside the case's transaction, rolled back after it.
	frappe.db.sql("delete from `tabM5 Order` where name like 'c5-%'")
'''

WARM = _4b.WARM + '''
for _dt in ("M5 Search Doc", "M5 Search Item", "M5 Select Doc", "M5 Perm Doc", "M5 Owner Doc", "M5 Perm Ref",
		"Country", "Language", "Address", "User", "M5 Toggle", "M5 Map Target", "M5 Note", "Event", "ToDo",
		"Communication", "Error Log", "Workflow Action", "Notification Settings", "Notification Subscribed Document",
		"Installed Application", "Has Domain", "Module Def", "DocShare", "M5 Series Doc", "Contact", "Server Script",
		"DocField", "Custom Field", "Property Setter", "DocPerm", "Has Role", "Block Module", "User Email",
		"DefaultValue", "User Social Login", "User Role Profile", "User Session Display",
		"Notification Type Preference", "Event Participants", "Workflow Action Permitted Role",
		# batch 5c's fixture DocTypes, which get_can_read and get_notifications walk too
		"M5 Form Doc", "M5 Form Exempt", "M5 Form Hidden", "M5 Form Label", "M5 Form Link", "M5 Form Submit", "M5 Form Twin"):
	frappe.get_meta(_dt)
# The controllers the cases build (stock's get_controller reads the DocType row once per process).
for _dt in ("Notification Settings", "Notification Subscribed Document", "Notification Type Preference", "User",
		"Has Role", "Block Module", "User Email", "DefaultValue", "User Social Login", "User Role Profile", "M5 Perm Ref"):
	frappe.get_doc({"doctype": _dt})
'''

SETUP_COMPLETE = "setup_complete()"
SETUP = {}
FORGET = {}
COLD_WARM = set()
ALL_STATEMENTS = set()
LIFECYCLE_QA = set()

# ---- 1.1 execute --------------------------------------------------------------------------------
EXECUTE = [
	("qa5a execute erpnext form A",
	 'from frappe.desk.reportview import execute\n'
	 'warned(lambda: execute("M5 Search Doc", filters=[["M5 Search Doc","enabled","=","1"],["M5 Search Doc","label_text","like","%al%"]],'
	 ' fields=["name","label_text"], limit_start=0, limit_page_length=2, as_list=True))', "run"),
	("qa5a execute erpnext form C",
	 'from frappe.desk.reportview import execute\n'
	 'as_user(CLERK, lambda: warned(lambda: execute("M5 Search Doc", filters=[["M5 Search Doc","enabled","=","1"]],'
	 ' fields=["name","ref","other_ref"], limit_start=0, limit_page_length=20, as_list=True)))', "run"),
	("qa5a execute offset without limit",
	 'from frappe.desk.reportview import execute\nwarned(lambda: execute("M5 Search Doc", fields=["name"], limit_start=3, order_by="name asc"))', "run"),
	("qa5a execute fields filters swapped",
	 'from frappe.desk.reportview import execute\n[execute("M5 Search Doc", {"enabled": 1}, ["name"], order_by="name asc"),'
	 ' execute("M5 Search Doc", ["name"], ["label_text", "city"], order_by="name asc")]', "run"),
	("qa5a execute with_comment_count",
	 'from frappe.desk.reportview import execute\n[execute("M5 Search Doc", fields=["name"], filters={"name": ["in", ["s-alpha","s-beta"]]},'
	 ' with_comment_count=1, order_by="name asc"), execute("M5 Search Doc", fields=["name"], with_comment_count=1, as_list=1, limit=1)]', "run"),
	("qa5a execute save_user_settings",
	 'from frappe.desk.reportview import execute\n'
	 'a = execute("M5 Search Doc", fields=["name"], limit=1, save_user_settings=True)\n'
	 'b = execute("M5 Search Doc", fields=["name"], limit=1, save_user_settings=True, user_settings=\'{"x": 1}\', save_user_settings_fields=True)\n'
	 '[a, b, rstate("_user_settings")]', "run"),
	("qa5a execute pluck and Guest",
	 'from frappe.desk.reportview import execute\n[execute("M5 Search Doc", pluck="name", order_by="name asc", limit=3),'
	 ' as_user("Guest", lambda: out(lambda: execute("M5 Search Doc", fields=["name"])))]', "run"),
	("qa5a execute permlevel field C",
	 'from frappe.desk.reportview import execute\nas_user(CLERK, lambda: out(lambda: execute("M5 Search Doc", fields=["name","secret"], filters={"name":"s-alpha"})))', "run"),
	("qa5a execute share-only and if_owner C",
	 'from frappe.desk.reportview import execute\nas_user(CLERK, lambda: [execute("M5 Owner Doc", fields=["name"], order_by="name asc"),'
	 ' execute("M5 Perm Doc", fields=["name"], order_by="name asc")])', "run"),
]
SETUP["qa5a execute save_user_settings"] = 'frappe.db.sql("delete from `__UserSettings` where doctype=%s", ("M5 Search Doc",)); cold5a("_user_settings")'
FORGET["qa5a execute save_user_settings"] = ["_user_settings"]
SETUP["qa5a execute erpnext form C"] = "cold5a()"
SETUP["qa5a execute permlevel field C"] = "cold5a()"
COLD_WARM |= {"qa5a execute erpnext form C", "qa5a execute save_user_settings", "qa5a execute permlevel field C"}
ALL_STATEMENTS |= {"qa5a execute erpnext form A", "qa5a execute erpnext form C", "qa5a execute save_user_settings"}

# ---- 1.2 get_filters_cond -----------------------------------------------------------------------
GFC = [
	("qa5a gfc dict operator branches A",
	 'from frappe.desk.reportview import get_filters_cond as g\n'
	 '[g("M5 Search Doc", {"city": "!Cairo"}, []), g("M5 Search Doc", {"amount": ("in", [1, 3])}, []),'
	 ' g("M5 Search Doc", {"amount": ["between", [1, 3]]}, []), g("M5 Search Doc", {"image": ("is", "set")}, []),'
	 ' g("M5 Search Doc", {"city": ["NOT LIKE", "%x%"]}, []), g("M5 Search Doc", {"city": ["~", "x"]}, []),'
	 ' g("M5 Search Doc", {"enabled": 1, "kind": "A"}, [])]', "run"),
	("qa5a gfc list 3 and 4 element A",
	 'from frappe.desk.reportview import get_filters_cond as g\n'
	 '[g("M5 Search Doc", [["enabled", "=", 1]], []), g("M5 Search Doc", [["M5 Search Doc", "city", "like", "%Ca%"]], []),'
	 ' out(lambda: g("M5 Search Doc", [["M5 Search Item", "value", ">", 0]], []))]', "run"),
	("qa5a gfc backslash escape",
	 'from frappe.desk.reportview import get_filters_cond as g\n'
	 'c = g("M5 Search Doc", {"city": "back\\\\"}, []); [c, frappe.db.sql("select name from `tabM5 Search Doc` where 1=1" + c)]', "run"),
	("qa5a gfc dict value errors",
	 'from frappe.desk.reportview import get_filters_cond as g\n[out(lambda: g("M5 Search Doc", {"city": ""}, [])),'
	 ' out(lambda: g("M5 Search Doc", {"amount": [1, 2]}, [])), out(lambda: g("M5 Search Doc", {"amount": []}, []))]', "run"),
	("qa5a gfc empty forms and mutation",
	 'from frappe.desk.reportview import get_filters_cond as g\n'
	 'L = ["`tabM5 Search Doc`.amount > 0"]; a = g("M5 Search Doc", {"enabled": 1}, L)\n'
	 'M = ["x"]; [a, L, g("M5 Search Doc", None, M), g("M5 Search Doc", "{}", M), g("M5 Search Doc", "[]", M), g("M5 Search Doc", {}, M), M]', "run"),
	("qa5a gfc erpnext percent form",
	 'from frappe.desk.reportview import get_filters_cond as g\ng("M5 Search Doc", {"label_text": ["like", "%al%"]}, []).replace("%", "%%")', "run"),
	("qa5a gfc with_match A C G",
	 'from frappe.desk.reportview import get_filters_cond as g\n'
	 'f = lambda: out(lambda: g("M5 Search Doc", {"enabled": 1}, [], with_match_conditions=True))\n'
	 '[f(), as_user(CLERK, f), as_user("Guest", f)]', "run"),
	("qa5a gfc pqc string and criterion C",
	 'from frappe.desk.reportview import get_filters_cond as g\n'
	 'as_user(CLERK, lambda: [g("M5 Perm Doc", {"amount": 1}, [], with_match_conditions=True),'
	 ' g("M5 Owner Doc", {"amount": 1}, [], with_match_conditions=True)])', "run"),
	("qa5a gfc no select permission C",
	 'from frappe.desk.reportview import get_filters_cond as g\n'
	 'as_user(CLERK, lambda: [out(lambda: g("M5 Map Target", {"amount": 1}, [])), out(lambda: g("M5 Map Target", {"amount": 1}, [], ignore_permissions=True))])', "run"),
	("qa5a gfc ignore_permissions still matches C",
	 'from frappe.desk.reportview import get_filters_cond as g\n'
	 'as_user(CLERK, lambda: [g("M5 Search Doc", {"enabled": 1}, [], ignore_permissions=True, with_match_conditions=True),'
	 ' out(lambda: g("M5 Map Target", {"amount": 1}, [], ignore_permissions=True, with_match_conditions=True))])', "run"),
	("qa5a gfc permlevel filter field C",
	 'from frappe.desk.reportview import get_filters_cond as g\n'
	 'as_user(CLERK, lambda: [out(lambda: g("M5 Search Doc", {"secret": "x"}, [])), out(lambda: g("M5 Select Doc", {"hidden": "H1"}, []))])', "run"),
	("qa5a gfc share only C",
	 'from frappe.desk.reportview import get_filters_cond as g\nas_user(CLERK, lambda: g("M5 Owner Doc", {"amount": 1}, [], with_match_conditions=True))', "run"),
	("qa5a gfc invalid field",
	 'from frappe.desk.reportview import get_filters_cond as g\n[out(lambda: g("M5 Search Doc", {"nope": 1}, [])), out(lambda: g("M5 Search Doc", [["M5 Search Doc", "nope", "=", 1]], []))]', "run"),
	("qa5a gfc strict user permissions C",
	 'frappe.db.set_single_value("System Settings", "apply_strict_user_permissions", 1); frappe.clear_document_cache("System Settings")\n'
	 'from frappe.desk.reportview import get_filters_cond as g\n'
	 'try:\n    r = as_user(CLERK, lambda: g("M5 Search Doc", {"enabled": 1}, [], with_match_conditions=True))\n'
	 'finally:\n    frappe.db.set_single_value("System Settings", "apply_strict_user_permissions", 0); frappe.clear_document_cache("System Settings"); frappe.get_system_settings("time_zone")\nr', "run"),
]
SETUP["qa5a gfc with_match A C G"] = "cold5a()"
ALL_STATEMENTS |= {"qa5a gfc with_match A C G", "qa5a gfc pqc string and criterion C", "qa5a gfc share only C"}
COLD_WARM |= {"qa5a gfc with_match A C G"}

# ---- 1.4 calendar -------------------------------------------------------------------------------
CALENDAR = [
	("qa5a gec A json and None",
	 'from frappe.desk.calendar import get_event_conditions as g\n[g("M5 Search Doc", \'{"enabled": 1}\'), g("M5 Search Doc", None), g("M5 Search Doc", \'[["M5 Search Doc","amount",">",0]]\')]', "run"),
	("qa5a gec C user permission",
	 'from frappe.desk.calendar import get_event_conditions as g\nas_user(CLERK, lambda: [g("M5 Search Doc", \'{"enabled": 1}\'), g("M5 Search Doc", None)])', "run"),
	("qa5a gec not permitted C G",
	 'from frappe.desk.calendar import get_event_conditions as g\n[as_user(CLERK, lambda: out(lambda: g("M5 Map Target", "{}"))), as_user("Guest", lambda: out(lambda: g("M5 Search Doc", None)))]', "run"),
	("qa5a get_events field_map",
	 'from frappe.desk.calendar import get_events\nfm = json.dumps({"start": "starts_on", "end": "ends_on", "title": "label_text"})\n'
	 '[sorted(sorted(r.items()) for r in get_events("M5 Search Doc", "2026-11-30", "2026-12-31", fm)),'
	 ' sorted(sorted(r.items()) for r in get_events("M5 Search Doc", "2026-12-02", "2026-12-02", fm))]', "run"),
	("qa5a get_events fields filters order",
	 'from frappe.desk.calendar import get_events\nfm = json.dumps({"start": "starts_on", "end": "ends_on", "title": "label_text"})\n'
	 '[sorted(sorted(r.items()) for r in get_events("M5 Search Doc", "2026-11-01", "2026-12-31", fm, filters=json.dumps([["M5 Search Doc", "enabled", "=", 1]]), fields=\'["name"]\', order_by="name asc")),'
	 ' out(lambda: get_events("M5 Search Doc", "2026-11-01", "2026-12-31", json.dumps({"start": "nope", "end": "ends_on"})))]', "run"),
	("qa5a get_events C",
	 'from frappe.desk.calendar import get_events\nfm = json.dumps({"start": "starts_on", "end": "ends_on", "title": "label_text"})\n'
	 'as_user(CLERK, lambda: sorted(sorted(r.items()) for r in get_events("M5 Search Doc", "2026-11-01", "2026-12-31", fm)))', "run"),
]

# ---- 1.5 make_tree_args -------------------------------------------------------------------------
TREE = [
	("qa5a make_tree_args forms",
	 'from frappe.desk.treeview import make_tree_args as m\nk = lambda d: [list(d.items()), type(d).__name__]\n'
	 '[k(m(doctype="M5 Search Doc", is_root="true", parent="s-alpha", cmd="x")), k(m(doctype="M5 Search Doc", is_root="false", parent_m5_search_doc="p")),'
	 ' k(m(doctype="M5 Search Doc", is_root=1)), k(m(doctype="M5 Search Doc", is_root="false", parent="M5 Search Doc")),'
	 ' k(m(doctype="Item Group", is_root="true", parent="", parent_item_group="All"))]', "run"),
	("qa5a make_tree_args errors",
	 'from frappe.desk.treeview import make_tree_args as m\n[out(lambda: m(is_root="true")), out(lambda: m(doctype="M5 Search Doc"))]', "run"),
	("qa5a make_tree_args form_dict",
	 'from frappe.desk.treeview import make_tree_args as m\nfrappe.local.form_dict = frappe._dict(cmd="frappe.desk.treeview.add_node", doctype="M5 Search Doc", is_root="false", parent="s-alpha")\n'
	 'r = m(**frappe.form_dict); [list(r.items()), "cmd" in frappe.form_dict]', "run"),
]

# ---- 1.6 get_std_fields_list --------------------------------------------------------------------
STD = [
	("qa5a get_std_fields_list",
	 'from frappe.desk.search import get_std_fields_list as g\n[g(frappe.get_meta("Address"), "address_line1"), g(frappe.get_meta("M5 Search Doc"), "name"),'
	 ' g(frappe.get_meta("M5 Search Doc"), "label_text"), g(frappe.get_meta("M5 Search Doc"), "notes"), g(frappe.get_meta("User"), "full_name"), g(frappe.get_meta("M5 Toggle"), "title")]', "run"),
	("qa5a get_std_fields_list fake meta",
	 'from frappe.desk.search import get_std_fields_list as g\n[g(frappe._dict(title_field="name", search_fields=" a , b,a,,"), "b"), g(frappe._dict(), None)]', "run"),
]

# ---- 1.7 search_widget --------------------------------------------------------------------------
SW = [
	("qa5a sw relevance txt as_dict 0 1",
	 'from frappe.desk.search import search_widget as s\n[s("M5 Search Doc", "al"), s("M5 Search Doc", "al", as_dict=1)]', "run"),
	("qa5a sw empty txt",
	 'from frappe.desk.search import search_widget as s\n[s("M5 Search Doc", ""), s("M5 Search Doc", "", start=2, page_length=2, keep_order=1)]', "run"),
	("qa5a sw percent and at stripped",
	 'from frappe.desk.search import search_widget as s\ns("M5 Search Doc", "100% off @")', "run"),
	("qa5a sw page_length zero",
	 'from frappe.desk.search import search_widget as s\n[len(s("M5 Search Doc", "", page_length=0)), len(s("M5 Search Doc", "", page_length=-1))]', "run"),
	("qa5a sw searchfield sanitize",
	 'from frappe.desk.search import search_widget as s\n[out(lambda: s("M5 Search Doc", "a", searchfield="name`")), s("M5 Search Doc", "Ca", searchfield="city")]', "run"),
	("qa5a sw include_disabled and Toggle",
	 'from frappe.desk.search import search_widget as s\n[s("M5 Select Doc", "", filters={"include_disabled": 1}), s("M5 Search Doc", "", filters={"include_disabled": 1}),'
	 ' s("M5 Search Doc", "", filters={"include_disabled": 0})]', "run"),
	("qa5a sw filters forms",
	 'from frappe.desk.search import search_widget as s\n[s("M5 Search Doc", "", filters=\'{"kind": "A"}\'), s("M5 Search Doc", "", filters=[["M5 Search Doc", "amount", ">", 1]]),'
	 ' s("M5 Search Doc", "", filters={"amount": [">", 1]})]', "run"),
	("qa5a sw filter_fields as_dict",
	 'from frappe.desk.search import search_widget as s\n[sorted(sorted(r.items()) for r in s("M5 Search Doc", "al", filter_fields=\'["city", "amount"]\', as_dict=1))]', "run"),
	("qa5a sw for_link_validation",
	 'from frappe.desk.search import search_widget as s\n[s("M5 Search Doc", "s-beta", for_link_validation=True), s("M5 Search Doc", "s-alpha", for_link_validation=True)]', "run"),
	("qa5a sw translated Country and DocType",
	 'from frappe.desk.search import search_widget as s\n[s("Country", "ind"), s("Country", "", start=5, page_length=3), s("DocType", "m5 sea"),'
	 ' as_user(CLERK, lambda: s("DocType", "m5 se"))]', "run"),
	# `a, b = value`: only an exact list, tuple or dict says how many values are too many (Python 3.14)
	("b5a two values expected, in a filter",
	 'class L(list): pass\n[out(lambda: frappe.get_all("M5 Search Doc", filters={"name": v}, limit=1))'
	 ' for v in (["="], [], ["=", "a", "b"], ("=",), ("=", 1, 2), L(["="]), L(["=", 1, 2]))]', "run"),
	("b5a two values expected, from a hook",
	 'from frappe.utils import get_formatted_email as g\nreal, r = frappe.get_hooks, []\n'
	 'def hooks(name=None, *a, **k):\n    v = real(name, *a, **k)\n    if name is None:\n        v = frappe._dict(v, get_sender_details=["frappe.b5a_sender"])\n'
	 '    return ["frappe.b5a_sender"] if name == "get_sender_details" else v\nfrappe.get_hooks = hooks\ntry:\n'
	 '    for v in (["N", "n@example.com"], ("N", "n@example.com"), ("N",), ["N", "n@example.com", 1], None, "abc", iter("abc"), iter("a"), 5):\n'
	 '        frappe.b5a_sender = lambda: v\n        r.append(out(lambda: g("Administrator")))\nfinally:\n    frappe.get_hooks = real\n    del frappe.b5a_sender\nr', "run"),
	("b5a sw and sl page_length None",
	 'from frappe.desk.search import search_link as l, search_widget as s\n[len(f(dt, "", page_length=None)) for f in (l, s) for dt in ("M5 Search Doc", "Country", "DocType")]', "run"),
	("b5a sw translated, a page past 64 bits",
	 'from frappe.desk.search import search_widget as s\n[s("Workflow State", "", start=a, page_length=n) for a, n in ('
	 '(1, 2**63 - 1), (2**63 - 1, 10), (1, 2**64 - 1), (2**64 - 1, 10), ("99999999999999999999", "99999999999999999999"))]', "run"),
	("b5a sw a page past 64 bits",
	 'from frappe.desk.search import search_widget as s\n[s("M5 Search Doc", "", start=a, page_length=n) for a, n in ((1, 2**63 - 1), (2**63 - 1, 10), (1, 2**64 - 1), (2**64 - 1, 10))]', "run"),
	("b5a sw a page past MariaDB's range",
	 'from frappe.desk.search import search_widget as s\ns("M5 Search Doc", "", start="99999999999999999999")', "run"),
	("qa5a sw Language show title",
	 'from frappe.desk.search import search_widget as s\n[s("Language", "eng"), s("Language", "eng", as_dict=1)]', "run"),
	("qa5a sw C user permission and select-only",
	 'from frappe.desk.search import search_widget as s\nas_user(CLERK, lambda: [s("M5 Search Doc", ""), s("M5 Select Doc", "C"), out(lambda: s("M5 Map Target", ""))])', "run"),
	("qa5a sw G",
	 'from frappe.desk.search import search_widget as s\nas_user("Guest", lambda: out(lambda: s("M5 Search Doc", "")))', "run"),
	("qa5a sw ignore_user_permissions forms C",
	 'from frappe.desk.search import search_widget as s\nf = lambda **kw: out(lambda: s("M5 Perm Ref", "", ignore_user_permissions=1, **kw))\n'
	 'as_user(CLERK, lambda: [f(), f(reference_doctype="M5 Search Doc"), f(reference_doctype="M5 Search Doc", link_fieldname="other_ref"),'
	 ' f(reference_doctype="M5 Search Doc", link_fieldname="ref"), f(reference_doctype="M5 Search Doc", link_fieldname="ro_ref"),'
	 ' f(reference_doctype="M5 Search Doc", link_fieldname="nope"), f(reference_doctype="M5 Search Doc", link_fieldname="value"),'
	 ' f(reference_doctype="M5 Search Item", link_fieldname="ref"), f(reference_doctype="M5 Search Doc", link_fieldname="party"),'
	 ' f(reference_doctype="M5 Map Target", link_fieldname="party")])', "run"),
	("qa5a sw ignore_user_permissions clears searchfield",
	 'from frappe.desk.search import search_widget as s\nas_user(CLERK, lambda: s("M5 Perm Ref", "ref", searchfield="title", filter_fields=\'["title"]\', ignore_user_permissions=1,'
	 ' reference_doctype="M5 Search Doc", link_fieldname="other_ref"))', "run"),
	("qa5a sw query whitelisted",
	 'from frappe.desk.search import search_widget as s\n[s("M5 Search Doc", "a", query="qa_m5.search.query_ok", filters={"x": 1}, ignore_user_permissions=1,'
	 ' reference_doctype="M5 Search Doc", link_fieldname="other_ref"), frappe.flags.ignore_user_permissions_for_doctype,'
	 ' s("M5 Search Doc", "a", query="qa_m5.search.query_kwargs", as_dict=1)]', "run"),
	("qa5a sw query override and standard_queries",
	 'from frappe.desk.search import search_widget as s\n[s("M5 Search Doc", "a", query="qa_m5.search.query_old"), s("M5 Toggle", "t"), s("M5 Toggle", "t", query="qa_m5.search.query_kwargs")]', "run"),
	("qa5a sw query translated paging",
	 'from frappe.desk.search import search_widget as s\n[s("Country", "ind", query="qa_m5.search.query_kwargs"), s("Country", "ind", query="qa_m5.search.query_kwargs", for_link_validation=True)]', "run"),
	("qa5a sw query not found 404",
	 'from frappe.desk.search import search_widget as s\n'
	 'f = lambda q: [out(lambda: s("M5 Search Doc", "a", query=q)), resp(), mlog()]\n'
	 'r = []\nfor q in ("qa_m5.search.query_nowl", "qa_m5.search.query_perm", "qa_m5.search.nope", "noapp.x.y", "qa_m5.nomodule.fn"):\n'
	 '    frappe.local.response = frappe._dict(docs=[]); frappe.local.message_log = []; r.append(f(q))\nr', "run"),
	("qa5a sw query 404 developer_mode",
	 'frappe.local.conf.developer_mode = 1\ntry:\n    from frappe.desk.search import search_widget as s; r = out(lambda: s("M5 Search Doc", "a", query="qa_m5.search.query_nowl"))\n'
	 'finally:\n    frappe.local.conf.developer_mode = 0\nr', "run"),
	("qa5a sw query Guest",
	 'from frappe.desk.search import search_widget as s\n'
	 'def g():\n    frappe.local.form_dict = frappe._dict(txt="<b>x</b><script>y</script>")\n'
	 '    return [out(lambda: s("M5 Search Doc", "a", query="qa_m5.search.query_ok")), resp(), out(lambda: s("M5 Search Doc", "a", query="qa_m5.search.query_guest")), dict(frappe.local.form_dict)]\n'
	 'as_user("Guest", g)', "run"),
	("qa5a sw query_filters_as_dict",
	 'from frappe.desk.search import search_widget as s\ns("M5 Search Doc", "a", query="qa_m5.search.query_kwargs", filters=[["M5 Search Doc", "kind", "=", "A"], ["M5 Search Doc", "amount", ">", 1]], query_filters_as_dict=1)', "run"),
	("qa5a sw User standard query",
	 'from frappe.desk.search import search_widget as s\n[out(lambda: s("User", "adm")), as_user(CLERK, lambda: out(lambda: s("User", "m5", filters={"ignore_user_type": 1})))]', "run"),
]
SETUP["qa5a sw relevance txt as_dict 0 1"] = "cold5a()"
SETUP["qa5a sw C user permission and select-only"] = "cold5a()"
SETUP["qa5a sw ignore_user_permissions forms C"] = "cold5a()"
COLD_WARM |= {"qa5a sw relevance txt as_dict 0 1", "qa5a sw C user permission and select-only", "qa5a sw ignore_user_permissions forms C"}
ALL_STATEMENTS |= {"qa5a sw relevance txt as_dict 0 1", "qa5a sw empty txt", "qa5a sw translated Country and DocType", "qa5a sw ignore_user_permissions forms C"}

# ---- 1.8 search_link ----------------------------------------------------------------------------
SL = [
	("qa5a sl autosuggest show title",
	 'from frappe.desk.search import search_link as l\n[l("M5 Search Doc", "  al "), l("M5 Search Doc", "s-gamma"), l("Language", "eng")]', "run"),
	("qa5a sl autosuggest plain",
	 'from frappe.desk.search import search_link as l\n[l("M5 Select Doc", "C"), l("M5 Toggle", "")]', "run"),
	("qa5a sl translated label",
	 'from frappe.desk.search import search_link as l\nl("Country", "ger")', "run"),
	("qa5a sl include_image",
	 'from frappe.desk.search import search_link as l\n[l("M5 Search Doc", "al", include_image=1), l("M5 Search Doc", "al", include_image="0"),'
	 ' as_user(CLERK, lambda: l("M5 Search Doc", "al", include_image=1)), out(lambda: l("User", "adm", include_image=1))]', "run"),
	("qa5a sl keep_order start",
	 'from frappe.desk.search import search_link as l\n[l("M5 Search Doc", "a", keep_order="1", start="1", page_length=2), l("M5 Search Doc", "a", keep_order=0, page_length="2")]', "run"),
	("qa5a sl txt None",
	 'from frappe.desk.search import search_link as l\nout(lambda: l("M5 Search Doc", None))', "run"),
	("qa5a sl no header outside request",
	 'from frappe.desk.search import search_link as l\nl("M5 Search Doc", "al"); resp()', "run"),
	("qa5a sl module identity",
	 'from frappe.desk import search\n[search.search_link.__module__, search.search_link.__name__, search.search_link.__wrapped__.__module__ if hasattr(search.search_link, "__wrapped__") else None,'
	 ' search.search_widget.__module__, out(lambda: search.get_order_by.__module__), search.http_cache.__module__]', "run"),
]

# ---- 1.9 notifications --------------------------------------------------------------------------
NOTIF = [
	("qa5a notifications module import",
	 # QA's 9 names, and stock's other imported and module names (notifications.py:9-17,
	 # 157-238), each through out() as RFrappe's module raises NotImplementedError for a name
	 # it has not built.
	 'import frappe.desk.notifications as n\n[[(x, out(lambda: hasattr(n, x))) for x in ("get_notifications", "clear_notifications", "clear_doctype_notifications", "get_notification_config",'
	 ' "enqueue_create_notification", "get_subscribed_documents", "get_filters_for", "delete_notification_count_for", "clear_notification_config",'
	 ' "get_title", "unique", "get_notification_info")],'
	 ' n.get_notifications.read_only if hasattr(n.get_notifications, "read_only") else None]', "run"),
	("qa5a config C cold Notification Settings",
	 'from frappe.desk.notifications import get_notification_config as g\n'
	 'as_user(CLERK, lambda: [frappe.db.exists("Notification Settings", CLERK), sorted(g()["for_doctype"]), rstate("notification_config")])', "run"),
	("qa5a config C subscribed documents",
	 'from frappe.desk.notifications import get_notification_config as g, clear_doctype_notifications as c\n'
	 'fin(as_user(CLERK, lambda: [list(g()["for_doctype"]), c("M5 Note"), c("M5 Order"), rstate("notification_count:M5 Note", "notification_count:M5 Order")]))', "run"),
	("qa5a clear_doctype_notifications C save",
	 'fin(as_user(CLERK, lambda: [order("qn-c1").name, rstate("notification_count:M5 Order", "notification_config")]))', "run"),
	("b5a notifications helpers",
	 'import frappe.desk.notifications as n\n[n.get_filters_for("ToDo"), n.get_filters_for("Nope"), n.delete_notification_count_for("ToDo"),'
	 ' rstate("notification_count:ToDo"), n.clear_notification_config("Administrator"), rstate("notification_config"),'
	 # get_notification_info walks a Python set (notifications.py:187): its order is the process's
	 # string hashing, so the lists and keys are compared sorted.
	 ' (lambda i: [sorted(i), sorted(i["conditions"]), {m: sorted(v) for m, v in i["module_doctypes"].items()}, i["open_count_doctype"]])(n.get_notification_info())]', "run"),
	("qa5a clear_notifications no user",
	 'from frappe.desk.notifications import clear_notifications\nclear_notifications(); fin(rstate(*COUNT_KEYS))', "run"),
	("qa5a clear_notifications user",
	 'from frappe.desk.notifications import clear_notifications\nclear_notifications(user=CLERK); fin(rstate(*COUNT_KEYS))', "run"),
	("qa5a clear_notifications in_install",
	 'from frappe.desk.notifications import clear_notifications\nfrappe.flags.in_install = True\ntry:\n    clear_notifications()\nfinally:\n    frappe.flags.in_install = False\nfin(rstate(*COUNT_KEYS, "notification_config"))', "run"),
	("qa5a clear_notifications C cold",
	 'from frappe.desk.notifications import clear_notifications\nas_user(CLERK, lambda: clear_notifications(user=CLERK)); fin(rstate(*COUNT_KEYS))', "run"),
	("qa5a get_notifications setup incomplete",
	 'from frappe.desk.notifications import get_notifications as g\n'
	 'frappe.db.sql("update `tabInstalled Application` set is_setup_complete=0 where app_name=\'frappe\'"); frappe.local.request_cache.clear()\n'
	 'a = [frappe.is_setup_complete(), g()]\nfrappe.db.sql("update `tabInstalled Application` set is_setup_complete=1 where app_name=\'frappe\'")\n'
	 'b = [frappe.is_setup_complete(), g()]\nfrappe.local.request_cache.clear(); [a, b, frappe.is_setup_complete()]', "run"),
	("qa5a get_notifications A cold",
	 'from frappe.desk.notifications import get_notifications as g\nfin([frappe.is_setup_complete(), out(g), rstate(*COUNT_KEYS, "notification_config", "active_domains", "active_modules")])', "run"),
	("qa5a get_notifications A warm",
	 'from frappe.desk.notifications import get_notifications as g\nfin([frappe.is_setup_complete(), out(g), out(g), rstate(*COUNT_KEYS)])', "run"),
	("qa5a get_notifications C cold and warm",
	 'from frappe.desk.notifications import get_notifications as g\nfin(as_user(CLERK, lambda: [frappe.is_setup_complete(), out(g), out(g), rstate(*COUNT_KEYS)]))', "run"),
	("qa5a get_notifications G",
	 'from frappe.desk.notifications import get_notifications as g\nfin(as_user("Guest", lambda: [frappe.is_setup_complete(), out(g), rstate("notification_config")]))', "run"),
	("qa5a get_notifications swallowed errors",
	 'from frappe.desk.notifications import get_notifications as g\nr = []\nfor flag in ("perm", "noargs", "ddl", "other"):\n'
	 '    forget_hash("notification_count:M5 Note"); frappe.flags.qa5a_notes = flag; frappe.msgprint("before"); r.append([flag, out(g), mlog(), rstate("notification_count:M5 Note")])\n'
	 '    frappe.local.message_log = []\nfrappe.flags.qa5a_notes = None; fin(r)', "run"),
	("qa5a get_notifications targets",
	 'from frappe.desk.notifications import get_notifications as g\nfrappe.flags.qa5a_targets = True; forget_hash("notification_config")\n'
	 'try:\n    r = [out(g), out(g)]\nfinally:\n    frappe.flags.qa5a_targets = None; forget_hash("notification_config")\nfin(r)', "run"),
	("qa5a get_notifications read_only kwargs",
	 'from frappe.desk.notifications import get_notifications as g\nfin([out(lambda: sorted(g(foo=1, ignore_permissions=1))), out(lambda: g(1))])', "run"),
	("qa5a notification_count cross read",
	 'from frappe.desk.notifications import get_notifications as g\nr = rraw(); db = frappe.conf.db_name\n'
	 'r.hset(f"{db}|notification_count:M5 Order", "Administrator", pickle.dumps(41, protocol=5)); frappe.local.cache.pop(f"{db}|notification_count:M5 Order".encode(), None)\n'
	 'fin([g()["open_count_doctype"].get("M5 Order"), [type(pickle.loads(v)).__name__ for v in r.hgetall(f"{db}|notification_count:M5 Note").values()]])', "run"),
]
SETUP.update({
	"qa5a config C cold Notification Settings": 'cold5a("notification_config")',
	"qa5a config C subscribed documents": 'cold5a("notification_config"); seed_counts(); frappe.db.sql("insert into `tabNotification Subscribed Document` (name, parent, parenttype, parentfield, idx, document) values (\'q5n-sub\', %s, \'Notification Settings\', \'subscribed_documents\', 1, \'M5 Order\')", (CLERK,))',
	"qa5a clear_doctype_notifications C save": 'cold5a("notification_config"); seed_counts()',
	"qa5a clear_notifications no user": 'seed_counts(); cold5a("notification_config")',
	"qa5a clear_notifications user": "seed_counts()",
	"qa5a clear_notifications in_install": 'seed_counts(); cold5a("notification_config")',
	"qa5a clear_notifications C cold": 'seed_counts(); cold5a("notification_config")',
	# The table list is stock's client_cache value (local tier, then Redis); RFrappe reads Redis only
	# (decision 0005), so a Redis miss stock's process tier hides sends RFrappe's read: warmed here.
	"qa5a get_notifications setup incomplete": 'cold5a(); frappe.db.table_exists("Installed Application")',
	"qa5a get_notifications A cold": SETUP_COMPLETE + '; cold5a("notification_config", "user_doc", "active_domains", "active_modules", *COUNT_KEYS)',
	"qa5a get_notifications A warm": SETUP_COMPLETE,
	"qa5a get_notifications C cold and warm": SETUP_COMPLETE + '; cold5a("notification_config", *COUNT_KEYS)',
	"qa5a get_notifications G": SETUP_COMPLETE + '; cold5a("notification_config")',
	"qa5a get_notifications swallowed errors": SETUP_COMPLETE,
	"qa5a get_notifications targets": SETUP_COMPLETE + '; frappe.db.sql("delete from `tabM5 Series Item`"); frappe.db.sql("delete from `tabM5 Series Doc`");'
		' [frappe.db.sql("insert into `tabM5 Series Doc` (name, title, rate, ratio, creation, modified, owner, modified_by) values (%s, %s, %s, %s, \'2026-12-20 01:00:00\', \'2026-12-20 01:00:00\', \'Administrator\', \'Administrator\')", (n, n, a, b)) for n, a, b in (("q5t-1", 4, 1), ("q5t-2", 0, 0))]',
	"qa5a get_notifications read_only kwargs": SETUP_COMPLETE,
	"qa5a notification_count cross read": SETUP_COMPLETE,
})
ALL_STATEMENTS |= {"qa5a get_notifications A cold", "qa5a get_notifications A warm", "qa5a get_notifications C cold and warm",
	"qa5a clear_notifications no user", "qa5a config C cold Notification Settings"}
LIFECYCLE_QA |= {"qa5a clear_doctype_notifications C save"}

# ---- 1.10 dashboard chart -----------------------------------------------------------------------
CHART = [
	("qa5a get_result timegrains",
	 'from frappe.desk.doctype.dashboard_chart.dashboard_chart import get_result as g\nD = [("2025-11-03", 2, 1), ("2025-11-20", 3, 2), ("2026-01-15", 5, 1), ("2026-12-31", 1, 1)]\n'
	 'r = [[g(D, t, "2025-11-01", "2026-12-31", c) for c in ("Count", "Sum", "Average")] for t in ("Daily", "Weekly", "Monthly", "Quarterly", "Yearly")]\n'
	 '[r, [[[type(x[1]).__name__ for x in rows] for rows in grain] for grain in r]]', "run"),
	("qa5a get_result empty and zero count",
	 'from frappe.desk.doctype.dashboard_chart.dashboard_chart import get_result as g\nr = [g([], "Monthly", "2026-01-01", "2026-03-01", "Count"),'
	 ' g([("2026-01-02", 4, 0)], "Monthly", "2026-01-01", "2026-03-01", "Average"), g(None, "Monthly", "2026-01-01", "2026-01-01", "Sum")]\n'
	 '[r, [[type(x[1]).__name__ for x in rows] for rows in r]]', "run"),
	("qa5a get_result out of range and unsorted",
	 'from frappe.desk.doctype.dashboard_chart.dashboard_chart import get_result as g\n[g([("2025-01-01", 1, 1), ("2027-01-01", 9, 9)], "Monthly", "2026-01-01", "2026-02-01", "Sum"),'
	 ' g([("2026-02-10", 1, 1), ("2026-01-10", 2, 1)], "Monthly", "2026-01-01", "2026-03-01", "Count")]', "run"),
	("qa5a get_result bad timegrain and None values",
	 'from frappe.desk.doctype.dashboard_chart.dashboard_chart import get_result as g\n[out(lambda: g([], "Hourly", "2026-01-01", "2026-01-02", "Count")), out(lambda: g([], None, "2026-01-01", "2026-01-02", "Count")),'
	 ' g([("2026-01-01", None, None)], "Daily", "2026-01-01", "2026-01-01", "Sum"), out(lambda: g([("2026-01-01", 1, 1)], "Daily", "2026-01-01", "2026-01-01", "Median"))]', "run"),
	("qa5a get_result first day of week",
	 'frappe.db.set_single_value("System Settings", "first_day_of_the_week", "Monday"); frappe.clear_document_cache("System Settings"); frappe.local.system_settings = None\n'
	 'from frappe.desk.doctype.dashboard_chart.dashboard_chart import get_result as g\n'
	 'try:\n    r = g([("2026-12-02", 1, 1)], "Weekly", "2026-11-25", "2026-12-20", "Count")\n'
	 'finally:\n    frappe.db.rollback(); frappe.clear_document_cache("System Settings"); frappe.local.system_settings = None; frappe.get_system_settings("time_zone")\nr', "run"),
	("qa5a get_result hrms period labels",
	 'from frappe.desk.doctype.dashboard_chart.dashboard_chart import get_result as g\nfrom frappe.utils.dateutils import get_period\n'
	 'r = g([("2026-01-05", 1, 1)], "Quarterly", "2025-10-01", "2026-06-30", "Count"); [r, [get_period(x[0], "Quarterly") for x in r]]', "run"),
	("qa5a dashboard_chart module import",
	 'import frappe.desk.doctype.dashboard_chart.dashboard_chart as m\n[out(lambda: hasattr(m, n)) for n in ("get_result", "get_period", "get_permission_query_conditions", "has_permission", "DashboardChart", "get")]', "run"),
]

# The Language row get_period's formatting reads is a request-scope row in RFrappe and stock's
# client_cache (batch-3-deviations.txt): read outside the window.
for _k, *_ in CHART:
	SETUP.setdefault(_k, 'frappe.utils.formatdate("2026-01-01")')

# ---- 1.11 client.get_list -----------------------------------------------------------------------
CLIENT = [
	("qa5a client.get_list defaults",
	 'from frappe.client import get_list\n[warned(lambda: get_list("M5 Search Doc", fields=["name", "label_text"], order_by="name asc")), rstate("_user_settings")]', "run"),
	("qa5a client.get_list json strings and as_dict",
	 'from frappe.client import get_list\n[get_list("M5 Search Doc", fields=\'["name"]\', filters=\'{"enabled": 1}\', order_by="name asc", as_dict=0),'
	 ' get_list("M5 Search Doc", fields=\'["name"]\', limit_page_length="2", limit_start="1", order_by="name asc", as_dict="0")]', "run"),
	("qa5a client.get_list validate_fields",
	 'from frappe.client import get_list\nf = lambda fl: out(lambda: get_list("M5 Search Doc", fields=fl, limit_page_length=1, order_by="name asc"))\n'
	 '[f(["name", "_comments"]), f(["nope"]), f(["count(name) as c"]), f(["`tabM5 Search Doc`.`label_text`"]), f(["name, secret"]), f(["now()"]),'
	 ' f(["lines.ref"]), f(["`tabM5 Search Item`.value"]), f(["sum(*)"]), as_user(CLERK, lambda: f(["name", "secret"]))]', "run"),
	("qa5a client.get_list validate_filters",
	 'from frappe.client import get_list\nf = lambda **kw: out(lambda: get_list("M5 Search Doc", limit_page_length=1, order_by="name asc", **kw))\n'
	 '[f(filters=[["nope", "=", 1]]), f(filters=[["M5 Search Item", "nope", "=", 1]]), f(filters={"nope": 1}), f(filters=[["title", "x"]]),'
	 ' f(or_filters=[["nope", "=", 1]]), f(filters=[["creation", ">", "2000-01-01"]])]', "run"),
	("qa5a client.get_list wildcard and parent",
	 'from frappe.client import get_list\n[sorted(get_list("M5 Search Doc", fields="*", limit_page_length=1, order_by="name asc")[0]),'
	 ' as_user(CLERK, lambda: sorted(get_list("M5 Search Doc", fields=["*"], limit_page_length=1, order_by="name asc")[0])),'
	 ' out(lambda: get_list("M5 Search Item", fields=["ref"], parent="M5 Search Doc"))]', "run"),
	("qa5a client.get_list expand",
	 'from frappe.client import get_list\n[out(lambda: get_list("M5 Search Doc", fields=["name", "party"], expand=["party"], filters={"name": "s-alpha"})),'
	 ' out(lambda: get_list("M5 Search Doc", fields=\'["name","party"]\', expand=["party", "art"], filters={"name": "s-alpha"}))]', "run"),
	("qa5a client.get_list group_by aggregate",
	 'from frappe.desk.reportview import validate_args\nimport copy\nf = lambda d: out(lambda: dict(validate_args(frappe._dict(copy.deepcopy(d)))))\n'
	 '[f({"doctype": "M5 Search Doc", "fields": ["kind"], "group_by": "kind", "aggregate_function": "sum", "aggregate_on_doctype": "M5 Search Doc", "aggregate_on_field": "amount"}),'
	 ' f({"doctype": "M5 Search Doc", "fields": ["kind"], "group_by": "kind", "aggregate_function": "median", "aggregate_on_doctype": "M5 Search Doc", "aggregate_on_field": "amount"}),'
	 ' f({"doctype": "M5 Search Doc", "fields": ["kind"], "group_by": "kind", "aggregate_function": "count", "aggregate_on_doctype": "M5 Search Doc", "aggregate_on_field": "nope"}),'
	 ' f({"doctype": "M5 Search Doc", "group_by": "kind", "aggregate_function": "count", "aggregate_on_doctype": "M5 Search Doc", "aggregate_on_field": "name"})]', "run"),
	("qa5a client.get_list C G",
	 'from frappe.client import get_list\n[as_user(CLERK, lambda: get_list("M5 Search Doc", fields=["name", "ref"], order_by="name asc", limit_page_length=0)),'
	 ' as_user("Guest", lambda: out(lambda: get_list("M5 Search Doc")))]', "run"),
]
SETUP["qa5a client.get_list defaults"] = 'frappe.db.sql("delete from `__UserSettings` where doctype=%s", ("M5 Search Doc",)); cold5a("_user_settings")'
SETUP["qa5a client.get_list validate_fields"] = "cold5a()"
FORGET["qa5a client.get_list defaults"] = ["_user_settings"]
COLD_WARM |= {"qa5a client.get_list defaults", "qa5a client.get_list validate_fields"}

# ---- 1.12 prerequisites -------------------------------------------------------------------------
PREREQ = [
	("qa5a read_only decorator",
	 'def f(a, b=2):\n    return [a, b]\ng = frappe.read_only()(f)\n'
	 'def k(**kw):\n    return sorted(kw)\nh = frappe.read_only()(k)\n'
	 '[g(1, b=3, c=4), g.read_only, g.__name__, g.__wrapped__ is f, h(x=1, ignore_permissions=1, flags=2), out(lambda: g())]', "run"),
	("qa5a read_only replica off",
	 'c0 = frappe.db.sql("select connection_id()")[0][0]\n@frappe.read_only()\ndef f():\n    return frappe.db.sql("select connection_id()")[0][0]\n[f() == c0, hasattr(frappe.local, "primary_db")]', "run"),
	("qa5a get_order_by",
	 'from frappe.model.db_query import get_order_by as o\nM = frappe._dict\n'
	 '[o("X", M(sort_field="idx desc, creation desc")), o("X", M(sort_field="idx desc nulls last,  modified  asc ")), out(lambda: o("X", M(sort_field="modified, creation desc"))),'
	 ' o("X", M(sort_field=None, sort_order="asc")), o("X", M(sort_field="title")), o("X", M(sort_field="title", sort_order="ASC")),'
	 ' o("M5 Search Doc", frappe.get_meta("M5 Search Doc")), o("Country", frappe.get_meta("Country")), o("X", M(sort_field=",", sort_order="asc"))]', "run"),
	("qa5a db_query module surface",
	 'import frappe.model.db_query as m\n[hasattr(m, "get_order_by"), out(lambda: m.DatabaseQuery)]', "run"),
	("qa5a http_cache decorator",
	 'from frappe.utils.caching import http_cache\n[out(lambda: http_cache(max_age="1")), out(lambda: http_cache(stale_while_revalidate=1.5))]', "run"),
	("qa5a http_cache request forms",
	 'from qa_m5.search import probe_cached\nfrom frappe.utils import set_request\nr = []\n'
	 'for m, p in (("GET", "/api/method/qa_m5.search.probe_cached"), ("POST", "/api/method/qa_m5.search.probe_cached"), ("GET", "/api/method/other"), ("GET", "/api/v2/method/qa_m5.search.probe_cached")):\n'
	 '    set_request(method=m, path=p); frappe.local.response_headers = __import__("werkzeug").datastructures.Headers(); probe_cached(); r.append([m, p, frappe.local.response_headers.get("Cache-Control")])\n'
	 'frappe.local.request = None; r', "run"),
	("qa5a get_can_read A C G",
	 'f = lambda: [sorted(frappe.get_user().get_can_read()), frappe.get_user().name]\n[f(), as_user(CLERK, f), as_user("Guest", f), rstate("active_domains", "active_modules")]', "run"),
	("qa5a get_can_read cached per request",
	 'a = sorted(frappe.get_user().get_can_read()); frappe.get_user().can_read.append("Zzz"); b = "Zzz" in frappe.get_user().get_can_read()\n'
	 'frappe.local.user_perms = None; [b, "Zzz" in frappe.get_user().get_can_read(), a == sorted(frappe.get_user().get_can_read())]', "run"),
	("qa5a get_can_read empty rebuilds",
	 'u = frappe.get_user(); u.can_read = []; u.get_can_read(); [len(u.can_read) > 0]', "run"),
	("qa5a utils.user module surface",
	 'import frappe.utils.user as m\n[out(lambda: hasattr(m, n)) for n in ("UserPermissions", "get_user_fullname", "is_website_user", "get_system_managers", "get_users_with_role")]', "run"),
	("qa5a respond_as_web_page",
	 'r = []\nfor kw in ({"http_status_code": 404}, {"success": 1}, {"http_status_code": 200}, {"indicator_color": "orange", "width": 300, "fullpage": True, "primary_label": "Go", "context": {"x": 1}}):\n'
	 '    frappe.local.response = frappe._dict(docs=[]); frappe.respond_as_web_page("T", "<b>h</b>", **kw); r.append([resp(), frappe.local.response.get("context"), frappe.local.no_cache])\nr', "run"),
]
SETUP["qa5a get_can_read A C G"] = 'cold5a("user_doc", "active_domains", "active_modules")'
COLD_WARM |= {"qa5a get_can_read A C G"}

# ---- the builder's own cases --------------------------------------------------------------------
B5A = [
	("b5a user_doc written by get_user",
	 # the user_doc hash as stock pickles it, keyed by field: which fields and child tables
	 'frappe.get_user(); v = rstate("user_doc")[0][3]\n[sorted(f for f, _ in v), sorted(v[0][1].keys()) if v else None]', "run"),
	("b5a delete_items enqueue",
	 'from frappe.desk.reportview import delete_items\nfrappe.local.form_dict = frappe._dict(doctype="M5 Order", items=json.dumps([f"q5i-{i:02d}" for i in range(11)]))\n'
	 'captured(delete_items)', "run"),
	("b5a delete_items direct",
	 'from frappe.desk.reportview import delete_items\nfrappe.local.form_dict = frappe._dict(doctype="M5 Order", items=json.dumps(["q5i-missing-1", "q5i-missing-2"]))\n'
	 'realtime(lambda: delete_items())', "run"),
	("b5a get_things_todo and get_todays_events",
	 'from frappe.core.notifications import get_things_todo, get_todays_events\n[get_things_todo(), get_things_todo(as_list=True), get_todays_events(), get_todays_events(as_list=True)]', "run"),
	("b5a event get_events",
	 'from frappe.desk.doctype.event.event import get_events\n'
	 '[get_events("2026-12-01", "2026-12-31"), out(lambda: as_user(CLERK, lambda: get_events("2026-12-01", "2026-12-31", user="Administrator"))),'
	 ' get_events("2026-12-01", "2026-12-31", filters=\'[["Event", "subject", "like", "%q5e%"]]\')]', "run"),
	("b5a only_for",
	 '[out(lambda: frappe.only_for("Nope")), as_user(CLERK, lambda: [out(lambda: frappe.only_for("Nope")), out(lambda: frappe.only_for(["Nope", "M5 Clerk"])),'
	 ' out(lambda: frappe.only_for("System Manager", message=True))]), mlog()]', "run"),
	("b5a user_query direct",
	 'from frappe.core.doctype.user.user import user_query\n[user_query("User", "adm", "name", 0, 10, {}), as_user(CLERK, lambda: user_query("User", "", "full_name", "0", "5", {"ignore_user_type": 1}))]', "run"),
	("b5a msgprint realtime",
	 'realtime(lambda: frappe.msgprint("hi", realtime=True, title="T")) + [mlog()]', "run"),
]
SETUP["b5a notifications helpers"] = "seed_counts(); frappe.db.table_exists(\"Installed Application\"); from frappe.desk.notifications import get_notification_config; get_notification_config()"
SETUP["b5a event get_events"] = (
	'[frappe.db.sql("insert into `tabEvent` (name, subject, starts_on, ends_on, event_type, status, repeat_this_event, repeat_on, repeat_till, monday, wednesday, owner, modified_by, creation, modified)'
	' values (%s, %s, %s, %s, %s, \'Open\', %s, %s, %s, 1, 1, \'Administrator\', \'Administrator\', \'2026-12-20 01:00:00\', \'2026-12-20 01:00:00\')", r) for r in ('
	'("q5e-1", "q5e one", "2026-12-03 09:00:00", "2026-12-03 10:00:00", "Public", 0, "", None),'
	'("q5e-2", "q5e weekly", "2026-11-02 09:00:00", "2026-11-02 11:00:00", "Private", 1, "Weekly", "2026-12-20"),'
	'("q5e-3", "q5e monthly", "2026-01-15 09:00:00", None, "Public", 1, "Monthly", None),'
	'("q5e-4", "q5e daily", "2026-12-28 09:00:00", "2026-12-29 09:00:00", "Public", 1, "Daily", "2027-01-02"),'
	'("q5e-5", "q5e yearly", "2020-12-10 00:00:00", "2020-12-10 01:00:00", "Public", 1, "Yearly", None))]'
)
ALL_STATEMENTS |= {"b5a get_things_todo and get_todays_events", "b5a event get_events"}

# ---- 1.3 delete_bulk (commits; last) ------------------------------------------------------------
DELETE_BULK = [
	("qa5a delete_bulk 3 ok",
	 'from frappe.desk.reportview import delete_bulk\n'
	 'try:\n    ev = []; r = realtime(lambda: ev.append(delete_bulk("M5 Order", ["q5d-a1", "q5d-a2", "q5d-a3"])))\n'
	 '    res = [ev, r, frappe.flags.in_bulk_delete, committed("q5d-a"), rstate("notification_count:M5 Order")]\n'
	 'finally:\n    wipe("q5d-")\nres', "run"),
	("qa5a delete_bulk 6 progress",
	 'from frappe.desk.reportview import delete_bulk\n'
	 'try:\n    ev = []; r = realtime(lambda: ev.append(delete_bulk("M5 Order", [f"q5d-b{i}" for i in range(6)])))\n'
	 '    res = [ev, r, committed("q5d-b")]\nfinally:\n    wipe("q5d-")\nres', "run"),
	("qa5a delete_bulk mixed recursion",
	 'from frappe.desk.reportview import delete_bulk\n'
	 'try:\n    ev = []; r = realtime(lambda: ev.append(delete_bulk("M5 Order", ["q5d-c1", "q5d-c2", "q5d-c3", "q5d-c4", "q5d-c5"])))\n'
	 '    res = [ev, r, mlog(), committed("q5d-c")]\nfinally:\n    wipe("q5d-")\nres', "run"),
	("qa5a delete_bulk all fail",
	 'from frappe.desk.reportview import delete_bulk\n'
	 'try:\n    ev = []; r = realtime(lambda: ev.append(delete_bulk("M5 Order", ["q5d-d1", "q5d-missing"])))\n'
	 '    res = [ev, r, mlog(), committed("q5d-d")]\nfinally:\n    wipe("q5d-")\nres', "run"),
	("qa5a delete_bulk no delete permission C",
	 'from frappe.desk.reportview import delete_bulk\n'
	 'try:\n    res = as_user(CLERK, lambda: [realtime(lambda: delete_bulk("M5 Rename Doc", ["q5d-r1", "q5d-r2"])),'
	 ' frappe.db.sql("select name from `tabM5 Rename Doc` where name like %s", ("q5d-r%",), pluck=True)])\n'
	 'finally:\n    frappe.db.sql("delete from `tabM5 Rename Item` where parent like %s", ("q5d-r%",)); frappe.db.sql("delete from `tabM5 Rename Doc` where name like %s", ("q5d-r%",)); wipe("q5d-")\nres', "run"),
	("qa5a delete_bulk enqueue payload",
	 'before = rq_lengths(); j = frappe.enqueue("frappe.desk.reportview.delete_bulk", doctype="M5 Order", items=["q5d-e1"])\n'
	 'try:\n    after = rq_lengths(); res = [{q: after[q] - before[q] for q in after}, j.func_name if j else None, (j.kwargs or {}).get("method") if j else None, sorted((j.kwargs or {}).get("kwargs", {}).items()) if j else None]\n'
	 'finally:\n    j and j.cancel(); j and j.delete(); wipe("q5d-")\nres', "run"),
]
for _k, _items in {"qa5a delete_bulk 3 ok": "a1 a2 a3", "qa5a delete_bulk 6 progress": "b0 b1 b2 b3 b4 b5",
		"qa5a delete_bulk mixed recursion": "c1 c2 c3 c4 c5", "qa5a delete_bulk all fail": "d1"}.items():
	SETUP[_k] = ('assert not committed("q5d-"); ' + "; ".join(f'order("q5d-{i}")' for i in _items.split())
		+ ('; frappe.get_doc({"doctype": "M5 Note", "order": "q5d-c2", "note": "q5d-note"}).insert()' if "mixed" in _k else "")
		+ ('; frappe.get_doc({"doctype": "M5 Note", "order": "q5d-d1", "note": "q5d-note"}).insert()' if "all fail" in _k else ""))
SETUP["qa5a delete_bulk no delete permission C"] = 'assert not committed("q5d-"); rdoc("q5d-r1"); rdoc("q5d-r2")'
LIFECYCLE_QA |= {k for k, *_ in DELETE_BULK}
# delete_items reaches delete_doc, whose reads are compared as in 4b (writes only).
LIFECYCLE_QA |= {"b5a delete_items direct"}

# Request-mode calls (QA B1): every whitelisted function RFrappe defines, called as the HTTP
# handler calls it (string arguments, frappe.local.request set), so stock's argument type
# validation (frappe:frappe/utils/typing_validations.py:31-182) runs on both sides.
SR = "frappe.desk.search.search_link"
REQ = [
	("req search_link ignore_user_permissions string C",
	 f'as_user(CLERK, lambda: [rcall("{SR}", doctype="M5 Perm Ref", txt="", ignore_user_permissions="0", reference_doctype="M5 Search Doc", link_fieldname="other_ref"),'
	 f' rcall("{SR}", doctype="M5 Perm Ref", txt="", ignore_user_permissions="1", reference_doctype="M5 Search Doc", link_fieldname="other_ref")])', "run"),
	("req search_link bad types",
	 f'[rcall("{SR}", doctype="M5 Search Doc", txt="", page_length="abc"), rcall("{SR}", doctype=["M5 Search Doc"], txt=""),'
	 f' rcall("{SR}", doctype="M5 Search Doc", txt=None), rcall("{SR}", doctype="M5 Search Doc", txt="", start="x")]', "run"),
	("req search_link strings cast",
	 f'[rcall("{SR}", doctype="M5 Search Doc", txt="", page_length="2", start="1", include_image="1", keep_order="true"), resp()]', "run"),
	("req search_widget as_dict string",
	 '[rcall("frappe.desk.search.search_widget", doctype="M5 Search Doc", txt="", as_dict="0", start="0", page_length="3"),'
	 ' rcall("frappe.desk.search.search_widget", doctype="M5 Search Doc", txt="", as_dict="1", page_length="3", filter_fields=\'["title"]\'),'
	 ' rcall("frappe.desk.search.search_widget", doctype="M5 Search Doc", txt="", filter_fields=["title"])]', "run"),
	("req event get_events strings",
	 '[rcall("frappe.desk.doctype.event.event.get_events", start="2026-12-01", end="2026-12-31", for_reminder="0"),'
	 ' rcall("frappe.desk.doctype.event.event.get_events", start="2026-12-01", end=5), resp()]', "run"),
	("req calendar get_events strings",
	 '[rcall("frappe.desk.calendar.get_events", doctype="Event", start="2026-12-01", end="2026-12-31", field_map=\'{"start": "starts_on", "end": "ends_on"}\'),'
	 ' rcall("frappe.desk.calendar.get_events", doctype="Event", start="2026-12-01", end="2026-12-31", field_map={"start": "starts_on"})]', "run"),
	("req client.get_list strings",
	 '[rcall("frappe.client.get_list", doctype="M5 Search Doc", fields=\'["name"]\', as_dict="0", limit_page_length="2", debug="0", order_by="name asc"),'
	 ' rcall("frappe.client.get_list", doctype="M5 Search Doc", as_dict="1", limit_start="1", limit_page_length="2", order_by="name asc"),'
	 ' rcall("frappe.client.get_list", doctype="M5 Search Doc", limit_page_length=2.5), rcall("frappe.client.get_list", doctype=5)]', "run"),
	("req client.get",
	 '[rcall("frappe.client.get", doctype="M5 Perm Ref", name="ref-a"), rcall("frappe.client.get", doctype="M5 Perm Ref", filters=\'{"name": "ref-b"}\'),'
	 ' rcall("frappe.client.get", doctype="M5 Perm Ref", name=1.5), rcall("frappe.client.get", doctype=["M5 Perm Ref"], name="ref-a")]', "run"),
	("req client writers bad types",
	 '[rcall("frappe.client.set_value", doctype="M5 Perm Ref", name="ref-a", fieldname=5, value="x"),'
	 ' rcall("frappe.client.insert", doc=5), rcall("frappe.client.delete", doctype="M5 Perm Ref", name=None),'
	 ' rcall("frappe.client.submit", doc=[1]), rcall("frappe.client.cancel", doctype="M5 Perm Ref", name=2.5),'
	 ' rcall("frappe.client.rename_doc", doctype="M5 Perm Ref", old_name="ref-a", new_name="ref-z", merge="maybe"),'
	 ' rcall("frappe.rename_doc", doctype="M5 Perm Ref", old=["ref-a"], new="ref-z")]', "run"),
	("req client writers missing docs",
	 '[rcall("frappe.client.set_value", doctype="M5 Perm Ref", name="ref-none", fieldname="title", value="x"),'
	 ' rcall("frappe.client.delete", doctype="M5 Perm Ref", name="ref-none"),'
	 ' rcall("frappe.client.cancel", doctype="M5 Perm Ref", name="ref-none"),'
	 ' rcall("frappe.client.rename_doc", doctype="M5 Perm Ref", old_name="ref-none", new_name="ref-z", merge="0"),'
	 ' rcall("frappe.rename_doc", doctype="M5 Perm Ref", old="ref-none", new="ref-z", force="0", merge="0")]', "run"),
	("req reportview get and delete_items",
	 '[inreq(lambda: frappe.call("frappe.desk.reportview.get"), form={"doctype": "M5 Search Doc", "fields": \'["name"]\', "order_by": "name asc", "page_length": "2"}),'
	 ' inreq(lambda: frappe.call("frappe.desk.reportview.delete_items"), method="POST", form={"doctype": "M5 Search Doc", "items": "[]"})]', "run"),
	("req get_notifications",
	 'inreq(lambda: frappe.call("frappe.desk.notifications.get_notifications"))', "run"),
	("req update_document_title",
	 '[rcall("frappe.model.rename_doc.update_document_title", doctype=["M5 Perm Ref"], docname="ref-a", title="t"),'
	 ' rcall("frappe.model.rename_doc.update_document_title", doctype="M5 Perm Ref", docname="ref-none", title="t", merge="0", enqueue="0")]', "run"),
	("req mapper bad types",
	 '[rcall("frappe.model.mapper.make_mapped_doc", method="qa_m5.x.y", source_name=5),'
	 ' rcall("frappe.model.mapper.map_docs", method="qa_m5.x.y", source_names=["a"], target_doc="{}"),'
	 ' rcall("frappe.model.mapper.map_docs", method="qa_m5.x.y", source_names="[]", target_doc=5)]', "run"),
	("req user_settings",
	 '[rcall("frappe.model.utils.user_settings.get", doctype=5), rcall("frappe.model.utils.user_settings.save", doctype="M5 Search Doc", user_settings={"a": 1}),'
	 ' rcall("frappe.model.utils.user_settings.get", doctype="M5 Search Doc")]', "run"),
	("req workflow string annotations",
	 '[rcall("frappe.model.workflow.get_transitions", doc=5), rcall("frappe.model.workflow.apply_workflow", doc=5, action=6)]', "run"),
	("req user_query",
	 '[rcall("frappe.core.doctype.user.user.user_query", doctype="User", txt="adm", searchfield="name", start="0", page_len="5", filters={}),'
	 ' rcall("frappe.core.doctype.user.user.user_query", doctype="User", txt="adm", searchfield="name", start="0", page_len="5", filters="{}"),'
	 ' rcall("frappe.core.doctype.user.user.user_query", doctype="User", txt="adm", searchfield="name", start="a", page_len="5", filters={})]', "run"),
]
ALL_STATEMENTS |= {k for k, *_ in REQ}
# cache-0005 leaves a 'c5-cached' M5 Order on m5b only: taken out inside the case, as setup_complete does.
SETUP["req get_notifications"] = "frappe.db.sql(\"delete from `tabM5 Order` where name like 'c5-%'\")"

_GROUPS = (EXECUTE, GFC, CALENDAR, TREE, STD, SW, SL, CHART, CLIENT, PREREQ, B5A, NOTIF, DELETE_BULK, REQ)
_cases = [c for g in _GROUPS for c in g]
_COLD = _re.compile(r"(;\s*)?cold5a\([^)]*\)(;\s*)?")

CASES = []
for _label, _code, _mode in _cases:
	CASES.append((_label, _code, _mode))
	if _label in COLD_WARM:
		warm = f"{_label} [warm]"
		CASES.append((warm, _code, _mode))
		rest = _COLD.sub(lambda m: "; " if m.group(1) and m.group(2) else "", SETUP.get(_label, "")).strip("; ")
		if rest:
			SETUP[warm] = rest
		if _label in ALL_STATEMENTS:
			ALL_STATEMENTS.add(warm)
assert len({c[0] for c in CASES}) == len(CASES), "duplicate label"

# Run before each case's SETUP (tools/db_diff_worker.py): the request-level state a case must not
# inherit (QA 0.3).
BEFORE_CASE = (
	"frappe.flags.link_fields = None; frappe.local.dynamic_link_map = None;"
	" frappe.flags.pop('in_bulk_delete', None);"
	" [frappe.flags.pop(k, None) for k in ('qa5a_notes', 'qa5a_targets', 'ignore_user_permissions_for_doctype')];"
	" frappe.local.response = frappe._dict(docs=[]); frappe.local.response_headers = None;"
	" frappe.local.request = None"
)

LIFECYCLE = LIFECYCLE_QA - ALL_STATEMENTS
