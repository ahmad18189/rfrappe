"""frappe:frappe/share.py: `get_shared` is Rust's (BOT-03 batch 3); the writers are not built and not
defined (an AttributeError, and unresolved in tools/bot03-walk)."""

from frappe import _core


def get_shared(doctype, user=None, rights=None, *, filters=None, limit=None):
	"""frappe:frappe/share.py:183-214."""
	return _core.share_get_shared(doctype, user, rights, filters=filters, limit=limit)
