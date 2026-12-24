"""QA's independent batch 5d case list (internal/qa5d-cases.md in Rbench, section 1), copied verbatim but for some labels:
tools/desk5d_corpus.py imports these groups and adds its PRELUDE (QA's 0.5 helpers, tools/desk5d_qa_prelude.py),
the builder's cases and the assembly. A case changed from QA's text says so at the case, with the reason (none so far);
of the helpers only `mailed5d` is changed, at the line that says so."""

SETUP = {"qa5d PR15 cold and warm": 'seed5d()\nprep5d("q5d-p1", "Q5D Prepared", RESULT)\nprep5d("q5d-p2", "Q5D Prepared", RESULT, CLERK)'}
# every other case: "seed5d()"
COLD_WARM = {"qa5d GR16 cold and warm", "qa5d PR15 cold and warm", "qa5d ST1 the execution time", "qa5d ST5 cold and warm",
	"qa5d EX14 cold and warm", "qa5d RV20 cold and warm"}
SLOW = {"qa5d ST7 slow: 15 seconds"}       # about 17 s: run when asked for by name
LIFECYCLE = {"qa5d ST7 slow: 15 seconds"}  # it commits nothing itself (the recorder stands in), but it sleeps with rows held

IDENTITY = [
 ("qa5d I1 whitelist flags and signatures", '''
import inspect, frappe.desk.reportview as rv
[[f.__module__, f.__qualname__, str(inspect.signature(f)), f in frappe.whitelisted, f in frappe.guest_methods, f in frappe.xss_safe_methods,
  sorted(frappe.allowed_http_methods_for_whitelisted_func.get(f, []))] for f in (qr.get_report_doc, qr.get_reference_report, qr.run, qr.get_filtered_data, qr.export_query, rv.export_query)]''', "run"),
 ("qa5d I2 job functions importable by name", '''
[[p, frappe.get_attr(p).__module__, frappe.get_attr(p).__qualname__, pickle.loads(pickle.dumps(frappe.get_attr(p))) is frappe.get_attr(p)]
 for p in ("frappe.desk.query_report.run_export_query_job", "frappe.desk.reportview.run_report_view_export_job")]''', "run"),
 ("qa5d I3 patched get_report_doc seen by run", '''
orig, seen = qr.get_report_doc, []
qr.get_report_doc = lambda name: (seen.append(name), orig(name))[1]
try:
    r = table(rp("Q5D Query"))
finally:
    qr.get_report_doc = orig
[seen, r]''', "run"),
 ("qa5d I4 patched get_filtered_data seen by run", '''
orig, seen = qr.get_filtered_data, []
qr.get_filtered_data = lambda dt, columns, data, user: (seen.append([dt, [c["fieldname"] for c in columns], len(data), user]), data[:1])[1]
try:
    r = table(rp("Q5D Total", user=CLERK))
finally:
    qr.get_filtered_data = orig
[seen, r]''', "run"),
 ("qa5d I5 patched run seen by export", '''
orig, seen = qr.run, []
qr.run = lambda *a, **k: (seen.append([a, k]), orig(*a, **k))[1]
try:
    r = xs(([col5d("name")], [["a"]]), {"are_default_filters": "1", "ignore_prepared_report": "1", "user": CLERK})
finally:
    qr.run = orig
[seen, r]''', "run"),
]

GETREPORT = [
 ("qa5d GR1 plain report", '[rd(n) for n in ("Q5D Script", "Q5D Query Cols", "Q5D Builder", "Q5D Prepared")]', "run"),
 ("qa5d GR2 custom report", '[rd(n) for n in ("Q5D Custom", "Q5D Custom Chain", "Q5D Custom Bare", "Q5D Custom Prepared")]', "run"),
 ("qa5d GR3 custom report json forms", '''
r = []
for j in (None, "", "{}", "[]", "null", '{"columns": []}', '{"filters": {}}', '{"filters": [["M5 Perm Doc", "name", "=", "d-a"]], "columns": null}', "junk", '"text"'):
    report5d("Q5D Custom Bare", json=j)
    forget_hash("document_cache::Report::Q5D Custom Bare")
    r.append([j, rd("Q5D Custom Bare")])
r''', "run"),
 ("qa5d GR4 the reference document is loaded, not shared", '''
a = qr.get_report_doc("Q5D Custom"); b = qr.get_report_doc("Q5D Script"); c = frappe.get_cached_doc("Report", "Q5D Script")
[a is b, a.custom_columns is b.custom_columns, b.custom_columns, b.get("custom_report"), c.get("custom_columns"), c is frappe.get_cached_doc("Report", "Q5D Script"), a.is_new(), a.get("__islocal")]''', "run"),
 ("qa5d GR5 missing report", '[rd(n, u) for n in ("Q5D Missing", "Q5D Custom Gone", "", None) for u in ("Administrator", CLERK)]', "run"),
 ("qa5d GR6 disabled", '[rd(n, u) for n in ("Q5D Disabled", "Q5D Custom Of Disabled", "Q5D Custom Disabled") for u in ("Administrator", CLERK, OTHER)]', "run"),
 ("qa5d GR7 sec Has Role", '[rd(n, u) for n in ("Q5D Role SM", "Q5D Role Clerk") for u in ("Administrator", CLERK, OTHER, "Guest")]', "run"),
 ("qa5d GR8 sec Custom Role replaces Has Role", '[rd(n, u) for n in ("Q5D Role Opened", "Q5D Role Shut", "Q5D Role Empty") for u in ("Administrator", CLERK)]', "run"),
 ("qa5d GR9 sec whose roles count for a custom report", '[rd(n, u) for n in ("Q5D Custom Of SM", "Q5D Custom SM") for u in ("Administrator", CLERK, OTHER)]', "run"),
 ("qa5d GR10 sec report permission on the DocType", '[rd("Q5D Query", u) for u in (CLERK, CLERK2, OTHER, WEB, "Guest")]', "run"),
 ("qa5d GR11 sec report permission taken away and given", '''
[with_perm({(PD, "M5 Clerk"): {"report": 0}}, lambda: rd("Q5D Query", CLERK)), rd("Q5D Query", CLERK), rd("Q5D Owner", CLERK),
 with_perm({(OD, "System Manager"): {"report": 0}}, lambda: rd("Q5D Owner"))]''', "run"),
 ("qa5d GR12 roles matched by parent only", '''
ins("Has Role", "q5d-stray", parent="Q5D Query", parenttype="User", parentfield="roles", role="System Manager")
[rd("Q5D Query", CLERK), rd("Q5D Query")]''', "run"),
 ("qa5d GR13 roles All and Guest", '''
frappe.db.sql("update `tabHas Role` set role='All' where name='Q5D Role SM-roles-1'")
a = [rd("Q5D Role SM", u) for u in (CLERK, "Guest")]
frappe.db.sql("update `tabHas Role` set role='Guest' where name='Q5D Role SM-roles-1'")
[a, [rd("Q5D Role SM", u) for u in (CLERK, "Guest")]]''', "run"),
 ("qa5d GR14 sec a role with report only as owner", '''
[with_perm({(OD, "M5 Clerk"): {"report": 1}}, lambda: [rd("Q5D Owner", CLERK), table(rp("Q5D Owner", user=CLERK))]),
 frappe.db.sql("select role, `read`, report, if_owner from tabDocPerm where parent=%s order by idx", OD)]''', "run"),
 ("qa5d GR15 messages in the user's language", '''
frappe.db.sql("update tabReport set disabled=1 where name='Q5D Query'")
in_lang("de", lambda: [rd("Q5D Query"), rd("Q5D Role SM", CLERK), rd("Q5D Query", OTHER)])''', "run"),
 ("qa5d GR16 cold and warm", '[rd("Q5D Custom", u) for u in ("Administrator", CLERK, OTHER)]', "run"),
]

REFERENCE = [
 ("qa5d GF1 not a custom report", '''
d = frappe.get_doc("Report", "Q5D Query")
[qr.get_reference_report(d) is d, qr.get_reference_report(frappe._dict(report_type=None, name="x"))]''', "run"),
 ("qa5d GF2 chain", '''
r = [qr.get_reference_report(frappe.get_doc("Report", n)) for n in ("Q5D Custom", "Q5D Custom Chain", "Q5D Custom Other")]
[[d.name, d.report_type, d.ref_doctype, d.get("custom_columns"), d.get("custom_report")] for d in r]''', "run"),
 ("qa5d GF3 as ERPNext's project costing uses it", '''
def costing(name):
    if not frappe.db.exists("Report", name):
        return "no report"
    report = qr.get_reference_report(frappe.get_cached_doc("Report", name))
    return [report.name, report.disabled, report.is_permitted(), bool(frappe.has_permission(report.ref_doctype, "report"))]
[as_user(u, lambda: [costing(n) for n in ("Q5D Script", "Q5D Custom", "Q5D Custom Of Disabled", "Q5D Custom Of SM", "Q5D Role Opened", "Q5D Missing")]) for u in ("Administrator", CLERK, OTHER)]''', "run"),
 ("qa5d GF4 missing reference", '[out(lambda: qr.get_reference_report(frappe.get_doc("Report", "Q5D Custom Gone")))[0], mlog(), out(lambda: qr.get_reference_report(frappe._dict(report_type="Custom Report")))[0], mlog()]', "run"),
 ("qa5d GF5 two reports that point at each other", '''
def loop(fn):
    try:
        return fn()
    except RecursionError:
        return "RecursionError"
r = [loop(lambda: qr.get_reference_report(frappe.get_doc("Report", "Q5D Loop A"))), loop(lambda: qr.get_report_doc("Q5D Loop A"))]
frappe.clear_messages()
[r, rd("Q5D Query")[0][0]]''', "run"),
 ("qa5d GF6 a custom report that points at itself", '''
report5d("Q5D Loop A", reference_report="Q5D Loop A")
try:
    r = qr.get_reference_report(frappe.get_doc("Report", "Q5D Loop A"))
except RecursionError:
    r = "RecursionError"
r''', "run"),
]

