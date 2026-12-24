"""QA's cases of stock and RFrappe workers on one site for desk query reports (internal/qa5d-cases.md in Rbench,
section 1.17), copied verbatim but for `perform`, which takes frappe.sendmail away again where there was none (RFrappe
has none yet): run by tools/report-cross, whose docstring explains the steps."""

import json

CROSS_PRE_5D = '''
frappe.conf.developer_mode = 0
import gzip, hashlib, json, os, pickle, redis
from rq.job import Job
from frappe.desk import query_report as qr
from frappe.core.doctype.prepared_report import prepared_report as cp
PD, PR, OD = "M5 Perm Doc", "M5 Perm Ref", "M5 Owner Doc"
CLERK, CLERK2, OTHER = "m5-clerk@example.com", "m5-clerk2@example.com", "m5-other@example.com"
XQR, XRV = "frappe.desk.query_report.export_query", "frappe.desk.reportview.export_query"
raw, rq = redis.Redis.from_url(frappe.conf.redis_cache), redis.Redis.from_url(frappe.conf.redis_queue)
LONG = f"rq:queue:{frappe.get_conf().get('bench_id')}:long"
def key(k): return f"{frappe.conf.db_name}|{k}"
def jobs(): return [j.decode() for j in rq.lrange(LONG, 0, -1)]
def as_(user, fn):
    frappe.set_user(user)
    frappe.local.response, frappe.local.message_log = frappe._dict(docs=[]), []
    try:
        return fn()
    except Exception as e:
        return type(e).__name__
    finally:
        frappe.set_user("Administrator")
def answer(report, filters=None, user="Administrator", **kw):
    """[names of the rows, add_total_row, status of the stored result, its error, keys that only a live run has]"""
    def go():
        r = qr.run(report, filters, **kw)
        rows = [x.get("name") if isinstance(x, dict) else x[0] for x in r.get("result") or []]
        return [rows, r.get("add_total_row"), r["doc"].status if r.get("doc") else None, r.get("error"), "execution_time" in r and "doc" not in r]
    return as_(user, go)
def export(form, user="Administrator", method=XQR):
    """The export's error or file as text, and how many jobs it pushed on long."""
    def go():
        frappe.local.form_dict = frappe._dict(form)
        frappe.get_attr(method)()
        c = frappe.local.response.get("filecontent")
        return c.decode() if c else None
    n = len(jobs())
    return [as_(user, go), len(jobs()) - n]
def perform():
    """The last job on long, taken off the queue and run in this process with the call a worker makes, frappe.sendmail recorded:
    [its error, the mails]. execute_job destroys the request at its end, so a new one is begun."""
    site, jid = frappe.local.site, jobs()[-1]
    job = Job.fetch(jid, connection=rq)
    rq.lrem(LONG, 0, jid)
    real, mails, err = vars(frappe).get("sendmail"), [], None  # RFrappe has none yet
    frappe.sendmail = lambda *a, **k: mails.append([k["recipients"], k["subject"], k["now"]])
    try:
        job.func(*job.args, **job.kwargs)
    except Exception as e:
        err = type(e).__name__
    finally:
        if real:
            frappe.sendmail = real
        else:
            del frappe.sendmail
        job.delete()
    frappe.init(site); frappe.connect(); frappe.flags.mute_emails = True
    return [err, mails]
def files():
    """The export files of this batch's reports: [file name, owner, attached to, text]"""
    r = []
    for n, f, o, dt, dn in frappe.db.sql("select name, file_name, owner, attached_to_doctype, attached_to_name from tabFile where attached_to_doctype='Report' and attached_to_name like 'Q5D%%' order by creation"):
        c = frappe.get_doc("File", n).get_content()
        r.append([f, o, dt, dn, c if isinstance(c, str) else c[:2].decode()])
    return r
def logged():
    """Error Log rows of the export and prepared jobs: [title, last line]"""
    return [[m, e.strip().splitlines()[-1]] for m, e in frappe.db.sql("select method, error from `tabError Log` where method like 'frappe.desk%%export%%job' or error like '%%Q5D%%' order by creation")]
def stored(user):
    """The user's results of this batch: [name, status, sha of the file's JSON, the File's name ends as it must]"""
    r = []
    for n, s in frappe.db.sql("select name, status from `tabPrepared Report` where report_name like 'Q5D%%' and owner=%s order by creation", user):
        f = frappe.db.get_value("File", {"attached_to_doctype": "Prepared Report", "attached_to_name": n}, "file_name")
        r.append([n, s, f and hashlib.sha256(frappe.get_doc("Prepared Report", n).get_prepared_data()).hexdigest()[:16], bool(f) and f.endswith(".json.gz")])
    return r
def ask(report, filters, user):
    r = as_(user, lambda: cp.make_prepared_report(report, filters))
    frappe.db.commit()
    return sorted(r) if isinstance(r, dict) else r
def seed_reports():
    for dt, name, values in report_rows5d():
        ins(dt, name, **values)
def unseed_reports():
    frappe.db.sql("delete from `tabHas Role` where parent like 'Q5D%%' or parent like 'q5d-cr%%'")
    for t in ("Report Filter", "Report Column"):
        frappe.db.sql(f"delete from `tab{t}` where parent like 'Q5D%%'")
    frappe.db.sql("delete from `tabCustom Role` where name like 'q5d-cr%%'")
    frappe.db.sql("delete from tabReport where name like 'Q5D%%'")
    for k in raw.scan_iter(key("document_cache::Report::Q5D*")):
        raw.unlink(k)
    for f in raw.hkeys(key("report_execution_time")):
        if f.startswith(b"Q5D"):
            raw.hdel(key("report_execution_time"), f)
    raw.unlink(key("has_role:Report"))
'''
# once before the first case, by stock
SEED_5D = 'unseed_reports(); seed_reports(); frappe.db.commit(); out(v=1)'
# after every case, by stock: the reports as they were, and everything a case can add
CLEAN_5D = '''
import frappe.deferred_insert
for n in frappe.db.sql("select name from `tabPrepared Report` where report_name like 'Q5D%%'", pluck=True):
    frappe.delete_doc("Prepared Report", n, ignore_permissions=True, force=True, delete_permanently=True)
for n in frappe.db.sql("select name from tabFile where attached_to_name like 'Q5D%%' or file_name like 'Q5D%%' or (attached_to_doctype='Report' and attached_to_name='q5d list')", pluck=True):
    frappe.delete_doc("File", n, ignore_permissions=True, force=True, delete_permanently=True)
if not FOLDER_BEFORE and frappe.db.exists("File", "Home/Exported Reports") and not frappe.db.exists("File", {"folder": "Home/Exported Reports"}):
    frappe.delete_doc("File", "Home/Exported Reports", ignore_permissions=True, force=True, delete_permanently=True)
frappe.db.sql("delete from `tabNotification Log` where document_name like 'Q5D%%'")
frappe.db.sql("delete from `tabAccess Log` where creation >= %s and export_from in (%s, %s)", (STARTED, PD, PR))
frappe.db.sql("delete from `tabError Log` where creation >= %s", STARTED)
for n in frappe.db.sql("select name from `tabUser Permission` where user=%s", CLERK2, pluck=True):
    frappe.delete_doc("User Permission", n, ignore_permissions=True, force=True, delete_permanently=True)
raw.delete(key("insert_queue_for_Access Log"))
unseed_reports(); seed_reports()
frappe.db.commit(); frappe.clear_cache()
'''
LAST_5D = 'unseed_reports(); frappe.db.commit(); out(v=1)'   # after the last CLEAN_5D

