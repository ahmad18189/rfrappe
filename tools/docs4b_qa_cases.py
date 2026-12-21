"""QA's independent case list for BOT-03 batch 4b (internal/qa4b-cases.md in Rbench), in
tools/docs4b_corpus.py form. docs4b_corpus splices each group in after its anchor case (AFTER),
so read cases stay before the writes and the rename cases stay last (QA H9).

Labels start `qa4b `. Changes from QA's draft, each for a reason given at the case:
- Property Setters are inserted by SQL (the Property Setter controller is not what these cases
  test; RFrappe does not rebuild it) and the renamed Data field is M5 Rename Link.title, not
  M5 Map Target.memo (inserting M5 Map Target needs fetch_from on insert, batch 4a not built).
- seed_keys writes with a plain Redis client (protocol 5 pickles, as both sides write), so the
  seeding does not depend on either side's frappe.cache; the persistent key is deleted after.
- rq_lengths reads the bench's own queue names (`rq:queue:{bench_id}:{queue}`,
  frappe:frappe/utils/background_jobs.py generate_qname).
"""

PRELUDE = '''
import contextlib, io, pickle


def out(fn):
	"""fn's result (or its exception) and what it printed to stdout (QA H4)."""
	buf = io.StringIO()
	with contextlib.redirect_stdout(buf):
		try:
			r = fn()
		except Exception as e:
			r = ["raised", f"{type(e).__module__}.{type(e).__qualname__}", str(e)]
	return [r, buf.getvalue()]


def rraw():
	import redis
	return redis.Redis.from_url(frappe.conf.redis_cache)


def rstate(*keys, values=True):
	"""Raw state of site cache keys, read with a plain client: [key, type, has_ttl, value]."""
	r = rraw()
	res = []
	for k in keys:
		full = f"{frappe.conf.db_name}|{k}"
		t = r.type(full).decode()
		v = None
		if values and t == "hash":
			v = sorted((f.decode(), pickle.loads(x)) for f, x in r.hgetall(full).items())
		elif values and t == "string":
			try:
				v = pickle.loads(r.get(full))
			except Exception:
				v = "<unpicklable>"
		res.append([k, t, (r.ttl(full) > 0) if t != "none" else None, v])
	return res


def rttl(key):
	return rraw().ttl(f"{frappe.conf.db_name}|{key}")


def forget_hash(name):
	"""Drop a site hash in Redis and in this process's frappe.local.cache (QA H1)."""
	full = f"{frappe.conf.db_name}|{name}"
	frappe.local.cache.pop(full.encode(), None)
	frappe.local.cache.pop(full, None)
	rraw().unlink(full)


def rq_lengths():
	import redis
	q = redis.Redis.from_url(frappe.conf.redis_queue)
	bench = frappe.get_conf().get("bench_id")
	return {n: q.llen(f"rq:queue:{bench}:{n}") for n in ("default", "short", "long")}


def seed_keys():
	"""Keys the whole-site clear_cache must delete or keep (cache_manager.py:313-319)."""
	r = rraw()
	db = frappe.conf.db_name
	r.set(f"{db}|qa4b-probe", pickle.dumps(1, protocol=5))
	r.set(f"{db}|rate-limit-counter-qa4b", pickle.dumps(1, protocol=5))
	r.hset(f"{db}|_user_settings", "M5 Order::Administrator", pickle.dumps("{}", protocol=5))
	r.hset(f"{db}|workflow", "M5 Order", pickle.dumps("", protocol=5))


def fsub(title, **kw):
	d = {"doctype": "M5 Flow Sub", "title": title, "amount": 1, "memo": "m"}
	d.update(kw)
	return frappe.get_doc(d).insert()


def sub_link(title, submit=False, cancel=False, **kw):
	doc = frappe.get_doc({"doctype": "M5 Sub Link", "title": title, **kw}).insert()
	if submit:
		doc.submit()
	if cancel:
		doc.cancel()
	return doc


def calls(fn):
	"""fn's result and the hook and controller calls it made (qa_m5.trace.qa4b_event)."""
	frappe.flags.qa4b_calls = []
	try:
		return [fn(), frappe.flags.qa4b_calls]
	finally:
		# Popped, not set to None: frappe.flags lives as long as the worker.
		frappe.flags.pop("qa4b_calls", None)


def ps_link(doc_type, field_name, target, name):
	"""A Property Setter `options` = target on a field, by SQL (no controller)."""
	frappe.db.sql("insert into `tabProperty Setter` (name, doctype_or_field, doc_type, field_name, property, value, property_type)"
		" values (%s, 'DocField', %s, %s, 'options', %s, 'Text')", (name, doc_type, field_name, target))
'''

