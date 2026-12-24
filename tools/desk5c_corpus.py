"""The corpus of tools/db-diff for BOT-03 batch 5c (desk: form load, docinfo, linked documents, open
counts, bulk submit/cancel/update): `tools/db-diff --corpus desk5c_corpus`.

Same format and rules as tools/desk5b_corpus.py, whose PRELUDE, normalise and BEFORE_CASE this one
extends. The cases are QA's independent list (internal/qa5c-cases.md in Rbench, labels `qa5c `,
copied verbatim into tools/desk5c_qa_cases.py) with the builder's own (labels `b5c `). QA's harness
helpers (its section 0.3) are the PRELUDE's last part (tools/desk5c_qa_prelude.py, verbatim); as its
text asks, `jobview` also shows the class of each item of a job's `docs`.

Order: the rolled-back groups, then the groups that commit (BULK5C, COMMITTED and the builder's bulk
routes), the check that they left nothing ("qa5c C11 ...") last. COLD_WARM: a case runs cold (its SETUP
starts with `cold5c()`), then warm (`... [warm]`, without it).

normalise: desk5b's, plus the items of the IN lists stock builds from a set, sorted (QA 0.4): the users
of `add_user_info` (frappe:frappe/desk/form/load.py:521-541) and the DocTypes linked_with reads
(frappe:frappe/desk/form/linked_with.py:187-191).
"""

import os as _os
import re as _re
import sys as _sys

_HERE = _os.path.dirname(_os.path.abspath(__file__))
_sys.path.insert(0, _HERE)
import desk5b_corpus as _5b  # noqa: E402
import desk5c_qa_cases as _qa  # noqa: E402

SCRATCH = _5b.SCRATCH
LOCK_WAIT = _5b.LOCK_WAIT
DUPLICATE = _5b.DUPLICATE
FORGET = {}
keep = _5b.keep

_ITEMS = r"((?:'(?:[^'\\]|\\.)*'(?:, ?)?)+)"
_SET_LISTS = _re.compile(
	r"((?:`tabUser`\.`name`|`tabDocField`\.`(?:options|parent)`|`tabCustom Field`\.`(?:options|dt)`"
	r"|`tabDocType`\.`name`|`ref_type`) in \()" + _ITEMS + r"\)",
	_re.I,
)

# (in the record's JSON text, where a line break of an SQL literal is `\\n`)
_FRAMES = _re.compile(r"(Traceback \(most recent call last\):)(?:\\+n(?: |\\+t)(?:(?!\\+n)(?:\\.|[^\"\\]))*)+")
_QUEUE_LINK = _re.compile(r"(/desk/submission-queue/)[0-9a-v]{10}(?=\\*[\"'])")
_QUEUE_JOB = _re.compile(r"(`job_id`='[^'|]*\|\|)[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12}(?=')")
_FINGERPRINT = _re.compile(r"'[0-9a-f]{40}'(?=, '\{)")


def normalise(text):
	"""desk5b_corpus.normalise, and the set-built IN lists above in one order."""

	def items(m):
		return m.group(1) + ", ".join(sorted(_re.findall(r"'(?:[^'\\]|\\.)*'", m.group(2)))) + ")"

	text = _SET_LISTS.sub(items, _5b.normalise(text))
	# The frames of a traceback in an Error Log row name each implementation's own files, and stock's
	# fingerprint is a hash of them (frappe:frappe/core/doctype/error_log/error_log.py); the exception
	# itself, the traceback's last lines, is compared.
	text = _FRAMES.sub(r"\1 <frames>", text)
	text = _FINGERPRINT.sub("'<fingerprint>'", text)
	# A Submission Queue row's random name in the message that links it, and rq's random job id in it.
	return _QUEUE_JOB.sub(r"\1<job>", _QUEUE_LINK.sub(r"\1<hash>", text))


with open(_os.path.join(_HERE, "desk5c_qa_prelude.py")) as _f:
	_QA_PRELUDE = _f.read()

PRELUDE = _5b.PRELUDE + '''

_jobview5b = jobview


def jobview(jid):
	"""5b's, with the class of each item of the job's `docs`."""
	view = _jobview5b(jid)
	docs = view["inner"].get("docs")
	if isinstance(docs, list):
		view["inner"]["docs"] = [[f"{type(d).__module__}.{type(d).__qualname__}", sorted(d.items()) if isinstance(d, dict) else repr(d)] for d in docs]
	return view

''' + _QA_PRELUDE + '''

_forget_hash = forget_hash

def forget_hash(name):
	"""desk5a's, and for a document's key also the request's copy, which RFrappe keeps outside
	`frappe.local.cache` (decision 0005, item 2)."""
	_forget_hash(name)
	if name.startswith("document_cache::"):
		forget(name)

def metas5c():
	"""The metadata of the cases' DocTypes in this process. A case that reads one uncached makes every
	RFrappe worker read it again after its rollback (decision 0007, B1): the next case does not start
	with that. A [warm] case does, so it shows the reload."""
	for dt in (*DTS5C, "DocField", "Custom Field", "Property Setter"):
		frappe.get_meta(dt)
'''

