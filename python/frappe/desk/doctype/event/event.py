"""frappe:frappe/desk/doctype/event/event.py: `get_events`, in Rust (`rust:desk_event`, BOT-03 batch
5a), which Frappe's notification counts read. The Event controller, its permission handlers and
the rest of the module are not built and fail visibly."""

from datetime import date
from typing import Any

import frappe
from frappe import _core
from frappe.utils.caching import http_cache

weekdays = ["monday", "tuesday", "wednesday", "thursday", "friday", "saturday", "sunday"]


@frappe.whitelist()
@http_cache(max_age=5 * 60, stale_while_revalidate=60 * 60)
def get_events(
	start: str | date,
	end: str | date,
	user: str | None = None,
	for_reminder: bool = False,
	filters: str | list | dict[str, Any] | None = None,
) -> list[frappe._dict]:
	"""event.py:342-525."""
	return _core.event_get_events(start, end, user, for_reminder, filters)


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise NotImplementedError(f"frappe.desk.doctype.event.event.{name} is not implemented in RFrappe yet")
