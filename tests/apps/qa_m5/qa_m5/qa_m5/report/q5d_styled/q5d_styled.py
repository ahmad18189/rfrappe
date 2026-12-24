"""BOT-03 batch 5d: a report with ERPNext's two extra module functions."""

import frappe

from qa_m5.qa_m5.report.q5d_script.q5d_script import execute  # noqa: F401


def get_xlsx_styles(metadata):
	"""As ERPNext's financial statements (erpnext:erpnext/accounts/doctype/financial_report_template/
	financial_report_engine.py:1939): a builder of its own over Frappe's metadata."""
	from frappe.utils.xlsxutils import XLSXStyleBuilder

	if act := frappe.flags.get("q5d_styles"):
		return act(metadata)
	builder = XLSXStyleBuilder(metadata)
	builder.style_row(metadata.get_first_row_index(), builder.register_style({"italic": True, "font_color": "#ff0000"}))
	return builder.result


def execute_snapshot_report(filters=None):
	return ["Name:Data", "Amount:Int"], [["snapshot", 1]]
