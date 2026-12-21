"""The Comment controller (frappe:frappe/core/doctype/comment/comment.py:15-121): each method is
one call into Rust (`rust:comment`). The whitelisted helpers and `on_doctype_update` are not
built."""

from frappe import _core
from frappe.desk.notifications import notify_mentions  # noqa: F401 (called by name from Rust)
from frappe.model.document import Document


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
