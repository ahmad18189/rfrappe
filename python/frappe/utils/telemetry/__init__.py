"""`frappe.utils.telemetry` (frappe:frappe/utils/telemetry/__init__.py): what the apps call of it
(BOT-03 batch 1b), in Rust (`rust:utils_misc`). RFrappe never sends or queues an event: `capture` does
nothing where telemetry is off, as in stock, and fails visibly where a site has turned it on."""

from frappe import _core
from frappe.utils import getdate  # noqa: F401
from frappe.utils.caching import site_cache

from .pulse.client import is_enabled as is_pulse_enabled


def capture(event, app, **kwargs):
	"""telemetry/__init__.py:29-31."""
	_core.telemetry_capture()


@site_cache(ttl=60 * 60 * 12)
def site_age():
	"""telemetry/__init__.py:47-53."""
	return _core.telemetry_site_age()


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise NotImplementedError(f"frappe.utils.telemetry.{name} is not implemented in RFrappe yet")
