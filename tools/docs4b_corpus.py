"""The corpus of tools/db-diff for BOT-03 batch 4b (documents, rest): `tools/db-diff --corpus docs4b_corpus`.

Same format and rules as tools/docs_corpus.py (batch 4a): timestamps and hash names are
normalised (`normalise`), cases that write documents (LIFECYCLE) compare only writes, locking
reads and transaction control (`keep`), read cases make their documents in SETUP and compare
every statement. Every case is rolled back, but for the bulk_rename success case, which commits
as stock's bulk_rename does and then deletes what it made and commits again, the same statements
on both sides.

The cases map documents (frappe.model.mapper), rename them (frappe.model.rename_doc, with and
without merge, links in other DocTypes, child tables, Dynamic Links and a Single), look up and
block on links (frappe.model.delete_doc), run the M5 Flow workflow (tools/perm_fixture.py:
Workflow on M5 Flow Doc), and read and write user settings, `set_default`, `get_fetch_values` and
the `frappe.model.sync` readers.

Rename and bulk_rename call `frappe.enqueue` (global search rebuild): `captured` replaces it for
the case and returns the calls, so no job reaches the queue. Rename ends with a whole-site
`frappe.clear_cache()`, which leaves stock's caches cold for what follows, so the rename cases
come last.

FORGET drops, before a case, the shared keys it reads: the `workflow` and `_user_settings`
hashes (decision 0005 amendment, batch 4b) so the cold pass reads the database on both sides,
and the Workflow's `document_cache::` key, which RFrappe never reads (batch-4a-deviations.txt).
"""

SCRATCH = "DbDiff Scratch"
LOCK_WAIT = ""
DUPLICATE = ""

PRELUDE = '''
import json
import frappe.model
from frappe.model.mapper import get_mapped_doc, map_doc, map_child_doc, map_docs, make_mapped_doc
from frappe.model.rename_doc import rename_doc, bulk_rename, get_link_fields, update_link_field_values
from frappe.model.utils.rename_doc import update_linked_doctypes
from frappe.model.utils.rename_field import rename_field
from frappe.model.delete_doc import (
	get_linked_docs, get_dynamic_linked_docs, check_if_doc_is_linked, check_if_doc_is_dynamically_linked,
	LinkedDocumentsOverflow,
)
from frappe.model.workflow import apply_workflow, get_workflow_name, get_transitions
from frappe.model.sync import create_entity_file_map, get_doc_files
from frappe.model.utils import get_fetch_values, set_default
from frappe.model.utils.user_settings import get_user_settings, update_user_settings, sync_user_settings
from frappe.model.dynamic_links import get_dynamic_link_map

CLERK = "m5-clerk@example.com"
LINK_KEYS = ("dynamic_link_map::M5 Rename Link::ref_name", "dynamic_link_map::M5 Rename Link Item::ref_name")


def as_user(user, fn):
	frappe.set_user(user)
	try:
		return fn()
	finally:
		frappe.set_user("Administrator")


def order(title, submit=False, **kw):
	d = {"doctype": "M5 Order", "title": title, "amount": 10, "party": "Administrator",
		"items": [{"item": "a", "qty": 2}, {"item": "b", "qty": 3}, {"item": "c", "qty": 0}]}
	d.update(kw)
	doc = frappe.get_doc(d).insert()
	if submit:
		doc.submit()
	return doc


def rdoc(title, **kw):
	d = {"doctype": "M5 Rename Doc", "title": title, "memo": "m", "items": [{"item": "x"}]}
	d.update(kw)
	return frappe.get_doc(d).insert()


def rlink(title, target, other=None):
	return frappe.get_doc({"doctype": "M5 Rename Link", "title": title, "target": target, "other_target": other,
		"ref_type": "M5 Rename Doc", "ref_name": target,
		"lines": [{"target": target, "ref_type": "M5 Rename Doc", "ref_name": target}, {"target": other}]}).insert()


def rsettings(target):
	s = frappe.get_doc("M5 Rename Settings")
	s.target = target
	s.ref_type = "M5 Rename Doc"
	s.ref_name = target
	s.save()
	return s


def flow(title, **kw):
	d = {"doctype": "M5 Flow Doc", "title": title, "amount": 1, "memo": "m"}
	d.update(kw)
	return frappe.get_doc(d).insert()


def drop_link_maps():
	"""Drop the Rename Link maps' shared keys, then build the request's map (warm keys) and
	forget it, so a read case's window holds the map's own queries only."""
	import redis

	for key in LINK_KEYS:
		full = f"{frappe.conf.db_name}|{key}"
		frappe.local.cache.pop(full.encode(), None)
		redis.Redis.unlink(frappe.cache, full)
	frappe.local.dynamic_link_map = None
	get_dynamic_link_map()
	frappe.local.dynamic_link_map = None


def captured(fn):
	"""Run fn with frappe.enqueue recording its calls instead of queueing them."""
	calls = []
	orig = frappe.enqueue

	def enqueue(method, *args, **kwargs):
		calls.append([method, args, kwargs])

	frappe.enqueue = enqueue
	try:
		return [fn(), calls]
	finally:
		frappe.enqueue = orig


MAPS = {
	"M5 Order": {"doctype": "M5 Map Target", "field_map": {"name": "m5_order"}},
	"M5 Order Item": {"doctype": "M5 Map Target Item", "field_map": {"parent": "m5_order", "name": "source_row"}},
}


def shown(doc):
	"""A mapped document as the cases compare it: as_dict, children included, with __onload."""
	d = doc.as_dict()
	d["__onload"] = doc.get("__onload")
	return d


def realtime(fn):
	"""Run fn and return what it published on the bench's `events` channel (emit_via_redis)."""
	import redis

	r = redis.Redis.from_url(frappe.conf.redis_queue)
	p = r.pubsub()
	p.subscribe("events")
	p.get_message(timeout=1)
	try:
		fn()
		out = []
		while (m := p.get_message(timeout=0.5)) is not None:
			if m["type"] == "message":
				out.append(json.loads(m["data"]))
		return out
	finally:
		p.close()
		r.close()


def comments(name):
	return frappe.get_all("Comment", filters={"reference_name": name}, fields=["comment_type", "content", "comment_email"],
		order_by="creation, content")


def actions(name):
	return [[a.workflow_state, a.status, a.completed_by, a.completed_by_role,
		sorted(r.role for r in frappe.get_doc("Workflow Action", a.name).permitted_roles)]
		for a in frappe.get_all("Workflow Action", filters={"reference_name": name},
			fields=["name", "workflow_state", "status", "completed_by", "completed_by_role"], order_by="workflow_state, status")]
'''

