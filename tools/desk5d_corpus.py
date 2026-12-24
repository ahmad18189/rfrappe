"""The corpus of tools/db-diff for BOT-03 batch 5d (desk query reports: running, filtering, exporting,
the Report and Prepared Report controllers): `tools/db-diff --corpus desk5d_corpus`.

Same format and rules as tools/desk5c_corpus.py, whose PRELUDE, WARM, normalise and BEFORE_CASE this one
extends. The cases are QA's independent list (internal/qa5d-cases.md in Rbench, labels `qa5d `, copied
verbatim into tools/desk5d_qa_cases.py) with the builder's own (labels `b5d `). QA's harness helpers (its
section 0.5) are the PRELUDE's last part (tools/desk5d_qa_prelude.py, verbatim): `seed5d` inserts every report
by SQL in the case's own transaction, `drop5d` removes what a rollback leaves (keys, files).

COLD_WARM: a case runs cold (`cold5d()` before its SETUP), then warm (`... [warm]`, without it).

normalise: desk5c's, plus:
- the IN lists that `get_data_for_custom_report` (frappe:frappe/desk/query_report.py:955) and
  `get_link_titles` (frappe:frappe/desk/link_title.py:39) build from a set, sorted (QA 0.6).
- the reads RFrappe's document lifecycle sends around the insert of an Error Log are left out, on both sides
  (`_ERROR_LOG_READS`, batch-4a-deviations.txt; the same reads as batch-5c-deviations.txt, 8). A report that
  fails logs an error, so the other way, LIFECYCLE, would compare none of the report's own reads in the cases
  that matter most. The Error Log's INSERT and every other statement are compared by full text.
RecursionError cases (RECURSION) compare the value only: the number of statements is the depth of Python's stack.
"""

import json as _json
import os as _os
import re as _re
import sys as _sys

_HERE = _os.path.dirname(_os.path.abspath(__file__))
_sys.path.insert(0, _HERE)
import desk5c_corpus as _5c  # noqa: E402

try:
	import desk5d_qa_cases as _qa
except ModuleNotFoundError:
	_qa = None

SCRATCH = _5c.SCRATCH
LOCK_WAIT = _5c.LOCK_WAIT
DUPLICATE = _5c.DUPLICATE
FORGET = {}
keep = _5c.keep

_NAMES = _re.compile(r"((?:`tab[A-Za-z0-9 ]+`\.)?`name` IN \()((?:'(?:[^'\\]|\\.)*'(?:, ?)?)+)\)", _re.I)
_HOOK_TABLES = "Server Script|Flow Trigger|Webhook|Automation Flow|Assignment Rule|User Type|Milestone Tracker"
_ERROR_LOG_READS = _re.compile(
	rf"select `name` from `tab(?:{_HOOK_TABLES})` where [^\"]*'Error Log'[^\"]* limit 1"
	rf"|select table_name from information_schema\.tables where table_schema=database\(\) and table_name='tab(?:{_HOOK_TABLES})'"
	r"|select `follow_created_documents` from `tabUser` where `name`='[^']*'"
)
RECURSION = set()


def normalise(text):
	"""desk5c_corpus.normalise, and what the module's docstring adds to it."""

	def items(m):
		return m.group(1) + ", ".join(sorted(_re.findall(r"'(?:[^'\\]|\\.)*'", m.group(2)))) + ")"

	rec = _json.loads(_NAMES.sub(items, _5c.normalise(text)))
	if "statements" in rec:
		rec["statements"] = [s for s in rec["statements"] if not _ERROR_LOG_READS.fullmatch(s)]
		if rec["label"] in RECURSION:
			rec["statements"] = []
	return _json.dumps(rec)


with open(_os.path.join(_HERE, "desk5d_qa_prelude.py")) as _f:
	_QA_PRELUDE = _f.read()

PRELUDE = _5c.PRELUDE + _QA_PRELUDE + '''

_drop5d = drop5d

def drop5d():
	"""QA's, and the request's own copies of the reports: QA's finds them by stock's `document_cache` keys in
	Redis, which RFrappe never writes (decision 0005, item 2)."""
	_drop5d()
	for name in REPORTS:
		forget("document_cache::Report::" + name)

def metas5d():
	"""The metadata of the cases' DocTypes in this process: a case that reads one uncached makes every RFrappe
	worker read it again after its rollback (decision 0007, B1), and the next case does not start with that. A
	cold case and its [warm] run do."""
	for dt in ("Report", "Report Column", "Report Filter", "Has Role", "Custom Role", "Error Log", "File", "Access Log", "DocShare",
			PD, OD, PR, SD, "M5 Perm Item", "M5 Order", "M5 Tree", "M5 Form Label", "User", "Role", "ToDo", "Notification", "Gender", "Module Def"):
		frappe.get_meta(dt)
	docs5d()

def docs5d():
	"""The documents both sides keep and a case before this one may have dropped: stock's copies are in Redis,
	RFrappe's with the request (decision 0005, item 2). A cold case and its [warm] run start without them, and show
	the difference."""
	frappe.db.get_tables()
	frappe.get_system_settings("country")
	users = ["Administrator", "Guest", CLERK, CLERK2, OTHER, WEB, "m5-tree@example.com"]
	for dt, names in (("System Settings", ["System Settings"]), ("Module Def", ["QA M5", "Desk", "Core"]), ("User", users), ("Notification Settings", users)):
		for name in names:
			try:
				frappe.get_cached_doc(dt, name)
			except frappe.DoesNotExistError:
				frappe.clear_messages()
	for user in users[:-1]:
		frappe.get_roles(user)
		frappe.permissions.get_user_permissions(user)
		as_user(user, frappe.desk.notifications.get_notification_config)
'''

WARM = _5c.WARM + '''
for _dt in ("Report", "Report Column", "Report Filter", "Doctype To Sync", "Has Role", "Custom Role", "Prepared Report", "File", "Access Log",
		"Error Log", "DocShare", "M5 Owner Doc", "M5 Perm Ref", "M5 Search Doc", "Print Format", "DuckDB Sync", "Letter Head"):
	frappe.get_meta(_dt)
	try:
		frappe.model.document.get_controller(_dt)
	except NotImplementedError:
		pass
for _u in ("Administrator", CLERK, CLERK2, OTHER, WEB, "Guest"):
	frappe.get_roles(_u)
	frappe.permissions.get_user_permissions(_u)
	as_user(_u, lambda: frappe.db.get_value("User", _u, "name"))
for _l in ("en", "de"):
	in_lang(_l, lambda: (frappe._("Total"), frappe.format(1.5, "Float")))
'''

SETUP, COLD_WARM, ALL_STATEMENTS, LIFECYCLE_QA = {}, set(), set(), set()

_USERS = '("Administrator", CLERK, OTHER, "Guest")'

