"""User Permission (frappe:frappe/core/doctype/user_permission/user_permission.py).

`get_user_permissions` is Rust's, over stock's shared `user_permissions` hash (decision 0005,
amendment). Saving a User Permission is not built: its hooks fail visibly."""

from frappe import _core
from frappe.model.document import Document


class UserPermission(Document):
	def validate(self):
		raise NotImplementedError("UserPermission.validate is not built in RFrappe yet (stock: user_permission.py:34-36)")

	def on_update(self):
		raise NotImplementedError("UserPermission.on_update is not built in RFrappe yet (stock: user_permission.py:38-40)")

	def on_trash(self):
		raise NotImplementedError("UserPermission.on_trash is not built in RFrappe yet (stock: user_permission.py:42-44)")


def get_user_permissions(user: str | None = None):
	"""frappe:frappe/core/doctype/user_permission/user_permission.py:95-152."""
	return _core.perm_get_user_permissions(user)


def get_permitted_documents(doctype):
	"""frappe:frappe/core/doctype/user_permission/user_permission.py:191-198."""
	return _core.perm_get_permitted_documents(doctype)
