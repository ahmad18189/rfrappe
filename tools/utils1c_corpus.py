"""The corpus of tools/db-diff for BOT-03 batch 1c (scripts, expressions and templates, decision
0008; files, sign-in links, PDF and print): `tools/db-diff --corpus utils1c_corpus` for the cases that only
read, then `--corpus utils1c_writes_corpus` for those that write (LIFECYCLE). Same format and rules
as tools/utils1b_corpus.py, whose PRELUDE, WARM, BEFORE_CASE and normalise it extends.

The cases are QA's independent list (internal/qa1c-cases.md in Rbench, labels `qa1c `, copied into
tools/utils1c_qa_cases.py, verbatim but for labels and comments, its helpers into tools/utils1c_qa_prelude.py)
with the builder's own (labels `b1c `), in the order of its section 4.2. PDF_REAL runs last: its ten cases
need a wkhtmltopdf program, which the bench does not have, and stop with "NO RENDERER": not compared, and
counted as differences.

WRITES compares every way RFrappe writes a row, twice: while a template renders (`render`) and called from a
server script's own frame (`script`). Stock's check is in its query builder
(frappe:frappe/query_builder/utils.py:229-256). The cases set the flags as stock's `safe_render` and
`safe_exec_flags` do (frappe:frappe/utils/jinja.py:271-283, frappe:frappe/utils/safe_exec.py:195-206), so they
compare the check and not the engines around it. Each result holds the error or value, the messages and the
rows left.
"""

import ast as _ast
import os as _os
import re as _re
import sys as _sys

_HERE = _os.path.dirname(_os.path.abspath(__file__))
_sys.path.insert(0, _HERE)
import utils1b_corpus as _1b  # noqa: E402
import utils1c_qa_cases as _qa  # noqa: E402

SCRATCH = _1b.SCRATCH
LOCK_WAIT = _1b.LOCK_WAIT
DUPLICATE = _1b.DUPLICATE
keep = _1b.keep


def normalise(text):
	"""utils1b_corpus.normalise and QA's NORMALISE_1C: File has autoname "hash", and the length error names
	the row that was never written ("File 4kq0v1c2ab: 'File Name' (...) will get truncated")."""
	return _re.sub(r"\bFile [0-9a-z]{10}(?=: )", "File <hash>", _1b.normalise(text))


with open(_os.path.join(_HERE, "utils1c_qa_prelude.py"), encoding="utf-8") as _f:
	_QA_PRELUDE = _f.read()

