"""The corpus of tools/db-diff for BOT-03 batch 1b (the data-and-jobs half of the rest of
`frappe.utils`): `tools/db-diff --corpus utils1b_corpus`.

Same format and rules as tools/desk5b_corpus.py, whose PRELUDE, normalise and BEFORE_CASE this one
extends. The cases are QA's independent list (internal/qa1b-cases.md in Rbench, labels `qa1b `, copied
verbatim into tools/utils1b_qa_cases.py) with the builder's own (labels `b1b `). QA's harness drafts
(its section 0.3) are the PRELUDE's second part (tools/utils1b_qa_prelude.py), and `normalise` and
BEFORE_CASE add QA's own additions (its sections 0.3 and 0.4). Every case names in its result what shows that it
reached the code under test (a returned value only that code gives, a row, a key, a job), and
leaves nothing behind: rows are rolled back, Redis keys and jobs are deleted in the case's own
`finally` (`conf1b`, `jobs1b`, `keys1b`).
COLD_WARM: as in desk5a, the case runs cold (its SETUP's `cold1b()`), then warm (`... [warm]`, the
SETUP without `cold1b()`).
"""

import os as _os
import re as _re
import sys as _sys

_HERE = _os.path.dirname(_os.path.abspath(__file__))
_sys.path.insert(0, _HERE)
import desk5b_corpus as _5b  # noqa: E402
import utils1b_qa_cases as _qa  # noqa: E402

SCRATCH = _5b.SCRATCH
LOCK_WAIT = _5b.LOCK_WAIT
DUPLICATE = _5b.DUPLICATE


def normalise(text):
	"""desk5b_corpus.normalise, a new password hash's random salt (the scheme, the rounds and both
	lengths still compare), a Fernet token's random bytes (its length still compares) and the uuid
	of a job made without an id (QA's section 0.4)."""
	text = _5b.normalise(text)
	text = _re.sub(r"\$pbkdf2-sha256\$29000\$[./A-Za-z0-9]{22}\$[./A-Za-z0-9]{43}", "<pbkdf2:29000>", text)
	# This site's database name inside a Redis key given back as bytes (db-diff writes bytes as hex).
	text = _re.sub(r"71615f6d35(?:61|62)7c", "<db>7c", text)
	text = _re.sub(r"gAAAA[A-Za-z0-9_-]{60,}={0,2}", lambda m: f"<fernet:{len(m.group())}>", text)
	# User Social Login's `userid`, random at each site's install.
	text = _re.sub(r"(`userid`\s*=\s*)'[0-9a-f]{39}'", r"\1'<userid>'", text)
	return _re.sub(r"\|\|[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}", "||<uuid>", text)


keep = _5b.keep

with open(_os.path.join(_HERE, "utils1b_qa_prelude.py"), encoding="utf-8") as _f:
	_QA_PRELUDE = _f.read()

