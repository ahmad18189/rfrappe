"""frappe:frappe/core/doctype/session_default_settings/session_default_settings.py: the controller, which has
no code, and Frappe's `on_logout` hook, in Rust (`rust:user_doc`, BOT-03 batch 6b1). The two methods of
desk's dialog are not built, and fail visibly."""

from frappe import _core
from frappe.model.document import Document


class SessionDefaultSettings(Document):
	pass


def clear_session_defaults():
	"""session_default_settings.py:58-61."""
	_core.session_clear_defaults()


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise NotImplementedError(
		f"frappe.core.doctype.session_default_settings.session_default_settings.{name} is not implemented in RFrappe yet"
	)
