"""The corpus of tools/db-diff for the second part of BOT-03 batch 5d (prepared reports, and inserting and
deleting a File): `tools/db-diff --corpus desk5d_prepared_corpus`.

Same format and rules as tools/desk5d_corpus.py, whose PRELUDE, WARM, normalise and BEFORE_CASE this one
extends. The cases are QA's (internal QA list: PR1 to PR17, BG6 and RV22, copied verbatim, and
the helpers they need) and the builder's own (labels `b5p `).

Every case here is rolled back: the job's own commit is taken out (`job5p`) and compared as a count. Files a
case leaves on the disk are compared by name and content (`f5p`, `job5p`) and removed again. Cases that commit
(both sides on one site, real workers, the content of a deleted File) are in tools/desk5d_prepared_cross.py.

normalise: desk5d's, plus the random parts of what these cases write: the names of new File, Comment and
Prepared Report rows, the random suffix of a file name that was taken twice, and rq's job ids.
The names of the allowed reports are sorted: stock reads them through `tabHas Role` without an ORDER BY, whose
rows have random names on each site (on one site both sides give the same string).
"""

import os as _os
import re as _re
import sys as _sys

_HERE = _os.path.dirname(_os.path.abspath(__file__))
_sys.path.insert(0, _HERE)
import desk5d_corpus as _5d  # noqa: E402

SCRATCH, LOCK_WAIT, DUPLICATE, FORGET, keep = _5d.SCRATCH, _5d.LOCK_WAIT, _5d.DUPLICATE, {}, _5d.keep


def normalise(text):
	text = _re.sub(r"\bFile [0-9a-z]{10}(?=: )", "File <name>", text)   # a message about a File that was not saved
	text = _re.sub(r"((?:tabPrepared Report`[.]report_name in|FROM `tabReport` WHERE `name` IN) [(])('[^)]*')", lambda m: m[1] + ",".join(sorted(m[2].split(","))), text)
	return _5d.normalise(text)


# QA's helpers these cases need, as in its section 0.5 (desk5d_qa_prelude.py has them from its next copy on).
QA_HELPERS = '''
import datetime, decimal, gzip, os

def with_perm(changes, fn):
	"""DocPerm flags set by SQL for one case, {(DocType, role): {flag: value}}: metas read again uncached (the only
	way both sides see an uncommitted row in the same transaction), fn, then everything put back and read again."""
	dts, saved = sorted({dt for dt, _ in changes}), []
	def write(flags, dt, role):
		frappe.db.sql(f"update tabDocPerm set {', '.join(f'`{k}`=%s' for k in flags)} where parent=%s and role=%s and permlevel=0", (*flags.values(), dt, role))
	def again():
		for dt in dts:
			frappe.get_meta(dt, cached=False)
		frappe.local.role_permissions = {}
		frappe.local.request_cache.clear()   # has_unrestricted_read_access keeps its answer for the request
	try:
		for (dt, role), flags in changes.items():
			old = frappe.db.sql(f"select {', '.join(f'`{k}`' for k in flags)} from tabDocPerm where parent=%s and role=%s and permlevel=0", (dt, role), as_dict=True)
			assert len(old) == 1, f"{role} has {len(old)} rows on {dt}"
			saved.append((dict(old[0]), dt, role))
			write(flags, dt, role)
		again()
		return fn()
	finally:
		for old in saved:
			write(*old)
		again()

def with_role5d(user, role, fn):
	"""fn while `user` also has `role`, with no trace in the shared role caches."""
	def again():
		frappe.cache.hdel("roles", user)
		frappe.local.role_permissions = {}
		for k in list(rraw().scan_iter(f"{frappe.conf.db_name}|user:{user}:has_role:*")):
			rraw().unlink(k)
	ins("Has Role", "q5d-extra-role", parent=user, parenttype="User", parentfield="roles", idx=99, role=role)
	again()
	try:
		return fn()
	finally:
		frappe.db.sql("delete from `tabHas Role` where name='q5d-extra-role'")
		again()

def pr(name, filters=None, user="Administrator", report="Q5D Prepared", **kw):
	"""run with a stored result asked by name (or none): the answer without the document's own fields repeated."""
	f = dict(filters or {})
	if name:
		f["prepared_report_name"] = name
	return rp(report, f, user, **kw)

def short(r):
	"""Of a prepared answer: [the document's name, its first row or the error, columns' labels, flags], or the error with its log."""
	a = r[0]
	if not isinstance(a, dict):
		return [a, [m.get("message") for m in r[2]], r[3]]
	rows = a.get("result")
	return [a["doc"] and a["doc"]["name"], rows[0] if rows else rows, a.get("error"), [c.get("label") if isinstance(c, dict) else c for c in a.get("columns") or []],
		sorted(a), a.get("add_total_row"), r[1], [m.get("message") for m in r[2]], r[3]]

def mailed5d(fn):
	"""An export job's function with its File really made and only frappe.sendmail recorded: [answer or error, message log,
	the mails, the new File rows with their content]. The File removes its own file when the case is rolled back."""
	had, mails, real = set(frappe.db.sql("select name from tabFile", pluck=True)), [], vars(frappe).get("sendmail")
	frappe.sendmail = lambda *a, **k: mails.append([list(a), k])
	frappe.local.message_log = []
	try:
		r = [out(fn)[0], mlog()]
	finally:
		if real:
			frappe.sendmail = real
		else:   # RFrappe has none yet
			del frappe.sendmail
	files = [f for f in frappe.db.sql("select name, owner, file_name, file_url, is_private, is_folder, folder, attached_to_doctype, attached_to_name, attached_to_field, file_size from tabFile order by creation, name", as_dict=True) if f.name not in had]
	ids = {f.name: f"<file {i}>" for i, f in enumerate(files)}
	def plain(v):
		for k, x in ids.items():
			v = v.replace(k, x) if isinstance(v, str) else v
		return v
	shown = []
	for f in files:
		c = None if f.is_folder else frappe.get_doc("File", f.name).get_content()
		if isinstance(c, bytes) and c[:2] == b"PK":
			c, f["file_size"] = xlsx5d(c), f.file_size > 0
		shown.append([{k: plain(v) for k, v in f.items()}, c])
	return [*r, [[a, {k: plain(v) for k, v in m.items()}] for a, m in mails], shown]
'''

# ---- QA: prepared results, and the File of an export job ------------------------------------------------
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


EXPORT_FILES = [
 ("qa5d BG6 the job's File, the mail recorded", """
def go(fmt, **form):
    frappe.flags.q5d = ([col5d("name"), col5d("n", "Int")], [["a", 1], ["b", 2]])
    try:
        return mailed5d(lambda: qr.run_export_query_job(user_email="m5-x@example.com", form_params=frappe._dict({"report_name": "Q5D Script", "file_format_type": fmt, "filters": "{}", **form}), csv_params={"delimiter": ",", "quoting": 2, "decimal_sep": "."}))
    finally:
        frappe.flags.pop("q5d", None)
[go("CSV"), as_user(CLERK, lambda: go("CSV")), go("CSV", include_filters=1, filters={"note": "x/y"}), go("CSV", include_filters=1, filters='{"note": "x"}'), go("PDF")]""", "run"),
 ("qa5d RV22 the job's File, the mail recorded", """
import frappe.desk.reportview as rv
go = lambda title: mailed5d(lambda: queued_access(lambda: rv.run_report_view_export_job(user_email="m5-x@example.com", form_params=frappe._dict({"doctype": PD, "fields": ["name", "amount"], "filters": {}, "file_format_type": "CSV", "title": title, "as_list": True, "order_by": "name asc"}), csv_params={"delimiter": ",", "quoting": 2, "decimal_sep": "."})))
[go("Q5D"), go("Q5D/T"), go(None), as_user(CLERK, lambda: go("Q5D"))]""", "run"),
]