PRELUDE = _5b.PRELUDE + "\n" + _QA_PRELUDE + '''
import contextlib as _ctx
import os as _os1b
from unittest.mock import patch

SITE = frappe.local.site


def anon(v):
	"""v with this side's site name, database name and bench id replaced: the two sides run on two
	sites of one bench."""
	if isinstance(v, str):
		return v.replace(SITE, "<site>").replace(frappe.conf.db_name, "<db>")
	if isinstance(v, bytes):
		return v.replace(SITE.encode(), b"<site>").replace(frappe.conf.db_name.encode(), b"<db>")
	if type(v) in (list, tuple, set):
		return type(v)(anon(x) for x in v)
	if type(v) in (dict, frappe._dict):
		return type(v)({anon(k): anon(x) for k, x in v.items()})
	return v


def said(fn, terminal=True):
	"""out(fn) (its result or error, and what it printed), without the site's name.
	scheduler.cprint prints only when os.get_terminal_size() answers, so `terminal` makes it
	answer; without it the harness has none."""
	answer = patch.object(_os1b, "get_terminal_size", lambda *a: _os1b.terminal_size((80, 24))) if terminal else _ctx.nullcontext()
	with answer:
		return anon(out(fn))


def conf1b(values, fn):
	"""fn with these keys in frappe.local.conf, put back after."""
	conf = frappe.local.conf
	old = {k: conf[k] for k in values if k in conf}
	conf.update(values)
	try:
		return fn()
	finally:
		for k in values:
			conf.pop(k, None)
		conf.update(old)


def rq_conn():
	import redis
	return redis.Redis.from_url(frappe.conf.redis_queue)


def own_jobs():
	"""The ids of this site's jobs in RQ, whatever their state."""
	return sorted(k.decode()[len("rq:job:"):] for k in rq_conn().keys(f"rq:job:{SITE}||*") if b":results:" not in k)


def drop1b(before=()):
	"""Delete this site's jobs that are not in `before` (queue, registries and job hash)."""
	from rq.job import Job
	from rq.exceptions import NoSuchJobError
	c = rq_conn()
	for jid in own_jobs():
		if jid not in before:
			with _ctx.suppress(NoSuchJobError):
				Job.fetch(jid, connection=c).delete()


def jobs1b(fn):
	"""fn, then every job it left on this site deleted."""
	before = own_jobs()
	try:
		return fn()
	finally:
		drop1b(before)


def jv(job):
	"""A job as RQ stored it, for comparing: no random id, no times."""
	if job is None:
		return None
	kw = dict(job.kwargs)
	jid = job.id.split("||", 1)
	return anon([type(job).__module__, job.func_name, job.origin.split(":")[-1], jid[0], jid[1] if len(jid[1]) != 36 else "<uuid>",
		str(job.get_status(refresh=False)), job.timeout, job.result_ttl, job.failure_ttl, job._failure_callback_name,
		sorted((k, repr(v)) for k, v in kw.items())])


def set_status(job_id, status):
	"""Put this site's job in an RQ state, as a worker would."""
	from rq.job import Job
	job = Job.fetch(f"{SITE}||{job_id}", connection=rq_conn())
	job.set_status(status)
	return job


def warm1b(*doctypes):
	"""These DocTypes' meta and controller, loaded."""
	for dt in doctypes:
		frappe.get_doc({"doctype": dt})


def warm1b_meta(*doctypes):
	for dt in doctypes:
		frappe.get_meta(dt)


def warm_users1b(*users):
	"""The User rows a permission check reads."""
	for u in users or ("Administrator", CLERK, TREEUSER, OTHER, "Guest"):
		frappe.get_cached_value("User", u, "user_type")
	frappe.get_system_settings("time_zone")


METAS1B = ("System Health Report", "System Settings", "MCP Access Role", "User", "Has Role", "Role", "Role Profile", "Block Module", "User Email",
	"Translation", "Notification Settings", "Notification Subscribed Document", "Notification Type Preference", "DefaultValue", "User Social Login", "User Role Profile", "User Session Display", "User Permission", "Permission Type", "Server Script", "DocShare", "DocType", "DocPerm",
	"DocField", "Custom DocPerm", "Property Setter", "Has Domain", "Domain Settings", "Module Def", "Currency", "Language", "File", "Comment", "Version", "Page", "Report",
	"Dashboard Chart", "Dashboard Chart Field", "Global Search DocType", "M5 Search Doc", "M5 Owner Doc", "M5 Perm Doc", "M5 Perm Item", "M5 Perm Ref",
	"M5 Flow Sub", "M5 Sub Link", "M5 Flow Doc", "M5 Order", "M5 Tree Item", "M5 Tree", "M5 Tree Own", "M5 Goal", "M5 Goal Entry")


def steady1b():
	"""Run before every case, so it starts from the same caches on both sides whatever ran before it (a
	rename clears them all): each side fills these with statements of its own (batch-4a-deviations.txt 8 and
	10, batch-5b-deviations.txt 10 and 11). A cold case empties them again in its SETUP."""
	from frappe.locale import get_number_format
	for dt in METAS1B:
		m = frappe.get_meta(dt)
		if not (m.issingle or m.get("is_virtual")):
			frappe.db.get_table_columns(dt)
	frappe.get_list("M5 Goal", limit=1)
	frappe.has_permission("M5 Goal")
	frappe.get_system_settings("time_zone")
	get_number_format()
	frappe.db.get_default("currency")
	frappe.db.get_default("currency", "Administrator")
	frappe.db.get_default("currency", "__global")
	frappe.is_table("M5 Goal")
	warm_users1b()


def fill1b():
	"""Entries of two users under every key clear_user_cache deletes, written as stock writes them."""
	from frappe.cache_manager import user_cache_keys
	for u in (TREEUSER, CLERK):
		for h in (*user_cache_keys, "notification_count:ToDo", "notification_count:M5 Order"):
			frappe.cache.hset(h, u, 1)
		frappe.cache.set_value("qa1b", 1, user=u)
		frappe.cache.set_value(f"defaults::{u}", 1)
	for k in ("__default", "__global"):
		frappe.cache.set_value(f"defaults::{k}", 1)


def kept1b():
	"""Which of fill1b's entries Redis still has."""
	from frappe.cache_manager import user_cache_keys
	db, r, have = frappe.conf.db_name, rraw(), {}
	for u in (TREEUSER, CLERK):
		for h in (*user_cache_keys, "notification_count:ToDo", "notification_count:M5 Order"):
			have[h, u] = bool(r.hexists(f"{db}|{h}", u))
		have["user:qa1b", u] = bool(r.exists(f"{db}|user:{u}:qa1b"))
		have["defaults::", u] = bool(r.exists(f"{db}|defaults::{u}"))
	return have


def drop_keys1b():
	"""No entry of fill1b's users: a stray `1` would be read as roles or permissions later."""
	from frappe.cache_manager import user_cache_keys
	db, r = frappe.conf.db_name, rraw()
	for u in (TREEUSER, CLERK):
		for h in (*user_cache_keys, "notification_count:ToDo", "notification_count:M5 Order"):
			r.hdel(f"{db}|{h}", u)
		r.unlink(f"{db}|user:{u}:qa1b", f"{db}|defaults::{u}")
	r.unlink(f"{db}|defaults::__default", f"{db}|defaults::__global")
	frappe.local.cache.clear()


def filled1b(fn):
	"""fn between fill1b and drop_keys1b, whatever happens."""
	drop_keys1b()
	fill1b()
	try:
		return fn()
	finally:
		drop_keys1b()


def cold1b():
	"""Really cold: 5b's keys and every process tier batch 1b reads."""
	cold5b()
	from frappe.utils import background_jobs
	background_jobs.get_queues_timeout.cache_clear()
	frappe.local.system_settings = None
	frappe.local.cache.clear()
'''

WARM = _5b.WARM + '''
for _dt in ("System Health Report", "User Permission", "M5 Order", "M5 Tree Item", "M5 Tree", "M5 Tree Own", "M5 Goal", "M5 Goal Entry"):
	frappe.get_meta(_dt)
	# stock reads a DocType's `module, custom, is_tree` once per process to import its controller
	# (frappe:frappe/model/document.py:112-132; batch-5b-deviations.txt 10)
	if _dt.startswith("M5"):
		frappe.get_doc({"doctype": _dt})
JOBS0 = own_jobs()  # the jobs of this site that were there before the first case
'''

SETUP = dict(_qa.SETUP)
FORGET = {}
COLD_WARM = set(_qa.COLD_WARM)
ALL_STATEMENTS = set(_qa.ALL_STATEMENTS)
LIFECYCLE_QA = set(_qa.LIFECYCLE_QA)

