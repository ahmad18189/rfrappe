"""`frappe.desk.notifications` (frappe:frappe/desk/notifications.py): the notification config and
its count cache as document saves use them, in Rust (`rust:notifications`), the counts
(`get_notifications`, `clear_notifications`, `rust:desk_user`, BOT-03 batch 5a), mentions
(`notify_mentions`, `extract_mentions`, `rust:desk_form`, batch 5b) with the notification log
names stock imports here (notifications.py:9-13), and a form's dashboard counts (`get_open_count`,
`rust:desk_counts`, batch 5c). The rest is not built and fails visibly."""

import json  # noqa: F401
from typing import Literal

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


@frappe.whitelist()
@frappe.read_only()
def get_open_count(doctype: str, name: str | int, items: str | list[str] | None = None):
	"""notifications.py:241-260."""
	return _core.notifications_get_open_count(doctype, name, items)


def _get_linked_document_counts(doctype: str, name: str, items=None):
	"""notifications.py:263-311."""
	return _core.notifications_get_linked_document_counts(doctype, name, items)


def get_internal_links(doc, link, link_doctype):
	"""notifications.py:314-335."""
	return _core.notifications_get_internal_links(doc, link, link_doctype)


def get_external_link_fieldname(doctype, links):
	"""notifications.py:338-339."""
	return _core.notifications_get_external_link_fieldname(doctype, links)


def get_external_link_fieldnames(doctype, links):
	"""notifications.py:342-350."""
	return _core.notifications_get_external_link_fieldnames(doctype, links)


def has_external_link_field(doctype, links):
	"""notifications.py:353-360."""
	return _core.notifications_has_external_link_field(doctype, links)


def get_child_doctypes_with_field(doctype, fieldname):
	"""notifications.py:363-368."""
	return _core.notifications_get_child_doctypes_with_field(doctype, fieldname)


def get_external_links(doctype, name, links, fieldname=None):
	"""notifications.py:371-389."""
	return _core.notifications_get_external_links(doctype, name, links, fieldname)


def get_external_links_in_child_tables(doctype, name, fieldname, child_doctypes, filters):
	"""notifications.py:392-426."""
	return _core.notifications_get_external_links_in_child_tables(doctype, name, fieldname, child_doctypes, filters)


def get_doc_count(doctype, filters) -> int | Literal["?"]:
	"""notifications.py:429-438."""
	return _core.notifications_get_doc_count(doctype, filters)


def get_dynamic_link_filters(doctype, links, fieldname):
	"""notifications.py:441-457."""
	return _core.notifications_get_dynamic_link_filters(doctype, links, fieldname)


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
