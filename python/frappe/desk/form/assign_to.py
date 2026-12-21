"""frappe:frappe/desk/form/assign_to.py (BOT-03 batch 5b): assign and unassign through ToDo. Each
function is one call into Rust (`rust:desk_assign`); Rust calls this module's own functions by
name where stock does (`_add`, `set_status`, `remove`, `get`, `notify_assignment` and the names
stock imports here), so a replaced attribute is called as in stock."""

from typing import Any

import frappe
import frappe.share
import frappe.utils
from frappe import _core
from frappe.desk.doctype.notification_log.notification_log import (  # noqa: F401
	enqueue_create_notification,
	get_title,
	get_title_html,
)
from frappe.desk.form.document_follow import _follow_document  # noqa: F401
from frappe.utils import get_user_display_id  # noqa: F401
from frappe.utils.data import strip_html  # noqa: F401


class DuplicateToDoError(frappe.ValidationError):
	pass


def get(args=None):
	"""assign_to.py:27-41."""
	return _core.assign_get(args)


@frappe.whitelist()
def add(args: dict[str, Any] | None = None):
	"""assign_to.py:44-60."""
	return _core.assign_add(args)


def is_endpoint_call(method: str) -> bool:
	"""assign_to.py:63-69."""
	return _core.assign_is_endpoint_call(method)


def _add(args=None, *, ignore_permissions=False, validate_assignees=False):
	"""assign_to.py:72-161."""
	return _core.assign_private_add(args, ignore_permissions, validate_assignees)


@frappe.whitelist()
def add_multiple(args: dict[str, Any] | None = None):
	"""assign_to.py:164-173."""
	return _core.assign_add_multiple(args)


def close_all_assignments(doctype, name, ignore_permissions=False):
	"""assign_to.py:176-195."""
	return _core.assign_close_all_assignments(doctype, name, ignore_permissions)


@frappe.whitelist()
def remove(doctype: str, name: str | int, assign_to: str):
	"""assign_to.py:198-200."""
	return _core.assign_remove(doctype, name, assign_to)


def _remove(doctype, name, assign_to, ignore_permissions=False):
	"""assign_to.py:203-204."""
	return _core.assign_private_remove(doctype, name, assign_to, ignore_permissions)


@frappe.whitelist()
def remove_multiple(doctype: str, names: str):
	"""assign_to.py:207-218."""
	return _core.assign_remove_multiple(doctype, names)


@frappe.whitelist()
def close(doctype: str, name: str, assign_to: str):
	"""assign_to.py:221-226."""
	return _core.assign_close(doctype, name, assign_to)


def set_status(doctype, name, todo=None, assign_to=None, status="Cancelled", ignore_permissions=False):
	"""assign_to.py:229-258."""
	return _core.assign_set_status(doctype, name, todo, assign_to, status, ignore_permissions)


def reassign_assigned_to(doctype, name, removed_user):
	"""assign_to.py:261-279."""
	return _core.assign_reassign_assigned_to(doctype, name, removed_user)


def clear(doctype, name, ignore_permissions=False):
	"""assign_to.py:282-304."""
	return _core.assign_clear(doctype, name, ignore_permissions)


def notify_assignment(assigned_by, allocated_to, doc_type, doc_name, action="CLOSE", description=None):
	"""assign_to.py:307-346."""
	return _core.assign_notify_assignment(assigned_by, allocated_to, doc_type, doc_name, action, description)


def format_message_for_assign_to(users):
	"""assign_to.py:349-350."""
	return _core.assign_format_message_for_assign_to(users)
