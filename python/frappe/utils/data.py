"""`frappe.utils.data` (frappe:frappe/utils/data.py): names and signatures of stock's helpers.

Each function is a thin adapter over Rust (`frappe._core.utils`, kernels in
`frappe_core::utils`); the docstring names the stock lines it rebuilds. Names stock has here that
RFrappe does not build yet are missing, so an import of one fails visibly.
"""

import datetime
import re

import frappe
from frappe import _core
from frappe.deprecation_dumpster import get_number_format_info  # noqa: F401  (stock re-exports it, :1503)
from frappe.utils.number_format import NUMBER_FORMAT_MAP, NumberFormat  # noqa: F401

_u = _core.utils

DateTimeLikeObject = str | datetime.date | datetime.datetime
NumericType = int | float

DATE_FORMAT = "%Y-%m-%d"
TIME_FORMAT = "%H:%M:%S.%f"
DATETIME_FORMAT = f"{DATE_FORMAT} {TIME_FORMAT}"
HTML_TAG_PATTERN = re.compile("<[^>]+>")  # data.py:84


# ---- dates and times (frappe:frappe/utils/data.py:86-1014) --------------------------------------


def is_invalid_date_string(date_string):
	"""frappe:frappe/utils/data.py:111-116."""
	return _u.is_invalid_date_string(date_string)


def getdate(string_date=None, parse_day_first=False):
	"""frappe:frappe/utils/data.py:119-148."""
	return _u.getdate(string_date, parse_day_first)


def get_datetime(datetime_str=None):
	"""frappe:frappe/utils/data.py:151-186."""
	return _u.get_datetime(datetime_str)


def to_timedelta(time_str):
	"""frappe:frappe/utils/data.py:221-236."""
	return _u.to_timedelta(time_str)


def add_to_date(
	date=None,
	years=0,
	months=0,
	weeks=0,
	days=0,
	hours=0,
	minutes=0,
	seconds=0,
	as_string=False,
	as_datetime=False,
):
	"""frappe:frappe/utils/data.py:283-322."""
	return _u.add_to_date(date, years, months, weeks, days, hours, minutes, seconds, as_string, as_datetime)


def add_days(date, days):
	"""frappe:frappe/utils/data.py:325-327."""
	return _u.add_days(date, days)


def add_months(date, months):
	"""frappe:frappe/utils/data.py:330-332."""
	return _u.add_months(date, months)


def add_years(date, years):
	"""frappe:frappe/utils/data.py:335-337."""
	return _u.add_years(date, years)


def date_diff(string_ed_date, string_st_date):
	"""frappe:frappe/utils/data.py:340-342."""
	return _u.days_diff(string_ed_date, string_st_date)


def days_diff(string_ed_date, string_st_date):
	"""frappe:frappe/utils/data.py:345-347."""
	return _u.days_diff(string_ed_date, string_st_date)


def month_diff(string_ed_date, string_st_date):
	"""frappe:frappe/utils/data.py:350-354."""
	return _u.month_diff(string_ed_date, string_st_date)


def time_diff(string_ed_date, string_st_date):
	"""frappe:frappe/utils/data.py:357-359."""
	return _u.time_diff(string_ed_date, string_st_date)


def time_diff_in_seconds(string_ed_date, string_st_date):
	"""frappe:frappe/utils/data.py:362-364."""
	return _u.time_diff_in_seconds(string_ed_date, string_st_date)


def time_diff_in_hours(string_ed_date, string_st_date):
	"""frappe:frappe/utils/data.py:367-369."""
	return _u.time_diff_in_hours(string_ed_date, string_st_date)


def now_datetime():
	"""frappe:frappe/utils/data.py:372-374."""
	return _u.now_datetime()


def get_timestamp(date=None):
	"""frappe:frappe/utils/data.py:377-381."""
	return _u.get_timestamp(date)


def get_system_timezone():
	"""frappe:frappe/utils/data.py:389-391."""
	return _u.get_system_timezone()


def convert_utc_to_system_timezone(utc_timestamp):
	"""frappe:frappe/utils/data.py:410-413."""
	return _u.convert_utc_to_system_timezone(utc_timestamp)


def now():
	"""frappe:frappe/utils/data.py:416-425."""
	return _u.now()


def nowdate():
	"""frappe:frappe/utils/data.py:428-430."""
	return _u.nowdate()


def today():
	"""frappe:frappe/utils/data.py:433-435."""
	return _u.nowdate()


def nowtime():
	"""frappe:frappe/utils/data.py:457-459."""
	return _u.nowtime()


def get_first_day(dt, d_years=0, d_months=0, as_str=False):
	"""frappe:frappe/utils/data.py:471-487."""
	return _u.get_first_day(dt, d_years, d_months, as_str)


def get_quarter_start(dt=None, as_str=False):
	"""frappe:frappe/utils/data.py:499-508."""
	return _u.get_quarter_start(dt, as_str)


def get_first_day_of_week(dt, as_str=False):
	"""frappe:frappe/utils/data.py:518-525."""
	return _u.get_first_day_of_week(dt, as_str)


