"""The corpus of tools/db-diff for BOT-03 batch 5b (desk: assignments, notification log, comments,
tags and likes): `tools/db-diff --corpus desk5b_corpus`.

Same format and rules as tools/desk5a_corpus.py, whose PRELUDE, normalise and BEFORE_CASE this one
extends. The cases are QA's independent list (internal/qa5b-cases.md in Rbench, labels `qa5b `,
copied verbatim into tools/desk5b_qa_cases.py) with the builder's own (labels `b5b `). QA's
harness drafts (its section 0.3) are the PRELUDE's second part (tools/desk5b_qa_prelude.py,
verbatim), with these additions, each for a reason:
- `forget` is defined here (the worker's function is not in the corpus scope).
- `rq_workers_on(queue)`: group C's SETUP asserts no rq worker listens on `default`, so no job is
  drained before the case reads it.
- `cold5b()` also forgets `doctype_modules` (Notification Log's app, get_doctype_module) and
  `user_groups`.
- `trail5b` also lists User Group `q5b%` and M5 Event Holder `q5b%` rows; `wipe5b` deletes them.
Group C (committed cases) runs after every rolled-back case, group D (the two DDL cases) last.
COLD_WARM: as in desk5a, the case runs cold (SETUP's `cold5b()`), then warm (`... [warm]`, the
SETUP without `cold5b()`).

normalise: desk5a's, plus the quoted items of the Tag Link and Comment permission conditions'
IN lists (`tabTag Link`.`document_type` in (...), `tabComment`.`reference_doctype` in (...)),
sorted: stock builds them from a set (frappe:frappe/desk/doctype/tag_link/tag_link.py:41,
frappe:frappe/core/doctype/comment/comment.py:174). And the `/private/files/<name>` of a
data-URI image (a random name, frappe:frappe/core/doctype/file/utils.py:278-283).
"""

import os as _os
import re as _re
import sys as _sys

_HERE = _os.path.dirname(_os.path.abspath(__file__))
_sys.path.insert(0, _HERE)
import desk5a_corpus as _5a  # noqa: E402
import desk5b_qa_cases as _qa  # noqa: E402

SCRATCH = _5a.SCRATCH
LOCK_WAIT = _5a.LOCK_WAIT
DUPLICATE = _5a.DUPLICATE

_IN_LIST = _re.compile(
	r"((?:`tabTag Link`\.`document_type`|`tabComment`\.`reference_doctype`) in \()((?:'(?:[^'\\]|\\.)*'(?:, )?)+)\)"
)


def normalise(text):
	"""desk5a_corpus.normalise, the two set-built IN lists sorted, data-URI file names and the new
	ToDo's hash name in MandatoryError."""
	text = _5a.normalise(text)

	def items(m):
		found = _re.findall(r"'(?:[^'\\]|\\.)*'", m.group(2))
		return m.group(1) + ", ".join(sorted(found)) + ")"

	text = _IN_LIST.sub(items, text)
	# wipe5b's (harness) deletes: names sorted by value on each site, so their hash placeholders
	# come in that site's order.
	text = _re.sub(
		r"(delete from `tab[^`]+` where name in \()((?:'<hash-\d+>',?)+)\)",
		lambda m: m.group(1) + ",".join(sorted(m.group(2).split(","), key=lambda h: int(h[7:-2]))) + ")",
		text,
	)
	# MandatoryError's message names the new (random, hash-named) ToDo: "[ToDo, <hash>]"
	# (frappe:frappe/model/document.py:1491).
	text = _re.sub(r"\[ToDo, [0-9a-v]{10}\]", "[ToDo, <hash>]", text)
	# ... the delete feed's subject, "ToDo <hash>" (frappe:frappe/model/delete_doc.py:611), and a
	# new Comment's repr in a case value ("<Comment: doctype=Comment <hash>>").
	text = _re.sub(r"'ToDo [0-9a-v]{10}'", "'ToDo <hash>'", text)
	text = _re.sub(r"<Comment: doctype=Comment [0-9a-v]{10}>", "<Comment: doctype=Comment <hash>>", text)
	return _re.sub(r"/private/files/[^\"'\\<>?]+", "/private/files/<file>", text)


keep = _5a.keep

with open(_os.path.join(_HERE, "desk5b_qa_prelude.py")) as _f:
	_QA_PRELUDE = _f.read()

