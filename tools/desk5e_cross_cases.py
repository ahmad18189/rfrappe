"""Batch 5e across implementations: stock and RFrappe workers on one site and one Redis, run by
`tools/form-cross --cases desk5e_cross_cases`, whose docstring explains the steps.

`qa5e X` are QA's (internal/qa5e-cases.md in Rbench, section 2b), copied verbatim; the one of
`resolve_sidebar` comes with that name. `b5e X` are the builder's: every key that `frappe.clear_cache(doctype=)`
and a user's cache share, filled by one side and cleared by the other, and records one side inserts and
the other reads and deletes. The values are stock's: with `--rfrappe-python` naming stock's Python too, the
same cases pass, and the one step that says RECORD answers otherwise (b5e X2, decision 0007)."""

_QA_PRE = '''
frappe.conf.developer_mode = 0
import pickle, redis
from frappe.desk.doctype.global_search_settings import global_search_settings as gss
from frappe.desk.doctype.kanban_board import kanban_board as kb
from frappe.desk.page.setup_wizard import setup_wizard as sw
CLERK = "m5-clerk@example.com"
raw = redis.Redis.from_url(frappe.conf.redis_cache)
def key(k): return f"{frappe.conf.db_name}|{k}"
def field(h, f):
    v = raw.hget(key(h), f)
    return None if v is None else pickle.loads(v)
def undone(fn):
    """fn in a transaction that is rolled back: what it does to Redis stays, the rows do not. A commit is refused."""
    def no(*a, **k): raise AssertionError("commit")
    frappe.db.commit = no
    try:
        return fn()
    finally:
        frappe.db.rollback()
        del frappe.db.commit
BOARD = ("last_modified", "linked_doctypes", "workflow")
'''
_PRE = '''
import json
from frappe.desk.form.load import get_meta_bundle
FD, FI, ADMIN = "M5 Form Doc", "M5 Form Item", "Administrator"
def label(dt=FD, f="amount"): return frappe.get_meta(dt).get_label(f)
def relabel(value, dt=FD, f="amount"): frappe.db.sql("update tabDocField set label=%s where parent=%s and fieldname=%s", (value, dt, f))
def shared(dts=(FD, FI)):
    "The keys and hash fields of these DocTypes in Redis, without RFrappe's own copies (decision 0007)."
    names = [k.decode().split("|", 1)[1] for k in raw.scan_iter(key("*"), count=5000)]
    found = [n for n in names if any(d in n for d in dts) and not n.endswith("::rfrappe")]
    found += [f"{h}[{f.decode()}]" for h in (*BOARD, "_user_settings") for f in raw.hkeys(key(h)) if any(d in f.decode() for d in dts)]
    return sorted(found + [n for n in names if n in ("is_table", "doctype_modules") or n.startswith("notifications::")])
SEEDS = [f"{p}{d}{s}" for d in (FD, FI) for p, s in (("document_cache::", "::b5e"), ("doctype_meta::", ""), ("doctype_form_meta::", ""), ("notification_count:", ""), ("table_columns::tab", ""), ("masked_fields::", "::Administrator"), ("doctype_has_tags::", ""))]
def seed():
    "What a site's use leaves of the two DocTypes, in the shapes stock keeps."
    for k in SEEDS + ["notifications::b5e"]:
        raw.set(key(k), pickle.dumps({} if "count" in k or "notifications" in k else None))
    frappe.cache.set_value("is_table", ["M5 Form Item"]); frappe.cache.set_value("doctype_modules", dict(frappe.db.sql("select name, module from tabDocType")))
    for d in (FD, FI):
        for h, v in (("last_modified", "2026-01-01"), ("linked_doctypes", {}), ("workflow", "")):
            frappe.cache.hset(h, d, v)
        frappe.cache.hset("_user_settings", f"{d}::q5e", "{}")
USER_HASHES = ("bootinfo", "user_recent", "roles", "user_doc", "lang", "defaults", "user_permissions", "home_page", "linked_with", "desktop_icons", "portal_menu_items", "user_perm_can_read", "has_role:Page", "has_role:Report", "allowed_dashboards", "desk_sidebar_items", "contacts")
def seed_user(*users):
    for u in users:
        [raw.hset(key(h), u, pickle.dumps({"roles": ["b5e"], "lang": "en", "home_page": "b5e"}.get(h, {}))) for h in USER_HASHES]
        [raw.set(key(k), pickle.dumps({})) for k in (f"user:{u}", f"user:{u}:b5e", f"defaults::{u}", f"notifications::{u}")]
def user_keys(*users):
    return {u[:6]: [[h for h in USER_HASHES if raw.hexists(key(h), u)], [k.replace(u, "<user>") for k in (f"user:{u}", f"user:{u}:b5e", f"defaults::{u}", f"notifications::{u}") if raw.exists(key(k))]] for u in users}
def row(dt, name):
    d = frappe.get_doc(dt, name).as_dict(no_default_fields=True)
    return {k: ([{a: b for a, b in c.items() if a not in ("name", "creation", "modified", "parent")} for c in v] if isinstance(v, list) else v) for k, v in sorted(d.items()) if k not in ("creation", "modified") and v is not None}
RECORDS = [{"doctype": "Gender", "gender": "B5E Gender"}, {"doctype": "Salutation", "salutation": "B5E Sal"}, {"doctype": "Print Heading", "print_heading": "B5E Heading"},
    {"doctype": "UTM Source", "name": "B5E Source", "slug": "B5E Big Source"}, {"doctype": "M5 Form Doc", "title": "B5E Form", "subject": "b5e"}]
'''
_CLEAN = '''
for t, f in (("Gender", "name"), ("Salutation", "name"), ("Print Heading", "name"), ("UTM Source", "name"), ("M5 Form Doc", "name"), ("Kanban Board", "name"), ("DefaultValue", "defkey")):
    frappe.db.sql(f"delete from `tab{t}` where `{f}` like 'b5e%%'")
for t in ("Kanban Board Column", "Kanban Board Field", "Kanban Board Group Field"):
    frappe.db.sql(f"delete from `tab{t}` where parent like 'b5e%%'")
relabel("Amount"); relabel("Qty", FI, "qty")
frappe.db.commit(); frappe.clear_cache()
[raw.delete(key(k)) for k in SEEDS + ["notifications::b5e", "is_table", "doctype_modules"] + [f"{p}{u}{s}" for u in (ADMIN, CLERK) for p, s in (("user:", ""), ("user:", ":b5e"), ("defaults::", ""), ("notifications::", ""))]]
for d in (FD, FI):
    [raw.hdel(key(h), d, f"{d}::q5e") for h in (*BOARD, "_user_settings")]
for u in (ADMIN, CLERK):
    [raw.hdel(key(h), u) for h in USER_HASHES]
'''
# A case has to leave these tables as they were.
STATE = '''
out(v={t: str(frappe.db.sql(f"checksum table `tab{t}`")[0][1]) for t in ("Gender", "Salutation", "Print Heading", "UTM Source", "M5 Form Doc", "M5 Form Item", "Kanban Board",
    "Kanban Board Column", "Kanban Board Field", "Kanban Board Group Field", "DefaultValue", "DocField", "Global Search DocType", "User", "Has Role", "Error Log", "Version", "Permission Log", "Singles")
    if t != "Singles"} | {"Singles": str(frappe.db.sql("checksum table tabSingles")[0][1])})
'''
_QA_CLEAN = '''
raw.hdel(key("global_search"), "search_priorities")
raw.delete(key("active_domains"))
raw.hdel(key("_user_settings"), "M5 Form Doc::q5e", "M5 Order::q5e")
for h in BOARD:
    raw.hdel(key(h), "M5 Form Doc", "M5 Order")
raw.hdel(key("roles"), CLERK)
'''
CROSS_PRE = _QA_PRE + _PRE
CLEAN = _QA_CLEAN + _CLEAN


