"""The corpus of tools/db-diff for BOT-03 batch 1c (scripts, expressions and templates, decision
0008): `tools/db-diff --corpus utils1c_corpus`. Same format and rules as tools/utils1b_corpus.py, whose
PRELUDE, WARM, BEFORE_CASE and normalise it extends.

WRITES compares every way RFrappe writes a row, twice: while a template renders (`render`) and called
from a server script's own frame (`script`). Stock checks both inside its query builder
(frappe:frappe/query_builder/utils.py:229-256); a statement stock sends as text it does not check. The
cases set the flags as stock's `safe_render` and `safe_exec_flags` do (frappe:frappe/utils/jinja.py:271-283,
frappe:frappe/utils/safe_exec.py:195-206), so they compare the check and not the engines around it. Each
result holds the error or value, the messages and the rows left.
"""

import os as _os
import sys as _sys

_sys.path.insert(0, _os.path.dirname(_os.path.abspath(__file__)))
import utils1b_corpus as _1b  # noqa: E402

SCRATCH = _1b.SCRATCH
LOCK_WAIT = _1b.LOCK_WAIT
DUPLICATE = _1b.DUPLICATE
normalise = _1b.normalise
keep = _1b.keep

PRELUDE = _1b.PRELUDE + '''
from frappe.utils import password as _pw1c


def flagged1c(flag, fn):
	"""fn with this counter set, as stock's context managers set it."""
	frappe.local.flags[flag] = (frappe.local.flags.get(flag) or 0) + 1
	try:
		return anon([*out(fn), mlog()])
	finally:
		frappe.local.flags[flag] -= 1


def render1c(code):
	"""code while a template renders."""
	return flagged1c("in_render_safe_exec", lambda: eval(compile(code, "<b1c>", "eval"), globals()))


def script1c(code, filename="<serverscript>: b1c"):
	"""code as a server script: its own frame has stock's file name, and what it assigns to `result`."""
	names = {**globals(), "result": None}
	def run():
		exec(compile(code, filename, "exec"), names)
		return names["result"]
	return flagged1c("in_safe_exec", run)


def count1c(*tables):
	return [frappe.db.sql(f"select count(*) from `{t}`")[0][0] for t in tables]
'''

WARM = _1b.WARM
SETUP = {}
FORGET = {}