SETUP = {
	# ---- mapper ----------------------------------------------------------------------------
	"qa4b map add_if_empty prefilled": 'O = order("qm-a")',
	"qa4b map add_if_empty empty target": 'O = order("qm-b")',
	"qa4b map ignore forms": 'O = order("qm-c")',
	"qa4b map field_map list form": 'O = order("qm-d")',
	"qa4b map field_map beats field_no_map": 'O = order("qm-e")',
	"qa4b map empty source keeps value": 'O = order("qm-f")',
	"qa4b map zero copied": 'O = order("qm-g", amount=0)',
	"qa4b map call order": 'O = order("qm-h")',
	"qa4b map validation other operator": 'O = order("qm-i")',
	"qa4b map validation first failure": 'O = order("qm-j")',
	"qa4b map no child map": 'O = order("qm-k")',
	"qa4b map child not in target": 'O = order("qm-l")',
	"qa4b map fetch prefilled": 'O = order("qm-m")',
	"qa4b map fetch missing linked doc": 'O = order("qm-n")',
	"qa4b map target_doc dict": 'O = order("qm-o")',
	"qa4b map on_parent document": 'O = order("qm-p")',
	"qa4b map on_parent json": 'O = order("qm-q")',
	"qa4b map idx renumbered": 'O = order("qm-r")',
	"qa4b map_child_doc link autofill": 'O = order("qm-s")',
	"qa4b map link prefilled kept": 'O = order("qm-t")',
	"qa4b map condition None": 'O = order("qm-u")',
	"qa4b make_mapped_doc args leak": 'O = order("qm-v"); P = order("qm-w")',
	"qa4b map_docs with args": 'O = order("qm-x")',
	"qa4b map_docs target json": 'O = order("qm-y")',
	"qa4b map strict user permissions": 'O = order("qm-z")',
	# ---- link checks -----------------------------------------------------------------------
	"qa4b linked cancelled blocks delete": 'O = order("qd-a", submit=True); O.cancel(); P = order("qd-b", amended_from=O.name, submit=True); P.cancel(); drop_link_maps()',
	"qa4b linked self link": 'O = order("qd-c"); frappe.db.set_value("M5 Order", O.name, "amended_from", O.name, update_modified=False); drop_link_maps()',
	"qa4b linked Single any method": 'R = rdoc("qd-d"); rsettings(R.name); drop_link_maps()',
	"qa4b linked limit boundary": 'R = rdoc("qd-e"); L = rlink("qd-el", R.name, R.name); drop_link_maps()',
	"qa4b dynamic Single without docstatus row": 'R = rdoc("qd-f"); frappe.db.delete("Singles", {"doctype": "M5 Rename Settings"}); frappe.db.set_single_value("M5 Rename Settings", {"ref_type": "M5 Rename Doc", "ref_name": R.name}); frappe.db.delete("Singles", {"doctype": "M5 Rename Settings", "field": "docstatus"}); drop_link_maps()',
	"qa4b dynamic child row position": 'R = rdoc("qd-g"); frappe.get_doc({"doctype": "M5 Rename Link", "title": "qd-gl", "lines": [{"target": None}, {"ref_type": "M5 Rename Doc", "ref_name": R.name}]}).insert(); drop_link_maps()',
	"qa4b dynamic stale map": 'R = rdoc("qd-h"); drop_link_maps(); frappe.db.sql("insert into `tabM5 Rename Link` (name, title, ref_type, ref_name) values (%s,%s,%s,%s)", ("qd-hl", "qd-hl", "M5 Rename Doc", R.name)); frappe.local.dynamic_link_map = None',
	"qa4b dynamic map ttl": 'R = rdoc("qd-i")\nfor k in LINK_KEYS:\n    frappe.local.cache.pop(f"{frappe.conf.db_name}|{k}".encode(), None); rraw().unlink(f"{frappe.conf.db_name}|{k}")\nfrappe.local.dynamic_link_map = None',
	"qa4b linked other method": 'R = rdoc("qd-j"); L = rlink("qd-jl", R.name); drop_link_maps()',
	"qa4b delete blocked by cancelled amendment": 'O = order("qd-o", submit=True); O.cancel(); P = order("qd-p", amended_from=O.name, submit=True); P.cancel(); drop_link_maps()',
	"qa4b delete dynamic Single TypeError": 'R = rdoc("qd-q"); frappe.db.delete("Singles", {"doctype": "M5 Rename Settings"}); frappe.db.set_single_value("M5 Rename Settings", {"ref_type": "M5 Rename Doc", "ref_name": R.name}); frappe.db.delete("Singles", {"doctype": "M5 Rename Settings", "field": "docstatus"}); drop_link_maps()',
	# ---- fetch values ----------------------------------------------------------------------
	"qa4b get_fetch_values falsy and dict": 'O = order("qf-a")',
	"qa4b get_fetch_values result type": 'O = order("qf-b")',
	# ---- user settings ---------------------------------------------------------------------
	"qa4b get_user_settings raw then normalised": 'frappe.db.sql("delete from `__UserSettings` where doctype=%s", ("M5 Map Target",)); frappe.db.sql("insert into `__UserSettings` (`user`, doctype, data) values (%s,%s,%s)", ("Administrator", "M5 Map Target", \'{"a":1,  "b":[1,2]}\'))',
	"qa4b get_user_settings empty data": 'frappe.db.sql("delete from `__UserSettings` where doctype=%s", ("M5 Rename Item",)); frappe.db.sql("insert into `__UserSettings` (`user`, doctype, data) values (%s,%s,%s)", ("Administrator", "M5 Rename Item", ""))',
	"qa4b update_user_settings corrupt": 'frappe.db.sql("delete from `__UserSettings` where doctype=%s", ("M5 Note",)); frappe.db.sql("insert into `__UserSettings` (`user`, doctype, data) values (%s,%s,%s)", ("Administrator", "M5 Note", \'"x"\'))',
}

FORGET = {
	"qa4b get_user_settings raw then normalised": ["_user_settings"],
	"qa4b get_user_settings empty data": ["_user_settings"],
	"qa4b update_user_settings corrupt": ["_user_settings"],
	"qa4b user_settings save and get": ["_user_settings"],
	"qa4b get_workflow_name stale after raw deactivate": ["workflow", "document_cache::Workflow::M5 Flow"],
	"qa4b get_workflow_name hash state": ["workflow"],
}

