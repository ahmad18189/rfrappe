"""Mapper methods for BOT-03 batch 4b (tools/docs4b_corpus.py): the shape apps give
`frappe.model.mapper.make_mapped_doc` and `map_docs` (as ERPNext's `make_sales_invoice`)."""

import frappe
from frappe.model.mapper import get_mapped_doc


def _maps():
	return {
		"M5 Order": {"doctype": "M5 Map Target", "field_map": {"name": "m5_order"}},
		"M5 Order Item": {"doctype": "M5 Map Target Item", "field_map": {"parent": "m5_order", "name": "source_row"}},
	}


@frappe.whitelist()
def make_map_target(source_name, target_doc=None):
	def postprocess(source, target):
		target.memo = f"from {source.name}" + (f" {frappe.flags.args.memo}" if frappe.flags.args else "")
		target.status = ",".join(sorted(frappe.flags.selected_children or {}))

	return get_mapped_doc("M5 Order", source_name, _maps(), target_doc, postprocess)


def make_map_target_unlisted(source_name, target_doc=None):
	return get_mapped_doc("M5 Order", source_name, _maps(), target_doc)