RUNTYPES = [
 ("qa5d RT1 Query Report, columns from the cursor", '[rp("Q5D Query", user=u) for u in ("Administrator", CLERK)]', "run"),
 ("qa5d RT2 Query Report, column rows and parameters", '[rp("Q5D Query Cols", f, u) for f in ({"least": 15}, \'{"least": "35"}\') for u in ("Administrator", CLERK)]', "run"),
 ("qa5d RT3 percent signs with and without filters", '''
r = []
for q in ("select '100%' as a, name from `tabM5 Perm Doc` where name like 'd-a%'", "select '100%%' as a, name from `tabM5 Perm Doc` where name like 'd-a%%'", "select %(x)s as a"):
    report5d("Q5D Query", query=q)
    forget_hash("document_cache::Report::Q5D Query")
    r.append([table(rp("Q5D Query", f)) for f in (None, {}, {"x": 1}, {"y": 1})])
r''', "run"),
 ("qa5d RT4 Query Report column text forms", '''
forms = ["Name", "Name:Data", "Name:Link/User", "Name:Link/User:120", "Name::100", "Full Name:Data:80", "a:b:c:d", "Name:Data:", "Name:", ":Data", "Größe (%)", "Amount:Currency/currency", "name"]
report5d("Q5D Query", query="select " + ", ".join(f"'v{i}' as `{f.replace('%', '%%')}`" for i, f in enumerate(forms) if not f.endswith(" ")))
r = rp("Q5D Query", {"x": 1})[0]
r if isinstance(r, list) else [r["columns"], r["result"]]''', "run"),
 ("qa5d RT5 no query", '[rp(n, u and None, u) for n in ("Q5D Noquery",) for u in ("Administrator", CLERK)]', "run"),
 ("qa5d RT6 database error in a query", '''
report5d("Q5D Query", query="select nothing from `tabM5 Perm Doc`")
a = rp("Q5D Query")
report5d("Q5D Query", query="select * from `tabQ5D Nope`")
[a[0][:2], a[1:], rp("Q5D Query")]''', "run"),
 ("qa5d RT7 what a script may return", '''
c, d = [col5d("a")], [{"a": 1}]
r = []
for v in (None, (), [], (c,), (c, d), [c, d], (c, d, "m"), (c, d, None, {"data": {}, "type": "bar"}), (c, d, "m", None, [{"value": 1, "label": "x", "datatype": "Int"}]),
          (c, d, "m", None, None, 1), (c, d, "m", None, None, 1, "seventh"), (None, None), (c, None), (None, d), ([], []), (c, [])):
    r.append(says(v)[0])
r''', "run"),
 ("qa5d RT8 what a script may return wrongly", '''
c = [col5d("a")]
[says(v) for v in ("text", 5, (c, "text"), (c, {"a": 1}), ("a:Data", [["x"]]), ({"fieldname": "a"}, []), (c, (["x"],)), (c, (x for x in [{"a": 1}])))]''', "run"),
 ("qa5d RT9 module missing", 'rp("Q5D Nofile")', "run"),
 ("qa5d RT10 script raises", '''
def bad(filters):
    frappe.msgprint("q5d before")
    frappe.throw("q5d bad <b>filters</b>", frappe.DoesNotExistError, title="Q5D")
[says(bad), says(bad, user=CLERK), says(bad, "Q5D Custom")]''', "run"),
 ("qa5d RT11 script stored in the row, scripts off", '[rp(n, {"n": 2}, u) for n in ("Q5D Stored", "Q5D Stored Result") for u in ("Administrator", CLERK)]', "run"),
 ("qa5d RT12 script stored in the row, scripts on", 'scripts5d(lambda: [rp(n, {"n": 2}, u) for n in ("Q5D Stored", "Q5D Stored Result") for u in ("Administrator", CLERK)])', "run"),
 ("qa5d RT13 stored script that fails", '''
r = []
for s in ("frappe.throw('q5d stored')", "x = 1/0", "import os", "result = frappe.db.sql('delete from tabReport')", "data = frappe.get_all('User')\\ndata = None", ""):
    report5d("Q5D Stored", report_script=s)
    forget_hash("document_cache::Report::Q5D Stored")
    r.append(scripts5d(lambda: rp("Q5D Stored", user=CLERK)))
r''', "run"),
 ("qa5d RT14 Report Builder", '[rp("Q5D Builder"), rp("Q5D Builder", {"a": 1}, CLERK)]', "run"),
 ("qa5d RT15 Custom Report", '[rp(n, {"note": "mine"}, u) for n in ("Q5D Custom", "Q5D Custom Chain", "Q5D Custom Bare") for u in ("Administrator", CLERK)]', "run"),
 ("qa5d RT16 Custom Report whose reference is gone or a loop", '''
a = rp("Q5D Custom Gone")
try:
    b = rp("Q5D Loop A")
except RecursionError:
    b = "RecursionError"
[a, b if b == "RecursionError" else b[0][:2]]''', "run"),
 ("qa5d RT17 snapshot report", '''
report5d("Q5D Styled", snapshot_report=1)
r = [rp("Q5D Styled")]
ins("Doctype To Sync", "q5d-dts", parent="Q5D Styled", parenttype="Report", parentfield="doctype_to_sync", doc_type="M5 Perm Doc")
forget_hash("document_cache::Report::Q5D Styled")
r.append(rp("Q5D Styled"))
ins("DuckDB Sync", "q5d-sync1", doc_type="M5 Perm Doc", docstatus=1, filename="q5d.duckdb")
r.append(rp("Q5D Styled")[0])
ins("DuckDB Sync", "q5d-sync2", creation=at5(5), doc_type="M5 Perm Doc", docstatus=1, filename="q5d2.duckdb")
ins("DuckDB Sync Item", "q5d-sync2-1", parent="q5d-sync2", parenttype="DuckDB Sync", parentfield="db_tables", table="tabM5 Perm Doc", synced=0)
r.append(rp("Q5D Styled")[0])
report5d("Q5D Script", snapshot_report=1)
forget_hash("document_cache::Report::Q5D Script")
r + [rp("Q5D Script")]''', "run"),
 ("qa5d RT18 arguments of the run", '''
[as_user(CLERK, lambda: len(qr.run("Q5D Query", user="Administrator")["result"])), table(rp("Q5D Query", ignore_prepared_report="1", is_tree=1, parent_field="x", js_filters="[]")),
 [table(rp(n)) for n in ("Q5D Missing", "", None)], [table(rp("Q5D Query", f)) for f in ("", "{}", "[]", "null", "junk", "5", [], 0)]]''', "run"),
]

ROWS = [
 ("qa5d RC1 column dicts", '''
cols = [{"label": "No Name"}, {"fieldname": "nolabel"}, {"fieldname": "a", "label": "A", "hidden": 1, "width": "50px", "precision": 3, "q5d": {"x": [1]}}, frappe._dict(fieldname="b", label="B", fieldtype="Dynamic Link", options="a"), "C C:Currency:90"]
[says((cols, [[1, 2, 3, 4, 5]])), says(([{"width": 5}], [[1]])), says(([None], [[1]])), says(([["a", "b"]], [[1]]))]''', "run"),
 ("qa5d RC2 list rows", '''
c = [col5d("a"), col5d("b"), col5d("a")]
[table(says((c, d))) for d in ([[1, 2, 3]], [(1, 2, 3)], [[1, 2, 3, 4]], [[1, 2]], [[]], [[], [1, 2, 3]], [[1, 2, 3], {"a": 5}], [{"a": 5}, [1, 2, 3]], [None, [1, 2, 3]], [{}], [{}, {"b": 1}])]''', "run"),
 ("qa5d RC3 dict rows keep what has no column", 'says(([col5d("a")], [{"a": 1, "b": 2, "indent": 1, "_x": [1]}, frappe._dict(b=3)]))[0]', "run"),
 ("qa5d RC4 values keep their types", '''
v = [None, True, 0, 1.5, decimal.Decimal("2.50"), datetime.date(2026, 1, 2), datetime.datetime(2026, 1, 2, 3, 4, 5, 6), datetime.timedelta(hours=1), datetime.time(1, 2), "ü", b"x", [1], {"a": 1}]
says(([f"C{i}" for i in range(len(v))], [v]))[0]["result"]''', "run"),
 ("qa5d RC5 the script's own objects are changed", '''
row, c = {"name": "d-a", "phone": "5551234567"}, col5d("name", "Link", PD, ignore_user_permissions=1)
data, cols = [row], [c]
r = as_user(CLERK, lambda: says((cols, data), user=CLERK))[0]
[row, c, len(data), r["result"][0] is row, r["columns"][0] is c, r["result"] is data]''', "run"),
 ("qa5d RC6 the rows of a total are the script's list", '''
data = [["d-a", 1]]
dicts = [{"name": "d-a", "amount": 1}]
c = [col5d("name", "Link", PD), col5d("amount", "Int")]
[table(says((c, data), "Q5D Total")), data, table(says((c, dicts), "Q5D Total")), dicts]''', "run"),
]

TOTALS = [
 ("qa5d TR1 every field type", '''
types = ("Data", "Currency", "Int", "Float", "Percent", "Duration", "Check", "Date", "Datetime", "Time", "Link", "Select", None)
c = [col5d(f"c{i}", t) for i, t in enumerate(types)]
c[10]["options"] = "Currency"
t = datetime.timedelta(minutes=90)
rows = [["x", 1.5, 2, 2.5, 50, 60, 1, datetime.date(2026, 1, 2), datetime.datetime(2026, 1, 2), t, "INR", "a", 3], ["y", "2.5", None, "", 0, 30, 1, None, None, t, "USD", "b", 4.5]]
table(says((c, rows), "Q5D Total"))[1][-1]''', "run"),
 ("qa5d TR2 first column", '''
r = []
for t in ("Data", "Link", "Duration", "Currency", "Int", "Float", "Percent", "Date", "Datetime", "Time", "Check", "Select", None):
    v = datetime.timedelta(hours=1) if t == "Time" else 5
    r.append([t, table(says(([col5d("a", t, PD if t == "Link" else None), col5d("b", "Int")], [[v, 1], [v, 2]]), "Q5D Total"))[1][-1]])
r''', "run"),
 ("qa5d TR3 percent and columns without a type", '''
c = [col5d("a"), col5d("p", "Percent"), {"fieldname": "n", "label": "N"}, {"fieldname": "m", "label": "M"}]
[table(says((c, d), "Q5D Total"))[1][-1] for d in ([["x", 50, 1, None], ["y", None, 2.5, None], ["z", 100, "3", 7]], [["x", None, "1", True], ["y", None, 2, True]], [["x", "50%", None, "1"]])]''', "run"),
 ("qa5d TR4 empty and skipped", '''
c = [col5d("a"), col5d("n", "Int")]
[says(v, "Q5D Total")[0] for v in ((c, []), (c, None), (c, [["x", 1]], None, None, None, 1), (c, [["x", 1]], None, None, None, "0"), (c, [{}]), ([], [[1]]))]''', "run"),
 ("qa5d TR5 tree", '''
c = [col5d("a"), col5d("n", "Int"), col5d("p", "Percent")]
d = [{"a": "r", "n": 10, "p": 50, "parent": None}, {"a": "c1", "n": 4, "p": 10, "parent": "r"}, {"a": "s", "n": 1, "p": 100, "parent": ""}]
[table(says((c, [dict(x) for x in d]), "Q5D Total", **k))[1][-1] for k in ({}, {"is_tree": True, "parent_field": "parent"}, {"is_tree": "true", "parent_field": "parent"}, {"is_tree": True}, {"parent_field": "parent"})]''', "run"),
 ("qa5d TR6 only the rows the user sees are summed", '[table(rp("Q5D Total", user=u)) for u in (CLERK, "Administrator")]', "run"),
 ("qa5d TR7 all rows hidden", '''
c = [col5d("ref", "Link", PR), col5d("n", "Int")]
says((c, [["ref-c", 5], ["ref-b", 6]]), "Q5D Total", user=CLERK)[0]''', "run"),
 ("qa5d TR8 in the user's language", 'in_lang("de", lambda: table(says(([col5d("a"), col5d("n", "Int")], [["Total", 1]]), "Q5D Total")))', "run"),
 ("qa5d TR9 the function by itself", '''
f = qr.add_total_row
meta = frappe.get_meta(PD)
[f([["a", 1, 2]], ["Name", "N:Int", "M:Currency/x:80"]), f([["a", 1, 2]], ["Name:Data", "N:Int:", "M::5"]), f([["d-a", 5]], ["name", "amount"], meta), f([["a"]], ["N", "M:Int"]), f([], [col5d("a")]), f([], ["Amount:Currency"]),
 out(lambda: f([["a"]], ["N:Link/a/b"]))[0], out(lambda: f([["a"]], []))[0]]''', "run"),
]

FILTERS = [
 ("qa5d FL1 what the script gets", '''
seen = []
def act(filters):
    seen.append([type(filters).__name__, dict(filters)])
    return [col5d("a")], [[1]]
r = [says(act, filters=f)[0] for f in (None, "", {}, "{}", [], {"a": 1, "b": None, "c": ["x", "y"], "d": ""}, '{"a": 1, "d": {"x": [1]}}', [["Report", "name", "=", "x"]], [["a", 1]], '[["a", 1]]', "null", "false")]
[seen, [x if isinstance(x, list) else "ok" for x in r]]''', "run"),
 ("qa5d FL2 parameters of a query", '''[rp("Q5D Query Cols", f) for f in (None, {}, {"other": 1}, {"least": None}, {"least": "x' or 1=1 -- "}, {"least": [10, 20]})]''', "run"),
 ("qa5d FL3 a list as a parameter", '''
report5d("Q5D Query", query="select name from `tabM5 Perm Doc` where name in %(names)s order by name")
[table(rp("Q5D Query", {"names": v})) for v in (["d-a", "d-b"], ("d-a",), [], "d-a")]''', "run"),
 ("qa5d FL4 saved filters replace the given ones", '''
seen = []
def act(filters):
    seen.append(dict(filters))
    return [col5d("name")], [["d-a"]]
r = [says(act, "Q5D Custom", {"note": "mine"}, **({} if d is None else {"are_default_filters": d}))[0].get("custom_filters", "none") for d in (None, True, False, "1", "0", "false", "False", "true", "no", "yes", "", 0, 1)]
[seen, r]''', "run"),
 ("qa5d FL5 saved filters with a Report Builder form", '''
report5d("Q5D Custom", json=json.dumps({"columns": [col5d("name")], "filters": [["Report", "name", "=", "x"]]}))
a = says(([col5d("name")], [["d-a"]]), "Q5D Custom", {"note": "mine"})
report5d("Q5D Custom", json=json.dumps({"columns": [], "filters": {}}))
forget_hash("document_cache::Report::Q5D Custom")
[a, says(([col5d("name")], [["d-a"]]), "Q5D Custom", {"note": "mine"})]''', "run"),
 ("qa5d FL6 sec Link filters of the report", '''
[table(rp("Q5D Query Cols", {"least": 0, "ref": v}, u)) for u in (CLERK, "Administrator", CLERK2) for v in ("ref-a", "ref-c", "ref-nope", "", None, ["ref-c"], 5)]''', "run"),
 ("qa5d FL7 sec Link filters from the script's js", '''
a = ([col5d("name")], [["d-a"]])
js = [{"fieldname": "ref", "fieldtype": "Link", "options": PR}, {"fieldname": "doc", "fieldtype": "Link", "options": PD}, {"fieldname": "many", "fieldtype": "MultiSelectList", "options": PR}]
[table(says(a, filters=f, user=CLERK, js_filters=j)) for j in (js, json.dumps(js), None, "[]", "", "junk") for f in ({"ref": "ref-c"}, {"doc": "d-b"}, '{"many": ["ref-c"]}')]''', "run"),
 ("qa5d FL8 sec filters of a custom report", '''
report5d("Q5D Custom Bare", reference_report="Q5D Query Cols", json=json.dumps({"filters": {"least": 0, "ref": "ref-c"}}))
[rp("Q5D Custom Bare", {"least": 0, "ref": "ref-c"}, CLERK), rp("Q5D Custom Bare", {"least": 0, "ref": "ref-c"}, CLERK, are_default_filters=False)]''', "run"),
 ("qa5d FL9 sec filter values that name documents", '''
js = [{"fieldname": "v", "fieldtype": "Link", "options": OD}]
[says(([col5d("name")], []), filters={"v": v}, user=u, js_filters=js)[:3:2] for u in (CLERK, OTHER) for v in ("own-hidden", "own-other", "own-admin", "q5d-nope")]''', "run"),
 ("qa5d FL10 filters checked before the report", '''
[rp("Q5D Missing", {"a": 1}), rp("Q5D Role SM", {"a": 1}, CLERK), rp("Q5D Query", "junk"), rp("Q5D Script", '"text"'), rp("Q5D Script", "5"),
 rp("Q5D Script", {"a": "b"}, js_filters=[{"fieldtype": "Link"}]), rp("Q5D Script", {"a": "b"}, js_filters=[{"fieldname": "a", "fieldtype": "Link"}]), rp("Q5D Script", {"a": "b"}, js_filters=["a"])]''', "run"),
 ("qa5d FL11 translate_data", '''
c = [col5d("a"), col5d("n", "Int")]
d = [{"a": "Yes", "n": 1, "x": "No"}, {"a": "Q5D plain", "n": 2, "x": None}]
in_lang("de", lambda: [table(says((c, [dict(x) for x in d]), rep, f)) for rep in ("Q5D Script", "Q5D Total") for f in (None, {"translate_data": 1}, {"translate_data": 0}, '{"translate_data": "0"}')])''', "run"),
]

