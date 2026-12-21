"""`frappe.model.mapper` (frappe:frappe/model/mapper.py): the mapping is Rust's (`rust:mapper`);
these are stock's signatures and whitelisting."""

import frappe
from frappe import _core
from frappe.model.document import Document


@frappe.whitelist()
def make_mapped_doc(method: str, source_name: str, selected_children: str | None = None, args: str | None = None):
	"""mapper.py:12-33."""
	return _core.mapper_make_mapped_doc(method, source_name, selected_children, args)


@frappe.whitelist()
def map_docs(method: str, source_names: str, target_doc: Document | dict | str, args: str | None = None):
	"""mapper.py:36-52."""
	return _core.mapper_map_docs(method, source_names, target_doc, args)


def get_mapped_doc(
	from_doctype,
	from_docname,
	table_maps,
	target_doc=None,
	postprocess=None,
	ignore_permissions=False,
	ignore_child_tables=False,
	cached=False,
):
	"""mapper.py:55-172."""
	return _core.mapper_get_mapped_doc(
		from_doctype,
		from_docname,
		table_maps,
		target_doc,
		postprocess,
		ignore_permissions,
		ignore_child_tables,
		cached,
	)


def map_doc(source_doc, target_doc, table_map, source_parent=None):
	"""mapper.py:175-186."""
	return _core.mapper_map_doc(source_doc, target_doc, table_map, source_parent)


def map_child_doc(source_d, target_parent, table_map, source_parent=None):
	"""mapper.py:265-279."""
	return _core.mapper_map_child_doc(source_d, target_parent, table_map, source_parent)


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise NotImplementedError(f"frappe.model.mapper.{name} is not implemented in RFrappe yet")
