"""BOT-03 batch 5c: what the comparison with stock (tools/desk5c_corpus.py) cannot show, on the
throwaway site of the G1 probes. None of it is a comparison against the reference (SRS QA-04)."""

import datetime
import pickle
from types import SimpleNamespace

import pytest
import redis

import frappe
from frappe import _core
from frappe.database.utils import commit_after_response

from conftest import STANDARD


def parent(name, title="t"):
	return frappe.get_doc({"doctype": "Probe Parent", "name": name, "title": title})


ERROR_LOG_FIELDS = ("method", "error", "reference_doctype", "reference_name", "trace_id")


@pytest.fixture
def error_log(ctx, observer):
	"""The DocType Error Log, which the throwaway site's schema has not."""
	columns = "".join(f", `{f}` longtext" for f in ERROR_LOG_FIELDS)
	observer.query(f"create table `tabError Log` ({STANDARD}{columns})")
	observer.query("insert into `tabDocType` (`name`, `module`, `autoname`, `engine`) values ('Error Log', 'Core', 'hash', 'InnoDB')")
	for i, f in enumerate(ERROR_LOG_FIELDS, 1):
		observer.query(
			"insert into `tabDocField` (`name`, `parent`, `parenttype`, `parentfield`, `idx`, `fieldname`, `label`, `fieldtype`)"
			" values (%s, 'Error Log', 'DocType', 'fields', %s, %s, %s, 'Code')",
			(f"error-log-{f}", i, f, f),
		)
	# clear_cache reads the installed apps, as stock's does: the first one (ctx) opened a snapshot without these rows.
	frappe.db.rollback()
	frappe.clear_cache()
	yield
	frappe.db.rollback()
	observer.query("drop table `tabError Log`")
	observer.query("delete from `tabDocType` where name='Error Log'")
	observer.query("delete from `tabDocField` where parent='Error Log'")


@pytest.fixture
def request_mode(ctx):
	"""`frappe.local.request` as the HTTP handler leaves it: with an `after_response` queue."""
	frappe.local.request = SimpleNamespace(after_response=_core.CallbackManager())
	yield frappe.local.request
	frappe.local.request = None


def test_bot03_5c_missing_translation_doctype_does_not_recurse(ctx, monkeypatch):
	"""The error of a DocType that is not there is translated, and a translation reads the DocType
	Translation: when that one is missing the lookup ends instead of starting again."""
	calls = []
	get_all = frappe.get_all
	monkeypatch.setattr(frappe, "get_all", lambda *a, **k: calls.append(a[0]) or get_all(*a, **k))
	with pytest.raises(frappe.DoesNotExistError, match="DocType Nope not found"):
		frappe.get_meta("Nope")
	assert calls.count("Translation") <= 6


def test_bot03_5c_after_response_failure_keeps_the_other_functions(request_mode, error_log, observer):
	"""Decision 0007, C: each function has its own savepoint, a failure goes to the Error Log, one
	commit ends the run, and a function added by a running one is run too."""
	ran = []

	def fails():
		parent("LATE-B").insert()
		raise ValueError("late")

	def adds():
		parent("LATE-C").insert()
		commit_after_response(lambda: (ran.append("added"), parent("LATE-D").insert()))

	for func in (lambda: parent("LATE-A").insert(), fails, adds):
		commit_after_response(func)
	assert observer.count("tabProbe Parent") == 0 and not ran
	commits = frappe.db.commits
	request_mode.after_response.run()
	assert ran == ["added"]
	assert frappe.db.commits == commits + 1
	assert sorted(n for (n,) in observer.query("select name from `tabProbe Parent`")) == ["LATE-A", "LATE-C", "LATE-D"]
	assert observer.query("select method, error like '%ValueError: late%' from `tabError Log`") == (
		("Error executing commit_after_response callback", 1),
	)


def test_bot03_5c_after_response_base_exception_leaves_no_lock(request_mode, observer):
	"""Decision 0007, C: what is no Exception (a Rust panic among them) ends the run and the whole
	queue, so nothing commits the half-done change; closing the connection, as frappe.app does in
	every case, frees the row."""

	class Stop(BaseException):
		pass

	parent("LATE-L", "before").insert()
	frappe.db.commit()

	def stops():
		frappe.db.sql("update `tabProbe Parent` set title='late' where name='LATE-L'")
		raise Stop

	commit_after_response(stops)
	# session.update stands after it in a request's queue, and commits.
	request_mode.after_response.add(frappe.db.commit)
	with pytest.raises(Stop):
		try:
			_core.after_response()
		finally:
			frappe.destroy()
	assert observer.query("select title from `tabProbe Parent` where name='LATE-L'") == (("before",),)
	observer.query("set innodb_lock_wait_timeout=1")
	observer.query("update `tabProbe Parent` set title='after' where name='LATE-L'")
	assert observer.query("select title from `tabProbe Parent` where name='LATE-L'") == (("after",),)


