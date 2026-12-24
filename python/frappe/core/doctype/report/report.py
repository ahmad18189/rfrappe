"""frappe:frappe/core/doctype/report/report.py: the Report controller, in Rust (`rust:report_doc`,
BOT-03 batch 5d, decision 0009). Writing a standard report's files in developer mode is not built.

`enable_prepared_report` is Python: a `threading.Timer` calls it, and it opens its own connection."""

import datetime  # noqa: F401
import json  # noqa: F401
import threading  # noqa: F401
from typing import TYPE_CHECKING

import frappe
from frappe import _core, scrub  # noqa: F401
from frappe.core.doctype.custom_role.custom_role import get_custom_allowed_roles  # noqa: F401
from frappe.core.doctype.page.page import delete_custom_role  # noqa: F401
from frappe.desk.query_report import _run  # noqa: F401
from frappe.desk.reportview import append_totals_row  # noqa: F401
from frappe.model.document import Document
from frappe.utils import cint, cstr  # noqa: F401

if TYPE_CHECKING:
	from frappe.utils.xlsxutils import XLSXMetadata


class Report(Document):
	def validate(self):
		"""report.py:63-95."""
		_core.report_validate(self)

	def before_insert(self):
		"""report.py:97-98."""
		self.set_doctype_roles()

	def on_update(self):
		"""report.py:100-101."""
		self.export_doc()

	def before_export(self, doc):
		"""report.py:103-105."""
		doc.letter_head = None
		doc.prepared_report = 0

	def on_trash(self):
		"""report.py:107-119."""
		_core.report_on_trash(self)

	def clear_cache(self):
		"""report.py:121-127."""
		self.update_report_cache()
		_core.sidebar_clear_computed_base_for(self)
		return super().clear_cache()

	def update_report_cache(self):
		"""report.py:129-130."""
		frappe.cache.delete_key("bootinfo")

	def delete_report_folder(self):
		raise NotImplementedError(
			"Report.delete_report_folder (frappe:frappe/core/doctype/report/report.py:133-136) is not implemented in RFrappe yet"
		)

	def get_permission_log_options(self, event=None):
		return {"fields": ["roles"]}

	def get_columns(self):
		return _core.report_get_columns(self)

	@frappe.whitelist()
	def set_doctype_roles(self):
		_core.report_set_doctype_roles(self)

	def is_permitted(self):
		"""Return True if `Has Role` is not set or the user is allowed."""
		return _core.report_is_permitted(self)

	def update_report_json(self):
		if not self.json:
			self.json = "{}"

	def export_doc(self):
		_core.report_export_doc(self)

	def create_report_py(self):
		raise NotImplementedError(
			"Report.create_report_py (frappe.modules.make_boilerplate) is not implemented in RFrappe yet"
		)

	def execute_query_report(self, filters):
		return _core.report_execute_query_report(self, filters)

	def execute_script_report(self, filters):
		return _core.report_execute_script_report(self, filters)

	def get_module_method(self, method):
		return _core.report_get_module_method(self, method)

	def execute_module(self, filters):
		return _core.report_execute_module(self, filters)

	def execute_script(self, filters):
		return _core.report_execute_script(self, filters)

	def execute_snapshot_report(self, filters):
		return _core.report_execute_snapshot_report(self, filters)

	def get_data(
		self,
		filters=None,
		limit=None,
		user=None,
		as_dict=False,
		ignore_prepared_report=False,
		are_default_filters=True,
	):
		return _core.report_get_data(
			self, filters, limit, user, as_dict, ignore_prepared_report, are_default_filters
		)

	def run_query_report(
		self, filters=None, user=None, ignore_prepared_report=False, are_default_filters=True
	):
		return _core.report_run_query_report(self, filters, user, ignore_prepared_report, are_default_filters)

	def run_standard_report(self, filters, limit, user):
		return _core.report_run_standard_report(self, filters, limit, user)

	@staticmethod
	def _format(parts):
		return _core.report_format(parts)

	def get_standard_report_columns(self, params):
		return _core.report_get_standard_report_columns(self, params)

	def get_standard_report_filters(self, params, filters):
		return _core.report_get_standard_report_filters(params, filters)

	def get_standard_report_order_by(self, params):
		return _core.report_get_standard_report_order_by(self, params)

	def build_standard_report_columns(self, columns, group_by_args):
		return _core.report_build_standard_report_columns(columns, group_by_args)

	def build_data_dict(self, result, columns):
		return _core.report_build_data_dict(result, columns)

	def validate_standard_report(self):
		_core.report_validate_standard_report()

	def validate_default_print_format(self):
		_core.report_validate_default_print_format(self)

	@frappe.whitelist()
	def set_print_defaults(self, print_format: str | None = None) -> None:
		_core.report_set_print_defaults(self, print_format)

	@frappe.whitelist()
	def toggle_disable(self, disable: bool):
		_core.report_toggle_disable(self, disable)

	def get_xlsx_styles_from_module(self, metadata: XLSXMetadata) -> dict:
		return _core.report_get_xlsx_styles_from_module(self, metadata)


def is_prepared_report_enabled(report):
	"""report.py:509-510."""
	return cint(frappe.db.get_value("Report", report, "prepared_report"))


def get_report_module_dotted_path(module, report_name):
	"""report.py:513-522."""
	return _core.report_get_report_module_dotted_path(module, report_name)


def get_group_by_field(args, doctype):
	"""report.py:525-532."""
	return _core.report_get_group_by_field(args)


def get_group_by_column_label(args, meta):
	"""report.py:535-542."""
	return _core.report_get_group_by_column_label(args, meta)


def enable_prepared_report(report: str, site: str):
	"""report.py:545-550, in the timer's own thread, with its own context and connection."""
	frappe.init(site)
	frappe.connect()
	frappe.db.set_value("Report", report, "prepared_report", 1)
	frappe.db.commit()
	frappe.destroy()


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise NotImplementedError(f"frappe.core.doctype.report.report.{name} is not implemented in RFrappe yet")
