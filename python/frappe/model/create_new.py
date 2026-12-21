"""frappe:frappe/model/create_new.py: the new-document defaults are Rust's (`_core.new_doc_template`)."""

import frappe
from frappe import _core


def get_new_doc(doctype, parent_doc=None, parentfield=None, as_dict=False):
	"""frappe:frappe/model/create_new.py:18-31."""
	doc = _core.new_doc_template(doctype, parent_doc, parentfield)
	if as_dict:
		return doc
	return frappe.get_doc(doc)


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise NotImplementedError(f"frappe.model.create_new.{name} is not implemented in RFrappe yet")