# ---- the builder's cases ------------------------------------------------------------------------------
OWN = '''
from frappe.core.doctype.prepared_report import prepared_report as cp
from frappe.core.doctype.file import file as cf, utils as cfu
from frappe.utils import file_manager as cfm
import urllib.parse as _up

def disk5p():
	"""Every file of the site, public and private, with its content: {url: content}."""
	r = {}
	for kind, url in (("private", "/private/files/"), ("public", "/files/")):
		root = frappe.get_site_path(kind, "files")
		for n in os.listdir(root):
			p = os.path.join(root, n)
			if os.path.isfile(p):
				with open(p, "rb") as f:
					r[url + n] = f.read()
	return r

def zip5p(c):
	"""A stored result: the bytes are gzip's own for this text, the text without the measured run time."""
	import re
	text = gzip.decompress(c)
	return [gzip.compress(text, compresslevel=5) == c, re.sub(r'"execution_time":[0-9.e-]+', '"execution_time":<time>', text.decode())]

def new5p(before):
	"""The files that came, changed or went since `before` (disk5p's answer)."""
	now, r = disk5p(), {}
	for k in sorted({*before, *now}):
		if before.get(k) != now.get(k):
			c = now.get(k)
			r[k] = None if c is None else zip5p(c) if c[:2] == b"\\x1f\\x8b" else [len(c), c[:80].decode("utf-8", "replace")]
	return r

FCOLS = ("owner", "file_name", "file_url", "is_private", "is_folder", "folder", "file_size", "file_type", "content_hash", "attached_to_doctype", "attached_to_name", "attached_to_field")

def files5p(had):
	"""The File rows that are not in `had`, without their names. Size and hash of a stored result: whether they are the file's."""
	import hashlib
	disk = disk5p()
	def cell(f, c):
		if c in ("file_size", "content_hash") and (f.file_url or "").endswith(".gz") and f.file_url in disk:
			return f[c] == (len(disk[f.file_url]) if c == "file_size" else hashlib.md5(disk[f.file_url]).hexdigest())
		return f[c]
	return [[cell(f, c) for c in FCOLS] for f in frappe.db.sql("select * from tabFile order by creation, name", as_dict=True) if f.name not in had]

def fid5p():
	return set(frappe.db.sql("select name from tabFile", pluck=True))

def f5p(fn, user="Administrator", show=True):
	"""fn as `user`: [its answer or error, message log, what changed on the disk, the new File rows, the new Comments].
	Afterwards the files that came are removed again, so that the next step starts from the same disk."""
	disk, had, said = disk5p(), fid5p(), set(frappe.db.sql("select name from tabComment", pluck=True))
	frappe.local.message_log = []
	try:
		r = as_user(user, lambda: out(fn))[0]
		if isinstance(r, frappe.model.document.Document):
			r = [r.doctype, *(r.get(c) for c in FCOLS)] if show else r.doctype
		comments = [[c.comment_type, c.reference_doctype, c.reference_name, c.content, c.owner] for c in frappe.db.sql("select * from tabComment order by creation, name", as_dict=True) if c.name not in said]
		return [r, mlog(), new5p(disk), files5p(had), comments]
	finally:
		restore5p(disk)

def restore5p(disk):
	frappe.db.after_rollback.run()   # what the case's rollback would do, before the disk is put back
	now = disk5p()
	for url in {*now, *disk}:
		p = frappe.get_site_path("private" if url.startswith("/private/") else "public", "files", url.rsplit("/", 1)[1])
		if url not in disk:
			os.remove(p)
		elif now.get(url) != disk[url]:
			with open(p, "wb") as f:
				f.write(disk[url])

import io, hashlib, re, pypdf
from pypdf.generic import ArrayObject, DictionaryObject, NameObject, TextStringObject, NumberObject

def pdf5p(js=None, pages=1, lock=None):
	w = pypdf.PdfWriter()
	for i in range(pages):
		w.add_blank_page(72, 72)
	N, T = NameObject, TextStringObject
	act = DictionaryObject({N("/S"): N("/JavaScript"), N("/JS"): T("app.alert(1)")})
	if js == "names":
		w.add_js("app.alert(1)")
	elif js == "open":
		w._root_object[N("/OpenAction")] = act
	elif js == "annotation":
		w.pages[-1][N("/Annots")] = ArrayObject([w._add_object(DictionaryObject({N("/Type"): N("/Annot"), N("/A"): w._add_object(act)}))])
	elif js == "parent":
		w.pages[-1][N("/Own")] = DictionaryObject({N("/Parent"): act})
	elif js == "word":
		w.pages[-1][N("/JSX")] = T("/JS"); w.pages[-1][N("/List")] = ArrayObject([N("/JS"), NumberObject(1), ArrayObject([])])
	elif js == "loop":
		a, b = DictionaryObject(), DictionaryObject(); ra, rb = w._add_object(a), w._add_object(b); a[N("/B")] = rb; b[N("/A")] = ra; w._root_object[N("/Ring")] = ra
	if lock is not None:
		w.encrypt(lock, "owner", algorithm="RC4-128")
	b = io.BytesIO(); w.write(b); return b.getvalue()

from PIL import Image

def img5p(kind="JPEG", mode="RGB", size=(40, 20), exif=((274, 6), (271, "maker"), (306, "2026:01:02 03:04:05"))):
	m = Image.new("RGB", size, "red"); m.paste((0, 0, 255), (0, 0, size[0] // 2, size[1]))
	m = m.convert(mode); e = Image.Exif()
	for k, v in exif:
		e[k] = v
	b = io.BytesIO(); m.save(b, format=kind, exif=e.tobytes()) if exif else m.save(b, format=kind); return b.getvalue()

def addr5p(v):
	"""The address of a buffer in Pillow's message, taken out."""
	return re.sub(r"at 0x[0-9a-f]+", "at <address>", v) if isinstance(v, str) else type(v)(map(addr5p, v)) if isinstance(v, (list, tuple)) else v

def out5p(fn):
	"""A value as it is, an error as `out` gives it."""
	try:
		return fn()
	except Exception:
		return [out(fn)]

def meta5p(dt, field, value, fn):
	"""fn while the DocType's row has this value: the meta is read again uncached, as with_perm does."""
	old = frappe.db.sql(f"select `{field}` from tabDocType where name=%s", dt)[0][0]
	def write(v):
		frappe.db.sql(f"update tabDocType set `{field}`=%s where name=%s", (v, dt)); frappe.get_meta(dt, cached=False)
	write(value)
	try:
		return fn()
	finally:
		write(old)

def F(file_name=None, content=None, **kw):
	d = {"doctype": "File", **kw}
	if file_name is not None:
		d["file_name"] = file_name
	if content is not None:
		d["content"] = content
	return frappe.get_doc(d)

def put5p(name, url, content=b"x", **kw):
	"""A File row by SQL with its content on the disk."""
	import hashlib
	if content is not None:
		with open(frappe.get_site_path("private" if url.startswith("/private/") else "public", "files", url.rsplit("/", 1)[1]), "wb") as f:
			f.write(content)
		kw.setdefault("content_hash", hashlib.md5(content).hexdigest())
		kw.setdefault("file_size", len(content))
	ins("File", name, **{"file_name": url.rsplit("/", 1)[1], "file_url": url, "is_private": int(url.startswith("/private/")), "folder": "Home", **kw})
	return name

def frozen5p(fn, when="2026-03-04 05:06:07.000008"):
	"""fn while frappe.utils.now() stands still: the stored file's name has the time in it."""
	import frappe.utils as u
	old, u.now, real, cp.now = u.now, (lambda: when), cp.now, (lambda: when)
	try:
		return fn()
	finally:
		u.now, cp.now = old, real

def job5p(fn):
	"""fn with the job's commit taken out, the realtime messages and the pushed jobs recorded: [answer or error, message log,
	files on the disk, File rows, Prepared Reports, Notification Logs, realtime, jobs, commits]."""
	sent, pushed, commits = [], [], []
	db, rt, enq = frappe.db, frappe.publish_realtime, cp.enqueue
	disk, had = disk5p(), fid5p()
	known = {dt: set(frappe.db.sql(f"select name from `tab{dt}`", pluck=True)) for dt in ("Prepared Report", "Notification Log")}
	frappe.local.message_log = []
	db.commit = lambda *a, **k: commits.append(1)
	had_rt = len(getattr(frappe.local, "_realtime_log", []))
	frappe.publish_realtime = lambda *a, **k: rt(*a, **k) if k.get("after_commit") else sent.append([list(a), k])
	cp.enqueue = lambda *a, **k: pushed.append([[getattr(x, "__module__", None) and f"{x.__module__}.{x.__name__}" if callable(x) else x for x in a], {q: f"{v.__module__}.{v.__name__}" if callable(v) else v for q, v in k.items()}])
	try:
		r = frozen5p(lambda: out(fn))[0]
	finally:
		del db.commit
		frappe.publish_realtime, cp.enqueue = rt, enq
	sent += [list(x) for x in getattr(frappe.local, "_realtime_log", [])[had_rt:]]
	def rows(dt, cols):
		new = [d for d in frappe.db.sql(f"select * from `tab{dt}` order by creation, name", as_dict=True)]
		return sorted(([d[c] for c in cols] for d in new if d.name not in known[dt] or dt == "Prepared Report"), key=lambda x: json.dumps(x, default=str))
	pr = rows("Prepared Report", ("report_name", "status", "filters", "owner", "job_id", "report_end_time", "error_message"))
	for x in pr:
		x[-1] = x[-1] and x[-1].strip().splitlines()[-1]
	new = [f.name for f in frappe.db.sql("select name from tabFile order by creation, name", as_dict=True) if f.name not in had]
	pnames = {n: "<pr>" for n in frappe.db.sql("select name from `tabPrepared Report`", pluck=True) if not n.startswith("b5p")}
	def plain(v):
		v = json.dumps(v, default=str)
		for i, n in enumerate(new):
			v = v.replace(n, f"<file {i}>")
		for n, x in pnames.items():
			v = v.replace(n, x)
		return json.loads(v)
	r = plain([r if not isinstance(r, frappe.model.document.Document) else r.doctype, mlog(), new5p(disk), files5p(had), pr,
		rows("Notification Log", ("subject", "for_user", "type", "document_type", "document_name", "link", "email_content", "from_user", "owner")), sent, pushed, len(commits)])
	restore5p(disk)
	return r

def made5p(report, filters=None, user="Administrator"):
	"""A result asked for by `user`, its name."""
	real, cp.enqueue = cp.enqueue, lambda *a, **k: None
	try:
		return as_user(user, lambda: cp.make_prepared_report(report, filters))["name"]
	finally:
		cp.enqueue = real

def gen5p(report, filters=None, user="Administrator", answer=None):
	"""Asked for by `user`, then made by the job, which a worker runs as that user."""
	frappe.flags.q5d = answer
	try:
		n = made5p(report, filters, user)
		return job5p(lambda: as_user(user, lambda: cp.generate_report(n)))
	finally:
		frappe.flags.pop("q5d", None)

def rjob5p(jid, meta=None):
	"""A job in rq's store that no queue holds, with a frappe job's arguments."""
	import redis
	from rq.job import Job
	c = redis.Redis.from_url(frappe.conf.redis_queue)
	j = Job.create("frappe.utils.background_jobs.execute_job", kwargs={"site": frappe.local.site, "method": "x", "event": None, "job_name": "x", "is_async": True, "kwargs": {}}, id=jid, connection=c,
		origin=f"{frappe.get_conf().get('bench_id')}:long", timeout=60)
	j.save()
	return j

def rhas5p(jid):
	import redis
	return bool(redis.Redis.from_url(frappe.conf.redis_queue).exists(f"rq:job:{jid}"))

def rdel5p(jid):
	import redis
	redis.Redis.from_url(frappe.conf.redis_queue).delete(f"rq:job:{jid}")
'''

