"""frappe:frappe/utils/user.py: `UserPermissions` (`frappe.get_user()`) as far as `get_can_read`, in
Rust (`rust:desk_user`, BOT-03 batch 5a), through stock's `user_doc` hash and its
`active_domains`/`active_modules` keys (decision 0005). Its other methods and the module's
functions are not built and fail visibly."""

from frappe import _core

_NOT_BUILT = frozenset(
	(
		"build_doctype_map",
		"build_perm_map",
		"get_defaults",
		"_get",
		"load_user_default_workspace",
		"load_user",
		"get_all_reports",
	)
)


class UserPermissions:
	"""utils/user.py:20-219. A user permission object can be accessed as `frappe.get_user()`."""

	def __init__(self, name=""):
		_core.user_perms_init(self, name)

	def get_roles(self):
		"""utils/user.py:68-72."""
		return _core.user_perms_get_roles(self)

	def build_permissions(self):
		"""utils/user.py:107-202, with build_doctype_map and build_perm_map (:74-105)."""
		return _core.user_perms_build_permissions(self)

	def get_can_read(self):
		"""utils/user.py:215-219."""
		return _core.user_perms_get_can_read(self)

	def __getattr__(self, name):
		if name in _NOT_BUILT:
			raise NotImplementedError(f"UserPermissions.{name} is not implemented in RFrappe yet")
		raise AttributeError(f"'UserPermissions' object has no attribute {name!r}")


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise NotImplementedError(f"frappe.utils.user.{name} is not implemented in RFrappe yet")
