"""frappe:frappe/apps.py: `get_apps`, the apps screen, in Rust (`rust:client`, BOT-03 batch 6b2). The default app,
the docked apps and the wizard's route are not built."""

import frappe
from frappe import _core
from frappe.utils.caching import request_cache


@frappe.whitelist()
@request_cache
def get_apps():
	"""apps.py:36-73."""
	return _core.apps_get_apps()


def _has_permission(path):
	"""An app's own check (apps.py:56-58). Rust calls it here, so an error in it is logged with its frames."""
	return frappe.get_attr(path)()


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise NotImplementedError(f"frappe.apps.{name} is not implemented in RFrappe yet")