FILES = [
	("b5p File insert: names", 'NAMES = ("a.txt", "a b.txt", "a/b.txt", "q#1%2?.txt", "back\\\\slash.txt", "no_extension", ".hidden", "x.tar.gz", "ü€.txt", "UP.TXT", "x.json.gz", "x.unknownext", "x.html", "l" * 160 + ".txt", "..", "a..b.txt")\n'
	 '[[n[:12], f5p(lambda: F(n, "text " + n[:5]).insert())] for n in NAMES]', "run"),
	("b5p File insert: contents", '[f5p(lambda: F("c.txt", c, **k).insert()) for c, k in (("text", {}), (b"bytes", {}), (b"\\xff\\xfe\\x00", {}), ("", {}), (b"", {}), (None, {}), ("dGV4dA==", {"decode": True}), ("data:text/plain;base64,dGV4dA==", {"decode": True}), (b"data:x,dGV4dA", {"decode": 1}), ("é", {}), (5, {}), (["x"], {}))]', "run"),
	("b5p File insert: private, folder and attachment", 'A = {"attached_to_doctype": PD, "attached_to_name": "d-a"}\n'
	 '[f5p(lambda: F("p.txt", "p", **k).insert()) for k in ({"is_private": 1}, {"is_private": "1"}, {"is_private": True}, A, {**A, "is_private": 1, "attached_to_field": "phone"}, {"attached_to_doctype": PD}, {"attached_to_name": "d-a"}, {"folder": "Home/Attachments"}, {"folder": "No Such Folder"},'
	 ' {**A, "attached_to_name": "d-nope"}, {"attached_to_doctype": "No Such DocType", "attached_to_name": "x"}, {**A, "attached_to_name": ["d-a"]}, {**A, "attached_to_name": 5}, {**A, "attached_to_field": "a b"}, {**A, "attached_to_field": "a;b"})]', "run"),
	("b5p File insert: the same content twice", 'def go(*ks):\n    def run():\n        docs = [F(n, "same", **k).insert() for n, k in ks]\n        return [[d.file_name, d.file_url, d.is_private] for d in docs]\n    return f5p(run)\n'
	 'A = {"attached_to_doctype": PD, "attached_to_name": "d-a"}\nB = {"attached_to_doctype": PD, "attached_to_name": "d-b"}\n'
	 '[go(("s1.txt", {}), ("s2.txt", {})), go(("s1.txt", {}), ("s2.txt", {"is_private": 1})), go(("s1.txt", A), ("s1.txt", A)), go(("s1.txt", A), ("s1.txt", B)), go(("s1.txt", {}), ("s1.txt", {}), ("s1.txt", {"is_private": 1}))]', "run"),
	("b5p File insert: a taken name", 'def go():\n    r = [F("t.txt", c).insert() for c in ("one", "two", "three")]\n    return [[d.file_name, d.file_url, d.content_hash] for d in r]\n'
	 'def odd():\n    put5p("b5p-t1", "/files/t.txt", b"one", content_hash=None); d = F("t.txt", "one").insert(); e = F("t.txt", "one").insert(); return [d.file_url, e.file_url]\n'
	 '[f5p(go), f5p(odd)]', "run"),
	("b5p File insert: by URL", 'def go(url, **k):\n    def run():\n        put5p("b5p-u1", "/files/b5p-u.txt", b"pub"); put5p("b5p-u2", "/private/files/b5p-v.txt", b"priv")\n        return F(file_url=url, **k).insert()\n    return f5p(run)\n'
	 'S = frappe.utils.get_url()\n'
	 '[[u, go(u)] for u in ("/files/b5p-u.txt", "/files/./b5p-u.txt", "/files//b5p-u.txt", "/files/../b5p-u.txt", "/private/files/b5p-v.txt", "/private/files/./b5p-v.txt", "/files/nope.txt", "/files/", "/files/.", "files/b5p-u.txt", "/other/x.txt", "x", "https://example.com/a%20b.png?x=1", "https://example.com/files/z.png", "/api/method/x?y=1",'
	 ' S + "/files/b5p-u.txt", S + "/private/files/b5p-v.txt", S + "/files/../x", S + "/other", "/files/b5p%2Du.txt", "/files/%2e%2e/x", "https://example.com/" + "n" * 200 + ".png")] + [go("/files/b5p-u.txt", file_name="other.md"), go("/files/b5p-u.txt", is_private=1), go("https://example.com/x.png", file_name="r.png", content="c")]', "run"),
	("b5p File insert: nothing to insert", '[f5p(lambda: F(**k).insert()) for k in ({}, {"file_name": ""}, {"file_name": "x.txt"}, {"file_url": ""}, {"content": "x"}, {"is_folder": 1}, {"is_folder": 1, "file_name": "x", "file_url": "/files/x"})]', "run"),
	("b5p File insert: folders", 'def go():\n    a = F("b5p folder", is_folder=1, folder="Home").insert(); b = F("in", is_folder=1, folder=a.name).insert(); c = F("i.txt", "x", folder=b.name).insert()\n    r = [a.name, b.name, c.folder, out(lambda: frappe.delete_doc("File", a.name)), out(lambda: frappe.delete_doc("File", "Home")), out(lambda: frappe.delete_doc("File", "Home/Attachments"))]\n'
	 '    frappe.delete_doc("File", c.name); frappe.delete_doc("File", b.name); return [*r, frappe.db.exists("File", b.name), out(lambda: F("b5p folder", is_folder=1, folder="Home").insert())]\n'
	 '[f5p(go), f5p(lambda: F("rootless", is_folder=1).insert())]', "run"),
	("b5p File insert: size and limits", 'def lim(n):\n    return meta5p(PD, "max_attachments", n, lambda: f5p(lambda: [F(f"m{i}.txt", f"m{i}", attached_to_doctype=PD, attached_to_name="d-a").insert().file_url for i in range(3)]))\n'
	 'def big(user="Administrator", skip=False, n=20):\n    old = frappe.conf.get("max_file_size"); frappe.conf.max_file_size = 10\n    def run():\n        d = F("big.txt", "x" * n)\n        if skip:\n            d.flags.skip_file_size_check = True\n        return d.insert(ignore_permissions=True)\n'
	 '    try:\n        return with_setting("max_file_size", 0, lambda: f5p(run, user))\n    finally:\n        frappe.conf.max_file_size = old\n[lim(0), lim(2), lim(1), big(), big(CLERK), big(skip=True), big(n=10)]', "run"),
	("b5p File insert: extensions a request may send", 'def go(name, allowed, req=True, **k):\n    old = getattr(frappe.local, "request", None); frappe.local.request = frappe._dict(method="POST") if req else None\n    try:\n        return with_setting("allowed_file_extensions", allowed, lambda: f5p(lambda: F(name, "x", **k).insert()))\n    finally:\n        frappe.local.request = old\n'
	 '[go(*x) for x in (("a.txt", "TXT\\nCSV"), ("a.html", "TXT\\nCSV"), ("a", "TXT"), ("a.html", ""), ("a.html", "TXT", False), ("a.csv", "TXT\\nCSV\\n"), ("a.txt", "txt"))]', "run"),
	("b5p sec File insert: who may", 'W = {"attached_to_doctype": PD, "attached_to_name": "d-a"}\nOWN5 = {"attached_to_doctype": OD, "attached_to_name": "nope"}\n'
	 '[[u, [f5p(lambda: F("w.txt", "w", **k).insert(), u) for k in ({}, {"is_private": 1}, W, {**W, "attached_to_name": "d-b"}, {**W, "attached_to_name": "new-m5-perm-doc-1"}, OWN5)]] for u in ("Administrator", CLERK, OTHER, "Guest")]', "run"),
	("b5p sec File insert: public files for System Managers only", '[with_setting("only_allow_system_managers_to_upload_public_files", 1, lambda: f5p(lambda: F("s.txt", "s", **k).insert(), u)) for u in ("Administrator", CLERK) for k in ({}, {"is_private": 1})]', "run"),
	("b5p sec File insert: the URL of a private file", 'def go(url, user, owner="Administrator", **k):\n    def run():\n        put5p("b5p-s1", "/private/files/b5p-s.txt", b"secret", owner=owner, **k)\n        return as_user(user, lambda: F(file_url=url).insert())\n    return f5p(run)\n'
	 'URLS = ("/private/files/b5p-s.txt", "/private/files/./b5p-s.txt", "/private/files//b5p-s.txt", "/private/files/%2e/b5p-s.txt", frappe.utils.get_url() + "/private/files/b5p-s.txt")\n'
	 '[[u, [go(x, u) for x in URLS]] for u in (CLERK, "Guest")] + [go(URLS[0], CLERK, CLERK), go(URLS[0], CLERK, attached_to_doctype=PD, attached_to_name="d-a"), go(URLS[0], CLERK, attached_to_doctype=PD, attached_to_name="d-b")]', "run"),
	("b5p File save", 'def go(change, user="Administrator", **k):\n    def run():\n        d = F("sv.txt", "sv", **k).insert(); d = frappe.get_doc("File", d.name)\n        def then():\n            change(d); d.save(); return d\n        return as_user(user, then)\n    return f5p(run)\n'
	 'A = {"attached_to_doctype": PD, "attached_to_name": "d-a"}\n'
	 'def move(d): d.attached_to_name = "d-b"\ndef url(d): d.file_url = "/files/nope.txt"\ndef same(d): pass\ndef nm(d): d.file_name = "new/name.txt"\ndef remote(d): d.file_url = "https://example.com/x"\ndef up(d): d.file_url = "/files/../../x"\n'
	 '[go(same), go(nm), go(url), go(remote), go(up), go(move, **A), go(same, CLERK), go(move, CLERK, **A)]', "run"),
	("b5p File save_file again", 'def go(*steps, extra=False):\n    def run():\n        d = F("ov.txt", "first").insert(); d = frappe.get_doc("File", d.name); r = []\n        if extra:\n            put5p("b5p-o2", d.file_url, None, content_hash="other")\n        for c, k in steps:\n            v = d.save_file(content=c, **k); r.append([v, d.file_name, d.file_url, d.content_hash, d.file_size, sorted(k for k, v in d.flags.items() if v), d.get_content()])\n        return r\n    return f5p(run)\n'
	 'O = {"overwrite": True}\n[go(("second", O)), go((b"second", O), (b"third", O)), go(("second", {})), go(("first", {})), go(("first", {"ignore_existing_file_check": True})), go(("second", O), extra=True), go((None, O)), go(("", O))]', "run"),
	("b5p File rolled back", 'def names(): return sorted(k for k in disk5p() if "b5p-rb" in k)\n'
	 'def one():\n    d = F("b5p-rb1.txt", "rb").insert(); a = names(); frappe.db.rollback(); return [a, names(), sorted(d.flags)]\n'
	 'def over():\n    put5p("b5p-r1", "/files/b5p-rb2.txt", b"old"); d = frappe.get_doc("File", "b5p-r1"); d.save_file(content="new", overwrite=True); a = d.get_content(); frappe.db.rollback(); r = [a, disk5p()["/files/b5p-rb2.txt"]]; return r\n'
	 'def point():\n    frappe.db.savepoint("b5p"); d = F("b5p-rb3.txt", "sp").insert(); frappe.db.rollback(save_point="b5p"); a = names(); frappe.db.rollback(); return [a, names()]\n'
	 'def manager():\n    d = cfm.save_file("b5p-rb4.txt", "m", PD, "d-a"); a = names(); frappe.db.rollback(); r = names(); return [a, r]\n'
	 'def deleted():\n    put5p("b5p-r5", "/files/b5p-rb5.txt", b"old"); frappe.delete_doc("File", "b5p-r5"); a = names(); frappe.db.rollback(); return [a, names()]\n'
	 'def two():\n    a = F("b5p-rb6.txt", "tw").insert(); b = F("b5p-rb7.txt", "tw").insert(); frappe.db.rollback(); return names()\n'
	 '[f5p(x, show=False)[:3] for x in (one, over, point, manager, deleted, two)]', "run"),
	("b5p File hooks", 'import frappe.utils as fu\ndef go(**hooks):\n    seen = []\n    real_get, real_call = cf.get_hook_method, cf.call_hook_method\n    cf.get_hook_method = lambda name, fallback=None: hooks.get(name, lambda *a: None)(seen) or fallback\n    cf.call_hook_method = lambda name, *a, **k: seen.append([name, a, k])\n'
	 '    try:\n        def run():\n            d = F("h.txt", "hook").insert(); d._delete_file_on_disk(); return [d.file_url, d.file_name]\n        return [f5p(run), seen]\n    finally:\n        cf.get_hook_method, cf.call_hook_method = real_get, real_call\n'
	 'def writes(seen):\n    def w(doc):\n        seen.append(["write", doc.file_name, doc._content]); doc.file_url = "https://example.com/" + doc.file_name\n    return w\n'
	 'def deletes(seen):\n    return lambda doc, only_thumbnail=False: seen.append(["delete", doc.file_url, only_thumbnail])\n'
	 '[go(), go(write_file=writes), go(delete_file_data_content=deletes)]', "run"),
	("b5p File: a subclass's own steps", 'class Mine(cf.File):\n    def set_file_name(self):\n        super().set_file_name(); self.file_name = "mine-" + self.file_name\n    def write_file(self):\n        frappe.msgprint("writing " + self.file_name); return super().write_file()\n    def validate(self):\n        pass\n'
	 'def run():\n    d = Mine({"doctype": "File", "file_name": "sub.txt", "content": "sub"}); d.insert(); return d\n[f5p(run)]', "run"),
	("b5p File utils", 'def go(fn): return out(fn)\n'
	 'put5p("b5p-g1", "/files/b5p-g.txt", b"g"); put5p("b5p-g2", "/files/b5p-gSUFFIX.txt", b"g")\n'
	 'r = [go(lambda: cfu.generate_file_name(*a)) for a in (("free.txt",), ("b5p-g.txt", "abc"), ("free.txt", "abc", True), ("b5p-g.txt", "abc", True))]\n'
	 'n = cfu.generate_file_name("b5p-g.txt", "SUFFIX")\n'
	 'r += [[len(n), n[:5], n[-4:]], len(cfu.generate_file_name("b5p-g.txt"))]\n'
	 'r += [go(lambda: cfu.get_file_name(*a)) for a in (("a.txt", "S"), ("a", "S"), ("a.tar.gz", "S"), (".x", "S"), (None, "S"), (5, "S"), (b"b.txt", "S"))]\n'
	 'r += [go(lambda: cfu.get_safe_file_name(x)) for x in ("a/b", "a\\\\b", "a%b?c#d", "ok.txt", "", None)]\n'
	 'r += [go(lambda: cfu.get_content_hash(x)) for x in ("a", b"a", "", None, "é")]\n'
	 'r += [go(lambda: cfu.delete_file(x)) for x in ("/files/../x", "", None, "/files/nope", "/files/b5p-g.txt", "/private/files/b5p-g.txt", "x/../y")] + [mlog(), sorted(k for k in disk5p() if "b5p-g" in k)]\n'
	 'drop = [os.remove(frappe.get_site_path("public", "files", k.rsplit("/", 1)[1])) for k in disk5p() if "b5p-g" in k]\nr', "run"),
	("b5p file_manager.save_file", '[f5p(lambda: cfm.save_file(*a, **k)) for a, k in ((("m.txt", "m", PD, "d-a"), {}), (("m.txt", b"m", PD, "d-a"), {"is_private": 1}), (("m.txt", "bQ==", PD, "d-a"), {"decode": True}), (("m.txt", "m", PD, "d-a"), {"folder": "Home/Attachments", "df": "phone"}),'
	 ' (("m.txt", "m", None, None), {}), (("m/../n.txt", "m", PD, "d-a"), {}), (("", "m", PD, "d-a"), {}), (("m.txt", "", PD, "d-a"), {}), (("m.txt", "m", PD, "d-nope"), {}), (("m.txt", "m", "No Such", "x"), {}), ((None, "m", PD, "d-a"), {}))]\n', "run"),
	("b5p file_manager.save_file twice", 'def run():\n    a = cfm.save_file("mm.txt", "mm", PD, "d-a"); b = cfm.save_file("mm.txt", "mm", PD, "d-b"); c = cfm.save_file("mm.txt", "mm", PD, "d-a"); return [[x.file_name, x.file_url] for x in (a, b, c)]\n[f5p(run), f5p(run, CLERK)]', "run"),
	("b5p File attached to a protected document", 'def go(ds, protect, user="Administrator", what="delete"):\n    def run():\n        ins("M5 Order", "b5p-o1", docstatus=ds); put5p("b5p-p1", "/files/b5p-p.txt", b"p", attached_to_doctype="M5 Order", attached_to_name="b5p-o1", owner=user)\n'
	 '        def then():\n            if what == "delete":\n                return frappe.delete_doc("File", "b5p-p1")\n            d = frappe.get_doc("File", "b5p-p1"); d.attached_to_name = "b5p-o2"; return d.save()\n        return as_user(user, then)\n'
	 '    return meta5p("M5 Order", "protect_attached_files", protect, lambda: f5p(run, show=False))\n[go(*x) for x in ((0, 1), (1, 0), (1, 1), (2, 1), (1, 1, "Administrator", "move"), (0, 1, "Administrator", "move"), (1, 1, CLERK), (2, 1, CLERK))]', "run"),
	("b5p Files go with their document", 'D = {"attached_to_doctype": OD, "attached_to_name": "b5p-d1"}\n'
	 'def go(user="Administrator", owner="Administrator", fowner=None, **k):\n    def run():\n        ins(OD, "b5p-d1", owner=owner); ins(OD, "b5p-d2", owner=owner)\n'
	 '        put5p("b5p-a1", "/files/b5p-a1.txt", b"one", **D, owner=fowner or owner); put5p("b5p-a2", "/private/files/b5p-a2.txt", b"two", **D, owner=fowner or owner)\n'
	 '        put5p("b5p-a3", "/files/b5p-a3.txt", b"shared", **D); put5p("b5p-a4", "/files/b5p-a3.txt", b"shared", attached_to_doctype=OD, attached_to_name="b5p-d2")\n'
	 '        as_user(user, lambda: frappe.delete_doc(OD, "b5p-d1", **k))\n        return [frappe.db.sql("select name from tabFile where name like %s order by name", "b5p-a%", as_list=True), sorted(x for x in disk5p() if "b5p-a" in x), frappe.db.exists(OD, "b5p-d1")]\n'
	 '    return f5p(run)\n[go(), go(delete_permanently=True), go(CLERK, CLERK), go(CLERK, CLERK, "Administrator"), go(force=True, ignore_permissions=True)]', "run"),
	("b5p sec Files go with their document", 'def go():\n    ins(OD, "b5p-d1", owner=CLERK); put5p("b5p-a1", "/files/b5p-a1.txt", b"one", attached_to_doctype=OD, attached_to_name="b5p-d1")\n'
	 '    may = [frappe.has_permission("File", "delete", "b5p-a1", user=CLERK), frappe.has_permission(OD, "delete", "b5p-d1", user=CLERK)]\n'
	 '    return [may, as_user(CLERK, lambda: out(lambda: frappe.delete_doc("File", "b5p-a1"))), as_user(CLERK, lambda: out(lambda: frappe.delete_doc(OD, "b5p-d1"))), frappe.db.exists("File", "b5p-a1"), frappe.db.exists(OD, "b5p-d1")]\n'
	 '[f5p(go), with_perm({(OD, "M5 Clerk"): {"write": 0}}, lambda: f5p(go)), with_perm({(OD, "M5 Clerk"): {"write": 0, "delete": 0}}, lambda: f5p(go))]', "run"),
	("b5p File: a PDF and a JPEG that are none", 'addr5p([f5p(lambda: F(n, c).insert()) for n, c in (("a.pdf", b"%PDF-1.4 x"),)] + [with_setting("strip_exif_metadata_from_uploaded_images", v, lambda: f5p(lambda: F("j.jpg", b"notajpeg").insert())) for v in (0, 1)])', "run"),
	("b5p pdf_contains_js", 'from frappe.utils.pdf import pdf_contains_js as f\n[[n, out(lambda: f(pdf5p(**k)))] for n, k in (("plain", {}), ("two pages", {"pages": 2}), ("no page", {"pages": 0}), ("names", {"js": "names"}), ("open", {"js": "open"}), ("annotation", {"js": "annotation", "pages": 3}), ("parent", {"js": "parent"}), ("word", {"js": "word"}), ("loop", {"js": "loop"}), ("locked", {"lock": "secret"}), ("locked, names", {"lock": "secret", "js": "names"}), ("open to all, names", {"lock": "", "js": "names"}), ("open to all", {"lock": ""}))] + [[repr(c)[:12], out(lambda: f(c))] for c in (b"", b"x", b"%PDF-1.4 x", "text", None, bytearray(b"%PDF-"), pdf5p()[:200], pdf5p(js="names")[:-40])]', "run"),
	("b5p File: a PDF with and without a script", '[[n, p, f5p(lambda: F(f"{n}.pdf", pdf5p(**k), is_private=p).insert())] for p in (0, 1) for n, k in (("plain", {}), ("names", {"js": "names"}), ("annotation", {"js": "annotation"}), ("locked", {}))] + [f5p(lambda: F("script.txt", pdf5p(js="open")).insert()), f5p(lambda: F("plain.PDF", pdf5p()).insert())]', "run"),
	("b5p file_manager.save_file: a PDF", 'from frappe.utils.file_manager import save_file\n[f5p(lambda: save_file(n, c, "M5 Order", "O-10", is_private=p)) for n, c in (("q5d.pdf", pdf5p()), ("q5d-js.pdf", pdf5p(js="open")), ("q5d-none.pdf", b"x"), ("q5d-empty.pdf", b"")) for p in (0, 1)]', "run"),
	("b5p strip_exif_data", 'def about5p(c):\n    if not isinstance(c, bytes):\n        return repr(c)[:80]\n    m = Image.open(io.BytesIO(c)); m.load(); return [m.format, m.mode, m.size, sorted(m.getexif().items()), len(c), hashlib.sha256(c).hexdigest()]\nfrom frappe.utils.image import strip_exif_data as f\nSHAPES = [("JPEG", "RGB"), ("JPEG", "L"), ("JPEG", "CMYK"), ("PNG", "RGB"), ("PNG", "RGBA"), ("PNG", "LA"), ("PNG", "P"), ("PNG", "1"), ("WEBP", "RGB"), ("WEBP", "RGBA")]\naddr5p([[k, m, t, about5p(img5p(k, m)), (lambda r: r if isinstance(r, list) else about5p(r))(out5p(lambda: f(img5p(k, m), t)))] for k, m in SHAPES for t in ("image/jpeg", "image/png")] + [[o, about5p(f(img5p(exif=((274, o),)), "image/jpeg"))] for o in range(0, 10)] + [f(img5p(exif=()), "image/jpeg") == img5p(exif=()), f(img5p(exif=()), None) == img5p(exif=())] + [out(lambda: f(c, t)) for c, t in ((b"", "image/jpeg"), (b"notajpeg", "image/jpeg"), ("text", "image/jpeg"), (None, "image/jpeg"), (img5p(), None), (img5p(), "image"), (img5p(), "image/none"), (img5p()[:-200], "image/none"))])', "run"),
	("b5p File: a JPEG loses its Exif data", 'def about5p(c):\n    if not isinstance(c, bytes):\n        return repr(c)[:80]\n    m = Image.open(io.BytesIO(c)); m.load(); return [m.format, m.mode, m.size, sorted(m.getexif().items()), len(c), hashlib.sha256(c).hexdigest()]\nfrom frappe.utils.file_manager import save_file\n[with_setting("strip_exif_metadata_from_uploaded_images", v, lambda: [f5p(lambda: F(n, c, is_private=p).insert()) for p in (0, 1) for n, c in (("j.jpg", img5p()), ("j.jpeg", img5p(exif=())), ("p.jpg", img5p("PNG", "RGBA")), ("p.png", img5p("PNG")), ("cut.jpg", img5p()[:-300]))] + [f5p(lambda: save_file("q5d.jpg", c, "M5 Order", "O-10", is_private=1)) for c in (img5p(), b"notajpeg")]) for v in (0, 1)]', "run"),
]

