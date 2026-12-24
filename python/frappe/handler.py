"""`frappe.handler` (frappe:frappe/handler.py): `execute_cmd`, which scripts call methods through
(BOT-03 batch 1c). The routes themselves are Rust's (`crates/frappe-py/src/serve.rs`).
"""

import frappe.sessions  # noqa: F401  (frappe:frappe/handler.py:12)
from frappe import _core


def execute_cmd(cmd, from_async=False):
	"""frappe:frappe/handler.py:68-89."""
	if from_async:
		raise NotImplementedError("execute_cmd(from_async=True) is not implemented in RFrappe yet")
	return _core.execute_cmd(cmd)


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise NotImplementedError(f"{__name__}.{name} is not implemented in RFrappe yet")
