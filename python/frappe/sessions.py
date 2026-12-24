"""`frappe.sessions` (frappe:frappe/sessions.py): ending a user's other sessions, which
`frappe.utils.password.update_password(logout_all_sessions=True)` does (BOT-03 batch 1b). The
request's own session is Rust's (`rust:serve`); the rest of the module is not built."""

from frappe import _core


def hash_sid(sid: str) -> str:
	"""sessions.py:30-41."""
	return _core.sessions_hash_sid(sid)


def clear_sessions(user=None, keep_current=False, force=False):
	"""sessions.py:52-65."""
	_core.sessions_clear_sessions(user, keep_current, force)


def get_sessions_to_clear(user=None, keep_current=False, force=False):
	"""sessions.py:68-93."""
	return _core.sessions_get_sessions_to_clear(user, keep_current, force)


def delete_session(sid=None, user=None, reason="Session Expired", *, sid_hash=None):
	"""sessions.py:96-128."""
	_core.sessions_delete_session(sid, user, reason, sid_hash)


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise NotImplementedError(f"frappe.sessions.{name} is not implemented in RFrappe yet")