WARM = '''
for _dt in ("M5 Order", "M5 Order Item", "M5 Map Target", "M5 Map Target Item", "M5 Rename Doc", "M5 Rename Item",
		"M5 Rename Link", "M5 Rename Link Item", "M5 Rename Settings", "M5 Flow Doc", "M5 Series Doc", "M5 Series Item",
		"Comment", "Workflow", "Workflow Action", "Workflow Action Permitted Role", "Workflow Document State",
		"Workflow Transition", "Workflow State", "User", "DocType", "Currency", "System Settings", "Language", "Translation",
		# what the M5 Clerk's user permissions read (tools/perm_fixture.py)
		"User Permission", "M5 Perm Ref",
		# QA's batch 4b fixture DocTypes (tools/perm_fixture.py qa4b_fixture)
		"M5 Map Mirror", "M5 Rename Log", "M5 Sub Link", "M5 Toggle", "M5 Auto Doc", "M5 Flow Sub", "File", "ToDo"):
	frappe.get_meta(_dt)
try:
	frappe.get_doc({"doctype": "Language"})
except Exception:
	pass
for _dt in ("M5 Order", "M5 Order Item", "M5 Map Target", "M5 Map Target Item", "M5 Rename Doc", "M5 Rename Item",
		"M5 Rename Link", "M5 Rename Link Item", "M5 Flow Doc", "Comment", "Workflow Action", "Workflow Action Permitted Role",
		"M5 Map Mirror", "M5 Rename Log", "M5 Sub Link", "M5 Toggle", "M5 Flow Sub"):
	frappe.get_doc({"doctype": _dt})
frappe.get_system_settings("time_zone")
frappe.get_system_settings("apply_strict_user_permissions")
frappe.utils.now_datetime()
frappe.db.get_default("float_precision")
frappe.set_user(CLERK)
for _dt in ("M5 Order", "M5 Map Target", "M5 Rename Doc", "M5 Rename Link", "M5 Flow Doc"):
	frappe.has_permission(_dt)
frappe.get_roles()
frappe.set_user("Administrator")
frappe.get_roles()
'''

