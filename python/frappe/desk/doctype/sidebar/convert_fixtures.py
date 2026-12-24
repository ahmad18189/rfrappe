"""frappe:frappe/desk/doctype/sidebar/convert_fixtures.py: where an app's file of a sidebar is (BOT-03
batch 5e). The conversion of the old fixtures is not built and fails visibly."""

import os

import frappe


def export_path(module: str, title: str | None = None) -> str:
	"""convert_fixtures.py:156-164: the title is the module's name unless one is given."""
	scrubbed = frappe.scrub(title or module)
	return os.path.join(frappe.get_module_path(module), "sidebar", scrubbed, f"{scrubbed}.json")


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise NotImplementedError(
		f"frappe.desk.doctype.sidebar.convert_fixtures.{name} is not implemented in RFrappe yet"
	)
