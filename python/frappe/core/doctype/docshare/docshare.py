"""frappe:frappe/core/doctype/docshare/docshare.py (BOT-03 batch 5b): the DocShare controller, each
method one call into Rust (`rust:desk_assign`). `on_doctype_update` is not built."""

from frappe import _core
from frappe.model.document import Document

exclude_from_linked_with = True


class DocShare(Document):
	no_feed_on_delete = True

	def validate(self):
		_core.docshare_validate(self)

	def cascade_permissions_downwards(self):
		_core.docshare_method(self, "cascade_permissions_downwards")

	def get_doc(self):
		return _core.docshare_method(self, "get_doc")

	def validate_user(self):
		_core.docshare_method(self, "validate_user")

	def check_share_permission(self):
		_core.docshare_method(self, "check_share_permission")

	def check_is_submittable(self):
		_core.docshare_method(self, "check_is_submittable")

	def after_insert(self):
		_core.docshare_after_insert(self)

	def on_trash(self):
		_core.docshare_on_trash(self)
