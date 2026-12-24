"""frappe:frappe/desk/reportview.py: the list view's query helpers, in Rust (`rust:desk`): the match
conditions (decision 0006), `get`, `execute`, the argument checks (`validate_args`), `compress`,
`get_filters_cond`, `delete_items` and `delete_bulk` (BOT-03 batch 5a), `export_query` and what it
calls (`rust:report_export`, batch 5d). `extract_fieldnames` keeps its `lru_cache` here and calls
`sql_metadata.Parser` where stock does. The rest of the module is not built."""

from functools import lru_cache

import frappe
import frappe.permissions
from frappe import _core
from frappe.core.doctype.access_log.access_log import make_access_log  # noqa: F401
from frappe.model.qb_query import DatabaseQuery  # noqa: F401
from frappe.utils import format_duration  # noqa: F401

DISALLOWED_PARAMS = ("cmd", "data", "ignore_permissions", "view", "user", "csrf_token", "join")
SUPPORTED_AGGREGATE_FUNCTIONS = ("count", "sum", "avg")
DEFAULT_AGGREGATE_FIELDNAME = "_aggregate_column"


@frappe.whitelist()
@frappe.read_only()
def get():
	"""reportview.py:30-46."""
	return _core.reportview_get()


@frappe.whitelist()
@frappe.read_only()
def get_count() -> int | None:
	"""reportview.py:78-121."""
	return _core.reportview_get_count()


def execute(doctype, *args, **kwargs):
	"""reportview.py:124-125."""
	return _core.reportview_execute(doctype, *args, **kwargs)


def get_form_params():
	"""reportview.py:128-133."""
	return _core.reportview_get_form_params()


def validate_args(data):
	"""reportview.py:136-148."""
	return _core.reportview_validate_args(data)


@lru_cache(maxsize=1024)
def extract_fieldnames(field):
	"""reportview.py:277-294."""
	return _core.reportview_extract_fieldnames(field)


def clean_params(data):
	"""reportview.py:315-318."""
	_core.reportview_clean_params(data)


def parse_json(data):
	"""reportview.py:321-344."""
	_core.reportview_parse_json(data)


def compress(data, args=None):
	"""reportview.py:368-392."""
	return _core.reportview_compress(data, args)


@frappe.whitelist()
@frappe.read_only()
def export_query():
	"""reportview.py:458-492."""
	return _core.reportview_export_query()


def run_report_view_export_job(user_email, form_params, csv_params):
	"""reportview.py:495-499."""
	_core.reportview_run_report_view_export_job(user_email, form_params, csv_params)


def _restrict_to_names(form_params, doctype, names):
	"""reportview.py:502-507."""
	_core.reportview_restrict_to_names(form_params, doctype, names)


def _export_query(form_params, csv_params, populate_response=True):
	"""reportview.py:510-619."""
	return _core.reportview_build_export(form_params, csv_params, populate_response)


def _reorder_by_visible_names(ret, fields, doctype, visible_names):
	"""reportview.py:622-656."""
	return _core.reportview_reorder_by_visible_names(ret, fields, doctype, visible_names)


def append_totals_row(data):
	"""reportview.py:659-676."""
	return _core.reportview_append_totals_row(data)


def get_field_info(fields, parent_doctype):
	"""reportview.py:679-757."""
	return _core.reportview_get_field_info(fields, parent_doctype)


def handle_duration_fieldtype_values(parent_doctype, data, fields):
	"""reportview.py:760-777."""
	return _core.reportview_handle_duration_fieldtype_values(parent_doctype, data, fields)


def parse_field(field: str | dict) -> tuple[str | None, str]:
	"""reportview.py:780-801."""
	return _core.reportview_parse_field(field)


@frappe.whitelist(methods=["POST", "DELETE"])
def delete_items():
	"""reportview.py:803-816."""
	return _core.reportview_delete_items()


def delete_bulk(doctype, items):
	"""reportview.py:819-859."""
	return _core.reportview_delete_bulk(doctype, items)


def get_match_cond(doctype, as_condition=True):
	"""frappe:frappe/desk/reportview.py:1012-1020."""
	return _core.reportview_get_match_cond(doctype, as_condition)


def build_match_conditions(doctype, user=None, as_condition=True):
	"""frappe:frappe/desk/reportview.py:1023-1031."""
	return _core.reportview_build_match_conditions(doctype, user, as_condition)


def get_filters_cond(doctype, filters, conditions, ignore_permissions=None, with_match_conditions=False):
	"""reportview.py:1035-1079."""
	return _core.reportview_get_filters_cond(doctype, filters, conditions, ignore_permissions, with_match_conditions)


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise NotImplementedError(f"frappe.desk.reportview.{name} is not implemented in RFrappe yet")
