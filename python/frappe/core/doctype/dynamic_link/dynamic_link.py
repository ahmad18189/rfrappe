"""frappe:frappe/core/doctype/dynamic_link/dynamic_link.py: the row that links a document to any other
(BOT-03 batch 6b1). The controller has no code of its own; what its module does is Rust's (`rust:contact`)."""

import frappe
from frappe import _core
from frappe.model.document import Document


class DynamicLink(Document):
	pass


def on_doctype_update():
	"""dynamic_link.py:28-29."""
	frappe.db.add_index("Dynamic Link", ["link_doctype", "link_name"])


def deduplicate_dynamic_links(doc):
	"""dynamic_link.py:32-44."""
	_core.dynamic_link_deduplicate(doc)
