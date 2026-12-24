"""frappe:frappe/defaults.py (BOT-03 batch 6a): the default values of a user and of the site. Each
function is one call into Rust (`rust:defaults`), over stock's shared `defaults::{parent}` entries
(decision 0005). DefaultValue rows are identified by their parent: a user, `__default` or `__global`."""

import frappe
from frappe import _core
from frappe.cache_manager import clear_defaults_cache, common_default_keys  # noqa: F401
from frappe.query_builder import DocType  # noqa: F401
from frappe.utils.data import cstr  # noqa: F401


def set_user_default(key, value, user=None, parenttype=None):
	"""defaults.py:12-13."""
	set_default(key, value, user or frappe.session.user, parenttype)


def add_user_default(key, value, user=None, parenttype=None):
	"""defaults.py:16-17."""
	add_default(key, value, user or frappe.session.user, parenttype)


def get_user_default(key, user=None):
	"""defaults.py:20-43."""
	return _core.defaults_get_user_default(key, user)


def get_user_permission_default(key, defaults, user=None):
	"""defaults.py:46-61."""
	return _core.defaults_get_user_permission_default(key, defaults, user)


def get_user_default_as_list(key, user=None):
	"""defaults.py:64-79."""
	return _core.defaults_get_user_default_as_list(key, user)


def is_a_user_permission_key(key):
	"""defaults.py:82-83."""
	return _core.defaults_is_a_user_permission_key(key)


def not_in_user_permission(key, value, user=None):
	"""defaults.py:86-97."""
	return _core.defaults_not_in_user_permission(key, value, user)


def get_user_permissions(user=None):
	"""defaults.py:100-106."""
	from frappe.core.doctype.user_permission.user_permission import (
		get_user_permissions as _get_user_permissions,
	)

	return _get_user_permissions(user)


def get_defaults(user=None):
	"""defaults.py:109-122."""
	return _core.defaults_get_defaults(user)


def clear_user_default(key, user=None):
	"""defaults.py:125-126."""
	clear_default(key, parent=user or frappe.session.user)


def set_global_default(key, value):
	"""defaults.py:132-133."""
	set_default(key, value, "__default")


def add_global_default(key, value):
	"""defaults.py:136-137."""
	add_default(key, value, "__default")


def get_global_default(key):
	"""defaults.py:140-147."""
	return _core.defaults_get_global_default(key)


def set_default(key, value, parent, parenttype="__default"):
	"""defaults.py:153-182."""
	_core.defaults_set_default(key, value, parent, parenttype)


def add_default(key, value, parent, parenttype=None):
	"""defaults.py:185-197."""
	_core.defaults_add_default(key, value, parent, parenttype)


def clear_default(key=None, value=None, parent=None, name=None, parenttype=None):
	"""defaults.py:200-238."""
	_core.defaults_clear_default(key, value, parent, name, parenttype)


def get_defaults_for(parent="__default"):
	"""defaults.py:241-273."""
	return _core.defaults_get_defaults_for(parent)


def _clear_cache(parent):
	"""defaults.py:276-279."""
	_core.defaults_clear_cache(parent)