PRELUDE = _5a.PRELUDE + '''

def forget(key):
	"""tools/db_diff_worker.py's forget: a shared client-cache key."""
	if getattr(frappe, "client_cache", None) is not None:
		frappe.client_cache.delete_value(key)
	else:
		frappe._core.cache_delete_shared(key)


def rq_workers_on(queue):
	"""The rq workers registered in redis_queue that listen on this bench's `queue`."""
	import redis
	c = redis.Redis.from_url(frappe.conf.redis_queue)
	name = f"{frappe.get_conf().get('bench_id')}:{queue}"
	out = []
	for w in c.smembers("rq:workers"):
		qs = (c.hget(w, "queues") or b"").decode()
		if name in qs.split(","):
			out.append(w.decode())
	return out

''' + _QA_PRELUDE + '''

_cold5b_qa = cold5b


def cold5b():
	_cold5b_qa()
	rraw().unlink(f"{frappe.conf.db_name}|doctype_modules", f"{frappe.conf.db_name}|user_groups")
	frappe.local.cache.clear()


_trail5b_qa = trail5b


def trail5b():
	t = _trail5b_qa()
	s = lambda sql: frappe.db.sql(sql, pluck=True)
	t["user_group"] = s("select name from `tabUser Group` where name like 'q5b%'")
	t["event_holder"] = s("select name from `tabM5 Event Holder` where name like 'q5b%'")
	return t


_wipe5b_qa = wipe5b


def wipe5b():
	frappe.db.sql("delete from `tabUser Group Member` where parent like 'q5b%'")
	frappe.db.sql("delete from `tabUser Group` where name like 'q5b%'")
	frappe.db.sql("delete from `tabEvent Notifications` where parent like 'q5b%'")
	frappe.db.sql("delete from `tabM5 Event Holder` where name like 'q5b%'")
	_wipe5b_qa()
'''

WARM = _5a.WARM + '''
for _dt in ("M5 Assign Doc", "M5 Assign Single", "M5 Plain Doc", "M5 NoCols", "M5 Event Holder", "Event Notifications",
		"ToDo", "Comment", "Tag", "Tag Link", "Notification Log", "Notification Type", "DocShare", "Document Follow",
		"Version", "Deleted Document", "File", "User Group", "User Group Member", "Email Account", "Email Queue",
		"Communication Link", "Assignment Rule"):
	frappe.get_meta(_dt)
'''

SETUP = dict(_qa.SETUP)
FORGET = {}
COLD_WARM = set(_qa.COLD_WARM)
ALL_STATEMENTS = set(_qa.ALL_STATEMENTS)
LIFECYCLE_QA = set(_qa.LIFECYCLE_QA)