FORM = 'dict(report_name="Q5D Custom Other", file_format_type="CSV", filters="{}", visible_idx="[2, 0]", csv_delimiter=";", export_in_background="1")'
LIST = 'dict(doctype=PR, file_format_type="CSV", fields=\'["name"]\', order_by="name asc", title="q5d list", export_in_background="1")'
CSV = '"Name";"Ref";"Amount";"phone"\r\n"d-empty";"";40;""\r\n"d-a";"ref-a";10;"555XXXXXX"\r\n'
X7 = '{"columns":[{"fieldname":"name","label":"Name"}],"message":null,"result":[{"b":true,"d":"2026-01-02","f":1.0,"m":1.5,"n":1,"name":"d-a","s":"0:01:01","t":"2026-01-02 03:04:05","u":"\\u00fc\\u20ac","x":null},["Total",1.5]]}'
def both(label, steps, expected):
	"""The case, and the same with the two sides exchanged."""
	turn = str.maketrans("srSRab", "rsRSba")   # a, b: one burst of stock's / RFrappe's own worker on `long`, no code
	return [(f"{label} (stock first)", steps, expected), (f"{label} (RFrappe first)", [(w.translate(turn), *rest) for w, *rest in steps], expected)]
CROSS_5D = [
 *both("qa5d X1 query report export, queued by one and run by the other", [
  ("s", f"out(v=export({FORM}, CLERK))"),
  ("r", "out(v=perform())"),
  ("s", "out(v=[files(), jobs(), logged()])"), ("r", "out(v=[files(), jobs(), logged()])")],
  [[None, 1], [None, [[["m5-clerk@example.com"], "Your exported report: Q5D Custom Other", True]]],
   *[[[["Q5D Custom Other.csv", "m5-clerk@example.com", "Report", "Q5D Custom Other", CSV]], [], []]] * 2]),
 *both("qa5d X2 list export, queued by one and run by the other", [
  ("s", f"out(v=export({LIST}, CLERK, XRV))"),
  ("r", "out(v=perform())"),
  ("s", "out(v=[[f, o, frappe.get_doc('File', n).get_content()] for n, f, o in frappe.db.sql(\"select name, file_name, owner from tabFile where attached_to_name='q5d list'\")])")],
  [[None, 1], [None, [[["m5-clerk@example.com"], "Your exported report: q5d list", True]]],
   [["q5d list.csv", "m5-clerk@example.com", '"Sr","ID","Created By"\r\n1,"ref-a","Administrator"\r\n']]]),
 *both("qa5d X3 sec the right is gone when the job runs", [
  ("s", f"out(v=export({FORM}, CLERK))"),
  ("s", 'ins("Custom Role", "q5d-cr-x3", report="Q5D Query", ref_doctype=PD); ins("Has Role", "q5d-cr-x3-1", parent="q5d-cr-x3", parenttype="Custom Role", parentfield="roles", idx=1, role="System Manager"); frappe.db.commit(); out(v=1)'),
  ("r", "out(v=perform())"),
  ("s", "out(v=[files(), logged()])")],
  [[None, 1], 1, ["PermissionError", []], [[], [["frappe.desk.query_report.run_export_query_job", "frappe.exceptions.PermissionError: You don't have access to Report: Q5D Query"]]]]),
 *both("qa5d X4 the real worker, no outgoing Email Account", [
  ("s", f"out(v=export({FORM}, CLERK))"),
  ("b", ""),
  ("s", "out(v=[jobs(), files(), logged(), [n for n in os.listdir(frappe.get_site_path('private', 'files')) if n.startswith('Q5D')]])")],
  [[None, 1], 0, [[], [], [["frappe.desk.query_report.run_export_query_job", "frappe.exceptions.OutgoingEmailError: Please setup default outgoing Email Account from Tools > Email Account"]], []]]),
 *both("b5d X4 the real worker, no outgoing Email Account: a list export", [
  ("s", f"out(v=export({LIST}, CLERK, XRV))"),
  ("b", ""),
  ("s", "out(v=[jobs(), logged(), frappe.db.sql(\"select name from tabFile where attached_to_name='q5d list' or file_name like 'q5d list%%'\"), [n for n in os.listdir(frappe.get_site_path('private', 'files')) if n.lower().startswith('q5d')]])")],
  [[None, 1], 0, [[], [["frappe.desk.reportview.run_report_view_export_job", "frappe.exceptions.OutgoingEmailError: Please setup default outgoing Email Account from Tools > Email Account"]], [], []]]),
 *both("qa5d X5 prepared result asked for by one, made by the other's worker, read by both", [
  ("s", 'out(v=[ask("Q5D Prepared", {"b": 1, "a": "é"}, CLERK), [x[1:] for x in stored(CLERK)], len(jobs())])'),
  ("b", ""),
  ("s", 'out(v=answer("Q5D Prepared", {"a": "é", "b": 1}, CLERK))'), ("r", 'out(v=answer("Q5D Prepared", \'{"a":"é", "b":1}\', CLERK))'),
  ("s", 'out(v=answer("Q5D Prepared", {"prepared_report_name": stored(CLERK)[0][0]}, CLERK))'), ("r", 'out(v=answer("Q5D Prepared", {"prepared_report_name": stored(CLERK)[0][0]}, CLERK))'),
  ("s", 'out(v=[answer("Q5D Prepared", {"prepared_report_name": stored(CLERK)[0][0]}, CLERK2), answer("Q5D Prepared", {"a": "é", "b": 1}, "Administrator")])'),
  ("r", 'out(v=[answer("Q5D Prepared", {"prepared_report_name": stored(CLERK)[0][0]}, CLERK2), answer("Q5D Prepared", {"a": "é", "b": 1}, "Administrator")])'),
  ("r", 'out(v=frappe.db.sql("select for_user, type, document_name, subject from `tabNotification Log` where document_name like \'Q5D%%\'", as_list=True))')],
  [[["name"], [["Queued", None, False]], 1], 0, *[[["d-a", "d-c", "d-empty", "hp-denied", "pq-hidden"], 0, "Completed", None, False]] * 4,
   *[["PermissionError", [[], 0, None, None, False]]] * 2, [["m5-clerk@example.com", "Alert", "Q5D Prepared", "Report <strong>Q5D Prepared</strong> is ready."]]]),
 *both("qa5d X6 a failed prepared result", [
  ("s", 'out(v=[ask("Q5D Prepared", {"q5d": "fail"}, CLERK), len(jobs())])'),
  ("b", ""),
  ("s", 'out(v=[answer("Q5D Prepared", {"q5d": "fail"}, CLERK), stored(CLERK)[0][1:]])'), ("r", 'out(v=[answer("Q5D Prepared", {"q5d": "fail"}, CLERK), stored(CLERK)[0][1:]])')],
  [[["name"], 1], 0, *[[[[], 0, "Error", "q5d fails", False], ["Error", None, False]]] * 2]),
 ("qa5d X7 the stored file, written by each side from the same data", [
  *[(w, f'''
import datetime, decimal
data = dict(result=[dict(name="d-a", n=1, f=1.0, d=datetime.date(2026, 1, 2), t=datetime.datetime(2026, 1, 2, 3, 4, 5), s=datetime.timedelta(seconds=61), m=decimal.Decimal("1.50"), u="ü€", x=None, b=True), ["Total", 1.5]], columns=[dict(fieldname="name", label="Name")], message=None)
ins("Prepared Report", "q5d-x7{w}", report_name="Q5D Prepared", status="Completed", filters='{{"side":"{w}"}}')
cp.create_json_gz_file(data, "Prepared Report", "q5d-x7{w}", "Q5D Prepared"); frappe.db.commit()
out(v=frappe.get_doc("Prepared Report", "q5d-x7{w}").get_prepared_data().decode())''') for w in "sr"],
  *[(w, 'out(v=[len(set(x[2] for x in stored("Administrator"))), [as_("Administrator", lambda: qr.run("Q5D Prepared", {"side": x})["result"]) for x in "sr"]])') for w in "sr"]],
  [*[X7] * 2, *[[1, [json.loads(X7)["result"]] * 2]] * 2]),
 *both("qa5d X8 the execution time", [
  ("s", 'out(v=[answer("Q5D Script")[4], type(pickle.loads(raw.hget(key("report_execution_time"), "Q5D Script"))).__name__])'),
  ("r", 'out(v=[qr.get_script("Q5D Script")["execution_time"] > 0, type(qr.run("Q5D Script")["execution_time"]).__name__])'),
  ("s", 'raw.hdel(key("report_execution_time"), "Q5D Script"); out(v=1)'),
  ("r", 'out(v=qr.get_script("Q5D Script")["execution_time"])')],
  [[True, "float"], [True, "float"], 1, 0]),
 ("qa5d X9 a report changed by stock", [
  ("R", 'out(v=[answer("Q5D Query", user=CLERK)[0], export(dict(report_name="Q5D Custom Other", file_format_type="CSV"), CLERK)[0][:6]])'),
  ("S", 'd = frappe.get_doc("Report", "Q5D Query"); d.disabled = 1; d.save(); out(v=1)', "hold"),
  ("R", 'out(v=answer("Q5D Query", user=CLERK)[0])'),
  ("S", 'frappe.db.commit(); out(v=1)'),
  ("R", 'out(v=answer("Q5D Query", user=CLERK))'),
  ("S", 'd = frappe.get_doc("Report", "Q5D Query"); d.disabled = 0; d.save(); c = frappe.get_doc("Report", "Q5D Custom Other"); c.ref_doctype = PD; c.save(); frappe.db.commit(); out(v=1)'),
  ("R", 'out(v=[answer("Q5D Query", user=CLERK)[0], export(dict(report_name="Q5D Custom Other", file_format_type="CSV"), CLERK)[0]])')],
  [[["d-a", "d-c", "d-empty"], '"Name"'], 1, ["d-a", "d-c", "d-empty"], 1, "ValidationError", 1, [["d-a", "d-c", "d-empty"], "PermissionError"]]),
 ("qa5d X10 sec a User Permission added by stock binds the next request", [
  ("R", 'out(v=answer("Q5D Query", user=CLERK2)[0])'),
  ("S", 'frappe.get_doc(dict(doctype="User Permission", user=CLERK2, allow=PR, for_value="ref-a", apply_to_all_doctypes=1)).insert(); frappe.db.commit(); out(v=1)'),
  ("R", 'out(v=answer("Q5D Query", user=CLERK2)[0])'),
  ("S", 'frappe.delete_doc("User Permission", frappe.db.get_value("User Permission", {"user": CLERK2})); frappe.db.commit(); out(v=1)'),
  ("R", 'out(v=answer("Q5D Query", user=CLERK2)[0])')],
  [["d-a", "d-b", "d-c", "d-empty"], 1, ["d-a", "d-empty"], 1, ["d-a", "d-b", "d-c", "d-empty"]]),
 *both("qa5d X11 an Access Log entry queued by one, written by the other", [
  ("s", 'out(v=[export(dict(doctype=PR, file_format_type="CSV", fields=\'["name"]\', filters=\'{"name": "ref-a"}\'), CLERK, XRV)[0], raw.llen(key("insert_queue_for_Access Log"))])'),
  ("r", 'from frappe.deferred_insert import save_to_db\nsave_to_db(); frappe.db.commit(); out(v=[raw.llen(key("insert_queue_for_Access Log")), frappe.db.sql("select owner, user, export_from, file_type, report_name, filters, docstatus from `tabAccess Log`", as_list=True)])')],
  [['"Sr","ID","Created By"\r\n1,"ref-a","Administrator"\r\n', 1], [0, [["m5-clerk@example.com", "m5-clerk@example.com", "M5 Perm Ref", "CSV", None, "{'name': 'ref-a'}", 0]]]]),
 *both("qa5d X12 slow: the timer commits on its own connection", [
  ("s", 'r = answer("Q5D Script", {"q5d": "slow"}); before = frappe.db.get_value("Report", "Q5D Script", "prepared_report"); frappe.db.rollback(); out(v=[r[0][:1], r[4], before, frappe.db.get_value("Report", "Q5D Script", "prepared_report")])'),
  ("r", 'out(v=[frappe.db.get_value("Report", "Q5D Script", "prepared_report"), answer("Q5D Script")])')],
  [[["d-a"], True, "RECORD: 0 in the request's own snapshot", 1], [1, [[], 0, None, None, False]]]),
 ("qa5d X13 the cache's Redis unreachable", [
  ("s", 'out(v=answer("Q5D Script")[0])', "env FRAPPE_REDIS_CACHE=redis://127.0.0.1:1"),
  ("r", 'out(v=answer("Q5D Script")[0])', "env FRAPPE_REDIS_CACHE=redis://127.0.0.1:1")],
  ["RECORD: stock's own answer", "the same as step 1"]),
]
