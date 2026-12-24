"""frappe:frappe/desk/doctype/event/event.py: `get_events`, in Rust (`rust:desk_event`, BOT-03 batch
5a), which Frappe's notification counts read, and the permission handlers (Rust built-ins of the
permission engine; as functions, batch 5e). Reading an Event needs no code of the controller. What a save
or a deletion does (:99-238) and the rest of the module are not built and fail visibly."""

from datetime import date
from typing import Any

import frappe
from frappe import _core
from frappe.model.document import Document
from frappe.utils.caching import http_cache

weekdays = ["monday", "tuesday", "wednesday", "thursday", "friday", "saturday", "sunday"]


def _not_built(name):
	return NotImplementedError(f"frappe.desk.doctype.event.event.{name} is not implemented in RFrappe yet")


class Event(Document):
	def validate(self):
		raise _not_built("Event.validate")

	def before_save(self):
		raise _not_built("Event.before_save")

	def on_update(self):
		raise _not_built("Event.on_update")

	def on_trash(self):
		raise _not_built("Event.on_trash")


def _unbuilt_method(name):
	def method(self, *args, **kwargs):
		raise _not_built(name)

	return method


for _name in (
	"add_participant",
	"add_participants",
	"create_communication",
	"remove_event_from_user_settings",
	"set_participants_email",
	"sync_communication",
	"update_communication",
):
	setattr(Event, _name, _unbuilt_method(f"Event.{_name}"))


def get_permission_query_conditions(user):
	"""event.py:286-295."""
	return _core.perm_builtin_query_conditions(
		"frappe.desk.doctype.event.event.get_permission_query_conditions", user
	)


def has_permission(doc, ptype=None, user=None):
	"""event.py:298-308."""
	return _core.event_has_permission(doc, ptype, user)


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
	raise _not_built(name)
