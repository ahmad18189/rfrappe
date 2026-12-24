"""`frappe.utils.modules` (frappe:frappe/utils/modules.py): the modules of the installed apps a user
sees, in Rust (`rust:utils_misc`, BOT-03 batch 1b). The rest of the module fails visibly."""

from frappe import _core
from frappe.utils.caching import redis_cache


def get_blocked_modules(user: str | None = None) -> list[str]:
	"""modules.py:26-42."""
	return _core.modules_get_blocked_modules(user)


def is_module_visible(module: str | None, user: str | None = None) -> bool:
	"""modules.py:45-57: navigation only, never a permission."""
	if not module:
		return True
	return module not in get_blocked_modules(user)


def get_visible_modules(modules: list[str], user: str | None = None) -> list[str]:
	"""modules.py:60-64."""
	return _core.modules_get_visible_modules(modules, user)


def get_modules_from_all_apps_for_user(user: str | None = None) -> list[dict]:
	"""modules.py:120-125."""
	return _core.modules_from_all_apps_for_user(user)


def get_modules_from_all_apps():
	"""modules.py:128-132."""
	return _core.modules_from_all_apps()


@redis_cache
def get_modules_from_app(app):
	"""modules.py:147-149."""
	return _core.modules_from_app(app)


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise NotImplementedError(f"frappe.utils.modules.{name} is not implemented in RFrappe yet")
