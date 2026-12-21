"""`frappe.model.delete_doc` (frappe:frappe/model/delete_doc.py): the job `delete_doc` enqueues
after its commit (:211-224) and the link lookups (:327-539). The deletion and the lookups are in
Rust (`_core.delete_doc`, `rust:links`)."""

from frappe import _core


def delete_dynamic_links(doctype, name):
	"""frappe:frappe/model/delete_doc.py:542-558."""
	return _core.delete_dynamic_links_job(doctype, name)


class LinkedDocumentsOverflow(Exception):
	"""A bounded link lookup reached its limit, so the linked set may be larger than it shows."""


def get_linked_docs(doc, method="Delete", limit: int | None = None) -> list[dict]:
	"""delete_doc.py:331-411."""
	return _core.links_get_linked_docs(doc, method, limit)


def check_if_doc_is_linked(doc, method="Delete"):
	"""delete_doc.py:414-421."""
	return _core.links_check_if_doc_is_linked(doc, method)


def get_dynamic_linked_docs(doc, method="Delete", limit: int | None = None) -> list[dict]:
	"""delete_doc.py:424-513."""
	return _core.links_get_dynamic_linked_docs(doc, method, limit)


def check_if_doc_is_dynamically_linked(doc, method="Delete"):
	"""delete_doc.py:516-523."""
	return _core.links_check_if_doc_is_dynamically_linked(doc, method)


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise NotImplementedError(f"frappe.model.delete_doc.{name} is not implemented in RFrappe yet")
