"""frappe:frappe/utils/user.py: `UserPermissions` (`frappe.get_user()`) as far as `get_can_read`, in
Rust (`rust:desk_user`, BOT-03 batch 5a), through stock's `user_doc` hash and its
`active_domains`/`active_modules` keys (decision 0005), and the functions the apps call
(`rust:user_utils`, batch 1b). The class's other methods and the rest of the module's functions are
not built and fail visibly."""

from email.utils import formataddr  # noqa: F401  (called by name from Rust)

from frappe import _core
from frappe.query_builder import DocType, Order  # noqa: F401
from frappe.query_builder.functions import Concat_ws  # noqa: F401

_NOT_BUILT = frozenset(
	(
		"build_doctype_map",
		"build_perm_map",
		"get_defaults",
		"_get",
		"load_user_default_workspace",
		"load_user",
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

	def get_all_reports(self):
		"""utils/user.py:310-311, through `DeskViews.get_allowed_reports` (`rust:prepared_report`)."""
		return _core.prepared_report_all_reports()

	def __getattr__(self, name):
		if name in _NOT_BUILT:
			raise NotImplementedError(f"UserPermissions.{name} is not implemented in RFrappe yet")
		raise AttributeError(f"'UserPermissions' object has no attribute {name!r}")


def get_user_fullname(user: str) -> str:
	"""utils/user.py:314-323."""
	return _core.user_get_user_fullname(user)


def get_system_managers(only_name: bool = False, *, only_email: bool = False) -> list[str]:
	"""utils/user.py:339-372."""
	return _core.user_get_system_managers(only_name, only_email)


def add_role(user: str, role: str) -> None:
	"""utils/user.py:375-376."""
	_core.user_add_role(user, role)


def is_website_user(username: str | None = None) -> str | None:
	"""utils/user.py:430-431."""
	return _core.user_is_website_user(username)


def get_users_with_role(role: str) -> list[str]:
	"""utils/user.py:463-479."""
	return _core.user_get_users_with_role(role)


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise NotImplementedError(f"frappe.utils.user.{name} is not implemented in RFrappe yet")