# ---- frappe.utils.scheduler ---------------------------------------------------------------------
_S = "from frappe.utils.scheduler import is_scheduler_inactive as inactive, is_scheduler_disabled as disabled\n"
SCHEDULER = [
	("b1b is_scheduler_inactive follows System Settings",
	 _S + "[with_setting('enable_scheduler', v, lambda: said(inactive)) for v in ('1', '0', '', None)]", "run"),
	("b1b is_scheduler_inactive maintenance_mode first",
	 _S + "[with_setting('enable_scheduler', '1', lambda: conf1b(c, lambda: said(inactive))) for c in ("
	 "{'maintenance_mode': 1}, {'maintenance_mode': 0}, {'maintenance_mode': '0'}, {'pause_scheduler': 1}, {'pause_scheduler': ''},"
	 " {'disable_scheduler': 1}, {'disable_scheduler': 0}, {'maintenance_mode': 1, 'pause_scheduler': 1, 'disable_scheduler': 1},"
	 " {'pause_scheduler': 1, 'disable_scheduler': 1})]", "run"),
	("b1b is_scheduler_inactive verbose",
	 _S + "with_setting('enable_scheduler', '0', lambda: [said(lambda: inactive(False)), said(lambda: inactive(verbose=0)),"
	 " said(lambda: inactive(verbose='x')), said(inactive, terminal=False),"
	 " [conf1b(c, lambda: said(lambda: inactive(verbose=False))) for c in ({'maintenance_mode': 1}, {'pause_scheduler': 1}, {'disable_scheduler': 1})]])", "run"),
	("b1b is_scheduler_disabled",
	 _S + "[with_setting('enable_scheduler', v, lambda: [said(disabled), said(lambda: disabled(verbose=False)),"
	 " conf1b({'disable_scheduler': 1}, lambda: said(disabled))]) for v in ('1', '0')]", "run"),
	("b1b is_scheduler_inactive as clerk and Guest",
	 _S + "with_setting('enable_scheduler', '0', lambda: [as_user(u, lambda: said(inactive)) for u in ('Administrator', CLERK, CLERK2, 'Guest')])", "run"),
	("b1b is_scheduler_inactive calls the module's names",
	 "import frappe.utils.scheduler as m\ncalls = []\n"
	 "with patch.object(m, 'is_scheduler_disabled', lambda verbose=True: calls.append(verbose) or 'x'), patch.object(m, 'cprint', lambda *a: calls.append(anon(a))):\n"
	 "  r = [out(m.is_scheduler_inactive), out(lambda: m.is_scheduler_inactive(verbose=False)), conf1b({'maintenance_mode': 1}, lambda: out(m.is_scheduler_inactive))]\n"
	 "[r, calls]", "run"),
]
SETUP["b1b is_scheduler_inactive follows System Settings"] = "cold1b()"
COLD_WARM |= {"b1b is_scheduler_inactive follows System Settings"}
ALL_STATEMENTS |= {k for k, *_ in SCHEDULER}

