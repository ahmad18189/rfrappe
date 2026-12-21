"""The User Group controller (frappe:frappe/core/doctype/user_group/user_group.py:8-27): after
insert and on trash the shared `user_groups` key is deleted, in Rust (decision 0005, batch 5b)."""

from frappe import _core
from frappe.model.document import Document


class UserGroup(Document):
	def after_insert(self):
		_core.user_group_clear_cache()

	def on_trash(self):
		_core.user_group_clear_cache()
