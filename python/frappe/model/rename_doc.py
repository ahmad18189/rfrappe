"""`frappe.model.rename_doc` (frappe:frappe/model/rename_doc.py): the rename is Rust's
(`rust:rename`); these are stock's signatures. The DocType rename helpers are not built."""

import frappe
from frappe import _core


def rename_doc(
	doctype=None,
	old=None,
	new=None,
	force=False,
	merge=False,
	ignore_permissions=False,
	ignore_if_exists=False,
	show_alert=True,
	rebuild_search=True,
	doc=None,
	validate=True,
):
	"""rename_doc.py:109-233."""
	return _core.rename_rename_doc(
		doctype,
		old,
		new,
		force,
		merge,
		ignore_permissions,
		ignore_if_exists,
		show_alert,
		rebuild_search,
		doc,
		validate,
	)


@frappe.whitelist(methods=["POST"])
def update_document_title(
	*,
	doctype: str,
	docname: str,
	title: str | None = None,
	name: str | None = None,
	merge: bool = False,
	enqueue: bool = False,
	**kwargs,
) -> str:
	"""rename_doc.py:23-106."""
	return _core.rename_update_document_title(doctype, docname, title, name, merge, enqueue, kwargs)


def bulk_rename(doctype: str, rows=None, via_console: bool = False):
	"""rename_doc.py:692-729."""
	return _core.rename_bulk_rename(doctype, rows, bool(via_console))


def get_link_fields(doctype: str):
	"""rename_doc.py:458-515."""
	return _core.links_get_link_fields(doctype)


def update_link_field_values(link_fields, old, new, doctype):
	"""rename_doc.py:419-455."""
	return _core.rename_update_link_field_values(link_fields, old, new, doctype)


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise NotImplementedError(f"frappe.model.rename_doc.{name} is not implemented in RFrappe yet")
