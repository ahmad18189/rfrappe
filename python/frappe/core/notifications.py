"""`frappe.core.notifications` (frappe:frappe/core/notifications.py): Frappe's own
`notification_config` (hooks.py:100), read by `get_notification_config` in Rust
(`rust:notifications`), and the two counts it names (`rust:desk_event`, BOT-03 batch 5a)."""

from frappe import _core


def get_notification_config():
	"""core/notifications.py:7-16."""
	return {
		"for_doctype": {
			"Error Log": {"seen": 0},
			"Communication": {"status": "Open", "communication_type": "Communication"},
			"ToDo": "frappe.core.notifications.get_things_todo",
			"Event": "frappe.core.notifications.get_todays_events",
			"Workflow Action": {"status": "Open"},
		},
	}


def get_things_todo(as_list=False):
	"""core/notifications.py:19-34."""
	return _core.notifications_get_things_todo(as_list)


def get_todays_events(as_list: bool = False):
	"""core/notifications.py:37-44."""
	from frappe.desk.doctype.event.event import get_events
	from frappe.utils import getdate

	today = getdate()
	events = get_events(today, today)
	return events if as_list else len(events)


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise NotImplementedError(f"frappe.core.notifications.{name} is not implemented in RFrappe yet")
