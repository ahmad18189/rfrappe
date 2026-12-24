"""`frappe.utils.telemetry.pulse.client` (frappe:frappe/utils/telemetry/pulse/client.py): whether the
site has telemetry on. The client itself is not built and fails visibly: RFrappe sends nothing."""

from frappe import _core


def is_enabled() -> bool:
	"""pulse/client.py:10-20."""
	return _core.pulse_is_enabled()


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise NotImplementedError(f"frappe.utils.telemetry.pulse.client.{name} is not implemented in RFrappe yet")
