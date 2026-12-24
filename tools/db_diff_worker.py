"""One side of tools/db-diff: run tools/db_corpus.py under one `frappe` and write the results.

Usage: python db_diff_worker.py SITE OUT.json   (cwd: the bench's sites folder)

The same file runs under stock Frappe and under RFrappe. Before each case it sends
`select 'db-diff-case:<n>'` and after it `select 'db-diff-case:<n>:end'`, through `frappe.db.sql`,
so the runner can cut MariaDB's general log into cases; the transaction is rolled back after the
end marker. The scratch table is created at the start and dropped at the end with the same text
on both sites.
"""

import ast
import datetime
import decimal
import io
import json
import os
import re
import sys
import traceback

import frappe

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import importlib  # noqa: E402

import queued_jobs  # noqa: E402

C = importlib.import_module(os.environ.get("DB_DIFF_CORPUS", "db_corpus"))

SITE, OUT = sys.argv[1], sys.argv[2]
ADDRESS = re.compile(r" at 0x[0-9a-f]+")
EXC_ID = re.compile(r"'__frappe_exc_id': '[0-9a-f]+'")
SCOPE = {}
SCRATCH_DDL = (
	"create table `tabDbDiff Scratch` (name varchar(140) not null primary key, title varchar(140),"
	" value int(11), modified datetime(6), modified_by varchar(140)) engine=InnoDB"
)


def enc(v, depth=0):
	"""A value as [type name, contents], recursively."""
	if depth > 12:
		return ["...", None]
	t = type(v).__name__
	if v is None or isinstance(v, (bool, int, str)):
		return [t, v]
	if isinstance(v, float):
		return [t, repr(v)]
	if isinstance(v, (bytes, bytearray)):
		return [t, bytes(v).hex()]
	if isinstance(v, (datetime.datetime, datetime.date, datetime.time, datetime.timedelta, decimal.Decimal)):
		return [t, str(v)]
	if isinstance(v, dict):
		return [t, [[enc(k, depth + 1), enc(x, depth + 1)] for k, x in v.items()]]
	if isinstance(v, (list, tuple)):
		return [t, [enc(x, depth + 1) for x in v]]
	if isinstance(v, (set, frozenset)):
		return [t, sorted((enc(x, depth + 1) for x in v), key=repr)]
	if isinstance(v, type):
		return ["type", f"{v.__module__}.{v.__qualname__}"]
	if hasattr(v, "get_sql"):
		try:
			return [t, v.get_sql(quote_char="`")]
		except Exception as e:
			return [t, f"<get_sql failed: {type(e).__name__}>"]
	return [t, ADDRESS.sub("", repr(v))]


def error(e):
	cls = type(e)
	return {"class": f"{cls.__module__}.{cls.__qualname__}", "args": enc(list(e.args))}


def marker(text):
	frappe.db.sql(f"select '{text}'")


def forget(key):
	"""Drop a shared client-cache key: stock's `client_cache.delete_value`, RFrappe's Redis key."""
	if getattr(frappe, "client_cache", None) is not None:
		frappe.client_cache.delete_value(key)
	else:
		frappe._core.cache_delete_shared(key)


# The file names the harness compiles its own code under: a NameError or SyntaxError raised in
# one of them is a broken case, not a result (see harness_error).
CASE, SETUP_FILE, BLOCK, PRELUDE_FILE = "<case>", "<setup>", "<block>", "<prelude>"
HARNESS_FILES = {CASE, SETUP_FILE, BLOCK, PRELUDE_FILE}


def block(src):
	ns = {"frappe": frappe, **SCOPE}
	exec(compile(src, BLOCK, "exec"), ns)
	return ns.get("r")


def evaluate(code, scope):
	"""A case body: its statements, then the value of its last statement if that is an expression
	(None otherwise, so an assignment or `del` at the end runs as written)."""
	tree = ast.parse(code, CASE)
	*body, last = tree.body
	if not isinstance(last, ast.Expr):
		exec(compile(tree, CASE, "exec"), scope)
		return None
	if body:
		exec(compile(ast.Module(body, []), CASE, "exec"), scope)
	return eval(compile(ast.Expression(last.value), CASE, "eval"), scope)


