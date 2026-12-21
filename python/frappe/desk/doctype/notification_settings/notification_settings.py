"""frappe:frappe/desk/doctype/notification_settings/notification_settings.py: the controller
class, so a user's Notification Settings loads (get_subscribed_documents, read by
get_notification_config in rust:notifications). Saving one is not built: on_update would clear
the user's notification_config entry (:35-38)."""

from frappe import _core
from frappe.model.document import Document


class NotificationSettings(Document):
	def on_update(self):
		raise NotImplementedError(
			"Notification Settings.on_update (clear_notification_config, "
			"frappe:frappe/desk/doctype/notification_settings/notification_settings.py:35-38) "
			"is not implemented in RFrappe yet"
		)


def get_subscribed_documents():
	"""notification_settings.py:145-158 (whitelisted in stock; not routed here)."""
	return _core.notifications_get_subscribed_documents()


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise NotImplementedError(
		f"frappe.desk.doctype.notification_settings.notification_settings.{name} is not implemented in RFrappe yet"
	)
