"""frappe:frappe/share.py: `get_shared` (BOT-03 batch 3), `get_shared_doctypes` (batch 5a),
`add_docshare`, `validate_user_access` and their helpers (batch 5b), `_get_users` (batch 5c), `add`,
`remove` and `get_users` (batch 6a) are Rust's. `set_permission` and `set_docshare_permission` are not
built and fail visibly."""

import frappe
from frappe import _core
from frappe.core.doctype.permission_type.permission_type import get_doctype_ptype_map  # noqa: F401
from frappe.desk.doctype.notification_log.notification_log import (  # noqa: F401
	enqueue_create_notification,
	get_title,
	get_title_html,
)
from frappe.desk.form.document_follow import _follow_document  # noqa: F401
from frappe.utils import cint  # noqa: F401


@frappe.whitelist()
def add(
	doctype: str,
	name: str | int,
	user: str | None = None,
	read: str | bool | int = 1,
	write: str | bool | int = 0,
	submit: str | bool | int = 0,
	share: str | bool | int = 0,
	everyone: str | bool | int = 0,
	notify: str | bool | int = 0,
	**kwargs,
):
	"""frappe:frappe/share.py:21-47 (BOT-03 batch 6a)."""
	rights = {"read": read, "write": write, "submit": submit, "share": share, "everyone": everyone, "notify": notify}
	return _core.share_add(doctype, name, user, rights, kwargs)


def remove(doctype, name, user, flags=None):
	"""frappe:frappe/share.py:104-108 (BOT-03 batch 6a)."""
	_core.share_remove(doctype, name, user, flags)


@frappe.whitelist()
def get_users(doctype: str, name: str) -> list:
	"""frappe:frappe/share.py:163-167 (BOT-03 batch 6a)."""
	return _core.share_get_users(doctype, name)


def _get_users(doc) -> list:
	"""frappe:frappe/share.py:170-180 (BOT-03 batch 5c)."""
	return _core.share_get_users_of(doc)


def get_shared(doctype, user=None, rights=None, *, filters=None, limit=None):
	"""frappe:frappe/share.py:183-214."""
	return _core.share_get_shared(doctype, user, rights, filters=filters, limit=limit)


def get_shared_doctypes(user=None):
	"""frappe:frappe/share.py:217-228."""
	return _core.share_get_shared_doctypes(user)


def validate_user_access(user: str | None, label: str):
	"""frappe:frappe/share.py:50-57 (BOT-03 batch 5b)."""
	return _core.share_validate_user_access(user, label)


def add_docshare(
	doctype, name, user=None, read=1, write=0, submit=0, share=0, everyone=0, flags=None, notify=0, **kwargs
):
	"""frappe:frappe/share.py:60-101 (BOT-03 batch 5b)."""
	return _core.share_add_docshare(doctype, name, user, read, write, submit, share, everyone, flags, notify, kwargs)


def get_share_name(doctype, name, user, everyone):
	"""frappe:frappe/share.py:231-241."""
	return _core.share_get_share_name(doctype, name, user, everyone)


def check_share_permission(doctype, name, permissions=None, custom_perms=None):
	"""frappe:frappe/share.py:244-278."""
	return _core.share_check_share_permission(doctype, name, permissions, custom_perms)


def notify_assignment(shared_by, doctype, doc_name, everyone, notify=0):
	"""frappe:frappe/share.py:281-302."""
	return _core.share_notify_assignment(shared_by, doctype, doc_name, everyone, notify)


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise NotImplementedError(f"frappe.share.{name} is not implemented in RFrappe yet")