# (name, SETUP, an expression that writes, an expression for the rows left)
_ORDER = 'O = order("b1c")'
ROUTES = [
	("delete_doc", _ORDER, 'frappe.delete_doc("M5 Order", O.name)', '[frappe.db.exists("M5 Order", O.name), len(frappe.get_all("M5 Order Item", {"parent": O.name})), frappe.db.count("Deleted Document", {"deleted_name": O.name})]'),
	("delete_doc permanently", _ORDER, 'frappe.delete_doc("M5 Order", O.name, delete_permanently=True, force=True)', 'frappe.db.exists("M5 Order", O.name)'),
	("delete_doc of a tree node", 'N = frappe.get_doc({"doctype": TREE, "title": "b1c node"}).insert()', 'frappe.delete_doc(TREE, N.name)', 'frappe.db.exists(TREE, N.name)'),
	("Document.delete", _ORDER, 'O.delete()', 'frappe.db.exists("M5 Order", O.name)'),
	("delete_dynamic_links", _ORDER + '; O.add_comment("Comment", "b1c")', 'frappe.model.delete_doc.delete_dynamic_links("M5 Order", O.name)', 'frappe.db.count("Comment", {"reference_name": O.name})'),
	("insert", "", 'frappe.get_doc({"doctype": "ToDo", "description": "b1c"}).insert().description', 'frappe.db.count("ToDo", {"description": "b1c"})'),
	("insert with rows", "", 'order("b1c ins").title', '[frappe.db.count("M5 Order", {"title": "b1c ins"})]'),
	("save with rows", _ORDER, '[O.items.pop(), O.set("title", "b1c changed"), O.save().title][-1]', '[frappe.db.get_value("M5 Order", O.name, "title"), len(frappe.get_all("M5 Order Item", {"parent": O.name}))]'),
	("save without rows", 'T = frappe.get_doc({"doctype": "ToDo", "description": "b1c"}).insert()', '[T.set("description", "b1c x"), T.save().description][-1]', 'frappe.db.get_value("ToDo", T.name, "description")'),
	("save a Single", 'S = frappe.get_doc("M5 Settings")', '[S.set("title", "b1c"), S.save().title][-1]', 'frappe.db.get_single_value("M5 Settings", "title", cache=False)'),
	("submit", _ORDER, 'O.submit().docstatus', 'frappe.db.get_value("M5 Order", O.name, "docstatus")'),
	("db_insert", 'I = frappe.get_doc({"doctype": "ToDo", "description": "b1c raw", "name": "b1c-raw"})', 'I.db_insert()', 'frappe.db.exists("ToDo", "b1c-raw")'),
	("db_update", 'T = frappe.get_doc({"doctype": "ToDo", "description": "b1c"}).insert(); T.description = "b1c y"', 'T.db_update()', 'frappe.db.get_value("ToDo", T.name, "description")'),
	("db_set", _ORDER, 'O.db_set("title", "b1c set")', 'frappe.db.get_value("M5 Order", O.name, "title")'),
	("update_child_table", _ORDER + '; O.items = O.items[:1]', 'O.update_child_table("items")', 'len(frappe.get_all("M5 Order Item", {"parent": O.name}))'),
	("add_comment", _ORDER, 'O.add_comment("Comment", "b1c").content', 'frappe.db.count("Comment", {"reference_name": O.name, "comment_type": "Comment"})'),
	("add_tag", _ORDER, 'O.add_tag("b1c-tag")', 'frappe.db.get_value("M5 Order", O.name, "_user_tags")'),
	("db.set_value", _ORDER, 'frappe.db.set_value("M5 Order", O.name, "title", "b1c v")', 'frappe.db.get_value("M5 Order", O.name, "title")'),
	("db.set_value by filters", _ORDER, 'frappe.db.set_value("M5 Order", {"title": "b1c"}, {"title": "b1c f", "amount": 3})', 'frappe.db.get_value("M5 Order", O.name, ["title", "amount"])'),
	("db.set_value of a Single", "", 'frappe.db.set_value("M5 Settings", "M5 Settings", "title", "b1c one")', 'frappe.db.get_single_value("M5 Settings", "title", cache=False)'),
	("db.set_single_value", "", 'frappe.db.set_single_value("M5 Settings", "title", "b1c two")', 'frappe.db.get_single_value("M5 Settings", "title", cache=False)'),
	("db.delete", _ORDER, 'frappe.db.delete("M5 Order Item", {"parent": O.name})', 'len(frappe.get_all("M5 Order Item", {"parent": O.name}))'),
	("db.bulk_insert", "", 'frappe.db.bulk_insert("ToDo", ["name", "description"], [("b1c-b1", "x"), ("b1c-b2", "y")])', 'frappe.db.count("ToDo", {"name": ["like", "b1c-b%"]})'),
	("db.bulk_update", _ORDER, 'frappe.db.bulk_update("M5 Order", {O.name: {"title": "b1c bu"}})', 'frappe.db.get_value("M5 Order", O.name, "title")'),
	("db.set_default", "", 'frappe.db.set_default("b1c_key", "v", "b1c-parent")', 'frappe.db.count("DefaultValue", {"parent": "b1c-parent"})'),
	("db.sql", _ORDER, 'frappe.db.sql("update `tabM5 Order` set title=%s where name=%s", ("b1c sql", O.name))', 'frappe.db.get_value("M5 Order", O.name, "title")'),
	("rename_doc", 'D = rdoc("b1c")', 'frappe.rename_doc("M5 Rename Doc", D.name, "b1c-new")', 'frappe.db.exists("M5 Rename Doc", "b1c-new")'),
	("rename_field", "", 'rename_field("M5 Rename Settings", "target", "ref_name")', 'frappe.db.count("Singles", {"doctype": "M5 Rename Settings", "field": "target"})'),
	("make_autoname", "", 'make_autoname("B1C-.####")', 'frappe.db.sql("select current from tabSeries where name=%s", "B1C-")'),
	("NamingSeries.update_counter", "", 'NamingSeries("B1C-.####").update_counter(7)', 'frappe.db.sql("select current from tabSeries where name=%s", "B1C-")'),
	("bulk_insert", "", 'bulk_insert("ToDo", [frappe.get_doc({"doctype": "ToDo", "description": "b1c", "name": f"b1c-c{i}"}) for i in range(2)])', 'frappe.db.count("ToDo", {"name": ["like", "b1c-c%"]})'),
	("set_encrypted_password", "", '_pw1c.set_encrypted_password("User", OTHER, "b1c-secret", "b1c_field")', 'count1c("__Auth")[0] - A0'),
	("get_decrypted_password", '_pw1c.set_encrypted_password("User", OTHER, "b1c-secret", "b1c_field")', '_pw1c.get_decrypted_password("User", OTHER, "b1c_field")', '1'),
	("update_password", "", '_pw1c.update_password(OTHER, "b1c-secret-2")', 'count1c("__Auth")[0] - A0'),
	("remove_encrypted_password", '_pw1c.set_encrypted_password("User", OTHER, "b1c-secret", "b1c_field"); A0 = count1c("__Auth")[0]', '_pw1c.remove_encrypted_password("User", OTHER, "b1c_field")', 'count1c("__Auth")[0] - A0'),
	("delete_all_passwords_for", '_pw1c.set_encrypted_password("User", OTHER, "b1c-secret", "b1c_field"); A0 = count1c("__Auth")[0]', '_pw1c.delete_all_passwords_for("User", OTHER)', 'count1c("__Auth")[0] - A0'),
	("rename_password", '_pw1c.set_encrypted_password("User", OTHER, "b1c-secret", "b1c_field")', '_pw1c.rename_password("User", OTHER, "b1c-user")', 'frappe.db.sql("select count(*) from __Auth where name=%s", "b1c-user")'),
	("tree insert", "", 'frappe.get_doc({"doctype": TREE, "title": "b1c node"}).insert().title', 'frappe.db.sql("select count(*), max(rgt) from `tabM5 Tree`")'),
	("rebuild_tree", "", 'frappe.utils.nestedset.rebuild_tree(TREE)', 'frappe.db.sql("select count(*), max(rgt) from `tabM5 Tree`")'),
	("apply_workflow", 'F = flow("b1c")', 'apply_workflow(F, "M5 Approve").workflow_state', 'frappe.db.get_value("M5 Flow Doc", F.name, "workflow_state")'),
	("set_default", _ORDER, 'set_default(frappe.get_doc({"doctype": "M5 Order", "name": O.name, "is_default": 1}), "party")', '1'),
	("sync_user_settings", 'update_user_settings("M5 Order", {"b1c": 1})', 'sync_user_settings()', 'frappe.db.sql("select count(*) from __UserSettings where data like %s", "%b1c%")'),
	("clear_sessions", "", 'frappe.sessions.clear_sessions(OTHER, force=True)', '1'),
	("a builder delete", _ORDER, 'frappe.qb.from_("M5 Order").where(frappe.qb.Field("name") == O.name).delete().run()', 'frappe.db.exists("M5 Order", O.name)'),
	("a builder update", _ORDER, 'frappe.qb.update("M5 Order").set("title", "b1c q").where(frappe.qb.Field("name") == O.name).run()', 'frappe.db.get_value("M5 Order", O.name, "title")'),
	("a builder insert", "", 'frappe.qb.into("ToDo").columns("name").insert("b1c-q").run()', 'frappe.db.exists("ToDo", "b1c-q")'),
	("get_query delete", _ORDER, 'frappe.qb.get_query("M5 Order", filters={"name": O.name}, delete=True).run()', 'frappe.db.exists("M5 Order", O.name)'),
	("walk", _ORDER, 'frappe.qb.from_("M5 Order").where(frappe.qb.Field("name") == O.name).delete().walk()', '1'),
	("a builder select", _ORDER, 'frappe.qb.from_("M5 Order").where(frappe.qb.Field("name") == O.name).select("title").run()', '1'),
	("a builder select for update", _ORDER, 'frappe.qb.from_("M5 Order").where(frappe.qb.Field("name") == O.name).for_update().select("title").run()', '1'),
	("a builder select of __Auth", "", 'frappe.qb.from_("__Auth").select("doctype").limit(1).run()', '1'),
	("a union", _ORDER, '(frappe.qb.from_("M5 Order").where(frappe.qb.Field("name") == O.name).select("title") + frappe.qb.from_("M5 Order").where(frappe.qb.Field("name") == O.name).select("title")).run()', '1'),
	("get_all", _ORDER, 'frappe.get_all("M5 Order", {"title": "b1c"}, pluck="title")', '1'),
]

