"""frappe:frappe/desk/query_report.py: running, filtering and exporting desk reports, in Rust
(`rust:report`, `rust:report_export`, BOT-03 batch 5d, decision 0009).

The names below are stock's, and Rust looks them up here when it calls them, so a test or an app that
replaces one is heard."""

import datetime  # noqa: F401
import json  # noqa: F401
import os  # noqa: F401
from datetime import timedelta  # noqa: F401
from typing import TYPE_CHECKING, Any

import frappe
import frappe.desk.reportview
from frappe import _, _core  # noqa: F401
from frappe.core.utils import ljust_list  # noqa: F401
from frappe.database.duckdb.database import get_latest_complete_sync  # noqa: F401
from frappe.desk.link_title import get_report_link_titles, send_link_titles  # noqa: F401
from frappe.desk.reportview import clean_params, parse_json  # noqa: F401
from frappe.model.utils import render_include  # noqa: F401
from frappe.modules import get_module_path, scrub  # noqa: F401
from frappe.monitor import add_data_to_monitor  # noqa: F401
from frappe.permissions import get_role_permissions, get_roles, has_permission  # noqa: F401
from frappe.utils import cint, cstr, flt, format_datetime, format_duration, formatdate, get_html_format, sbool  # noqa: F401
from frappe.utils.caching import request_cache

if TYPE_CHECKING:
	from frappe.utils.xlsxutils import XLSXMetadata


def get_report_doc(report_name):
	"""query_report.py:30-64."""
	return _core.query_report_get_report_doc(report_name)


def get_permitted_report_print_format(print_format: str) -> frappe._dict:
	"""query_report.py:67-90."""
	return _core.query_report_get_permitted_report_print_format(print_format)


@frappe.whitelist()
@frappe.read_only()
def get_print_format_data(print_format: str):
	"""query_report.py:93-102."""
	return _core.query_report_get_print_format_data(print_format)


def get_report_result(report, filters):
	"""query_report.py:105-118."""
	return _core.query_report_get_report_result(report, filters)


@frappe.read_only()
def generate_report_result(
	report,
	filters=None,
	user=None,
	custom_columns=None,
	is_tree=False,
	parent_field=None,
):
	"""query_report.py:121-209."""
	return _core.query_report_generate_report_result(report, filters, user, custom_columns, is_tree, parent_field)


def normalize_result(result, columns):
	"""query_report.py:212-225."""
	return _core.query_report_normalize_result(result, columns)


@frappe.whitelist()
@frappe.read_only()
def get_script(report_name: str):
	"""query_report.py:228-263."""
	return _core.query_report_get_script(report_name)


def get_reference_report(report):
	"""query_report.py:266-270."""
	return _core.query_report_get_reference_report(report)


@frappe.whitelist()
@frappe.read_only()
def run(
	report_name: str,
	filters: str | dict | None = None,
	user: str | None = None,  # Kept for backward compatibility
	ignore_prepared_report: bool = False,
	custom_columns: str | list | None = None,
	is_tree: bool = False,
	parent_field: str | None = None,
	are_default_filters: bool = True,
	js_filters: str | list | None = None,
) -> dict:
	"""query_report.py:273-295: `user` is not passed on."""
	return _run(
		report_name=report_name,
		filters=filters,
		ignore_prepared_report=ignore_prepared_report,
		custom_columns=custom_columns,
		is_tree=is_tree,
		parent_field=parent_field,
		are_default_filters=are_default_filters,
		js_filters=js_filters,
	)


def _run(
	*,
	report_name: str,
	filters: str | dict | None = None,
	user: str | None = None,
	ignore_prepared_report: bool = False,
	custom_columns: str | list | None = None,
	is_tree: bool = False,
	parent_field: str | None = None,
	are_default_filters: bool = True,
	js_filters: str | list | None = None,
) -> dict:
	"""query_report.py:298-363."""
	return _core.query_report_run(
		report_name,
		filters,
		user,
		ignore_prepared_report,
		custom_columns,
		is_tree,
		parent_field,
		are_default_filters,
		js_filters,
	)


def add_custom_column_data(custom_columns, result):
	"""query_report.py:366-398."""
	return _core.query_report_add_custom_column_data(custom_columns, result)


def get_user_facing_error(traceback: str | None, keep_line_breaks: bool = False) -> str:
	"""query_report.py:401-423."""
	return _core.query_report_get_user_facing_error(traceback, keep_line_breaks)