CUSTOMCOLS = [
 ("qa5d CC1 unsaved columns", '''
add = lambda f, i, **k: {**col5d(f), "doctype": PD, "link_field": {"fieldname": "name", "names": {}}, "insert_after_index": i, **k}
a = ([col5d("name", "Link", PD), col5d("n", "Int")], [["d-a", 1], ["d-b", 2], ["", 3], ["d-nope", 4]])
[table(says(a, custom_columns=c)) for c in ([add("amount", 0)], [add("amount", 0), add("title", 0)], [add("amount", 9)], [add("amount", -1)], [add("amount", 1), add("title", 0)], [], None)]''', "run"),
 ("qa5d CC2 unsaved columns as text", '''
c = [{**col5d("amount"), "doctype": PD, "link_field": "name", "insert_after_index": 0}]
[says(([col5d("name", "Link", PD)], [["d-a"]]), custom_columns=json.dumps(c)), says(([col5d("name", "Link", PD)], [["d-a"]]), custom_columns="[]"), table(says(([col5d("name", "Link", PD)], [["d-a"]]), custom_columns=c))]''', "run"),
 ("qa5d CC3 broken custom columns", '''
a = ([col5d("name", "Link", PD)], [["d-a"]])
[says(a, custom_columns=c) for c in ([{**col5d("amount"), "doctype": PD, "link_field": "name"}], [{"insert_after_index": 0}], [{**col5d("amount"), "insert_after_index": 0}], [{**col5d("nope"), "doctype": PD, "link_field": "name", "insert_after_index": 0}], [{**col5d("amount"), "doctype": "Q5D Nope", "link_field": "name", "insert_after_index": 0}])]''', "run"),
 ("qa5d CC4 saved columns", '''
seen = lambda: [[c["fieldname"] for c in rp("Q5D Custom", user=u)[0]["columns"]] for u in ("Administrator", CLERK)]
a = seen()
report5d("Q5D Custom", json=json.dumps({"columns": [{**col5d("email_addr"), "doctype": PD, "link_field": "name"}, col5d("due", "Date"), col5d("name", "Link", PD, width=300, hidden=1)]}))
forget_hash("document_cache::Report::Q5D Custom")
[a, rp("Q5D Custom")[0], rp("Q5D Custom", custom_columns=[{**col5d("title"), "doctype": PD, "link_field": "name", "insert_after_index": 0}])[0]["columns"]]''', "run"),
 ("qa5d CC5 a column found through another added column", '''
c = [{**col5d("title"), "doctype": PR, "link_field": {"fieldname": "other_ref"}, "insert_after_index": 0}, {**col5d("other_ref", "Link", PR), "doctype": PD, "link_field": {"fieldname": "name"}, "insert_after_index": 0}]
a = ([col5d("name", "Link", PD)], [["d-a"], ["d-b"], ["d-c"]])
[says(a, custom_columns=c, user=u) for u in ("Administrator", CLERK)]''', "run"),
 ("qa5d CC6 a clashing name", '''
c = [{**col5d("title-M5 Perm Doc"), "doctype": PD, "link_field": {"fieldname": "name"}, "insert_after_index": 0}, {**col5d("title"), "doctype": PD, "link_field": {"fieldname": "name"}, "insert_after_index": 1}]
table(says(([col5d("name", "Link", PD), col5d("title")], [["d-a", "own title"]]), custom_columns=c))''', "run"),
 ("qa5d CC7 sec added columns apply the user's permissions", '''
a = ([col5d("name", "Link", PD)], [[n] for n in ("d-a", "d-b", "d-c", "d-empty", "hp-denied", "pq-hidden")])
[table(says(a, custom_columns=[{**col5d(f), "doctype": PD, "link_field": {"fieldname": "name"}, "insert_after_index": 0}], user=CLERK)) for f in ("title", "secret", "phone", "email_addr", "due", "owner")]''', "run"),
 ("qa5d CC8 sec added column of a DocType without read", '''
c = [{**col5d("label"), "doctype": FLB, "link_field": {"fieldname": "l"}, "insert_after_index": 0}]
[says(([col5d("l", "Data")], [["q5c-l1"]]), custom_columns=c, user=u) for u in (CLERK, "Administrator")]''', "run"),
 ("qa5d CC9 sec ignore_user_permissions in an added or saved column", '''
rows = [["ref-a"], ["ref-c"]]
own = ([col5d("ref", "Link", PR)], rows)
r = [table(says(own, user=CLERK)), table(says(([col5d("ref", "Link", PR, ignore_user_permissions=1)], rows), user=CLERK))]
for cols in ([col5d("ref", "Link", PR, ignore_user_permissions=1)], [col5d("ref", "Link", PD, ignore_user_permissions=1)], [col5d("ref", "Data", ignore_user_permissions=1)]):
    report5d("Q5D Custom", json=json.dumps({"columns": cols}))
    forget_hash("document_cache::Report::Q5D Custom")
    r.append([says(own, "Q5D Custom", user=CLERK)[0], says(([col5d("ref", "Link", PR, ignore_user_permissions=1)], rows), "Q5D Custom", user=CLERK)[0]])
[r, says(own, custom_columns=[{**col5d("ref", "Link", PR, ignore_user_permissions=1), "insert_after_index": 0}], user=CLERK)[0]]''', "run"),
 ("qa5d CC10 no rows", 'says(([col5d("name", "Link", PD)], []), custom_columns=[{**col5d("amount"), "doctype": PD, "link_field": "name", "insert_after_index": 0}])[0]', "run"),
]

TITLES = [
 ("qa5d LT1 titles of links", '''
c = [col5d("s", "Link", SD), col5d("l", "Link", FLB), col5d("u", "Link", "User"), col5d("d", "Dynamic Link", "t"), col5d("t")]
d = [["s-alpha", "q5c-l1", CLERK, "s-beta", SD], ["s-gamma", "q5c-l2", None, "x", None], ["s-nope", "q5c-l3", "", "", ""], ["s-alpha", None, None, None, None]]
[says((c, d), user=u)[1] for u in ("Administrator", CLERK)]''', "run"),
 ("qa5d LT2 hidden columns, dict rows and columns without options", '''
[says(([col5d("s", "Link", SD, hidden=1), col5d("x", "Link")], [{"s": "s-alpha", "x": "s-beta", "y": "s-pct"}]))[:2], says(([col5d("s", "Link", "Q5D Nope")], [["a"]]))]''', "run"),
 ("qa5d LT3 sec titles only of documents the user may read", '''
with_perm({(PD, "M5 Clerk"): {"report": 1}}, lambda: None)
frappe.db.sql("update tabDocType set title_field='title', show_title_field_in_link=1 where name=%s", PD)
frappe.get_meta(PD, cached=False)
try:
    r = [says(([col5d("x", "Link", PD, ignore_user_permissions=i)], [[n] for n in ("d-a", "d-b", "d-c", "hp-denied", "pq-hidden")]), user=CLERK)[1] for i in (0, 1)]
finally:
    frappe.db.sql("update tabDocType set title_field=null, show_title_field_in_link=0 where name=%s", PD)
    frappe.get_meta(PD, cached=False)
r''', "run"),
 ("qa5d LT4 the total row", 'says(([col5d("s", "Link", SD), col5d("n", "Int")], [["s-alpha", 1]]), "Q5D Total")[1]', "run"),
 ("qa5d LT5 titles already on the response", '''
frappe.local.response["_link_titles"] = {"x::y": "z"}
frappe.flags.q5d = ([col5d("s", "Link", SD)], [["s-alpha"]])
qr.run("Q5D Script")
r = dict(frappe.local.response.pop("_link_titles"))
r''', "run"),
]

