"""`frappe.core.api.file` (frappe:frappe/core/api/file.py): the largest file a site takes (BOT-03 batch
1c). The rest of the module is not built."""

import frappe
from frappe import _core


@frappe.whitelist(allow_guest=True)
def get_max_file_size() -> int:
	"""frappe:frappe/core/api/file.py:85-90, in bytes."""
	return _core.file_get_max_file_size()


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise NotImplementedError(f"frappe.core.api.file.{name} is not implemented in RFrappe yet")
