"""The Comment controller (frappe:frappe/core/doctype/comment/comment.py:15-121): each method is
one call into Rust (`rust:comment`). Its permission handlers (`rust:permissions`) and
`get_document_comments` (`rust:desk_load`) are BOT-03 batch 5c. The whitelisted helpers and
`on_doctype_update` are not built."""

from frappe import _core
from frappe.desk.notifications import notify_mentions  # noqa: F401 (called by name from Rust)
from frappe.model.document import Document
from frappe.permissions import get_doctypes_with_read, has_controller_permissions  # noqa: F401


class Comment(Document):
	no_feed_on_delete = True

	def after_insert(self):
		_core.comment_after_insert(self)

	def validate(self):
		_core.comment_validate(self)

	def on_update(self):
		_core.comment_on_update(self)

	def on_trash(self):
		_core.comment_on_trash(self)


MAX_COMMENT_CHAIN_DEPTH = 10


def has_permission(doc, ptype="read", user=None, debug=False):
	"""comment.py:134-160."""
	return _core.perm_builtin_has_permission("frappe.core.doctype.comment.comment.has_permission", doc, ptype, user)


def get_permission_query_conditions(user: str | None = None) -> str:
	"""comment.py:163-178."""
	return _core.perm_builtin_query_conditions(
		"frappe.core.doctype.comment.comment.get_permission_query_conditions", user
	)


def get_document_comments(
	reference_doctype: str,
	reference_name: str | int,
	fields: list[str],
	comment_types: list[str] | None = None,
	extra_filters: list | None = None,
	user: str | None = None,
	**kwargs,
) -> list:
	"""comment.py:181-219."""
	return _core.comment_get_document_comments(
		reference_doctype, reference_name, fields, comment_types, extra_filters, user, kwargs
	)