MAPPER = [
	("qa4b map add_if_empty prefilled",
	 'T = frappe.new_doc("M5 Map Target"); T.append("items", {"item": "pre"});'
	 ' shown(get_mapped_doc("M5 Order", O.name, {"M5 Order": {"doctype": "M5 Map Target"},'
	 ' "M5 Order Item": {"doctype": "M5 Map Target Item", "add_if_empty": True}}, target_doc=T))', "run"),
	("qa4b map add_if_empty empty target",
	 'shown(get_mapped_doc("M5 Order", O.name, {"M5 Order": {"doctype": "M5 Map Target"},'
	 ' "M5 Order Item": {"doctype": "M5 Map Target Item", "add_if_empty": True}}))', "run"),
	("qa4b map ignore forms",
	 '[len(get_mapped_doc("M5 Order", O.name, {"M5 Order": {"doctype": "M5 Map Target"}, "M5 Order Item": {"doctype": "M5 Map Target Item", "ignore": i}}).items) for i in (True, 0, None, "")]', "run"),
	("qa4b map field_map list form",
	 'shown(get_mapped_doc("M5 Order", O.name, {"M5 Order": {"doctype": "M5 Map Target", "field_map": [["name", "m5_order"], ("amount", "status")]},'
	 ' "M5 Order Item": {"doctype": "M5 Map Target Item", "field_map": [("parent", "m5_order"), ["idx", "rate"]]}}))', "run"),
	("qa4b map field_map beats field_no_map",
	 'shown(get_mapped_doc("M5 Order", O.name, {"M5 Order": {"doctype": "M5 Map Target", "field_no_map": ["title", "amount"], "field_map": {"title": "title", "name": "memo"}}}, ignore_child_tables=True))', "run"),
	("qa4b map empty source keeps value",
	 'shown(get_mapped_doc("M5 Order", O.name, {"M5 Order": {"doctype": "M5 Map Target", "field_map": {"amended_from": "title", "party": "memo"}}}, ignore_child_tables=True))', "run"),
	("qa4b map zero copied",
	 'T = frappe.new_doc("M5 Map Target"); T.amount = 7; shown(get_mapped_doc("M5 Order", O.name, MAPS, target_doc=T))', "run"),
	("qa4b map call order",
	 'seen = []\n'
	 'def pp(s, t, p): seen.append(["parent table_map", s.doctype, p])\n'
	 'def cp(s, t, p): seen.append(["child", s.item, p.name])\n'
	 'def top(s, t): seen.append(["top", len(t.items)])\n'
	 'r = get_mapped_doc("M5 Order", O.name, {"M5 Order": {"doctype": "M5 Map Target", "postprocess": pp},'
	 ' "M5 Order Item": {"doctype": "M5 Map Target Item", "postprocess": cp}}, postprocess=top); [seen, r.get("__onload")]', "run"),
	("qa4b map validation other operator",
	 'shown(get_mapped_doc("M5 Order", O.name, {"M5 Order": {"doctype": "M5 Map Target", "validation": {"docstatus": ["!=", 0], "amount": [">", 99]}}}, ignore_child_tables=True))', "run"),
	("qa4b map validation first failure",
	 'get_mapped_doc("M5 Order", O.name, {"M5 Order": {"doctype": "M5 Map Target", "validation": {"title": ["=", "zz"], "amount": ["=", 99]}}})', "run"),
	("qa4b map no child map", 'shown(get_mapped_doc("M5 Order", O.name, {"M5 Order": {"doctype": "M5 Map Target"}}))', "run"),
	("qa4b map child not in target",
	 'get_mapped_doc("M5 Order", O.name, {"M5 Order": {"doctype": "M5 Map Target"}, "M5 Order Item": {"doctype": "M5 Rename Item"}})', "run"),
	("qa4b map fetch prefilled",
	 'T = frappe.new_doc("M5 Map Target"); T.order_title = "keep"; T.order_amount = "1";'
	 ' shown(get_mapped_doc("M5 Order", O.name, MAPS, target_doc=T, ignore_child_tables=True))', "run"),
	("qa4b map fetch missing linked doc",
	 'shown(get_mapped_doc("M5 Order", O.name, {"M5 Order": {"doctype": "M5 Map Target", "field_map": {"party": "m5_order"}}}, ignore_child_tables=True))', "run"),
	("qa4b map target_doc dict", 'get_mapped_doc("M5 Order", O.name, MAPS, target_doc={"doctype": "M5 Map Target"})', "run"),
	("qa4b map on_parent document",
	 'P0 = frappe.new_doc("M5 Map Target"); P0.memo = "parent";'
	 ' r = get_mapped_doc("M5 Order", O.name, {"M5 Order": {"doctype": "M5 Map Target Item", "on_parent": P0, "field_map": {"name": "source_row"}}}, ignore_child_tables=True);'
	 ' [r is P0, shown(r)]', "run"),
	("qa4b map on_parent json",
	 'shown(get_mapped_doc("M5 Order", O.name, {"M5 Order": {"doctype": "M5 Map Target Item", "on_parent": json.dumps({"doctype": "M5 Map Target", "memo": "j"})}}, ignore_child_tables=True))', "run"),
	("qa4b map idx renumbered",
	 'r = get_mapped_doc("M5 Order", O.name, {"M5 Order": {"doctype": "M5 Map Target"}, "M5 Order Item": {"doctype": "M5 Map Target Item", "condition": lambda d: d.item != "a"}});'
	 ' [[c.idx, c.item] for c in r.items]', "run"),
	("qa4b map_child_doc link autofill",
	 'T = frappe.new_doc("M5 Map Target"); a = map_child_doc(O.items[0], T, {"doctype": "M5 Map Target Item"});'
	 ' b = map_child_doc(O.items[1], T, {"doctype": "M5 Map Target Item"}, O); [a.m5_order, b.m5_order, [c.idx for c in T.items]]', "run"),
	("qa4b map link prefilled kept",
	 'T = frappe.new_doc("M5 Map Target"); T.m5_order = "other"; shown(get_mapped_doc("M5 Order", O.name, {"M5 Order": {"doctype": "M5 Map Target"}}, target_doc=T, ignore_child_tables=True))', "run"),
	("qa4b map condition None",
	 'get_mapped_doc("M5 Order", O.name, {"M5 Order": {"doctype": "M5 Map Target"}, "M5 Order Item": {"doctype": "M5 Map Target Item", "condition": None}})', "run"),
	("qa4b make_mapped_doc args leak",
	 'a = make_mapped_doc("qa_m5.mapping.make_map_target", O.name, None, json.dumps({"memo": "first"}));'
	 ' b = make_mapped_doc("qa_m5.mapping.make_map_target", P.name); r = [a.memo, b.memo, frappe.flags.args];'
	 ' frappe.flags.args = None; frappe.flags.selected_children = None; r', "run"),
	("qa4b map_docs with args",
	 'map_docs("qa_m5.mapping.make_map_target", json.dumps([O.name]), None, json.dumps({"memo": "x"}))', "run"),
	("qa4b map_docs target json",
	 'T = frappe.new_doc("M5 Map Target"); T.memo = "t"; shown(map_docs("qa_m5.mapping.make_map_target", json.dumps([O.name]), T.as_json()))', "run"),
	("qa4b map strict user permissions",
	 'frappe.db.set_single_value("System Settings", "apply_strict_user_permissions", 1); frappe.clear_document_cache("System Settings");'
	 ' seen = []\n'
	 'def top(s, t): seen.append("postprocess ran")\n'
	 'try:\n    as_user(CLERK, lambda: get_mapped_doc("M5 Order", O.name, MAPS, postprocess=top))\n'
	 'except Exception as e:\n    seen.append(type(e).__name__)\n'
	 'frappe.db.set_single_value("System Settings", "apply_strict_user_permissions", 0); frappe.clear_document_cache("System Settings"); seen', "run"),
]

LINK_READS = [
	("qa4b linked cancelled blocks delete", '[get_linked_docs(O), get_linked_docs(O, method="Cancel")]', "run"),
	("qa4b linked self link", 'get_linked_docs(O)', "run"),
	("qa4b linked Single any method", '[get_linked_docs(R, method="Cancel"), get_linked_docs(R, method="Other")]', "run"),
	("qa4b linked limit boundary",
	 'res = []\nfor n in (3, 2):\n    try:\n        res.append(get_linked_docs(R, limit=n))\n    except LinkedDocumentsOverflow as e:\n        res.append(["overflow", n])\nres', "run"),
	("qa4b linked other method", '[get_linked_docs(R, method="Other"), get_dynamic_linked_docs(R, method="Other")]', "run"),
	("qa4b dynamic Single without docstatus row", 'get_dynamic_linked_docs(R)', "run"),
	("qa4b dynamic child row position", 'check_if_doc_is_dynamically_linked(R)', "run"),
	("qa4b dynamic stale map", '[get_dynamic_linked_docs(R), frappe.db.get_value("M5 Rename Link", "qd-hl", "ref_name")]', "run"),
	("qa4b dynamic map ttl", 'get_dynamic_link_map(); [[k, 43000 < rttl(k) <= 43200] for k in LINK_KEYS]', "run"),
	("qa4b crm linked docs shape",
	 'R = rdoc("qd-n"); L = rlink("qd-nl", R.name, R.name); drop_link_maps(); a = get_linked_docs(R); a.extend(get_dynamic_linked_docs(R)); [a, list({d["reference_docname"]: d for d in a}.values())]', "run"),
]

DELETES = [
	("qa4b delete blocked by cancelled amendment", 'frappe.delete_doc("M5 Order", O.name)', "run"),
	("qa4b delete dynamic Single TypeError", 'frappe.delete_doc("M5 Rename Doc", R.name)', "run"),
	("qa4b delete force skips links",
	 'R = rdoc("qd-k"); L = rlink("qd-kl", R.name); drop_link_maps(); c = captured(lambda: frappe.delete_doc("M5 Rename Doc", R.name, force=1));'
	 ' [c, frappe.db.exists("Deleted Document", {"deleted_name": R.name})]', "run"),
	("qa4b delete submitted", 'O = order("qd-l", submit=True); frappe.delete_doc("M5 Order", O.name)', "run"),
	("qa4b delete as clerk", 'R = rdoc("qd-m"); as_user(CLERK, lambda: frappe.delete_doc("M5 Rename Doc", R.name))', "run"),
]

UTILS = [
	("qa4b get_fetch_values falsy and dict", '[get_fetch_values("M5 Map Target", "m5_order", 0), get_fetch_values("M5 Map Target", "m5_order", {"title": O.title}),'
	 ' get_fetch_values("M5 Map Target", "m5_order", O.name.upper()), get_fetch_values("M5 Map Target", "memo", "x")]', "run"),
	("qa4b get_fetch_values result type", 'r = get_fetch_values("M5 Map Target", "m5_order", O.name); [type(r).__name__, list(r)]', "run"),
	("qa4b set_default key None", 'set_default(frappe._dict(doctype="Letter Head", name="lh-c", is_default=1, letter_head_name=None), "letter_head_name")', "run"),
	("qa4b set_default AttributeError text", 'set_default(frappe._dict(doctype="Letter Head", name="lh-d", is_default=0), "name")', "run"),
]