PREPARED = [
 ("qa5d PR1 the user's newest result", '''
prep5d("q5d-p1", "Q5D Prepared", {**RESULT, "result": [{"name": "old"}]}, i=1)
prep5d("q5d-p2", "Q5D Prepared", {**RESULT, "result": [{"name": "new"}]}, i=2)
prep5d("q5d-p3", "Q5D Prepared", {**RESULT, "result": [{"name": "clerk"}]}, CLERK, i=3)
prep5d("q5d-p4", "Q5D Prepared", {**RESULT, "result": [{"name": "queued"}]}, status="Queued", i=4)
prep5d("q5d-p5", "Q5D Prepared", {**RESULT, "result": [{"name": "started"}]}, status="Started", i=5)
prep5d("q5d-p6", "Q5D Prepared", {**RESULT, "result": [{"name": "cancelled"}]}, status="Cancelled", i=6)
prep5d("q5d-p7", "Q5D Script", {**RESULT, "result": [{"name": "other report"}]}, i=7)
[rp("Q5D Prepared", {}), short(rp("Q5D Prepared", {}, CLERK)), rp("Q5D Prepared", {}, CLERK2)]''', "run"),
 ("qa5d PR2 which filters find it", '''
prep5d("q5d-p1", "Q5D Prepared", {**RESULT, "result": [{"name": "ab"}]}, filters='{"a":1,"b":["x","y"]}')
prep5d("q5d-p2", "Q5D Prepared", {**RESULT, "result": [{"name": "null"}]}, filters="null")
prep5d("q5d-p3", "Q5D Prepared", {**RESULT, "result": [{"name": "empty"}]}, filters="{}")
prep5d("q5d-p4", "Q5D Prepared", {**RESULT, "result": [{"name": "date"}]}, filters='{"d":"2026-01-02"}')
[[f, short(rp("Q5D Prepared", f))[:2]] for f in ({"b": ["x", "y"], "a": 1}, '{ "a" : 1, "b": ["x", "y"] }', {"a": "1", "b": ["x", "y"]}, None, "", "{}", {}, "null", [], {"d": datetime.date(2026, 1, 2)}, {"a": 1, "b": ["y", "x"]})]''', "run"),
 ("qa5d PR3 when the stored result is not used", '''
prep5d("q5d-p1", "Q5D Prepared", RESULT)
add = {**col5d("title"), "doctype": PD, "link_field": "name", "insert_after_index": 0}
[["stored" if (r := says(([col5d("name")], [["live"]]), "Q5D Prepared", {}, **k)[0]).get("prepared_report") else "live", r["result"], sorted(r)] for k in ({}, {"ignore_prepared_report": True}, {"ignore_prepared_report": "true"}, {"ignore_prepared_report": "0"}, {"custom_columns": [add]}, {"custom_columns": []})]''', "run"),
 ("qa5d PR4 failed results", '''
r = []
for i, e in enumerate(("Traceback (most recent call last):\\n  File \\"x.py\\", line 1\\nfrappe.exceptions.ValidationError: q5d <b>bad</b><br>second &amp; line", "one line", "a: b\\nc", None, "", "x\\ny.Z: one<br/>  two   <BR />three: four")):
    prep5d(f"q5d-e{i}", "Q5D Prepared", owner="Administrator", status="Error", i=i, error_message=e)
    r.append(rp("Q5D Prepared", {}))
r''', "run"),
 ("qa5d PR5 asked by name", '''
prep5d("q5d-p1", "Q5D Prepared", RESULT, CLERK, filters='{"z":1}')
prep5d("q5d-p2", "Q5D Prepared", RESULT, filters='{"z":1}')
prep5d("q5d-p3", "Q5D Script", RESULT, CLERK)
prep5d("q5d-p4", "Q5D Custom Bare", RESULT, CLERK)
prep5d("q5d-p5", "Q5D Gone", RESULT, CLERK)
[[n, u, short(pr(n, {"a": 1}, u))] for n in ("q5d-p1", "q5d-p2", "q5d-p3", "q5d-p5", "q5d-nope") for u in ("Administrator", CLERK)] + [short(pr("q5d-p3", user=CLERK, report="Q5D Custom Prepared")), short(pr("q5d-p4", user=CLERK, report="Q5D Custom Prepared"))]''', "run"),
 ("qa5d PR6 sec somebody else's result", '''
prep5d("q5d-p1", "Q5D Prepared", RESULT, "Administrator")
prep5d("q5d-p2", "Q5D Prepared", RESULT, CLERK2, status="Error", error_message="secret text")
[rp("Q5D Prepared", {"prepared_report_name": n}, u) for n in ("q5d-p1", "q5d-p2") for u in (CLERK, OTHER, "Guest")] + [short(pr("q5d-p2")), rp("Q5D Prepared", {}, CLERK)]''', "run"),
 ("qa5d PR7 sec a report's result through another report", '''
prep5d("q5d-p1", "Q5D Role SM", RESULT, CLERK)
prep5d("q5d-p2", "Q5D Role SM", RESULT, "Administrator")
[short(pr(n, user=CLERK)) for n in ("q5d-p1", "q5d-p2")] + [short(pr("q5d-p2"))]''', "run"),
 ("qa5d PR8 sec stored rows", '''
prep5d("q5d-p1", "Q5D Prepared", {"result": [{"name": "d-b", "ref": "ref-b", "phone": "5551234567"}], "columns": [col5d("name", "Link", PD), col5d("ref", "Link", PR), col5d("phone")]}, CLERK)
rp("Q5D Prepared", {}, CLERK)''', "run"),
 ("qa5d PR9 broken results", '''
import gzip as gz
r = []
for i, (raw, ext) in enumerate(((None, ""), (b"junk", ".json.gz"), (gz.compress(b"junk"), ".json.gz"), (gz.compress(b"{}"), ".json.gz"), (gz.compress(b"null"), ".json.gz"), (gz.compress(b"[]"), ".json.gz"), (gz.compress(b'{"result": []}'), ".json.gz"), (gz.compress(b'{"columns": null}'), ".json.gz"), (gz.compress(json.dumps(RESULT).encode()), ".txt"), (gz.compress(b"5"), ".json.gz"))):
    prep5d(f"q5d-b{i}", "Q5D Prepared", raw=raw, ext=ext, i=i)
    r.append(rp("Q5D Prepared", {}))
r''', "run"),
 ("qa5d PR10 file gone from disk, and two files", '''
prep5d("q5d-p1", "Q5D Prepared", RESULT)
os.remove(frappe.get_site_path("private", "files", "q5d-p1.json.gz"))
a = rp("Q5D Prepared", {})
prep5d("q5d-p2", "Q5D Prepared", RESULT, i=2)
ins("File", "q5d-p2-csv", creation=at5(9), file_name="q5d-p2.csv", file_url="/private/files/q5d-p2.csv", is_private=1, attached_to_doctype="Prepared Report", attached_to_name="q5d-p2")
[[a[0], [m["message"].split(frappe.local.site)[-1] for m in a[2]], [e[0] for e in a[3]]], short(rp("Q5D Prepared", {}))]''', "run"),
 ("qa5d PR11 old forms", '''
r = []
for i, d in enumerate(([["Name:Link/M5 Search Doc:100", "Amount:Int"], ["s-alpha", 1]], {"columns": ["S:Link/M5 Search Doc", "Amount:Int"], "result": [["s-alpha", 1]]}, {"columns": [{"label": "Yes", "fieldname": "s"}, {"fieldname": "t"}], "result": [], "skip_total_row": 1, "add_total_row": 5, "status": "x", "q5d": 1})):
    prep5d(f"q5d-o{i}", "Q5D Prepared", d, i=i)
    r.append(in_lang("de", lambda: rp("Q5D Prepared", {})))
r''', "run"),
 ("qa5d PR12 total row and custom reports", '''
report5d("Q5D Total", prepared_report=1)
prep5d("q5d-p1", "Q5D Total", RESULT)
prep5d("q5d-p2", "Q5D Custom Prepared", {**RESULT, "result": [{"name": "custom"}]})
prep5d("q5d-p3", "Q5D Script", {**RESULT, "result": [{"name": "reference"}]}, i=3)
report5d("Q5D Custom", prepared_report=1)
prep5d("q5d-p4", "Q5D Custom", {**RESULT, "result": [{"name": "saved filters"}]}, filters='{"note":"saved"}')
[rp("Q5D Total", {}), short(rp("Q5D Custom Prepared", {})), short(rp("Q5D Custom", {"note": "x"})), rp("Q5D Custom", {"note": "x"}, are_default_filters=False)[0]]''', "run"),
 ("qa5d PR13 the caller's filters are changed", '''
prep5d("q5d-p1", "Q5D Prepared", RESULT)
f = {"prepared_report_name": "q5d-p1", "a": 1}
[short(rp("Q5D Prepared", f)), f]''', "run"),
 ("qa5d PR14 none yet", '[rp("Q5D Prepared", f, u) for f in ({}, {"a": 1}) for u in ("Administrator", CLERK)]', "run"),
 ("qa5d PR16 sec with the roles that read Prepared Report", '''
prep5d("q5d-p1", "Q5D Prepared", RESULT, "Administrator")
prep5d("q5d-p2", "Q5D Script", RESULT, CLERK)
prep5d("q5d-p3", "Q5D Role SM", RESULT, CLERK)
go = lambda: [frappe.get_roles(CLERK).count("System Manager"), [short(pr(n, user=CLERK))[:2] for n in ("q5d-p1", "q5d-p2", "q5d-p3")]]
[with_role5d(CLERK, "Prepared Report User", go), with_role5d(CLERK, "System Manager", go), go()]''', "run"),
 ("qa5d PR15 cold and warm", '[short(rp("Q5D Prepared", {}, u)) for u in ("Administrator", CLERK)]', "run"),
 ("qa5d PR17 a result asked for", """
from frappe.core.doctype.prepared_report import prepared_report as cp
def ask(report, filters, user):
    def go():
        n = cp.make_prepared_report(report, filters)
        d = frappe.db.get_value("Prepared Report", n["name"], ["report_name", "status", "filters", "owner", "job_id", "error_message"], as_dict=True)
        return [sorted(n), dict(d)]
    r = as_user(user, lambda: left5d(go))
    return [r[0], r[2], r[3]]
[ask(*x) for x in (("Q5D Prepared", {"b": 1, "a": "é"}, "Administrator"), ("Q5D Prepared", '{"b":1, "a":[1,2]}', CLERK), ("Q5D Prepared", None, CLERK), ("Q5D Custom", "{}", CLERK), ("Q5D Script", [], CLERK), ("Q5D Role SM", "{}", CLERK), ("Q5D Prepared", "{}", OTHER), ("Q5D Disabled", "{}", "Administrator"), ("Q5D Missing", "{}", "Administrator"), ("Q5D Prepared", "", CLERK))]""", "run"),
]

STATE = [
 ("qa5d ER1 what leaves an Error Log row", '''
def boom(filters):
    raise frappe.ValidationError("q5d boom")
calls = {"missing": lambda: rp("Q5D Missing"), "role": lambda: rp("Q5D Role SM", user=CLERK), "permission": lambda: rp("Q5D Query", user=OTHER), "disabled": lambda: rp("Q5D Disabled"),
  "filter": lambda: rp("Q5D Query Cols", {"ref": "ref-c"}, CLERK), "filter text": lambda: rp("Q5D Query", "junk"), "no query": lambda: rp("Q5D Noquery"), "script": lambda: says(boom), "module": lambda: rp("Q5D Nofile"),
  "titles": lambda: says(([col5d("a", "Link")], [[1]])), "prepared name": lambda: rp("Q5D Prepared", {"prepared_report_name": "q5d-nope"}, CLERK)}
[[k, r[0][:2] if isinstance(r[0], list) else "ok", r[3]] for k, r in ((k, f()) for k, f in calls.items())]''', "run"),
 ("qa5d ER2 the Error Log row", '''
def boom(filters):
    raise frappe.ValidationError("q5d boom")
before = errs5d()
frappe.flags.q5d = boom
as_user(CLERK, lambda: out(lambda: qr.run("Q5D Script")))
rows = frappe.db.sql("select name, method, owner, modified_by, seen, reference_doctype, reference_name, docstatus, idx, error like 'Traceback%%' as tb from `tabError Log`", as_dict=True)
errs5d(before)
[{k: v for k, v in r.items() if k != "name"} for r in rows if r.name not in before]''', "run"),
 ("qa5d ST1 the execution time", '''
r = [times5d()]
for rep, k in (("Q5D Script", {}), ("Q5D Script", {}), ("Q5D Query", {}), ("Q5D Custom Bare", {}), ("Q5D Styled", {}), ("Q5D Prepared", {}), ("Q5D Prepared", {"ignore_prepared_report": 1})):
    a = rp(rep, {}, **k)[0]
    r.append([rep, a.get("execution_time"), times5d()])
r''', "run"),
 ("qa5d ST2 a failed script stores no time", '''
def boom(filters):
    raise frappe.ValidationError("q5d boom")
[says(boom)[0], times5d(), says(([col5d("a")], [[1]]))[0]["execution_time"], says(boom)[0], times5d()]''', "run"),
 ("qa5d ST3 what a run leaves", '''
[queued_access(lambda: rp("Q5D Query")[1:]), len(jobs_since(all_jobs())), frappe.db.sql("select count(*) from tabReport where name='Q5D Script'")]''', "run"),
 ("qa5d ST4 the monitor's record", '''
class M:
    seen, data = [], frappe._dict(uuid="q5d")
    def add_custom_data(self, **kw):
        self.seen.append(kw)
frappe.local.monitor = M()
try:
    prep5d("q5d-p1", "Q5D Prepared", RESULT)
    r = [len(rp(n, {})) for n in ("Q5D Script", "Q5D Query", "Q5D Custom", "Q5D Prepared", "Q5D Noquery")]
finally:
    del frappe.local.monitor
[r, M.seen]''', "run"),
 ("qa5d ST5 cold and warm", '[table(rp("Q5D Custom", user=u)) for u in ("Administrator", CLERK, OTHER)]', "run"),
 ("qa5d ST6 the timer", '''
import threading
real, seen = threading.Timer, []
class T:
    def __init__(self, interval, function, args=None, kwargs=None):
        seen.append([interval, f"{function.__module__}.{function.__qualname__}", args, {k: v if k != "site" else v == frappe.local.site for k, v in (kwargs or {}).items()}])
    def start(self):
        seen.append("start")
    def cancel(self):
        seen.append("cancel")
def boom(filters):
    seen.append("script")
    raise frappe.ValidationError("q5d boom")
threading.Timer = T
try:
    for rep, k, col in (("Q5D Script", {}, None), ("Q5D Custom Bare", {}, None), ("Q5D Prepared", {"ignore_prepared_report": 1}, None), ("Q5D Script", {}, "disable_prepared_report_automation"), ("Q5D Query", {}, None)):
        if col:
            report5d(rep, **{col: 1}); forget_hash(f"document_cache::Report::{rep}")
        seen.append(rep)
        says(boom, rep, {}, **k)
finally:
    threading.Timer = real
seen''', "run"),
 ("qa5d ST7 slow: 15 seconds", '''
import time
import frappe.core.doctype.report.report as rr
real, seen, me = rr.enable_prepared_report, [], frappe.local.site
rr.enable_prepared_report = lambda report, site: seen.append([report, site == me])
def slow(filters):
    time.sleep(filters.s)
    return [col5d("a")], [[1]]
try:
    r = [says(slow, filters={"s": 1})[0], len(seen), says(slow, filters={"s": 16})[0], list(seen)]
finally:
    rr.enable_prepared_report = real
[r, frappe.db.sql("select prepared_report from tabReport where name='Q5D Script'")]''', "run"),
]

