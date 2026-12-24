"""frappe:frappe/desk/doctype/global_search_settings/global_search_settings.py: the DocTypes a search
covers, in Rust, from the shared `global_search` hash (`rust:global_search`, BOT-03 batch 1b); the
controller, whose `validate` drops that hash, and the reset to the apps' hooks (`rust:setup_wizard`,
batch 5e). Choosing a DocType's searched fields is not built and fails visibly."""

import frappe
from frappe import _core
from frappe.model.document import Document


class GlobalSearchSettings(Document):
	def validate(self):
		"""global_search_settings.py:24-45."""
		_core.global_search_settings_validate(self)


def get_doctypes_for_global_search():
	"""global_search_settings.py:48-53."""
	return _core.global_search_get_doctypes()


@frappe.whitelist(methods=["POST"])
def reset_global_search_settings_doctypes():
	"""global_search_settings.py:56-59."""
	_core.global_search_reset_doctypes()


def update_global_search_doctypes():
	"""global_search_settings.py:62-98."""
	_core.global_search_update_doctypes()


def show_message(progress, msg):
	"""global_search_settings.py:101-106."""
	_core.global_search_settings_show_message(progress, msg)


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise NotImplementedError(
		f"frappe.desk.doctype.global_search_settings.global_search_settings.{name} is not implemented in RFrappe yet"
	)
