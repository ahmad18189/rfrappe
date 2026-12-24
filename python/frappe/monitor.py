"""frappe:frappe/monitor.py: what a report adds to the request's monitor, and the request's trace id
(`rust:report`, BOT-03 batch 5d). The monitor itself (`monitor` in the site's config) is not built."""

import re

from frappe import _core

# monitor.py:21-22
TRACE_ID_PATTERN = re.compile(r"[0-9a-fA-F-]{8,64}")


def add_data_to_monitor(**kwargs) -> None:
	"""monitor.py:35-39."""
	_core.monitor_add_data_to_monitor(kwargs)


def get_trace_id() -> str | None:
	"""monitor.py:42-45."""
	return _core.monitor_get_trace_id()


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise NotImplementedError(f"frappe.monitor.{name} is not implemented in RFrappe yet")
