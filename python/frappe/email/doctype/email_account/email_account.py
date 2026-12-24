"""frappe:frappe/email/doctype/email_account/email_account.py: only `get_automatic_email_link`
(`rust:desk_load`, BOT-03 batch 5c), which a form load asks for. The controller and the rest are not
built and fail visibly."""

from frappe import _core


def get_automatic_email_link():
	"""email_account.py:1168-1174."""
	return _core.email_get_automatic_email_link()


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise NotImplementedError(
		f"frappe.email.doctype.email_account.email_account.{name} is not implemented in RFrappe yet"
	)
