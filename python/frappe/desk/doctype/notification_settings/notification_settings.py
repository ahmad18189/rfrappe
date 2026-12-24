"""frappe:frappe/desk/doctype/notification_settings/notification_settings.py: the controller and
the helpers the notification log reads (BOT-03 batches 4b and 5b), each one call into Rust
(`rust:notifications`, `rust:desk_assign`); the permission handlers are Rust built-ins.
`create_notification_settings` and the whitelisted setters are not built."""

import frappe
from frappe import _core
from frappe.model.document import Document


class NotificationSettings(Document):
	def on_update(self):
		"""notification_settings.py:35-38."""
		_core.notification_settings_on_update(self)


def is_notifications_enabled(user):
	"""notification_settings.py:41-45."""
	return _core.notification_settings_enabled(user, "enabled")


def is_email_notifications_enabled(user):
	"""notification_settings.py:48-52."""
	return _core.notification_settings_enabled(user, "enable_email_notifications")


def is_email_notifications_enabled_for_type(user, notification_type):
	"""notification_settings.py:70-98."""
	return _core.notification_settings_email_enabled_for_type(user, notification_type)


def toggle_notifications(user: str, enable: bool = False, ignore_permissions=False):
	"""notification_settings.py:132-141 (`rust:user_doc`, BOT-03 batch 5e)."""
	_core.notification_settings_toggle(user, enable, ignore_permissions)


@frappe.whitelist()
def get_subscribed_documents():
	"""notification_settings.py:144-158 (not routed here)."""
	return _core.notifications_get_subscribed_documents()


def get_permission_query_conditions(user):
	"""notification_settings.py:161-172."""
	return _core.perm_builtin_query_conditions(
		"frappe.desk.doctype.notification_settings.notification_settings.get_permission_query_conditions", user
	)


def has_permission(doc, ptype="read", user=None):
	"""notification_settings.py:175-187."""
	return _core.perm_builtin_has_permission(
		"frappe.desk.doctype.notification_settings.notification_settings.has_permission", doc, ptype, user
	)


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise NotImplementedError(
		f"frappe.desk.doctype.notification_settings.notification_settings.{name} is not implemented in RFrappe yet"
	)