# ---- functions without a database ---------------------------------------------------------------
FUNCTIONS = [
	("b5d get_column_as_dict",
	 '[out(lambda: qr.get_column_as_dict(c)) for c in ("Name", "Name:Data", "Name:Link/M5 Perm Doc", "Name:Link/M5 Perm Doc:120", "Two Words::80", ":Data:1:2", "", "A:Link/B/C",'
	 ' "A:/", {"label": "Only Label"}, {"fieldname": "x", "label": "X", "extra": [1]}, {"fieldname": None}, {}, None, 5, [("fieldname", "z")])]', "run"),
	("b5d get_columns_dict",
	 '[out(lambda: qr.get_columns_dict(c)) for c in (["Name:Data", {"fieldname": "x"}, {"label": "Two Words"}], [], ["A", "A"], None, ["A:b/c/d"])]', "run"),
	("b5d normalize_result",
	 'C = [{"fieldname": "a"}, {"fieldname": "b"}]\n'
	 '[out(lambda: qr.normalize_result(r, c)) for r, c in (([[1, 2], (3, 4)], C), ([(1, 2, 3)], C), ([[1]], C), ([{"a": 1}, [2, 3]], C), ([], C), (None, C), (((1, 2),), C),'
	 ' ([[1, 2]], [{"fieldname": "a"}, {"fieldname": "a"}]), ([[1, 2]], []), ([[1, 2]], [{"label": "x"}]), ([], [{"label": "x"}]), ([[1, 2], None], C))]', "run"),
	("b5d add_total_row dicts",
	 'import datetime as D, decimal\n'
	 'C = [{"fieldname": "n", "fieldtype": "Data"}, {"fieldname": "i", "fieldtype": "Int"}, {"fieldname": "f", "fieldtype": "Float"}, {"fieldname": "p", "fieldtype": "Percent"},'
	 ' {"fieldname": "t", "fieldtype": "Time"}, {"fieldname": "u"}, {"fieldname": "c", "fieldtype": "Link", "options": "Currency"}, {"fieldname": "k", "fieldtype": "Check"}, {"fieldname": "d", "fieldtype": "Duration"}, {"fieldname": "l", "fieldtype": "Link", "options": "User"}]\n'
	 'R = lambda: [{"n": "a", "i": 1, "f": "1,5", "p": 50, "t": D.timedelta(hours=1), "u": 2, "c": "INR", "k": 1, "d": 60, "l": "x"},'
	 ' {"n": "b", "i": None, "f": decimal.Decimal("2.25"), "p": None, "t": None, "u": 2.5, "c": "USD", "k": 1, "d": 5}, {}, {"i": True, "u": "x", "parent": "a", "p": 10}]\n'
	 '[out(lambda: qr.add_total_row(R(), C)), out(lambda: qr.add_total_row(R(), C, is_tree=True, parent_field="parent")), out(lambda: qr.add_total_row(R(), C, None, True)), out(lambda: qr.add_total_row([], C)),'
	 ' out(lambda: qr.add_total_row([], [])), out(lambda: qr.add_total_row(R(), [])), out(lambda: qr.add_total_row([{"a": 1}, [2]], [{"fieldname": "a"}]))]', "run"),
	("b5d add_total_row lists",
	 'import datetime as D\n'
	 'R = lambda: [["a", 1, 2.5, 10, "INR"], ("b", 3, None, 30, "USD"), ["c"]]\n'
	 '[out(lambda: qr.add_total_row(R(), c)) for c in (["Name", "I:Int", "F:Float", "P:Percent", "C:Link/Currency"], ["Name:Int", "I", "F", "P:Percent:50", "C"], ["Name:", "I:", "F:Float/x", "P:Percent/x:1", "C:Data"],'
	 ' ["N:Duration", "I:Int"], ["N:Date/x", "I:Int/a/b"], [{"fieldname": "n", "fieldtype": "Date"}, "I:Currency"])]'
	 ' + [out(lambda: qr.add_total_row([["d-a", 1, "INR"], ["d-b", 2, "x"]], ["name", "amount", "nofield"], frappe.get_meta(PD))),'
	 ' out(lambda: qr.add_total_row([[D.timedelta(hours=1)], ["x"]], ["T:Time"])), out(lambda: qr.add_total_row([[1], [2]], [None])), out(lambda: qr.add_total_row(((1,), (2,)), ["A:Int"]))]', "run"),
	("b5d get_linked_doctypes",
	 'L = lambda f, o, **k: {"fieldname": f, "fieldtype": "Link", "options": o, **k}\n'
	 '[out(lambda: qr.get_linked_doctypes(c, d)) for c, d in (([L("a", "User"), L("b", "User"), L("c", "Role")], [{"a": "x", "b": "y", "c": None}]), ([L("a", "User"), L("b", "User")], [{"a": "x"}]),'
	 ' ([L("a", "User")], [["x"], ["y"]]), ([L("a", "User"), "B:Link/Role"], [["", "y"]]), ([L("a", "User", ignore_user_permissions=1)], [{"a": 1}]), ([{"fieldname": "a", "fieldtype": "Link"}], [{"a": 1}]),'
	 ' ([L("a", "User")], []), ([], [{"a": 1}]), ([L("a", "User")], [None, {}, {"a": 1}, {"z": 1}]), ([L("a", "User")], ["ab"]), ([L("a", "User")], [("a", 1), {"a": 5}]), ([L("a", "User")], None))]', "run"),
	("b5d get_user_facing_error",
	 'T = "Traceback (most recent call last):\\n  File x\\nfrappe.exceptions.ValidationError: "\n'
	 '[out(lambda: qr.get_user_facing_error(t, k)) for k in (False, True) for t in (None, "", "one line: here", T + "a <b>bold</b>&amp; b", T + "a<br>b<BR />  c   d", T, "x\\nNoColon", T + "a: b: c",'
	 ' "  lead\\n  ValueError: &lt;i&gt; <script>x</script> ", "a\\r\\nE: x\\x1cy", "\\n\\n")]', "run"),
	("b5d ljust_list", 'from frappe.core.utils import ljust_list as f\na = [1]\n[out(lambda: f(a, 3)), a, out(lambda: f((1, 2), 1)), out(lambda: f({"x": 1}, 2, "f")), out(lambda: f("ab", 4)), out(lambda: f(None, 1)), out(lambda: f([], "2")), f(a, 1) is a]', "run"),
	("b5d csv params and bytes",
	 'from frappe.desk import utils as du\n'
	 'forms = [{}, {"csv_delimiter": ";", "csv_quoting": "0", "csv_decimal_sep": ","}, {"csv_delimiter": "ab"}, {"csv_delimiter": ""}, {"csv_delimiter": None}, {"csv_quoting": "x", "csv_decimal_sep": None}, {"csv_quoting": 3}, {"csv_quoting": 9}, {"csv_delimiter": "\\n"}]\n'
	 'D = [["a", 1, 1.5, None, True, "=1+1", "-x", "a\\"b", "l\\nf", "é", -1.5, 10.0], [], ["\\t x", 1e30, "1.5"]]\n'
	 'r = []\n'
	 'for f in forms:\n'
	 '    f = frappe._dict(f, keep=1)\n'
	 '    p = out(lambda: du.pop_csv_params(f))\n'
	 '    q = dict(p[0]) if isinstance(p[0], dict) else {}\n'
	 '    r.append([p, dict(f), out(lambda: du.get_csv_bytes(D, q)) if q else None, q])\n'
	 'r + [out(lambda: du.get_csv_bytes([[1]], {})), out(lambda: du.get_csv_bytes(["ab"], {"delimiter": ","})), out(lambda: du.get_csv_bytes([[1]], {"nope": 1})), out(lambda: du.apply_csv_decimal_sep([[1.5]], ".")), out(lambda: du.apply_csv_decimal_sep([[1.5, "1.5", 2]], ""))]', "run"),
	("b5d provide_binary_file", 'from frappe.desk.utils import provide_binary_file as f\n[left5d(lambda: f("Name", "csv", b"x")), left5d(lambda: f("a/b \\xe9", None, None))]', "run"),
	("b5d valid_report_name, format_filter_value",
	 '[qr.valid_report_name("a" * 100, "b" * n) for n in (99, 100)] + [out(lambda: qr.format_filter_value(v)) for v in ([1, None, "a", b"x"], [], "a", None, 5, (1, 2), {"a": 1})]', "run"),
	("b5d format_fields",
	 'import datetime as D\n'
	 'cols = [{"fieldname": "d", "fieldtype": "Duration"}, {"fieldname": "c", "fieldtype": "Currency", "precision": 1}, {"fieldname": "c2", "fieldtype": "Currency"}, {"fieldname": "dt", "fieldtype": "Date"}, {"fieldname": "ts", "fieldtype": "Datetime"}, {"fieldname": "l", "fieldtype": "Link"}, {"fieldname": "y", "fieldtype": "Dynamic Link"}, {"fieldname": "x"}]\n'
	 'rows = lambda: [{"d": 3661, "c": 1.26, "c2": 1.26, "dt": D.date(2026, 1, 2), "ts": D.datetime(2026, 1, 2, 3, 4, 5), "l": "\'q\'", "y": "\'", "x": "\'q\'"}, {}, [90, 2.25, 2.25, "2026-01-02", "2026-01-02 01:02:03", "a", 5, None], {"d": 0, "l": 7}]\n'
	 'r = []\n'
	 'for f in (None, "CSV", "Excel"):\n'
	 '    data = frappe._dict(columns=cols, result=rows())\n'
	 '    r.append([out(lambda: qr.format_fields(data, f)), data])\n'
	 'bad = [out(lambda: qr.format_fields(frappe._dict(columns=[c], result=[v]))) for c, v in ((cols[0], (5,)), (cols[5], ("a",)), (cols[5], ("\'a\'",)), (cols[1], ["x"]), (cols[1], (5,)), (cols[0], []), (None, []))]\n'
	 'r + bad', "run"),
	("b5d build_xlsx_data",
	 'import datetime as D, decimal\n'
	 'cols = [col5d("a", width=120), col5d("h", "Data", hidden=1, width="55"), col5d("b", "Int"), {"fieldname": "nolabel", "label": None}]\n'
	 'rows = lambda: [{"a": "x", "h": 1, "b": 2, "indent": 1}, {"A": "by label", "indent": "2"}, ["t", "u", 3, None], {"a": decimal.Decimal("1.5"), "b": [1], "nolabel": D.timedelta(1), "indent": None}, {"a": None}]\n'
	 'def go(**kw):\n'
	 '    data = frappe._dict(columns=cols, result=rows(), applied_filters=kw.pop("applied", None), filters={"f": 1}, report_name=kw.pop("name", None), add_total_row=kw.pop("total", None))\n'
	 '    return warned(lambda: (lambda r: [r[0], r[1], r[2]])(qr.build_xlsx_data(data, **kw)))\n'
	 '[go(), go(include_indentation="1"), go(include_hidden_columns=1), go(applied={"A": "x", "B": [1, 2], "C": "", 5: 0.5}, include_filters="1"), go(applied={"A": ""}, include_filters=1), go(applied={"A": "x"}),'
	 ' go(visible_idx=[0, 2]), go(visible_idx=[4, 3, 2, 1, 0]), go(visible_idx=[9], ignore_visible_idx=True), go(ignore_visible_idx=True), go(build_styles=True), go(build_styles=True, include_indentation=1, total=1, applied={"A": "x"}, include_filters=1), go(build_styles=True, name="Q5D Missing")]', "run"),
	("b5d append_totals_row",
	 'from frappe.desk.reportview import append_totals_row as f\n'
	 'src = [["a", 1, 2.5, None, True], ("b", 2, None, 3, True)]\n'
	 '[out(lambda: f(src)), src, out(lambda: f(())), out(lambda: f([[1, 2]])), out(lambda: f([["a"], ["b", 1]])), out(lambda: f([[]])), out(lambda: f(None)), out(lambda: f((("a", 1),)))]', "run"),
	("b5d parse_field and get_field_info",
	 'from frappe.desk.reportview import parse_field, get_field_info\n'
	 'F = ["name", "`tabM5 Perm Doc`.`amount`", "`tabM5 Perm Item`.`code` as c", "`tabM5 Perm Doc`.name", "count(name) as n", "sum(`tabX`.`y`)", {"COUNT": "name", "as": "n"}, {"as": "n", "SUM": "x"}, "owner", "creation", "nofield", "`tabM5 Perm Item`.`name`",'
	 ' "a.b.c.d", ".x", "ab.c", "max(name)", "`amount`", "ref"]\n'
	 '[[out(lambda: parse_field(f)) for f in [*F, None, 5, "", {}, {"as": "x"}]], out(lambda: get_field_info(F, PD)), out(lambda: get_field_info([{"as": "x"}], PD)), out(lambda: get_field_info(["`tabNo Such`.`x`"], PD)),'
	 ' in_lang("de", lambda: out(lambda: get_field_info(["name", "owner", "`tabM5 Perm Doc`.`amount`"], PD)))]', "run"),
	("b5d _reorder_by_visible_names",
	 'from frappe.desk.reportview import _reorder_by_visible_names as f\n'
	 'R = [("a", 1), ("b", 2), ("a", 3)]\n'
	 '[out(lambda: f(R, fields, "X", names)) for fields in (["name", "x"], ["`tabX`.`name`"], ["`tabY`.`name`"], [{"a": 1}, "name"], []) for names in (["b", "a", "a", "a", "z"], ["a"], [])]', "run"),
	("b5d handle_duration",
	 'from frappe.desk.reportview import handle_duration_fieldtype_values as f\n'
	 '[out(lambda: f(PD, [["Sr", "Amount"], [1, 60], [2, None]], fs)) for fs in (["amount"], ["count(name)"], ["`tabUser`.`name`"])]', "run"),
	("b5d translate_report_data",
	 '[in_lang("de", lambda: out(lambda: qr.translate_report_data(d, t))) for d, t in (([{"a": "Yes", "b": 1}, {"a": "No"}], False), ([{"a": "Yes"}, {"a": "No"}], True), ([{"a": "Yes"}, ["Yes"]], True), ([["Yes"]], False), ([], True))]', "run"),
	("b5d monitor", 'import frappe.monitor as m\n[out(lambda: m.add_data_to_monitor(a=1)), out(m.get_trace_id)]', "run"),
]

