"""frappe:frappe/email/doctype/document_follow/document_follow.py: the controller (an empty class)
and its permission handlers, which are Rust built-ins (frappe_core::hooks::BUILT_PERMISSION_HANDLERS,
rust:permissions)."""

from frappe import _core
from frappe.model.document import Document


def get_permission_query_conditions(user):
	"""document_follow.py:8-15."""
	return _core.perm_builtin_query_conditions(
		"frappe.email.doctype.document_follow.document_follow.get_permission_query_conditions", user
	)


def has_permission(doc, ptype="read", user=None):
	"""document_follow.py:18-24."""
	return _core.perm_builtin_has_permission(
		"frappe.email.doctype.document_follow.document_follow.has_permission", doc, ptype, user
	)


class DocumentFollow(Document):
	pass
