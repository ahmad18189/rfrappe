"""frappe:frappe/core/doctype/domain_settings/domain_settings.py: `get_active_domains` and
`get_active_modules`, in Rust (`rust:desk_user`, BOT-03 batch 5a), through stock's
`active_domains`/`active_modules` keys (decision 0005). The Domain Settings controller is not
built and fails visibly."""

from frappe import _core


def get_active_domains():
	"""domain_settings.py:76-91."""
	return _core.domain_settings_get_active_domains()


def get_active_modules():
	"""domain_settings.py:94-105."""
	return _core.domain_settings_get_active_modules()


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise NotImplementedError(f"frappe.core.doctype.domain_settings.domain_settings.{name} is not implemented in RFrappe yet")
