"""frappe:frappe/desk/reportview.py: the list view's query helpers, in Rust (`rust:desk`): the match
conditions (decision 0006), `get`, `execute`, the argument checks (`validate_args`), `compress`,
`get_filters_cond`, `delete_items` and `delete_bulk` (BOT-03 batch 5a). `extract_fieldnames`
keeps its `lru_cache` here and calls `sql_metadata.Parser` where stock does. The rest of the
module is not built."""

from functools import lru_cache

import frappe
from frappe import _core

DISALLOWED_PARAMS = ("cmd", "data", "ignore_permissions", "view", "user", "csrf_token", "join")
SUPPORTED_AGGREGATE_FUNCTIONS = ("count", "sum", "avg")
DEFAULT_AGGREGATE_FIELDNAME = "_aggregate_column"


@frappe.whitelist()
@frappe.read_only()
def get():
	"""reportview.py:30-46."""
	return _core.reportview_get()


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


def compress(data, args=None):
	"""reportview.py:368-392."""
	return _core.reportview_compress(data, args)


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