@pytest.mark.parametrize("mode", ["no request", "in_test"])
def test_bot03_5c_after_response_runs_at_once_outside_a_request(ctx, observer, monkeypatch, mode):
	"""utils.py:223-226: no savepoint, no commit, and an error reaches the caller."""
	frappe.local.request = None
	if mode == "in_test":
		frappe.local.request = SimpleNamespace(after_response=_core.CallbackManager())
		monkeypatch.setattr(frappe, "in_test", True)
	try:
		commits = frappe.db.commits
		commit_after_response(lambda: parent("NOW").insert())
		assert (frappe.db.commits, observer.count("tabProbe Parent")) == (commits, 0)
		assert frappe.db.sql("select name from `tabProbe Parent`") == (("NOW",),)
		with pytest.raises(ZeroDivisionError):
			commit_after_response(lambda: 1 / 0)
	finally:
		frappe.local.request = None


def test_bot03_5c_form_meta_store_takes_plain_values_only(ctx):
	"""Decision 0007, B2: the shared FormMeta copy is a pickle of builtins, frappe._dict and dates; an
	app's own type in it is never written."""
	class Own(dict):
		pass

	good = {"a": [1, 1.5, None, True, "x", ("t", b"b")], "d": frappe._dict(x=datetime.datetime(2026, 1, 2)), "s": {1}}
	assert _core.cache_refused_type(good) is None
	cyclic = {}
	cyclic["self"] = cyclic
	assert _core.cache_refused_type(cyclic) is None  # pickle takes it, as in stock
	for bad in (Own(), {"a": [Own()]}, {"k": lambda: None}, frappe._dict(x=frappe.ValidationError)):
		assert _core.cache_refused_type(bad)


def test_bot03_5c_document_pickles_without_its_meta(ctx):
	"""A document in a job's arguments (Submission Queue, `frappe.enqueue(doc=...)`): the payload runs in
	either implementation's worker, so it names no Meta and no weak reference."""
	doc = parent("PICKLED")
	assert doc.meta and doc._weakref() is doc
	data = pickle.dumps(doc)
	assert b"frappe.model.meta" not in data and b"weakref" not in data
	again = pickle.loads(data)
	assert (type(again), again.name, again.title, again.meta.name) == (type(doc), "PICKLED", "t", "Probe Parent")


def test_bot03_5c_unbuilt_action_fails_its_job(ctx, monkeypatch):
	"""A queued action that reaches something RFrappe has not built raises, so its job fails with the
	name in its log: stock's "Action Failed" comment may show an earlier message in its place."""
	parent("UNBUILT").insert()

	def unbuilt(self):
		frappe.msgprint("an earlier message")
		raise NotImplementedError("frappe.x is not implemented in RFrappe yet")

	monkeypatch.setattr(frappe.model.document.Document, "unbuilt", unbuilt, raising=False)
	with pytest.raises(NotImplementedError, match="frappe.x is not implemented"):
		frappe.model.document.execute_action("Probe Parent", "UNBUILT", "unbuilt")


class JobTimeout(Exception):
	"""As rq's JobTimeoutException: a signal handler raises it wherever the process is."""


class Built(Exception):
	"""The bundle was not taken from the shared copy."""


@pytest.mark.parametrize(
	("error", "seen"),
	[(e, type(e)) for e in (JobTimeout("late"), KeyboardInterrupt(), SystemExit(), RecursionError(), TimeoutError())]
	+ [
		(e, Built)
		for e in (
			pickle.UnpicklingError("invalid load key"), EOFError(), ValueError("unsupported pickle protocol: 74"), TypeError(),
			AttributeError(), IndexError(), ImportError(), OverflowError(), MemoryError(), NotImplementedError("a type that is not shared"),
		)
	],
	ids=lambda v: v.__name__ if isinstance(v, type) else type(v).__name__,
)
def test_bot03_5c_only_a_damaged_shared_copy_is_a_miss(ctx, monkeypatch, error, seen):
	"""RFrappe's own copy of a form's bundle that cannot be unpickled is built again. An exception from
	elsewhere that arrives in the unpickler, as a job's timeout does, ends the call."""
	from frappe.desk.form import meta
	from frappe.utils import redis_wrapper

	def get(self, key):
		return b"raw" if b"doctype_form_meta" in key else None

	def fail(thrown):
		def call(*args, **kwargs):
			raise thrown
		return call

	monkeypatch.setattr(frappe, "cache", redis_wrapper.RedisWrapper(host="127.0.0.1", port=1))
	monkeypatch.setattr(redis.Redis, "get", get)
	monkeypatch.setattr(redis_wrapper, "_loads", fail(error))
	monkeypatch.setattr(meta, "FormMeta", fail(Built()))
	with pytest.raises(seen):
		_core.form_meta_get_meta("Probe Parent", True)