# ---- who may open a report, and what `run` answers ----------------------------------------------
_REPORTS = 'list(REPORTS)'
OPEN = [
	("b5d get_report_doc of every report",
	 'def show(r):\n'
	 '    d = r[0]\n'
	 '    return [d.name, d.report_type, d.get("custom_report"), d.get("is_custom_report"), d.custom_columns, d.custom_filters, d.prepared_report, len(d.filters), len(d.columns)] if hasattr(d, "doctype") else r\n'
	 f'[[n, u, as_user(u, lambda: show(out(lambda: qr.get_report_doc(n))))] for n in {_REPORTS} if "Loop" not in n for u in {_USERS}]', "run"),
	("b5d get_reference_report",
	 f'[[n, out(lambda: qr.get_reference_report(frappe.get_doc("Report", n)).name)] for n in {_REPORTS} if "Loop" not in n]', "run"),
	("b5d a loop of custom reports",
	 'def go(fn):\n'
	 '    import sys\n'
	 '    old = sys.getrecursionlimit(); sys.setrecursionlimit(200)\n'
	 '    try:\n        return type(out(fn)[0]).__name__, (out(fn)[0] if not hasattr(out(fn)[0], "doctype") else None)\n'
	 '    finally:\n        sys.setrecursionlimit(old)\n'
	 'def cls(fn):\n'
	 '    try:\n        fn()\n    except RecursionError as e:\n        return type(e).__name__\n'
	 '    except Exception as e:\n        return type(e).__name__\n'
	 '[cls(lambda: qr.get_report_doc("Q5D Loop A")), cls(lambda: qr.get_reference_report(frappe.get_doc("Report", "Q5D Loop B"))), cls(lambda: qr.run("Q5D Loop A"))]', "run"),
	("b5d run every report",
	 f'[[n, u, rp(n, user=u)] for n in {_REPORTS} if "Loop" not in n and "Stored" not in n for u in {_USERS}]', "run"),
	("b5d run with filters",
	 '[rp("Q5D Query Cols", f, u) for u in ("Administrator", CLERK) for f in ({"least": 15}, json.dumps({"least": 15}), {"least": 15, "ref": "ref-a"}, {"least": 15, "ref": "ref-c"}, {"least": 15, "ref": "gone"}, {"least": 100}, {}, "", "{}", {"least": "x\'y"}, "junk")]', "run"),
	("b5d run a missing report", '[rp(n, f) for n in ("Q5D Missing", "", None) for f in (None, {"a": 1})]', "run"),
	("b5d js_filters",
	 '[rp("Q5D Script", {"who": w}, CLERK, js_filters=j) for w in ("ref-a", "ref-c", "gone", None, "") for j in ([{"fieldname": "who", "fieldtype": "Link", "options": PR}], json.dumps([{"fieldname": "who", "fieldtype": "Link", "options": PR}]), [{"fieldname": "who", "fieldtype": "Data"}], "", "[]")]', "run"),
	("b5d run: the answers a script can give",
	 'C = [col5d("name", "Link", PD), col5d("amount", "Int")]\n'
	 'A = {"none": None, "empty": [], "columns only": [C], "tuple": (C, [{"name": "d-a", "amount": 1}]), "lists": (C, [["d-a", 1], ["d-b", 2]]), "strings": (["Name:Link/M5 Perm Doc", "Amount:Int"], [["d-a", 1]]),'
	 ' "all six": (C, [["d-a", 1]], "msg", {"chart": 1}, [{"value": 1}], True), "seven": (C, [], 1, 2, 3, 4, 5), "short row": (C, [["d-a"]]), "dict": {"columns": C}, "no columns": (None, [{"name": "d-a"}]), "no fieldname": ([{"fieldtype": "Int"}], []),'
	 ' "blank rows": (C, [{}, {"name": None}, {"name": ""}, {"name": "no such"}])}\n'
	 '[[k, r, u, says(v, r, user=u)] for k, v in A.items() for r in ("Q5D Script", "Q5D Total") for u in ("Administrator", CLERK)]', "run"),
	("b5d run: skip_total_row, translate_data, message",
	 'C = [col5d("name"), col5d("amount", "Int")]\n'
	 'rows = lambda: [{"name": "Yes", "amount": 1}, {"name": "No", "amount": 2}]\n'
	 '[in_lang(l, lambda: says(lambda f: (C, rows(), None, None, None, s), "Q5D Total", f)) for l in ("en", "de") for s in (None, False, True, 1) for f in (None, {"translate_data": 1}, {"translate_data": 0}, [["a"]])]', "run"),
	("b5d run: the arguments a caller passes",
	 'q = frappe._dict(is_tree=True, parent_field="ref")\n'
	 '[rp("Q5D Total", **kw) for kw in ({"is_tree": True, "parent_field": "ref"}, {"is_tree": True}, {"user": CLERK}, {"ignore_prepared_report": "true"}, {"are_default_filters": "false"}, {"custom_columns": "[]"}, {"custom_columns": []}, {"custom_columns": "x"}, {"nope": 1})]', "run"),
	("b5d run: custom columns",
	 'def cc(**k):\n    return {"fieldname": "amount-M5 Perm Doc", "label": "Amount", "fieldtype": "Int", "doctype": PD, "link_field": {"fieldname": "name"}, "insert_after_index": 0, **k}\n'
	 'R = {"fieldname": "title", "label": "Ref title", "fieldtype": "Data", "doctype": PR, "link_field": "ref", "insert_after_index": 1}\n'
	 '[[u, i, rp("Q5D Script", user=u, custom_columns=c)] for u in ("Administrator", CLERK) for i, c in enumerate(([cc()], [cc(fieldname="phone-M5 Perm Doc")], [cc(fieldname="secret-x", link_field="name")], [R], [R, cc()], [cc(link_field={"fieldname": "nope"})],'
	 ' [cc(link_field=None)], [cc(doctype="M5 Order")], [cc(fieldname="nofield")], [cc(insert_after_index=99)], [cc(insert_after_index=-1)], [{"fieldname": "x", "insert_after_index": 0}], [{"label": "x"}], [cc(ignore_user_permissions=1)]))]', "run"),
	("b5d get_data_for_custom_field",
	 f'[[u, d, f, n, as_user(u, lambda: out(lambda: qr.get_data_for_custom_field(d, f, n)))] for u in {_USERS} for d, f, n in ((PD, "amount", None), (PD, "phone", ["d-a", "d-b", "hp-denied"]), (PD, "secret", json.dumps(["d-a"])), (PD, "amount", "[]"), (PR, "title", ["ref-a", "ref-c"]), ("M5 Order", "title", None), (PD, "nope", None), (PD, "amount", "junk"))]', "run"),
	("b5d get_filtered_data",
	 'C = [col5d("name", "Link", PD), col5d("ref", "Link", PR), col5d("other_ref", "Link", PR, ignore_user_permissions=1), col5d("owner", "Link", "User"), col5d("phone")]\n'
	 'D = lambda: [{"name": n, "ref": r, "owner": o, "phone": "5551234567"} for n, r, o in (("d-a", "ref-a", CLERK), ("d-b", "ref-b", "Administrator"), ("d-c", "ref-c", CLERK), ("d-empty", None, None), ("gone", "gone", "gone"), (None, None, None))] + [{}]\n'
	 'def go(u, dt, c, d, session=None):\n'
	 '    return as_user(session or u, lambda: out(lambda: qr.get_filtered_data(dt, c, d, u)))\n'
	 '[[u, go(u, PD, C, D()), go(u, OD, C, D()), go(u, PD, C[1:2], D()), go(u, PR, C, D()), go(u, PD, C, []), go(u, "M5 Order", C, D()), go(u, PD, C, [["d-c", "ref-c", 1, 2, 3]]), go(u, PR, C, [["d-c", "ref-c", 1, 2, 3], ["d-a", "ref-a", 1, 2, 3]]), go(u, PD, C, D(), "Administrator"), go(u, PD, C, D(), CLERK)]'
	 f' for u in {_USERS}]', "run"),
	("b5d get_filtered_data: Link columns without a DocType",
	 'def go(u, options):\n    return as_user(u, lambda: [out(lambda: qr.get_filtered_data(PD, [{"fieldname": "a", "fieldtype": "Link", "options": options}], [{"a": "x"}], u)), mlog()])\n'
	 'import frappe.desk.reportview as rv\n'
	 '[[u, o, go(u, o), as_user(u, lambda: [out(lambda: rv.build_match_conditions(o, u)), out(lambda: rv.get_match_cond(o, False)), mlog()])] for u in ("Administrator", CLERK, OTHER) for o in (None, "", 5, "Q5D Nope", "a`b")]', "run"),
	("b5d has_match with an owner rule",
	 'cd = qr.get_columns_dict([col5d("name", "Link", OD), col5d("owner", "Link", "User"), col5d("ref", "Link", PR)])\n'
	 '[as_user(CLERK, lambda: out(lambda: qr.has_match(row, ld, mf, OD, io, cd, CLERK))) for row in ({"name": "own-admin", "owner": CLERK, "ref": "ref-c"}, {"name": "own-admin", "owner": "x", "ref": "ref-a"}, {}, None, {"ref": "ref-c"})'
	 ' for ld in ({OD: "name", "User": "owner", PR: "ref"}, {PR: "ref"}) for mf in ({OD: [{PR: ["ref-a"]}]}, {PR: [{PR: ["ref-b"]}, {PR: ["ref-a"]}], OD: [{}]}, {OD: []}) for io in (0, 1)]', "run"),
	("b5d has_unrestricted_read_access",
	 f'[[u, d, out(lambda: qr.has_unrestricted_read_access(d, u))] for u in {_USERS} for d in (PD, OD, PR, "M5 Order", "nope")]', "run"),
	("b5d run: masks, permission levels, shares",
	 '[says(lambda f: ([col5d("name", "Link", PD), col5d("phone"), col5d("email_addr"), col5d("due", "Date"), col5d("secret")], frappe.db.sql("select name, phone, email_addr, due, secret from `tabM5 Perm Doc` order by name", as_dict=True)), user=u) for u in ("Administrator", CLERK)]', "run"),
	("b5d run: what fails is logged",
	 'def boom(f):\n    raise frappe.ValidationError("b5d boom <b>x</b>")\n'
	 'def nib(f):\n    raise NotImplementedError("b5d not there")\n'
	 'def quiet(f):\n    raise SystemExit(3)\n'
	 'r = [says(boom, user=u) for u in ("Administrator", CLERK)] + [says(nib), rp("Q5D Nofile"), rp("Q5D Noquery")]\n'
	 'try:\n    says(quiet)\nexcept SystemExit as e:\n    r.append(["exit", e.code])\nr', "run"),
	("b5d run: the execution time",
	 'before = times5d(); a = rp("Q5D Script"); b1 = times5d(); b = rp("Q5D Script"); c = rp("Q5D Custom"); d = rp("Q5D Query"); [before, b1, b, c, d, times5d(), out(lambda: qr.get_script("Q5D Script")["execution_time"] > 0), out(lambda: qr.get_script("Q5D Custom")["execution_time"])]', "run"),
	("b5d run: other queries",
	 'def go(q, f=None, u="Administrator"):\n'
	 '    report5d("Q5D Query", query=q); forget_hash("document_cache::Report::Q5D Query")\n'
	 '    return rp("Q5D Query", f, u)\n'
	 '[go(q, f) for q, f in (("select 1 as `A:Int`, \'%%\' as b", None), ("select 1 as `A:Int`, \'%%\' as b", {"x": 1}), ("explain select 1", None), ("with t as (select 5 as n) select n from t", None), ("  SELECT 1", None), ("update tabReport set disabled=1", None), ("select 1 into outfile \'/tmp/x\'", None),'
	 ' ("select * from __Auth", None), ("select 1 as a, 2 as a", None), ("select nope", None), ("select name from tabReport where name=%(n)s", {"n": "Q5D Query"}), ("select name from tabReport where name=%(n)s", {"m": 1}), ("select name as `Name:Link/Report/x` from tabReport limit 1", None), ("(select 1)", None), ("select null as `n:Int` limit 0", None))]', "run"),
	("b5d run: the timer is left alone",
	 'import threading\n'
	 'seen = []\n'
	 'def look(f):\n    seen.append(sorted(type(t).__name__ for t in threading.enumerate() if isinstance(t, threading.Timer)))\n    return [], []\n'
	 'a = says(look); report5d("Q5D Script", disable_prepared_report_automation=1); forget_hash("document_cache::Report::Q5D Script"); b = says(look)\n'
	 '[seen, len([t for t in threading.enumerate() if isinstance(t, threading.Timer) and not t.finished.is_set()])]', "run"),
	("b5d get_script",
	 f'[[n, u, as_user(u, lambda: out(lambda: {{k: v for k, v in qr.get_script(n).items() if k != "execution_time"}}))] for n in ("Q5D Script", "Q5D Query Cols", "Q5D Custom", "Q5D Role SM", "ToDo", "Q5D Missing") for u in ("Administrator", CLERK)]', "run"),
	("b5d get_script with a javascript field",
	 'report5d("Q5D Query", javascript="frappe.x = 1"); forget_hash("document_cache::Report::Q5D Query"); out(lambda: qr.get_script("Q5D Query"))', "run"),
	("b5d get_print_format_data",
	 'PF = lambda n, **k: ins("Print Format", n, doc_type="", print_format_type="JS", html="<b>h</b>", css="c", **{"print_format_for": "Report", "report": "Q5D Query", "disabled": 0, **k})\n'
	 'PF("q5d-pf-js"); PF("q5d-pf-jinja", print_format_type="Jinja"); PF("q5d-pf-off", disabled=1); PF("q5d-pf-doc", print_format_for="DocType"); PF("q5d-pf-sm", report="Q5D Role SM")\n'
	 '[[n, u, as_user(u, lambda: left5d(lambda: qr.get_print_format_data(n)))] for n in ("q5d-pf-js", "q5d-pf-jinja", "q5d-pf-off", "q5d-pf-doc", "q5d-pf-sm", "q5d-pf-none") for u in ("Administrator", CLERK, "Guest")]', "run"),
	("b5d run a snapshot report",
	 'report5d("Q5D Styled", snapshot_report=1); forget_hash("document_cache::Report::Q5D Styled")\n'
	 'a = rp("Q5D Styled")\n'
	 'ins("Doctype To Sync", "q5d-sync-row", parent="Q5D Styled", parenttype="Report", parentfield="doctype_to_sync", idx=1, doc_type=PD); forget_hash("document_cache::Report::Q5D Styled")\n'
	 'b = rp("Q5D Styled")\n'
	 'def sync(n, i, ds=1, synced=1):\n'
	 '    ins("DuckDB Sync", n, creation=at5(i), doc_type=PD, docstatus=ds, filename=n + ".db"); ins("DuckDB Sync Item", n + "-i", parent=n, parenttype="DuckDB Sync", parentfield="items", idx=1, synced=synced)\n'
	 'from frappe.database.duckdb.database import get_latest_complete_sync as f, get_latest_sync as g\n'
	 'r = [a, b, f(PD), g(PD), g(None), g()]\n'
	 'sync("q5d-s0", 1, ds=0); r.append(f(PD)); sync("q5d-s1", 2, synced=0); r.append(f(PD)); sync("q5d-s2", 3); r.append(f(PD)); sync("q5d-s3", 4); r += [f(PD), rp("Q5D Styled"), f("User")]\n'
	 'report5d("Q5D Script", snapshot_report=1); forget_hash("document_cache::Report::Q5D Script")\n'
	 'r + [rp("Q5D Script")]', "run"),
	("b5d run by an override of the module's functions",
	 'from unittest.mock import patch\n'
	 'calls = []\n'
	 'names = ("validate_filters_permissions", "get_report_doc", "generate_report_result", "get_report_result", "normalize_result", "get_filtered_data", "add_total_row", "get_linked_doctypes", "get_user_match_filters", "get_columns_dict", "has_match", "send_link_titles", "get_report_link_titles", "add_data_to_monitor", "ljust_list", "get_reference_report", "_run", "has_permission", "get_role_permissions")\n'
	 'def spy(n):\n'
	 '    real = getattr(qr, n)\n'
	 '    def f(*a, **k):\n        calls.append(n)\n        return real(*a, **k)\n'
	 '    return f\n'
	 'ps = [patch.object(qr, n, spy(n)) for n in names]\n'
	 '[p.start() for p in ps]\n'
	 'try:\n    r = [table(rp("Q5D Query Cols", {"least": 1}, CLERK)), table(rp("Q5D Custom", None, CLERK))]\nfinally:\n    [p.stop() for p in ps]\n'
	 '[r, [c for i, c in enumerate(calls) if i == 0 or calls[i - 1] != c]]', "run"),
	# the replica is the same server: its connection does not see the case's own rows, so the report comes from the case
	("b5d run on a replica", '''
seen, real = [], (qr.get_report_doc, qr.generate_report_result)
primary, conf = frappe.local.db, frappe.local.conf
where = lambda: [frappe.local.db is primary, frappe.local.db is getattr(frappe.local, "replica_db", None), getattr(frappe.local, "primary_db", None) is primary]
def doc(name):
    seen.append([name, where()])
    if name == "outer":
        qr.run("inner")
        seen.append(["after the inner run", where()])
    if name == "fails":
        frappe.throw("q5d")
    return frappe.get_doc(dict(doctype="Report", name=name, report_name=name, report_type="Query Report", ref_doctype=PD))
old = {k: conf.get(k) for k in ("read_from_replica", "replica_host")}
qr.get_report_doc, qr.generate_report_result = doc, lambda *a, **k: dict(result=[], columns=[], where=where())
conf.update(read_from_replica=1, replica_host=conf.db_host)
try:
    r = [[out(lambda: qr.run(n))[0], where()] for n in ("outer", "fails")]
finally:
    qr.get_report_doc, qr.generate_report_result = real
    for k, v in old.items():
        conf.pop(k) if v is None else conf.update({k: v})
    if getattr(frappe.local, "replica_db", None):
        frappe.local.replica_db.close()
        del frappe.local.replica_db, frappe.local.primary_db
[r, seen, frappe.local.db is primary, qr.run("Q5D Query")["result"][:1]]''', "run"),
	("b5d run in an open transaction with begin and rollback replaced",
	 'from unittest.mock import patch\n'
	 'ins("User Permission", "q5d-up", user=OTHER, allow=PR, for_value="ref-b", apply_to_all_doctypes=1)\n'
	 'forget_hash("user_permissions"); forget_hash(f"user:{OTHER}:user_permissions")\n'
	 'frappe.db.sql("update `tabHas Role` set role=\'Desk User\' where name=\'Q5D Role Clerk-roles-1\'")\n'
	 'with patch.object(frappe.db, "begin") if False else patch("frappe.db.rollback"):\n    r = [rp("Q5D Query", None, OTHER), rp("Q5D Query", None, CLERK)]\n'
	 'r', "run"),
]

