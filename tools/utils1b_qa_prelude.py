# QA's batch 1b harness helpers (internal/qa1b-cases.md section 0.3 in Rbench), verbatim but for the lines marked
# "Changed:"; exec'd as part of tools/utils1b_corpus.py's PRELUDE, after desk5b's helpers.
# PRELUDE_1B: exec'd after desk5b's prelude
from unittest.mock import patch as patch_

import frappe.utils.background_jobs as bj_
import frappe.utils.nestedset as ns_
import frappe.utils.password as pw_
import frappe.utils.scheduler as sch_
import frappe.utils.user as uu_

TREE, OWN, PF, TREEUSER = "M5 Tree", "M5 Tree Own", "parent_m5_tree", "m5-tree@example.com"
QA1B_PWD = "qa1b-Test-1"  # a test value, only ever stored for fixture users inside a case


def must(cond, what):
	"""The case reached the code it names. The AssertionError is a built-in exception raised in test code, so
	the harness reports a broken case on that side, caught or not (db_diff_worker.TestFaults)."""
	assert cond, what
	return True


def tree(dt=TREE):
	"""The whole state of a tree: [name, lft, rgt, old_parent, parent] by lft."""
	pf = PF if dt == TREE else "reports_to"
	return [list(r) for r in frappe.db.sql(f"select name, lft, rgt, old_parent, `{pf}` from `tab{dt}` order by lft, name")]


def sound(rows):
	"""True when lft and rgt are 1..2n and describe exactly the tree the parent column gives."""
	if sorted(x for r in rows for x in r[1:3]) != list(range(1, 2 * len(rows) + 1)):
		return False
	for name, lft, rgt, _old, parent in rows:
		up = [r for r in rows if r[1] < lft and r[2] > rgt]
		if lft >= rgt or (max(up, key=lambda r: r[1])[0] if up else None) != (parent or None):
			return False
	return True


def rawnode(name, parent, dt=TREE, **kw):
	"""A node as SQL leaves it: lft and rgt 0 unless given, no controller run."""
	pf = PF if dt == TREE else "reports_to"
	row = {"name": name, "title": name, pf: parent, "is_group": 0, "lft": 0, "rgt": 0, "creation": "2026-12-20 02:00:00",
		"modified": "2026-12-20 02:00:00", "owner": "Administrator", "modified_by": "Administrator", "docstatus": 0, **kw}
	cols = ", ".join(f"`{k}`" for k in row)
	frappe.db.sql(f"insert into `tab{dt}` ({cols}) values ({', '.join(['%s'] * len(row))})", tuple(row.values()))


def new(name, parent=None, dt=TREE, **kw):
	return frappe.get_doc({"doctype": dt, "title": name, (PF if dt == TREE else "reports_to"): parent, **kw})


def plant(*dts):
	"""One foreign entry in each doctype's document cache. RFrappe never reads these keys but must delete them
	wherever stock does (decision 0005 item 3). The value is never unpickled."""
	for dt in dts:
		rraw().set(f"{frappe.conf.db_name}|document_cache::{dt}::qa1b-plant", b"x")


def planted(*dts):
	return [bool(rraw().exists(f"{frappe.conf.db_name}|document_cache::{dt}::qa1b-plant")) for dt in dts]


def unplant(*dts):
	for dt in dts:
		rraw().unlink(f"{frappe.conf.db_name}|document_cache::{dt}::qa1b-plant")


