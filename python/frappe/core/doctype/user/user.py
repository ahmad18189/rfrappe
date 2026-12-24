"""frappe:frappe/core/doctype/user/user.py: the User controller as far as loading a User
(`__setup__`, :197-199), which `frappe.get_user()` does (`user_doc`, frappe:frappe/utils/user.py:
49-66), and `user_query` (:1454-1485), Frappe's standard query for User (hooks.py:219), in Rust
(`rust:desk_event`, BOT-03 batch 5a). Every other method of the controller, so every save,
rename and delete of a User, is not built and fails visibly; so does the rest of the module.
User's permission handlers (:1546-1559) are Rust's (`frappe-core` hooks)."""

from functools import cached_property
from typing import Any

import frappe
import frappe.sessions  # noqa: F401  (stock's controller loads it with frappe.twofactor: user.py:13)
from frappe import _core
from frappe.model.document import Document

_NOT_BUILT_METHODS = (
	"before_naming",
	"autoname",
	"onload",
	"before_insert",
	"after_insert",
	"validate",
	"on_update",
	"on_trash",
	"before_rename",
	"after_rename",
	"db_insert",
	"disable_email_fields_if_user_disabled",
	"populate_role_profile_roles",
	"move_role_profile_name_to_role_profiles",
	"sync_role_profile_name",
	"validate_allowed_modules",
	"validate_user_image",
	"has_website_permission",
	"clean_name",
	"set_full_name",
	"check_enable_disable",
	"set_new_password",
	"set_system_user",
	"set_roles_and_modules_based_on_user_type",
	"has_desk_access",
	"share_with_self",
	"send_password_notification",
	"validate_reset_password",
	"_reset_password",
	"get_fullname",
	"password_reset_mail",
	"send_welcome_mail_to_user",
	"send_login_mail",
	"validate_rename",
	"validate_no_pending_owner_sweep",
	"validate_email_type",
	"validate_email_domain",
	"append_roles",
	"add_roles",
	"remove_roles",
	"remove_all_roles_for_guest",
	"remove_disabled_roles",
	"ensure_unique_roles",
	"ensure_unique_role_profiles",
	"validate_username",
	"free_username",
	"password_strength_test",
	"suggest_username",
	"username_exists",
	"validate_user_email_inbox",
	"get_social_login_userid",
	"set_social_login_userid",
	"set_frappe_social_login_userid",
	"get_restricted_ip_list",
	"set_time_zone",
	"get_permission_log_options",
	"check_roles_added",
	"validate_ip_addr",
)


def _not_built(name):
	def method(self, *args, **kwargs):
		raise NotImplementedError(f"User.{name} (frappe:frappe/core/doctype/user/user.py) is not implemented in RFrappe yet")

	method.__name__ = name
	return method


class User(Document):
	def __setup__(self):
		# because it is handled separately
		self.flags.ignore_save_passwords = ["new_password"]

	def get_blocked_modules(self):
		"""user.py:947-949."""
		return _core.user_get_blocked_modules(self)


def _active_sessions(self):
	"""`User.active_sessions` (frappe:frappe/core/doctype/user/user.py:160-195), the rows of the
	virtual child table User Session Display: the user's own sessions only, their sids masked.
	`as_dict()` reads it, so `frappe.get_user()` does (user_doc)."""
	from frappe.utils.data import sha256_hash

	sessions = frappe.qb.DocType("Sessions")
	if self.name != frappe.session.user:
		return []
	sessions_data = (
		frappe.qb.from_(sessions)
		.select(sessions.user, sessions.sessiondata, sessions.sid)
		.where(sessions.user == self.name)
	).run(as_dict=True)

	def mask(sid_hash: str):
		return sid_hash[:4] + "*" * 10

	sid = frappe.session.sid
	current_sid_hash = sid if not sid or sid == "Guest" else sha256_hash(sid)  # sessions.py:30-41
	session_docs = []
	for session in sessions_data:
		data = frappe.parse_json(session.sessiondata)
		session_docs.append(
			{
				"name": session.sid,
				"id": mask(session.sid),
				"owner": session.user,
				"modified_by": session.user,
				"ip_address": data.session_ip,
				"last_updated": data.last_updated,
				"is_current": session.sid == current_sid_hash,
				"session_created": data.creation,
				"user_agent": data.user_agent,
			}
		)
	return session_docs


User.active_sessions = cached_property(_active_sessions)
User.active_sessions.__set_name__(User, "active_sessions")


for _name in _NOT_BUILT_METHODS:
	setattr(User, _name, _not_built(_name))
del _name
# A classmethod in stock (user.py:1003-1004): login and password checks call it on the class.
User.find_by_credentials = classmethod(_not_built("find_by_credentials"))


@frappe.whitelist()
@frappe.validate_and_sanitize_search_inputs
def user_query(doctype: str, txt: str, searchfield: str, start: int, page_len: int, filters: dict[str, Any]):
	"""user.py:1454-1485."""
	return _core.user_query(doctype, txt, searchfield, start, page_len, filters)


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise NotImplementedError(f"frappe.core.doctype.user.user.{name} is not implemented in RFrappe yet")
