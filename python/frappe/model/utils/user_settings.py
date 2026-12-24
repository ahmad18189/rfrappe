"""`frappe.model.utils.user_settings` (frappe:frappe/model/utils/user_settings.py), in Rust
(`rust:model_utils`), on stock's shared `_user_settings` hash (decision 0005). The whitelisted
`save`/`get` are thin wrappers, as stock's."""

import json

import frappe
from frappe import _core


def get_user_settings(doctype, for_update=False):
	"""user_settings.py:13-27."""
	return _core.user_settings_get(doctype, for_update)


def update_user_settings(doctype, user_settings, for_update=False):
	"""user_settings.py:30-43."""
	return _core.user_settings_update(doctype, user_settings, for_update)


def clear_user_settings_cache(doctype: str):
	"""user_settings.py:46-55 (`rust:doctype_cache`, BOT-03 batch 5e)."""
	_core.user_settings_clear_cache(doctype)


def sync_user_settings():
	"""user_settings.py:58-74."""
	return _core.user_settings_sync()


@frappe.whitelist()
def save(doctype: str, user_settings: str):
	"""user_settings.py:77-81."""
	user_settings = json.loads(user_settings or "{}")
	update_user_settings(doctype, user_settings)
	return user_settings


@frappe.whitelist()
def get(doctype: str):
	"""user_settings.py:84-86."""
	return get_user_settings(doctype)


def update_user_settings_data(
	user_setting, fieldname, old, new, condition_fieldname=None, condition_values=None
):
	"""user_settings.py:89-116."""
	return _core.user_settings_update_data(
		user_setting, fieldname, old, new, condition_fieldname, condition_values
	)


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise NotImplementedError(f"frappe.model.utils.user_settings.{name} is not implemented in RFrappe yet")
