"""G1 probes for decision 0001 (docs/decisions/0001-http-and-worker-hosting.md).

These run the prototype against a real MariaDB. They show the prototype's own
behaviour; none of them is a comparison against the reference (SRS QA-04).
"""

import os
import stat
import subprocess
import sys
import threading

import pytest

import frappe
from frappe import _core
from frappe.model.document import Document


class HookFailed(Exception):
	pass


def parent(name="P-1", title="  first  "):
	return frappe.get_doc({"doctype": "Probe Parent", "name": name, "title": title})


def child(name, parent_name, note="n"):
	return frappe.get_doc(
		{"doctype": "Probe Child", "name": name, "parent": parent_name, "parenttype": "Probe Parent", "note": note}
	)


def use_controller(cls):
	"""Make `cls` the controller of Probe Parent, where stock keeps controllers: per site."""
	frappe.controllers.setdefault(frappe.local.site, {})["Probe Parent"] = cls


def test_reentrant_save_runs_in_one_transaction(ctx, observer):
	"""ARC-04: a hook reads its parent and inserts another document, with no extra commit."""
	seen = {}

	class ProbeParent(Document):
		def validate(self):
			self.title = self.title.strip()

		def after_insert(self):
			seen["own_row"] = frappe.db.sql("select title from `tabProbe Parent` where name=%s", (self.name,))
			seen["connection_id"] = frappe.db.connection_id
			seen["site"] = frappe.local.site
			child(self.name + "-child", self.name).insert()

	use_controller(ProbeParent)
	outer_connection = frappe.db.connection_id

	parent().insert()

	assert seen == {"own_row": (("first",),), "connection_id": outer_connection, "site": ctx.name}
	assert frappe.db.transaction_writes == 2
	assert frappe.db.commits == 0
	assert (observer.count("tabProbe Parent"), observer.count("tabProbe Child")) == (0, 0)

	frappe.db.commit()

	assert frappe.db.commits == 1
	assert (observer.count("tabProbe Parent"), observer.count("tabProbe Child")) == (1, 1)


def test_save_trace_names_each_owner(ctx):
	"""ARC-01: the order of Rust steps and Python callbacks across a nested save."""

	class ProbeParent(Document):
		def validate(self):
			pass

		def after_insert(self):
			child(self.name + "-child", self.name).insert()

	use_controller(ProbeParent)
	frappe.db.clear_trace()
	frappe.db.set_trace(True)
	parent().insert()
	frappe.db.set_trace(False)
	trace = frappe.db.trace()

	assert min(i for i, line in enumerate(trace) if line.startswith(f"[site] rust:site::Ctx::new site={ctx.name} ")) < min(
		i for i, line in enumerate(trace) if line.startswith("[sequence]")
	)
	assert [line for line in trace if "(controller)" in line or line.startswith("[sequence] rust:doc::db_insert")] == [
		"[sequence] rust:doc::run_method -> py:Probe Parent.validate (controller)",
		"[sequence] rust:doc::db_insert Probe Parent",
		"[sequence] rust:doc::run_method -> py:Probe Parent.after_insert (controller)",
		"[sequence] rust:doc::db_insert Probe Child",
	]
	assert {line.split("]")[0] + "]" for line in trace} == {"[site]", "[meta]", "[sequence]", "[txn]", "[perm]"}


def test_python_and_rust_paths_share_one_connection(ctx, observer):
	"""DBQ-01: SQL from Python and SQL originated in Rust use the same session."""
	from_python = frappe.db.sql("select connection_id()")[0][0]
	from_rust = frappe.db.rust_connection_id()
	other_session = observer.query("select connection_id()")[0][0]

	assert from_python == from_rust == frappe.db.connection_id
	assert other_session != from_python


