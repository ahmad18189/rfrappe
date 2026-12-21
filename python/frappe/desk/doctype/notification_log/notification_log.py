"""frappe:frappe/desk/doctype/notification_log/notification_log.py (BOT-03 batch 5b): the
Notification Log controller and the helpers apps call, each one call into Rust
(`rust:desk_assign`); its permission handlers are Rust built-ins. Sending the notification email
(`send_notification_email`, notification_log.py:201-230) is not built: a log whose recipient
would be emailed fails visibly. The whitelisted readers (get_notification_logs, mark_as_read and
the rest) are not built."""

from frappe import _core
from frappe.desk.doctype.notification_settings.notification_settings import (  # noqa: F401
	is_email_notifications_enabled_for_type,
	is_notifications_enabled,
)
from frappe.model.document import Document


class NotificationLog(Document):
	def before_insert(self):
		_core.notification_log_before_insert(self)

	def after_insert(self):
		_core.notification_log_after_insert(self)


def get_skip_email_types() -> set[str]:
	"""notification_log.py:95-97."""
	return _core.notification_log_hook_set("notification_skip_email_types")


def get_self_notify_types() -> set[str]:
	"""notification_log.py:100-102."""
	return _core.notification_log_hook_set("notification_self_notify_types")


def get_permission_query_conditions(for_user):
	"""notification_log.py:105-112."""
	return _core.perm_builtin_query_conditions(
		"frappe.desk.doctype.notification_log.notification_log.get_permission_query_conditions", for_user
	)


def has_permission(doc, ptype="read", user=None):
	"""notification_log.py:115-118."""
	return _core.perm_builtin_has_permission(
		"frappe.desk.doctype.notification_log.notification_log.has_permission", doc, ptype, user
	)


def get_title(doctype, docname, title_field=None):
	"""notification_log.py:121-126."""
	return _core.notification_log_get_title(doctype, docname, title_field)


def get_title_html(title):
	"""notification_log.py:129-130."""
	return f'<b class="subject-title">{title}</b>'


def enqueue_create_notification(users: list[str] | str, doc: dict, dedupe_on: list[str] | None = None):
	"""notification_log.py:133-163."""
	return _core.notification_log_enqueue_create_notification(users, doc, dedupe_on)


def make_notification_logs(doc, users):
	"""notification_log.py:166-178."""
	return _core.notification_log_make_notification_logs(doc, users)


def set_notifications_as_unseen(user):
	"""notification_log.py:309-313."""
	return _core.notification_log_set_notifications_as_unseen(user)


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise NotImplementedError(
		f"frappe.desk.doctype.notification_log.notification_log.{name} is not implemented in RFrappe yet"
	)