SAVE_USER = '''
TABLES = (("User", "name"), ("Has Role", "parent"), ("DefaultValue", "parent"), ("Notification Settings", "name"), ("DocShare", "share_name"), ("Permission Log", "for_document"), ("Version", "docname"))
rows = lambda: [frappe.db.sql(f"select * from `tab{t}` where `{f}`=%s order by name", (CLERK,)) for t, f in TABLES]
before = rows()
d = frappe.get_doc("User", CLERK); d.first_name = "b5e"; d.append("roles", {"role": "Report Manager"})
try:
    d.save(ignore_permissions=True); refused = False
except NotImplementedError:
    refused = True
same = rows() == before
frappe.db.rollback()
out(v=[len(before[0]) == 1 and len(before[1]) > 0, same is refused, rows() == before])
'''
def both(label, steps, values):
	"""The case in both directions: `s` and `r` change places in the second."""
	turn = {"s": "r", "r": "s"}
	return [(f"{label}, stock first", steps, values), (f"{label}, RFrappe first", [(turn[w], c) for w, c in steps], values)]


def either(label, steps, values):
	"""The case with `R` and `r` as they are and with them and `S` and `s` in each other's place, for steps that hold a transaction."""
	turn = {"s": "r", "r": "s", "S": "R", "R": "S"}
	return [(f"{label}, by RFrappe", steps, values), (f"{label}, by stock", [(turn[w], *c) for w, *c in steps], values)]


