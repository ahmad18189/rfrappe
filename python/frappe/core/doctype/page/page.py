"""frappe:frappe/core/doctype/page/page.py: `delete_custom_role`, which deleting a Report calls
(`rust:report_doc`, BOT-03 batch 5d). The Page controller is not built."""

from frappe import _core


def delete_custom_role(field, docname):
	"""page.py:310-313."""
	_core.page_delete_custom_role(field, docname)


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise NotImplementedError(f"frappe.core.doctype.page.page.{name} is not implemented in RFrappe yet")
