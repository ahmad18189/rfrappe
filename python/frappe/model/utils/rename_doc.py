"""frappe:frappe/model/utils/rename_doc.py, in Rust (`rust:rename`)."""

from frappe import _core


def update_linked_doctypes(doctype, docname, linked_to, value, ignore_doctypes=None):
	"""utils/rename_doc.py:10-29."""
	return _core.rename_update_linked_doctypes(doctype, docname, linked_to, value, ignore_doctypes)


def get_fetch_fields(doctype, linked_to, ignore_doctypes=None):
	"""utils/rename_doc.py:32-63."""
	return _core.rename_get_fetch_fields(doctype, linked_to, ignore_doctypes)
