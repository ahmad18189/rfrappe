"""frappe:frappe/defaults.py: setting and clearing a default, in Rust (`rust:defaults`, BOT-03 batch 5e).
Reading a user's or the site's defaults through this module is not built and fails visibly."""

from frappe import _core
from frappe.cache_manager import clear_defaults_cache, common_default_keys  # noqa: F401
from frappe.query_builder import DocType  # noqa: F401


def set_default(key, value, parent, parenttype="__default"):
	"""defaults.py:153-182."""
	_core.defaults_set_default(key, value, parent, parenttype)


def add_default(key, value, parent, parenttype=None):
	"""defaults.py:185-197."""
	_core.defaults_add_default(key, value, parent, parenttype)


def clear_default(key=None, value=None, parent=None, name=None, parenttype=None):
	"""defaults.py:200-238."""
	_core.defaults_clear_default(key, value, parent, name, parenttype)


def _clear_cache(parent):
	"""defaults.py:276-279."""
	_core.defaults_clear_cache(parent)


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise NotImplementedError(f"frappe.defaults.{name} is not implemented in RFrappe yet")
