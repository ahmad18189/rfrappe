"""System Settings (frappe:frappe/core/doctype/system_settings/system_settings.py).

RFrappe does not build Single DocTypes yet, so a System Settings document is never loaded or
saved here (the Rust lifecycle refuses it). The controller's hooks fail visibly rather than being
skipped if that changes; the module functions other code calls are built (decision 0005)."""

import frappe
from frappe import _core
from frappe.model.document import Document


class SystemSettings(Document):
	def validate(self):
		raise NotImplementedError("SystemSettings.validate is not implemented in RFrappe yet")

	def on_update(self):
		# Stock: set_defaults, clear_system_settings_cache, update_last_reset_password_date (:220-225).
		raise NotImplementedError("SystemSettings.on_update is not implemented in RFrappe yet")


def get_system_settings(key: str):
	"""frappe:frappe/core/doctype/system_settings/system_settings.py:280-290."""
	return frappe.get_system_settings(key)


def clear_system_settings_cache():
	"""frappe:frappe/core/doctype/system_settings/system_settings.py:293-296: the same shared keys
	stock deletes, so stock workers on this site reload System Settings."""
	_core.clear_system_settings_cache()