def forget_user(*users):
	"""What a rolled-back User or User Permission change leaves in Redis and in the process."""
	db, r = frappe.conf.db_name, rraw()
	for u in users:
		for h in ("roles", "user_permissions", "user_perm_can_read", "bootinfo"):
			r.hdel(f"{db}|{h}", u)
		r.unlink(f"{db}|document_cache::User::{u}")
	frappe.local.user_perms = None
	frappe.local.cache.clear()
	# Changed: RFrappe keeps the rows and documents it read for the rest of the request here, not in local.cache
	# (docs/catalog/batch-4a-deviations.txt 8). Stock has none of these.
	for held in ("rfrappe_doc_rows", "rfrappe_document_cache", "rfrappe_client_document_cache"):
		kept = getattr(frappe.local, held, None) or {}
		for key in [k for k in kept if any(u in str(k) for u in users)]:
			del kept[key]
	if getattr(frappe.local, "request_cache", None) is not None:
		frappe.local.request_cache.clear()


def with_conf(values, fn):
	"""Site config keys for one case, in this process only, then put back."""
	conf, gone = frappe.local.conf, object()
	old = {k: conf.get(k, gone) for k in values}
	conf.update(values)
	try:
		return out(fn)
	finally:
		for k, v in old.items():
			if v is gone:
				conf.pop(k, None)
			else:
				conf[k] = v


def mkuser(email, first=None, last=None, roles=(), n=1, **kw):
	"""A User by SQL, rolled back with the case. Never read it through get_cached_doc: that copy would outlive it."""
	ts = f"2026-12-20 02:00:{n:02d}"
	row = {"name": email, "email": email, "first_name": first, "last_name": last,
		"full_name": " ".join(x for x in (first, last) if x) or None, "enabled": 1, "user_type": "System User", "docstatus": 0,
		"creation": ts, "modified": ts, "owner": "Administrator", "modified_by": "Administrator", **kw}
	cols = ", ".join(f"`{k}`" for k in row)
	frappe.db.sql(f"insert into tabUser ({cols}) values ({', '.join(['%s'] * len(row))})", tuple(row.values()))
	for i, role in enumerate(roles, 1):
		hasrole(f"qa1b-{n}-{i}", email, role, idx=i)


def hasrole(name, parent, role, parenttype="User", idx=1):
	frappe.db.sql("insert into `tabHas Role` (name, parent, parenttype, parentfield, role, idx, docstatus)"
		" values (%s, %s, %s, 'roles', %s, %s, 0)", (name, parent, parenttype, role, idx))


def pwrow(dt, name, field="password"):
	"""The shape of one __Auth row, never its contents: [encrypted, kind, detail]."""
	r = frappe.db.sql("select encrypted, password from __Auth where doctype=%s and name=%s and fieldname=%s", (dt, name, field))
	if not r:
		return None
	enc, p = r[0]
	if p.startswith("$"):
		parts = p.split("$")
		return [enc, parts[1], parts[2], [len(x) for x in parts[3:]]]
	return [enc, "fernet" if p.startswith("gAAAA") else "other", len(p)]


def pbkdf2(pwd, rounds=1000, salt=b"qa1b-fixed-salt!"):
	"""A passlib pbkdf2_sha256 hash with a fixed salt, built without passlib."""
	import base64
	import hashlib
	b = lambda x: base64.b64encode(x).decode().rstrip("=").replace("+", ".")
	return f"$pbkdf2-sha256${rounds}${b(salt)}${b(hashlib.pbkdf2_hmac('sha256', pwd.encode(), salt, rounds))}"


def rawauth(name, value, encrypted=0, dt="User", field="password"):
	frappe.db.sql("insert into __Auth (doctype, name, fieldname, password, encrypted) values (%s, %s, %s, %s, %s)",
		(dt, name, field, value, encrypted))


def rqc():
	import redis
	return redis.Redis.from_url(frappe.conf.redis_queue)


def drop_q(ids):
	"""Remove jobs from every queue of this bench (desk5b's drop_jobs knows only `default`)."""
	c = rqc()
	for j in ids:
		for q in ("short", "default", "long"):
			c.lrem(f"rq:queue:{frappe.get_conf().get('bench_id')}:{q}", 0, j)
		c.delete(f"rq:job:{j}")