def setup(code, scope):
	"""A SETUP entry: plain statements, run with exec so its assignments bind."""
	exec(compile(code, SETUP_FILE, "exec"), scope)


def is_test_code(filename):
	"""Code written for the comparison, not the code under test: the corpus prelude (helpers),
	the corpus modules, or the test apps (tests/apps/qa_m5 and its copy in the bench). A case's
	own body, SETUP and blocks are not counted: some cases call a name wrongly on purpose to
	compare the error (e.g. a keyword stock does not take)."""
	return (
		filename == PRELUDE_FILE
		or "/tests/apps/" in filename
		or "/apps/qa_m5/" in filename
		or (os.path.basename(os.path.dirname(filename)) == "tools"
			and (filename.endswith("_corpus.py") or filename.endswith("_cases.py")))
	)


def harness_error(e):
	"""The text of a harness error, or None. A case raising one compares nothing and counts as a
	difference on either side:
	- a SyntaxError in the harness's code;
	- a NameError whose innermost frame is the harness's own code, so a name the case uses is not
	  bound;
	- any other Python built-in exception (AttributeError, TypeError, KeyError and the rest, not
	  NotImplementedError, not Frappe's exceptions) whose innermost frame is test code (see
	  is_test_code): the fixture or the case is broken, and the same broken fixture on both
	  sides would otherwise compare as "same" (as a stale frappe.flags entry once did)."""
	if isinstance(e, SyntaxError) and e.filename in HARNESS_FILES:
		return f"{type(e).__name__} in {e.filename}: {e}"
	tb = e.__traceback__
	while tb is not None and tb.tb_next is not None:
		tb = tb.tb_next
	where = tb.tb_frame.f_code.co_filename if tb is not None else ""
	if isinstance(e, NameError) and where in HARNESS_FILES:
		return f"NameError in {where}: {e}"
	if is_test_fault(e) and where and is_test_code(where):
		return f"{type(e).__name__} in test code {where}:{tb.tb_lineno}: {e}"
	return None


def is_test_fault(e):
	return type(e).__module__ == "builtins" and not isinstance(e, NOT_FAULTS)


# Built-in exceptions that are control flow or a visible "not built", not a broken test.
NOT_FAULTS = (NotImplementedError, StopIteration, StopAsyncIteration, GeneratorExit, KeyboardInterrupt)


class TestFaults:
	"""Records every built-in exception raised in test code (is_test_code) while a case runs,
	caught or not (sys.monitoring RAISE): a hook or helper that fails and is swallowed by a
	try/except, out() or the framework still makes the case a harness error."""

	TOOL = 5

	def __init__(self):
		self.seen = []
		self.first = {}
		mon = sys.monitoring
		mon.use_tool_id(self.TOOL, "db-diff test faults")
		mon.register_callback(self.TOOL, mon.events.RAISE, self.on_raise)

	def on_raise(self, code, offset, exc):
		# RAISE fires again in every frame the exception unwinds into: only the first frame,
		# where it was raised, says whose code failed.
		if id(exc) in self.first:
			return
		self.first[id(exc)] = (exc, code.co_filename)
		if len(self.seen) < 5 and is_test_fault(exc) and is_test_code(code.co_filename):
			self.seen.append(f"{type(exc).__name__} in test code {code.co_filename} ({code.co_name}): {exc}")

	def start(self):
		self.seen = []
		self.first = {}
		sys.monitoring.set_events(self.TOOL, sys.monitoring.events.RAISE)

	def stop(self):
		sys.monitoring.set_events(self.TOOL, 0)
		self.first = {}
		return self.seen


def placeholders():
	"""The names of a script's or a template's namespace that RFrappe has not built and the case reached
	(decision 0008), whatever became of the error: a template can catch it, and a render reports it as its
	own. Stock has none."""
	core = getattr(frappe, "_core", None)
	return core.safe_not_built_reached(clear=True) if core else []


def after_case(scope):
	"""The end of a case, outside the compared window: roll back, then the corpus's own cleaning, for what a
	rollback does not undo."""
	frappe.db.rollback()
	if getattr(C, "AFTER_CASE", None):
		exec(C.AFTER_CASE, scope)
		frappe.db.rollback()