WARM = _5b.WARM + '''
for _dt in ("M5 Form Doc", "M5 Form Item", "M5 Form Multi", "M5 Form Label", "M5 Form Link", "M5 Form Twin",
		"M5 Form Twin A", "M5 Form Twin B", "M5 Form Hidden", "M5 Form Submit", "M5 Form Submit Item", "M5 Form Exempt",
		"M5 Sub Link", "M5 Order", "M5 Order Item", "M5 Flow Doc", "M5 Auto Doc", "M5 Perm Item", "View Log", "Milestone",
		"Tag", "Communication", "Client Script", "Print Format", "Workflow", "Workflow State", "Workflow Document State",
		"Workflow Transition", "Kanban Board", "Kanban Board Column", "Error Log", "Submission Queue", "Bulk Update",
		"System Settings", "DocField", "Custom Field", "M5 Perm Doc"):
	frappe.get_meta(_dt)
	try:
		frappe.model.document.get_controller(_dt)
	except NotImplementedError:
		pass    # a controller of Frappe's own that RFrappe has not built; stock has them all
'''

SETUP = dict(_qa.SETUP)
COLD_WARM = set(_qa.COLD_WARM)
ALL_STATEMENTS = set(_qa.ALL_STATEMENTS)
LIFECYCLE_QA = set(_qa.LIFECYCLE)

# ---- the builder's cases: every route as the HTTP handler calls it, with string arguments -----
_LOAD = "frappe.desk.form.load."
_LINKED = "frappe.desk.form.linked_with."
_COUNT = "frappe.desk.notifications.get_open_count"
_BULK = "frappe.desk.doctype.bulk_update.bulk_update.submit_cancel_or_update_docs"
_USERS = '("Administrator", CLERK, OTHER, "Guest")'


def _responses(method, form):
	"""The answer and the response of one route for A, C, O and G."""
	return (
		f"[[u, as_user(u, lambda: response_of(lambda: frappe.call(frappe.get_attr({method!r}), **{form})))] for u in {_USERS}]"
	)


_DELETE = (
	'from frappe.desk.form.linked_with import delete_all_linked_docs as f, get_linked_docs_to_delete as g\n'
	'listed = g("M5 Order", "q5c-o1")["docs"]\n'
	'def go(user, docs, root=True):\n'
	'    docs = {"tree": json.dumps(listed, default=str), "z": items5c("z"), "": "", None: "[]"}[docs]\n'
	'    r = as_user(user, lambda: out(lambda: f(docs, **({"root_doctype": "M5 Order", "root_name": "q5c-o1"} if root else {}))))\n'
	'    return [r, ds(*ALL5C), mlog()]\n'
)