SETUP = {
	# ---- mapping (read cases) ------------------------------------------------------------------
	"map basic": 'O = order("mp-a")',
	"map field_no_map": 'O = order("mp-b")',
	"map condition": 'O = order("mp-c")',
	"map postprocess": 'O = order("mp-d")',
	"map validation fails": 'O = order("mp-e")',
	"map ignore child tables": 'O = order("mp-f")',
	"map add_if_empty no source rows": 'O = order("mp-g", items=[])',
	"map to existing target": 'O = order("mp-h")',
	"map to existing target json": 'O = order("mp-i")',
	"map reset_value": 'O = order("mp-j")',
	"map filter": 'O = order("mp-k")',
	"map cached": 'O = order("mp-l")',
	"map selected_children": 'O = order("mp-m")',
	"map as clerk denied": 'O = order("mp-n")',
	"map as clerk ignore_permissions": 'O = order("mp-o")',
	"map missing source": "None",
	"map_doc direct": 'O = order("mp-p")',
	"map_child_doc direct": 'O = order("mp-q")',
	"make_mapped_doc": 'O = order("mp-r")',
	"make_mapped_doc args and children": 'O = order("mp-s")',
	"make_mapped_doc not whitelisted": 'O = order("mp-t")',
	"map_docs": 'O = order("mp-u"); P = order("mp-v")',
	"map fetch fields": 'O = order("mp-w")',
	# ---- links ---------------------------------------------------------------------------------
	"get_link_fields": "frappe.flags.link_fields = None",
	"get_linked_docs": 'R = rdoc("ld-a"); L = rlink("ld-l", R.name); drop_link_maps()',
	"get_linked_docs Single": 'R = rdoc("ld-b"); rsettings(R.name); drop_link_maps()',
	"get_linked_docs limit": 'R = rdoc("ld-c"); L = rlink("ld-m", R.name, R.name); drop_link_maps()',
	"get_linked_docs none": 'R = rdoc("ld-d"); drop_link_maps()',
	"get_dynamic_linked_docs": 'R = rdoc("dl-a"); L = rlink("dl-l", R.name); drop_link_maps()',
	"get_dynamic_linked_docs Single": 'R = rdoc("dl-b"); rsettings(R.name); drop_link_maps()',
	"get_dynamic_linked_docs limit": 'R = rdoc("dl-c"); L = rlink("dl-m", R.name); drop_link_maps()',
	"check_if_doc_is_linked": 'R = rdoc("ck-a"); L = rlink("ck-l", R.name); drop_link_maps()',
	"check_if_doc_is_dynamically_linked": 'R = rdoc("ck-b"); frappe.get_doc({"doctype": "M5 Rename Link", "title": "ck-m", "ref_type": "M5 Rename Doc", "ref_name": R.name}).insert(); drop_link_maps()',
	"delete blocked by link": 'R = rdoc("dx-a"); L = rlink("dx-l", R.name); drop_link_maps()',
	"delete blocked by child link": 'R = rdoc("dx-b"); frappe.get_doc({"doctype": "M5 Rename Link", "title": "dx-m", "lines": [{"target": R.name}]}).insert(); drop_link_maps()',
	"delete blocked by dynamic link": 'R = rdoc("dx-c"); frappe.get_doc({"doctype": "M5 Rename Link", "title": "dx-n", "ref_type": "M5 Rename Doc", "ref_name": R.name}).insert(); drop_link_maps()',
	"delete blocked by Single": 'R = rdoc("dx-d"); rsettings(R.name); drop_link_maps()',
	# ---- fetch values, user settings, set_default ----------------------------------------------
	"get_fetch_values": 'O = order("fv-a")',
	# ---- workflow ------------------------------------------------------------------------------
	"get_transitions": 'F = flow("wf-a")',
	"get_transitions as clerk": 'F = flow("wf-b")',
	"get_transitions state not set": 'F = flow("wf-c")',
	"get_transitions new doc": "None",
}

_WF_KEYS = ["workflow", "document_cache::Workflow::M5 Flow"]
FORGET = {
	"get_workflow_name": _WF_KEYS,
	"get_workflow_name no workflow": _WF_KEYS,
	"get_transitions": _WF_KEYS,
	"get_transitions as clerk": _WF_KEYS,
	"get_user_settings cold": ["_user_settings"],
	"get_user_settings for_update": ["_user_settings"],
	"update_user_settings then get": ["_user_settings"],
	"sync_user_settings": ["_user_settings"],
	"update_user_settings for_update": ["_user_settings"],
	"map cached": ["document_cache::M5 Order::mp-l"],
}