# ---- the builder's cases: every route as the HTTP handler calls it, with string arguments -----
AT = "frappe.desk.form.assign_to."
B5B = [
	("b5b route assign_to.add strings",
	 f'[route("{AT}add", {{"doctype": AD, "name": "q5b-a1", "assign_to": json.dumps([CLERK, OTHER]), "description": "b5b r", "priority": "High", "date": "2026-12-31"}}),'
	 ' drows("q5b-a1")["todo"], drows("q5b-a1")["share"]]', "run"),
	("b5b route assign_to.add C2 hidden",
	 f'[route("{AT}add", {{"doctype": AD, "name": "q5b-a1", "assign_to": json.dumps([OTHER])}}, user=CLERK2), drows("q5b-a1")["todo"]]', "run"),
	("b5b route assign_to.add_multiple strings",
	 f'[route("{AT}add_multiple", {{"doctype": AD, "name": json.dumps(["q5b-a1", "q5b-a3"]), "assign_to": json.dumps([CLERK]), "bulk_assign": "true"}}),'
	 ' drows("q5b-a1")["todo"], drows("q5b-a3")["todo"]]', "run"),
	("b5b route assign_to.remove and close strings",
	 'from frappe.desk.form.assign_to import _add\n_add({"assign_to": [CLERK, FOLLOW], "doctype": AD, "name": "q5b-a1"}); frappe.local.message_log = []\n'
	 f'[route("{AT}remove", {{"doctype": AD, "name": "q5b-a1", "assign_to": CLERK}}), route("{AT}close", {{"doctype": AD, "name": "q5b-a1", "assign_to": FOLLOW}}, user=FOLLOW),'
	 f' route("{AT}close", {{"doctype": AD, "name": "q5b-a1", "assign_to": FOLLOW}}, user=CLERK), drows("q5b-a1")["todo"]]', "run"),
	("b5b route assign_to.remove_multiple strings",
	 'from frappe.desk.form.assign_to import _add\n_add({"assign_to": [CLERK], "doctype": AD, "name": "q5b-a3"})\n'
	 f'[route("{AT}remove_multiple", {{"doctype": AD, "names": json.dumps(["q5b-a3"]), "ignore_permissions": "1"}}, user=CLERK),'
	 f' route("{AT}remove_multiple", {{"doctype": AD, "names": ["q5b-a3"]}}), drows("q5b-a3")["todo"]]', "run"),
	("b5b route add_comment strings",
	 '[route("frappe.desk.form.utils.add_comment", {"reference_doctype": AD, "reference_name": "q5b-a1", "content": "<p>b5b</p>", "comment_email": "x", "comment_by": "y"}, user=CLERK),'
	 ' route("frappe.desk.form.utils.add_comment", {"reference_doctype": AD, "reference_name": "q5b-a1", "content": "b5b"}),'
	 ' route("frappe.desk.form.utils.add_comment", {"reference_doctype": AD, "reference_name": 5, "content": "b5b", "comment_email": "x", "comment_by": "y"}),'
	 ' drows("q5b-a1")["comment"]]', "run"),
	("b5b route update_comment strings",
	 'from frappe.desk.form.utils import add_comment\nc = as_user(CLERK, lambda: add_comment(AD, "q5b-a1", "b5b o", "", ""))\n'
	 '[route("frappe.desk.form.utils.update_comment", {"name": c.name, "content": "<p>b5b e</p>"}, user=CLERK),'
	 ' route("frappe.desk.form.utils.update_comment", {"name": c.name, "content": 5}, user=CLERK), drows("q5b-a1")["comment"]]', "run"),
	("b5b route toggle_like strings",
	 '[route("frappe.desk.like.toggle_like", {"doctype": AD, "name": "q5b-a1", "add": "Yes"}, user=CLERK), drows("q5b-a1")["ref"],'
	 ' route("frappe.desk.like.toggle_like", {"doctype": AD, "name": "q5b-a1", "add": "No"}, user=CLERK), drows("q5b-a1")["ref"],'
	 ' route("frappe.desk.like.toggle_like", {"doctype": AD, "name": "q5b-a1", "add": 1}, user=CLERK)]', "run"),
	("b5b route get_tagged_docs strings",
	 'from frappe.desk.doctype.tag.tag import add_tag\nadd_tag("q5b-t1", AD, "q5b-a1")\n'
	 '[route("frappe.desk.doctype.tag.tag.get_tagged_docs", {"doctype": AD, "tag": "%q5b-t1%"}, user=CLERK),'
	 ' route("frappe.desk.doctype.tag.tag.get_tagged_docs", {"doctype": AD, "tag": 5}),'
	 ' route("frappe.desk.doctype.tag.tag.add_tag", {"tag": "q5b-t2", "dt": AD, "dn": "q5b-a1"})]', "run"),
	("b5b get and get_owners",
	 'from frappe.desk.form.assign_to import _add, get\nfrom frappe.desk.doctype.todo.todo import ToDo\n'
	 '_add({"assign_to": [CLERK, FOLLOW], "doctype": AD, "name": "q5b-a1"})\n'
	 '[[x.owner for x in get({"doctype": AD, "name": "q5b-a1"})], sorted(ToDo.get_owners({"reference_name": "q5b-a1"}))]', "run"),
	("b5b notify_assignment missing user",
	 'from frappe.desk.form.assign_to import notify_assignment\n'
	 '[out(lambda: notify_assignment("Administrator", "nobody@example.com", AD, "q5b-a1", action="ASSIGN")), notify_assignment("", CLERK, AD, "q5b-a1")]', "run"),
	# The ToDo save's field sanitising (frappe:frappe/model/document.py:3441-3484: sanitize_html of
	# a value with a tag; escape_unfinished_tags of a Text Editor value with none) and its
	# global_search_queue push (frappe:frappe/utils/global_search.py:244-289, 358-370, 444-451):
	# the pushed values read back from Redis, the new document's name replaced, then removed.
	("b5b todo sanitise and global search queue",
	 'import json as _j\nr = rraw(); key = f"{frappe.conf.db_name}|global_search_queue"; n0 = r.llen(key)\n'
	 'a = frappe.get_doc({"doctype": "ToDo", "allocated_to": CLERK, "description": "<p>q5b &amp; <b>gs</b></p><script>x()</script><img src=x onerror=y>",'
	 ' "reference_type": AD, "reference_name": "q5b-a1"}).insert()\n'
	 'b = frappe.get_doc({"doctype": "ToDo", "allocated_to": CLERK, "description": "q5b a <b and 1 < 2", "reference_type": AD, "reference_name": "q5b-a1"}).insert()\n'
	 'pushed = [x.decode() for x in r.lrange(key, 0, r.llen(key) - n0 - 1)]\n'
	 'for x in pushed:\n  r.lrem(key, 1, x)\n'
	 'vals = [_j.loads(x) for x in pushed]\n'
	 'for v in vals:\n  v["name"] = {a.name: "<a>", b.name: "<b>"}.get(v["name"], v["name"])\n'
	 '[frappe.db.get_value("ToDo", a.name, "description"), frappe.db.get_value("ToDo", b.name, "description"), vals]', "run"),
	("b5b tag remove_tag and add_tags",
	 'from frappe.desk.doctype.tag.tag import add_tag, add_tags, remove_tag\nadd_tags(json.dumps(["q5b-t1", "q5b-t2"]), AD, json.dumps(["q5b-a1", "q5b-a3"]))\n'
	 'remove_tag("Q5B-T1", AD, "q5b-a1")\n[drows("q5b-a1")["ref"], drows("q5b-a1")["tag_link"], drows("q5b-a3")["tag_link"]]', "run"),
]
SETUP["b5b route assign_to.add strings"] = "cold5b()"
# Group D (run last) leaves M5 NoCols with `_assign` and `_user_tags` again: the cases that need the
# columns missing drop them first (committed DDL, before the case's window).
_NOCOLS = "[frappe.db.sql_ddl(f'alter table `tabM5 NoCols` drop column if exists {c}') for c in ('_assign', '_user_tags', '_liked_by', '_comments')]"
for _label in ("qa5b like missing column", "qa5b add_comment route ref and nocols", "b5b route toggle_like strings"):
	SETUP[_label] = _NOCOLS