# ---- frappe.utils.background_jobs ----------------------------------------------------------------
_J = "import frappe.utils.background_jobs as bj\n"
NO_WORKER = 'assert not rq_workers_on("default") and not rq_workers_on("short") and not rq_workers_on("long")'
JOBS = [
	("b1b is_job_enqueued per state",
	 _J + "def go():\n"
	 "  r = [bj.is_job_enqueued('b1b-state')]\n"
	 "  frappe.enqueue('frappe.utils.now', job_id='b1b-state')\n"
	 "  r.append(bj.is_job_enqueued('b1b-state'))\n"
	 "  for s in ('started', 'finished', 'failed', 'deferred', 'scheduled', 'stopped', 'canceled', 'queued'):\n"
	 "    set_status('b1b-state', s); r.append([s, bj.is_job_enqueued('b1b-state'), str(bj.get_job_status('b1b-state'))])\n"
	 "  drop1b(); r.append([bj.is_job_enqueued('b1b-state'), bj.get_job_status('b1b-state')])\n"
	 "  return r\njobs1b(go)", "run"),
	("b1b is_job_enqueued id forms",
	 _J + "def go():\n"
	 "  frappe.enqueue('frappe.utils.now', job_id='b1b:colon:id')\n"
	 "  return [bj.is_job_enqueued('b1b:colon:id'), bj.is_job_enqueued('b1b|colon|id'), bj.is_job_enqueued(f'{SITE}||b1b|colon|id'),"
	 " bj.is_job_enqueued(''), bj.is_job_enqueued(None), bj.is_job_enqueued(job_id='nope'), out(lambda: bj.is_job_enqueued(5)), out(lambda: bj.is_job_enqueued(['b1b']))]\njobs1b(go)", "run"),
	("b1b is_job_enqueued reads the current site only",
	 _J + "def go():\n"
	 "  frappe.enqueue('frappe.utils.now', job_id='b1b-site')\n"
	 "  mine = bj.is_job_enqueued('b1b-site')\n"
	 "  frappe.local.site = 'other.site'\n"
	 "  try:\n    other = bj.is_job_enqueued('b1b-site')\n"
	 "  finally:\n    frappe.local.site = SITE\n"
	 "  return [mine, other]\njobs1b(go)", "run"),
	("b1b is_job_enqueued calls the module's names",
	 _J + "from rq.job import JobStatus\n"
	 "r = []\nfor s in (JobStatus.QUEUED, JobStatus.STARTED, 'queued', 'started', JobStatus.FINISHED, None):\n"
	 "  with patch.object(bj, 'get_job_status', lambda j, s=s: s):\n    r.append(bj.is_job_enqueued('b1b'))\n"
	 "with patch.object(bj, 'get_job', lambda j: None):\n  r.append(bj.get_job_status('b1b'))\nr", "run"),
	("b1b create_job_id",
	 _J + "a, b = bj.create_job_id(), bj.create_job_id('')\n"
	 "[anon(a.split('||')[0]), len(a.split('||')[1]), a != b, anon(bj.create_job_id('x')), anon(bj.create_job_id('a:b:c')), anon(bj.create_job_id(job_id='a|b')),"
	 " out(lambda: bj.create_job_id(5)), anon(bj.create_job_id(0))[:8], out(lambda: anon(bj.create_job_id(b'x')))]", "run"),
	("b1b get_job",
	 _J + "def go():\n"
	 "  frappe.enqueue('frappe.utils.now', job_id='b1b-get', queue='long', timeout=77, event='e', x=1, y={'a': [1]})\n"
	 "  return [jv(bj.get_job('b1b-get')), bj.get_job('nope'), jv(bj.get_job(job_id='b1b-get'))]\njobs1b(go)", "run"),
	("b1b get_queue",
	 _J + "q = bj.get_queue('long'); s = bj.get_queue('short', is_async=False)\n"
	 "[type(q).__module__, type(q).__name__, q.name == frappe.get_conf().get('bench_id') + ':long', q.is_async, s.is_async, s.name.split(':')[1],"
	 " q.connection is bj.get_redis_conn(), type(q.connection).__name__, out(lambda: bj.get_queue('nope')), out(lambda: bj.get_queue('')), out(lambda: bj.get_queue(None)), mlog()]", "run"),
	("b1b get_queues_timeout",
	 _J + "a = bj.get_queues_timeout()\nr = [list(a.items()), a is bj.get_queues_timeout(), bj.get_queues_timeout.cache_info().currsize]\n"
	 "bj.get_queues_timeout.cache_clear()\n"
	 "try:\n"
	 "  w = {'b1b': {'timeout': 5000, 'background_workers': 2}, 'short': {'timeout': 10}, 'plain': {}, 'text': {'timeout': '1h'}}\n"
	 "  def go():\n"
	 "    b = bj.get_queues_timeout()\n"
	 "    return [list(b.items()), bj.get_queue_list(), bj.get_queue('b1b').name.split(':')[1], out(lambda: bj.get_queue('nope')), out(lambda: bj.validate_queue('x', ['y', 'z'])), bj.validate_queue('y', ['y'])]\n"
	 "  r.append(conf1b({'workers': w}, go))\n"
	 "  r.append(list(bj.get_queues_timeout()))\n"
	 "finally:\n  bj.get_queues_timeout.cache_clear()\n"
	 "r + [list(bj.get_queues_timeout())]", "run"),
	("b1b get_queue_list and names",
	 _J + "bench = frappe.get_conf().get('bench_id')\nL = ['long', 'short']\n"
	 "[bj.get_queue_list(), bj.get_queue_list('short'), bj.get_queue_list(L) is L, [x.replace(bench, '<bench>') for x in bj.get_queue_list(L, build_queue_name=True)],"
	 " [x.replace(bench, '<bench>') for x in bj.get_queue_list(build_queue_name=True)], out(lambda: bj.get_queue_list(['long', 'nope'])), bj.get_queue_list([]),"
	 " bj.generate_qname('x').replace(bench, '<bench>'), bj.generate_qname(['a', 'b']).replace(bench, '<bench>'),"
	 " [bj.is_queue_accessible(frappe._dict(name=n)) for n in (f'{bench}:short', f'{bench}:nope', 'other:short', 'short')]]", "run"),
	("b1b get_jobs",
	 _J + "def go():\n"
	 "  frappe.enqueue('frappe.utils.now', job_id='b1b-g1', job_name='b1b one', x=1)\n"
	 "  frappe.enqueue('frappe.utils.nowdate', job_id='b1b-g2', queue='long', x=2, method_kw='k')\n"
	 "  frappe.enqueue('frappe.utils.today', job_id='b1b-g3', queue='short', y=3)\n"
	 "  mine = lambda d: [type(d).__name__, {anon(k): sorted(map(str, v)) for k, v in d.items() if k == SITE}]\n"
	 "  return [mine(bj.get_jobs()), mine(bj.get_jobs(site=SITE)), mine(bj.get_jobs(site=SITE, key='job_name')), mine(bj.get_jobs(site=SITE, queue='long')),"
	 " mine(bj.get_jobs(site=SITE, queue=['long', 'short'], key='x')), mine(bj.get_jobs(site='nope')), mine(bj.get_jobs(site=SITE, key='nope')),"
	 " bj.get_jobs(site='nope')['fresh'], out(lambda: bj.get_jobs(queue='nope'))]\njobs1b(go)", "run"),
	("b1b get_jobs running, no site and a job that no longer loads",
	 _J + "from rq import Queue\ndef go():\n"
	 "  frappe.enqueue('frappe.utils.now', job_id='b1b-run', x=1)\n"
	 "  running = bj.get_job('b1b-run'); running.kwargs['kwargs']['x'] = 'running'\n"
	 "  class W:\n    def get_current_job(self):\n      return running\n"
	 "  class Idle:\n    def get_current_job(self):\n      return None\n"
	 "  no_site = frappe._dict(kwargs={'method': 'm'})\n"
	 "  with patch.object(bj, 'get_workers', lambda q=None: [W(), Idle()]):\n"
	 "    q = bj.get_queue('default'); r = [len(bj.get_running_jobs_in_queue(q)), sorted(map(str, bj.get_jobs(site=SITE, queue='default', key='x')[SITE]))]\n"
	 "  with patch.object(bj, 'get_queue_args', lambda job: {}):\n    r.append(dict(bj.get_jobs(site=SITE)))\n"
	 "  with patch.object(bj, 'get_queue_args', lambda job: {'x': 1}):\n"
	 "    x = said(lambda: dict(bj.get_jobs(site=SITE, queue='default'))); r.append([x[0], x[1][:21]])\n"
	 "  return r\njobs1b(go)", "run"),
	("b1b get_queue_args",
	 _J + "from rq.exceptions import DeserializationError\n"
	 "class Bad:\n  @property\n  def kwargs(self):\n    raise DeserializationError()\n"
	 "[bj.get_queue_args(frappe._dict(kwargs={'a': 1})), bj.get_queue_args(Bad())]", "run"),
	("b1b get_workers",
	 _J + "from rq import Worker\n"
	 "w = Worker([bj.get_queue('long')], name=f'b1b-{SITE}', connection=bj.get_redis_conn()); w.register_birth()\n"
	 "try:\n  r = [[anon(x.name) for x in bj.get_workers(bj.get_queue('long')) if x.name == w.name], [anon(x.name) for x in bj.get_workers() if x.name == w.name],"
	 " [x.name for x in bj.get_workers(bj.get_queue('short')) if x.name == w.name], bj.get_running_jobs_in_queue(bj.get_queue('short'))]\n"
	 "finally:\n  w.register_death()\nr", "run"),
	("b1b get_queues",
	 _J + "def go():\n"
	 "  frappe.enqueue('frappe.utils.now', job_id='b1b-qs', queue='long')\n"
	 "  from rq import Queue\n  other = Queue('b1b-other-bench:long', connection=rq_conn()); j = other.enqueue('frappe.utils.now')\n"
	 "  try:\n    names = [q.name for q in bj.get_queues()]\n"
	 "    return ['b1b-other-bench:long' in names, frappe.get_conf().get('bench_id') + ':long' in names, 'b1b-other-bench:long' in [q.name for q in Queue.all(connection=rq_conn())],"
	 " len(bj.get_queues(connection=rq_conn())) == len(names)]\n"
	 "  finally:\n    j.delete(); other.delete()\njobs1b(go)", "run"),
	("b1b get_redis_conn",
	 _J + "a = bj.get_redis_conn(); import time\n"
	 "r = [a is bj.get_redis_conn(), a is bj.get_redis_connection_without_auth(), a.ping()]\n"
	 "slept = []\n"
	 "def down():\n"
	 "  bj._redis_queue_conn = None\n"
	 "  try:\n    return said(bj.get_redis_conn)\n  finally:\n    bj._redis_queue_conn = a\n"
	 "import frappe.config\n_site_conf = dict(frappe.local.conf)\n"
	 "with patch.object(time, 'sleep', slept.append), patch.object(frappe.config, 'get_site_config', lambda *x, **k: frappe._dict(_site_conf, redis_queue='redis://127.0.0.1:1')),"
	 " patch.object(frappe, 'get_site_config', lambda *x, **k: frappe._dict(_site_conf, redis_queue='redis://127.0.0.1:1'), create=True):\n"
	 "  r.append(down())\n"
	 "r += [[float(x) for x in slept], conf1b({'redis_queue': None}, lambda: out(bj.get_redis_conn))]\nr", "run"),
	("b1b enqueue deduplicate",
	 _J + "def go():\n"
	 "  e = lambda **k: frappe.enqueue('frappe.utils.now', deduplicate=True, **k)\n"
	 "  r = [out(lambda: e()), out(lambda: e(job_id='')), jv(e(job_id='b1b-dd', x=1)), e(job_id='b1b-dd', x=2), jv(bj.get_job('b1b-dd'))]\n"
	 "  set_status('b1b-dd', 'started'); r.append(e(job_id='b1b-dd', x=3))\n"
	 "  set_status('b1b-dd', 'finished'); r.append(jv(e(job_id='b1b-dd', x=4)))\n"
	 "  set_status('b1b-dd', 'failed'); r.append(jv(e(job_id='b1b-dd', x=5)))\n"
	 "  return r + [len(own_jobs()), mlog()]\njobs1b(go)", "run"),
	("b1b enqueue overloaded queue",
	 _J + "def go():\n"
	 "  frappe.enqueue('frappe.utils.now', job_id='b1b-ov')\n"
	 "  n = bj.get_queue('default').count - bj._site_count() * 50\n"
	 "  f = lambda: frappe.enqueue('frappe.utils.now', job_id='b1b-ov2')\n"
	 "  g = lambda: conf1b({'max_queued_jobs': n}, lambda: out(f))\n"
	 "  a = [g(), mlog()]; frappe.local.message_log = []\n"
	 "  b = [as_user(CLERK, g), mlog()]; frappe.local.message_log = []\n"
	 "  return [a, b, conf1b({'max_queued_jobs': n + 1}, lambda: jv(f()))]\njobs1b(go)", "run"),
	("b1b enqueue_doc and run_doc_method",
	 _J + "def go():\n"
	 "  j = frappe.enqueue_doc('User', 'Administrator', 'get_fullname', queue='long', timeout=55, job_id='b1b-doc', a=1)\n"
	 "  import qa_m5\n"
	 "  seen = []\n"
	 "  class D:\n    def m(self, **k):\n      seen.append(k)\n"
	 "  with patch.object(frappe, 'get_doc', lambda dt, dn: seen.append([dt, dn]) or D()):\n"
	 "    r = [bj.run_doc_method('X', 'y', 'm', a=1), frappe.enqueue_doc('X', 'z', 'm', now=True, b=2)]\n"
	 "  return [jv(j), r, seen]\njobs1b(go)", "run"),
	("b1b FrappeWorker class",
	 _J + "from rq import Worker\nW, N = bj.FrappeWorker, bj.FrappeWorkerNoFork\n"
	 "w = W([bj.get_queue('long')], connection=bj.get_redis_conn()); n = N([bj.get_queue('long')], connection=bj.get_redis_conn())\n"
	 "[W.__mro__[1] is Worker, N.__mro__[1] is W, W.__module__, sorted(k for k in vars(W) if not k.startswith('__')), sorted(k for k in vars(N) if not k.startswith('__')),"
	 " w.queue_names() == [bj.get_queue('long').name], n.get_heartbeat_ttl(frappe._dict(timeout=-1)), n.get_heartbeat_ttl(frappe._dict(timeout=100)), n.get_heartbeat_ttl(frappe._dict(timeout=None)),"
	 " len(n._exc_handlers), len(w._exc_handlers)]", "run"),
	("b1b FrappeWorker work with the scheduler patched",
	 _J + "from rq import Worker\nimport frappe.utils.scheduler as sch\nimport time\nstarted = []; calls = []\n"
	 "with patch.dict(vars(sch), start_scheduler=lambda: started.append(1)), patch.object(Worker, 'work', lambda self, *a, **k: calls.append([a, k]) or 'worked'),"
	 " patch.object(Worker, 'run_maintenance_tasks', lambda self, *a, **k: calls.append('maintenance')), patch.object(bj.random, 'randint', lambda a, b: b):\n"
	 "  w = bj.FrappeWorker([bj.get_queue('long')], connection=bj.get_redis_conn()); n = bj.FrappeWorkerNoFork([bj.get_queue('long')], connection=bj.get_redis_conn())\n"
	 "  r = [w.work(burst=True, with_scheduler=True), w.run_maintenance_tasks(), n.work(burst=True)]; time.sleep(0.2)\n"
	 "[r, calls, started]", "run"),
]
for _label, *_ in JOBS:
	SETUP[_label] = NO_WORKER