CASES = [
	# ---- frappe.model.mapper -------------------------------------------------------------------
	("map basic", 'shown(get_mapped_doc("M5 Order", O.name, MAPS))', "run"),
	(
		"map field_no_map",
		'shown(get_mapped_doc("M5 Order", O.name, {"M5 Order": {"doctype": "M5 Map Target", "field_no_map": ["amount", "title"]},'
		' "M5 Order Item": {"doctype": "M5 Map Target Item", "field_no_map": ["qty"]}}))',
		"run",
	),
	(
		"map condition",
		'shown(get_mapped_doc("M5 Order", O.name, {"M5 Order": {"doctype": "M5 Map Target"},'
		' "M5 Order Item": {"doctype": "M5 Map Target Item", "condition": lambda d: d.qty > 0}}))',
		"run",
	),
	(
		"map postprocess",
		'def child_post(s, t, p): t.rate = s.qty * 10\n'
		'def post(s, t): t.memo = "post " + s.name; t.status = str(len(t.items))\n'
		'shown(get_mapped_doc("M5 Order", O.name, {"M5 Order": {"doctype": "M5 Map Target"},'
		' "M5 Order Item": {"doctype": "M5 Map Target Item", "postprocess": child_post}}, postprocess=post))',
		"run",
	),
	(
		"map validation fails",
		'get_mapped_doc("M5 Order", O.name, {"M5 Order": {"doctype": "M5 Map Target", "validation": {"amount": ["=", 99], "docstatus": ["=", 0]}}})',
		"run",
	),
	("map ignore child tables", 'shown(get_mapped_doc("M5 Order", O.name, MAPS, ignore_child_tables=True))', "run"),
	(
		"map add_if_empty no source rows",
		'shown(get_mapped_doc("M5 Order", O.name, {"M5 Order": {"doctype": "M5 Map Target"},'
		' "M5 Order Item": {"doctype": "M5 Map Target Item", "add_if_empty": True}}))',
		"run",
	),
	(
		"map to existing target",
		'T = frappe.new_doc("M5 Map Target"); T.memo = "kept"; T.append("items", {"item": "pre", "qty": 9});'
		' r = get_mapped_doc("M5 Order", O.name, MAPS, target_doc=T); [r is T, shown(r)]',
		"run",
	),
	(
		"map to existing target json",
		'shown(get_mapped_doc("M5 Order", O.name, MAPS, target_doc=json.dumps({"doctype": "M5 Map Target", "memo": "j", "items": [{"item": "pre"}]})))',
		"run",
	),
	(
		"map reset_value",
		'T = frappe.new_doc("M5 Map Target"); T.append("items", {"item": "pre", "qty": 9});'
		' shown(get_mapped_doc("M5 Order", O.name, {"M5 Order": {"doctype": "M5 Map Target"},'
		' "M5 Order Item": {"doctype": "M5 Map Target Item", "reset_value": True}}, target_doc=T))',
		"run",
	),
	(
		"map filter",
		'shown(get_mapped_doc("M5 Order", O.name, {"M5 Order": {"doctype": "M5 Map Target"},'
		' "M5 Order Item": {"doctype": "M5 Map Target Item", "filter": lambda d: d.item == "b"}}))',
		"run",
	),
	("map cached", 'shown(get_mapped_doc("M5 Order", O.name, MAPS, cached=True))', "run"),
	(
		"map selected_children",
		'frappe.flags.selected_children = {"items": [O.items[1].name]};'
		' r = shown(get_mapped_doc("M5 Order", O.name, MAPS)); frappe.flags.selected_children = None; r',
		"run",
	),
	("map as clerk denied", 'as_user(CLERK, lambda: get_mapped_doc("M5 Order", O.name, MAPS))', "run"),
	(
		"map as clerk ignore_permissions",
		'as_user(CLERK, lambda: shown(get_mapped_doc("M5 Order", O.name, MAPS, ignore_permissions=True)))',
		"run",
	),
	("map missing source", 'get_mapped_doc("M5 Order", "mp-none", MAPS)', "run"),
	(
		"map_doc direct",
		'T = frappe.new_doc("M5 Map Target"); map_doc(O, T, {"doctype": "M5 Map Target", "field_map": {"name": "m5_order"}}); T.as_dict()',
		"run",
	),
	(
		"map_child_doc direct",
		'T = frappe.new_doc("M5 Map Target"); c = map_child_doc(O.items[0], T, {"doctype": "M5 Map Target Item", "field_map": {"name": "source_row"}}, O);'
		' [c.as_dict(), len(T.items), T.items[0] is c]',
		"run",
	),
	("make_mapped_doc", 'shown(make_mapped_doc("qa_m5.mapping.make_map_target", O.name))', "run"),
	(
		"make_mapped_doc args and children",
		'r = shown(make_mapped_doc("qa_m5.mapping.make_map_target", O.name, json.dumps({"items": [O.items[0].name]}), json.dumps({"memo": "arg"})));'
		' frappe.flags.selected_children = None; frappe.flags.args = None; r',
		"run",
	),
	("make_mapped_doc not whitelisted", 'make_mapped_doc("qa_m5.mapping.make_map_target_unlisted", O.name)', "run"),
	(
		"map_docs",
		'r = map_docs("qa_m5.mapping.make_map_target", json.dumps([O.name, P.name]), None); frappe.flags.selected_children = None; shown(r)',
		"run",
	),
	(
		"map fetch fields",
		'shown(get_mapped_doc("M5 Order", O.name, {"M5 Order": {"doctype": "M5 Map Target", "field_map": {"name": "m5_order"}, "field_no_map": ["title"]}}, ignore_child_tables=True))',
		"run",
	),
	# ---- links ---------------------------------------------------------------------------------
	("get_link_fields", '[get_link_fields("M5 Rename Doc"), get_link_fields("M5 Order"), get_link_fields("M5 Rename Doc")]', "run"),
	("get_linked_docs", "[get_linked_docs(R), get_linked_docs(R, method='Cancel')]", "run"),
	("get_linked_docs Single", "get_linked_docs(R)", "run"),
	("get_linked_docs limit", "[get_linked_docs(R, limit=5), get_linked_docs(R, limit=1)]", "run"),
	("get_linked_docs none", "[get_linked_docs(R), get_dynamic_linked_docs(R)]", "run"),
	("get_dynamic_linked_docs", "[get_dynamic_linked_docs(R), get_dynamic_linked_docs(R, method='Cancel')]", "run"),
	("get_dynamic_linked_docs Single", "get_dynamic_linked_docs(R)", "run"),
	("get_dynamic_linked_docs limit", "[get_dynamic_linked_docs(R, limit=5), get_dynamic_linked_docs(R, limit=1)]", "run"),
	("check_if_doc_is_linked", "check_if_doc_is_linked(R)", "run"),
	("check_if_doc_is_dynamically_linked", "check_if_doc_is_dynamically_linked(R)", "run"),
	("delete blocked by link", 'frappe.delete_doc("M5 Rename Doc", R.name)', "run"),
	("delete blocked by child link", 'frappe.delete_doc("M5 Rename Doc", R.name)', "run"),
	("delete blocked by dynamic link", 'frappe.delete_doc("M5 Rename Doc", R.name)', "run"),
	("delete blocked by Single", 'frappe.delete_doc("M5 Rename Doc", R.name)', "run"),
	# ---- get_fetch_values, user settings, set_default ------------------------------------------
	(
		"get_fetch_values",
		'[get_fetch_values("M5 Map Target", "m5_order", O.name), get_fetch_values("M5 Map Target", "m5_order", None),'
		' get_fetch_values("M5 Map Target", "party", "Administrator"), get_fetch_values("M5 Map Target", "m5_order", "fv-none")]',
		"run",
	),
	("get_user_settings cold", '[get_user_settings("M5 Order"), get_user_settings("M5 Order")]', "run"),
	("get_user_settings for_update", '[get_user_settings("M5 Rename Doc", for_update=True), get_user_settings("M5 Rename Doc")]', "run"),
	(
		"update_user_settings then get",
		'update_user_settings("M5 Order", {"fields": ["title"], "order_by": "x"}); update_user_settings("M5 Order", {"page_length": 20});'
		' get_user_settings("M5 Order")',
		"run",
	),
	(
		"update_user_settings for_update",
		'update_user_settings("M5 Flow Doc", json.dumps({"fields": ["a"]}), for_update=True); get_user_settings("M5 Flow Doc")',
		"run",
	),
	(
		"sync_user_settings",
		'update_user_settings("M5 Order", {"fields": ["amount"]}); sync_user_settings();'
		' frappe.db.sql("select data from `__UserSettings` where doctype=%s and user=%s", ("M5 Order", "Administrator"))',
		"run",
	),
	(
		"set_default",
		'set_default(frappe._dict(doctype="Letter Head", name="lh-a", is_default=1, letter_head_name="lh-a"), "letter_head_name")',
		"run",
	),
	("set_default not default", 'set_default(frappe._dict(doctype="Letter Head", name="lh-b", is_default=0), "name")', "run"),
	# ---- workflow reads ------------------------------------------------------------------------
	("get_workflow_name", '[get_workflow_name("M5 Flow Doc"), get_workflow_name("M5 Flow Doc")]', "run"),
	("get_workflow_name no workflow", '[get_workflow_name("M5 Order"), get_workflow_name("M5 Order")]', "run"),
	("get_transitions", "[[t.action, t.next_state, t.allowed] for t in get_transitions(F)]", "run"),
	("get_transitions as clerk", "as_user(CLERK, lambda: get_transitions(F))", "run"),
	("get_transitions state not set", "F.workflow_state = None; get_transitions(F)", "run"),
	("get_transitions new doc", 'get_transitions(frappe.new_doc("M5 Flow Doc"))', "run"),
	# ---- frappe.publish_realtime --------------------------------------------------------------
	(
		"publish_realtime",
		'realtime(lambda: [frappe.publish_realtime("m5_event", {"a": 1}), frappe.publish_realtime("msgprint", "hi"),'
		' frappe.publish_realtime("list_update", {"doctype": "M5 Order", "name": "x"}),'
		' frappe.publish_realtime("docinfo_update", {"k": 1}, doctype="M5 Order", docname=5),'
		' frappe.publish_realtime(message={"p": 1}, task_id="t1"), frappe.publish_realtime("e", {}, doctype="M5 Order", docname="n"),'
		' frappe.publish_realtime("e", None, room="custom"), frappe.publish_realtime("e", {"u": 1}, user=CLERK)])',
		"run",
	),
	(
		"publish_realtime after_commit",
		'frappe.publish_realtime("m5_after", {"a": 1}, after_commit=True); frappe.publish_realtime("m5_after", {"a": 1}, after_commit=True);'
		' frappe.publish_realtime("m5_after", {"a": 2}, doctype="M5 Order", docname="d", after_commit=True);'
		' [list(frappe.local._realtime_log), realtime(lambda: None)]',
		"run",
	),
	# ---- frappe.model.sync ---------------------------------------------------------------------
	("get_doc_files", 'get_doc_files([], frappe.get_app_path("qa_m5", "qa_m5"))', "run"),
	("get_doc_files doctypes", 'get_doc_files(None, frappe.get_app_path("qa_m5", "qa_m5"), [("core", "doctype")])', "run"),
	("create_entity_file_map", 'sorted(create_entity_file_map(["Qa M5", "Nothing Here"])["Qa M5"].items())', "run"),
	# ---- workflow writes (LIFECYCLE) -----------------------------------------------------------
	("workflow insert", 'F = flow("ww-a"); [F.workflow_state, F.docstatus, actions(F.name)]', "run"),
	(
		"apply_workflow approve",
		'F = flow("ww-b"); d = apply_workflow(F.as_dict(), "M5 Approve");'
		' [d.workflow_state, d.docstatus, actions(F.name), comments(F.name)]',
		"run",
	),
	(
		"apply_workflow reject sets field",
		'F = flow("ww-c"); d = apply_workflow(F, "M5 Reject"); [d.workflow_state, d.memo, int(d.docstatus), actions(F.name), comments(F.name)]',
		"run",
	),
	(
		"apply_workflow reopen as clerk",
		'F = flow("ww-d"); apply_workflow(F, "M5 Reject"); d = as_user(CLERK, lambda: apply_workflow(F.name and frappe.get_doc("M5 Flow Doc", F.name), "M5 Reopen"));'
		' [d.workflow_state, actions(F.name)]',
		"run",
	),
	("apply_workflow not allowed role", 'F = flow("ww-e"); as_user(CLERK, lambda: apply_workflow(F, "M5 Approve"))', "run"),
	("apply_workflow invalid action", 'F = flow("ww-f"); apply_workflow(F, "M5 Cancel")', "run"),
	(
		"apply_workflow self approval",
		'F = as_user(CLERK, lambda: flow("ww-g")); apply_workflow(F, "M5 Reject"); as_user(CLERK, lambda: apply_workflow(frappe.get_doc("M5 Flow Doc", F.name), "M5 Reopen"))',
		"run",
	),
	(
		"apply_workflow cancel",
		'F = flow("ww-h"); apply_workflow(F, "M5 Approve"); d = apply_workflow(frappe.get_doc("M5 Flow Doc", F.name), "M5 Cancel");'
		' [d.workflow_state, d.docstatus, actions(F.name), comments(F.name)]',
		"run",
	),
	("workflow state jump on insert", 'flow("ww-i", workflow_state="M5 Approved")', "run"),
	(
		"workflow state jump on save",
		'F = flow("ww-j"); F.workflow_state = "M5 Cancelled"; F.save()',
		"run",
	),
	(
		"workflow cancel sets state",
		'F = flow("ww-k"); apply_workflow(F, "M5 Approve"); d = frappe.get_doc("M5 Flow Doc", F.name); d.cancel(); [d.workflow_state, d.docstatus]',
		"run",
	),
	("workflow invalid current state", 'F = flow("ww-l"); frappe.db.set_value("M5 Flow Doc", F.name, "workflow_state", "Pending"); d = frappe.get_doc("M5 Flow Doc", F.name); d.memo = "x"; d.save()', "run"),
	(
		"workflow trash clears actions",
		'F = flow("ww-m"); n = len(actions(F.name)); frappe.delete_doc("M5 Flow Doc", F.name); [n, actions(F.name)]',
		"run",
	),
	("add_comment", 'R = rdoc("cm-a"); c = R.add_comment("Comment", "<b>hi</b><form>x</form>"); [c.content, c.comment_email, comments(R.name)]', "run"),
	("add_comment default text", 'R = rdoc("cm-b"); c = R.add_comment("Info"); [c.content, comments(R.name)]', "run"),
	# ---- update_linked_doctypes, rename_field --------------------------------------------------
	(
		"update_linked_doctypes",
		'O = order("ul-a"); P = order("ul-b", party="Guest"); frappe.db.set_value("M5 Order", P.name, "amended_from", O.name, update_modified=False);'
		' update_linked_doctypes("M5 Order", O.name, "User", "Administrator");'
		' frappe.db.get_value("M5 Order", P.name, "party")',
		"run",
	),
	("rename_field copy", 'R = rdoc("rf-a"); rename_field("M5 Rename Doc", "title", "memo"); frappe.db.get_value("M5 Rename Doc", R.name, "memo")', "run"),
	("rename_field missing new", 'out(lambda: rename_field("M5 Rename Doc", "title", "no_such_field"))', "run"),
	("rename_field missing column", 'out(lambda: rename_field("M5 Rename Doc", "no_such_column", "memo"))', "run"),
	("rename_field table", 'R = rdoc("rf-b"); rename_field("M5 Rename Doc", "lines_old", "items", validate=False); frappe.db.get_value("M5 Rename Item", {"parent": R.name}, "parentfield")', "run"),
	# ---- rename (LIFECYCLE, last: each ends with a whole-site clear_cache) ---------------------
	("rename same name", 'R = rdoc("rn-a"); rename_doc("M5 Rename Doc", R.name, R.name)', "run"),
	("rename missing", 'rename_doc("M5 Rename Doc", "rn-none", "rn-x")', "run"),
	("rename to existing", 'R = rdoc("rn-b"); S = rdoc("rn-c"); rename_doc("M5 Rename Doc", R.name, S.name)', "run"),
	("rename merge missing target", 'R = rdoc("rn-d"); rename_doc("M5 Rename Doc", R.name, "rn-none", merge=True)', "run"),
	("rename Single", 'rename_doc("M5 Rename Settings", "M5 Rename Settings", "x")', "run"),
	("rename not allowed", 'O = order("rn-e"); rename_doc("M5 Order", O.name, "rn-e2")', "run"),
	("rename as clerk", 'R = rdoc("rn-f"); as_user(CLERK, lambda: rename_doc("M5 Rename Doc", R.name, "rn-f2"))', "run"),
	("rename bad name", 'R = rdoc("rn-g"); rename_doc("M5 Rename Doc", R.name, "rn<g>")', "run"),
	("rename New prefix", 'R = rdoc("rn-h"); rename_doc("M5 Rename Doc", R.name, "New M5 Rename Doc 1")', "run"),
	(
		"rename with links",
		'R = rdoc("rn-i"); L = rlink("rn-il", R.name, R.name); rsettings(R.name);'
		' r = captured(lambda: rename_doc("M5 Rename Doc", R.name, "rn-i2"));'
		' [r, frappe.db.get_value("M5 Rename Link", L.name, ["target", "other_target", "ref_name"]),'
		' frappe.get_all("M5 Rename Link Item", filters={"parent": L.name}, fields=["target", "ref_name"], order_by="idx"),'
		' frappe.db.get_single_value("M5 Rename Settings", "target"), frappe.db.get_single_value("M5 Rename Settings", "ref_name"),'
		' frappe.get_all("M5 Rename Item", filters={"parent": "rn-i2"}, pluck="item"), comments("rn-i2"), frappe.local.message_log]',
		"run",
	),
	(
		"rename merge",
		'R = rdoc("rn-j"); S = rdoc("rn-k"); L = rlink("rn-jl", R.name, S.name);'
		' r = captured(lambda: rename_doc("M5 Rename Doc", R.name, S.name, merge=True));'
		' [r, frappe.db.exists("M5 Rename Doc", R.name), frappe.db.get_value("M5 Rename Link", L.name, ["target", "other_target", "ref_name"]), comments(S.name)]',
		"run",
	),
	(
		"rename submitted force",
		'O = order("rn-l", submit=True); r = captured(lambda: rename_doc("M5 Order", O.name, "rn-l2", force=True));'
		' [r, frappe.db.get_value("M5 Order", "rn-l2", ["title", "docstatus"]), frappe.get_all("M5 Order Item", filters={"parent": "rn-l2"}, pluck="item", order_by="idx")]',
		"run",
	),
	(
		"rename series doc force",
		'D = frappe.get_doc({"doctype": "M5 Series Doc", "title": "rn-s", "items": [{"item": "a"}]}).insert();'
		' r = captured(lambda: rename_doc("M5 Series Doc", D.name, D.name + "-x", force=True, show_alert=False)); [r, frappe.local.message_log]',
		"run",
	),
	(
		"frappe.rename_doc",
		'R = rdoc("rn-m"); captured(lambda: frappe.rename_doc("M5 Rename Doc", R.name, "rn-m2", rebuild_search=False))',
		"run",
	),
	(
		"Document.rename",
		'R = rdoc("rn-n"); captured(lambda: R.rename("rn-n2")); [R.name, R.title, R.items[0].parent]',
		"run",
	),
	("Document.rename as clerk", 'R = rdoc("rn-o"); as_user(CLERK, lambda: frappe.get_doc("M5 Rename Doc", R.name).rename("rn-o2"))', "run"),
	(
		"rename with user settings",
		'R = rdoc("rn-p"); L = rlink("rn-pl", R.name); update_user_settings("M5 Rename Link", {"filters": [["M5 Rename Link", "target", "=", R.name]]});'
		' captured(lambda: rename_doc("M5 Rename Doc", R.name, "rn-p2")); get_user_settings("M5 Rename Link")',
		"run",
	),
	("bulk_rename empty", "bulk_rename('M5 Rename Doc', [])", "run"),
	("bulk_rename too many", "bulk_rename('M5 Rename Doc', [['a', 'b']] * 501)", "run"),
	(
		"bulk_rename failures",
		"captured(lambda: bulk_rename('M5 Rename Doc', [['bk-none', 'bk-x'], ['only-one'], ['', 'y']]))",
		"run",
	),
	(
		"bulk_rename success",
		'frappe.db.commit(); R = rdoc("bk-a"); frappe.db.commit(); r = captured(lambda: bulk_rename("M5 Rename Doc", [[R.name, "bk-b"], ["bk-c", "bk-d", "1"]]));'
		' frappe.db.delete("Comment", {"reference_name": "bk-b"}); frappe.db.delete("M5 Rename Item", {"parent": "bk-b"});'
		' frappe.db.delete("M5 Rename Doc", {"name": "bk-b"}); bk_clean(); r',
		"run",
	),
]

