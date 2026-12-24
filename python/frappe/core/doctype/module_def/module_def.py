"""frappe:frappe/core/doctype/module_def/module_def.py, as far as reading a Module Def goes (BOT-03 batch 5d:
`frappe.desk.query_report.get_script` asks whether a report's module is custom). Saving one is not built."""

import json

import frappe
from frappe.model.document import Document


def _not_built(name, lines):
	def method(self, *args, **kwargs):
		raise NotImplementedError(
			f"ModuleDef.{name} (frappe:frappe/core/doctype/module_def/module_def.py:{lines}) is not implemented in RFrappe yet"
		)

	method.__name__ = name
	return method


class ModuleDef(Document):
	"""module_def.py:14-183. Every hook that does something in stock raises, so nothing is half saved."""

	validate = _not_built("validate", "32-66")
	validate_placement = _not_built("validate_placement", "35-66")
	after_insert = _not_built("after_insert", "68-105")
	on_update = _not_built("on_update", "107-114")
	create_modules_folder = _not_built("create_modules_folder", "116-122")
	add_to_modules_txt = _not_built("add_to_modules_txt", "124-141")
	on_trash = _not_built("on_trash", "143-168")
	delete_module_from_file = _not_built("delete_module_from_file", "170-197")
	before_rename = _not_built("before_rename", "199-201")


@frappe.whitelist()
def get_installed_apps():
	"""module_def.py:186-188."""
	return json.dumps(frappe.get_installed_apps())