SETUP["b1b get_queues_timeout"] = "cold1b()"
SETUP["b1b is_job_enqueued per state"] = "cold1b(); " + NO_WORKER
COLD_WARM |= {"b1b get_queues_timeout", "b1b is_job_enqueued per state"}
ALL_STATEMENTS |= {k for k, *_ in JOBS}
# Its permission check loads the User document: RFrappe reads a document's child tables when they
# are asked for (batch 4b), so the reads differ; the message and the job are compared.
ALL_STATEMENTS -= {"b1b enqueue overloaded queue"}
LIFECYCLE_QA |= {"b1b enqueue overloaded queue"}

# ---- nested sets ------------------------------------------------------------------------------
NESTED = [
	# QA's "qa1b tree delete leaf" as first written: t-a1 is linked from M5 Goal Entry q1b-e3, so on_trash
	# has already moved the node to the root when the link check refuses the delete.
	("b1b tree delete a linked leaf", 'r = out(lambda: frappe.delete_doc(TREE, "t-a1"))\nt = tree()\nmust(r[0] and "LinkExistsError" in r[0][1], r)\n[r, t, mlog()]', "run"),
	("b1b tree get_descendants of the database",  # database.py:1479-1487: no permission check, any error is []
	 '[frappe.db.get_descendants(TREE, "t-a"), as_user(OTHER, lambda: frappe.db.get_descendants(TREE, "t-a")), frappe.db.get_descendants("M5 Order", "x"), frappe.db.get_descendants("Nope", "x")]', "run"),
	("b1b tree has_value_changed",  # document.py:941-970
	 'd = frappe.get_doc("M5 Goal Entry", "q1b-e1")\na = [d.has_value_changed("amount"), d.get_value_before_save("amount")]\nd.load_doc_before_save(); d.posting_date = "2026-12-03"; d.amount = 101\n'
	 '[a, d.has_value_changed("posting_date"), d.has_value_changed("amount"), d.has_value_changed("kind"), d.has_value_changed("nope"), d.get_value_before_save("amount"), d.get_value_before_save("nope")]', "run"),
	("b1b tree route rebuild_tree_for_doctype",  # the function is whitelisted; its body, with the role check
	 'frappe.db.sql("update `tabM5 Tree` set lft=0, rgt=0")\nr = [ns_.rebuild_tree_for_doctype in frappe.whitelisted, as_user("Guest", lambda: out(lambda: ns_.rebuild_tree_for_doctype(TREE))), sum(x[1] for x in tree())]\n'
	 'ns_.rebuild_tree_for_doctype(doctype=TREE)\nmust(sound(tree()), "not rebuilt")\n[r, tree()]', "run"),
	("b1b tree a user's permissions follow the tree",  # user_permission.py:139-143
	 'def go():\n  from frappe.core.doctype.user_permission.user_permission import get_user_permissions as g\n  return [[x.doc, x.is_default, x.hide_descendants, x.applicable_for] for x in g(TREEUSER)[TREE]]\n'
	 'r = go(); forget_user(TREEUSER)\nmust(len(r) == 4, r)\nr', "run"),
	("b1b tree of a custom DocType",  # its class is NestedSet itself (frappe:frappe/model/document.py:132-135); clear_cache() keeps stock's classes
	 'frappe.db.sql("update tabDocType set custom=1 where name=%s", (TREE,)); frappe.clear_cache(); kept = frappe.controllers.pop(SITE, {})\ntry:\n'
	 '  d = new("t-n1", "t-b", lft=1, rgt=100); d.insert(); k = type(d); e = frappe.get_doc(TREE, "t-a"); e.parent_m5_tree = "t-b"; e.save()\n'
	 '  r = [k.__module__, k.__name__, tree(), out(lambda: frappe.delete_doc(TREE, "t-b")), frappe.db.exists(TREE, "t-b")]\n'
	 'finally:\n  frappe.db.rollback(); frappe.clear_cache(); frappe.controllers[SITE] = kept\nmust(r[1] == "NestedSet" and sound(r[2]), r)\nr', "run"),
]
SETUP["b1b tree a user's permissions follow the tree"] = "[frappe.get_meta(x) for x in ('User Permission', TREE)]; forget_user(TREEUSER)"
# rename_doc in the cases before this one clears every meta (frappe.clear_cache()).
SETUP["b1b tree get_descendants of the database"] = "[frappe.get_meta(x) for x in ('M5 Order', TREE)]"
LIFECYCLE_QA |= {"b1b tree delete a linked leaf", "b1b tree of a custom DocType"}

