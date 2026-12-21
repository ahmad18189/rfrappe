"""frappe:frappe/desk/form/document_follow.py (BOT-03 batch 5b): following a document, in Rust
(`rust:desk_assign`). The follow emails (send_document_follow_mails and their helpers) and the
whitelisted update_follow/follow_document/unfollow_document are not built."""

from frappe import _core


def _follow_document(doctype: str, doc_name: str, user: str, *, ignore_permissions: bool | int = False):
	"""document_follow.py:28-79."""
	return _core.follow_follow_document(doctype, doc_name, user, ignore_permissions)


def is_document_followed(doctype, doc_name, user):
	"""document_follow.py:269-272."""
	return _core.follow_is_document_followed(doctype, doc_name, user)


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise NotImplementedError(f"frappe.desk.form.document_follow.{name} is not implemented in RFrappe yet")