SQLSAFE = [
 ("qa5d SQ1 sec statements that are not reads", '''
n = frappe.db.sql("select count(*) from `tabM5 Perm Doc`")[0][0]
r = []
for q in ("update `tabM5 Perm Doc` set title='x' where name='q5d-nope'", "delete from `tabM5 Perm Doc` where name='q5d-nope'", " \\n DELETE from `tabM5 Perm Doc` where name='q5d-nope'", "insert into `tabM5 Perm Doc` (name) values ('q5d-x')", "replace into `tabM5 Perm Doc` (name) values ('q5d-x')",
          "drop table `tabQ5D Nope`", "create table `tabQ5D Nope` (a int)", "set @q5d = 1", "call q5d()", "show tables", "do 1", "lock tables tabReport read", "/* c */ select 1", "-- c\\nselect 1", "(select 1)", "; select 1", "", "   "):
    report5d("Q5D Query", query=q); forget_hash("document_cache::Report::Q5D Query")
    x = rp("Q5D Query")
    r.append([q, x[0], [m.get("title") for m in x[2]], len(x[3])])
[r, frappe.db.sql("select count(*) from `tabM5 Perm Doc`")[0][0] == n]''', "run"),
 ("qa5d SQ2 sec statements that begin as reads", '''
n = frappe.db.sql("select count(*) from `tabM5 Perm Doc`")[0][0]
r = []
for q in ("SELECT 1 as a", "select 1 as a;", "select 1 as a; delete from `tabM5 Perm Doc` where name='q5d-nope'", "selectx", "with t as (select 1 as a) select * from t", "with t as (select 1 as a) delete from `tabM5 Perm Doc` where name='q5d-nope'", "with t as (select 1 as a) update `tabM5 Perm Doc` set title='x' where name='q5d-nope'", "withx",
          "select 1 into @q5d", "select 1 from `__Auth`", "select '__auth' as a", "SELECT * FROM __AUTH", "select 1 as a for update"):
    report5d("Q5D Query", query=q); forget_hash("document_cache::Report::Q5D Query")
    x = rp("Q5D Query")
    r.append([q, table(x), [m.get("message") for m in x[2]], len(x[3])])
[r, frappe.db.sql("select count(*) from `tabM5 Perm Doc`")[0][0] == n]''', "run"),
 ("qa5d SQ3 sec the check by itself (these texts are not sent)", '''
from frappe.utils.safe_exec import check_safe_sql_query as f
texts = ["select 1 into outfile '/tmp/x'", "select 1 INTO\\n\\tDUMPFILE '/tmp/x'", "select 1 into  outfile '/tmp/x'", "select 1 into/**/outfile '/tmp/x'", "select 'into outfile'", "select 1 as into_outfile", "select x.into outfile", "explain delete from tabReport", "explainx", "with x as (select 1) delete from tabReport", "select `__Auth`.password from `__Auth`", "select concat('__', 'auth')", "\\u00a0select 1", "\\ufeffselect 1", "ſelect 1"]
[[t, out(lambda: f(t))[0], f(t, throw=False), out(lambda: f(t, False))[0]] for t in texts]''', "run"),
 ("qa5d SQ4 sec explain", '''
r = []
for q in ("explain select name from `tabM5 Perm Doc` where name='d-a'",):
    report5d("Q5D Query", query=q); forget_hash("document_cache::Report::Q5D Query")
    r.append(table(rp("Q5D Query"))[0])
r''', "run"),
 ("qa5d SQ5 sec a query and the row filter", '''
report5d("Q5D Query", query="select name as `Name:Data`, ref as `Ref:Data`, secret, email_addr from `tabM5 Perm Doc` where name like 'd-%%' order by name")
a = table(rp("Q5D Query", user=CLERK))
report5d("Q5D Query", query="select name as `Name:Data`, ref as `Other:Link/M5 Perm Ref`, phone as `Telephone` from `tabM5 Perm Doc` where name like 'd-%%' order by name")
forget_hash("document_cache::Report::Q5D Query")
[a, table(rp("Q5D Query", user=CLERK))]''', "run"),
]

FILTERED = [
 ("qa5d FD1 no match filters: a new list of the same rows", '''
row = {"ref": "ref-c", "phone": "5551234567"}
data = [row, None, {}]
r = fd(PR, [col5d("ref", "Link", PR)], data, "Administrator")
[r, r is data, r[0] is row, fd(PR, [], [], "Administrator"), fd(PR, [], [{"a": 1}], CLERK)]''', "run"),
 ("qa5d FD2 dict rows", '''
c = [col5d("name", "Link", PD), col5d("ref", "Link", PR)]
[fd(PR, c, [{"name": n, "ref": r} for n in ("d-a", "") for r in ("ref-a", "ref-b", "ref-c", "", None, "ref-nope")], u) for u in (CLERK, CLERK2, OTHER)]''', "run"),
 ("qa5d FD3 list rows", '''
c = ["Name:Data", "Ref:Link/M5 Perm Ref:100"]
rows = [["x", r] for r in ("ref-a", "ref-b", "ref-c", "", None, "ref-nope")]
[fd(PR, c, rows), fd(PR, c, [tuple(x) for x in rows]), fd(PR, c, rows, "Administrator"), fd(PR, c, [["x"]]), fd(PR, c, [["x", "ref-c"], ["x"], []]), fd(PR, c, [[], ["x", "ref-c"]])]''', "run"),
 ("qa5d FD4 as ERPNext's timesheet summary calls it", '''
from frappe.desk.query_report import get_filtered_data
def execute():
    columns = [col5d("ref", "Link", PR), col5d("hours", "Float")]
    data = [{"ref": "ref-a", "hours": 1.5}, {"ref": "ref-c", "hours": 2.0}]
    return get_filtered_data(PR, columns, data, frappe.session.user)
[as_user(u, execute) for u in (CLERK, "Administrator")]''', "run"),
 ("qa5d FD5 sec masked fields", '''
c = [col5d("name", "Link", PD)]
rows = [{"name": "d-a", "phone": "5551234567", "email_addr": "a@example.com", "due": datetime.date(2026, 1, 2), "Phone": "5551234567"}, {"name": "d-a"}, frappe._dict(phone=5551234567), {"phone": ""}]
[fd(PD, c, [dict(x) for x in rows]), fd(PD, c, [dict(x) for x in rows], "Administrator"), fd(PD, c, [["d-a"]]), fd(PD, c, [None]), fd(PD, c, [])]''', "run"),
 ("qa5d FD6 sec shared rows", '''
c = [col5d("name", "Link", PD), col5d("ref", "Link", PR)]
rows = lambda: [{"name": n, "ref": "ref-c"} for n in ("d-a", "d-c", "d-nope", None)]
a = fd(PD, c, rows())
ins("DocShare", "q5d-share", user=CLERK, share_doctype=PD, share_name="d-a", read=1)
b = fd(PD, c, rows())
frappe.db.sql("update tabDocShare set `read`=0, report=1 where name='q5d-share'") if "report" in frappe.db.get_table_columns("DocShare") else None
[a, b, fd(PD, c, [{"name": "", "ref": "ref-c"}]), fd(PD, [col5d("name", "Data"), c[1]], rows()), fd(PR, c, rows())]''', "run"),
 ("qa5d FD7 sec two columns to one DocType", '''
two = [col5d("ref", "Link", PR), col5d("other", "Link", PR)]
rows = [{"ref": a, "other": b} for a in ("ref-a", "ref-c") for b in ("ref-a", "ref-c", None)]
[fd(PR, two, rows), fd(PR, two[::-1], rows), fd(PR, two, [{"ref": "ref-c", "other": None}]), fd(PR, two, [["ref-c", "ref-a"], ["ref-a", "ref-c"]])]''', "run"),
 ("qa5d FD8 columns of other forms", '''
rows = [{"ref": "ref-c", "t": PR}]
[fd(PR, [c, col5d("t")], rows) for c in (col5d("ref", "Data"), col5d("ref", "Dynamic Link", "t"), col5d("ref", "Link", PR, ignore_user_permissions=1), col5d("ref", "Link", PR, hidden=1), col5d("Ref", "Link", PR), "Ref:Link/M5 Perm Ref")]''', "run"),
 ("qa5d FD9 broken columns", '''
rows = [{"ref": "ref-c"}]
[fd(PR, c, rows) for c in ([col5d("ref", "Link")], [col5d("ref", "Link", "Q5D Nope")], [{"width": 1}], ["Ref:Link/a/b"], None)] + [fd("Q5D Nope", [], rows), fd(None, [], rows)]''', "run"),
 ("qa5d FD10 sec User Permissions on the DocType itself", '''
c = [col5d("name", "Link", PR), col5d("n", "Int")]
rows = [{"name": r, "n": 1} for r in ("ref-a", "ref-b", "ref-c")]
ins("User Permission", "q5d-up1", user=CLERK, allow=PD, for_value="d-b", apply_to_all_doctypes=1)
frappe.cache.hdel("user_permissions", CLERK)
try:
    r = [fd(PR, c, rows), fd(PD, [col5d("d", "Link", PD), col5d("ref", "Link", PR)], [{"d": d, "ref": r} for d in ("d-a", "d-b", "d-c") for r in ("ref-a", "ref-c")]), fd(OD, [col5d("d", "Link", PD)], [{"d": "d-a"}, {"d": "d-b"}])]
finally:
    frappe.cache.hdel("user_permissions", CLERK)
r''', "run"),
 ("qa5d FD11 sec no plain read on the DocType: nothing passes", '''
c = [col5d("name", "Link", OD), col5d("ref", "Link", PR)]
rows = [{"name": n, "ref": r} for n in ("own-clerk", "own-admin", "own-other", "own-hidden") for r in ("ref-a", None, "ref-c")]
[fd(OD, c, [dict(x) for x in rows]), fd(OD, c[:1], [dict(x) for x in rows]), fd("M5 Select Doc", c[1:], [{"ref": "ref-a"}, {"ref": ""}])]''', "run"),
 ("qa5d FD12 sec owner column", '''
c = [col5d("name", "Link", OD), col5d("owner", "Link", "User"), col5d("ref", "Link", PR)]
rows = [{"name": n, "owner": o, "ref": r} for n, o in (("own-clerk", CLERK), ("own-other", "Administrator")) for r in ("ref-a", "ref-c", None)]
a = with_perm({(OD, "M5 Clerk"): {"report": 1}}, lambda: fd(OD, c, [dict(x) for x in rows]))
b = with_perm({(OD, "M5 Clerk"): {"report": 1, "if_owner": 0}}, lambda: fd(OD, c, [dict(x) for x in rows]))
[a, b, fd(PR, [col5d("owner", "Link", "User"), c[2]], [{"owner": CLERK2, "ref": "x"}, {"owner": CLERK, "ref": "x"}, {"owner": "m5-follow@example.com"}], CLERK2)]''', "run"),
 ("qa5d FD13 sec the user of the call and the user of the session", '''
c = [col5d("ref", "Link", PR)]
rows = [{"ref": r, "phone": "5551234567"} for r in ("ref-a", "ref-c")]
[fd(dt, c, [dict(x) for x in rows], u, s) for dt in (PR, PD, OD) for u, s in ((CLERK, "Administrator"), ("Administrator", CLERK), (CLERK, OTHER), (OTHER, CLERK), (None, CLERK), ("Guest", "Guest"))]''', "run"),
 ("qa5d FD14 sec several values and conflicting DocTypes", '''
ins("User Permission", "q5d-up1", user=CLERK, allow=PR, for_value="ref-c", apply_to_all_doctypes=1)
ins("User Permission", "q5d-up2", user=CLERK, allow=SD, for_value="s-alpha", apply_to_all_doctypes=1)
frappe.cache.hdel("user_permissions", CLERK)
c = [col5d("ref", "Link", PR), col5d("s", "Link", SD)]
try:
    r = fd(PR, c, [{"ref": a, "s": b} for a in ("ref-a", "ref-b", "ref-c") for b in ("s-alpha", "s-beta", None)])
finally:
    frappe.cache.hdel("user_permissions", CLERK)
r''', "run"),
 ("qa5d FD15 sec a tree", '''
c = [col5d("t", "Link", "M5 Tree")]
fd("M5 Tree", c, [{"t": t} for t in ("t-root", "t-a", "t-a1", "t-a2", "t-a2x", "t-b", "t-nope", None)], "m5-tree@example.com")''', "run"),
 ("qa5d FD16 sec strict User Permissions", '''
c = [col5d("ref", "Link", PR), col5d("n", "Int")]
rows = [{"ref": r, "n": 1} for r in ("ref-a", "ref-c", None, "", "ref-nope")]
[with_setting("apply_strict_user_permissions", v, lambda: fd(PR, c, [dict(x) for x in rows])) for v in (0, 1)]''', "run"),
 ("qa5d FD17 values of other types and cases", '''
c = [col5d("ref", "Link", PR)]
fd(PR, c, [{"ref": v} for v in ("REF-C", "ref-c ", "Ref-A", " ref-a", 5, 0, ["ref-c"], ("ref-c",), {"name": "ref-c"}, "")])''', "run"),
 ("qa5d FD18 rows with some of the values", '''
two = [col5d("a"), col5d("ref", "Link", PR)]
[fd(PR, two, [{"a": 1}, {"a": 1, "ref": "ref-c"}, {"a": 2, "ref": "ref-a"}]), fd(PR, two, [{"a": 1, "ref": None}, {"a": 1, "ref": "ref-c"}]), fd(PR, two, [{"a": 1, "b": 2}, {"a": 1, "ref": "ref-c"}]), fd(PR, two, [{"a": 1, "b": None}, {"ref": "ref-c"}]), fd(PR, two, [{"a": 1}, {"ref": "ref-c"}, {"ref": "ref-a"}])]''', "run"),
]

