"""frappe:frappe/core/doctype/user/user.py: the User controller as far as loading a User
(`__setup__`, :197-199), which `frappe.get_user()` does (`user_doc`, frappe:frappe/utils/user.py:
49-66), and saving one, with the methods a save runs, in Rust (`rust:user_doc`, BOT-03 batch 5e); and
`user_query` (:1454-1485), Frappe's standard query for User (hooks.py:219), in Rust
(`rust:desk_event`, batch 5a). Inserting, renaming and deleting a User, a new password, and the save
of any user but Administrator and Guest, whose Contact it updates, are not built and fail visibly; so
does the rest of the module but `get_timezones` (batch 6b2). User's permission handlers (:1546-1559) are Rust's (`frappe-core` hooks)."""

from functools import cached_property, lru_cache
from typing import Any

import frappe
import frappe.sessions  # noqa: F401  (stock's controller loads it with frappe.twofactor: user.py:13)
from frappe import STANDARD_USERS, _core  # noqa: F401  (the names here are read by `rust:user_doc`)
from frappe.desk.doctype.notification_settings.notification_settings import toggle_notifications  # noqa: F401
from frappe.desk.notifications import clear_notifications  # noqa: F401
from frappe.model.document import Document
from frappe.query_builder import DocType  # noqa: F401
from frappe.sessions import clear_sessions  # noqa: F401
from frappe.utils.html_utils import sanitize_html  # noqa: F401

_NOT_BUILT_METHODS = (
	"before_naming",
	"autoname",
	"onload",
	"before_insert",
	"after_insert",
	"on_trash",
	"before_rename",
	"after_rename",
	"db_insert",
	"has_website_permission",
	"set_roles_and_modules_based_on_user_type",
	"validate_reset_password",
	"_reset_password",
	"get_fullname",
	"password_reset_mail",
	"send_welcome_mail_to_user",
	"send_login_mail",
	"validate_rename",
	"validate_no_pending_owner_sweep",
	"get_social_login_userid",
)


def _not_built(name):
	def method(self, *args, **kwargs):
		raise NotImplementedError(f"User.{name} (frappe:frappe/core/doctype/user/user.py) is not implemented in RFrappe yet")

	method.__name__ = name
	return method


class User(Document):
	__new_password = None

	def __setup__(self):
		# because it is handled separately
		self.flags.ignore_save_passwords = ["new_password"]

	def run_before_save_methods(self):
		"""A save whose Contact cannot be written (user.py:1626-1690) is refused here, before its first
		write, and not in `on_update`, where stock queues the Contact (:349-356)."""
		_core.user_refuse_contact(self)
		super().run_before_save_methods()

	def validate(self):
		"""user.py:233-278."""
		_core.user_validate(self)

	def on_update(self):
		"""user.py:341-380."""
		_core.user_on_update(self)

	def disable_email_fields_if_user_disabled(self):
		"""user.py:280-284."""
		_core.user_disable_email_fields(self)

	@frappe.whitelist()
	def populate_role_profile_roles(self):
		"""user.py:286-302."""
		_core.user_populate_role_profile_roles(self)

	def move_role_profile_name_to_role_profiles(self):
		"""user.py:304-324."""
		_core.user_move_role_profile_name(self)

	def sync_role_profile_name(self):
		"""user.py:326-328."""
		_core.user_sync_role_profile_name(self)

	def validate_allowed_modules(self):
		"""user.py:330-335."""
		_core.user_validate_allowed_modules(self)

	def validate_user_image(self):
		"""user.py:337-339."""
		_core.user_validate_user_image(self)

	def clean_name(self):
		"""user.py:386-389."""
		_core.user_clean_name(self)

	def set_full_name(self):
		"""user.py:391-392."""
		_core.user_set_full_name(self)

	def check_enable_disable(self):
		"""user.py:394-405."""
		_core.user_check_enable_disable(self)

	def set_new_password(self, new_password=None):
		"""user.py:407-443."""
		_core.user_set_new_password(self, new_password)

	def set_system_user(self):
		"""user.py:445-456."""
		_core.user_set_system_user(self)

	def has_desk_access(self):
		"""user.py:473-482."""
		return _core.user_has_desk_access(self)

	def share_with_self(self):
		"""user.py:484-490."""
		_core.user_share_with_self(self)

	def send_password_notification(self, new_password):
		"""user.py:492-522."""
		_core.user_send_password_notification(self, new_password)

	def validate_email_type(self, email):
		"""user.py:759-762."""
		_core.user_validate_email_type(email)

	def validate_email_domain(self, email):
		"""user.py:764-774."""
		_core.user_validate_email_domain(self, email)

	def append_roles(self, *roles):
		"""user.py:818-824."""
		_core.user_append_roles(self, roles)

	def add_roles(self, *roles):
		"""user.py:826-830."""
		self.append_roles(*roles)
		self.save()

	def remove_roles(self, *roles):
		"""user.py:832-838."""
		_core.user_remove_roles(self, roles)

	def remove_all_roles_for_guest(self):
		"""user.py:840-842."""
		_core.user_remove_all_roles_for_guest(self)

	def remove_disabled_roles(self):
		"""user.py:844-848."""
		_core.user_remove_disabled_roles(self)

	def ensure_unique_roles(self):
		"""user.py:850-855."""
		_core.user_ensure_unique(self, "roles", "role")

	def ensure_unique_role_profiles(self):
		"""user.py:857-862."""
		_core.user_ensure_unique(self, "role_profiles", "role_profile")

	def validate_username(self):
		"""user.py:864-880."""
		_core.user_validate_username(self)

	def free_username(self, base):
		"""user.py:882-890."""
		return _core.user_free_username(self, base)

	def password_strength_test(self):
		"""user.py:912-923."""
		_core.user_password_strength_test(self)

	def suggest_username(self):
		"""user.py:925-942."""
		return _core.user_suggest_username(self)

	def username_exists(self, username=None):
		"""user.py:944-945."""
		return _core.user_username_exists(self, username)

	def validate_user_email_inbox(self):
		"""user.py:951-956."""
		_core.user_validate_user_email_inbox(self)

	def set_social_login_userid(self, provider, userid, username=None):
		"""user.py:966-972."""
		_core.user_set_social_login_userid(self, provider, userid, username)

	def set_frappe_social_login_userid(self):
		"""user.py:974-998."""
		_core.user_set_frappe_social_login_userid(self)

	def get_restricted_ip_list(self):
		"""user.py:1000-1001."""
		return get_restricted_ip_list(self)

	def set_time_zone(self):
		"""user.py:1049-1051."""
		_core.user_set_time_zone(self)

	def get_permission_log_options(self, event=None):
		"""user.py:1053-1054."""
		return {"fields": ("role_profile_name", "roles", "module_profile", "block_modules")}

	def check_roles_added(self):
		"""user.py:1056-1069."""
		_core.user_check_roles_added(self)

	def validate_ip_addr(self):
		"""user.py:1071-1072."""
		_core.user_validate_ip_addr(self)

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


@frappe.whitelist()
def get_timezones():
	"""user.py:1075-1077."""
	return {"timezones": _get_timezones()}


@lru_cache(maxsize=1)
def _get_timezones():
	import pytz

	return sorted(pytz.common_timezones)


def create_contact(user, ignore_links=False, ignore_mandatory=False):
	"""user.py:1626-1690, as far as the two users that get no Contact."""
	_core.user_create_contact(user)


def get_restricted_ip_list(user):
	"""user.py:1693-1697."""
	return _core.user_get_restricted_ip_list(user)


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise NotImplementedError(f"frappe.core.doctype.user.user.{name} is not implemented in RFrappe yet")