# QA's independent cases (tools/docs4b_qa_cases.py), each group after its anchor case.
import os as _os  # noqa: E402
import sys as _sys  # noqa: E402

_sys.path.insert(0, _os.path.dirname(_os.path.abspath(__file__)))
import docs4b_qa_cases as _qa  # noqa: E402

PRELUDE += _qa.PRELUDE
SETUP.update(_qa.SETUP)
# The bulk_rename success case commits: SETUP removes what a failed earlier run may have left, so
# the case can never pass on leftovers, and the case ends with the same cleanup.
SETUP["bulk_rename success"] = (
	"def bk_clean():\n"
	"\tfor n in ('bk-a', 'bk-b', 'bk-c', 'bk-d'):\n"
	"\t\tfrappe.db.delete('Comment', {'reference_name': n})\n"
	"\t\tfrappe.db.delete('M5 Rename Item', {'parent': n})\n"
	"\t\tfrappe.db.delete('M5 Rename Doc', {'name': n})\n"
	"\tfrappe.db.commit()\n"
	"bk_clean()\n"
)
FORGET.update(_qa.FORGET)
_spliced = []
for _case in CASES:
	_spliced.append(_case)
	_spliced.extend(_qa.AFTER.get(_case[0], ()))
assert len(_spliced) == len(CASES) + sum(len(g) for g in _qa.AFTER.values()), "a QA anchor is missing"
CASES = _spliced

