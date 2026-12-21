"""frappe:frappe/desk/like.py (BOT-03 batch 5b): likes, in Rust (`rust:desk_form`)."""

import frappe
from frappe import _core
from frappe.database.schema import add_column  # noqa: F401
from frappe.desk.form.document_follow import _follow_document  # noqa: F401


@frappe.whitelist()
def toggle_like(doctype: str, name: str, add: str | bool = False):
	"""like.py:15-27."""
	_core.like_toggle_like(doctype, name, add)


def _toggle_like(doctype, name, add, user=None):
	"""like.py:30-67."""
	return _core.like_private_toggle_like(doctype, name, add, user)


def remove_like(doctype, name):
	"""like.py:70-89."""
	return _core.like_remove_like(doctype, name)


def add_comment(doctype, name):
	"""like.py:92-94."""
	return _core.like_add_comment(doctype, name)