NAMES_5E = ["M5 Search Doc", "M5 Perm Doc", "M5 Owner Doc"]   # the fixture's allowed_in_global_search
# What stock leaves in the last four b5e cases (stock in both places, on m5a): after clearing M5 Form Doc and
# after clearing its child table M5 Form Item; a user's keys; and the row of a new board.
CLEARED = (
	['_user_settings[M5 Form Doc::q5e]', '_user_settings[M5 Form Item::q5e]', 'doctype_form_meta::M5 Form Item', 'doctype_has_tags::M5 Form Item', 'doctype_meta::M5 Form Item', 'document_cache::M5 Form Item::b5e', 'last_modified[M5 Form Item]', 'linked_doctypes[M5 Form Item]', 'masked_fields::M5 Form Item::Administrator', 'notification_count:M5 Form Item', 'table_columns::tabM5 Form Item', 'workflow[M5 Form Item]'],
	['_user_settings[M5 Form Doc::q5e]', '_user_settings[M5 Form Item::q5e]'],
)
HASHES = ['bootinfo', 'user_recent', 'roles', 'user_doc', 'lang', 'defaults', 'user_permissions', 'home_page', 'linked_with', 'desktop_icons', 'portal_menu_items', 'user_perm_can_read', 'has_role:Page', 'has_role:Report', 'allowed_dashboards', 'desk_sidebar_items', 'contacts']
USER_KEYS = ['user:<user>', 'user:<user>:b5e', 'defaults::<user>', 'notifications::<user>']
BOARD_ROW = {'card_fields': [{'fieldname': 'priority', 'icon': None, 'label': 'Priority', 'parentfield': 'card_fields', 'parenttype': 'Kanban Board'}, {'fieldname': 'date', 'icon': None, 'label': 'Due Date', 'parentfield': 'card_fields', 'parenttype': 'Kanban Board'}, {'fieldname': 'reference_type', 'icon': None, 'label': 'Reference Type', 'parentfield': 'card_fields', 'parenttype': 'Kanban Board'}], 'columns': [{'column_name': 'Open', 'status': 'Active', 'indicator': 'Gray', 'order': None, 'parentfield': 'columns', 'parenttype': 'Kanban Board'}, {'column_name': 'Closed', 'status': 'Active', 'indicator': 'Gray', 'order': None, 'parentfield': 'columns', 'parenttype': 'Kanban Board'}, {'column_name': 'Cancelled', 'status': 'Active', 'indicator': 'Gray', 'order': None, 'parentfield': 'columns', 'parenttype': 'Kanban Board'}], 'field_name': 'status', 'footer_date_field': 'Modified', 'group_by_fields': [{'fieldname': 'priority', 'label': 'Priority', 'parentfield': 'group_by_fields', 'parenttype': 'Kanban Board'}], 'is_standard': 'No', 'kanban_board_name': 'b5e cross board', 'preview_fields': [], 'private': 1, 'reference_doctype': 'ToDo', 'show_assigned_to': 1, 'show_labels': 0, 'show_tags_on_card': 0, 'title_field': 'description', 'use_kanban_v2': 1}
CROSS = [
 *both("qa5e X1 the search priorities of one read by the other", [
  ("s", 'raw.hdel(key("global_search"), "search_priorities"); out(v=gss.get_doctypes_for_global_search())'),
  ("r", 'v = field("global_search", "search_priorities"); out(v=[type(v).__name__, v, gss.get_doctypes_for_global_search()])'),
  ("s", 'frappe.cache.hset("global_search", "search_priorities", ["Q5E"]); out(v=1)'),
  ("r", 'out(v=gss.get_doctypes_for_global_search())')],
  [NAMES_5E, ["list", NAMES_5E, NAMES_5E], 1, ["Q5E"]]),
 *both("qa5e X2 a save takes the other's priorities away", [
  ("s", 'frappe.cache.hset("global_search", "search_priorities", ["Q5E"]); out(v=1)'),
  ("r", 'out(v=[undone(gss.update_global_search_doctypes), field("global_search", "search_priorities")])'),
  ("s", 'out(v=gss.get_doctypes_for_global_search())')],
  [1, [None, None], NAMES_5E]),
 *both("qa5e X3 the active domains of one read by the other", [
  ("s", 'raw.delete(key("active_domains")); out(v=frappe.get_active_domains())'),
  ("r", 'out(v=[pickle.loads(raw.get(key("active_domains"))), frappe.get_active_domains()])')],
  [[""], [[""], [""]]]),
 *both("qa5e X5 what a new board takes away of the other's keys", [
  ("s", 'for d in ("M5 Form Doc", "M5 Order"):\n    frappe.cache.hset("_user_settings", f"{d}::q5e", "{}")\n    [frappe.cache.hset(h, d, "q5e") for h in BOARD]\nout(v=1)'),
  ("r", 'out(v=undone(lambda: kb.quick_kanban_board("M5 Form Doc", "q5e cross", "state").name))'),
  ("s", 'out(v=[[raw.hexists(key("_user_settings"), f"{d}::q5e"), *[raw.hexists(key(h), d) for h in BOARD]] for d in ("M5 Form Doc", "M5 Order")])')],
  [1, "q5e cross", [[False] * 4, [True] * 4]]),
 *both("qa5e X6 roles of a user after add_all_roles_to by the other", [
  ("s", 'out(v=[sorted(frappe.get_roles(CLERK)), raw.hexists(key("roles"), CLERK)])'),
  ("r", 'out(v=[undone(lambda: sw.add_all_roles_to(CLERK)), raw.hexists(key("roles"), CLERK)])'),
  ("s", 'out(v=sorted(frappe.get_roles(CLERK)))')],
  [[["All", "Desk User", "Guest", "M5 Clerk"], True], [None, False], ["All", "Desk User", "Guest", "M5 Clerk"]]),
 # --- frappe.clear_cache(doctype=)
 *either("b5e X1 one DocType cleared after a change", [
  ("S", 'out(v=label())'), ("R", 'out(v=label())'),
  ("s", 'relabel("B5E"); frappe.db.commit(); out(v=1)'),
  ("S", 'out(v=label())'), ("R", 'out(v=label())'),
  ("r", 'frappe.clear_cache(doctype=FD); frappe.db.commit(); out(v=1)'),
  ("S", 'out(v=label())'), ("R", 'out(v=label())'), ("s", 'out(v=label())'), ("r", 'out(v=label())')],
  ["Amount", "Amount", 1, "Amount", "Amount", 1, "B5E", "B5E", "B5E", "B5E"]),
 *either("b5e X2 cleared in an open transaction, then committed", [
  ("S", 'out(v=label())'),
  ("R", 'relabel("B5E"); frappe.clear_cache(doctype=FD); out(v=label())', "hold"),
  ("S", 'out(v=label())'),
  ("R", 'frappe.db.commit(); out(v=1)'),
  ("S", 'out(v=label())'), ("R", 'out(v=label())'), ("s", 'out(v=label())'), ("r", 'out(v=label())')],
  ["Amount", "B5E", "RECORD: a stock writer leaves the uncommitted copy in the shared key, RFrappe does not", 1, "B5E", "B5E", "B5E", "B5E"]),
 *either("b5e X3 cleared in an open transaction, then rolled back", [
  ("S", 'out(v=label())'),
  ("R", 'relabel("B5E"); frappe.clear_cache(doctype=FD); out(v=label())', "hold"),
  ("R", 'frappe.db.rollback(); out(v=1)'),
  ("S", 'out(v=label())'), ("R", 'out(v=label())'), ("s", 'out(v=label())'), ("r", 'out(v=label())')],
  ["Amount", "B5E", 1, "Amount", "Amount", "Amount", "Amount"]),
 *either("b5e X4 the parent of a cleared child table", [
  ("S", 'out(v=[f["label"] for f in get_meta_bundle(FD)[1]["fields"] if f["fieldname"] == "qty"])'), ("R", 'out(v=[f["label"] for f in get_meta_bundle(FD)[1]["fields"] if f["fieldname"] == "qty"])'),
  ("r", 'relabel("B5E", FI, "qty"); frappe.clear_cache(doctype=FI); frappe.db.commit(); out(v=1)'),
  ("S", 'out(v=[f["label"] for f in get_meta_bundle(FD)[1]["fields"] if f["fieldname"] == "qty"])'), ("R", 'out(v=[f["label"] for f in get_meta_bundle(FD)[1]["fields"] if f["fieldname"] == "qty"])')],
  [["Qty"], ["Qty"], 1, ["B5E"], ["B5E"]]),
 *both("b5e X5 every key of a DocType and of the site", [
  ("s", 'seed(); label(); get_meta_bundle(FD); out(v=len(shared()) > 20)'),
  ("r", 'frappe.clear_cache(doctype=FD); out(v=shared())'),
  ("s", 'seed(); label(); get_meta_bundle(FD); out(v=len(shared()) > 20)'),
  ("r", 'frappe.clear_cache(doctype=FI); out(v=shared())')],
  [True, CLEARED[0], True, CLEARED[1]]),
 ("b5e X6 the controllers a stock process remembers", [
  ("S", 'from frappe.model.document import get_controller\nget_controller(FD); get_controller("M5 Order"); out(v=sorted(d for d in frappe.controllers[frappe.local.site] if d in (FD, "M5 Order")))'),
  ("r", 'frappe.clear_cache(doctype=FD); out(v=1)'),
  ("S", 'import time; time.sleep(0.5); out(v=sorted(d for d in frappe.controllers[frappe.local.site] if d in (FD, "M5 Order")))')],
  [["M5 Form Doc", "M5 Order"], 1, ["M5 Order"]]),
 # --- a user's caches
 *both("b5e X7 Administrator's caches after add_all_roles_to by the other", [
  ("s", 'seed_user(ADMIN, CLERK); out(v=user_keys(ADMIN, CLERK))'),
  ("r", 'out(v=undone(lambda: sw.add_all_roles_to(ADMIN)))'),
  ("s", 'out(v=user_keys(ADMIN, CLERK))'),
  ("s", 'out(v="b5e" in frappe.get_roles(ADMIN))')],
  [{u: [HASHES, USER_KEYS] for u in ("Admini", "m5-cle")}, None,
   {"Admini": [[], USER_KEYS[2:]], "m5-cle": [[h for h in HASHES if h != "home_page"], USER_KEYS]}, False]),
 *both("b5e X8 a default set and cleared by the other", [
  ("s", 'out(v=[frappe.db.get_default("b5e_d"), raw.exists(key("defaults::__default"))])'),
  ("r", 'import frappe.defaults\nfrappe.defaults.add_default("b5e_d", "one", "__default"); frappe.db.commit(); out(v=raw.exists(key("defaults::__default")))'),
  ("s", 'out(v=frappe.db.get_default("b5e_d"))'),
  ("r", 'import frappe.defaults\nfrappe.defaults.set_default("b5e_d", "two", "__default"); frappe.db.commit(); out(v=1)'),
  ("s", 'out(v=frappe.db.get_default("b5e_d"))'),
  ("r", 'import frappe.defaults\nfrappe.defaults.clear_default(key="b5e_d"); frappe.db.commit(); out(v=1)'),
  ("s", 'out(v=frappe.db.get_default("b5e_d"))')],
  [[None, 1], 0, "one", 1, "two", 1, None]),
 # --- records
 *both("b5e X9 records of make_records read, changed and deleted by the other", [
  ("s", 'out(v=[sw.make_records(RECORDS), frappe.db.commit()])'),
  ("r", 'out(v=[row("Gender", "B5E Gender"), row("Salutation", "B5E Sal"), row("Print Heading", "B5E Heading"), row("UTM Source", "B5E Source"), row(FD, "B5E Form")])'),
  ("r", 'd = frappe.get_doc("UTM Source", "B5E Source"); d.slug = "Other One"; d.save(); frappe.db.commit(); out(v=1)'),
  ("s", 'out(v=[row("UTM Source", "B5E Source"), sw.make_records(RECORDS), frappe.db.rollback()])'),
  ("r", 'out(v=[frappe.delete_doc(dt, n) for dt, n in (("Gender", "B5E Gender"), ("Salutation", "B5E Sal"), ("Print Heading", "B5E Heading"), ("UTM Source", "B5E Source"), (FD, "B5E Form"))] + [frappe.db.commit()])'),
  ("s", 'out(v=[frappe.db.exists(dt, n) for dt, n in (("Gender", "B5E Gender"), ("Salutation", "B5E Sal"), ("Print Heading", "B5E Heading"), ("UTM Source", "B5E Source"), (FD, "B5E Form"))])')],
  [[None, None], [{'gender': 'B5E Gender'}, {'salutation': 'B5E Sal'}, {'print_heading': 'B5E Heading'}, {'slug': 'b5e-big-source'}, {'amount': 0, 'labels': [], 'lines': [], 'state': '', 'subject': 'b5e', 'title': 'B5E Form'}],
   1, [{'slug': 'other-one'}, None, None], [None] * 6, [None] * 5]),
 *both("b5e X10 a board made by the other", [
  ("s", 'out(v=[kb.quick_kanban_board("ToDo", "b5e cross board", "status").name, frappe.db.commit()])'),
  ("r", 'out(v=row("Kanban Board", "b5e cross board"))'),
  ("r", 'd = frappe.get_doc("Kanban Board", "b5e cross board"); d.show_labels = 0; d.save(); frappe.db.commit(); out(v=1)'),
  ("s", 'out(v=[row("Kanban Board", "b5e cross board")["show_labels"], frappe.delete_doc("Kanban Board", "b5e cross board"), frappe.db.commit()])')],
  [["b5e cross board", None], BOARD_ROW, 1, [0, None, None]]),
 # A save that is refused may leave no row changed (batch 5e refused this one; since 6b1 both sides save him).
 *both("b5e X11 the save of a user with a Contact, whole or not at all", [("s", SAVE_USER), ("r", SAVE_USER)], [[True, True, True]] * 2),
]
