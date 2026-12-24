"""frappe:frappe/core/doctype/activity_log/feed.py: the login and logout rows, in Rust
(`rust:sessions`, BOT-03 batch 1b)."""

from frappe import _core
from frappe.core.doctype.activity_log.activity_log import add_authentication_log  # noqa: F401
from frappe.utils import get_fullname  # noqa: F401


def login_feed(login_manager):
	"""feed.py:11-14."""
	_core.activity_feed(login_manager.user, None, False)


def logout_feed(user, reason):
	"""feed.py:17-20."""
	_core.activity_feed(user, reason, True)
