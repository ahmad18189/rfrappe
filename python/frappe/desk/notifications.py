"""`frappe.desk.notifications` (frappe:frappe/desk/notifications.py): the notification config and
its count cache as document saves use them, in Rust (`rust:notifications`), the counts
(`get_notifications`, `clear_notifications`, `rust:desk_user`, BOT-03 batch 5a), and mentions
(`notify_mentions`, `extract_mentions`, `rust:desk_form`, batch 5b) with the notification log
names stock imports here (notifications.py:9-13). get_open_count and the rest are not built and
fail visibly."""

import frappe
from frappe import _core
from frappe.desk.doctype.notification_log.notification_log import (  # noqa: F401
	enqueue_create_notification,
	get_title,
	get_title_html,
)
from frappe.desk.doctype.notification_settings.notification_settings import get_subscribed_documents  # noqa: F401
from frappe.utils import get_fullname, unique  # noqa: F401


@frappe.whitelist()
@frappe.read_only()
def get_notifications():
	"""notifications.py:20-48."""
	return _core.notifications_get_notifications()


def clear_notifications(user=None):
	"""notifications.py:139-154."""
	return _core.notifications_clear_notifications(user)


def clear_notification_config(user):
	"""notifications.py:157-158."""
	return _core.notifications_clear_notification_config(user)


def delete_notification_count_for(doctype):
	"""notifications.py:161-162."""
	return _core.notifications_delete_notification_count_for(doctype)


@frappe.whitelist()
def get_notification_info():
	"""notifications.py:179-202."""
	return _core.notifications_get_notification_info()


def get_filters_for(doctype):
	"""notifications.py:234-238."""
	return _core.notifications_get_filters_for(doctype)


def get_notification_config():
	"""notifications.py:205-231."""
	return _core.notifications_get_notification_config()


def clear_doctype_notifications(doc, method=None, *args, **kwargs):
	"""notifications.py:165-176."""
	return _core.notifications_clear_doctype_notifications(doc, method)


def notify_mentions(ref_doctype, ref_name, content, source_doctype=None, source_name=None, previous_content=None):
	"""notifications.py:460-505."""
	return _core.notifications_notify_mentions(ref_doctype, ref_name, content, source_doctype, source_name, previous_content)


def extract_mentions(txt):
	"""notifications.py:507-523."""
	return _core.notifications_extract_mentions(txt)


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise NotImplementedError(f"frappe.desk.notifications.{name} is not implemented in RFrappe yet")