PRELUDE = _1b.PRELUDE + "\n" + _QA_PRELUDE + '''
from frappe.utils import password as _pw1c

_with_setting5b = with_setting


def with_setting(field, value, fn):
	"""desk5b's, with two things added. The copy stock's client_cache keeps in this process is dropped too:
	Redis tells it of a deleted key a moment later, in another thread. And a case that commits ("qa1c write:
	commit and rollback") commits the setting with it, so then the old value is put back and
	committed, whether the case ended well or raised: every later run on this site would start from it."""
	where = "doctype='System Settings' and field=%s"
	old = frappe.db.sql(f"select value from tabSingles where {where}", field)[0][0]
	committed = []
	def drop():
		forget("document_cache::System Settings::System Settings")
		frappe.local.system_settings = None
	def run():
		drop()
		frappe.db.after_commit.add(lambda: committed.append(1))
		return fn()
	try:
		return _with_setting5b(field, value, run)
	finally:
		if committed:
			frappe.db.rollback()
			frappe.db.sql(f"update tabSingles set value=%s where {where}", (old, field))
			frappe.db.commit()
		drop()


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


def _myisam1c():
	"""{table: the names in it} for the tables without transactions: Error Log and Data Import Log."""
	tables = frappe.db.sql("select t.table_name from information_schema.tables t join information_schema.columns c on c.table_schema=t.table_schema and c.table_name=t.table_name and c.column_name='name' where t.table_schema=database() and t.engine='MyISAM'")
	return {t: {r[0] for r in frappe.db.sql(f"select name from `{t}`")} for (t,) in tables}


_myisam_start1c = _myisam1c()


def clean_myisam1c():
	"""AFTER_CASE: a rollback does not remove a row of a MyISAM table, so what the case added goes here."""
	for t, names in _myisam1c().items():
		for name in names - _myisam_start1c.get(t, set()):
			frappe.db.sql(f"delete from `{t}` where name=%s", name)


def count1c(*tables):
	return [frappe.db.sql(f"select count(*) from `{t}`")[0][0] for t in tables]


def child1c(code):
	"""[exit status, "no error" or the exception's class] of statements in a process of their own, on this site: a
	recursion that runs off the stack ends the process, and must fail the case and not the run. `nest` makes a value
	nested n deep; `script` runs a server script."""
	import subprocess
	import sys
	run = f"""
import os
import frappe
frappe.init({frappe.local.site!r}, sites_path={os.path.abspath(frappe.local.sites_path)!r})
frappe.connect()
frappe.set_user("Administrator")
def nest(n, make=lambda x: [x], leaf="x"):
	for _ in range(n):
		leaf = make(leaf)
	return leaf
def script(code, **names):
	from frappe.utils import safe_exec
	safe_exec.is_safe_exec_enabled = lambda: True
	safe_exec.safe_exec(code, None, names)
said = "no error"
try:
	exec({code!r}, globals())
except BaseException as e:
	said = f"{{type(e).__module__}}.{{type(e).__name__}}"
os.write(1, ("\\\\nSAID " + said).encode())
os._exit(0)  # not through the interpreter's end, which would free the nested value once more
"""
	done = subprocess.run([sys.executable, "-c", run], capture_output=True, text=True, timeout=120)
	return [done.returncode, done.stdout.rsplit("SAID ", 1)[-1] if "SAID " in done.stdout else done.stderr[-300:]]


def logged1c(*args, **kw):
	"""frappe.log_error, what it gives back and the row it wrote."""
	def run():
		log = frappe.log_error(*args, **kw)
		row = frappe.db.sql("select method, error, reference_doctype, reference_name, trace_id, metadata, fingerprint, seen, owner from `tabError Log` where name=%s", log.name)
		return [log.doctype, log.method, row]
	return rerr(run)


def versions1c(fn, answer="wkhtmltopdf 0.12.6 (with patched qt)"):
	"""fn with a stand-in for wkhtmltopdf that writes down its first argument at each call: [fn's result, the calls,
	the shared keys named after the version]. answer=None: `--version` fails."""
	d = tempfile.mkdtemp(prefix="qa1c-wk-")
	program, calls, pdf = (os.path.join(d, n) for n in ("wkhtmltopdf", "calls", "small.pdf"))
	with open(pdf, "wb") as f:
		f.write(small_pdf(1))
	with open(program, "w") as f:
		f.write(f"""#!/bin/sh
if [ "$1" = --version ]; then echo version >> {calls}; {"exit 1" if answer is None else f"echo '{answer}'; exit 0"}; fi
echo render >> {calls}
cat > /dev/null
cat {pdf}
""")
	os.chmod(program, 0o755)
	try:
		with patch_.dict(os.environ, {"PATH": d + os.pathsep + os.environ["PATH"]}):
			r = rerr(fn)
		with open(calls) as f:
			seen = f.read().split()
		return [r, seen, frappe.cache.get_keys("wkhtmltopdf_version")]
	finally:
		for n in os.listdir(d):
			os.remove(os.path.join(d, n))
		os.rmdir(d)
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
	("b1c write script: caught, then another write", '[script1c("""try:\n\tfrappe.qb.from_("M5 Order").delete().run()\nexcept frappe.PermissionError as e:\n\tresult = str(e)\n\tfrappe.db.set_value("M5 Order", O.name, "title", "b1c after")"""), frappe.db.get_value("M5 Order", O.name, "title")]', "run"),
	("b1c write render: inside a script", '[flagged1c("in_render_safe_exec", lambda: script1c("result = frappe.db.set_value(\'M5 Order\', O.name, \'title\', \'x\')")), frappe.db.get_value("M5 Order", O.name, "title")]', "run"),
	("b1c write render: the flag is put back", '[render1c("O.delete()"), frappe.db.set_value("M5 Order", O.name, "title", "b1c later"), frappe.db.get_value("M5 Order", O.name, "title")]', "run"),
]
for _label, *_ in MORE:
	SETUP[_label] = _ORDER
MORE.append(("b1c print: with the key of a document", """from frappe.www.printview import validate_print_permission
def key1c(name, **values):
	d = frappe.new_doc("Document Share Key")
	d.update({"reference_doctype": "M5 Order", "reference_docname": name, **values})
	return d.insert(ignore_permissions=True)
made, kept = [], frappe.generate_hash
frappe.generate_hash = lambda txt=None, length=56: made.append("k") or "k" * (len(made) + 25) if length in range(25, 35) else kept(txt, length)
try:
	keys = [key1c("O-10"), key1c("O-10", expires_on="2020-01-01"), key1c("O-10", expires_on=frappe.utils.nowdate()), key1c(order("b1c key").name)]
finally:
	frappe.generate_hash = kept
def ask(key):
	frappe.local.form_dict = frappe._dict(key=key)
	return rerr(lambda: validate_print_permission(frappe.get_doc("M5 Order", "O-10")))
allowed = [as_user("Guest", lambda: ask(key)) for key in [*(k.key for k in keys), "b1c-none", "", None, ["b1c"]]]
[[(k.key, frappe.utils.date_diff(k.expires_on, frappe.utils.nowdate())) for k in keys], allowed]""", "run"))

# A value that contains itself, and one nested 100,000 deep, given to every function of this batch that follows a
# value, and the recursions that go through Python (crates/frappe-py/src/recursion.rs): the exception is stock's.
_SELF = "l = []; l.append(l); "
_DEEP = "l = nest(100000); "
_RENDER = 'frappe.render_template("{{ resolve_class(l) }}", {"l": l}%s)'
_RESTRICTED = ", restrict_globals=True"
RECURSION = [(f"b1c recursion: {_n}", f"child1c({_c!r})", "run") for _n, _c in (
	("resolve_class, a list in itself", _SELF + _RENDER % ""),
	("resolve_class, a list in itself, restricted", _SELF + _RENDER % _RESTRICTED),
	("resolve_class, a list in itself, made by the template", 'frappe.render_template("{% set l = [] %}{% set _ = l.append(l) %}{{ resolve_class(l) }}", {}, restrict_globals=True)'),
	("resolve_class, a deep list", _DEEP + _RENDER % ""),
	("resolve_class, a deep list, restricted", _DEEP + _RENDER % _RESTRICTED),
	("resolve_class, a deep tuple", "l = nest(100000, lambda x: (x,)); " + _RENDER % ""),
	("resolve_class, a dict in itself", 'd = {}; d["a"] = d; frappe.render_template("{{ resolve_class([d]) }}", {"d": d})'),
	("resolve_class, 400 deep", "l = nest(400); " + _RENDER % ""),
	("a template that renders itself", 't = "{{ frappe.render_template(t, {\'t\': t}) }}"; frappe.render_template(t, {"t": t})'),
	("a template that renders itself, restricted", 't = "{{ frappe.render_template(t, {\'t\': t}) }}"; frappe.render_template(t, {"t": t}, restrict_globals=True)'),
	("an expression that evaluates itself", "def again(): return frappe.safe_eval('again()', {'again': again})\nagain()"),
	("the json filter, a list in itself", _SELF + 'frappe.render_template("{{ l | json }}", {"l": l})'),
	("the json filter, a deep list", _DEEP + 'frappe.render_template("{{ l | json }}", {"l": l})'),
	("inspect, a list in itself", _SELF + 'frappe.render_template("{{ inspect(l) }}", {"l": l})'),
	("get_formatted, a deep list", _DEEP + 'd = frappe.get_doc("M5 Order", "O-10"); d.set("title", l); d.get_formatted("title")'),
	("evaluate_filters, a list in itself", _SELF + 'frappe.utils.evaluate_filters(frappe.get_doc("User", "Administrator"), {"name": ["in", l]})'),
	("evaluate_filters, a deep list", _DEEP + 'frappe.utils.evaluate_filters(frappe.get_doc("User", "Administrator"), {"name": ["in", l]})'),
	("an expression comparing deep lists", _DEEP + 'frappe.safe_eval("x == y", None, {"x": l, "y": nest(100000)})'),
	("a script's json.dumps of a deep list", 'script("l = []\\nfor i in range(100000):\\n\\tl = [l]\\njson.dumps(l)")'),
	("a script's cstr of a deep list", 'script("l = []\\nfor i in range(100000):\\n\\tl = [l]\\nfrappe.utils.cstr(l)")'),
	("a script's sql with a list in itself", 'script("l = []\\nl.append(l)\\nfrappe.db.sql(\'select %s\', (l,))")'),
	("a script's format_value of a list in itself", 'script("l = []\\nl.append(l)\\nfrappe.format_value(l, {\'fieldtype\': \'Data\'})")'),
	("a document that saves itself", 'd = frappe.get_doc("M5 Order", "O-10"); d.__dict__["on_update"] = lambda: d.save(); d.save()'),
	("a permission hook that asks again", """import qa_m5
qa_m5.again1c = lambda doc, ptype=None, user=None, debug=False: frappe.has_permission("M5 Order", "read", doc=doc, user=user)
hooks = frappe.get_hooks
frappe.get_hooks = lambda hook=None, *a, **k: {"M5 Order": ["qa_m5.again1c"]} if hook == "has_permission" else hooks(hook, *a, **k)
frappe.set_user("m5a@example.com")
frappe.has_permission("M5 Order", "read", doc=frappe.get_doc("M5 Order", "O-10"))"""),
)]

READS = [
	(f"b1c evaluate_filters: {_n}", f'(lambda D: rerr(lambda: frappe.utils.evaluate_filters(D, {_c})))(frappe.get_doc("M5 Order", "O-10"))', "run") for _n, _c in (
		("a dict that matches", '{"doctype": "M5 Order", "name": "O-10"}'),
		("a dict that does not", '{"name": "O-11"}'),
		("in", '{"name": ["in", ["O-10", "O-11"]]}'),
		("not in", '[["name", "not in", ["O-10"]]]'),
		("with the DocType", '[["M5 Order", "name", "=", "O-10"], ["M5 Order", "docstatus", "<", 2]]'),
		("like", '{"name": ["like", "O-%"]}'),
		("a Filters object", 'frappe.utils.data.Filters({"name": "O-10"}, doctype="M5 Order")'),
		("a list in a list", '{"name": ["in", [["O-10"]]]}'),
		("a field that is not there", '{"b1c_none": ["is", "not set"]}'),
	)
] + [
	(f"b1c rounded {_m}: the ends of 128 bits", f"[rerr(lambda n=n, p=p: frappe.utils.rounded(n, p, {_m!r})) for n in (-2**127, -2**127 + 1, 2**127 - 1) for p in (-2, 0, 2)]", "run")
	for _m in ("Banker's Rounding", "Banker's Rounding (legacy)", "Commercial Rounding")
] + [
	("b1c pdf: the program's version is asked at each call", 'versions1c(lambda: [pdf_facts(frappe.utils.pdf.get_pdf(f"<p>b1c {i}</p>", {"load-error-handling": "ignore"})) for i in range(2)])', "run"),
	# the comparison masks what follows /private/files/, so QA's "qa1c pdf public or unknown image stays" does not see the names
	("b1c pdf: the names of the images that stay", "from frappe.utils.pdf import inline_private_images\n"
		+ """on_disk(lambda: [x.split("/") for x in inline_private_images('<img src="/files/qa1c.png"><img src="/private/files/none.png"><img src="/private/files/qa1c.txt">').split('"')], put={"public/qa1c.png": b"x"})[0]""", "run"),
	("b1c pdf: the program's version, shrinking on", 'versions1c(lambda: pdf_facts(frappe.utils.pdf.get_pdf("<p>b1c</p>", {"load-error-handling": "ignore"}, smart_shrinking=True)))', "run"),
	("b1c pdf: the program's version fails", 'versions1c(lambda: [frappe.utils.pdf.get_wkhtmltopdf_version(), pdf_facts(frappe.utils.pdf.get_pdf("<p>b1c</p>", {"load-error-handling": "ignore"}))], answer=None)', "run"),
	("b1c pdf: an old program", 'versions1c(lambda: [frappe.utils.pdf.get_wkhtmltopdf_version(), frappe.utils.pdf.get_wkhtmltopdf_version()], answer="wkhtmltopdf 0.12.3")', "run"),
	("b1c job: SystemExit is not handled", """import sys
from frappe.utils.background_jobs import execute_job
def leave():
	frappe.db.after_rollback.add(lambda: seen.append("rolled back"))
	sys.exit(3)
seen, logs = [], frappe.db.count("Error Log")
try:
	execute_job(frappe.local.site, leave, None, None, {}, is_async=False)
except SystemExit as e:
	seen.append(e.code)
[seen, frappe.db.count("Error Log") - logs, hasattr(frappe.local, "job")]""", "run"),
]

# Names of other modules that this batch needed and built whole, so that they count too.
_ORD = 'O = frappe.get_doc("M5 Order", "O-10")\n'
FIND1C = """from frappe.core.doctype.file.utils import find_file_by_url
def find1c(path, name=None):
	r = rerr(lambda: find_file_by_url(path, name))
	return [[getattr(r[0], "doctype", None), r[0].name, r[0].file_url, r[0].is_private] if hasattr(r[0], "file_url") else r[0], r[1]]
"""
LOADED = """from frappe.model.document import get_controller
get_controller("File"), get_controller("M5 Order")
as_user(CLERK, lambda: frappe.get_doc("M5 Order", "O-10").has_permission("read"))
frappe.get_meta("M5 Order"), frappe.get_meta("User")
"""
ROW1C = """M, G = frappe.get_meta("M5 Order"), frappe.get_meta("User")
t1c = lambda e: render("{{ " + e + " }}", {"m": M, "g": G, "f": M.fields[0], "clerk": CLERK})
"""
NEIGHBOURS = [(f"b1c {_n}", _c, "run") for _n, _c in (
	("has_website_permission: no hook, a flag, the document's own", _ORD + """r = [frappe.has_website_permission(O), frappe.has_website_permission("O-10", doctype="M5 Order"), frappe.has_website_permission(doctype="M5 Order"), frappe.has_website_permission()]
O.flags.ignore_permissions = True
r.append(frappe.has_website_permission(O))
O.flags.ignore_permissions = False
seen = []
O.__dict__["has_website_permission"] = lambda ptype, user, verbose=False: seen.append([ptype, user, verbose]) or "own"
[r, frappe.has_website_permission(O), frappe.has_website_permission(O, "print", CLERK, True), seen, rerr(lambda: frappe.has_website_permission("b1c-none", doctype="M5 Order"))]"""),
	("has_website_permission: hooks", """import qa_m5
""" + _ORD + """seen, kept = [], frappe.get_hooks
qa_m5.web1c = lambda doc, ptype, user, verbose=False: seen.append([getattr(doc, "name", doc), ptype, user, verbose]) or user != "Guest"
qa_m5.no1c = lambda doc, ptype, user, verbose=False: seen.append("no1c") or 0
def ask(*hooks, **k):
	frappe.get_hooks = lambda hook=None, *a, **kw: {"M5 Order": list(hooks)} if hook == "has_website_permission" else kept(hook, *a, **kw)
	try:
		return rerr(lambda: frappe.has_website_permission(O, **k))
	finally:
		frappe.get_hooks = kept
[ask("qa_m5.web1c"), ask("qa_m5.web1c", user="Guest", ptype="write", verbose=True), ask("qa_m5.web1c", "qa_m5.no1c", "qa_m5.web1c"), ask("qa_m5.none1c"), ask(), seen]"""),
	("is_visible", """from frappe.www.printview import is_visible
def ask(doctype, name, change=None):
	d = frappe.get_doc(doctype, name)
	for k, v in (change or {}).items():
		d.set(k, v)
	return [[df.fieldname, rerr(lambda df=df: is_visible(df, d))] for df in d.meta.fields]
[as_user(u, lambda: [ask("M5 Order", "O-10"), ask("User", "Administrator"), ask("M5 Order", "O-10", {"print_hide": 1, "title": None})]) for u in ("Administrator", CLERK)]"""),
	("get_site_config", """import tempfile
def keys(c):
	return [type(c).__name__, sorted((k, type(v).__name__) for k, v in c.items())]
with tempfile.TemporaryDirectory() as empty:
	site = frappe.local.site_path
	r = [keys(frappe.get_site_config()), keys(frappe.get_site_config(cached=True)), keys(frappe.get_site_config(sites_path=empty)), rerr(lambda: keys(frappe.get_site_config(site_path=empty)))]
	r.append(frappe.get_site_config(cached=True) is frappe.get_site_config(cached=True))
	for name, text in (("site_config.json", '{"b1c": 1, "db_port": "3307", "db_name": "b1c"}'), ("common_site_config.json", '{"b1c": 2, "b1c_common": [1]}')):
		with open(f"{empty}/{name}", "w") as f:
			f.write(text)
	c = frappe.get_site_config(sites_path=empty, site_path=empty)
	r.append({k: c.get(k) for k in ("b1c", "b1c_common", "db_port", "db_name", "db_user", "db_type", "db_host", "db_socket")})
	with open(f"{empty}/site_config.json", "w") as f:
		f.write("{")
	r.append(rerr(lambda: frappe.get_site_config(site_path=empty))[:2])
[x if not isinstance(x, list) else eval(repr(x).replace(empty, "<empty>")) for x in r]"""),
	("get_traceback", """def last(text):
	return [text.splitlines()[:1], text.splitlines()[-2:], "/benches/" in text]
r = [frappe.get_traceback(), frappe.get_traceback(with_context=True)]
try:
	raise frappe.ValidationError("b1c", 2)
except frappe.ValidationError:
	r += [last(frappe.get_traceback()), last(frappe.get_traceback(with_context=True))]
	try:
		{}["b1c"]
	except KeyError:
		r += [last(frappe.get_traceback()), "During handling" in frappe.get_traceback()]
[*r, frappe.get_traceback()]"""),
	("find_file_by_url", """from frappe.core.doctype.file.utils import find_file_by_url
rows = frappe.get_all("File", {"is_folder": 0}, ["name", "file_url", "is_private"], order_by="name", limit=6)
def ask(u):
	return as_user(u, lambda: [[r.is_private, *[rerr(lambda k=k, r=r: getattr(find_file_by_url(r.file_url, **k), "name", None)) for k in ({}, {"name": r.name}, {"name": "b1c-none"})]] for r in rows] + [find_file_by_url("/files/b1c-none.txt"), find_file_by_url("")])
[len(rows) > 0, ask("Administrator"), ask(CLERK), ask("Guest")]"""),
	# The same calls once more, one kind of answer each, with the controllers and the user loaded in SETUP (LOADED): then
	# no process reads `module, custom, is_tree` in the case, and every statement has to be the same.
	("find_file_by_url, loaded: found", FIND1C + """rows = frappe.get_all("File", {"is_folder": 0}, ["name", "file_url"], order_by="name", limit=6)
[len(rows) > 0, [[find1c(r.file_url), find1c(r.file_url, r.name), find1c(path=r.file_url, name=r.name)] for r in rows]]"""),
	("find_file_by_url, loaded: not found", FIND1C + """url = frappe.db.get_value("File", "qa1b-xlsx", "file_url")
[find1c("/files/b1c-none.txt"), find1c("/private/files/b1c-none.txt", "qa1b-xlsx"), find1c(url, "b1c-none"), find1c(url + "x"), find1c("https://b1c.example/x")]"""),
	("find_file_by_url, loaded: without the right to read", FIND1C + """url = frappe.db.get_value("File", "qa1b-xlsx", "file_url")
[[as_user(u, lambda: [find1c(url), find1c(url, "qa1b-xlsx"), find1c("/files/b1c-none.txt")]) for u in (CLERK, "Guest")], find1c(url)]"""),
	("find_file_by_url, loaded: with the right to read", FIND1C + """for n, private, kw in (
	("b1c-f1", 0, {}), ("b1c-f2", 1, {"owner": CLERK}), ("b1c-f3", 1, {}), ("b1c-f4", 1, {"attached_to_doctype": "M5 Order", "attached_to_name": "O-10"}),
	("b1c-f5", 1, {"attached_to_doctype": "M5 Order", "attached_to_name": "b1c-none"}),
):
	sql_file(n, f"/files/{n}.txt", private, **kw)
sql_file("b1c-f6", "/files/b1c-f3.txt", 1, owner=CLERK, creation="2026-12-20 09:00:00")
frappe.db.sql("insert into tabDocShare (name, user, share_doctype, share_name, `read`) values ('b1c-s', %s, 'File', 'b1c-f5', 1)", CLERK)
[as_user(u, lambda: [find1c(f"/files/b1c-f{n}.txt") for n in range(1, 6)]) for u in ("Administrator", CLERK, "Guest")]"""),
	("a row of Meta: get", ROW1C + """[
	*(t1c(f"f.get({a})") for a in (
		"'no_such', 'x'", "'no_such', default='x'", "'no_such', filters='x'", "'no_such', None, None, 'x'", "'no_such', '', default='x'", "'no_such', 0", "'no_such', []", "'no_such', limit=1",
		"key='fieldname'", "'fieldname', 'x'", "'fieldname', limit=2", "'fieldname', default='x'", "'doctype'", "'options', 'x'", "{'fieldname': 'title'}", "{'fieldname': 'title'}, limit=1",
		"'no_such', {'a': 1}", "'no_such', {}, default='x'", "'no_such', {}, 1, 'x'", "'fieldname', {'a': 1}")),
	*(t1c(f"{r}.get('no_such', default='x')") for r in ("m.permissions[0]", "m.fields[-1]", "g.links[0]")),
	frappe.safe_eval("[f.get('no_such', default='x'), f.get('fieldname', default='x'), f.get('no_such', 'x'), f.get('no_such', 0)]", None, {"f": M.fields[0]}),
	script("f = frappe.get_meta('M5 Order').fields[0]\\nr = [f.get('no_such', default='x'), f.get('no_such', filters='x'), f.get('fieldname', limit=2)]\\nf = 0"),
	M.fields[0].get("no_such", default="x"), M.fields[0].get("no_such", 0)]"""),
	("a row of Meta: update", ROW1C + """row = __import__("copy").copy(M.fields[0])
def wrong(**kw):
	try:
		row.update(**kw)
	except TypeError:
		return "TypeError"
[row.update({"label": "b1c", "b1c": 1, "doctype": "b1c", "flags": 2, "_action": 3}) is row, row.update(d={"b1c2": 2}) is row, row.label, row.get("b1c"), row.get("b1c2"), row.doctype, row.get("_action"),
	wrong(label="x"), wrong(), row.label, M.fields[0].label]"""),
	("Meta: get", ROW1C + """[t1c(f"m.get({a})") for a in (
	"'no_such', 'x'", "'no_such', default='x'", "'no_such', filters='x'", "'no_such', None, None, 'x'", "'no_such', '', default='x'", "'no_such', 0", "'no_such', {'a': 1}", "key='name'", "'name', 'x'",
	"'name', limit=1", "'no_such', {}, default='x'")] + [t1c(f"m.get({a}) | map(attribute='fieldname') | list") for a in (
	"'fields'", "'fields', limit=2", "'fields', filters={}, limit=1", "'fields', {'fieldtype': 'Link'}", "'fields', {'fieldtype': 'Link'}, 1", "key='fields', filters={'fieldtype': ['in', ['Int', 'Data']]}, limit=1",
	"'fields', {'fieldtype': ['!=', 'Link']}", "'fields', default='x'", "{'fieldname': 'title'}", "{'fieldtype': 'Link'}, limit=1", "{'fieldname': 'b1c'}")] + [t1c("m.get({'doctype': 'DocPerm'}) | length"), t1c("g.get({'parentfield': ['!=', 'b1c']}) | map(attribute='doctype') | unique | list")]"""),
	("Meta: its other methods by keyword", ROW1C + """[t1c(e) for e in (
	"m.get_field(fieldname='title').label", "m.has_field(fieldname='title')", "m.get_label(fieldname='title')", "m.get_options(fieldname='party')", "m.get_table_fields(include_computed=True) | map(attribute='fieldname') | list",
	"m.get_table_fields(include_computed=False) | length", "m.get_fields_to_fetch(link_fieldname='party') | length", "m.get_fields_to_fetch(link_fieldname=None) | length", "m.get_permissions(parenttype=None) | length",
	"m.get_permissions(parenttype='User') | length", "m.get_permlevel_access(permission_type='write', parenttype=None, user=clerk)", "m.get_permitted_fieldnames(parenttype=None, user=clerk, permission_type='read', with_virtual_fields=False)",
	"m.get_masked_fields(parenttype=None)", "m.as_dict(no_nulls=True).name", "m.as_dict(no_nulls=False).fields | length")]"""),
	("get_max_file_size", """from frappe.core.api.file import get_max_file_size
[with_conf({"max_file_size": v}, lambda: rerr(get_max_file_size)) for v in (None, 0, 5, "7", "x")] + [as_user("Guest", get_max_file_size)]"""),
	("print_language", """from frappe.translate import print_language
def ask(language):
	with print_language(language):
		return [frappe.local.lang, frappe._("Yes"), frappe.local.jenv_unrestricted is None]
before = frappe.local.lang
[ask("de"), ask(None), ask(""), ask(before), ask("b1c"), frappe.local.lang == before]"""),
)]
for _label, _code, _ in NEIGHBOURS:
	if ", loaded: " in _label or _code.startswith(ROW1C):
		SETUP[_label] = LOADED

# What frappe.log_error takes for its title and message (frappe:frappe/utils/error.py:39-100).
LOGS = [(f"b1c log_error: {_n}", _c if _c.startswith("[") else f"logged1c({_c})", "run") for _n, _c in (
	("title and message", '"b1c", "text"'),
	("a list for a message", '"b1c", [1, 2]'),
	("a list for a title", 'title=[1, 2], message="text"'),
	("a list with a line end for a title", 'title=["\\n"], message="text"'),
	("a dict for a title", '{"a": 1}, {"b": [2]}'),
	("a number for a message", '"b1c", 5'),
	("a number for a title", '5, "text"'),
	("a number for a title, no message", "5"),
	("bytes", '"b1c", "h\u00e9".encode()'),
	("bytes for a title", 'b"b1c", "text"'),
	("no title", 'None, "text"'),
	("an empty title", '"", "first\\nlast"'),
	("an empty message", '"b1c", ""'),
	("an empty list for a message", '"b1c", []'),
	("nothing", ""),
	("swapped", '"line 1\\nline 2", "b1c"'),
	("swapped, with a list", '"line 1\\nline 2", ["b1c"]'),
	("a title of several lines alone", '"line 1\\nline 2"'),
	("a long title", '"b1c" * 60, "text"'),
	("a reference", '"b1c", "text", "User", "Administrator"'),
	("a reference that does not exist", 'title="b1c", message="text", reference_doctype="M5 Order", reference_name="none"'),
	("a DocType that does not exist", 'title="b1c", message="text", reference_doctype="B1C None", reference_name="none"'),
	("in an except block", """[1]
try:
	raise frappe.ValidationError("b1c thrown")
except frappe.ValidationError:
	r = [logged1c(), logged1c("b1c"), logged1c("b1c", "text"), logged1c("b1c", [3]), logged1c(None)]
[r[0][0][0], *r[1:], len(r[0][0][2][0][1].splitlines()), r[0][0][1]]"""),
	("in a script", '[script(\'frappe.log_error([1, 2], "b1c")\'), script(\'frappe.log_error("b1c", {"a": [1]})\'), script(\'frappe.log_error(title="b1c")\'), frappe.db.sql("select method, error, fingerprint from `tabError Log` where method=%s or error=%s order by creation", ("b1c", "b1c"))]'),
)]

# A query in the four callback lists of a script's namespace (frappe:frappe/utils/safe_exec.py:715-718).
_Q = 'q = frappe.qb.update("M5 Plain Doc").set("code", "b1c-{0}").where(frappe.qb.Field("name") == "q5b-p1")\n'
_SAME = 'q = frappe.qb.update("M5 Plain Doc").set("code", frappe.qb.Field("code")).where(frappe.qb.Field("name") == "q5b-p1")\n'
CALLBACKS = [(f"b1c callback of a script {_n}", f"[script({_c!r}), code1()]", "run") for _n, _c in (
	(1, _Q.format(1) + "frappe.db.after_rollback.add(q.run)\nfrappe.db.rollback()"),
	(2, _Q.format(2) + "frappe.db.before_rollback.add(q.run)\nfrappe.db.rollback()"),
	(3, _Q.format(3) + "frappe.db.before_rollback.add(q.walk)\nfrappe.db.rollback()"),
	(4, _Q.format(4) + "def back():\n\tfrappe.db.rollback()\nfrappe.db.before_rollback.add(q.run)\nback()"),
	(5, _Q.format(5) + "def back():\n\tfrappe.db.rollback()\nfrappe.db.before_rollback.add(q.walk)\nback()"),
	(6, _Q.format(6) + "def write(q=q):\n\tq.run()\nfrappe.db.before_rollback.add(write)\nfrappe.db.rollback()"),
	(7, _Q.format(7) + "frappe.db.after_rollback.add(q.run)\nfrappe.db.rollback()\nq.run()"),
)]
COMMITTING = [(f"b1c callback of a script {_n}", f"[script({_c!r}), code1()]", "run") for _n, _c in (
	(8, _SAME + "frappe.db.before_commit.add(q.run)\nfrappe.db.commit()"),
	(9, _SAME + "frappe.db.after_commit.add(q.run)\nfrappe.db.commit()"),
)]

# QA's section 4.2: what the batch finishes first, then what waits for the File, website and print batches.
_GROUPS = (
	*(getattr(_qa, _g) for _g in ("JINJA_NAMES", "JINJA_APPS", "RENDER", "NAMESPACE", "PATHS", "ERRORS", "HOOKS", "ISOLATION",
		"EVAL_APPS", "EVAL_RULES", "GLOBALS", "SCRIPT", "SEC_JINJA", "SEC_CODE", "SEC_URL")),
	RECURSION, READS, NEIGHBOURS, WRITES, MORE, LOGS, CALLBACKS, COMMITTING,
	*(getattr(_qa, _g) for _g in ("WRITES", "SCRIPT_WRITES", "OAUTH", "GET", "PDF", "SEC_PDF",
		"SAVE", "REMOVE", "SEC_FILE", "ROUTE", "PRINT", "PDF_REAL")),
)
CASES = [c for g in _GROUPS for c in g]
_LIST = [v for v in vars(_qa).values() if isinstance(v, list)]
assert sum(map(len, _LIST)) == sum(1 for c in CASES if c[0].startswith("qa1c ")), "a group of QA's is missing"
CASES = [c for case in CASES for c in ([case, (f"{case[0]} [warm]", *case[1:])] if case[0] in _qa.COLD_WARM else [case])]
assert len({c[0] for c in CASES}) == len(CASES), "duplicate label"


def _bound(code):
	"""The names that code binds in its own scope, but for imports. All cases of a run share one scope, so a case that
	binds the name of a helper takes it away from every case after it."""
	names, nodes = set(), [_ast.parse(code)]
	while nodes:
		for node in _ast.iter_child_nodes(nodes.pop()):
			if isinstance(node, (_ast.FunctionDef, _ast.ClassDef)):
				names.add(node.name)
			elif isinstance(node, _ast.Name) and not isinstance(node.ctx, _ast.Load):
				names.add(node.id)
			elif not isinstance(node, (_ast.Lambda, _ast.ListComp, _ast.SetComp, _ast.DictComp, _ast.GeneratorExp)):
				nodes.append(node)
	return names


SETUP.update(_qa.SETUP)
_HELPERS = _bound(PRELUDE)
for _label, _code, *_ in CASES:
	assert not _HELPERS & _bound(f"{SETUP.get(_label, '')}\n{_code}"), f"{_label}: binds the name of a helper"
ALL_STATEMENTS = set()
LIFECYCLE = {c[0] for c in (*WRITES, *MORE, *LOGS, *CALLBACKS, *COMMITTING)} | _qa.LIFECYCLE_QA
# The cases that write have a run of their own, after the reading ones: tools/utils1c_writes_corpus.py. Those
# that commit come last there. QA's three were found in the recorded statements of a run of stock against stock:
# no other case sends a commit or DDL.
COMMITS = ("qa1c write: commit and rollback", "qa1c script add_index", "qa1c file committed: saved, removed, gone from disk",
	*(c[0] for c in COMMITTING))
# These write rows as well, by the same record, and compare every statement, so LIFECYCLE does not name them.
# (The reading cases change nothing but System Settings' allow_error_traceback, for `tb`, inside the transaction.)
ALSO_WRITE = {
	*(c[0] for c in _qa.OAUTH), *(c[0] for c in _qa.SEC_FILE), *(f"{k} [warm]" for k in _qa.COLD_WARM),
	"qa1c file get: by row name and by file name", "qa1c file get: rows that point nowhere",
	"qa1c pdf page size from Print Settings", "qa1c pdf private image",
	"qa1c print request for quotation", "qa1c print a Print Format",
	"b1c find_file_by_url, loaded: with the right to read",
}
assert set(COMMITS) <= LIFECYCLE and ALSO_WRITE <= {c[0] for c in CASES}
ALL_CASES = CASES
WRITING = [c for c in ALL_CASES if c[0] in LIFECYCLE | ALSO_WRITE and c[0] not in COMMITS] + [c for c in ALL_CASES if c[0] in COMMITS]
CASES = [c for c in ALL_CASES if c[0] not in LIFECYCLE | ALSO_WRITE]
assert len(CASES) + len(WRITING) == len(ALL_CASES)
# db-diff compares both sites before and after the run (System Settings, the rows and content of every table,
# indexes, files). {table: why it may change}: none may.
STATE_CHECK = {}
AFTER_CASE = "clean_myisam1c()"
# rename_doc and sync_user_settings read this shared hash (docs4b_corpus.py).
for _label, *_ in WRITES:
	if "rename" in _label or "user_settings" in _label:
		FORGET[_label] = ["_user_settings"]
# QA's BEFORE_CASE_1C ends it: 5b leaves frappe.local.request at None, and stock's cookie and router code
# then takes the wrong branch.
BEFORE_CASE = _1b.BEFORE_CASE + (
	"; frappe.local.flags.update(in_render_safe_exec=0, in_safe_exec=0)"
	"; frappe.local.jenv_restricted = frappe.local.jenv_unrestricted = None; frappe.local.form_dict = frappe._dict(); frappe.local.debug_log = []; frappe.local.lang = 'en'; hasattr(frappe.local, 'request') and delattr(frappe.local, 'request')"
)
