"""frappe:frappe/permissions.py: the permission decisions are Rust's (ARC-01, BOT-03 batch 3).

Every function body is one call into `frappe._core`; app `has_permission` hooks are called from
Rust as stock calls them. The three writers of User Permissions are built (batch 6a); those of a DocType's
own rules (add_permission, reset_perms, update_permission_property, setup_custom_perms, copy_perms) are not
built and not defined, so a caller fails with AttributeError and tools/bot03-walk keeps them unresolved. get_doctypes_with_read is Rust's (batch 5a).
"""

import frappe
import frappe.share  # noqa: F401  (stock imports it at module level, permissions.py:7)
from frappe import _core

std_rights = (
	"select",
	"read",
	"write",
	"create",
	"delete",
	"submit",
	"cancel",
	"amend",
	"print",
	"email",
	"report",
	"import",
	"export",
	"share",
)

rights = std_rights

GUEST_ROLE = "Guest"
ALL_USER_ROLE = "All"
SYSTEM_USER_ROLE = "Desk User"
ADMIN_ROLE = "Administrator"
AUTOMATIC_ROLES = (GUEST_ROLE, ALL_USER_ROLE, SYSTEM_USER_ROLE, ADMIN_ROLE)


def has_permission(
	doctype,
	ptype="read",
	doc=None,
	user=None,
	*,
	parent_doctype=None,
	print_logs=True,
	debug=False,
	ignore_share_permissions=False,
) -> bool:
	"""frappe:frappe/permissions.py:43-65, 80-226."""
	return _core.perm_has_permission(
		doctype,
		ptype,
		doc,
		user,
		parent_doctype=parent_doctype,
		print_logs=print_logs,
		debug=debug,
		ignore_share_permissions=ignore_share_permissions,
	)


def get_doc_permissions(doc, user=None, ptype=None, debug=False):
	"""frappe:frappe/permissions.py:229-281."""
	return _core.perm_get_doc_permissions(doc, user, ptype, debug)


def get_role_permissions(doctype_meta, user=None, is_owner=None, debug=False):
	"""frappe:frappe/permissions.py:284-344."""
	return _core.perm_get_role_permissions(doctype_meta, user, is_owner, debug)


def get_user_permissions(user):
	"""frappe:frappe/permissions.py:347-350."""
	return _core.perm_get_user_permissions(user)


def has_user_permission(doc, user=None, debug=False, *, ptype=None):
	"""frappe:frappe/permissions.py:353-480."""
	return _core.perm_has_user_permission(doc, user, debug, ptype=ptype)


def has_controller_permissions(doc, ptype, user=None, debug=False) -> bool:
	"""frappe:frappe/permissions.py:483-500."""
	return _core.perm_has_controller_permissions(doc, ptype, user, debug)


def get_doctypes_with_read(user: str | None = None):
	"""frappe:frappe/permissions.py:503-504."""
	return _core.perm_get_doctypes_with_read(user)


def get_valid_perms(doctype=None, user=None, roles=None):
	"""frappe:frappe/permissions.py:513-533."""
	return _core.perm_get_valid_perms(doctype, user, roles)


def get_all_perms(role):
	"""frappe:frappe/permissions.py:536-545."""
	return _core.perm_get_all_perms(role)


def get_roles(user=None, with_standard=True):
	"""frappe:frappe/permissions.py:548-582."""
	return _core.perm_get_roles(user, with_standard)


def get_doctype_roles(doctype, access_type="read"):
	"""frappe:frappe/permissions.py:585-588."""
	return _core.perm_get_doctype_roles(doctype, access_type)


def get_perms_for(roles, perm_doctype="DocPerm", filters=None):
	"""frappe:frappe/permissions.py:591-598."""
	return _core.perm_get_perms_for(roles, perm_doctype, filters)


def get_doctypes_with_custom_docperms():
	"""frappe:frappe/permissions.py:601-605."""
	return _core.perm_get_doctypes_with_custom_docperms()


def add_user_permission(
	doctype,
	name,
	user,
	ignore_permissions=False,
	applicable_for=None,
	is_default=0,
	hide_descendants=0,
):
	"""frappe:frappe/permissions.py:608-633 (BOT-03 batch 6a)."""
	_core.perm_add_user_permission(doctype, name, user, ignore_permissions, applicable_for, is_default, hide_descendants)


def remove_user_permission(doctype, name, user, ignore_permissions=False):
	"""frappe:frappe/permissions.py:636-642 (BOT-03 batch 6a)."""
	_core.perm_remove_user_permission(doctype, name, user, ignore_permissions)


def clear_user_permissions_for_doctype(doctype, user=None):
	"""frappe:frappe/permissions.py:645-651 (BOT-03 batch 6a)."""
	_core.perm_clear_user_permissions_for_doctype(doctype, user)


def get_doc_name(doc):
	"""frappe:frappe/permissions.py:778-781."""
	if not doc:
		return None
	return doc if isinstance(doc, str) else str(doc.name)


def get_rights(doctype=None):
	"""frappe:frappe/permissions.py:784-788."""
	return _core.perm_get_rights(doctype)


def allow_everything(doctype=None):
	"""frappe:frappe/permissions.py:791-793."""
	return _core.perm_allow_everything(doctype)


def get_allowed_docs_for_doctype(user_permissions, doctype):
	"""frappe:frappe/permissions.py:796-798."""
	return _core.perm_filter_allowed_docs_for_doctype(user_permissions, doctype, False)


def filter_allowed_docs_for_doctype(user_permissions, doctype, with_default_doc=True):
	"""frappe:frappe/permissions.py:801-812."""
	return _core.perm_filter_allowed_docs_for_doctype(user_permissions, doctype, with_default_doc)


def has_child_permission(
	child_doctype, ptype="read", child_doc=None, user=None, parent_doctype=None, *, debug=False, print_logs=True
):
	"""frappe:frappe/permissions.py:823-917."""
	return _core.perm_has_child_permission(
		child_doctype, ptype, child_doc, user, parent_doctype, debug=debug, print_logs=print_logs
	)


def is_system_user(user: str | None = None) -> bool:
	"""frappe:frappe/permissions.py:920-921."""
	return _core.perm_is_system_user(user)


def check_doctype_permission(doctype: str, ptype: str = "read") -> None:
	"""frappe:frappe/permissions.py:924-938."""
	return _core.perm_check_doctype_permission(doctype, ptype)


def can_export(doctype, raise_exception=False, is_owner=False):
	"""frappe:frappe/permissions.py:663-671."""
	return _core.permissions_can_export(doctype, raise_exception, is_owner)
