"""`frappe.desk.notifications` (frappe:frappe/desk/notifications.py): the notification config and
its count cache as document saves use them, in Rust (`rust:notifications`). The counts, the
notification log and the rest are not built and fail visibly."""

from frappe import _core


def get_notification_config():
	"""notifications.py:205-231."""
	return _core.notifications_get_notification_config()


def clear_doctype_notifications(doc, method=None, *args, **kwargs):
	"""notifications.py:165-176."""
	return _core.notifications_clear_doctype_notifications(doc, method)


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise NotImplementedError(f"frappe.desk.notifications.{name} is not implemented in RFrappe yet")
