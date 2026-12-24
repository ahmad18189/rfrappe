"""`frappe.utils.global_search` (frappe:frappe/utils/global_search.py): `search`, in Rust
(`rust:global_search`, BOT-03 batch 1b). What a save queues for the table is `rust:doc`'s; the job that
fills it and the rest of the module are not built and fail visibly."""

import frappe
from frappe import _core
from frappe.utils import cint  # noqa: F401


@frappe.whitelist()
def search(text: str, start: int = 0, limit: int = 20, doctype: str = ""):
	"""global_search.py:509-573."""
	return _core.global_search_search(text, start, limit, doctype)


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise NotImplementedError(f"frappe.utils.global_search.{name} is not implemented in RFrappe yet")