# These wait for a name RFrappe does not have yet, not for the check; the label says which. No batch 1c name
# needs them. `frappe.sessions` is there once something imports it (docs/catalog/batch-1b-deviations.txt 26).
WAITS_FOR = {"db_set": "Document.db_set", "add_tag": "Document.add_tag", "db.set_default": "Database.set_default", "clear_sessions": "frappe.sessions as an attribute"}

WRITES = []
for _name, _setup, _action, _rows in ROUTES:
	for _mode in ("render", "script"):
		_label = f"b1c write {_mode}: {_name}" + (f" [waits for {WAITS_FOR[_name]}]" if _name in WAITS_FOR else "")
		_code = _action if _mode == "render" else f"result = {_action}"
		WRITES.append((_label, f"[{_mode}1c({_code!r}), {_rows}]", "run"))
		SETUP[_label] = "; ".join(x for x in (_setup, "" if "A0" in _setup else 'A0 = count1c("__Auth")[0]', "frappe.local.message_log = []") if x)

NESTED = '''def helper(name):
	def inner():
		return frappe.qb.from_("M5 Order").where(frappe.qb.Field("name") == name).delete().run()
	return inner()
result = helper(O.name)'''
MORE = [
	("b1c write script: in a nested function", f"[script1c({NESTED!r}), frappe.db.exists('M5 Order', O.name)]", "run"),
	("b1c write script: another file name", f"[script1c({NESTED!r}, '<b1c>'), frappe.db.exists('M5 Order', O.name)]", "run"),
	("b1c write script: caught, then a text write", '[script1c("""try:\n\tfrappe.qb.from_("M5 Order").delete().run()\nexcept frappe.PermissionError as e:\n\tresult = str(e)\n\tfrappe.db.set_value("M5 Order", O.name, "title", "b1c after")"""), frappe.db.get_value("M5 Order", O.name, "title")]', "run"),
	("b1c write render: inside a script", '[flagged1c("in_render_safe_exec", lambda: script1c("result = frappe.db.set_value(\'M5 Order\', O.name, \'title\', \'x\')")), frappe.db.get_value("M5 Order", O.name, "title")]', "run"),
	("b1c write render: the flag is put back", '[render1c("O.delete()"), frappe.db.set_value("M5 Order", O.name, "title", "b1c later"), frappe.db.get_value("M5 Order", O.name, "title")]', "run"),
]
for _label, *_ in MORE:
	SETUP[_label] = _ORDER

CASES = [*WRITES, *MORE]
assert len({c[0] for c in CASES}) == len(CASES), "duplicate label"
ALL_STATEMENTS = set()
LIFECYCLE = {c[0] for c in CASES}
# rename_doc and sync_user_settings read this shared hash (docs4b_corpus.py).
for _label, *_ in WRITES:
	if "rename" in _label or "user_settings" in _label:
		FORGET[_label] = ["_user_settings"]
BEFORE_CASE = _1b.BEFORE_CASE + "; frappe.local.flags.update(in_render_safe_exec=0, in_safe_exec=0)"
