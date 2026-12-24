"""`frappe.utils.goal` (frappe:frappe/utils/goal.py): a document's month by month numbers against its
goal, in Rust (`rust:goal`, BOT-03 batch 1b)."""

import frappe
from frappe import _core
from frappe.query_builder.functions import DateFormat, Function  # noqa: F401
from frappe.query_builder.utils import DocType  # noqa: F401
from frappe.utils.data import add_to_date, cstr, flt, now_datetime  # noqa: F401
from frappe.utils.formatters import format_value  # noqa: F401


def get_monthly_results(
	goal_doctype: str,
	goal_field: str,
	date_col: str,
	filters: dict,
	aggregation: str = "sum",
) -> dict:
	"""goal.py:15-50. The aggregate is of the field's name, not of its values, as in stock (:43)."""
	return _core.goal_get_monthly_results(goal_doctype, goal_field, date_col, filters, aggregation)


@frappe.whitelist()
def get_monthly_goal_graph_data(
	title: str,
	doctype: str,
	docname: str,
	goal_value_field: str,
	goal_total_field: str,
	goal_history_field: str,
	goal_doctype: str,
	goal_doctype_link: str,
	goal_field: str,
	date_field: str,
	aggregation: str = "sum",
	filters: str | dict | None = None,
) -> dict:
	"""goal.py:53-157."""
	return _core.goal_get_monthly_goal_graph_data(
		title,
		doctype,
		docname,
		goal_value_field,
		goal_total_field,
		goal_history_field,
		goal_doctype,
		goal_doctype_link,
		goal_field,
		date_field,
		aggregation,
		filters,
	)