# Run before each case's SETUP (tools/db_diff_worker.py): the request-level caches a case must not
# inherit from the one before (QA H2, H3): get_link_fields' frappe.flags.link_fields and the
# request's dynamic link map.
BEFORE_CASE = "frappe.flags.link_fields = None; frappe.local.dynamic_link_map = None"

# Rename syncs the cached user settings into the database (rename_doc.py:260-262): every rename
# case starts from an empty `_user_settings` hash on both sides.
for _label, _code, _ in CASES:
	if "rename" in _code and "rename_field" not in _code:
		FORGET.setdefault(_label, ["_user_settings"])

LIFECYCLE = ({
	label
	for label, code, _ in CASES
	if any(w in code for w in ("flow(", "apply_workflow(F", "rdoc(", "order(", "rename", "update_user_settings", "set_default", "sync_user_settings"))
} - set(SETUP) | {"apply_workflow not allowed role", "apply_workflow invalid action", "bulk_rename success"} | {
	# frappe.delete_doc is compared as a lifecycle step, as in batch 4a (docs_corpus.LIFECYCLE): its
	# reads before the link check are not the batch's.
	label for label, _, _ in CASES if label.startswith("delete blocked")
} | _qa.LIFECYCLE) - _qa.ALL_STATEMENTS


import os  # noqa: E402
import re  # noqa: E402
import sys  # noqa: E402

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from sql_normal import normalise as _normalise  # noqa: E402