LIFECYCLE_QA |= {k for k, *_ in B5B} - {"b5b notify_assignment missing user"}
ALL_STATEMENTS |= {"b5b notify_assignment missing user"}

# Group C: every SETUP asserts a clean trail and no worker on `default` (QA 1.17).
for _label, *_ in _qa.COMMITTED:
	SETUP[_label] = 'assert_clean5b(); assert not rq_workers_on("default")'
LIFECYCLE_QA |= {k for k, *_ in _qa.COMMITTED}
# QA's first block leaves "qa5b patched enqueue seen by assign_to" out of LIFECYCLE_QA, but it
# writes a ToDo (_add): QA's own rule for writing cases (LIFECYCLE) applies to it.
LIFECYCLE_QA |= {"qa5b patched enqueue seen by assign_to"}

_DDL = {"qa5b todo missing _assign column", "qa5b tag missing _user_tags column"}
_GROUPS = (_qa.IDENTITY, _qa.ADD, _qa.ADD_PUBLIC, _qa.ADD_MULTIPLE, _qa.SET_STATUS, _qa.CLOSE_CLEAR, _qa.REMOVE_MULTIPLE,
	_qa.ENQUEUE, _qa.MAKE_LOGS, _qa.PERMS, _qa.MENTIONS, _qa.TAGS, _qa.COMMENTS, _qa.LIKES, _qa.EVENT_NOTIF, _qa.PREREQ, B5B)
_cases = [c for g in _GROUPS for c in g if c[0] not in _DDL]
_cases += list(_qa.COMMITTED)
_cases += [c for c in _qa.PREREQ if c[0] in _DDL]
_COLD = _re.compile(r"(;\s*)?cold5b\(\)(;\s*)?")

CASES = []
for _label, _code, _mode in _cases:
	CASES.append((_label, _code, _mode))
	if _label in COLD_WARM:
		warm = f"{_label} [warm]"
		CASES.append((warm, _code, _mode))
		rest = _COLD.sub(lambda m: "; " if m.group(1) and m.group(2) else "", SETUP.get(_label, "")).strip("; ")
		if rest:
			SETUP[warm] = rest
		if _label in ALL_STATEMENTS:
			ALL_STATEMENTS.add(warm)
		if _label in LIFECYCLE_QA:
			LIFECYCLE_QA.add(warm)
assert len({c[0] for c in CASES}) == len(CASES), "duplicate label"

BEFORE_CASE = _5a.BEFORE_CASE + (
	"; [frappe.flags.pop(k, None) for k in ('qa5b_calls', 'mute_emails', 'has_dataurl', 'in_install')]"
	"; frappe.local.fullnames = {}"
	"; frappe.local.pop('_realtime_log', None) if hasattr(frappe.local, 'pop') else None"
)

LIFECYCLE = LIFECYCLE_QA - ALL_STATEMENTS
