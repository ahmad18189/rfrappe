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


def harness_error(e):
	"""The text of a harness error, or None: a SyntaxError in the harness's code, or a NameError
	whose innermost frame is the harness's own code (the case, its SETUP, a block or the
	prelude), so a name the case uses is not bound. Such a case compares nothing."""
	if isinstance(e, SyntaxError) and e.filename in HARNESS_FILES:
		return f"{type(e).__name__} in {e.filename}: {e}"
	if isinstance(e, NameError):
		tb = e.__traceback__
		while tb is not None and tb.tb_next is not None:
			tb = tb.tb_next
		if tb is not None and tb.tb_frame.f_code.co_filename in HARNESS_FILES:
			return f"NameError in {tb.tb_frame.f_code.co_filename}: {e}"
	return None


def reset():
	frappe.local.flags.in_safe_exec = False
	frappe.local.flags.in_render_safe_exec = False
	frappe.db.MAX_WRITES_PER_TRANSACTION = 200_000
	frappe.db.auto_commit_on_many_writes = 0
	frappe.local.message_log = []


def main():
	frappe.init(SITE)
	frappe.connect()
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
	for n, (label, code, mode) in enumerate(C.CASES, 1):
		if only and not any(o in label for o in only):
			continue
		rec = {"n": n, "label": label, "mode": mode}
		reset()
		if label in C.SETUP:
			# No rollback here: the transaction's value_cache stays warm too.
			try:
				setup(C.SETUP[label], scope)
			except Exception as e:
				# A SETUP that fails is a broken case on this side; the case does not run.
				rec["harness_error"] = f"SETUP failed: {harness_error(e) or f'{type(e).__name__}: {e}'}"
				rec["messages"] = []
				frappe.db.rollback()
				records.append(rec)
				continue
		for key in C.FORGET.get(label, ()):
			forget(key)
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
		rec["messages"] = [EXC_ID.sub("'__frappe_exc_id': '<id>'", ADDRESS.sub("", str(m))) for m in (frappe.local.message_log or [])]
		reset()
		try:
			marker(f"db-diff-case:{n}:end")
		except Exception as e:
			rec["marker_error"] = error(e)
		try:
			frappe.db.rollback()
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
	frappe.destroy()


main()