READS = [
	("b5p process_filters_for_prepared_report", '[[repr(f)[:40], out(lambda: cp.process_filters_for_prepared_report(f))] for f in ({"b": 1, "a": 2}, \'{ "b" : 1 , "a": 2}\', "", "null", "[]", "{}", None, [], {}, "x", "5", 5, 1.5, {"a": None, "b": True}, {"d": datetime.date(2026, 1, 2), "t": datetime.datetime(2026, 1, 2, 3, 4, 5, 6), "s": datetime.timedelta(hours=1), "m": decimal.Decimal("1.50")}, {"u": "ü€\\u2028</script>"}, {1: "a"}, {"a": {"z": 1, "b": [3, 1]}}, {"n": float("nan")}, "NaN", {"s": {1}}, b"{}", frappe._dict(x=1), "[" * 100000, "{" * 5)]', "run"),
	("b5p process_filters: nested too deep", 'v = []\nfor i in range(100000):\n    v = [v]\n[out(lambda: cp.process_filters_for_prepared_report(v))[0][0:1]]', "run"),
	("b5p get_last_processed_prepared_report", 'for i, (s, o, f, r) in enumerate((("Completed", "Administrator", "{}", "Q5D Prepared"), ("Error", "Administrator", "{}", "Q5D Prepared"), ("Queued", "Administrator", "{}", "Q5D Prepared"), ("Completed", CLERK, "{}", "Q5D Prepared"), ("Completed", "Administrator", \'{"a":1}\', "Q5D Prepared"), ("Completed", "Administrator", "{}", "Q5D Script"))):\n    ins("Prepared Report", f"b5p-l{i}", creation=at5(i), owner=o, report_name=r, status=s, filters=f)\n'
	 '[out(lambda: cp.get_last_processed_prepared_report(*a)) for a in (({}, "Administrator", "Q5D Prepared"), ("{}", CLERK, "Q5D Prepared"), ({"a": 1}, "Administrator", "Q5D Prepared"), ({}, "Administrator", "Q5D Script"), ({}, OTHER, "Q5D Prepared"), ({}, None, "Q5D Prepared"), ({}, "Administrator", None), (None, "Administrator", "Q5D Prepared"))]', "run"),
	("b5p get_reports_in_queued_state", 'for i, (s, o) in enumerate((("Queued", "Administrator"), ("Started", "Administrator"), ("Completed", "Administrator"), ("Queued", CLERK), ("Error", CLERK))):\n    ins("Prepared Report", f"b5p-q{i}", creation=at5(i), owner=o, report_name="Q5D Prepared", status=s, filters="{}")\n'
	 '[as_user(u, lambda: out(lambda: frappe.call(cp.get_reports_in_queued_state, report_name=r, filters=f))) for u in ("Administrator", CLERK, "Guest") for r, f in (("Q5D Prepared", "{}"), ("Q5D Prepared", \'{"a":1}\'), ("nope", "{}"))]', "run"),
	("b5p get_prepared_data", 'def go(name, *files, **k):\n    ins("Prepared Report", name, report_name="Q5D Prepared", status="Completed", filters="{}")\n    for i, (f, c) in enumerate(files):\n        put5p(f"{name}-{i}", f"/private/files/{f}", c, attached_to_doctype="Prepared Report", attached_to_name=name, creation=at5(i))\n'
	 '    try:\n        return [out(lambda: frappe.get_doc("Prepared Report", name).get_prepared_data(**k)), mlog()]\n    finally:\n        [os.remove(frappe.get_site_path("private", "files", f)) for f, c in files]\n        frappe.local.message_log = []\n'
	 'Z = gzip.compress(b"{}")\n[go("q5d-g0"), go("q5d-g1", ("q5d-g1.json.gz", Z)), go("q5d-g2", ("q5d-g2.csv", b"c")), go("q5d-g3", ("q5d-g3.csv", b"c"), ("q5d-g3.json.gz", Z), with_file_name=True), go("q5d-g4", ("q5d-g4.gz", b"text")), go("q5d-g5", ("q5d-g5.gz", b"\\xff\\xfe")), go("q5d-g6", ("q5d-g6.gz", Z[:12])), go("q5d-g7", ("q5d-g7.gz", b""))]', "run"),
	("b5p Prepared Report document", 'ins("Prepared Report", "b5p-doc", report_name="Q5D Prepared", status="Completed", filters="{}", owner=CLERK)\nd = frappe.get_doc("Prepared Report", "b5p-doc")\n[type(d).__name__, d.queued_by, d.queued_at, d.as_dict(), cp.FAILURE_THRESHOLD, cp.REPORT_TIMEOUT]', "run"),
	("b5p sec allowed reports", 'def go(user, build):\n    r = as_user(user, lambda: out(lambda: frappe.utils.user.UserPermissions(build).get_all_reports()))[0]\n    key = f"{frappe.conf.db_name}|user:{user}:has_role:Report"; c = rraw().get(key); t = rraw().ttl(key); rraw().unlink(key)\n    pick = lambda d: [[k, list(v), v["title"], v["ref_doctype"], v["module"], v.get("report_type")] for k, v in d.items() if k.startswith("Q5D")] if isinstance(d, dict) else d\n'
	 '    return [user, build, len(r) if isinstance(r, dict) else r, pick(r), pick(pickle.loads(c)) if c else None, 21500 < t <= 21600]\n'
	 'import frappe.utils.user\n[go(*x) for x in (("Administrator", "Administrator"), (CLERK, CLERK), (CLERK, "Administrator"), ("Administrator", CLERK), (OTHER, OTHER), ("Guest", "Guest"))]', "run"),
	("b5p sec allowed reports for one who may read Report", 'def go():\n    r = as_user(CLERK, lambda: out(lambda: frappe.utils.user.UserPermissions(CLERK).get_all_reports()))[0]\n    return [[k, v["ref_doctype"]] for k, v in r.items() if k.startswith("Q5D")] if isinstance(r, dict) else r\nimport frappe.utils.user\n'
	 'frappe.db.sql("update `tabCustom Role` set ref_doctype=%s where name=%s", (PR, "q5d-cr-Q5D Role Opened"))\n[with_role5d(CLERK, "Report Manager", go), with_role5d(CLERK, "System Manager", go), with_role5d(CLERK, "Desk User", go), go()]', "run"),
	("b5p sec Prepared Report handlers", 'ins("Prepared Report", "b5p-h1", report_name="Q5D Prepared", status="Completed", owner=CLERK); ins("Prepared Report", "b5p-h2", report_name="Q5D Role SM", status="Completed", owner=CLERK); ins("Prepared Report", "b5p-h3", report_name="Q5D Prepared", status="Completed", owner="Administrator")\n'
	 'def go(user):\n    docs = [frappe.get_doc("Prepared Report", n) for n in ("b5p-h1", "b5p-h2", "b5p-h3")]\n    return as_user(user, lambda: [user, out(lambda: cp.get_permission_query_condition(user)), out(lambda: cp.get_permission_query_condition(None)), [out(lambda: cp.has_permission(d, u)) for d in docs for u in (user, None, "Administrator", CLERK)],'
	 ' out(lambda: frappe.get_list("Prepared Report", pluck="name", filters={"name": ("like", "b5p-h%")}, order_by="name")), [out(lambda: frappe.has_permission("Prepared Report", p, d.name)) for d in docs for p in ("read", "write", "delete")], mlog()])\n'
	 '[go("Administrator"), go(CLERK), go(OTHER), go("Guest"), with_role5d(CLERK, "System Manager", lambda: go(CLERK)), with_role5d(CLERK, "Prepared Report User", lambda: go(CLERK)), with_role5d(CLERK, "Report Manager", lambda: go(CLERK))]', "run"),
	("b5p sec download_attachment", 'prep5d("q5d-d1", "Q5D Prepared", RESULT, CLERK); prep5d("q5d-d2", "Q5D Prepared", RESULT, "Administrator"); prep5d("q5d-d3", "Q5D Prepared", owner=CLERK)\n'
	 'go = lambda n, u: as_user(u, lambda: left5d(lambda: frappe.call(cp.download_attachment, dn=n)))\n'
	 '[[u, n, go(n, u)] for u in ("Administrator", CLERK, OTHER, "Guest") for n in ("q5d-d1", "q5d-d2", "q5d-d3", "q5d-nope")] + [with_role5d(CLERK, "System Manager", lambda: [go(n, CLERK) for n in ("q5d-d1", "q5d-d2")]), with_role5d(CLERK, "Report Manager", lambda: [go(n, CLERK) for n in ("q5d-d1", "q5d-d2")])]', "run"),
	("b5p stop_prepared_report", 'S = frappe.local.site\nrjob5p(f"{S}||b5p-idle"); rjob5p("other.localhost||b5p-x")\n'
	 'def go(name, job, user="Administrator", owner="Administrator", fake=None):\n    ins("Prepared Report", name, report_name="Q5D Prepared", status="Started", job_id=job, owner=owner)\n    real, seen = cp.send_stop_job_command, []\n    if fake:\n        cp.send_stop_job_command = lambda connection, job_id: seen.append(job_id)\n'
	 '    frappe.local.message_log = []\n    try:\n        return [as_user(user, lambda: out(lambda: frappe.call(cp.stop_prepared_report, report_name=name))), mlog(), frappe.db.get_value("Prepared Report", name, "status"), [x.replace(S, "<site>") for x in seen]]\n    finally:\n        cp.send_stop_job_command = real\n'
	 'try:\n    r = [go("b5p-s1", None), go("b5p-s2", f"{S}||b5p-idle"), go("b5p-s3", "other.localhost||b5p-x"), go("b5p-s4", f"{S}||b5p-gone"), go("b5p-s5", f"{S}||b5p-idle", CLERK), go("b5p-s6", f"{S}||b5p-idle", CLERK, CLERK), go("b5p-s7", f"{S}||b5p-idle", fake=True), go("b5p-s8", "", fake=True), out(lambda: cp.stop_prepared_report("nope"))]\n'
	 'finally:\n    rdel5p(f"{S}||b5p-idle"); rdel5p("other.localhost||b5p-x")\nr', "run"),
]

