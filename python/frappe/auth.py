"""frappe:frappe/auth.py: `get_logged_user` (BOT-03 batch 6b2). Signing in and the sessions of a request are Rust's
(`crates/frappe-py/src/serve.rs`); the classes are not here as names yet."""

import frappe


@frappe.whitelist()
def get_logged_user():
	"""auth.py:459-461."""
	return frappe.session.user


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise NotImplementedError(f"frappe.auth.{name} is not implemented in RFrappe yet")
