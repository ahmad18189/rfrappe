"""`frappe.core.notifications` (frappe:frappe/core/notifications.py): Frappe's own
`notification_config` (hooks.py:100), read by `get_notification_config` in Rust
(`rust:notifications`). The count functions it names are not built and fail visibly."""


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


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise NotImplementedError(f"frappe.core.notifications.{name} is not implemented in RFrappe yet")