USER_SETTINGS = [
	("qa4b get_user_settings raw then normalised", '[get_user_settings("M5 Map Target"), get_user_settings("M5 Map Target"), rstate("_user_settings")]', "run"),
	("qa4b get_user_settings empty data", '[get_user_settings("M5 Rename Item"), get_user_settings("M5 Rename Item")]', "run"),
	("qa4b update_user_settings corrupt", 'update_user_settings("M5 Note", {"a": 1}); get_user_settings("M5 Note")', "run"),
	("qa4b user_settings save and get",
	 'import frappe.model.utils.user_settings as us; r = [us.save("M5 Order", json.dumps({"page_length": 50})), us.save("M5 Order", ""), us.get("M5 Order")];'
	 ' forget_hash("_user_settings"); r', "run"),  # the hash outlives the rollback
]

WORKFLOW_READS = [
	("qa4b get_workflow_name stale after raw deactivate",
	 'a = get_workflow_name("M5 Flow Doc"); frappe.db.set_value("Workflow", "M5 Flow", "is_active", 0, update_modified=False);'
	 ' b = get_workflow_name("M5 Flow Doc"); forget_hash("workflow"); c = get_workflow_name("M5 Flow Doc"); forget_hash("workflow"); [a, b, c, rstate("workflow")]', "run"),
	("qa4b get_workflow_name hash state",
	 'forget_hash("workflow"); r = [get_workflow_name("M5 Order"), get_workflow_name("M5 Order")]; [r, rstate("workflow")]', "run"),
	("qa4b get_transitions dict input",
	 'F = flow("qw-d"); [t.action for t in get_transitions({"doctype": "M5 Flow Doc", "name": F.name})]', "run"),
	("qa4b get_transitions raise_exception",
	 'F = flow("qw-e"); frappe.db.set_value("M5 Flow Doc", F.name, "workflow_state", None, update_modified=False); get_transitions(frappe.get_doc("M5 Flow Doc", F.name), raise_exception=True)', "run"),
]

WORKFLOW_WRITES = [
	("qa4b apply_workflow dict values discarded",
	 'F = flow("qw-a"); d = F.as_dict(); d["memo"] = "client"; r = apply_workflow(d, "M5 Approve"); [r.memo, r.workflow_state, int(r.docstatus)]', "run"),
	("qa4b apply_workflow json string",
	 'F = flow("qw-b"); r = apply_workflow(json.dumps({"doctype": "M5 Flow Doc", "name": F.name}), "M5 Reject"); [r.workflow_state, r.memo]', "run"),
	("qa4b apply_workflow mutates caller doc",
	 'F = flow("qw-c"); F.memo = "local"; r = apply_workflow(F, "M5 Reject"); [r is F, F.memo, F.workflow_state]', "run"),
	("qa4b apply_workflow as Guest", 'F = flow("qw-f"); as_user("Guest", lambda: apply_workflow({"doctype": "M5 Flow Doc", "name": F.name}, "M5 Approve"))', "run"),
	("qa4b apply_workflow returns same object for Administrator",
	 'F = flow("qw-g"); d = frappe.get_doc("M5 Flow Doc", F.name); [apply_workflow(d, "M5 Reject") is d]', "run"),
]

SYNC = [
	("qa4b get_doc_files empty list not mutated",
	 'p = frappe.get_app_path("qa_m5", "qa_m5"); f = []; r = get_doc_files(f, p); [f, r is f, len(r)]', "run"),
	("qa4b get_doc_files list mutated and deduped",
	 'p = frappe.get_app_path("qa_m5", "qa_m5"); first = get_doc_files([], p)[0]; f = [first]; r = get_doc_files(f, p); [r is f, r.count(first), len(r)]', "run"),
	("qa4b get_doc_files doctypes skips extras",
	 'p = frappe.get_app_path("frappe", "desk"); [len(get_doc_files([], p)), len(get_doc_files([], p, [("desk", "workspace")]))]', "run"),
	("qa4b create_entity_file_map frappe entities",
	 'm = create_entity_file_map(["Workspace", "Dashboard", "Number Card"]); {k: sorted(v.items()) for k, v in m.items()}', "run"),
	("qa4b create_entity_file_map unknown entity", 'create_entity_file_map(["No Such Entity"])', "run"),
]

LINK_FIELDS = [
	# QA's draft inserted the Property Setter through its controller; by SQL here (module doc).
	("qa4b get_link_fields request cache",
	 'frappe.flags.link_fields = None; a = get_link_fields("M5 Rename Doc"); ps_link("M5 Rename Link", "title", "M5 Rename Doc", "qa4bps1");'
	 ' b = get_link_fields("M5 Rename Doc"); frappe.flags.link_fields = None; c = get_link_fields("M5 Rename Doc"); frappe.flags.link_fields = None; [a == b, c]', "run"),
	("qa4b get_link_fields property setter on missing doctype",
	 'frappe.flags.link_fields = None; frappe.db.sql("insert into `tabProperty Setter` (name, doc_type, field_name, property, value) values (%s,%s,%s,%s,%s)", ("qa4bps", "No Such DocType", "x", "options", "M5 Rename Doc"));'
	 ' r = get_link_fields("M5 Rename Doc"); frappe.flags.link_fields = None; r', "run"),
	("qa4b update_link_field_values direct",
	 'R = rdoc("ql-a"); L = rlink("ql-l", R.name); rsettings(R.name); frappe.flags.link_fields = None;'
	 ' update_link_field_values(get_link_fields("M5 Rename Doc"), R.name, "zz", "M5 Rename Doc"); frappe.flags.link_fields = None;'
	 ' [frappe.db.get_value("M5 Rename Link", L.name, ["target", "other_target"]), frappe.db.get_single_value("M5 Rename Settings", "target")]', "run"),
	("qa4b update_link_field_values DocType mutates list",
	 'fl = [frappe._dict(parent="M5 Rename Link", fieldname="title", issingle=0)];'
	 ' update_link_field_values(fl, "M5 Rename Link", "M5 Rename Link2", "DocType"); fl', "run"),
	("qa4b update_linked_doctypes NULL untouched",
	 'O = order("ql-b"); P = order("ql-c", party=None); Q = order("ql-d", party="Guest");'
	 ' frappe.db.set_value("M5 Order", P.name, "amended_from", O.name, update_modified=False); frappe.db.set_value("M5 Order", Q.name, "amended_from", O.name, update_modified=False);'
	 ' update_linked_doctypes("M5 Order", O.name, "User", "Administrator"); [frappe.db.get_value("M5 Order", n, "party") for n in (P.name, Q.name)]', "run"),
	("qa4b update_linked_doctypes ignore_doctypes",
	 'O = order("ql-e"); P = order("ql-f", party="Guest"); frappe.db.set_value("M5 Order", P.name, "amended_from", O.name, update_modified=False);'
	 ' update_linked_doctypes("M5 Order", O.name, "User", "Administrator", ["M5 Order"]); frappe.db.get_value("M5 Order", P.name, "party")', "run"),
]

