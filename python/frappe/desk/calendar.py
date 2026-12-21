"""frappe:frappe/desk/calendar.py: `get_event_conditions` and the calendar's `get_events`, in Rust
(`rust:desk`, BOT-03 batch 5a). `update_event` is not built."""

from datetime import date

import frappe
from frappe import _core


def get_event_conditions(doctype, filters=None):
	"""calendar.py:24-31."""
	return _core.calendar_get_event_conditions(doctype, filters)


@frappe.whitelist()
def get_events(
	doctype: str,
	start: str | date,
	end: str | date,
	field_map: str,
	filters: str | None = None,
	fields: str | list[str] | None = None,
	order_by: str | None = None,
):
	"""calendar.py:34-77."""
	return _core.calendar_get_events(doctype, start, end, field_map, filters, fields, order_by)


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise NotImplementedError(f"frappe.desk.calendar.{name} is not implemented in RFrappe yet")