JOBS = [
	("b5p make_prepared_report", '[job5p(lambda: as_user(u, lambda: list(cp.make_prepared_report(*a)))) for u, a in (("Administrator", ("Q5D Prepared",)), (CLERK, ("Q5D Prepared", {"b": 1, "a": "é"})), (CLERK, ("Q5D Script", "[]")), (CLERK, ("Q5D Role SM", "{}")), (OTHER, ("Q5D Prepared", "{}")), ("Guest", ("Q5D Prepared", "{}")), ("Administrator", ("Q5D Prepared", "x")))]', "run"),
	("b5p make_prepared_report: the report's own timeout", 'report5d("Q5D Prepared", timeout=77)\njob5p(lambda: list(cp.make_prepared_report("Q5D Prepared", {})))', "run"),
	("b5p generate_report", '[gen5p(r, f, u) for r, f, u in (("Q5D Prepared", {}, "Administrator"), ("Q5D Prepared", {"a": 1}, CLERK), ("Q5D Query", {}, CLERK), ("Q5D Query Cols", {"least": 1}, "Administrator"), ("Q5D Builder", {}, "Administrator"), ("Q5D Stored", {"n": 3}, "Administrator"))]', "run"),
	("b5p generate_report: custom reports", 'report5d("Q5D Custom Prepared", json=\'{"filters": {"note": "x"}}\')\n[gen5p(r, {}, "Administrator") for r in ("Q5D Custom", "Q5D Custom Bare", "Q5D Custom Chain", "Q5D Custom Gone", "Q5D Custom Prepared", "Q5D Custom Other")]', "run"),
	("b5p generate_report: failures", '[gen5p(r, f, u) for r, f, u in (("Q5D Prepared", {"q5d": "fail"}, CLERK), ("Q5D Noquery", {}, "Administrator"), ("Q5D Query Cols", {}, "Administrator"))] + [job5p(lambda: cp.generate_report("nope"))]', "run"),
	("b5p generate_report: a report that is gone", 'n = made5p("Q5D Prepared", {})\nfrappe.db.sql("delete from tabReport where name=%s", "Q5D Prepared")\njob5p(lambda: cp.generate_report(n))', "run"),
	("b5p generate_report: every type of value", 'import uuid\nROW = {"d": datetime.date(2026, 1, 2), "t": datetime.datetime(2026, 1, 2, 3, 4, 5), "s": datetime.timedelta(hours=26, seconds=61), "m": decimal.Decimal("1.50"), "f": 1.0, "e": 1e16, "i": 10**20, "n": None, "b": True, "u": "ü€\\u2028</script>", "l": [1, {"z": 1, "a": 2}], "x": {"b": 1, "a": 2}, "h": 0.1 + 0.2}\n'
	 'gen5p("Q5D Prepared", {}, answer=([col5d("d", "Date"), col5d("t", "Datetime"), "Text:Data:100", {"fieldname": "u", "label": "Ü"}], [ROW, {"d": None}], "a message", {"type": "bar", "data": {"labels": ["x"]}}, [{"value": 1, "label": "S"}], 1))', "run"),
	("b5p generate_report: an error's text", 'def go(e):\n    def run(filters):\n        raise e\n    return gen5p("Q5D Prepared", {}, CLERK, answer=run)\n[go(e) for e in (frappe.ValidationError("plain"), frappe.PermissionError("<b>no</b>"), ValueError("two\\nlines"), KeyError("k"), frappe.ValidationError(""))]', "run"),
	("b5p generate_report: the monitor", 'from frappe import monitor\nold = getattr(frappe.local, "monitor", None)\nclass M:\n    def __init__(self): self.data = frappe._dict(); self.got = []\n    def add_custom_data(self, **k): self.got.append({a: b if a == "report" else b > 0 for a, b in k.items()})\n'
	 'frappe.local.monitor = M()\ntry:\n    gen5p("Q5D Prepared", {}); r = frappe.local.monitor.got\nfinally:\n    frappe.local.monitor = old\nr', "run"),
	("b5p notify_report_status", 'def go(status, err=None, user=CLERK, **k):\n    return job5p(lambda: cp.notify_report_status(frappe._dict(name="b5p-n", report_name="Q5D Prepared & more", owner=user, status=status, error_message=err, **k)))\n'
	 '[go("Completed"), go("Error"), go("Error", "Traceback\\n  File x\\nfrappe.exceptions.ValidationError: <b>bad</b><br>x"), go("Queued"), go("Cancelled"), go("Completed", user="Administrator"), go("Error", "one"), in_lang("de", lambda: go("Error", "a: b"))]', "run"),
	("b5p create_json_gz_file", '[job5p(lambda: cp.create_json_gz_file(d, "Prepared Report", "b5p-c", r)) for d, r in (({"result": [], "columns": []}, "Q5D Prepared"), ({"b": 1, "a": "ü"}, "Has Space & (x)/y"), (None, "x"), ([1], "UPPER-Case"))]', "run"),
	("b5p expire_stalled_report", 'from frappe.utils import add_to_date, now\nold, new = add_to_date(now(), hours=-7), add_to_date(now(), hours=-5)\n'
	 'for i, (s, c, o) in enumerate((("Started", old, CLERK), ("Started", new, CLERK), ("Queued", old, CLERK), ("Started", old, "Administrator"), ("Completed", old, CLERK))):\n    ins("Prepared Report", f"b5p-e{i}", report_name="Q5D Prepared", status=s, creation=c, modified=c, owner=o, filters="{}")\n'
	 'before = frappe.db.sql("select name, modified from `tabPrepared Report` where name like %s order by name", "b5p-e%")\n'
	 'def unfrozen(fn):\n    import frappe.utils as u\n    return fn()\nreal = frozen5p\nglobals()["frozen5p"] = lambda fn: fn()\ntry:\n    r = [job5p(cp.expire_stalled_report), job5p(cp.expire_stalled_report)]\nfinally:\n    globals()["frozen5p"] = real\n'
	 'for x in r:\n    for y in x[4]:\n        y[5] = bool(y[5])\n[r, before == frappe.db.sql("select name, modified from `tabPrepared Report` where name like %s order by name", "b5p-e%")]', "run"),
	("b5p sec delete_prepared_reports", 'def go(names, user):\n    for n, o, s in (("q5d-x1", CLERK, "Completed"), ("q5d-x2", "Administrator", "Completed"), ("q5d-x3", CLERK, "Queued")):\n        frappe.db.sql("delete from `tabPrepared Report` where name=%s", n); frappe.db.sql("delete from tabFile where attached_to_name=%s", n)\n        prep5d(n, "Q5D Prepared", RESULT, o, status=s)\n'
	 '    r = job5p(lambda: as_user(user, lambda: frappe.call(cp.delete_prepared_reports, reports=names)))\n    return [r[0], r[1], [x[0] for x in r[4]], frappe.db.sql("select name from `tabPrepared Report` where name like %s order by name", "q5d-x%", as_list=True), frappe.db.sql("select name from tabFile where attached_to_name like %s order by name", "q5d-x%", as_list=True), frappe.db.sql("select count(*) from `tabDeleted Document` where deleted_name like %s", "q5d-x%")]\n'
	 'N = lambda *n: json.dumps([{"name": x} for x in n])\n[go(N("q5d-x1"), "Administrator"), go(N("q5d-x1", "q5d-x2"), CLERK), go(N("q5d-x2"), OTHER), go(N("q5d-nope"), "Administrator"), go("[]", CLERK), go(\'[{"x": 1}]\', "Administrator"), go("x", "Administrator"), go(N("q5d-x3"), "Administrator"), go([{"name": "q5d-x1"}], "Administrator")]', "run"),
	("b5p Prepared Report deleted: its job", 'S = frappe.local.site\ndef go(status, jid, user="Administrator", make=True, fake=False):\n    if make and jid:\n        rjob5p(jid)\n    ins("Prepared Report", "b5p-t", report_name="Q5D Prepared", status=status, job_id=jid, owner=user)\n    frappe.local.message_log = []\n    real, seen = cp.send_stop_job_command, []\n'
	 '    try:\n        r = as_user(user, lambda: out(lambda: frappe.delete_doc("Prepared Report", "b5p-t", ignore_permissions=True, delete_permanently=True)))\n        return [r, mlog(), rhas5p(jid) if jid else None, frappe.db.exists("Prepared Report", "b5p-t")]\n    finally:\n        rdel5p(jid)\n        frappe.db.sql("delete from `tabPrepared Report` where name=%s", "b5p-t")\n'
	 '[go("Queued", None), go("Queued", f"{S}||b5p-j1"), go("Queued", f"{S}||b5p-j2", CLERK), go("Queued", "other.localhost||b5p-j3"), go("Queued", f"{S}||b5p-j4", make=False), go("Started", f"{S}||b5p-j5"), go("Started", f"{S}||b5p-j6", CLERK), go("Completed", f"{S}||b5p-j7"), go("Error", f"{S}||b5p-j8")]', "run"),
	("b5p clear_old_logs", 'for i in range(3):\n    ins("Prepared Report", f"b5p-o{i}", report_name="x", status="Completed", creation=f"2020-01-0{i+1}")\n[[y for y in job5p(lambda: cp.PreparedReport.clear_old_logs(*a))[7]] for a in ((), (100000,), (30,))]', "run"),
	("b5p sec enqueue_json_to_csv_conversion", 'prep5d("q5d-v1", "Q5D Prepared", RESULT, CLERK); prep5d("q5d-v2", "Q5D Prepared", RESULT, "Administrator")\n[[u, n, (r := job5p(lambda: as_user(u, lambda: frappe.call(cp.enqueue_json_to_csv_conversion, prepared_report_name=n))))[:2], r[7]] for u in ("Administrator", CLERK) for n in ("q5d-v1", "q5d-v2", "q5d-nope")]', "run"),
	("b5p convert_json_to_csv", 'COLS = [{"fieldname": "a"}, {"fieldname": "b", "label": "B"}]\ndef go(i, data=None, raw=None, user="Administrator"):\n    prep5d(f"q5d-w{i}", "Q5D Prepared", data, user, raw=raw)\n    before = errs5d()\n    r = job5p(lambda: as_user(user, lambda: cp.convert_json_to_csv(f"q5d-w{i}")))\n    return [r[0], r[1], r[2], r[3], r[5], errs5d(before)]\n'
	 'D = ({"columns": COLS, "result": [{"a": 1, "b": "x"}, {"a": None}, {"b": "=1+1", "c": 5}]}, {"columns": COLS, "result": [[1, 2], ["=cmd", "-3"], [None, 1.5]]}, {"columns": COLS, "result": [[1]]}, {"columns": COLS, "result": [{"a": \'q"u,o\', "b": "l1\\nl2"}, {"a": "ü€", "b": "@x"}, {"a": [1], "b": {"z": 1}}, {"a": True, "b": 1e16}]},'
	 ' {"columns": [], "result": [[1]]}, {"columns": COLS, "result": []}, {}, {"columns": ["A:Data"], "result": [[1]]}, {"columns": [{"label": "no name"}], "result": [{"a": 1}]}, {"columns": [{"fieldname": "=x"}, {"fieldname": "a"}, {"fieldname": "a"}], "result": [{"a": 1, "=x": 2}, [1, 2, 3]]}, [1], {"columns": COLS, "result": "ab"})\n'
	 '[go(i, d, user=CLERK if i % 2 else "Administrator") for i, d in enumerate(D)] + [go("r1", raw=gzip.compress(b"")), go("r2", raw=gzip.compress(b"x")), go("r3")]', "run"),
	("b5p a result deleted with its files", 'def run():\n    prep5d("q5d-y1", "Q5D Prepared", RESULT); put5p("q5d-y1-csv", "/private/files/q5d-y1.csv", b"c", attached_to_doctype="Prepared Report", attached_to_name="q5d-y1")\n    frappe.delete_doc("Prepared Report", "q5d-y1"); return [frappe.db.sql("select name from tabFile where attached_to_name=%s", "q5d-y1"), sorted(x for x in disk5p() if "q5d-y1" in x)]\nf5p(run)', "run"),
	("b5p a result made and rolled back", 'n = made5p("Q5D Prepared", {})\ndisk = disk5p()\nfrappe.db.commit, real = (lambda: None), frappe.db.commit\ntry:\n    frozen5p(lambda: cp.generate_report(n))\nfinally:\n    del frappe.db.commit\na = list(new5p(disk))\nfrappe.db.rollback()\n[a, new5p(disk), frappe.db.exists("Prepared Report", n)]', "run"),
]

