"""frappe:frappe/share.py: `get_shared` (BOT-03 batch 3) and `get_shared_doctypes` (batch 5a) are
Rust's; the writers are not built and not
defined (an AttributeError, and unresolved in tools/bot03-walk)."""

from frappe import _core


def get_shared(doctype, user=None, rights=None, *, filters=None, limit=None):
	"""frappe:frappe/share.py:183-214."""
	return _core.share_get_shared(doctype, user, rights, filters=filters, limit=limit)


def get_shared_doctypes(user=None):
	"""frappe:frappe/share.py:217-228."""
	return _core.share_get_shared_doctypes(user)
