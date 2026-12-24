"""frappe:frappe/core/doctype/role_profile/role_profile.py, in Rust (`rust:user_doc`, BOT-03 batch 6b1): the
roles a User's save takes from his Role Profiles, and the job that saves the users of a changed one."""

from frappe import _core
from frappe.model.document import Document


class RoleProfile(Document):
	def autoname(self):
		"""role_profile.py:24-26."""
		self.name = self.role_profile

	def on_update(self):
		"""role_profile.py:28-35."""
		_core.role_profile_on_update(self)

	def update_all_users(self):
		"""role_profile.py:37-42."""
		_core.role_profile_update_all_users(self)

	def get_permission_log_options(self, event=None):
		"""role_profile.py:44-45."""
		return {"fields": ["roles"]}