RENAME_FIELD = [
	("qa4b rename_field stdout",
	 '[out(lambda: rename_field("M5 Rename Doc", "title", "no_such_field")), out(lambda: rename_field("M5 Rename Doc", "no_such_column", "memo"))]', "run"),
	("qa4b rename_field validate False missing", 'rename_field("M5 Rename Doc", "title", "no_such_field", validate=False)', "run"),
	("qa4b rename_field table all parents",
	 'R = rdoc("qr-a"); frappe.db.sql("insert into `tabM5 Rename Item` (name, parent, parenttype, parentfield, item) values (%s,%s,%s,%s,%s)", ("qr-x1", "zz", "Other Parent", "lines_old", "o"));'
	 ' frappe.db.sql("update `tabM5 Rename Item` set parentfield=%s where parent=%s", ("lines_old", R.name)); rename_field("M5 Rename Doc", "lines_old", "items", validate=False);'
	 ' frappe.db.sql("select name, parentfield from `tabM5 Rename Item` where name=%s or parent=%s order by name", ("qr-x1", R.name))', "run"),
	("qa4b rename_field report json rewritten",
	 'frappe.db.sql("insert into tabReport (name, report_name, ref_doctype, report_type, is_standard, json) values (%s,%s,%s,%s,%s,%s)",'
	 ' ("qa4b rep", "qa4b rep", "M5 Rename Doc", "Report Builder", "No", json.dumps({"filters": [["M5 Rename Doc", "memo", "=", "x"]], "columns": [["memo", "M5 Rename Doc"], ["title", "M5 Rename Doc"]],'
	 ' "sort_by": "M5 Rename Doc.memo", "sort_order": "desc", "add_totals_row": 1, "page_length": 20})));'
	 ' rename_field("M5 Rename Doc", "memo", "title"); json.loads(frappe.db.get_value("Report", "qa4b rep", "json"))', "run"),
	("qa4b rename_field list settings and property setter",
	 'frappe.db.sql("insert into tabDefaultValue (name, parent, defkey, defvalue) values (%s,%s,%s,%s)", ("qa4bdv", "Administrator", "_list_settings:M5 Rename Doc", json.dumps([["memo", "M5 Rename Doc"], ["title", "M5 Rename Doc"]])));'
	 ' frappe.db.sql("insert into `tabProperty Setter` (name, doc_type, field_name, property, value) values (%s,%s,%s,%s,%s)", ("qa4bps2", "M5 Rename Doc", "memo", "bold", "1"));'
	 ' rename_field("M5 Rename Doc", "memo", "title");'
	 ' [frappe.db.get_value("DefaultValue", "qa4bdv", "defvalue"), frappe.db.get_value("Property Setter", "qa4bps2", "field_name")]', "run"),
	("qa4b rename_field user settings then sync wipes",
	 'forget_hash("_user_settings"); update_user_settings("M5 Rename Doc", {"List": {"filters": [["M5 Rename Doc", "memo", "=", "x"]]}});'
	 ' rename_field("M5 Rename Doc", "memo", "title"); a = rstate("_user_settings");'
	 ' b = frappe.db.sql("select data from `__UserSettings` where doctype=%s and user=%s", ("M5 Rename Doc", "Administrator"));'
	 ' sync_user_settings(); c = frappe.db.sql("select data from `__UserSettings` where doctype=%s and user=%s", ("M5 Rename Doc", "Administrator")); [a, b, c]', "run"),
	("qa4b rename_field Single",
	 'frappe.db.sql("insert into tabSingles (doctype, field, value) values (%s,%s,%s)", ("M5 Rename Settings", "old_target", "v")); rename_field("M5 Rename Settings", "old_target", "target");'
	 ' frappe.db.sql("select field, value from tabSingles where doctype=%s and field in (%s,%s) order by field", ("M5 Rename Settings", "old_target", "target"))', "run"),
]