# ---- exports ------------------------------------------------------------------------------------
EXPORTS = [
	("b5d export every format",
	 '[xs(None, {"filters": "{}"}, fmt=f, whole=True) for f in ("CSV", "Excel", "PDF", None, "")] + [xs(None, None, u, whole=True) for u in (CLERK, OTHER, "Guest")]', "run"),
	("b5d export as the clerk", 'with_perm(EXPORT, lambda: [xp({"report_name": n, "file_format_type": f, "filters": "{\\"least\\": 1}"}, CLERK) for n in ("Q5D Script", "Q5D Total", "Q5D Query", "Q5D Query Cols", "Q5D Custom", "Q5D Role SM", "Q5D Custom Other") for f in ("CSV", "Excel")])', "run"),
	("b5d export options",
	 'form = {"report_name": "Q5D Total", "file_format_type": "CSV", "filters": json.dumps({"a": "x", "b": ["1", "2"], "c": "Yes", "d": 5}), "applied_filters": json.dumps({"A": "x", "B": ["1", 2], "C": ""})}\n'
	 '[xp({**form, "file_format_type": f, **k}) for f in ("CSV", "Excel") for k in ({"include_filters": "1"}, {"include_filters": "0"}, {"include_hidden_columns": "1"}, {"include_indentation": "1"}, {"visible_idx": "[2, 0, 0, 99, -1]"}, {"visible_idx": "[]"}, {"visible_idx": "[1]", "ignore_visible_idx": "true"}, {"visible_idx": "[\\"1\\"]"},'
	 ' {"csv_delimiter": ";", "csv_quoting": "2", "csv_decimal_sep": ","}, {"custom_columns": json.dumps([{**col5d("title"), "doctype": PD, "link_field": "name", "insert_after_index": 0}])}, {"filters": ""}, {"filters": "junk"}, {"filters": json.dumps({"q": "x" * 210, "r": "short"}), "include_filters": 1})]', "run"),
	("b5d export values",
	 'import datetime as D, decimal\n'
	 'C = [col5d("t"), col5d("d", "Date"), col5d("ts", "Datetime"), col5d("u", "Duration"), col5d("c", "Currency", precision=1), col5d("p", "Percent"), col5d("l", "Link", PD), col5d("h", "HTML"), col5d("x", "Int", hidden=1), col5d("tm", "Time")]\n'
	 'R = lambda f: (C, [{"t": "=1+1", "d": D.date(2026, 1, 2), "ts": D.datetime(2026, 1, 2, 3, 4, 5), "u": 3700, "c": 1.26, "p": 12.5, "l": "\'d-a\'", "h": "<p>a<br>b</p>", "x": 1, "tm": D.timedelta(hours=5), "indent": 1}, {"t": "\\x07bad", "c": decimal.Decimal("2.345"), "h": "&lt;x&gt;", "indent": 2}, {"t": "@x", "d": "2026-01-02"}])\n'
	 '[xs(R, k, report=r, fmt=f) for f in ("CSV", "Excel") for r in ("Q5D Script", "Q5D Total") for k in ({}, {"include_indentation": "1", "include_filters": "1", "applied_filters": "{\\"F\\": \\"=x\\"}"})]', "run"),
	("b5d export nothing", '[xs(([], []), whole=True), xs(None, whole=True, report="Q5D Builder"), xs(([col5d("a")], []), whole=True), xs(([col5d("a")], []), fmt="Excel", whole=True)]', "run"),
	("b5d export with the report's styles",
	 '[xp({"report_name": "Q5D Styled", "file_format_type": "Excel", "filters": "{}"})] + [xs(None, report="Q5D Styled", fmt="Excel", whole=True)]\n'
	 'def styles(m):\n    return {"b5d": 1} and None\n'
	 'frappe.flags.q5d_styles = styles\n'
	 'r = xs(None, report="Q5D Styled", fmt="Excel", whole=True)\nr', "run"),
	("b5d export in the background",
	 '[xp({"report_name": "Q5D Query", "file_format_type": "CSV", "filters": "{}", "export_in_background": v}) for v in ("1", "0", "", "true", None)] + [xv({"export_in_background": v}) for v in ("1", "0", "x")]', "run"),
	("b5d reportview export",
	 '[xv(k, u) for u in ("Administrator", CLERK) for k in ({}, {"file_format_type": "Excel"}, {"title": "T: x/y"}, {"add_totals_row": "1"}, {"add_totals_row": 1}, {"fields": "*"}, {"fields": "[\\"name\\", \\"phone\\", \\"due\\", \\"secret\\"]"}, {"selected_items": "[\\"d-c\\", \\"d-a\\"]"}, {"visible_names": "[\\"d-c\\", \\"d-a\\", \\"d-a\\", \\"zz\\"]"},'
	 ' {"visible_names": "[]"}, {"visible_names": "{}"}, {"filters": "[[\\"M5 Perm Doc\\", \\"amount\\", \\">\\", 15]]"}, {"filters": "{\\"amount\\": 10}"}, {"page_length": "1"}, {"file_format_type": "PDF"}, {"translate_values": "1"}, {"fields": "[\\"`tabM5 Perm Doc`.`name`\\", \\"`tabM5 Perm Item`.`code`\\"]"},'
	 ' {"doctype": "M5 Search Doc", "fields": "[\\"name\\", \\"city\\"]"}, {"with_link_titles": 1}, {"csv_delimiter": "|"})]', "run"),
	("b5d reportview export as who may",
	 'with_perm(EXPORT, lambda: [xv(k, CLERK) for k in ({}, {"add_totals_row": "1", "file_format_type": "Excel"}, {"fields": "[\\"name\\", \\"phone\\", \\"secret\\"]"}, {"visible_names": "[\\"d-b\\", \\"d-a\\", \\"hp-denied\\"]"})])'
	 ' + with_perm({(OD, "M5 Clerk"): {"export": 1, "report": 1}}, lambda: [xv({"doctype": OD, "filters": f}, CLERK) for f in ("[]", "[[\\"M5 Owner Doc\\", \\"owner\\", \\"=\\", \\"m5-clerk@example.com\\"]]")])', "run"),
	("b5d reportview export translated",
	 'in_lang("de", lambda: [xv({"translate_values": t, "file_format_type": f}) for t in ("1", "0", None) for f in ("CSV", "Excel")])', "run"),
	("b5d make_access_log",
	 'from frappe.core.doctype.access_log.access_log import make_access_log as f, _make_access_log\n'
	 'def go(**k):\n    return queued_access(lambda: left5d(lambda: f(**k)))\n'
	 '[go(), go(doctype=PD, document="d-a", method="m", file_type="CSV", report_name="r", filters=[["a", "=", 1]], page="<b>p</b>", columns="c"), go(filters={"a": 1}), go(filters={}), go(filters="x"), go(doctype="x" * 150), f is _make_access_log]', "run"),
	("b5d make_access_log in a test",
	 'from frappe.core.doctype.access_log.access_log import make_access_log as f\n'
	 'frappe.in_test = True\n'
	 'try:\n    f(doctype=PD, file_type="b5d", filters=[1])\nfinally:\n    frappe.in_test = False\n'
	 'frappe.db.sql("select export_from, file_type, filters, user, owner, docstatus from `tabAccess Log` where file_type=\'b5d\'")', "run"),
	("b5d Document.get_url",
	 'from frappe.utils.data import get_absolute_url as f\nfrom frappe.utils import get_absolute_url as g\n'
	 'def of(n):\n    d = frappe.new_doc(PD); d.name = n\n    return out(d.get_url)\n'
	 'names = ["d-a", "a b/c", "ü#?&%", "", None, 7, 1.5, b"x", ["y"]]\n'
	 '[g is f, frappe.get_doc(PD, "d-a").get_url(), [of(n) for n in names], [out(lambda: f(d, n)) for d in (PD, "ÄÖ x/y?z", "", None, 3) for n in ("d-a", None)]]', "run"),
	("b5d a callback that fails after the transaction",
	 'class Stop(BaseException): pass\nr, k, seen = rraw(), f"{frappe.conf.db_name}|insert_queue_for_Error Log", []\n'
	 'def fails(e):\n    def f():\n        seen.append(type(e).__name__); raise e\n    return f\n'
	 'def go(*errors):\n    n = r.llen(k); [frappe.db.after_rollback.add(fails(e)) for e in errors]; frappe.db.after_rollback.add(lambda: seen.append("last"))\n'
	 '    try:\n        a = out(frappe.db.rollback)\n    except BaseException as e:\n        a = type(e).__name__\n'
	 '    new = [json.loads(x) for x in r.lrange(k, n, -1)]; [r.rpop(k) for _ in new]; left = len(frappe.db.after_rollback); frappe.db.after_rollback.reset()\n'
	 '    return [a, [[x.get(f) for f in ("method", "owner", "docstatus", "seen", "reference_doctype", "reference_name")] + [x["error"].strip().splitlines()[-1], sorted(x)] for x in new], left]\n'
	 '[go(ZeroDivisionError("b5d")), go(frappe.ValidationError("a"), KeyError("b")), go(ValueError("c"), Stop("b5d"), ValueError("d")), as_user(CLERK, lambda: go(OSError(13, "no right", "x"))), seen]', "run"),
	("b5d deferred_insert.save_to_db",
	 'import frappe.deferred_insert as di\nQ = "b5d_queue_M5 Plain Doc"\n'
	 'def go(texts, insert=None):\n'
	 '    seen, db, had = [], frappe.db, (di.queue_prefix, di.insert_record)\n    real = db.commit, db.rollback\n'
	 '    db.commit, db.rollback = lambda *a, **k: seen.append("commit"), lambda *a, **k: seen.append("rollback")\n'
	 '    di.queue_prefix = "b5d_queue_"; di.insert_record = insert(seen) if insert else had[1]\n    frappe.cache.delete_value(Q)\n'
	 '    try:\n        [frappe.cache.rpush(Q, t) for t in texts]\n        r = out(di.save_to_db)\n'
	 '        return [r, seen, [x.decode() for x in frappe.cache.lrange(Q, 0, -1)], frappe.db.sql("select name, owner, creation from `tabM5 Plain Doc` where name like %s order by name", "b5d%", as_list=True)]\n'
	 '    finally:\n        frappe.cache.delete_value(Q); di.queue_prefix, di.insert_record = had; db.commit, db.rollback = real\n'
	 'def stops(at, error):\n    def make(seen):\n        n = []\n        def f(record, doctype):\n            n.append(1); seen.append([doctype, record.get("i")])\n'
	 '            if len(n) == at: raise error("b5d")\n            return record.get("ok", True)\n        return f\n    return make\n'
	 'R = [{"i": 0}, {"i": 1, "ok": False}, {"i": 2}]\n'
	 '[go([]), go([json.dumps({"code": "b5d a", "owner": CLERK, "creation": "2026-01-02 03:04:05"}), json.dumps([{"code": "b5d b"}, {"code": "b5d a"}, {"code": "b5d c", "nofield": 1}])]),'
	 ' go([json.dumps(R), json.dumps({"i": 3})], stops(9, ValueError)), go([json.dumps(R), json.dumps(R)], stops(5, frappe.QueryDeadlockError)), go([json.dumps(R)], stops(1, frappe.QueryTimeoutError)),'
	 ' go([json.dumps(R)], stops(2, ValueError)), go([json.dumps([{"i": i} for i in range(150)])], stops(120, frappe.QueryDeadlockError)), go(["junk"]), go(["[]"]), go([json.dumps([1])])]', "run"),
	("b5d can_export",
	 f'import frappe.permissions as p\n[[u, d, o, r, as_user(u, lambda: out(lambda: p.can_export(d, r, o)))] for u in {_USERS} for d in (PD, PR, OD, "M5 Order") for o in (False, True) for r in (False, True)]', "run"),
	("b5d compress with a total row",
	 'from frappe.desk.reportview import compress\n'
	 '[out(lambda: compress([frappe._dict(name="a", amount=1), frappe._dict(name="b", amount=2)], frappe._dict(doctype=PD, add_total_row=t))) for t in (1, "1", 0, None)]', "run"),
	("b5d build_xlsx_response", 'from frappe.utils.xlsxutils import build_xlsx_response as f\n[file5d(left5d(lambda: f([["a", 1]], "b5d name"))[1])]', "run"),
	("b5d json of a timedelta", 'import datetime as D\n[out(lambda: frappe.as_json({"t": t})) for t in (D.timedelta(hours=1, minutes=2), D.timedelta(days=2, seconds=1.5), D.timedelta(seconds=-60), D.time(1, 2))]', "run"),
]