def get_prepared_report_result(report, filters, dn="", user=None):
	"""query_report.py:426-466."""
	return _core.query_report_get_prepared_report_result(report, filters, dn, user)


@frappe.whitelist()
def export_query():
	"""query_report.py:469-503."""
	return _core.query_report_export_query()


def run_export_query_job(user_email: str, form_params, csv_params):
	"""query_report.py:506-512: the job of an export in the background."""
	return _core.query_report_run_export_query_job(user_email, form_params, csv_params)


def _export_query(form_params, csv_params, populate_response=True):
	"""query_report.py:515-612."""
	return _core.query_report_build_export(form_params, csv_params, populate_response)


def valid_report_name(report_name, suffix):
	"""query_report.py:615-618."""
	return _core.query_report_valid_report_name(report_name, suffix)


def format_fields(data: frappe._dict, file_format_type: str | None = None) -> None:
	"""query_report.py:621-654."""
	_core.query_report_format_fields(data, file_format_type)


def format_filter_value(value):
	"""query_report.py:657-658."""
	return _core.query_report_format_filter_value(value)


def build_xlsx_data(
	data: frappe._dict,
	visible_idx: list[int] | None = None,
	include_indentation: bool = False,
	include_filters: bool = False,
	ignore_visible_idx: bool = False,
	include_hidden_columns: bool = False,
	*,
	build_styles: bool = False,
) -> tuple[list[list[Any]], list[int], dict | None]:
	"""query_report.py:661-818."""
	return _core.query_report_build_xlsx_data(
		data,
		visible_idx,
		include_indentation,
		include_filters,
		ignore_visible_idx,
		include_hidden_columns,
		build_styles,
	)


def get_xlsx_styles(metadata: XLSXMetadata, report_name: str | None = None) -> dict | None:
	"""query_report.py:821-837."""
	return _core.query_report_get_xlsx_styles(metadata, report_name)


def add_total_row(
	result,
	columns,
	meta=None,
	is_tree=False,
	parent_field=None,
) -> list[dict | list[Any]]:
	"""query_report.py:840-919."""
	return _core.query_report_add_total_row(result, columns, meta, is_tree, parent_field)


@frappe.whitelist()
@frappe.read_only()
def get_data_for_custom_field(doctype: str, field: str, names: str | list[str] | None = None):
	"""query_report.py:922-934."""
	return _core.query_report_get_data_for_custom_field(doctype, field, names)


def get_data_for_custom_report(columns, result):
	"""query_report.py:937-962."""
	return _core.query_report_get_data_for_custom_report(columns, result)


@frappe.whitelist()
def save_report(reference_report: str, report_name: str, columns: str | list, filters: str | list | dict):
	"""query_report.py:965-1001."""
	return _core.query_report_save_report(reference_report, report_name, columns, filters)


def get_filtered_data(ref_doctype, columns, data, user):
	"""query_report.py:1004-1048."""
	return _core.query_report_get_filtered_data(ref_doctype, columns, data, user)


def has_match(
	row,
	linked_doctypes,
	doctype_match_filters,
	ref_doctype,
	if_owner,
	columns_dict,
	user,
):
	"""query_report.py:1051-1124."""
	return _core.query_report_has_match(
		row, linked_doctypes, doctype_match_filters, ref_doctype, if_owner, columns_dict, user
	)


@request_cache
def has_unrestricted_read_access(doctype, user):
	"""query_report.py:1127-1150."""
	return _core.query_report_has_unrestricted_read_access(doctype, user)


def get_linked_doctypes(columns, data):
	"""query_report.py:1153-1187."""
	return _core.query_report_get_linked_doctypes(columns, data)


def get_columns_dict(columns):
	"""query_report.py:1190-1202."""
	return _core.query_report_get_columns_dict(columns)


def get_column_as_dict(col):
	"""query_report.py:1205-1228."""
	return _core.query_report_get_column_as_dict(col)


def get_user_match_filters(doctypes, user):
	"""query_report.py:1231-1239."""
	return _core.query_report_get_user_match_filters(doctypes, user)


def validate_filters_permissions(report_name, filters=None, user=None, js_filters=None):
	"""query_report.py:1242-1269."""
	_core.query_report_validate_filters_permissions(report_name, filters, user, js_filters)


def translate_report_data(data, total_row: bool):
	"""query_report.py:1272-1277."""
	return _core.query_report_translate_report_data(data, total_row)
