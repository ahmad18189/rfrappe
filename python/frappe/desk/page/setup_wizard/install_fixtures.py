"""frappe:frappe/desk/page/setup_wizard/install_fixtures.py: the records every site starts with, in Rust
(`rust:setup_wizard`, BOT-03 batch 5e). `install` also makes Frappe's dashboards (`sync_dashboards`),
which are not built, so it fails visibly."""

from frappe import _core
from frappe.desk.doctype.global_search_settings.global_search_settings import (  # noqa: F401
	update_global_search_doctypes,
)


def _(x, *args, **kwargs):
	"""install_fixtures.py:11-15: the string as it is. The records are in English, and marked so that they
	can be translated."""
	return x


def install():
	"""install_fixtures.py:18-22: the three lists here and Frappe's dashboards."""
	raise NotImplementedError(
		"frappe.desk.page.setup_wizard.install_fixtures.install is not implemented in RFrappe yet"
	)


def update_genders():
	"""install_fixtures.py:25-37."""
	_core.setup_insert_names(
		"Gender",
		"gender",
		[
			_("Male"),
			_("Female"),
			_("Other"),
			_("Transgender"),
			_("Genderqueer"),
			_("Non-Conforming"),
			_("Prefer not to say"),
		],
	)


def update_salutations():
	"""install_fixtures.py:40-54."""
	_core.setup_insert_names(
		"Salutation",
		"salutation",
		[
			_("Mr"),
			_("Ms"),
			_("Mx"),
			_("Dr"),
			_("Mrs"),
			_("Madam"),
			_("Miss"),
			_("Master"),
			_("Prof"),
		],
	)


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise NotImplementedError(
		f"frappe.desk.page.setup_wizard.install_fixtures.{name} is not implemented in RFrappe yet"
	)