def test_hook_failure_keeps_exception_class_and_leaves_nothing_visible(ctx, observer):
	"""SRS p.15 failure example: raise after a child write, before commit."""

	class ProbeParent(Document):
		def after_insert(self):
			child(self.name + "-child", self.name).insert()
			raise HookFailed("after child write")

	use_controller(ProbeParent)

	with pytest.raises(HookFailed):
		parent().insert()

	assert (observer.count("tabProbe Parent"), observer.count("tabProbe Child")) == (0, 0)
	frappe.db.rollback()
	assert frappe.db.transaction_writes == 0
	assert frappe.db.sql("select count(*) from `tabProbe Parent`") == ((0,),)
	assert (observer.count("tabProbe Parent"), observer.count("tabProbe Child")) == (0, 0)


def test_duplicate_insert_raises_catchable_exception_and_connection_survives(ctx):
	"""ARC-05, recoverable half: a native driver error becomes the frappe exception."""
	parent().insert()

	with pytest.raises(frappe.DuplicateEntryError) as raised:
		parent().insert()

	doctype, name, cause = raised.value.args
	assert (doctype, name) == ("Probe Parent", "P-1")
	assert cause.args[0] == 1062
	assert isinstance(raised.value, frappe.NameError)  # frappe's own, not the builtin
	assert frappe.db.sql("select 1") == ((1,),)


def test_savepoint_rolls_back_only_later_work(ctx, observer):
	"""TXN-03: insert A, savepoint, insert B, roll back to it, commit: only A."""
	parent("A").insert()
	frappe.db.savepoint("sp1")
	parent("B").insert()
	frappe.db.rollback(save_point="sp1")
	frappe.db.commit()

	assert observer.query("select name from `tabProbe Parent`") == (("A",),)


def test_implicit_commit_is_refused_while_writes_are_pending(ctx, observer):
	"""DDL would commit the open transaction behind the caller's back."""
	parent().insert()

	with pytest.raises(frappe.ImplicitCommitError):
		frappe.db.sql("alter table `tabProbe Parent` add column extra int")

	assert frappe.db.transaction_writes == 1
	assert observer.query("show columns from `tabProbe Parent` like 'extra'") == ()
	frappe.db.rollback()
	assert observer.count("tabProbe Parent") == 0


def test_two_database_objects_in_one_context(ctx, observer):
	"""The ERPNext budget test pattern (test_budget.py:784-803): connect twice, rebind."""
	primary = frappe.local.db
	frappe.connect()
	secondary = frappe.local.db
	try:
		assert secondary is not primary
		assert secondary.connection_id != primary.connection_id

		parent("via-secondary").insert()
		assert (secondary.transaction_writes, primary.transaction_writes) == (1, 0)

		frappe.local.db = primary
		assert frappe.db.connection_id == primary.connection_id
		assert frappe.db.sql("select count(*) from `tabProbe Parent`") == ((0,),)
		parent("via-primary").insert()
		frappe.db.commit()

		assert observer.query("select name from `tabProbe Parent`") == (("via-primary",),)
	finally:
		secondary.rollback()
		secondary.close()
		frappe.local.db = primary

	with pytest.raises(_core.ClosedConnectionError):
		secondary.sql("select 1")
	assert frappe.db.sql("select 1") == ((1,),)


def test_thread_gets_its_own_context_and_transaction(ctx, observer):
	"""The ERPNext bin-lock test pattern (stock/tests/test_utils.py:140-154)."""
	parent("main-row").insert()
	main_db = frappe.local.db
	result = {}

	def worker(site, sites_path):
		try:
			result["inherited_site"] = getattr(frappe.local, "site", None)
			frappe.init(site, sites_path=sites_path)
			frappe.connect()
			result["connection_id"] = frappe.db.connection_id
			result["sees_main_row"] = frappe.db.sql("select count(*) from `tabProbe Parent`")[0][0]
			parent("thread-row").insert()
			frappe.db.rollback()
			frappe.destroy()
		except BaseException as error:
			result["error"] = error

	thread = threading.Thread(target=worker, args=(frappe.local.site, frappe.local.sites_path))
	thread.start()
	thread.join(30)

	assert "error" not in result, result.get("error")
	assert result["inherited_site"] is None
	assert result["connection_id"] != main_db.connection_id
	assert result["sees_main_row"] == 0
	assert frappe.local.db is main_db
	assert frappe.db.transaction_writes == 1
	frappe.db.commit()
	assert observer.query("select name from `tabProbe Parent`") == (("main-row",),)