B5C = [
	("b5c route getdoc strings", _responses(_LOAD + "getdoc", '{"doctype": FD, "name": "q5c-f1", "cached_timestamp": "x"}'), "run"),
	("b5c route getdoc integer name as text", _responses(_LOAD + "getdoc", '{"doctype": "M5 Auto Doc", "name": "900001"}'), "run"),
	("b5c route getdoctype strings", _responses(_LOAD + "getdoctype", '{"doctype": FI, "with_parent": "1", "cached_timestamp": ""}'), "run"),
	("b5c route get_docinfo strings", _responses(_LOAD + "get_docinfo", '{"doctype": FD, "name": "q5c-f1", "doc": ""}'), "run"),
	("b5c route get_docinfo truthy doc",
	 '[[u, d, as_user(u, lambda: out(lambda: frappe.call(frappe.get_attr("frappe.desk.form.load.get_docinfo"), doc=d)))]'
	 f' for u in {_USERS} for d in (json.dumps({{"doctype": "M5 Perm Doc", "name": "hp-denied"}}), {{"doctype": "M5 Perm Doc", "name": "hp-denied"}}, "x", "[]")]', "run"),
	("b5c route get_open_count strings",
	 f'[[u, as_user(u, lambda: out(lambda: frappe.call(frappe.get_attr("{_COUNT}"), doctype=FD, name="q5c-f1", items=i)))] for u in {_USERS}'
	 ' for i in (json.dumps([FL]), json.dumps([SL, FL, SL]), "[]")]', "run"),
	("b5c route get_submitted_linked_docs strings",
	 f'tree5c()\n[[u, as_user(u, lambda: out(lambda: frappe.call(frappe.get_attr("{_LINKED}get_submitted_linked_docs"), doctype="M5 Order", name="q5c-o1",'
	 f' ignore_doctypes_on_cancel_all=json.dumps([SL]))))] for u in {_USERS}]', "run"),
	("b5c route cancel_all_linked_docs strings",
	 f'tree5c()\nr = [[u, as_user(u, lambda: out(lambda: frappe.call(frappe.get_attr("{_LINKED}cancel_all_linked_docs"), docs=json.dumps(items5c("z")),'
	 ' ignore_doctypes_on_cancel_all="[]"))), ds(*ALL5C)] for u in ("Guest", OTHER, CLERK)]\nr', "run"),
	("b5c get_filtered_attachments",
	 'from frappe.desk.form.load import get_filtered_attachments as f\n'
	 '[[u, as_user(u, lambda: out(lambda: f(FD, "q5c-f1", json.dumps(x))))] for u in ("Administrator", CLERK, OTHER)'
	 ' for x in ([], [["File", "is_private", "=", 1]], [["User", "name", "=", "x"]], [["File", "is_private", "="]], [[1, "a", "=", 1]], {"a": 1}, "x")]', "run"),
	("b5c get_communications and get_comments",
	 'from frappe.desk.form.load import get_comments, get_communications\n'
	 '[[u, as_user(u, lambda: out(lambda: plain(get_communications(FD, "q5c-f1", "1", "1"))))] for u in ("Administrator", CLERK, OTHER)]'
	 ' + [plain(get_comments(FD, "q5c-f1", t)) for t in ("Comment", "share", "assignment", "attachment", "Like", ["Like", "Info"], [])]', "run"),
	("b5c get_user_info_for_viewers",
	 'from frappe.desk.form.load import get_user_info_for_viewers as f\n'
	 '[out(lambda: f(x)) for x in (json.dumps([CLERK, OTHER, CLERK, "nobody@example.com"]), "[]", [CLERK], None)]', "run"),
	# The deletion half of linked_with (linked_with.py:477-570), which is not among the walk's names but is
	# whitelisted, so RFrappe serves it
	("b5c route get_linked_docs_to_delete strings",
	 f'tree5c()\n[[u, d, n, as_user(u, lambda: out(lambda: frappe.call(frappe.get_attr("{_LINKED}get_linked_docs_to_delete"), doctype=d, name=n)))]'
	 f' for u in {_USERS} for d, n in (("M5 Order", "q5c-o1"), (SL, "q5c-a"), (SL, "q5c-z"), ("M5 Order", "q5c-nope"))]', "run"),
	("b5c delete_all_linked_docs, submitted documents", 'tree5c()\n' + _DELETE + '[go("Administrator", d) for d in ("tree", "z", "", None)]', "run"),
	("b5c delete_all_linked_docs, drafts",
	 'tree5c()\nfrappe.db.sql("delete from `tabDeleted Document` where deleted_name like \'q5c%\'")\n' + _DELETE + 'for dt in ("M5 Order", SL, FS, FX, "M5 Form Submit Item"):\n    frappe.db.sql(f"update `tab{dt}` set docstatus=0 where name like \'q5c%\'")\n'
	 '[go(CLERK, "tree"), go(OTHER, "tree"), go("Guest", "tree"), go("Administrator", "z"), go("Administrator", "tree"),'
	 ' frappe.db.sql("select deleted_doctype, deleted_name from `tabDeleted Document` where deleted_name like \'q5c%\' order by 1, 2")]', "run"),
	("b5c linked_with get and get_linked_docs",
	 'from frappe.desk.form import linked_with as lw\ntree5c()\n'
	 '[[u, [as_user(u, lambda: out(lambda: plain(f()))) for f in (lambda: lw.get(FD, "q5c-f1"), lambda: lw.get("M5 Order", "q5c-o1"), lambda: lw.get_linked_docs("M5 Order", "q5c-o1"),'
	 ' lambda: lw.get_linked_docs("M5 Order", "q5c-o1", linkinfo={SL: {"fieldname": ["order"]}}), lambda: lw.get_linked_doctypes("M5 Order"),'
	 ' lambda: lw.get_linked_doctypes("M5 Order", "1"))]] for u in ("Administrator", CLERK, OTHER)]', "run"),
	("b5c module helpers",
	 'from frappe.modules import utils as mu\n'
	 '[out(lambda: str(f())) for f in (lambda: frappe.get_module_path("QA M5"), lambda: frappe.get_module_path("qa_m5", "a", "b.txt"), lambda: frappe.get_module_path("Nope"),'
	 ' lambda: mu.get_module_app("QA M5"), lambda: mu.get_module_app("Nope"), lambda: mu.get_doctype_module(FD), lambda: mu.get_doctype_module("M5 Nope"),'
	 ' lambda: mu.get_module_name(FD, "QA M5", "x_", "_y"), lambda: mu.get_module_name(FD, "Nope"), lambda: mu.scrub_dt_dn(FD, "A B-c"),'
	 ' lambda: mu.get_doc_path("QA M5", "DocType", FD), lambda: mu.get_doc_path("QA M5", "../..", "../.."), lambda: mu.get_app_publisher("QA M5"),'
	 ' lambda: [mu.get_doctype_app_map().get(x) for x in (FD, "User", "M5 Nope")], lambda: mu.load_doctype_module(FD).__name__,'
	 ' lambda: mu.load_doctype_module(FD, suffix="_nope"), lambda: mu.load_doctype_module("M5 Nope"))]', "run"),
	# RedisWrapper.rpush adds the site's prefix itself: a full key name would get it twice.
	("b5c deferred insert, the queue's key and items",
	 'from frappe.deferred_insert import deferred_insert\n'
	 'db = frappe.conf.db_name\n'
	 'def queues():\n    return {k.decode().replace(db, "<site>"): [x.decode() for x in rraw().lrange(k, 0, -1)] for k in rraw().scan_iter(f"*{db}*insert_queue_for_*")}\n'
	 'assert not queues(), "deferred inserts left from an earlier run"\n'
	 'try:\n    for r in ({"title": "b5c one"}, [{"title": "b5c two"}, {"title": "b5c three"}], \'{"title": "b5c text"}\'):\n        deferred_insert("M5 Plain Doc", r)\n    res = queues()\n'
	 'finally:\n    for k in list(rraw().scan_iter(f"*{db}*insert_queue_for_M5 Plain Doc")):\n        rraw().unlink(k)\n'
	 '[res, queues()]', "run"),
	("b5c publish_progress",
	 '[as_user(CLERK, lambda: realtime(lambda: frappe.publish_progress(*a, **k))) for a, k in (((50,), {}), ((1.5, "t"), {"description": "d"}),'
	 ' ((100, "t", FD, "q5c-f1"), {}), ((1, None, FD), {}), ((1,), {"docname": "q5c-f1"}), ((1,), {"task_id": "b5c-task"}), ((1, "t", FD, "q5c-f1", "d", "b5c-task"), {}))]', "run"),
	("b5c get_latest_submissions",
	 'from frappe.core.doctype.submission_queue.submission_queue import get_latest_submissions as f\n'
	 'def one(n, name="q5c-s1", **kw):\n'
	 '    ins("Submission Queue", f"q5c-sq{n}", creation=at5(n), ref_doctype=FS, ref_docname=name, **kw)\n'
	 'r = [f(FS, "q5c-s1")]\n'
	 'one(1, status="Failed", exception="q5c old"); r.append(f(FS, "q5c-s1"))\n'
	 'one(2, status="Queued"); r.append(f(FS, "q5c-s1"))\n'
	 'one(3, status="Finished"); one(4, name="q5c-s2", status="Failed", exception="q5c other")\n'
	 '[*r, *([u, as_user(u, lambda: out(lambda: f(d, n)))] for u in ("Administrator", CLERK, OTHER, "Guest") for d, n in ((FS, "q5c-s1"), (FS, "q5c-s2"), (FS, 1), ("M5 Nope", "x")))]', "run"),
	# load.py:42-45 on a DocType without tracking (add_seen's set_value clears the copy on M5 Form Doc): a
	# copy that exists is replaced by the live document, which getdoc then strips; none is made.
	("b5c getdoc replaces the cached document",
	 'from frappe.desk.form.load import getdoc\n'
	 'PD, key = "M5 Perm Doc", "document_cache::M5 Perm Doc::d-b"\n'
	 'def go(cached):\n'
	 '    frappe.clear_document_cache(PD, "d-b")\n'
	 '    if cached:\n'
	 '        frappe.get_cached_doc(PD, "d-b")\n'
	 '    frappe.local.response = frappe._dict(docs=[])\n'
	 '    getdoc(PD, "d-b")\n'
	 '    d = frappe.get_cached_doc(PD, "d-b")\n'
	 '    return [d is frappe.local.response.docs[0], d.get("secret"), d.get("phone"), d.lines[0].get("code")]\n'
	 'try:\n'
	 '    r = [as_user(CLERK, lambda: go(c)) for c in (True, False)]\n'
	 'finally:\n'
	 '    frappe.clear_document_cache(PD, "d-b")\n'
	 'r', "run"),
	# Document.__getstate__ (document.py:2361-2379): what a job's payload carries of a document
	("b5c pickled document",
	 'import pickle, pickletools\n'
	 'def refs(data):\n'
	 '    strs, out = [], set()\n'
	 '    for op, arg, _ in pickletools.genops(data):\n'
	 '        if "UNICODE" in op.name:\n'
	 '            strs.append(arg)\n'
	 '        if op.name == "STACK_GLOBAL":\n'
	 '            out.add(".".join(strs[-2:]))\n'
	 '    return sorted(out)\n'
	 'd = frappe.get_doc(FD, "q5c-f1")\n'
	 '[d.meta, d.lines[0].meta, d.lines[0].parent_doc]\n'
	 'data = pickle.dumps(d, protocol=4)\n'
	 'e = pickle.loads(data)\n'
	 '[sorted(d.__getstate__()), sorted(d.lines[0].__getstate__()), refs(data), type(e) is type(d), e.as_dict() == d.as_dict(), e.meta.name, len(e.lines), e.lines[0].get("parent")]', "run"),
	# Meta.process adds Custom Fields in the engine's default order, idx DESC (frappe:frappe/model/meta.py:
	# 408-424): two fields behind one field, one behind nothing, and one behind a custom one.
	("b5c custom field order",
	 'try:\n'
	 '    for i, (f, after) in enumerate((("q5c_a", "subject"), ("q5c_b", "subject"), ("q5c_c", None), ("q5c_d", "q5c_a"), ("q5c_e", "q5c_missing"))):\n'
	 '        ins("Custom Field", f"M5 Form Doc-{f}", dt=FD, fieldname=f, label=f, fieldtype="Data", insert_after=after, idx=(3, 9, 5, 1, 9)[i])\n'
	 '    r = [(d.fieldname, d.idx) for d in frappe.get_meta(FD, cached=False).fields]\n'
	 'finally:\n'
	 '    frappe.db.sql("delete from `tabCustom Field` where fieldname like \'q5c%\'")\n'
	 '    frappe.get_meta(FD, cached=False)\n'
	 'r', "run"),
	("b5c link titles of a report",
	 'from frappe.desk.link_title import get_link_names_by_doctype, get_link_title_field, get_report_link_titles\n'
	 'cols = [{"fieldtype": "Link", "fieldname": "l", "options": FLB}, {"fieldtype": "Link", "fieldname": "u", "options": "User", "ignore_user_permissions": 1}, "x:Data", {"fieldtype": "Data", "fieldname": "d"}]\n'
	 'rows = [{"l": "q5c-l1", "u": CLERK}, ["q5c-l2", OTHER], {"l": None}, ["q5c-l1"]]\n'
	 '[[u, as_user(u, lambda: [sorted((k, sorted(v)) for k, v in get_link_names_by_doctype(cols, rows).items()), [get_link_title_field(d) for d in (FLB, FL, "User")],'
	 ' sorted(get_report_link_titles(cols, rows).items()), get_report_link_titles(None, None)])] for u in ("Administrator", CLERK, OTHER)]', "run"),
	("b5c document lock functions",
	 'from frappe.utils import file_lock\nimport os\n'
	 'n = "Q5C-lock"\nfile_lock.delete_lock(n)\n'
	 'r = [file_lock.lock_exists(n), file_lock.create_lock(n) == file_lock.get_lock_path(n), file_lock.lock_exists("q5c-LOCK"), file_lock.create_lock(n), 0 <= file_lock.lock_age(n) < 60]\n'
	 'os.utime(file_lock.get_lock_path(n), (1, 1))\n'
	 'r += [out(lambda: file_lock.check_lock(file_lock.get_lock_path(n)))[0], file_lock.delete_lock(n), file_lock.delete_lock(n), file_lock.lock_exists(n), os.path.basename(file_lock.get_lock_path(n))]\nr', "run"),
	("b5c locked document refuses a save",
	 'import os\nfrom frappe.utils import file_lock\n'
	 'd = frappe.get_doc(FD, "q5c-f2"); sig = d.get_signature(); path = file_lock.get_lock_path(sig)\n'
	 'try:\n'
	 '    d.lock()\n'
	 '    r = [d.is_locked, len(frappe.local.locked_documents), out(d.lock), out(d.save), mlog()]\n'
	 '    age = os.path.getmtime(path) - 31 * 60; os.utime(path, (age, age))\n'
	 '    r += [out(d.save), mlog(), d.is_locked]\n'
	 '    age -= 3 * 60 * 60; os.utime(path, (age, age))\n'
	 '    r += [d.is_locked, out(lambda: d.save().subject), out(d.lock), len(frappe.local.locked_documents)]\n'
	 '    as_user(CLERK, lambda: r.append([out(lambda: frappe.call("frappe.model.document.unlock_document", doctype=FD, name="q5c-f2")), mlog()]))\n'
	 '    r += [file_lock.lock_exists(sig), len(frappe.local.locked_documents)]\n'
	 'finally:\n'
	 '    file_lock.delete_lock(sig); frappe.local.locked_documents = []\n'
	 'r', "run"),
	("b5c statement timeout helpers",
	 'r = [timeout_now()]\nwith frappe.db.execution_timeout(3):\n    r.append([timeout_now(), float(frappe.db.get_execution_timeout())])\nr.append(timeout_now())\n'
	 'try:\n    with frappe.db.execution_timeout(0.5):\n        frappe.db.sql("select sleep(2)")\nexcept Exception as e:\n    r.append([bool(frappe.db.is_statement_timeout(e)), bool(frappe.db.is_missing_column(e))])\n'
	 'r + [timeout_now(), frappe.db.multisql({"mariadb": "select 1", "*": "select 2"}), frappe.db.multisql({"postgres": "select 1", "*": "select %(a)s as a"}, {"a": 2}, as_dict=1)]', "run"),
	# The shared copy is RFrappe's own key (decision 0007, B2), which stock never reads: a value that this
	# code did not write there is a miss, and the next call finds the bundle that replaced it.
	("b5c shared form meta that RFrappe did not write",
	 'import decimal, pickle\n'
	 'def go(left):\n'
	 '    rraw().set(f"{frappe.conf.db_name}|doctype_form_meta::{FD}::rfrappe", left if isinstance(left, bytes) else pickle.dumps(left, 5))\n'
	 '    return [bundle(FD, "__js", "__dashboard", "links") for i in range(2)]\n'
	 'with_conf("developer_mode", 0, lambda: fresh_form(FD, lambda: [go(x) for x in ({}, {"__js": "q5c"}, {"__js": "q5c", "links_added": None}, ["q5c"], "q5c",'
	 ' b"junk", b"", pickle.dumps({"__js": "q5c"}, 5)[:9], decimal.Context())]))', "run"),
]
for _label in ("b5c route getdoc strings", "b5c route get_docinfo strings"):
	SETUP[_label] = "seed5c()"
