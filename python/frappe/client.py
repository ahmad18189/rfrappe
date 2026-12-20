"""`frappe.client` (frappe:frappe/client.py): the whitelisted calls piece 3 serves. Each is the
document lifecycle, which Rust runs; the rest of the module is not built."""

import json

import frappe


@frappe.whitelist(methods=["POST", "PUT"])
def submit(doc):
	"""frappe:frappe/client.py:304-314."""
	if isinstance(doc, str):
		doc = json.loads(doc)
	doc = frappe.get_doc(doc)
	doc.submit()
	return doc.copy_with_fieldlevel_read_permissions().as_dict()


@frappe.whitelist(methods=["POST", "PUT"])
def cancel(doctype, name):
	"""frappe:frappe/client.py:317-326."""
	wrapper = frappe.get_doc(doctype, name)
	wrapper.cancel()
	return wrapper.copy_with_fieldlevel_read_permissions().as_dict()


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise NotImplementedError(f"frappe.client.{name} is not implemented in RFrappe yet")