def test_import_is_inert():
	"""Preload safety: importing opens no socket and starts no thread."""
	code = """
import os, stat, threading
import frappe, frappe._core, frappe.model.document
sockets = 0
for fd in os.listdir("/proc/self/fd"):
    try:
        sockets += stat.S_ISSOCK(os.fstat(int(fd)).st_mode)
    except OSError:
        pass
print(threading.active_count(), sockets)
"""
	out = subprocess.run([sys.executable, "-c", code], capture_output=True, text=True, check=True)
	assert out.stdout.split() == ["1", "0"]


def test_connection_is_not_used_across_fork(ctx):
	"""A child must not speak on the parent's session; the parent's keeps working."""
	parent().insert()
	read_end, write_end = os.pipe()
	pid = os.fork()
	if pid == 0:
		verdict = b"used"
		try:
			frappe.db.sql("select 1")
		except _core.InheritedConnectionError:
			verdict = b"refused"
		except BaseException:
			verdict = b"other"
		try:
			frappe.db.close()
		except BaseException:
			verdict = b"close-failed"
		os.write(write_end, verdict)
		os._exit(0)
	os.close(write_end)
	os.waitpid(pid, 0)
	verdict = os.read(read_end, 32)
	os.close(read_end)

	assert verdict == b"refused"
	assert frappe.db.sql("select count(*) from `tabProbe Parent`") == ((1,),)
	assert frappe.db.transaction_writes == 1


def test_after_commit_callback_failure_does_not_fail_the_commit(ctx, observer, caplog):
	"""ARC-05: an after_commit callback that fails does not fail the commit, which has happened,
	and the next callback still runs (frappe:frappe/database/database.py:1247-1259). It is put aside as
	a deferred Error Log, as in stock; this site has no such DocType, so it goes to the `frappe` logger."""
	ran = []

	def boom():
		raise RuntimeError("boom")

	frappe.db.after_commit.add(boom)
	frappe.db.after_commit.add(lambda: ran.append(1))
	parent("p-callback").insert()
	with caplog.at_level("ERROR", logger="frappe"):
		frappe.db.commit()

	assert observer.count("tabProbe Parent") == 1
	assert ran == [1]
	assert len(frappe.db.after_commit) == 0
	assert "Failed to run after transaction callback" in frappe.db.after_commit_errors[0]
	assert "Failed to run after transaction callback" in caplog.text
	observer.query("delete from `tabProbe Parent`")


def test_job01_rollback_drops_after_commit_callbacks(ctx, observer):
	"""JOB-01: work queued for after the commit (an enqueue_after_commit job) is dropped by a
	rollback, and the rollback callbacks run (frappe:frappe/database/database.py:1261-1280)."""
	ran = []
	frappe.db.after_commit.add(lambda: ran.append("commit"))
	frappe.db.after_rollback.add(lambda: ran.append("rollback"))
	frappe.db.rollback()
	frappe.db.commit()
	assert ran == ["rollback"]


def test_arc03_commit_and_chain_keeps_one_transaction_open(ctx, observer):
	"""ARC-03: a request's terminal commit is `commit and chain` (frappe:frappe/app.py:449), which
	opens the next transaction itself."""
	parent("p-chain").insert()
	frappe.db.commit(chain=True)
	assert observer.count("tabProbe Parent") == 1
	parent("p-chain-2").insert()
	frappe.db.rollback(chain=True)
	assert observer.count("tabProbe Parent") == 1
	observer.query("delete from `tabProbe Parent`")


def test_lifecycle_refuses_a_context_without_a_site(ctx):
	"""ARC-01 site binding: no silent fallback to an empty site."""
	site = frappe.local.site
	frappe.local.site = None
	try:
		with pytest.raises(RuntimeError, match="frappe.local.site is not set"):
			parent().insert()
	finally:
		frappe.local.site = site