# ---- the Report document ------------------------------------------------------------------------
_ROWS_NO_RIGHT = (
	'V = "\'2026-01-01\', \'2026-01-01\', \'m5-follow@example.com\', \'m5-follow@example.com\', 0, 0"\n'
	'frappe.db.sql(f"insert into tabToDo (name, creation, modified, owner, modified_by, docstatus, idx, status, description, allocated_to, assigned_by) values (\'q5d-todo\', {V}, \'Open\', \'x\', \'{CLERK}\', \'m5-follow@example.com\')")\n'
	'frappe.db.sql(f"insert into tabComment (name, creation, modified, owner, modified_by, docstatus, idx, comment_type, content, reference_doctype, reference_name) values (\'q5d-comment\', {V}, \'Comment\', \'x\', \'ToDo\', \'q5d-todo\')")\n'
	'show = lambda p: sorted((str(k), v) for k, v in p.items())\nUSERS = ("Administrator", CLERK, "m5-other@example.com", "m5-follow@example.com")\n'
)
REPORT_DOC = [
	("b5d insert reports",
	 'def go(u="Administrator", **v):\n'
	 '    def f():\n'
	 '        d = frappe.get_doc({"doctype": "Report", "report_name": "Q5D New", "ref_doctype": PD, **v}); d.insert(ignore_permissions=True)\n'
	 '        return {k: d.get(k) for k in ("name", "module", "is_standard", "report_type", "json", "letter_head", "disabled")} | {"roles": [r.role for r in d.roles]}\n'
	 '    r = as_user(u, lambda: [out(f), mlog()]); frappe.db.sql("delete from tabReport where name=\'Q5D New\'"); frappe.db.sql("delete from `tabHas Role` where parent=\'Q5D New\'"); return r\n'
	 '[go(report_type="Report Builder", is_standard="No"), go(report_type="Query Report", query="select 1"), go(report_type="Query Report", is_standard="Yes"), go(CLERK, report_type="Query Report", is_standard="No"), go(CLERK, report_type="Report Builder", is_standard="No"), go(CLERK, report_type="Report Builder", is_standard="Yes"),'
	 ' go(report_type="Script Report", is_standard="No", roles=[{"role": "System Manager"}]), go(report_type="Custom Report", is_standard="No", ref_doctype="M5 Perm Item"), go(report_type="Query Report", default_print_format="nope"), go(report_type="Nope")]', "run"),
	("b5d save, disable and delete a report",
	 'd = frappe.get_doc("Report", "Q5D Query")\n'
	 'r = [out(lambda: d.save().name), mlog()]\n'
	 'r += [as_user(u, lambda: out(lambda: frappe.get_doc("Report", "Q5D Query").toggle_disable(v))) for u, v in (("Administrator", 1), (CLERK, 0), ("Administrator", "0"))]\n'
	 'r += [as_user(u, lambda: out(lambda: frappe.get_doc("Report", "Q5D Query").set_print_defaults(v))) for u, v in (("Administrator", None), ("Administrator", "nope"), (CLERK, None))]\n'
	 'r += [out(lambda: frappe.delete_doc("Report", n)) for n in ("Q5D Role Opened", "Q5D Script", "Q5D Missing")]\n'
	 'r + [frappe.db.exists("Custom Role", "q5d-cr-Q5D Role Opened"), frappe.db.exists("Report", "Q5D Role Opened"), mlog()]', "run"),
	("b5d save_report",
	 f'def go(u, *a):\n    return as_user(u, lambda: [out(lambda: qr.save_report(*a)), mlog(), frappe.db.sql("select name, json, ref_doctype, reference_report, report_type, is_standard, owner from tabReport where name in (\'Q5D Saved\', \'Q5D Custom\')")])\n'
	 '[go(u, "Q5D Query", n, c, f) for u in ("Administrator", CLERK, "Guest") for n, c, f in (("Q5D Saved", "[]", "{}"), ("Q5D Saved", json.dumps([col5d("name")]), json.dumps({"a": 1})), ("Q5D Custom", [], {"x": 1}), ("Q5D Query", "[]", "[]"), ("Q5D Saved", "junk", ""))] + [go("Administrator", "Q5D Missing", "Q5D Saved", "[]", "[]"), go(CLERK, "Q5D Role SM", "Q5D Saved", "[]", "[]")]', "run"),
	("b5d Report.get_data",
	 'def go(n, u="Administrator", **k):\n    return as_user(u, lambda: [out(lambda: frappe.get_doc("Report", n).get_data(**k)), mlog()])\n'
	 '[go(n, u, **k) for n, u, k in (("Q5D Builder", "Administrator", {}), ("Q5D Builder", CLERK, {}), ("Q5D Builder", "Administrator", {"limit": 1, "as_dict": True}), ("Q5D Builder", "Administrator", {"filters": {"amount": 20}}), ("Q5D Builder", "Administrator", {"filters": {"amount": [">", 20]}}), ("Q5D Builder", "Administrator", {"user": CLERK}),'
	 ' ("Q5D Query", "Administrator", {}), ("Q5D Query Cols", "Administrator", {"filters": {"least": 1}, "as_dict": 1}), ("Q5D Script", CLERK, {"as_dict": 1}), ("Q5D Custom", "Administrator", {}), ("Q5D Query", "Administrator", {"user": CLERK}))]', "run"),
	("b5d Report.run_standard_report settings",
	 'def go(params, **k):\n    report5d("Q5D Builder", json=json.dumps(params)); forget_hash("document_cache::Report::Q5D Builder")\n    return out(lambda: frappe.get_doc("Report", "Q5D Builder").get_data(**k))\n'
	 # equal counts have no order of their own
	 'def tied(r):\n    return [[r[0][0], sorted(r[0][1], key=str)], *r[1:]]\n'
	 '[go(p) for p in ({}, {"columns": [["name", PD]]}, {"fields": [["name", PD], ["owner", PD], ["nofield", PD]]}, {"sort_by": "M5 Perm Doc.amount", "sort_order": "desc", "sort_by_next": "M5 Perm Doc.name", "sort_order_next": "asc"}, {"order_by": "`tabM5 Perm Doc`.`amount` asc"},'
	 ' {"fields": [["ref", PD], ["_aggregate_column", PD]], "group_by": {"group_by": "ref", "aggregate_function": "sum", "aggregate_on": "amount"}}, {"filters": [[PD, "amount", "=", 10]]}, {"fields": [["code", "M5 Perm Item"], ["name", PD]]}, {"sort_by": "x"})]'
	 ' + [tied(go({"fields": [["ref", PD], ["_aggregate_column", PD]], "group_by": {"group_by": "ref", "aggregate_function": "count", "aggregate_on": "name"}}))]', "run"),
	("b5d report module helpers",
	 'import frappe.core.doctype.report.report as m\n'
	 'A = lambda **k: frappe._dict(k)\n'
	 '[m.get_report_module_dotted_path("QA M5", "Q5D Script"), out(lambda: m.get_report_module_dotted_path("No Such", "x")), m.is_prepared_report_enabled("Q5D Prepared"), m.is_prepared_report_enabled("nope"), m.get_group_by_field(A(aggregate_function="count"), "x"), m.get_group_by_field(A(aggregate_function="avg", aggregate_on="amount"), "x"),'
	 ' m.get_group_by_column_label(A(aggregate_function="count"), None), m.get_group_by_column_label(A(aggregate_function="sum", aggregate_on="amount"), frappe.get_meta(PD)), out(lambda: m.get_group_by_column_label(A(aggregate_function="max", aggregate_on="amount"), frappe.get_meta(PD))),'
	 ' out(lambda: frappe.get_doc("Report", "Q5D Script").get_module_method("nope")), out(lambda: frappe.get_doc("Report", "Q5D Script").get_module_method("get_xlsx_styles")), frappe.get_doc("Report", "Q5D Styled").get_module_method("execute").__module__, frappe.get_doc("Report", "Q5D Query Cols").get_columns(), frappe.get_doc("Report", "Q5D Script").get_permission_log_options(),'
	 ' frappe.get_doc("Report", "Q5D Nofile").get_xlsx_styles_from_module(None), frappe.get_doc("Report", "Q5D Query").get_xlsx_styles_from_module(None)]', "run"),
	("b5d build_data_dict", 'd = frappe.get_doc("Report", "Q5D Query")\nC = [{"fieldname": "a"}, {"fieldname": "b"}]\n[out(lambda: d.build_data_dict(r, C)) for r in ([[1, 2], (3,), {"z": 1}], [], [[1, 2, 3]], [None], [{"a": 1}, None])]', "run"),
	("b5d keys a saved report drops",
	 'r, db = rraw(), frappe.conf.db_name\n'
	 'def keys():\n    return [r.exists(f"{db}|bootinfo"), sorted(k.decode() for k in r.hkeys(f"{db}|sidebar_computed_base"))]\n'
	 'def seed():\n    r.hset(f"{db}|bootinfo", "x", b"1"); [r.hset(f"{db}|sidebar_computed_base", m, b"1") for m in ("QA M5", "Core", "Desk")]\n'
	 'seed(); a = keys(); frappe.get_doc("Report", "Q5D Query").save(); b1 = keys()\n'
	 'seed(); d = frappe.get_doc("Report", "Q5D Query"); d.module = "Core"; d.save(); c = keys()\n'
	 'seed(); frappe.delete_doc("Report", "Q5D Query"); e = keys(); r.delete(f"{db}|bootinfo", f"{db}|sidebar_computed_base"); [a, b1, c, e]', "run"),
	("b5d Custom Role document",
	 'def go(**v):\n    d = frappe.get_doc({"doctype": "Custom Role", **v}).insert(); r = [d.ref_doctype, [x.role for x in d.roles], d.get_permission_log_options()]; return r\n'
	 'from frappe.core.doctype.custom_role.custom_role import get_custom_allowed_roles as f\n'
	 '[go(report="Q5D Query", roles=[{"role": "M5 Clerk"}]), go(page="x"), go(report="Q5D Script", ref_doctype=PR), f("report", "Q5D Query"), f("report", "Q5D Role Empty"), f("report", "nope"), f("page", "x")]', "run"),
	("b5d permissions of a document, no right named",
	 'from frappe.desk.doctype.todo.todo import has_permission as todo\nfrom frappe.core.doctype.comment.comment import has_permission as comment\n' + _ROWS_NO_RIGHT +
	 'def go(dt, n, f, u):\n'
	 '    def g():\n'
	 '        d = frappe.get_doc(dt, n)\n'
	 '        return [show(frappe.permissions.get_doc_permissions(d)), [f(d, None, u), f(d, user=u)], [d.has_permission(p) for p in ("read", "write", "delete")], mlog()]\n'
	 '    return as_user(u, g)\n'
	 '[go(*a, u) for u in USERS for a in (("ToDo", "q5d-todo", todo), ("Comment", "q5d-comment", comment))]', "run"),
	("b5d docinfo: permissions, no right named",
	 'from frappe.desk.form.load import get_docinfo\n' + _ROWS_NO_RIGHT +
	 'def info(d):\n    get_docinfo(d); return show(frappe.response["docinfo"]["permissions"])\n'
	 '[as_user(u, lambda: [out(lambda: info(frappe.get_doc(dt, n))), mlog()]) for u in USERS for dt, n in (("ToDo", "q5d-todo"), ("Comment", "q5d-comment"))]', "run"),
]
_LOG_WRITES = ("b5d run: what fails is logged",)