# ---- FrappeWorker, as the one app that uses it does ------------------------------------------------
MISC = [
	# erpnext:erpnext/accounts/doctype/process_payment_reconciliation/test_process_payment_reconciliation.py:63-111,
	# with is_job_running of process_payment_reconciliation.py:127-128
	("b1b FrappeWorker as erpnext's test uses it",
	 'from frappe.utils.background_jobs import FrappeWorker, get_jobs, get_queue, get_queues_timeout\n'
	 'NAME = "qa1b_reconcile"\nrunning = lambda n=NAME: n in get_jobs(site=frappe.local.site, key="job_name")[frappe.local.site]\nr = []\n'
	 'with patch.dict(get_queues_timeout(), {NAME: 300}):\n'
	 '    queue = get_queue(NAME)\n    worker = FrappeWorker([queue], connection=queue.connection)\n    job = None\n'
	 '    try:\n'
	 '        def go():\n'
	 '            global job\n'
	 '            r.append([bool(frappe.has_permission("RQ Job")), running()])\n'
	 '            job = frappe.enqueue("frappe.utils.now", queue=NAME, job_name=NAME)\n'
	 '            r.append([running(), running(NAME + "_other"), jv(job)])\n'
	 '            job.kwargs = {**job.kwargs, "site": "another-site.localhost"}; job.save()\n'
	 '            r.append(running())\n'
	 '            job.kwargs = {**job.kwargs, "site": frappe.local.site}; job.save()\n'
	 '            queue.remove(job); worker.register_birth(); worker.prepare_job_execution(job)\n'
	 '            r.append([running(), str(job.get_status()), worker.get_current_job_id() == job.id])\n'
	 '            worker.set_current_job_id(None); job.cancel()\n'
	 '            r.append([running(), str(job.get_status())])\n'
	 '        as_user(CLERK, go)\n'
	 '    finally:\n'
	 '        worker.register_death()\n        if job: job.delete()\n        queue.delete()\n'
	 'must(r[0][1] is False and r[1][0] is True and r[2] is False and r[3][0] is True and r[4][0] is False, r)\n'
	 '[r, [c.__name__ for c in type(worker).__mro__], worker.queue_names() == [queue.name], queue.count]', "run"),
	# ---- frappe.clear_cache(user=) (frappe:frappe/cache_manager.py:92-106, 124-127) ----
	("b1b clear_cache of one user drops his entries only",
	 'from frappe.cache_manager import user_cache_keys\ndef go():\n    a = kept1b(); frappe.clear_cache(user=TREEUSER); return a, kept1b()\n'
	 'a, r = filled1b(go)\nmust(all(a.values()) and not any(v for k, v in r.items() if k[1] == TREEUSER), r)\n'
	 'must([k[0] for k, v in r.items() if k[1] == CLERK and not v] == ["home_page"], r)  # clear_routing_cache drops that hash whole\n'
	 '[sorted((list(k), v) for k, v in r.items()), sorted(user_cache_keys)]', "run"),
	("b1b clear_cache of a user clears the routing caches and the request's state",  # cache_manager.py:331-339, router.py:313-323
	 'NAMES = ("frappe.website.page_renderers.document_page._find_matching_document_webview", "frappe.website.doctype.web_page.web_page.get_dynamic_web_pages",'
	 ' "frappe.website.doctype.web_form.web_form.get_published_web_forms", "frappe.www.sitemap.get_public_pages_from_doctypes", "qa1b.stays")\n'
	 'def go():\n    for n in NAMES: frappe.cache.set_value(f"{n}::1", 1)\n    frappe.get_system_settings("time_zone"); frappe.local.role_permissions["qa1b"] = 1; frappe.local.request_cache["qa1b"] = 1\n'
	 '    frappe.clear_cache(user=TREEUSER)\n    return [bool(rraw().exists(f"{frappe.conf.db_name}|{n}::1")) for n in NAMES], frappe.local.role_permissions, "qa1b" in frappe.local.request_cache, bool(getattr(frappe.local, "system_settings", None))\n'
	 'try:\n    r = filled1b(go)\nfinally:\n    frappe.cache.delete_keys("qa1b.stays")\nmust(r[0] == [False] * 4 + [True] and r[1:] == ({}, False, False), r)\nr', "run"),
	("b1b clear_cache of a user reaches this process too",
	 'def go():\n    c = frappe.cache; look = lambda: [c.hget("roles", TREEUSER), c.hget("roles", CLERK), c.get_value("qa1b", user=TREEUSER), c.get_value("qa1b", user=CLERK)]\n'
	 '    return look(), frappe.clear_cache(user=TREEUSER), look()\nfilled1b(go)', "run"),
	("b1b clear_cache of a user changes nothing in the database",
	 'def go():\n    w0 = frappe.db.transaction_writes\n    return [frappe.clear_cache(user=TREEUSER), frappe.clear_cache(user="nobody@example.com"), frappe.db.transaction_writes - w0]\nfilled1b(go)', "run"),
	("b1b clear_user_cache of a user",
	 'from frappe.cache_manager import clear_defaults_cache, clear_user_cache\ndef go():\n    clear_defaults_cache(TREEUSER); a = kept1b(); clear_user_cache(TREEUSER); return a, kept1b()\na, b = filled1b(go)\n'
	 '[sorted(list(k) for k, v in a.items() if not v), sorted(list(k) for k, v in b.items() if not v)]', "run"),
	# ---- frappe.utils.markdown (frappe:frappe/utils/__init__.py:851-862): SECURITY, format_value shows it ----
	("b1b markdown is sanitized",
	 'm = frappe.utils.markdown\n[(type(v).__name__, str(v)) for v in (m("# x\\n<script>a()</script><img src=x onerror=y>"), m("a <!-- markdown --> **b**"), m("<p>a</p>\\n**b**<script>c</script>"),'
	 ' m("<p>a</p><!-- markdown -->\\n**b**"), m("**x**", sanitize=False), m("<b onclick=z>q</b>", False), m("a < b"), m(""), m("x", linkify=False))]', "run"),
]
SETUP["b1b FrappeWorker as erpnext's test uses it"] = "frappe.get_meta('RQ Job')"