def get_year_start(dt, as_str=False):
	"""frappe:frappe/utils/data.py:551-555."""
	return _u.get_year_start(dt, as_str)


def get_last_day(dt):
	"""frappe:frappe/utils/data.py:576-581."""
	return _u.get_last_day(dt)


def is_last_day_of_the_month(dt):
	"""frappe:frappe/utils/data.py:584-587."""
	return _u.is_last_day_of_the_month(dt)


def get_quarter_ending(date=None, as_str=False):
	"""frappe:frappe/utils/data.py:600-618."""
	return _u.get_quarter_ending(date, as_str)


def get_year_ending(date=None, as_str=False):
	"""frappe:frappe/utils/data.py:630-639."""
	return _u.get_year_ending(date, as_str)


def get_time(time_str):
	"""frappe:frappe/utils/data.py:642-665."""
	return _u.get_time(time_str)


def get_datetime_str(datetime_obj):
	"""frappe:frappe/utils/data.py:668-672."""
	return _u.get_datetime_str(datetime_obj)


def get_date_str(date_obj):
	"""frappe:frappe/utils/data.py:675-679."""
	return _u.get_date_str(date_obj)


def format_date(string_date=None, format_string=None, parse_day_first=False):
	"""frappe:frappe/utils/data.py:711-743."""
	return _u.format_date(string_date, format_string, parse_day_first)


formatdate = format_date  # For backwards compatibility (frappe:frappe/utils/data.py:742)


def format_time(time_string=None, format_string=None):
	"""frappe:frappe/utils/data.py:745-770."""
	return _u.format_time(time_string, format_string)


def format_datetime(datetime_string, format_string=None):
	"""frappe:frappe/utils/data.py:773-798."""
	return _u.format_datetime(datetime_string, format_string)


def format_duration(seconds, hide_days=False):
	"""frappe:frappe/utils/data.py:801-833."""
	return _u.format_duration(seconds, hide_days)


def get_weekdays():
	"""frappe:frappe/utils/data.py:873-878."""
	return _u.get_weekdays()


def get_weekday(datetime=None):
	"""frappe:frappe/utils/data.py:881-893."""
	return _u.get_weekday(datetime)


def get_timespan_date_range(timespan):
	"""frappe:frappe/utils/data.py:910-1006."""
	return _u.get_timespan_date_range(timespan)


def global_date_format(date, format="long"):
	"""frappe:frappe/utils/data.py:1009-1014."""
	return _u.global_date_format(date, format)


def has_common(l1, l2):
	"""frappe:frappe/utils/data.py:1017-1019."""
	return _u.has_common(l1, l2)


def cast_fieldtype(fieldtype, value, show_warning=True):
	"""frappe:frappe/utils/data.py:1022-1059."""
	return _u.cast_fieldtype(fieldtype, value, show_warning)


def cast(fieldtype, value=None):
	"""frappe:frappe/utils/data.py:1062-1108."""
	return _u.cast(fieldtype, value)


# ---- numbers (frappe:frappe/utils/data.py:1123-1621) ----------------------------------------------


def flt(s, precision=None, rounding_method=None):
	"""frappe:frappe/utils/data.py:1123-1163."""
	return _u.flt(s, precision, rounding_method)


def cint(s, default=0):
	"""frappe:frappe/utils/data.py:1166-1190."""
	return _u.cint(s, default)


def floor(s):
	"""frappe:frappe/utils/data.py:1195-1201."""
	return _u.floor(s)


def ceil(s):
	"""frappe:frappe/utils/data.py:1204-1210."""
	return _u.ceil(s)


def cstr(s, encoding="utf-8"):
	"""frappe:frappe/utils/data.py:1213-1215."""
	return _u.as_unicode(s, encoding)


def encode(obj, encoding="utf-8"):
	"""frappe:frappe/utils/data.py:1384-1396."""
	return _core.data_encode(obj, encoding)


def get_currency_precision() -> int | None:
	"""frappe:frappe/utils/data.py:1410-1413."""
	return _core.data_get_currency_precision()


def sbool(x):
	"""frappe:frappe/utils/data.py:1218-1239."""
	return _u.sbool(x)


def rounded(num, precision=0, rounding_method=None):
	"""frappe:frappe/utils/data.py:1242-1260."""
	return _u.rounded(num, precision, rounding_method)


def safe_div(numerator, denominator, precision=2):
	"""frappe:frappe/utils/data.py:1353-1364."""
	return _u.safe_div(numerator, denominator, precision)


def round_based_on_smallest_currency_fraction(value, currency, precision=2):
	"""frappe:frappe/utils/data.py:1367-1381."""
	return _u.round_based_on_smallest_currency_fraction(value, currency, precision)


def fmt_money(amount, precision=None, currency=None, format=None):
	"""frappe:frappe/utils/data.py:1416-1500."""
	return _u.fmt_money(amount, precision, currency, format)


def money_in_words(number, main_currency=None, fraction_currency=None):
	"""frappe:frappe/utils/data.py:1526-1603."""
	return _u.money_in_words(number, main_currency, fraction_currency)