for _label in ("b5c get_filtered_attachments", "b5c get_communications and get_comments"):
	SETUP[_label] = "seed5c()"
SETUP["b5c route get_open_count strings"] = _qa.SETUP_COUNT
SETUP["b5c route getdoctype strings"] = "cold5c()"
COLD_WARM.add("b5c route getdoctype strings")
LIFECYCLE_QA |= {k for k, *_ in B5C}

# Bulk submit and cancel of a DocType that does not queue its submissions, with three documents of it (the
# independent review's cases).
_BULK_PLAIN = (
	'M = ("M5 Order", "M5 Sub Link")\n'
	'def go(dt, names, action, user="Administrator", data=None, st=0):\n'
	'    return bulk5c(user, dt, names, action, data, setup=lambda: ([ins(dt, n, title=n, docstatus=st) for n in ("q5c-o1", "q5c-o2", "q5c-o3")], forget_links()), read=(dt, "docstatus", "modified_by"))\n'
)

# The bulk route commits per document: these run with the committed groups.
B5C_COMMITTED = [
	("b5c bulk submit of a plain DocType",
	 _BULK_PLAIN + '[go(dt, ["q5c-o1", "q5c-o2", "q5c-o1", "q5c-o3"], "submit", u) for dt in M for u in ("Administrator", CLERK, OTHER)]', "run"),
	("b5c bulk submit, the middle one fails",
	 _BULK_PLAIN + 'frappe.flags.qa5c_event = lambda doc, method: frappe.throw("b5c no") if doc.name == "q5c-o2" and method == "on_submit" else None\n'
	 '[go("M5 Sub Link", ["q5c-o1", "q5c-o2", "q5c-o3"], "submit")]', "run"),
	("b5c bulk cancel of a plain DocType",
	 _BULK_PLAIN + '[go(dt, ["q5c-o1", "q5c-o2", "q5c-o2"], "cancel", u, st=1) for dt in M for u in ("Administrator", CLERK)]', "run"),
	("b5c bulk submit of what cannot be submitted",
	 _BULK_PLAIN + '[bulk5c("Administrator", FD, ["q5c-f1"], a) for a in ("submit", "cancel")]'
	 ' + [go("M5 Order", ["q5c-o1"], "submit", st=2), go("M5 Order", ["q5c-o1"], "cancel", st=0)]', "run"),
	# the job a queued submission pushes, run here as its worker would (rq's current job is the pushed one)
	("b5c queued submission runs",
	 'import redis\n'
	 'from rq.job import Job, _job_stack\n'
	 'from frappe.core.doctype.submission_queue.submission_queue import queue_submission\n'
	 'def go(fails, user):\n'
	 '    before = all_jobs()\n'
	 '    drafts5c("q5c-s1")()\n'
	 '    if fails:\n'
	 '        frappe.flags.qa5c_event = lambda doc, method: doc.doctype == FS and method == "before_submit" and frappe.throw("b5c no submit")\n'
	 '    def act():\n'
	 '        doc = frappe.get_doc(FS, "q5c-s1")\n'
	 '        r = [out(lambda: queue_submission(doc, "submit")), mlog(), out(lambda: queue_submission(doc, "submit", alert=False)), mlog()]\n'
	 '        frappe.db.commit()\n'
	 '        c = redis.Redis.from_url(frappe.conf.redis_queue)\n'
	 '        job, = [Job.fetch(j, connection=c) for q in ("default", "short", "long") for j in queue_ids(q) if j not in before]\n'
	 '        _job_stack.push(job)\n'
	 '        try:\n'
	 '            r.append(out(lambda: frappe.get_attr(job.kwargs["method"])(**job.kwargs["kwargs"])))\n'
	 '        finally:\n'
	 '            _job_stack.pop()\n'
	 '        return [*r, ds((FS, "q5c-s1")), mlog(), frappe.db.sql("select status, job_id is not null, exception is not null, owner from `tabSubmission Queue` where ref_docname=\'q5c-s1\'")]\n'
	 '    try:\n'
	 '        return committed5c(lambda: as_user(user, act))\n'
	 '    finally:\n'
	 '        frappe.flags.pop("qa5c_event", None)\n'
	 '[go(False, "Administrator"), go(True, "Administrator"), go(False, CLERK)]', "run"),
	# the job of queue_action when the action fails: with a message, and without one (its traceback: the last lines)
	("b5c queued action that fails",
	 'from frappe.model.document import execute_action\n'
	 'def gone():\n    return {}["b5c gone"]\n'
	 'def go(fail, user="Administrator"):\n'
	 '    drafts5c("q5c-s1")(); frappe.db.commit(); frappe.clear_messages()\n'
	 '    def hook(doc, method):   # no lambda: the comment is sanitized, and "<lambda>" would end its text\n'
	 '        if doc.doctype == FS and method == "before_submit" and fail:\n'
	 '            fail()\n'
	 '    frappe.flags.qa5c_event = hook\n'
	 '    def act():\n'
	 '        r = [out(lambda: execute_action(FS, "q5c-s1", "submit")), mlog(), ds((FS, "q5c-s1"))]\n'
	 '        notes = frappe.db.sql("select content, owner from `tabComment` where reference_name=\'q5c-s1\' and comment_type=\'Comment\'")\n'
	 '        return [*r, [[c.split("<br><br>")[0], c.count("Traceback"), c.strip().splitlines()[-2:], o] for c, o in notes]]\n'
	 '    try:\n'
	 '        return committed5c(lambda: as_user(user, act))\n'
	 '    finally:\n'
	 '        frappe.flags.pop("qa5c_event", None)\n'
	 '[go(None), go(lambda: frappe.throw("b5c no submit")), go(gone), go(None, OTHER)]', "run"),
	# more than 50: the job is pushed at once, for the caller, and the check comes when it runs
	("b5c delete_all_linked_docs on the queue",
	 'from frappe.desk.form.linked_with import delete_all_linked_docs as f, process_linked_docs_in_background as job\n'
	 'docs = [{"doctype": SL, "name": f"q5c-q{i}"} for i in range(51)]\n'
	 'def run(user):\n'
	 '    for d in docs[:2]:\n'
	 '        ins(SL, d["name"], title=d["name"])\n'
	 '    return as_user(user, lambda: [out(lambda: job(docs, "delete")), ds(*((SL, d["name"]) for d in docs[:3])), mlog()])\n'
	 'r = [committed5c(lambda: as_user(CLERK, lambda: f(json.dumps(docs)))), committed5c(lambda: run(CLERK)), committed5c(lambda: run("Administrator"))]\n'
	 # the delete feed's rows name no document (frappe:frappe/model/delete_doc.py:595-616): wipe5c does not see them
	 'frappe.db.sql("delete from `tabComment` where comment_type=\'Deleted\' and reference_doctype=%s", SL)\nfrappe.db.commit()\nforget_links()\nforget("dynamic_link_map::Comment::reference_doctype")\nr', "run"),
	("b5c route bulk update strings",
	 f'[committed5c(lambda: as_user(u, lambda: [out(lambda: frappe.call(frappe.get_attr("{_BULK}"), doctype=FS, docnames=json.dumps(["q5c-s1", "q5c-s2"]), action=a,'
	 ' data=json.dumps({"title": "b5c"}), task_id="b5c-task")), mlog()])) for u in ("Guest", OTHER, CLERK) for a in ("update",) if drafts5c("q5c-s1", "q5c-s2")() is not None]', "run"),
	("b5c Bulk Update document",
	 'doc = frappe.get_doc({"doctype": "Bulk Update", "document_type": FS, "field": "title", "update_value": "b5c bulk", "limit": 1})\n'
	 'def go(condition, user="Administrator"):\n'
	 '    drafts5c("q5c-s1", "q5c-s2")(); doc.condition = condition\n'
	 '    return committed5c(lambda: as_user(user, lambda: [out(doc.bulk_update), mlog(), frappe.db.sql("select name, title from `tabM5 Form Submit` where name like \'q5c%\' order by name")]))\n'
	 '[go(json.dumps({"name": "q5c-s2"})), go(json.dumps([["name", "=", "q5c-s1"]])), go("junk"), go(json.dumps({"name": ["like", "q5c-%"], "or_filters": {"name": "q5c-s1"}})), go("[]", CLERK)]', "run"),
]
SETUP |= {k: "assert_clean5c()" for k, *_ in B5C_COMMITTED}
LIFECYCLE_QA |= {k for k, *_ in B5C_COMMITTED}