VIRTUAL = [
	("b5p virtual: Frappe's own DocTypes", 'def go(dt, **k):\n    d = frappe.new_doc(dt); d.update({"name": "b5p-v", "owner": CLERK, "creation": "2026-01-02 03:04:05", **k}); r = d.as_dict(); v = [f.fieldname for f in d.meta.fields if f.is_virtual]\n    return [type(d).__name__, v, {f: r.get(f, "<absent>") for f in v}, sorted(r)]\n'
	 '[[dt, out(lambda: go(dt, **k))] for dt, k in (("Prepared Report", {}), ("Submission Queue", {}), ("Permission Log", {}), ("Scheduled Job Type", {"frequency": "Daily", "method": "frappe.ping", "last_execution": "2026-01-02 03:04:05"}), ("Security Settings", {}), ("User", {}))]', "run"),
	("b5p virtual: as a dict, as JSON", 'ins("Prepared Report", "b5p-v1", report_name="Q5D Prepared", status="Completed", filters="{}", owner=CLERK)\nd = frappe.get_doc("Prepared Report", "b5p-v1")\n'
	 '[d.as_dict(), d.as_json(), d.as_dict(no_nulls=True), d.as_dict(convert_dates_to_str=True), d.as_dict(no_default_fields=True), d.get_valid_dict(), d.get_valid_dict(ignore_virtual=True), d.get_valid_dict(sanitize=False), d.get_valid_dict(ignore_nulls=True), d.get("queued_by"), sorted(d.permitted_fieldnames), frappe.copy_doc(d).as_dict()]', "run"),
	("b5p sec virtual: the user's permission level", 'def go(user, level):\n    frappe.db.sql("update tabDocField set permlevel=%s where parent=%s and fieldname=%s", (level, "Prepared Report", "queued_by")); frappe.get_meta("Prepared Report", cached=False); frappe.local.role_permissions = {}\n'
	 '    def read():\n        r = frappe.get_doc("Prepared Report", "b5p-v2").as_dict(); return [r.get("queued_by", "<absent>"), str(r.get("queued_at", "<absent>")), sorted(r)]\n    return [user, level, as_user(user, lambda: out(read))]\n'
	 'ins("Prepared Report", "b5p-v2", report_name="Q5D Prepared", status="Completed", filters="{}", owner=CLERK)\ntry:\n    r = [go(u, l) for l in (0, 1) for u in ("Administrator", CLERK, OTHER, "Guest")] + [with_role5d(CLERK, r, lambda: go(CLERK, l)) for r in ("System Manager", "Prepared Report User") for l in (0, 1)]\n'
	 'finally:\n    frappe.db.sql("update tabDocField set permlevel=0 where parent=%s and fieldname=%s", ("Prepared Report", "queued_by")); frappe.get_meta("Prepared Report", cached=False)\nr', "run"),
	("b5p virtual: the property itself", 'class Fails(cp.PreparedReport):\n    @property\n    def queued_by(self):\n        raise ValueError("no such owner")\nclass Text(cp.PreparedReport):\n    queued_by = "a class attribute"\nclass Lists(cp.PreparedReport):\n    @property\n    def queued_by(self):\n        return ["a"]\n'
	 'import functools\nclass Cached(cp.PreparedReport):\n    @functools.cached_property\n    def queued_at(self):\n        frappe.msgprint("asked once"); return ""\n'
	 'def go(c, **flags):\n    d = c({"doctype": "Prepared Report", "name": "b5p-v3", "owner": CLERK, "report_name": "x"}); d.flags.update(flags); a = out(lambda: d.as_dict()); return [a, out(lambda: d.as_dict().get("queued_at", "<absent>")), mlog()]\n'
	 'def masked():\n    d = cp.PreparedReport({"doctype": "Prepared Report", "name": "b5p-v3", "owner": CLERK}); d.__dict__["queued_by"] = "XXXX"; d.flags.masked_fieldnames = {"queued_by"}; return d.as_dict()\n'
	 '[go(c) for c in (Fails, Text, Lists, Cached)] + [out(masked)]', "run"),
	("b5p virtual: insert and save", 'def run():\n    d = frappe.get_doc({"doctype": "Prepared Report", "report_name": "Q5D Prepared", "filters": "{}", "queued_at": "2020-01-01"})\n    real, cp.enqueue = cp.enqueue, lambda *a, **k: None\n    try:\n        d.insert(); a = sorted(d.as_dict()); d.status = "Error"; d.save(); return [a, d.status, d.queued_by, d.queued_at == d.creation]\n    finally:\n        cp.enqueue = real\n[out(run), as_user(CLERK, lambda: out(run))]', "run"),
	("b5p virtual: deleted, with the stored data", 'def go(user, **k):\n    ins("Prepared Report", "b5p-v5", report_name="Q5D Prepared", status="Completed", filters="{}", owner=CLERK, creation=at5(3))\n    r = as_user(user, lambda: out(lambda: frappe.delete_doc("Prepared Report", "b5p-v5", **k)))\n    d = frappe.db.sql("select deleted_name, deleted_doctype, owner, data from `tabDeleted Document` where deleted_name=%s", "b5p-v5", as_list=True); frappe.db.sql("delete from `tabDeleted Document` where deleted_name=%s", "b5p-v5"); frappe.db.sql("delete from `tabPrepared Report` where name=%s", "b5p-v5")\n    return [user, r, d]\n'
	 '[go("Administrator"), go("Administrator", delete_permanently=True), go(CLERK), go(CLERK, ignore_permissions=True), with_role5d(CLERK, "System Manager", lambda: go(CLERK))]', "run"),
	("b5p virtual: a custom DocType", 'def field(options, **k):\n    frappe.db.sql("delete from tabDocField where parent=%s and fieldname=%s", (OD, "b5p_v"))\n    ins("DocField", "b5p-df", parent=OD, parenttype="DocType", parentfield="fields", idx=99, fieldname="b5p_v", fieldtype=k.get("fieldtype", "Data"), label="V", options=options, is_virtual=1, permlevel=k.get("permlevel", 0))\n    frappe.get_meta(OD, cached=False)\n'
	 'def go(options, user="Administrator", held=None, **k):\n    field(options, **k)\n    def read():\n        d = frappe.get_doc(OD, "b5p-od")\n        if held is not None:\n            d.__dict__["b5p_v"] = held\n        r = d.as_dict(); return r.get("b5p_v", "<absent>")\n    return as_user(user, lambda: out(read))\n'
	 'ins(OD, "b5p-od", owner=CLERK)\ntry:\n    r = [go(None), go(""), go(None, held="kept"), go(None, held="5", fieldtype="Int"), go(None, CLERK), go(None, CLERK, permlevel=1), go(None, permlevel=1), go(None, held=["a"])]\nfinally:\n    frappe.db.sql("delete from tabDocField where name=%s", "b5p-df"); frappe.get_meta(OD, cached=False)\nr', "run"),
	("b5p virtual: an expression in the field's options", 'def go(options, fieldtype="Data"):\n    frappe.db.sql("delete from tabDocField where name=%s", "b5p-df"); ins("DocField", "b5p-df", parent=OD, parenttype="DocType", parentfield="fields", idx=99, fieldname="b5p_v", fieldtype=fieldtype, label="V", options=options, is_virtual=1)\n    frappe.get_meta(OD, cached=False)\n    return out(lambda: frappe.get_doc(OD, "b5p-od").as_dict().get("b5p_v", "<absent>"))\n'
	 'ins(OD, "b5p-od", owner=CLERK)\ntry:\n    r = [go("doc.name + \'!\'"), go("doc.idx + 1", "Int"), go("frappe.utils.cint(\'7\')", "Int"), go("nope"), go("import os"), go("doc.owner if doc.idx else None")]\nfinally:\n    frappe.db.sql("delete from tabDocField where name=%s", "b5p-df"); frappe.get_meta(OD, cached=False)\nr', "run"),
]