RENAMES = [
	("qa4b rename case only",
	 'R = rdoc("rq-a"); r = captured(lambda: rename_doc("M5 Rename Doc", R.name, "RQ-A")); [r, frappe.db.get_value("M5 Rename Doc", "RQ-A", ["name", "title"])]', "run"),
	("qa4b rename leading space onto existing",
	 'R = rdoc("rq-b"); S = rdoc("rq-c"); captured(lambda: rename_doc("M5 Rename Doc", R.name, " " + S.name))', "run"),
	("qa4b rename trailing space stripped",
	 'R = rdoc("rq-d"); captured(lambda: rename_doc("M5 Rename Doc", R.name, "rq-d2 "))', "run"),
	("qa4b rename ignore_if_exists",
	 'R = rdoc("rq-e"); S = rdoc("rq-f"); captured(lambda: rename_doc("M5 Rename Doc", R.name, S.name, ignore_if_exists=True))', "run"),
	("qa4b rename ignore_permissions bypasses allow_rename",
	 'O = order("rq-g"); captured(lambda: rename_doc("M5 Order", O.name, "rq-g2", ignore_permissions=True, show_alert=False))', "run"),
	("qa4b frappe.rename_doc ignore_permissions", 'R = rdoc("rq-h"); frappe.rename_doc("M5 Rename Doc", R.name, "rq-h2", ignore_permissions=True)', "run"),
	("qa4b Document.rename validate_rename ignored",
	 'R = rdoc("rq-i"); S = rdoc("rq-j"); R.rename(S.name, validate_rename=False)', "run"),
	("qa4b rename validate False",
	 'R = rdoc("rq-k"); r = captured(lambda: rename_doc("M5 Rename Doc", R.name, "rq-k2", validate=False)); [r, frappe.db.exists("M5 Rename Doc", "rq-k2")]', "run"),
	("qa4b rename argument forms",
	 'R = rdoc("rq-l"); res = []\n'
	 'for kw in ({"doctype": "M5 Rename Doc", "old": R.name}, {"doc": R}, {"doctype": "M5 Rename Doc", "old": R.name, "new": ""}):\n'
	 '    try:\n        res.append(rename_doc(**kw))\n    except Exception as e:\n        res.append([type(e).__name__, str(e)])\n'
	 'res.append(captured(lambda: rename_doc(doc=R, new="rq-l2", show_alert=False))); res', "run"),
	("qa4b rename name equals doctype",
	 'R = rdoc("rq-m"); rename_doc("M5 Rename Doc", R.name, "M5 Rename Doc")', "run"),
	("qa4b rename merge children and Deleted Document",
	 'R = rdoc("rq-n", items=[{"item": "r1"}, {"item": "r2"}]); S = rdoc("rq-o", items=[{"item": "s1"}]);'
	 ' r = captured(lambda: rename_doc("M5 Rename Doc", R.name, S.name, merge=True));'
	 ' [r, frappe.get_all("M5 Rename Item", filters={"parenttype": "M5 Rename Doc", "parent": ["in", [R.name, S.name]]}, fields=["parent", "item"], order_by="parent, idx"),'
	 ' frappe.db.get_value("Deleted Document", {"deleted_doctype": "M5 Rename Doc", "deleted_name": R.name}, ["deleted_name", "restored"]), comments(S.name)]', "run"),
	("qa4b rename merge assignments",
	 'R = rdoc("rq-p"); S = rdoc("rq-q");'
	 ' frappe.db.set_value("M5 Rename Doc", R.name, "_assign", json.dumps(["Administrator", CLERK]), update_modified=False);'
	 ' frappe.db.set_value("M5 Rename Doc", S.name, "_assign", json.dumps([CLERK]), update_modified=False);'
	 ' frappe.get_doc({"doctype": "ToDo", "allocated_to": CLERK, "description": "t", "reference_type": "M5 Rename Doc", "reference_name": R.name}).insert(ignore_permissions=True);'
	 ' frappe.db.set_value("ToDo", {"reference_name": R.name}, "owner", CLERK, update_modified=False);'
	 ' captured(lambda: rename_doc("M5 Rename Doc", R.name, S.name, merge=True));'
	 ' [sorted(json.loads(frappe.db.get_value("M5 Rename Doc", S.name, "_assign"))), frappe.db.count("ToDo", {"reference_name": R.name})]', "run"),
	("qa4b rename realtime and alert",
	 'R = rdoc("rq-r"); captured(lambda: rename_doc("M5 Rename Doc", R.name, "rq-r2")); [list(frappe.local._realtime_log), frappe.local.message_log]', "run"),
	# QA's draft renamed M5 Map Target.memo (insert needs fetch_from, not built); M5 Rename Link.title here.
	("qa4b rename property setter link",
	 'frappe.flags.link_fields = None; R = rdoc("rq-s"); ps_link("M5 Rename Link", "title", "M5 Rename Doc", "qa4bps3");'
	 ' frappe.db.sql("insert into `tabM5 Rename Link` (name, title) values (%s, %s)", ("rq-sl", R.name)); frappe.flags.link_fields = None;'
	 ' captured(lambda: rename_doc("M5 Rename Doc", R.name, "rq-s2")); frappe.flags.link_fields = None; frappe.db.get_value("M5 Rename Link", "rq-sl", "title")', "run"),
	# QA's draft stored the password with set_encrypted_password (not built in RFrappe); the __Auth
	# row is inserted by SQL here, with a placeholder that is not a secret: rename only moves it.
	# The Version row is inserted by SQL too (the Version controller is not built in RFrappe).
	("qa4b rename File Version and password",
	 'R = rdoc("rq-t"); frappe.db.sql("insert into tabFile (name, file_name, file_url, attached_to_doctype, attached_to_name) values (%s, %s, %s, %s, %s)", ("qa4bfile1", "x.txt", "/files/x.txt", "M5 Rename Doc", R.name))\n'
	 'frappe.db.sql("insert into tabVersion (name, ref_doctype, docname, data) values (%s, %s, %s, %s)", ("qa4bver1", "M5 Rename Doc", R.name, "{}"))\n'
	 'frappe.db.sql("insert into __Auth (doctype, name, fieldname, password, encrypted) values (%s, %s, %s, %s, 1)", ("M5 Rename Doc", R.name, "memo", "qa4b-placeholder"))\n'
	 'captured(lambda: rename_doc("M5 Rename Doc", R.name, "rq-t2"))\n'
	 '[frappe.db.get_value("File", "qa4bfile1", "attached_to_name"), frappe.db.count("Version", {"docname": "rq-t2"}),'
	 ' frappe.db.sql("select count(*) from __Auth where doctype=%s and name=%s", ("M5 Rename Doc", "rq-t2"))[0][0]]', "run"),
	("qa4b rename Single link saved by ORM",
	 'R = rdoc("rq-u"); rsettings(R.name); before = frappe.db.get_single_value("M5 Rename Settings", "modified");'
	 ' captured(lambda: rename_doc("M5 Rename Doc", R.name, "rq-u2")); [frappe.db.get_single_value("M5 Rename Settings", "modified") != before]', "run"),
	("qa4b rename Single dynamic link only",
	 'R = rdoc("rq-v"); frappe.db.set_single_value("M5 Rename Settings", {"target": None, "ref_type": "M5 Rename Doc", "ref_name": R.name}); drop_link_maps();'
	 ' captured(lambda: rename_doc("M5 Rename Doc", R.name, "rq-v2")); frappe.db.get_singles_dict("M5 Rename Settings")', "run"),
	("qa4b rename stale dynamic link map",
	 'R = rdoc("rq-w"); drop_link_maps();'
	 ' frappe.db.sql("insert into `tabM5 Rename Link` (name, title, ref_type, ref_name) values (%s, %s, %s, %s)", ("rq-wl", "rq-wl", "M5 Rename Doc", R.name));'
	 ' frappe.local.dynamic_link_map = None; captured(lambda: rename_doc("M5 Rename Doc", R.name, "rq-w2")); frappe.db.get_value("M5 Rename Link", "rq-wl", "ref_name")', "run"),
	("qa4b rename whole-site clear_cache keys",
	 'R = rdoc("rq-x"); seed_keys(); mv = frappe.client_cache.get_value("metadata_version");'
	 ' captured(lambda: rename_doc("M5 Rename Doc", R.name, "rq-x2"));'
	 ' r = [rstate("qa4b-probe", "rate-limit-counter-qa4b", "_user_settings", "workflow", values=False),'
	 ' rstate("assets_json", values=False), frappe.client_cache.get_value("metadata_version") != mv];'
	 ' rraw().unlink(f"{frappe.conf.db_name}|rate-limit-counter-qa4b"); r', "run"),
	("qa4b rename enqueue reaches no queue",
	 'R = rdoc("rq-y"); a = rq_lengths(); c = captured(lambda: rename_doc("M5 Rename Doc", R.name, "rq-y2")); [c[1], rq_lengths() == a]', "run"),
	# `import frappe.client` first: the attribute exists on stock only because something else
	# imported the module earlier in the process.
	("qa4b client.rename_doc merge strings",
	 'import frappe.client\nR = rdoc("rq-z"); S = rdoc("rq-z1"); T = rdoc("rq-z2"); res = []\n'
	 'for old, new, m in ((R.name, S.name, "false"), (R.name, S.name, "1"), (T.name, "rq-z3", "0")):\n'
	 '    try:\n        res.append(captured(lambda: frappe.client.rename_doc("M5 Rename Doc", old, new, merge=m))[0])\n'
	 '    except Exception as e:\n        res.append([type(e).__name__, str(e)])\n'
	 'res', "run"),
	("qa4b update_document_title name and title",
	 'from frappe.model.rename_doc import update_document_title\n'
	 'R = rdoc("ut-a"); r = captured(lambda: update_document_title(doctype="M5 Rename Doc", docname=R.name, title="ut-title", name="ut-b"));'
	 ' [r, frappe.db.get_value("M5 Rename Doc", "ut-b", ["name", "title"]), frappe.local.message_log]', "run"),
	("qa4b update_document_title type check",
	 'from frappe.model.rename_doc import update_document_title\nupdate_document_title(doctype="M5 Rename Doc", docname=1, name="x")', "run"),
	("qa4b update_document_title legacy kwargs",
	 'from frappe.model.rename_doc import update_document_title\n'
	 'R = rdoc("ut-c"); captured(lambda: update_document_title(doctype="M5 Rename Doc", docname=R.name, new_name="ut-d", merge="false"))', "run"),
]