SECCOLS = [
 ("qa5d SC1 sec custom column with a second link", '''
a = ([col5d("ref", "Link", PR), col5d("n", "Int")], [["ref-a", 1], ["ref-c", 2]])
[table(says(a, user=CLERK, custom_columns=c)) for c in (None, [{**col5d("x", "Link", PR), "insert_after_index": 5}], [{**col5d("x", "Link", PR), "insert_after_index": -1}], [{**col5d("ref", "Data"), "insert_after_index": 5}])]''', "run"),
 ("qa5d SC2 sec saved column with another type", '''
a = ([col5d("ref", "Link", PR), col5d("n", "Int")], [["ref-a", 1], ["ref-c", 2]])
r = []
for cols in ([col5d("ref", "Data")], [col5d("n", "Int")], [col5d("ref", "Link", PR), {**col5d("x", "Link", PR), "link_field": "n"}]):
    report5d("Q5D Custom", json=json.dumps({"columns": cols}))
    forget_hash("document_cache::Report::Q5D Custom")
    r.append(table(says(a, "Q5D Custom", user=CLERK)))
r''', "run"),
 ("qa5d SC3 sec rows and columns of a script", '''
[table(rp("Q5D Script", user=CLERK)), table(says(([col5d("name", "Link", PD)], [{"name": "d-a", "secret": "s-a", "other": {"phone": "5551234567"}}]), user=CLERK))]''', "run"),
 ("qa5d SC4 sec titles of a custom column", '''
a = ([col5d("v")], [["d-a"], ["d-b"], ["d-c"], ["pq-hidden"], ["q5c-l1"], ["s-alpha"]])
[says(a, user=CLERK, custom_columns=[{**col5d("v", "Link", dt), "insert_after_index": 0}])[1] for dt in (PD, FLB, SD, "User")]''', "run"),
]

EXPORTS = [
 ("qa5d EX1 CSV and what is left", '''
[with_perm(EXPORT, lambda: xp({"report_name": n, "file_format_type": "CSV", "filters": "{}"}, u)) for n in ("Q5D Script", "Q5D Total") for u in ("Administrator", CLERK)]''', "run"),
 ("qa5d EX2 sec who may export", '''
f = {"report_name": "Q5D Query", "file_format_type": "CSV"}
[[u, (r := xp(f, u))[0], r[2:5]] for u in (CLERK, CLERK2, OTHER, WEB, "Guest")]''', "run"),
 ("qa5d EX3 sec export of a custom report", '''
r = [xp({"report_name": "Q5D Custom Other", "file_format_type": "CSV"}, CLERK)]
r.append(with_perm(EXPORT, lambda: xp({"report_name": "Q5D Custom Other", "file_format_type": "CSV"}, CLERK)))
r.append(with_perm({(PR, "System Manager"): {"export": 0}}, lambda: xp({"report_name": "Q5D Custom Other", "file_format_type": "CSV"})[0]))
r.append(with_perm({(PD, "System Manager"): {"export": 0}}, lambda: with_role5d(CLERK2, "System Manager", lambda: xp({"report_name": "Q5D Query", "file_format_type": "CSV"}, CLERK2)[0])))
r''', "run"),
 ("qa5d EX4 sec a clerk's file has the clerk's rows", '''
with_perm(EXPORT, lambda: [(r := xp({"report_name": n, "file_format_type": f, "visible_idx": v, "include_hidden_columns": 1}, CLERK))[0] or r[1] for n, f, v in (("Q5D Query", "CSV", None), ("Q5D Query", "CSV", "[2, 0, 5]"), ("Q5D Script", "CSV", None), ("Q5D Script", "Excel", None))])''', "run"),
 ("qa5d EX5 reports that cannot run", '''
[(r := xp({"report_name": n, "file_format_type": "CSV", "filters": f}, u))[:4] for n, f, u in ((None, None, "Administrator"), ("Q5D Missing", None, "Administrator"), ("Q5D Missing", None, CLERK), ("Q5D Disabled", None, "Administrator"), ("Q5D Role SM", None, CLERK), ("Q5D Noquery", None, "Administrator"), ("Q5D Query", "junk", "Administrator"), ("Q5D Query Cols", '{"ref": "ref-c"}', CLERK), ("Q5D Loop A", None, "Guest"))]''', "run"),
 ("qa5d EX6 nothing to export", '''
[xs(v, whole=True) for v in (([], []), ([], [{"a": 1}]), ([col5d("a")], []), ([col5d("a")], None))] + [xp({"report_name": "Q5D Builder", "file_format_type": "CSV"}), xp({"report_name": "Q5D Prepared", "file_format_type": "CSV"})]''', "run"),
 ("qa5d EX7 the format", '''
[xs(([col5d("a")], [["x"]]), {"file_format_type": f}, whole=True) for f in ("PDF", "csv", "excel", "", None, "XLSX")]''', "run"),
 ("qa5d EX8 the format is refused after the run", '''
seen = []
def act(filters):
    seen.append(1)
    return [col5d("a")], []
frappe.flags.q5d = act
r = xp({"report_name": "Q5D Script", "file_format_type": "PDF"})[0]
frappe.flags.pop("q5d")
[r, seen]''', "run"),
 ("qa5d EX9 parameters dropped and parsed", '''
frappe.flags.q5d = lambda filters: ([col5d("a")], [[json.dumps(filters, sort_keys=True)]])
r = xp({"report_name": "Q5D Script", "file_format_type": "CSV", "filters": '{"x": 1}', "cmd": "x", "data": "y", "csrf_token": "z", "ignore_permissions": "1", "view": "Report", "user": CLERK, "join": "left join", "file_name": "other", "q5d": "1"})
frappe.flags.pop("q5d")
r''', "run"),
 ("qa5d EX10 a prepared report", '''
prep5d("q5d-p1", "Q5D Prepared", {"result": [{"name": "d-a", "spent": 90061, "due": "2026-01-02", "at": "2026-01-02 03:04:05"}], "columns": [col5d("name", "Link", PD), col5d("spent", "Duration"), col5d("due", "Date"), col5d("at", "Datetime")]})
prep5d("q5d-p2", "Q5D Prepared", owner=CLERK, status="Error", error_message="q5d bad")
prep5d("q5d-p3", "Q5D Prepared", [["Name:Link/M5 Search Doc:100", "Amount:Int"], ["s-alpha", 1]], filters='{"o":1}')
f = {"report_name": "Q5D Prepared", "file_format_type": "CSV"}
[xp({**f, "filters": "{}"})[:4], xp({**f, "filters": "{}", "file_format_type": "Excel"})[1], with_perm(EXPORT, lambda: xp({**f, "filters": "{}"}, CLERK)[:4]), with_perm(EXPORT, lambda: xp({**f, "filters": json.dumps({"prepared_report_name": "q5d-p1"})}, CLERK)[:3]), xp({**f, "filters": '{"o": 1}'})[:4]]''', "run"),
 ("qa5d EX11 as ERPNext's profit and loss test calls it", '''
c = [col5d("account", "Data"), col5d("currency", "Link", "Currency", hidden=1), col5d("total", "Currency", "currency")]
d = [{"account": "Income", "currency": "INR", "total": 100.5, "indent": 0}, {"account": "Sales", "currency": "INR", "total": 100.5, "indent": 1}, {}, {"account": "Expense", "currency": "INR", "total": -5}]
xs((c, d), {"filters": frappe._dict(company="Q5D", period_start_date="2026-01-01"), "visible_idx": [0, 1, 2, 3]})''', "run"),
 ("qa5d EX12 a custom report", '''
[xp({"report_name": "Q5D Custom", "file_format_type": "CSV", "filters": '{"note": "mine"}', "include_filters": "1"})[1], xp({"report_name": "Q5D Custom", "file_format_type": "CSV", "custom_columns": json.dumps([{**col5d("title"), "doctype": PD, "link_field": {"fieldname": "name"}, "insert_after_index": 0}])})[1],
 xp({"report_name": "Q5D Script", "file_format_type": "CSV", "custom_columns": "junk"})[0]]''', "run"),
 ("qa5d EX13 in the user's language", '''
a = ([{**col5d("a"), "label": "Yes"}, col5d("n", "Int")], [["No", 1]])
in_lang("de", lambda: [xs(a, report="Q5D Total"), xs(a, {"filters": '{"translate_data": 1}'}), xs(([], []), whole=True)])''', "run"),
 ("qa5d EX14 cold and warm", '[xp({"report_name": "Q5D Script", "file_format_type": f, "filters": "{}"})[1] for f in ("CSV", "Excel")]', "run"),
]

CSVFORM = [
 ("qa5d CV1 every type", '''
types = ("Data", "Currency", "Int", "Float", "Percent", "Duration", "Check", "Date", "Datetime", "Time", "Link", "Text Editor", None)
c = [col5d(f"c{i}", t, PD if t == "Link" else None) for i, t in enumerate(types)]
t = datetime.timedelta(hours=26, minutes=3)
rows = [["x", 1234.567, 2, 2.50, 50.0, 93784, 1, datetime.date(2026, 1, 2), datetime.datetime(2026, 1, 2, 3, 4, 5, 678), t, "'d-a'", "<p>a <b>b</b></p>", None], ["y", "2.5", None, "", 0, "60", 0, "2026-01-02", "2026-01-02 03:04:05", datetime.time(1, 2), "'", "plain", [1, 2]], [None] * 13]
xs((c, rows))''', "run"),
 ("qa5d CV2 dates and numbers in the user's formats", '''
c = [col5d("d", "Date"), col5d("t", "Datetime"), col5d("n", "Currency", precision=2), col5d("m", "Currency", precision=0), col5d("p", "Currency", precision="3"), col5d("u", "Duration")]
rows = lambda: [[datetime.date(2026, 1, 2), datetime.datetime(2026, 1, 2, 3, 4, 5), 1.005, 1.6, 2, 59]]
[with_formats(lambda: xs((c[:4] + c[5:], [r[:4] + r[5:] for r in rows()])), date_format="dd-mm-yyyy", time_format="HH:mm"), xs((c, rows()), whole=True)[:4], xs(([col5d("m", "Currency", precision=1)], [["1.55"]]), whole=True)[0], xs(([col5d("d", "Date")], [["junk"]]), whole=True)[0]]''', "run"),
 ("qa5d CV3 quoting, line breaks and formulas", '''
vals = ["a,b", 'say "x"', "line\\nbreak", "cr\\rlf\\r\\n", "=1+1", "+1", "-1", "@x", "\\ttab", "\\r", " =1", "'=1", "", "ü€", "a;b", "0012", "<b>=1</b>", "a & b < c", "&amp;", "\\x00x"]
xs(([col5d("a")], [[v] for v in vals]))["filecontent"]''', "run"),
 ("qa5d CV4 the csv parameters", '''
a = lambda: ([col5d("a"), col5d("n", "Float"), col5d("i", "Int")], [["x;y", 1234.5, 7], ["1.5", -0.25, None]])
[(r := xs(a(), f, whole=True))[0] or r[1]["filecontent"] for f in ({"csv_delimiter": ";"}, {"csv_delimiter": "\\t"}, {"csv_delimiter": ";;"}, {"csv_delimiter": ""}, {"csv_delimiter": None}, {"csv_quoting": "0"}, {"csv_quoting": "1"}, {"csv_quoting": "2"}, {"csv_quoting": "3"}, {"csv_quoting": "4"}, {"csv_quoting": "9"}, {"csv_quoting": "x"},
  {"csv_decimal_sep": ","}, {"csv_decimal_sep": ",", "csv_delimiter": ";"}, {"csv_decimal_sep": ""}, {"csv_decimal_sep": "x"})]''', "run"),
 ("qa5d CV5 selected rows", '''
a = lambda: ([col5d("a"), col5d("n", "Int")], [[f"r{i}", i] for i in range(5)])
[[rep, f, (r := xs(a(), f, report=rep, whole=True))[0] or r[1]["filecontent"]] for rep in ("Q5D Script", "Q5D Total") for f in ({"visible_idx": "[3, 0, 3]"}, {"visible_idx": [4, 1]}, {"visible_idx": "[]"}, {"visible_idx": "[9, -1, 2]"}, {"visible_idx": "[1]", "ignore_visible_idx": "1"}, {"visible_idx": "[1]", "ignore_visible_idx": "0"}, {"visible_idx": "[1]", "ignore_visible_idx": "false"}, {"visible_idx": "[5]"}, {"visible_idx": "[99]"}, {"visible_idx": '["1"]'}, {"visible_idx": "junk"})]''', "run"),
 ("qa5d CV6 hidden columns, labels and widths", '''
a = lambda: ([col5d("a", hidden=1), col5d("b", hidden=0), {"fieldname": "c", "label": "C C"}, {"fieldname": "d"}], [{"a": 1, "b": 2, "C C": 3, "d": 4}, {"a": 5}])
[xs(a(), {"include_hidden_columns": h}, report=rep)["filecontent"] for rep in ("Q5D Script", "Q5D Total") for h in (None, "0", "1", 1, "true")]''', "run"),
 ("qa5d CV7 indentation", '''
a = lambda: ([col5d("a"), col5d("b")], [{"a": "root", "b": 1, "indent": 0}, {"a": "child", "b": 2, "indent": 1}, {"a": "leaf", "indent": "2"}, {"a": None, "indent": 1.5}, {"a": 5, "indent": 1}, {"a": "neg", "indent": -1}, {"a": "x", "indent": None}])
[xs(a(), {"include_indentation": i})["filecontent"] for i in (None, "0", "1")] + [xs(([col5d("h", hidden=1), col5d("a")], [{"h": "h", "a": "child", "indent": 1}]), {"include_indentation": "1"})["filecontent"]]''', "run"),
 ("qa5d CV8 filters above the table and in the name", '''
a = lambda: ([col5d("a")], [["x"]])
f = {"filters": '{"company": "Q5D", "many": ["a", "b"], "flag": "Yes", "off": "No", "n": 5, "d": "2026-01-02", "empty": "", "none": null}', "applied_filters": '{"Company": "Q5D", "Many": ["a", 5, null], "Flag": "Yes", "Zero": 0, "=Bad": "=1+1", "Html": "<b>x</b>"}'}
[(r := xs(a(), {**f, **k}, whole=True))[0] or [r[1]["filename"], r[1]["filecontent"]] for k in ({"include_filters": "1"}, {"include_filters": "0"}, {}, {"include_filters": "1", "applied_filters": None}, {"include_filters": "1", "filters": None}, {"include_filters": "1", "applied_filters": "{}"}, {"include_filters": "1", "filters": '{"l": [1, 2]}'}, {"include_filters": "1", "filters": '{"l": ["a/b", "c"], "x": "../../etc"}'}, {"include_filters": "1", "filters": "[]"})]''', "run"),
 ("qa5d CV9 a long file name", '''
f = {"include_filters": "1", "filters": json.dumps({"a": "x" * 100, "b": "y" * 100, "c": "z" * 60, "d": "end"})}
r = xs(([col5d("a")], [["x"]]), f)
[r["filename"], len(r["filename"]), qr.valid_report_name("x" * 190, "y" * 9), qr.valid_report_name("x" * 190, "y" * 10)]''', "run"),
 ("qa5d CV10 list rows from a patched filter", '''
orig = qr.get_filtered_data
qr.get_filtered_data = lambda dt, columns, data, user: [["h", "a", 3600], ["h2", None, 0]]
try:
    r = xs(([col5d("h", hidden=1), col5d("a"), col5d("u", "Duration")], [[1, 2, 3]]))["filecontent"]
finally:
    qr.get_filtered_data = orig
r''', "run"),
]