# ---- what QA's cases read first in a process -------------------------------------------------------
# Meta loads and a controller's first import read with statements of each side's own (batch-4a-deviations.txt
# 10, batch-5b-deviations.txt 10); a User read through the document cache is one row here and the whole
# document in stock (decision 0005 item 2, batch-4a-deviations.txt 8, batch-5b-deviations.txt 11). Both are
# read in SETUP, after its cold1b() or cold5b(), so the window holds the statements of the case itself.
def _after(label, code):
	SETUP[label] = f"{SETUP[label]}; {code}" if SETUP.get(label) else code


# The controllers stock imports once per process (`module, custom, is_tree`, batch-5b-deviations.txt 10).
_after("qa1b xl read attached file", "warm1b('File')")
_after("qa1b search one doctype", "warm1b('M5 Search Doc'); steady1b()")
_after("qa1b search all doctypes and users", "warm1b('M5 Search Doc', 'M5 Owner Doc', 'M5 Perm Doc', 'M5 Perm Item'); steady1b()")
_after("qa1b search words", "warm1b('M5 Search Doc', 'M5 Owner Doc', 'M5 Perm Doc')")
_after("qa1b chart source computes", "warm1b('Dashboard Chart')")
_after("qa1b xl date format setting", "warm1b('System Settings')")
_after("qa1b modules for user", "steady1b(); mods_.get_modules_from_app.clear_cache(); forget_user(TREEUSER, CLERK)")