BULK = [
	("qa4b bulk_rename merge flag forms",
	 "captured(lambda: bulk_rename('M5 Rename Doc', [['qb-a', 'qb-b', 'TRUE'], ['qb-c', 'qb-d', 'yes'], ['qb-e', 'qb-f', '']]))", "run"),
	("qa4b bulk_rename int merge flag", "captured(lambda: bulk_rename('M5 Rename Doc', [['qb-g', 'qb-h', 1]]))", "run"),
	("qa4b bulk_rename via_console",
	 "out(lambda: captured(lambda: bulk_rename('M5 Rename Doc', [['qb-i', 'qb-j']] + [['', 'x']] * 500, via_console=True)))", "run"),
	("qa4b bulk_rename exactly 500", "captured(lambda: bulk_rename('M5 Rename Doc', [['', 'x']] * 500))", "run"),
	("qa4b bulk_rename failure rolls back earlier work",
	 "R = rdoc('qb-k'); r = captured(lambda: bulk_rename('M5 Rename Doc', [['qb-none', 'qb-x']])); [r, frappe.db.exists('M5 Rename Doc', R.name)]", "run"),
]

# ---- QA's fixture-dependent cases (tools/perm_fixture.py qa4b_fixture, qa_m5 hooks) ------------
SETUP.update({
	"qa4b fx map before/after_mapping hooks": 'O = order("qx-a")',
	"qa4b fx make_mapped_doc override_whitelisted_methods": 'O = order("qx-b")',
	"qa4b fx map implicit child table": 'O = order("qx-c"); R = rdoc("qx-cr"); L = rlink("qx-cl", R.name)',
	"qa4b fx map target default kept": 'O = order("qx-d"); P = order("qx-e", amount=0)',
	"qa4b fx dynamic links on submittable linker": 'R = rdoc("qx-f"); A = sub_link("qx-fa", ref_type="M5 Rename Doc", ref_name=R.name);'
		' B = sub_link("qx-fb", submit=True, ref_type="M5 Rename Doc", ref_name=R.name);'
		' C = sub_link("qx-fc", submit=True, cancel=True, ref_type="M5 Rename Doc", ref_name=R.name); drop_link_maps()',
	"qa4b fx get_linked_docs Cancel submitted": 'O = order("qx-g", submit=True); A = sub_link("qx-ga", submit=True, order=O.name);'
		' B = sub_link("qx-gb", submit=True, cancel=True, order=O.name); C = sub_link("qx-gc", order=O.name); drop_link_maps()',
})

FIXTURE_MAPPER = [
	("qa4b fx map before/after_mapping hooks",
	 'calls(lambda: (lambda r: [shown(r)["__onload"], len(r.items)])(get_mapped_doc("M5 Order", O.name, MAPS)))', "run"),
	("qa4b fx make_mapped_doc override_whitelisted_methods",
	 'r = [shown(make_mapped_doc("qa_m5.mapping.old_make", O.name)), shown(map_docs("qa_m5.mapping.old_make", json.dumps([O.name]), None))];'
	 ' frappe.flags.args = None; frappe.flags.selected_children = None; r', "run"),
	("qa4b fx map implicit child table",
	 '[shown(get_mapped_doc("M5 Order", O.name, {"M5 Order": {"doctype": "M5 Map Mirror"}})),'
	 ' shown(get_mapped_doc("M5 Rename Link", L.name, {"M5 Rename Link": {"doctype": "M5 Map Mirror"}}))]', "run"),
	("qa4b fx map target default kept",
	 '[frappe.new_doc("M5 Map Target").status,'
	 ' get_mapped_doc("M5 Order", O.name, {"M5 Order": {"doctype": "M5 Map Target", "field_map": {"amended_from": "status"}}}, ignore_child_tables=True).status,'
	 ' get_mapped_doc("M5 Order", P.name, {"M5 Order": {"doctype": "M5 Map Target", "field_map": {"amount": "status"}}}, ignore_child_tables=True).status]', "run"),
]

FIXTURE_LINK_READS = [
	("qa4b fx dynamic links on submittable linker",
	 'a = [get_dynamic_linked_docs(R), get_dynamic_linked_docs(R, method="Cancel")]; R.ignore_linked_doctypes = ["M5 Sub Link"];'
	 ' a += [get_dynamic_linked_docs(R), get_dynamic_linked_docs(R, method="Cancel")]; del R.ignore_linked_doctypes; a', "run"),
	("qa4b fx get_linked_docs Cancel submitted", '[get_linked_docs(O), get_linked_docs(O, method="Cancel")]', "run"),
]

FIXTURE_DELETES = [
	("qa4b fx delete disabled message",
	 'T = frappe.get_doc({"doctype": "M5 Toggle", "title": "qx-h"}).insert(); sub_link("qx-hs", toggle=T.name); drop_link_maps(); frappe.delete_doc("M5 Toggle", T.name)', "run"),
	("qa4b fx delete ignore_links_on_delete",
	 'R = rdoc("qx-i"); frappe.get_doc({"doctype": "M5 Rename Log", "note": "n", "rename_doc": R.name}).insert(); drop_link_maps();'
	 ' c = captured(lambda: frappe.delete_doc("M5 Rename Doc", R.name)); [c, frappe.db.exists("M5 Rename Doc", R.name)]', "run"),
]

FIXTURE_WORKFLOW = [
	("qa4b fx apply_workflow last match wins", 'F = fsub("qx-j"); d = apply_workflow(F, "S Go"); [d.workflow_state, actions(F.name)]', "run"),
	("qa4b fx apply_workflow submitted save",
	 'F = fsub("qx-k"); apply_workflow(F, "S Go"); apply_workflow(F, "S Submit"); d = apply_workflow(F, "S Revise"); [d.workflow_state, int(d.docstatus), actions(F.name)]', "run"),
	("qa4b fx apply_workflow illegal docstatus",
	 'F = fsub("qx-l"); apply_workflow(F, "S Go"); apply_workflow(F, "S Submit"); apply_workflow(F, "S Back")', "run"),
	("qa4b fx apply_workflow condition",
	 'F = fsub("qx-m", amount=10); apply_workflow(F, "S Expr"); d = apply_workflow(F, "S Cond"); [d.workflow_state, d.amount]', "run"),
	("qa4b fx apply_workflow condition false",
	 'F = fsub("qx-m1", amount=1); apply_workflow(F, "S Expr"); apply_workflow(F, "S Cond")', "run"),
	("qa4b fx apply_workflow condition with frappe.db.get_value",
	 'F = fsub("qx-m2", amount=4); apply_workflow(F, "S Expr"); d = apply_workflow(F, "S Cond DB"); [d.workflow_state, d.amount]', "run"),
	("qa4b fx apply_workflow evaluate_as_expression", 'F = fsub("qx-n", amount=3); d = apply_workflow(F, "S Expr"); [d.workflow_state, d.amount]', "run"),
	("qa4b fx apply_workflow broken expression", 'F = fsub("qx-o", amount=3); apply_workflow(F, "S Broken")', "run"),
	("qa4b fx apply_workflow masked return",
	 'F = fsub("qx-p", secret="hidden"); d = as_user(CLERK, lambda: apply_workflow(frappe.get_doc("M5 Flow Sub", F.name), "S Clerk Go"));'
	 ' [d.workflow_state, d.get("secret"), frappe.db.get_value("M5 Flow Sub", F.name, "secret")]', "run"),
]