def in_words(integer, in_million=True):
	"""frappe:frappe/utils/data.py:1607-1621."""
	return _u.in_words(integer, in_million)


# ---- text and URLs (frappe:frappe/utils/data.py:1838-2779) -------------------------------------


def strip_html(text):
	"""frappe:frappe/utils/data.py:1838-1840."""
	return _u.strip_html(text)


def escape_html(text):
	"""frappe:frappe/utils/data.py:1843-1859."""
	return _u.escape_html(text)


def pretty_date(iso_datetime, mini=False):
	"""frappe:frappe/utils/data.py:1862-1881."""
	return _u.pretty_date(iso_datetime, mini)


def comma_or(some_list, add_quotes=True):
	"""frappe:frappe/utils/data.py:1884-1899."""
	return _u.comma_or(some_list, add_quotes)


def comma_and(some_list, add_quotes=True):
	"""frappe:frappe/utils/data.py:1902-1917."""
	return _u.comma_and(some_list, add_quotes)


def comma_sep(some_list, pattern, add_quotes=True):
	"""frappe:frappe/utils/data.py:1920-1940."""
	return _u.comma_sep(some_list, pattern, add_quotes)


def new_line_sep(some_list):
	"""frappe:frappe/utils/data.py:1943-1959."""
	return _u.new_line_sep(some_list)


def filter_strip_join(some_list, sep):
	"""frappe:frappe/utils/data.py:1962-1964."""
	return _u.filter_strip_join(some_list, sep)


def get_url(uri=None, full_address=False, allow_header_override=True):
	"""frappe:frappe/utils/data.py:1967-2027."""
	return _u.get_url(uri, full_address, allow_header_override)


def get_host_name_from_request():
	"""frappe:frappe/utils/data.py:2034-2042."""
	return _u.get_host_name_from_request()


def url_contains_port(url):
	"""frappe:frappe/utils/data.py:2045-2051."""
	return _u.url_contains_port(url)


def get_link_to_form(doctype, name=None, label=None):
	"""frappe:frappe/utils/data.py:2062-2073."""
	return _u.get_link_to_form(doctype, name, label)


def get_link_to_report(name, label=None, report_type=None, doctype=None, filters=None):
	"""frappe:frappe/utils/data.py:2083-2130."""
	return _u.get_link_to_report(name, label, report_type, doctype, filters)


def get_url_to_form(doctype, name=None):
	"""frappe:frappe/utils/data.py:2141-2152."""
	return _u.get_url_to_form(doctype, name)


def get_url_to_list(doctype):
	"""frappe:frappe/utils/data.py:2155-2161."""
	return _u.get_url_to_list(doctype)


def get_filtered_list_link(doctype, docnames=None, label=None):
	"""frappe:frappe/utils/data.py:2205-2220."""
	return _u.get_filtered_list_link(doctype, docnames, label)


def make_filter_tuple(doctype, key, value):
	"""frappe:frappe/utils/data.py:2453-2458."""
	return _u.make_filter_tuple(doctype, key, value)


def unique(seq):
	"""frappe:frappe/utils/data.py:2580-2586."""
	return _u.unique(seq)


def strip(val, chars=None):
	"""frappe:frappe/utils/data.py:2589-2595."""
	return _u.strip(val, chars)


def get_string_between(start, string, end):
	"""frappe:frappe/utils/data.py:2598-2604."""
	return _u.get_string_between(start, string, end)


def is_html(text: str) -> bool:
	"""frappe:frappe/utils/data.py:1624-1628: the match itself, or None, as in stock."""
	if not isinstance(text, str):
		return False
	return HTML_TAG_PATTERN.search(text)


def md_to_html(markdown_text):
	"""frappe:frappe/utils/data.py:2619-2636."""
	return _u.md_to_html(markdown_text)


def markdown(markdown_text):
	"""frappe:frappe/utils/data.py:2639-2641."""
	return md_to_html(markdown_text)


def format_timedelta(o: datetime.timedelta | str) -> str:
	"""frappe:frappe/utils/data.py:2862-2879."""
	return _core.data_format_timedelta(o)


def sha256_hash(input):
	"""frappe:frappe/utils/data.py:2657-2661."""
	return _u.sha256_hash(input)


def guess_date_format(date_string):
	"""frappe:frappe/utils/data.py:2678-2761."""
	return _u.guess_date_format(date_string)


def parse_json(val):
	"""frappe:frappe/utils/data.py:2771-2779."""
	return _u.parse_json(val)


class UnicodeWithAttrs(str):
	"""frappe:frappe/utils/data.py:2856-2859."""

	def __init__(self, text):
		self.toc_html = text.toc_html
		self.metadata = text.metadata


def bold(text):
	"""frappe:frappe/utils/data.py:2922-2924."""
	return _u.bold(text)


def as_unicode(text, encoding="utf-8"):
	"""frappe:frappe/utils/data.py:2956-2965."""
	return _u.as_unicode(text, encoding)


# `recursive_defaultdict()` (frappe:frappe/utils/data.py:2986-2987).
recursive_defaultdict = _core.recursive_defaultdict
