"""frappe:frappe/core/doctype/role/role.py: `get_users` (BOT-03 batch 6a). A Role can be read; the hooks of
saving, renaming and replicating one are not built and fail visibly."""

from frappe import _core
from frappe.model.document import Document

STANDARD_ROLES = ("Administrator", "System Manager", "Script Manager", "All", "Guest")


def _not_built(name):
	def hook(self, *args, **kwargs):
		raise NotImplementedError(f"Role.{name} (frappe:frappe/core/doctype/role/role.py) is not implemented in RFrappe yet")

	return hook


class Role(Document):
	before_rename = _not_built("before_rename")
	after_insert = _not_built("after_insert")
	validate = _not_built("validate")
	on_update = _not_built("on_update")
	replicate_role = _not_built("replicate_role")


def get_users(role):
	"""role.py:148-152."""
	return _core.role_get_users(role)


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise NotImplementedError(f"frappe.core.doctype.role.role.{name} is not implemented in RFrappe yet")
