"""Values nested too deep, or that contain themselves, end in RecursionError and not in a dead process
(crates/frappe-py/src/recursion.rs). The comparison with stock is tools/deep-values; these keep the
check under the ordinary test run. Each case runs in a child process: a stack overflow is a signal, and
would end pytest with it."""

import resource
import subprocess
import sys
import textwrap

import pytest

PRELUDE = """
import os, sys, threading
import frappe
DEEP = 100000

def nest(make, value, n=DEEP):
	for _ in range(n):
		value = make(value)
	return value

def query(**kwargs):
	return frappe.qb.get_query("Probe Parent", **kwargs)

NAME = ["name", "=", "x"]
"""
EPILOGUE = """
def run():
	frappe.init(sys.argv[1], sites_path=sys.argv[2])
	frappe.connect()
	try:
		case()
		print("OK")
	except BaseException as e:
		print(type(e).__name__)

if sys.argv[3] == "main":
	run()
else:
	threading.stack_size(int(sys.argv[3]))
	t = threading.Thread(target=run)
	t.start()
	t.join()
sys.stdout.flush()
os._exit(0)
"""
CASES = {
	"filters deep": """
		def case():
			query(filters=nest(lambda x: [x, "or", NAME], [NAME, "or", NAME]))
	""",
	"filters itself": """
		def case():
			value = [NAME, "and"]
			value.append(value)
			query(filters=value)
	""",
	"function deep": """
		def case():
			query(fields=[nest(lambda x: {"IFNULL": [x, "'x'"]}, "name")])
	""",
	"function itself": """
		def case():
			value = {}
			value["IFNULL"] = [value, "'x'"]
			query(fields=[value])
	""",
	"operator deep": """
		def case():
			query(fields=[nest(lambda x: {"ADD": [x, 1]}, 1)])
	""",
	"values() deep": """
		def case():
			query(filters={"name": ["in", nest(lambda x: {"a": x}.values(), "x")]})
	""",
	"document saved in on_update": """
		def case():
			from frappe.model.document import Document
			class ProbeParent(Document):
				def on_update(self):
					self.save()
			frappe.controllers.setdefault(frappe.local.site, {})["Probe Parent"] = ProbeParent
			frappe.get_doc({"doctype": "Probe Parent", "name": "P-deep", "title": "t"}).insert()
	""",
}


def child(site, case, where="main", **kwargs):
	code = PRELUDE + textwrap.dedent(case) + EPILOGUE
	r = subprocess.run(
		[sys.executable, "-c", code, site.name, site.sites_path, str(where)], capture_output=True, text=True, timeout=120, **kwargs
	)
	return r.returncode, r.stdout.split()[-1:], r.stderr[-300:]


# The main thread, a gunicorn thread of the usual size, and a small one, which keeps a quarter free.
@pytest.mark.parametrize("where", ["main", 8 << 20, 1 << 20])
@pytest.mark.parametrize("case", CASES)
def test_too_deep_is_an_error(site, case, where):
	assert child(site, CASES[case], where)[:2] == (0, ["RecursionError"])


@pytest.mark.skipif(resource.getrlimit(resource.RLIMIT_STACK)[1] != resource.RLIM_INFINITY, reason="the hard limit is lower")
def test_with_an_unlimited_stack(site):
	"""Nothing is short there: the number of levels stops the recursion."""
	limits = (resource.RLIM_INFINITY, resource.RLIM_INFINITY)
	answer = child(site, CASES["filters itself"], preexec_fn=lambda: resource.setrlimit(resource.RLIMIT_STACK, limits))
	assert answer[:2] == (0, ["RecursionError"])


def test_what_is_not_too_deep(site):
	"""An ordinary nesting is read, and a check on a cache value is a loop, whatever its depth."""
	case = """
		def case():
			from frappe import _core
			sql = query(filters=nest(lambda x: [x, "or", NAME], [NAME, "or", NAME], 20)).get_sql()
			assert sql.count("`name`") >= 22, sql
			assert _core.cache_refused_type(nest(lambda x: [x], "x")) is None
			assert _core.cache_refused_type(nest(lambda x: {"a": x}, object())) == "builtins.object"
	"""
	assert child(site, case)[:2] == (0, ["OK"])