FIXTURE_SYNC = [
	("qa4b fx create_entity_file_map bad json and list json",
	 '[{k: sorted(v.items()) for k, v in create_entity_file_map(["M5 Sync Probe"]).items()}, out(lambda: create_entity_file_map(["M5 Sync Bad"])),'
	 ' [p for p in get_doc_files([], frappe.get_app_path("qa_m5", "qa_m5")) if "m5_toggle" in p]]', "run"),
]

FIXTURE_RENAMES = [
	("qa4b fx rename before_rename returns str/dict/None",
	 'docs = [rdoc(t) for t in ("qx-q", "qx-r", "qx-s", "qx-t", "qx-t2")];'
	 ' calls(lambda: [captured(lambda: rename_doc("M5 Rename Doc", d.name, n, show_alert=False))[0] for d, n in zip(docs, ("tx-a", "dx-b", "hx-c", "pl-d", "bx-e"))])', "run"),
	("qa4b fx rename after_rename args",
	 'R = rdoc("qx-u"); S = rdoc("qx-v"); T = rdoc("qx-w");'
	 ' calls(lambda: [captured(lambda: rename_doc("M5 Rename Doc", R.name, S.name, merge=True))[0], captured(lambda: rename_doc("M5 Rename Doc", T.name, "qx-w2", validate=False))[0]])', "run"),
	("qa4b fx rename autoincrement",
	 'A = frappe.get_doc({"doctype": "M5 Auto Doc", "title": "a1"}).insert(); L = frappe.get_doc({"doctype": "M5 Rename Log", "auto": A.name}).insert();'
	 ' r = captured(lambda: rename_doc("M5 Auto Doc", A.name, str(A.name + 100000)))[0]; [r == A.name + 100000, frappe.db.get_value("M5 Rename Log", L.name, "auto") == r]', "run"),
	("qa4b fx rename custom field link",
	 'R = rdoc("qx-x"); L = frappe.get_doc({"doctype": "M5 Rename Log", "rename_doc": R.name, "cf_rename_doc": R.name}).insert(); frappe.flags.link_fields = None;'
	 ' captured(lambda: rename_doc("M5 Rename Doc", R.name, "qx-x2")); frappe.flags.link_fields = None; frappe.db.get_value("M5 Rename Log", L.name, ["rename_doc", "cf_rename_doc"])', "run"),
]

# Last: renaming a DocType is DDL, which commits; the case renames it back and deletes the
# rename comments, which the commit would otherwise leave in the site (they would show in
# get_dynamic_link_map of the next run).
SETUP["qa4b fx rename DocType"] = '''
def scratch_rename():
	try:
		r = captured(lambda: rename_doc("DocType", "M5 Scratch Type", "M5 Scratch Type 2", force=True))[0]
		captured(lambda: rename_doc("DocType", "M5 Scratch Type 2", "M5 Scratch Type", force=True))
		return [r, frappe.db.exists("DocType", "M5 Scratch Type")]
	finally:
		frappe.db.sql("delete from `tabComment` where reference_doctype='DocType' and reference_name like 'M5 Scratch Type%%'")
		frappe.db.commit()
'''
FIXTURE_DOCTYPE_RENAME = [
	("qa4b fx rename DocType", "scratch_rename()", "run"),
]

# ---- QA review B3, B5: Frappe's own override_whitelisted_methods, notification_config ---------
SETUP.update({
	"qa4b notification_config clears counts on save":
		'O = order("qn-a"); forget_hash("notification_config"); r = rraw(); db = frappe.conf.db_name;'
		' [r.set(f"{db}|notification_count:{dt}", pickle.dumps(3, protocol=5)) for dt in ("M5 Order", "M5 Note", "M5 Rename Doc", "Workflow Action")]',
	"qa4b notification_config warm hash": 'O = order("qn-b")',
})
FORGET.update({
	"qa4b notification_config warm hash": ["notification_config"],
})

NOTIFICATIONS = [
	("qa4b override_whitelisted_method Frappe's own",
	 '[frappe.override_whitelisted_method(m) for m in ("frappe.core.doctype.file.file.get_max_file_size",'
	 ' "frappe.www.login.login_via_google", "frappe.utils.file_manager.download_file", "qa_m5.mapping.old_make", "frappe.client.get")],'
	 ' frappe.get_hooks("override_whitelisted_methods")["frappe.core.doctype.file.file.zip_files"]', "run"),
	("qa4b notification_config clears counts on save",
	 'O.memo = "n"; O.save(); [rstate(*[f"notification_count:{dt}" for dt in ("M5 Order", "M5 Note", "M5 Rename Doc", "Workflow Action")]),'
	 ' rstate("notification_config")]', "run"),
	("qa4b notification_config warm hash",
	 'from frappe.desk.notifications import get_notification_config, clear_doctype_notifications\n'
	 'a = get_notification_config(); clear_doctype_notifications("M5 Note"); clear_doctype_notifications(O);'
	 ' [sorted(a), sorted(a["for_doctype"]), a["for_module"], rstate("notification_config")]', "run"),
]

# Anchor case label in docs4b_corpus.CASES -> the QA group spliced in after it.
AFTER = {
	"map fetch fields": MAPPER + FIXTURE_MAPPER + NOTIFICATIONS,
	"check_if_doc_is_dynamically_linked": LINK_READS + FIXTURE_LINK_READS,
	"delete blocked by Single": DELETES + FIXTURE_DELETES,
	"set_default not default": UTILS,
	"sync_user_settings": USER_SETTINGS,
	"get_transitions new doc": WORKFLOW_READS,
	"create_entity_file_map": SYNC + FIXTURE_SYNC,
	"workflow trash clears actions": WORKFLOW_WRITES + FIXTURE_WORKFLOW,
	"update_linked_doctypes": LINK_FIELDS,
	"rename_field table": RENAME_FIELD,
	"rename with user settings": RENAMES + FIXTURE_RENAMES,
	"bulk_rename success": BULK + FIXTURE_DOCTYPE_RENAME,
}

# Cases that write: compared as lifecycle steps (writes, locking reads, transaction control).
LIFECYCLE = {
	"qa4b notification_config clears counts on save",
	"qa4b fx delete disabled message",
	"qa4b fx delete ignore_links_on_delete",
	"qa4b map strict user permissions",
	"qa4b delete blocked by cancelled amendment",
	"qa4b delete dynamic Single TypeError",
	"qa4b get_workflow_name stale after raw deactivate",
	"qa4b update_user_settings corrupt",
	"qa4b user_settings save and get",
	"qa4b get_link_fields request cache",
	"qa4b get_link_fields property setter on missing doctype",
	"qa4b update_link_field_values DocType mutates list",
	"qa4b rename_field stdout",
	"qa4b rename_field validate False missing",
	"qa4b rename_field table all parents",
	"qa4b rename_field report json rewritten",
	"qa4b rename_field list settings and property setter",
	"qa4b rename_field user settings then sync wipes",
	"qa4b rename_field Single",
}

# QA's read-only cases, which compare every statement even where the corpus's keyword rule
# (docs4b_corpus.LIFECYCLE) would compare writes only. "qa4b get_transitions dict input" and
# "qa4b crm linked docs shape" were tried here too: they insert their documents in the case, so
# RFrappe's predicate reads on insert (batch 4a deviation 14) differ; they stay lifecycle cases.
ALL_STATEMENTS = {
	"qa4b set_default key None",
	"qa4b override_whitelisted_method Frappe's own",
	"qa4b notification_config warm hash",
}