_GROUPS = [PREPARED, EXPORT_FILES, FILES, READS, JOBS, VIRTUAL]
PRELUDE = _5d.PRELUDE + QA_HELPERS + OWN
WARM = _5d.WARM + '''
for _dt in ("Notification Log", "Notification Settings", "Comment", "Deleted Document", "M5 Order"):
	frappe.get_meta(_dt)
'''
COLD_WARM = {"qa5d PR15 cold and warm", "b5p sec allowed reports", "b5p generate_report", "b5p File insert: private, folder and attachment"}
# saves: random child names and `modified`; compared as tools/m5-lifecycle compares a step
_WRITING = {c[0] for g in (EXPORT_FILES, FILES, JOBS, VIRTUAL) for c in g} | {"qa5d PR17 a result asked for"}
# an Error Log row is written
_WRITING |= {c[0] for c in PREPARED if c[0].split()[1] in ("PR5", "PR6", "PR7", "PR9", "PR10", "PR16")}

SETUP, LIFECYCLE, CASES, ALL_STATEMENTS = {}, set(), [], set()
for _label, _code, _mode in (c for g in _GROUPS for c in g):
	for _name in (_label, f"{_label} [warm]") if _label in COLD_WARM else (_label,):
		CASES.append((_name, _code, _mode))
		SETUP[_name] = ("cold5d()\n" if _label in COLD_WARM and _name == _label else "") + "seed5d()"
		if _label in _WRITING:
			LIFECYCLE.add(_name)
assert len({c[0] for c in CASES}) == len(CASES), "duplicate label"

BEFORE_CASE = _5d.BEFORE_CASE