def with_jobs(fn, *jobs):
	"""Push each job (arguments of frappe.enqueue) now, run fn(ids), then remove them. No worker may be listening."""
	ids = []
	for q in ("short", "default", "long"):
		must(not rq_workers_on(q), f"a worker is listening on {q}")
		must(not [j for j in queue_ids(q) if j.startswith(frappe.local.site + "||")], f"jobs of this site are already queued on {q}")
	try:
		for j in jobs:
			ids.append(frappe.enqueue(**{"method": "frappe.ping", "queue": "short", **j}).id)
		return out(lambda: fn(ids))
	finally:
		drop_q(ids)

# PRELUDE_1B continued: exec'd after the first part
import datetime

import frappe.utils.caching as ca_
import frappe.utils.dashboard as dash_
import frappe.utils.formatters as fmt_
import frappe.utils.global_search as gs_
import frappe.utils.goal as goal_
import frappe.utils.make_random as rand_
import frappe.utils.modules as mods_
import frappe.utils.redis_wrapper as rw_
import frappe.utils.telemetry as tele_
import frappe.utils.xlsxutils as x_

GOAL, ENTRY = "M5 Goal", "M5 Goal Entry"
GRAPH = "frappe.utils.goal.get_monthly_goal_graph_data"


def rkeys(prefix):
	"""This site's Redis keys starting with prefix, without the database name."""
	db = frappe.conf.db_name + "|"
	return sorted(k.decode()[len(db):] for k in rraw().keys(f"{db}{prefix}*"))


def rttl(prefix):
	"""Seconds to live of those keys: -1 is no expiry. Rounded up to 10 so the clock does not show."""
	r, db = rraw(), frappe.conf.db_name + "|"
	return [t if t < 0 else -(-t // 10) * 10 for t in (r.ttl(db + k) for k in rkeys(prefix))]


def wipe_keys(value=None):
	"""Remove every qa1b key a case made, on all three key forms, and return value."""
	r, db = rraw(), frappe.conf.db_name + "|"
	for pat in (f"{db}qa1b*", f"{db}user:*:qa1b*", "qa1b*"):
		for k in r.keys(pat):
			r.unlink(k)
	frappe.local.cache.clear()
	return value


def counted(result=None, name="fn", **opts):
	"""A redis_cache function and the list of its real calls. Module and qualname make the key, so they are fixed."""
	calls = []

	def f(*a, **k):
		calls.append([list(a), sorted(k.items())])
		return result(*a, **k) if callable(result) else result

	f.__module__, f.__qualname__ = "qa1b", name
	return (ca_.redis_cache(**opts)(f) if opts else ca_.redis_cache(f)), calls


def fresh():
	"""Forget what this process remembers, as the next request would."""
	frappe.local.cache.clear()


def cells(data):
	"""What a reader sees in a workbook: title, cells (value, type, number format, bold, alignment, indent, link), widths."""
	import io

	import openpyxl
	wb = openpyxl.load_workbook(io.BytesIO(data))
	return [[ws.title, [[[c.value, c.data_type, c.number_format, bool(c.font.b), c.alignment.horizontal, c.alignment.indent,
		c.hyperlink.target if c.hyperlink else None] for c in r] for r in ws.iter_rows()],
		{k: d.width for k, d in sorted(ws.column_dimensions.items())}] for ws in wb.worksheets]


def biff(rows):
	"""A minimal .xls (BIFF2) file: xlwt is not installed on the bench."""
	import struct
	rec = lambda op, d: struct.pack("<HH", op, len(d)) + d
	res = rec(0x0009, struct.pack("<HH", 2, 0x10))
	for i, row in enumerate(rows):
		for j, v in enumerate(row):
			if v is None:
				continue
			head = struct.pack("<HH", i, j) + b"\0\0\0"
			res += rec(0x0004, head + bytes([len(v)]) + v.encode("latin1")) if isinstance(v, str) else rec(0x0003, head + struct.pack("<d", v))
	return res + rec(0x000A, b"")