# ---- what the review of 1b found -----------------------------------------------------------------------
BIG = "[x * f for f in (1, 1.5, 3.3333, -1) for x in (99999999999999.0, 1e14, 123456789012345.67, 9007199254740993.0, 1e16, 1e18, 1e25, 1.5e36, 1e40, 1e300)]"
REVIEW = [
	("b1b read-only transaction refuses every write",  # database.py:302-311: InReadOnlyMode and its message, whatever sends the statement
	 'def ro(fn):\n  frappe.db.rollback(); frappe.db.begin(read_only=True); frappe.clear_messages()\n  try:\n    r = out(fn)\n    return r, mlog()\n  finally:\n    frappe.db.rollback(); frappe.clear_messages()\n'
	 'def save():\n  d = frappe.get_doc(TREE, "t-c"); d.title = "x"; d.save()\n'
	 'r = [ro(save), ro(lambda: new("t-ro", "t-c").insert()), ro(lambda: frappe.delete_doc(TREE, "t-b1", force=True)), ro(lambda: frappe.db.set_value(TREE, "t-c", "title", "x")),\n'
	 ' ro(lambda: frappe.db.sql("update `tabM5 Tree` set title=title")), ro(lambda: frappe.get_doc(TREE, "t-a").db_update())]\nmust(all("InReadOnlyMode" in str(x[0]) for x in r), r)\nr', "run"),
	("b1b last_query names the statement a document load sent",
	 'frappe.get_doc(TREE, "t-c", for_update=True); a = frappe.db.last_query\nfrappe.db.sql("select 1"); [a.strip().split()[0], frappe.db.last_query]', "run"),
	("b1b a DocType that does not exist",  # document.py:356-377, modules/utils.py:306-339: an ImportError, not DoesNotExistError
	 'r = [out(lambda: frappe.get_doc("QA1B Nope", "x")), out(lambda: frappe.get_doc("QA1B Nope")), out(lambda: frappe.get_doc({"doctype": "QA1B Nope"})), out(lambda: frappe.get_doc(doctype="qa1b-nope")), mlog(),\n'
	 ' out(lambda: frappe.get_lazy_doc("QA1B Nope", "x")), out(lambda: frappe.new_doc("QA1B Nope")), mlog()]\nmust("ImportError" in str(r[0]) and r[4] == [], r)\nr', "run"),
	("b1b a DocType whose module is gone",
	 'frappe.db.sql("insert into tabDocType (name, module, custom) values (%s, %s, 0), (%s, %s, 0)", ("QA1B Gone", "QA M5", "QA1B Lost", "QA1B No Module"))\n'
	 'try:\n  r = [out(lambda: frappe.get_doc("QA1B Gone", "x")), mlog(), out(lambda: frappe.get_doc("QA1B Lost", "x")), mlog()]\nfinally:\n  frappe.db.rollback()\n'
	 'must("ImportError" in str(r[0]) and "DoesNotExistError" in str(r[2]), r)\nr', "run"),
	("b1b activity feed without a reason",  # activity_log/feed.py:11-20: a logout is a logout whatever its reason
	 'from frappe.core.doctype.activity_log import feed\nseen = lambda: frappe.db.sql("select subject, operation, status, user, full_name from `tabActivity Log` where user in (%s, \'Guest\') order by subject, operation", CLERK)\nbefore = list(seen())\n'
	 'n = [feed.logout_feed(CLERK, None), feed.logout_feed(CLERK, ""), feed.logout_feed(CLERK, "Session Expired"), feed.logout_feed("Guest", None), feed.logout_feed(None, None), feed.logout_feed("", "x"), feed.login_feed(frappe._dict(user=CLERK)), feed.login_feed(frappe._dict(user="Guest"))]\n'
	 'r = list(seen())\n[r.remove(x) for x in before]\nmust(len(r) == 4 and sum(x[1] == "Logout" for x in r) == 3, r)\nr', "run"),
	("b1b xlsx number format of a long precision",  # xlsxutils.py:420-428: "0" * precision
	 "from frappe.utils.xlsxutils import XLSXStyleBuilder as X\nf = X._build_number_format\n"
	 "[[len(f(t, p)), f(t, p)[:8]] for t in (',', '') for p in (-1, 0, 3, 65536)]", "run"),
	("b1b xlsx number format, no memory",
	 "from frappe.utils.xlsxutils import XLSXStyleBuilder as X\nX._build_number_format(',', 2**62)", "run"),
	("b1b large numbers",  # data.py:1242-1337: past 2**53 the scaled value is a whole number, divided exactly as Python divides ints
	 f'V = {BIG}\nr = [[[frappe.utils.rounded(v, p, m) for v in V] for p in (0, 2, 3, 9, -2)] for m in ("Banker\'s Rounding (legacy)", "Banker\'s Rounding", "Commercial Rounding")]\n'
	 'f = frappe.utils.formatters.format_value\n[r, [frappe.utils.flt(v, 2) for v in V], [f(v, {"fieldtype": "Percent"}) for v in V], [f(v, {"fieldtype": "Float"}) for v in V if abs(v) < 1e18], f("100000000000000", "Percent"), frappe.utils.flt(float("inf"), 2), frappe.utils.flt("nan", 2)]', "run"),
]
SETUP["b1b a DocType whose module is gone"] = "frappe.get_meta(TREE)"
SETUP["b1b activity feed without a reason"] = "warm1b('Activity Log'); frappe.db.get_value('User', CLERK, ['first_name', 'last_name'])"
LIFECYCLE_QA |= {"b1b read-only transaction refuses every write", "b1b a DocType that does not exist", "b1b a DocType whose module is gone", "b1b activity feed without a reason"}

# QA's committed cases run last (its section 1.12).
_GROUPS = (*(g for g in _qa.GROUPS if g is not _qa.COMMITTED_1B), SCHEDULER, JOBS, NESTED, MISC, REVIEW, _qa.COMMITTED_1B)
_cases = [c for g in _GROUPS for c in g]
_COLD = _re.compile(r"(;\s*)?cold(?:1b|5b)\(\)(;\s*)?")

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

BEFORE_CASE = _5b.BEFORE_CASE + (
	"; [frappe.flags.pop(k, None) for k in ('qa_tree', 'in_import', 'in_patch')]; frappe.local.flags.pop('ignore_update_nsm', None)"
	"; frappe.local.field_currency = frappe._dict()"
	# rename_doc and the User's insert enqueue at once, not after the commit (frappe:frappe/model/rename_doc.py,
	# frappe:frappe/core/doctype/user/user.py): the jobs the case before left on this site are deleted.
	"; drop1b(JOBS0); steady1b()"
)

LIFECYCLE = LIFECYCLE_QA - ALL_STATEMENTS