_LAST = [c for c in _qa.COMMITTED if "C11" in c[0]]
_GROUPS = (_qa.IDENTITY, _qa.GETDOC, _qa.EFFECTS, _qa.DOCINFO, _qa.META, _qa.PROPERTY, _qa.LINKS, _qa.CANCEL, _qa.COUNTS, B5C,
	_qa.BULK5C, B5C_COMMITTED, [c for c in _qa.COMMITTED if c not in _LAST], _LAST)
_COLD = _re.compile(r"(;\s*)?cold5c\(\)(;\s*)?")

CASES = []
for _label, _code, _mode in (c for g in _GROUPS for c in g):
	if _label in COLD_WARM and "cold5c()" not in SETUP.get(_label, ""):
		SETUP[_label] = "\n".join(x for x in ("cold5c()", SETUP.get(_label, "")) if x)
	CASES.append((_label, _code, _mode))
	if _label in COLD_WARM:
		warm = f"{_label} [warm]"
		CASES.append((warm, _code, _mode))
		rest = _COLD.sub(lambda m: "; " if m.group(1) and m.group(2) else "", SETUP[_label]).strip("; \n")
		if rest:
			SETUP[warm] = rest
		if _label in ALL_STATEMENTS:
			ALL_STATEMENTS.add(warm)
		if _label in LIFECYCLE_QA:
			LIFECYCLE_QA.add(warm)
for _label, *_ in CASES:
	if not _label.endswith(" [warm]"):
		SETUP[_label] = "\n".join(filter(None, (SETUP.get(_label), "metas5c()")))
assert len({c[0] for c in CASES}) == len(CASES), "duplicate label"

BEFORE_CASE = _5b.BEFORE_CASE + (
	"; [frappe.flags.pop(k, None) for k in ('qa5c_onload', 'qa5c_timeline', 'qa5c_deny_comment', 'qa5c_slow', 'qa5c_set',"
	" 'qa5c_event', 'disable_traceback', 'error_message', 'read_only', 'in_migrate', 'in_install')]"
	"; frappe.flags.currently_saving = []; frappe.local.locked_documents = []"
)

LIFECYCLE = LIFECYCLE_QA - ALL_STATEMENTS