def normalise(text):
	"""sql_normal.normalise, and the site's own host name (m5a or m5b) in links
	(get_link_to_form in LinkExistsError) as <site>."""
	text = _normalise(text).replace("m5a.localhost", "<site>").replace("m5b.localhost", "<site>")
	# A realtime room of a document named by hash (`doc:Comment/<hash>`, notify_update): the
	# hash is unquoted inside the room string, so sql_normal's quoted-hash rule does not see it.
	text = re.sub(r'(doc:[^/"\\]+/)[0-9a-v]{10}(?=["\\])', r"\1<hash>", text)
	# The delete feed's subject, "ToDo <hash>" (frappe:frappe/model/delete_doc.py:611), now that
	# the feed is built (BOT-03 batch 5b): "qa4b rename merge assignments" deletes a ToDo.
	return re.sub(r"'ToDo [0-9a-v]{10}'", "'ToDo <hash>'", text)


def keep(sql):
	"""A statement tools/m5-lifecycle compares: a write, a locking read or transaction control."""
	low = " ".join(sql.split()).lower()
	if low in ("commit", "rollback") or low.startswith(("savepoint", "release savepoint", "rollback to")):
		return True
	if low.startswith(("insert", "update", "delete", "replace")):
		return True
	return low.startswith("select") and re.search(r"\bfor update\b", low) is not None