XLSXFORM = [
 ("qa5d XL1 every type", '''
types = ("Data", "Currency", "Int", "Float", "Percent", "Duration", "Check", "Date", "Datetime", "Time", "Link", "Text Editor", None)
c = [col5d(f"c{i}", t, PD if t == "Link" else None, width=i * 40) for i, t in enumerate(types)]
rows = [["x", 1234.567, 2, 2.50, 50.0, 93784, 1, datetime.date(2026, 1, 2), datetime.datetime(2026, 1, 2, 3, 4, 5), datetime.timedelta(hours=26, minutes=3), "'d-a'", "<p>a <b>b</b></p>", None], ["y", "2.5", None, "", 0, "60", 0, "2026-01-02", "2026-01-02 03:04:05", datetime.time(1, 2), "z", "=1+1", True], [None] * 13]
xs((c, rows), fmt="Excel")''', "run"),
 ("qa5d XL2 total row, filters above and indentation", '''
a = lambda: ([col5d("a"), col5d("n", "Currency", "cur", width=150), col5d("cur", "Link", "Currency", hidden=1), col5d("p", "Percent")], [{"a": "root", "n": 10.5, "cur": "INR", "p": 50, "indent": 0}, {"a": "child", "n": 1, "cur": "USD", "p": 100, "indent": 1}, {"a": "leaf", "n": 2, "cur": "JPY", "p": None, "indent": 2}])
[xs(a(), f, report="Q5D Total", fmt="Excel") for f in ({}, {"include_indentation": "1", "include_filters": "1", "filters": '{"company": "Q5D"}', "applied_filters": '{"Company": "Q5D", "From": "2026-01-02"}'}, {"visible_idx": "[2, 0]", "include_hidden_columns": "1"})]''', "run"),
 ("qa5d XL3 currencies and precisions", '''
c = [col5d("cur", "Link", "Currency"), col5d("n", "Currency", "cur"), col5d("m", "Currency", "INR"), col5d("k", "Currency"), col5d("q", "Currency", "cur", precision=3), col5d("f", "Float", precision=1), col5d("o", "Currency", "Currency:cur:name"), col5d("w", "Currency", "a:b")]
rows = [[x, 1234.5, 1234.5, 1234.5, 1.23456, 1.25, -1, 2] for x in ("INR", "USD", "JPY", "SAR", "Q5D", None)]
[xs((c, [list(r) for r in rows]), fmt="Excel"), with_formats(lambda: xs((c, [list(r) for r in rows[:1]]), fmt="Excel"), currency_precision=3), with_formats(lambda: xs((c, [list(r) for r in rows[:1]]), fmt="Excel"), number_format="#.###,##")]''', "run"),
 ("qa5d XL4 dates in the user's formats", '''
c = [col5d("d", "Date"), col5d("t", "Datetime"), col5d("h", "Time")]
rows = lambda: [[datetime.date(2026, 1, 2), datetime.datetime(2026, 1, 2, 3, 4, 5), datetime.timedelta(hours=1)], ["2026-01-02", "junk", "01:02:03"], [datetime.date(1899, 12, 31), datetime.date(2026, 1, 2), None]]
[xs((c, rows()), fmt="Excel"), with_formats(lambda: xs((c, rows()), fmt="Excel"), date_format="dd/mm/yyyy", time_format="HH:mm")]''', "run"),
 ("qa5d XL5 text", '''
vals = ["=1+1", "+1", "http://example.com", "line\\nbreak", "\\x00\\x0bx", "<b>=1</b>", "a & b", "0012", " pad ", "x" * 33000, "ü€", "'q", "{=1}", "mailto:x@example.com", "12.5"]
r = xs(([col5d("a", width=400)], [[v] for v in vals]), fmt="Excel")
r["filecontent"]["rows"] = [[[len(c[0]) if isinstance(c[0], str) and len(c[0]) > 100 else c[0], *c[1:]] for c in row] for row in r["filecontent"]["rows"]]
r''', "run"),
 ("qa5d XL6 the sheet's name", '''
import io
from openpyxl import load_workbook
from frappe.utils.xlsxutils import make_xlsx
def sheet(n):
    wb = load_workbook(io.BytesIO(make_xlsx([["a", 1]], n).getvalue()))
    return [wb.sheetnames, wb.active["A1"].value, wb.active["A1"].font.b]
[[n, out(lambda: sheet(n))[0]] for n in ("Q5D Total", "A" * 40, "a/b\\\\c[d]e:f*g?h", "'quoted'", "it's", "History", "")]''', "run"),
 ("qa5d XL7 styles from the report's module", '''
a = ([col5d("a"), col5d("n", "Currency")], [["x", 1.5], ["y", 2]])
r = [xs(a, fmt="Excel", report="Q5D Styled")]
frappe.flags.q5d_styles = lambda metadata: None
r.append(xs(a, fmt="Excel", report="Q5D Styled"))
seen = []
def act(m):
    seen.append([type(m).__module__ + "." + type(m).__qualname__, m.report_name, m.filters, bool(m.has_total_row), m.has_indentation, m.applied_filters_map, m.column_map, m.row_map])
    return {}
frappe.flags.q5d_styles = act
r.append(xs(a, {"include_filters": "1", "filters": '{"x": "y"}', "applied_filters": '{"X": "y"}', "include_indentation": "1"}, fmt="Excel", report="Q5D Styled"))
frappe.flags.pop("q5d_styles")
[r, seen, xs(a, {"file_format_type": "CSV"}, report="Q5D Styled")["filename"]]''', "run"),
 ("qa5d XL8 styles of a custom report", '''
report5d("Q5D Custom Bare", reference_report="Q5D Styled")
frappe.flags.q5d = ([col5d("a")], [["x"]])
r = xp({"report_name": "Q5D Custom Bare", "file_format_type": "Excel"})[1]
frappe.flags.pop("q5d")
r''', "run"),
 ("qa5d XL9 one cell of each style by the function itself", '''
from frappe.utils.xlsxutils import XLSXMetadata, XLSXStyleBuilder
import inspect
[str(inspect.signature(XLSXMetadata)), str(inspect.signature(XLSXStyleBuilder)), sorted(n for n in dir(XLSXStyleBuilder) if not n.startswith("_")), sorted(n for n in dir(XLSXMetadata) if not n.startswith("_"))]''', "run"),
]

BACKGROUND = [
 ("qa5d BG1 the job of a query report", '''
f = {"report_name": "Q5D Script", "file_format_type": "Excel", "filters": '{"a": "x"}', "applied_filters": '{"A": "x"}', "visible_idx": "[0]", "export_in_background": "1", "csv_delimiter": ";", "csv_quoting": "1", "csv_decimal_sep": ",", "include_filters": "1", "cmd": XQR}
[xp(f), with_perm(EXPORT, lambda: xp({"report_name": "Q5D Script", "file_format_type": "CSV", "export_in_background": 1}, CLERK))]''', "run"),
 ("qa5d BG2 the flag's forms", '''
[[v, (r := xp({"report_name": "Q5D Query", "file_format_type": "CSV", "export_in_background": v}))[0], len(r[5]), sorted(r[1])] for v in ("0", "", None, "2", "-1", "true", 1.5, "1.5")]''', "run"),
 ("qa5d BG3 sec refused before the queue, checked again in the job", '''
[(r := xp({"report_name": n, "file_format_type": "PDF", "export_in_background": "1"}, u))[:4:2] + [len(r[5])] for n, u in (("Q5D Query", CLERK), ("Q5D Missing", "Administrator"), ("Q5D Role SM", "Administrator"), ("Q5D Query", "Guest"))] + [with_perm(EXPORT, lambda: [(r := xp({"report_name": n, "file_format_type": "CSV", "export_in_background": "1"}, CLERK))[0], r[2], len(r[5])]) for n in ("Q5D Role SM", "Q5D Disabled")]''', "run"),
 ("qa5d BG4 the job's file, without the mail", '''
import frappe.desk.utils as du
orig, seen = du.send_report_email, []
du.send_report_email = lambda *a, **k: seen.append([[file5d({"filecontent": x})["filecontent"] if isinstance(x, bytes) else x for x in a], k])
frappe.flags.q5d = ([col5d("a")], [["x"], ["y"]])
try:
    r = [out(lambda: qr.run_export_query_job(user_email="m5-x@example.com", form_params=frappe._dict({"report_name": "Q5D Script", "file_format_type": t, "filters": {"a": "x"}, "include_filters": "1", "visible_idx": [1]}), csv_params={"delimiter": ";", "quoting": 2, "decimal_sep": "."}))[0] for t in ("CSV", "Excel", "PDF")]
finally:
    du.send_report_email = orig
    frappe.flags.pop("q5d")
[r, seen, sorted(frappe.local.response)]''', "run"),
 ("qa5d BG5 the job of a report with no columns", '''
frappe.flags.q5d = ([], [])
r = out(lambda: qr.run_export_query_job(user_email="m5-x@example.com", form_params=frappe._dict({"report_name": "Q5D Script", "file_format_type": "CSV"}), csv_params={"delimiter": ",", "quoting": 2, "decimal_sep": "."}))[0]
frappe.flags.pop("q5d")
[r, sorted(frappe.local.response)]''', "run"),
 ("qa5d BG6 the job's File, the mail recorded", """
def go(fmt, **form):
    frappe.flags.q5d = ([col5d("name"), col5d("n", "Int")], [["a", 1], ["b", 2]])
    try:
        return mailed5d(lambda: qr.run_export_query_job(user_email="m5-x@example.com", form_params=frappe._dict({"report_name": "Q5D Script", "file_format_type": fmt, "filters": "{}", **form}), csv_params={"delimiter": ",", "quoting": 2, "decimal_sep": "."}))
    finally:
        frappe.flags.pop("q5d", None)
[go("CSV"), as_user(CLERK, lambda: go("CSV")), go("CSV", include_filters=1, filters={"note": "x/y"}), go("CSV", include_filters=1, filters='{"note": "x"}'), go("PDF")]""", "run"),
]

