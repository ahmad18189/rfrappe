"""`frappe.model.delete_doc` (frappe:frappe/model/delete_doc.py): the job `delete_doc` enqueues
after its commit (:211-224). The deletion itself is in Rust (`_core.delete_doc`)."""

from frappe import _core


def delete_dynamic_links(doctype, name):
	"""frappe:frappe/model/delete_doc.py:542-558."""
	return _core.delete_dynamic_links_job(doctype, name)


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise NotImplementedError(f"frappe.model.delete_doc.{name} is not implemented in RFrappe yet")
