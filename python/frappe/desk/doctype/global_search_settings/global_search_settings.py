"""frappe:frappe/desk/doctype/global_search_settings/global_search_settings.py: the DocTypes a search
covers, in Rust (`rust:global_search`, BOT-03 batch 1b), from the shared `global_search` hash. The
controller, whose `validate` (:24-45) drops that hash, and the rest are not built and fail visibly."""

from frappe import _core


def get_doctypes_for_global_search():
	"""global_search_settings.py:48-53."""
	return _core.global_search_get_doctypes()


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise NotImplementedError(
		f"frappe.desk.doctype.global_search_settings.global_search_settings.{name} is not implemented in RFrappe yet"
	)