def reset():
	frappe.local.flags.in_safe_exec = False
	frappe.local.flags.in_render_safe_exec = False
	frappe.db.MAX_WRITES_PER_TRANSACTION = 200_000
	frappe.db.auto_commit_on_many_writes = 0
	frappe.local.message_log = []


def main():
	frappe.init(SITE)
	frappe.connect()
	jobs = queued_jobs.queued(frappe)
	scope = SCOPE
	scope.update({"frappe": frappe, "block": block, "SCRATCH": C.SCRATCH, "LOCK_WAIT": C.LOCK_WAIT, "DUPLICATE": C.DUPLICATE})
	exec(compile(C.PRELUDE, PRELUDE_FILE, "exec"), scope)
	# Warm the Language read (see db_corpus.WARM), outside the compared windows.
	exec(C.WARM, scope)
	frappe.db.rollback()
	connection_id = frappe.db.sql("select connection_id()")[0][0]
	frappe.db.sql_ddl("drop table if exists `tabDbDiff Scratch`")
	frappe.db.sql_ddl(SCRATCH_DDL)
	records = []
	stderr = sys.stderr
	only = [o for o in os.environ.get("DB_DIFF_ONLY", "").split("\x1f") if o]
	faults = TestFaults()
	for n, (label, code, mode) in enumerate(C.CASES, 1):
		if only and not any(o in label for o in only):
			continue
		rec = {"n": n, "label": label, "mode": mode}
		faults.start()
		reset()
		if getattr(C, "BEFORE_CASE", None):
			exec(C.BEFORE_CASE, scope)
		if label in C.SETUP:
			# No rollback here: the transaction's value_cache stays warm too.
			try:
				setup(C.SETUP[label], scope)
			except Exception as e:
				# A SETUP that fails is a broken case on this side; the case does not run.
				faults.stop()
				rec["harness_error"] = f"SETUP failed: {harness_error(e) or f'{type(e).__name__}: {e}'}"
				rec["messages"] = []
				after_case(scope)
				records.append(rec)
				continue
		for key in C.FORGET.get(label, ()):
			forget(key)
		placeholders()
		marker(f"db-diff-case:{n}")
		sys.stderr = io.StringIO()
		try:
			value = evaluate(code, scope)
			if mode in ("walk", "both"):
				text, params = value.walk()
				rec["walk"] = [text, enc(params)]
				rec["get_sql"] = value.get_sql()
			if mode == "both":
				value = value.run()
			if mode != "walk":
				rec["result"] = enc(value)
		except Exception as e:
			rec["error"] = error(e)
			if (h := harness_error(e)) is not None:
				rec["harness_error"] = h
			if isinstance(e, NotImplementedError):
				rec["traceback"] = traceback.format_exc()[-2000:]
		finally:
			sys.stderr = stderr
		if (names := placeholders()) and rec.get("error", {}).get("class") != "builtins.NotImplementedError":
			rec["error"] = {"class": "builtins.NotImplementedError", "args": enc([f"reached while the case ran: {', '.join(names)}"])}
		if (seen := faults.stop()) and "harness_error" not in rec:
			rec["harness_error"] = "; ".join(seen)
		rec["messages"] = [EXC_ID.sub("'__frappe_exc_id': '<id>'", ADDRESS.sub("", str(m))) for m in (frappe.local.message_log or [])]
		reset()
		try:
			marker(f"db-diff-case:{n}:end")
		except Exception as e:
			rec["marker_error"] = error(e)
		try:
			after_case(scope)
		except Exception as e:
			rec["cleanup_error"] = error(e)
		records.append(rec)
	frappe.db.sql_ddl("drop table if exists `tabDbDiff Scratch`")
	frappe.db.commit()
	out = {
		"frappe": os.path.dirname(frappe.__file__),
		"connection_id": connection_id,
		"db_name": frappe.conf.db_name,
		"records": records,
	}
	with open(OUT, "w") as f:
		json.dump(out, f, indent=1, default=str)
	queued_jobs.drop_new(frappe, jobs)
	frappe.destroy()


main()
