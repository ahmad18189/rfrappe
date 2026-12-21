"""`frappe.model.naming` (frappe:frappe/model/naming.py): naming series, `make_autoname` and the
autoname options. The work is Rust's (`_core.naming_*`, ARC-01); this module keeps stock's names
and its exception classes."""

import datetime
import re

import frappe
from frappe import _core

NAMING_SERIES_PATTERN = re.compile(r"^[\w\- \/.#{}]+$", re.UNICODE)
BRACED_PARAMS_PATTERN = re.compile(r"(\{[\w | #]+\})")

# Types that can be using in naming series fields (naming.py:28-36).
NAMING_SERIES_PART_TYPES = (
	int,
	str,
	datetime.datetime,
	datetime.date,
	datetime.time,
	datetime.timedelta,
)


class InvalidNamingSeriesError(frappe.ValidationError):
	"""naming.py:39-40."""


class InvalidUUIDValue(frappe.ValidationError):
	"""naming.py:43-44."""


NamingSeries = _core.NamingSeries


def set_name_from_naming_options(autoname, doc):
	"""naming.py:210-233."""
	return _core.naming_set_name_from_naming_options(autoname, doc)


def set_name_by_naming_series(doc):
	"""naming.py:260-268."""
	return _core.naming_set_name_by_naming_series(doc)


def make_autoname(key="", doctype="", doc="", *, ignore_validate=False):
	"""naming.py:271-293."""
	return _core.naming_make_autoname(key, doctype, doc, ignore_validate=ignore_validate)


def _generate_random_string(length=10):
	"""naming.py:310-323."""
	return _core.naming_generate_random_string(length)


def parse_naming_series(parts, doctype=None, doc=None, number_generator=None):
	"""naming.py:326-387."""
	return _core.naming_parse_naming_series(parts, doctype, doc, number_generator)


def has_custom_parser(e):
	"""naming.py:390-392."""
	return _core.naming_has_custom_parser(e)


def determine_consecutive_week_number(datetime):
	"""naming.py:395-405."""
	return _core.naming_determine_consecutive_week_number(datetime)


def getseries(key, digits):
	"""naming.py:408-432."""
	return _core.naming_getseries(key, digits)


def revert_series_if_last(key, name, doc=None):
	"""naming.py:435-487."""
	return _core.naming_revert_series_if_last(key, name, doc)


def get_default_naming_series(doctype):
	"""naming.py:490-498."""
	return _core.naming_get_default_naming_series(doctype)


def append_number_if_name_exists(doctype, value, fieldname="name", separator="-", filters=None):
	"""naming.py:531-558."""
	return _core.naming_append_number_if_name_exists(doctype, value, fieldname, separator, filters)


def validate_name(doctype: str, name: int | str):
	"""naming.py:501-528 (the autoincrement form is not built)."""
	return _core.naming_validate_name(doctype, name)


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise NotImplementedError(f"frappe.model.naming.{name} is not implemented in RFrappe yet")