_GROUPS = [FUNCTIONS, OPEN, EXPORTS, REPORT_DOC]
for _g in _GROUPS:
	for _label, *_ in _g:
		SETUP[_label] = "seed5d(); metas5d()"
# cache-0005 leaves a 'c5-cached' M5 Order on m5b only: taken out inside the case, as in desk5a_corpus.
_l = "b5d get_data_for_custom_field"
SETUP[_l] = "; ".join(x for x in (SETUP.get(_l, ""), "frappe.db.sql(\"delete from `tabM5 Order` where name like 'c5-%'\")") if x)
# saves: random child names and `modified`; compared as tools/m5-lifecycle compares a step
LIFECYCLE_QA |= {k for k, *_ in REPORT_DOC if k in ("b5d insert reports", "b5d save, disable and delete a report", "b5d save_report", "b5d keys a saved report drops", "b5d Custom Role document")} | {"b5d deferred_insert.save_to_db", "b5d a callback that fails after the transaction"}

RECURSION |= {"b5d a loop of custom reports"}

if _qa:
	for _g in _qa.GROUPS:
		for _label, *_ in _g:
			SETUP[_label] = "seed5d()" if _label in _qa.COLD_WARM else "seed5d(); metas5d()"
	SETUP |= _qa.SETUP
	RECURSION |= {k for k, *_ in (c for g in _qa.GROUPS for c in g) if k.startswith(("qa5d GF5 ", "qa5d GF6 ", "qa5d RT16 "))}
	COLD_WARM |= set(_qa.COLD_WARM)
	ALL_STATEMENTS |= set(getattr(_qa, "ALL_STATEMENTS", ()))
	LIFECYCLE_QA |= set(getattr(_qa, "LIFECYCLE", ()))
	_GROUPS = [*_qa.GROUPS, *_GROUPS]

CASES = []
for _label, _code, _mode in (c for g in _GROUPS for c in g):
	if _label in COLD_WARM and "cold5d()" not in SETUP.get(_label, ""):
		SETUP[_label] = "\n".join(x for x in ("cold5d()", SETUP.get(_label, "")) if x)
	CASES.append((_label, _code, _mode))
	if _label in COLD_WARM:
		_warm = f"{_label} [warm]"
		CASES.append((_warm, _code, _mode))
		SETUP[_warm] = SETUP[_label].replace("cold5d()\n", "").replace("cold5d()", "")
		if _label in LIFECYCLE_QA:
			LIFECYCLE_QA.add(_warm)
		if _label in ALL_STATEMENTS:
			ALL_STATEMENTS.add(_warm)
assert len({c[0] for c in CASES}) == len(CASES), "duplicate label"

BEFORE_CASE = _5c.BEFORE_CASE + "; [frappe.flags.pop(k, None) for k in ('q5d', 'q5d_styles')]"

LIFECYCLE = LIFECYCLE_QA - ALL_STATEMENTS