REPORTVIEW = [
 ("qa5d RV1 CSV, the owner column and the access log", '[xv({"report_name": "Q5D Builder", "filters": \'[["M5 Perm Doc", "amount", ">", 15]]\'}), with_perm(EXPORT, lambda: xv({"order_by": "amount desc"}, CLERK))]', "run"),
 ("qa5d RV2 sec who may export", '[[u, xv({}, u)] for u in (CLERK, OTHER, WEB, "Guest")]', "run"),
 ("qa5d RV3 sec export as owner only", '''
f = {"doctype": OD, "fields": '["name"]'}
own = {(OD, "M5 Clerk"): {"export": 1}}
[with_perm(own, lambda: xv({**f, **x}, CLERK)[:2]) for x in ({}, {"filters": '{"owner": "m5-clerk@example.com"}'}, {"filters": '{"name": "q5d-nope"}'}, {"filters": '{"name": "own-other"}'}, {"filters": '{"owner": "m5-clerk@example.com"}', "add_totals_row": "1"})] + [xv(f, CLERK)[0]]''', "run"),
 ("qa5d RV4 forms of a field", '''
r = []
for x in ('["`tabM5 Perm Doc`.`name`", "`tabM5 Perm Doc`.`title`", "`tabM5 Perm Doc`.`due`"]', '["*"]', '["name", "owner", "modified", "docstatus", "_user_tags"]', '["count(name) as n"]', '[{"COUNT": "name", "as": "n"}]', '["ref.title"]', '["nope"]', '[]', '"name"', "name,amount", None):
    r.append([x, (a := xv({"fields": x, "order_by": None if x and "COUNT" in x.upper() else "name asc"}))[0] or a[1]["filecontent"]])
r''', "run"),
 ("qa5d RV5 sec permission levels and masks", '''
f = '["name", "phone", "secret", "due", "email_addr"]'
[with_perm(EXPORT, lambda: (a := xv({"fields": f, "file_format_type": t}, CLERK))[0] or a[1]) for t in ("CSV", "Excel")] + [xv({"fields": f})[1]["filecontent"], with_perm(EXPORT, lambda: xv({"fields": '["secret"]'}, CLERK)[:2])]''', "run"),
 ("qa5d RV6 filters, order and page", '''
[(a := xv(x))[0] or a[1]["filecontent"] for x in ({"filters": '{"amount": [">", 15]}', "page_length": "2"}, {"filters": '[["amount", ">", 15]]', "start": "1", "page_length": "2"}, {"limit_page_length": "1"}, {"or_filters": '{"name": "d-a", "amount": 20}'}, {"order_by": "`tabM5 Perm Doc`.`amount` desc"}, {"order_by": "nope"}, {"group_by": "`tabM5 Perm Doc`.`ref`", "fields": '["ref", {"SUM": "amount", "as": "total"}]', "order_by": "total desc"}, {"filters": "junk"}, {"filters": '{"name": "q5d-nope"}'})]''', "run"),
 ("qa5d RV7 selected rows and the client's order", '''
[(a := xv(x))[0] or a[1]["filecontent"] for x in ({"selected_items": '["d-b", "d-a"]'}, {"selected_items": "[]"}, {"selected_items": '["q5d-nope"]'}, {"visible_names": '["d-c", "d-a", "d-c", "q5d-nope"]', "page_length": "1", "order_by": "amount desc"}, {"visible_names": "[]"}, {"visible_names": '"d-a"'}, {"visible_names": '["d-c", "d-a"]', "selected_items": '["d-a", "d-b"]'},
  {"visible_names": '["d-c", "d-a"]', "fields": '["amount"]'}, {"visible_names": '["d-c", "d-a"]', "fields": '["`tabM5 Perm Doc`.`name`"]'}, {"visible_names": '["d-c", "d-a"]', "filters": '{"amount": [">", 15]}'}, {"selected_items": "junk"})]''', "run"),
 ("qa5d RV8 sec selected rows the user may not see", '''
[with_perm(EXPORT, lambda: xv({k: json.dumps(["d-a", "d-b", "pq-hidden", "hp-denied"])}, CLERK)[1]["filecontent"]) for k in ("selected_items", "visible_names")]''', "run"),
 ("qa5d RV9 totals, title and csv parameters", '''
f = {"fields": '["name", "amount", "docstatus", "title"]', "selected_items": '["d-a", "d-b"]'}
[(a := xv({**f, **x}))[0] or [a[1]["filename"], a[1]["filecontent"]] for x in ({"add_totals_row": "1"}, {"add_totals_row": 1}, {"add_totals_row": "true"}, {"add_totals_row": "1", "fields": '["amount", "name"]'}, {"add_totals_row": "1", "filters": '{"name": "q5d-nope"}'}, {"title": "Q5D/Title"}, {"title": ""}, {"csv_delimiter": ";", "csv_quoting": "0", "csv_decimal_sep": ","})]''', "run"),
 ("qa5d RV10 translation", '''
f = {"doctype": "ToDo", "fields": '["status", "priority", "description"]', "filters": '{"name": "q5d-todo"}'}
ins("ToDo", "q5d-todo", status="Open", priority="Medium", description="Yes")
a = [xv({**f, "translate_values": v})[1] for v in ("1", None)]
b = in_lang("de", lambda: [xv({**f, "translate_values": v, "add_totals_row": "1", "title": "ToDo"})[1] for v in ("1", None, 1)])
ins("Gender", "Male", gender="Male")
c = [in_lang("de", lambda: xv({"doctype": "Gender", "fields": '["name", "gender"]', "translate_values": v})[1]["filecontent"]) for v in ("1", None)]
[[x["filename"], x["filecontent"]] for x in a + b] + c''', "run"),
 ("qa5d RV11 Excel", '''
[xv({"doctype": SD, "fields": '["name", "label_text", "amount", "enabled", "starts_on", "notes"]', "file_format_type": "Excel", "add_totals_row": t, "page_length": "3", "title": "Q5D"})[1] for t in (None, "1")]''', "run"),
 ("qa5d RV12 a duration", '''
def as_type(t, hide):
    frappe.db.sql("update tabDocField set fieldtype=%s, hide_days=%s where parent=%s and fieldname='amount'", (t, hide, PD))
    frappe.get_meta(PD, cached=False)
r = []
try:
    for hide in (0, 1):
        as_type("Duration", hide)
        r += [xv({"fields": '["name", "amount"]', "file_format_type": f, "add_totals_row": "1", "selected_items": '["d-a", "d-b"]'})[1]["filecontent"] for f in ("CSV", "Excel")]
finally:
    as_type("Int", 0)
r''', "run"),
 ("qa5d RV13 the format", '[[f, (a := xv({"file_format_type": f}))[0], len(a[4])] for f in ("PDF", "csv", "", None)] + [xp({"doctype": PD, "fields": \'["name"]\'}, method=XRV)[0], xp({"doctype": PD, "file_format_type": "CSV"}, method=XRV)[0], xp({"fields": \'["name"]\', "file_format_type": "CSV"}, method=XRV)[0], xv({"doctype": "Q5D Nope"})[::4], xv({"doctype": ""})[0]]', "run"),
 ("qa5d RV14 sec a refused export is logged, a failed one too", '[[x, (a := xv(x, u))[0], a[4]] for x, u in (({"filters": \'{"name": "d-a"}\'}, OTHER), ({"fields": \'["nope"]\'}, "Administrator"), ({"filters": \'{"nope": 1}\'}, "Administrator"))]', "run"),
 ("qa5d RV15 sec parameters that must not reach the query", '''
[with_perm(EXPORT, lambda: (a := xv(x, CLERK))[0] or a[1]["filecontent"]) for x in ({"ignore_permissions": "1"}, {"user": "Administrator"}, {"ignore_permissions": "1", "flags": '{"ignore_permissions": 1}'}, {"debug": "1"}, {"as_list": "0"}, {"with_childnames": "1"}, {"ignore_user_permissions": "1"}, {"strict": "0"}, {"run": "0"}, {"update": '{"x": 1}'}, {"with_link_titles": "1"}, {"limit_page_length": "1"}, {"join": "inner join"})]''', "run"),
 ("qa5d RV16 as CRM's list calls it", '''
flat = {"doctype": PD, "file_format_type": "CSV", "title": "Q5D CRM", "fields": '["name", "title", "amount"]', "filters": "{}", "order_by": "modified desc", "page_length": "20", "start": "0", "view": "Report", "with_comment_count": "1"}
group = {"title": "Q5D CRM", "doctype": PD, "file_format_type": "Excel", "fields": '["name", "title", "ref"]', "filters": '{"amount": [">", 5]}', "group_by": "ref", "order_by": "modified desc", "view": "Report"}
[xp(flat, method=XRV), xp({**flat, "selected_items": '["d-b"]'}, method=XRV)[1], (a := xp(group, method=XRV))[0] or a[1], with_perm(EXPORT, lambda: xp(flat, CLERK, XRV)[:2])]''', "run"),
 ("qa5d RV17 in the background", '''
f = {"filters": '{"amount": [">", 15]}', "export_in_background": "1", "title": "Q5D", "csv_delimiter": ";", "add_totals_row": "1", "visible_names": '["d-c"]'}
[xv(f), with_perm(EXPORT, lambda: xv(f, CLERK)[5]), (a := xv(f, OTHER))[0], len(a[5]), a[4]]''', "run"),
 ("qa5d RV18 the background flag's forms", '[[v, (a := xv({"export_in_background": v}))[0], len(a[5]), len(a[4])] for v in ("0", "", None, "2", "true")]', "run"),
 ("qa5d RV19 the job's file, without the mail", '''
import frappe.desk.utils as du
import frappe.desk.reportview as rv
orig, seen = du.send_report_email, []
du.send_report_email = lambda *a, **k: seen.append([[file5d({"filecontent": x})["filecontent"] if isinstance(x, bytes) else x for x in a], k])
go = lambda: queued_access(lambda: out(lambda: rv.run_report_view_export_job(user_email="m5-x@example.com", form_params=frappe._dict({"doctype": PD, "fields": ["name", "amount"], "filters": {}, "file_format_type": "CSV", "title": "Q5D", "as_list": True, "limit_page_length": None, "order_by": "name asc"}), csv_params={"delimiter": ",", "quoting": 2, "decimal_sep": "."}))[0])
try:
    r = [go(), as_user(CLERK, go)]
finally:
    du.send_report_email = orig
[r, seen]''', "run"),
 ("qa5d RV20 cold and warm", '[(a := xv({}, u))[0] or a[1] for u in ("Administrator", CLERK)]', "run"),
 ("qa5d RV21 child tables", '''
import frappe.desk.reportview as rv
kids = [(f.fieldname, f.options) for f in frappe.get_meta(SD).fields if f.fieldtype == "Table"]
ins(kids[0][1], "q5d-line1", parent="s-alpha", parenttype=SD, parentfield=kids[0][0], idx=1)
ins(kids[0][1], "q5d-line2", parent="s-alpha", parenttype=SD, parentfield=kids[0][0], idx=2)
f = {"doctype": SD, "fields": json.dumps([f"`tab{SD}`.`name`", f"`tab{kids[0][1]}`.`name`", f"`tab{kids[0][1]}`.`idx`"]), "filters": '{"name": ["in", ["s-alpha", "s-beta"]]}', "order_by": f"`tab{SD}`.`name` asc"}
[(a := xv({**f, **x}))[0] or a[1]["filecontent"] for x in ({}, {"visible_names": '["s-beta", "s-alpha", "s-alpha"]'}, {"visible_names": '["s-alpha"]'})] + [(b := xv({"doctype": kids[0][1], "fields": '["name"]'}))[0] or b[1]["filecontent"]]''', "run"),
 ("qa5d RV22 the job's File, the mail recorded", """
import frappe.desk.reportview as rv
go = lambda title: mailed5d(lambda: queued_access(lambda: rv.run_report_view_export_job(user_email="m5-x@example.com", form_params=frappe._dict({"doctype": PD, "fields": ["name", "amount"], "filters": {}, "file_format_type": "CSV", "title": title, "as_list": True, "order_by": "name asc"}), csv_params={"delimiter": ",", "quoting": 2, "decimal_sep": "."})))
[go("Q5D"), go("Q5D/T"), go(None), as_user(CLERK, lambda: go("Q5D"))]""", "run"),
]

GROUPS = [IDENTITY, GETREPORT, REFERENCE, RUNTYPES, ROWS, TOTALS, FILTERS, CUSTOMCOLS, TITLES, PREPARED, STATE, SQLSAFE, FILTERED, SECCOLS, EXPORTS, CSVFORM, XLSXFORM, BACKGROUND, REPORTVIEW]
