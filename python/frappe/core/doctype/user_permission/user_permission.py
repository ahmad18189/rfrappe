"""User Permission (frappe:frappe/core/doctype/user_permission/user_permission.py).

`get_user_permissions` is Rust's, over stock's shared `user_permissions` hash (decision 0005,
amendment); the controller and the writers are Rust's too (`rust:user_permission`, BOT-03 batch 6a).
`get_user_permission_list` and `get_applicable_for_doctype_list` are not built and fail visibly."""

from typing import Any

import frappe
from frappe import _core
from frappe.desk.form.linked_with import get_linked_doctypes  # noqa: F401
from frappe.model.document import Document


class UserPermission(Document):
	def validate(self):
		"""user_permission.py:34-36."""
		self.validate_user_permission()
		self.validate_default_permission()

	def on_update(self):
		"""user_permission.py:38-40."""
		_core.user_permission_changed(self)

	def on_trash(self):
		"""user_permission.py:42-44."""
		_core.user_permission_changed(self)

	def validate_user_permission(self):
		"""user_permission.py:46-62."""
		_core.user_permission_validate_user_permission(self)

	def validate_default_permission(self):
		"""user_permission.py:64-80."""
		_core.user_permission_validate_default_permission(self)

	def get_permission_log_options(self, event=None):
		"""user_permission.py:81-82."""


def send_user_permissions(bootinfo):
	"""user_permission.py:85-86."""
	bootinfo.user["user_permissions"] = get_user_permissions()


@frappe.whitelist()
def get_current_user_permissions():
	"""user_permission.py:89-92."""
	return get_user_permissions(frappe.session.user)


def get_user_permissions(user: str | None = None):
	"""user_permission.py:95-152."""
	return _core.perm_get_user_permissions(user)


def user_permission_exists(user, allow, for_value, applicable_for=None):
	"""user_permission.py:155-163."""
	return _core.user_permission_user_permission_exists(user, allow, for_value, applicable_for)


def get_permitted_documents(doctype):
	"""user_permission.py:191-198."""
	return _core.perm_get_permitted_documents(doctype)


@frappe.whitelist()
def check_applicable_doc_perm(user: str, doctype: str, docname: str | int):
	"""user_permission.py:201-230."""
	return _core.user_permission_check_applicable_doc_perm(user, doctype, docname)


@frappe.whitelist()
def clear_user_permissions(user: str, for_doctype: str):
	"""user_permission.py:233-248."""
	return _core.user_permission_clear_user_permissions(user, for_doctype)


@frappe.whitelist()
def add_user_permissions(data: str | dict[str, Any]):
	"""user_permission.py:289-337."""
	return _core.user_permission_add_user_permissions(data)


def insert_user_perm(
	user, doctype, docname, is_default=0, hide_descendants=0, apply_to_all=None, applicable=None
):
	"""user_permission.py:340-354. `apply_to_all` decides nothing there either."""
	_core.user_permission_insert_user_perm(user, doctype, docname, is_default, hide_descendants, applicable)


def remove_applicable(perm_applied_docs, user, doctype, docname):
	"""user_permission.py:357-367."""
	_core.user_permission_remove_applicable(perm_applied_docs, user, doctype, docname)


def remove_apply_to_all(user, doctype, docname):
	"""user_permission.py:370-379."""
	_core.user_permission_remove_apply_to_all(user, doctype, docname)


def update_applicable(already_applied, to_apply, user, doctype, docname):
	"""user_permission.py:382-393."""
	_core.user_permission_update_applicable(already_applied, to_apply, user, doctype, docname)


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise NotImplementedError(
		f"frappe.core.doctype.user_permission.user_permission.{name} is not implemented in RFrappe yet"
	)
