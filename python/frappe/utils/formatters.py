"""`frappe.utils.formatters` (frappe:frappe/utils/formatters.py), in Rust (`rust:formatters`)."""

import re

from dateutil.parser import ParserError  # noqa: F401  (raised by format_time)

from frappe import _core
from frappe.utils import (  # noqa: F401  (called by name from Rust)
	cint,
	cstr,
	flt,
	fmt_money,
	format_datetime,
	format_duration,
	format_time,
	format_timedelta,
	formatdate,
)

BLOCK_TAGS_PATTERN = re.compile(r"(<br|<div|<p)")


def format_value(value, df=None, doc=None, currency=None, translated=False, format=None):
	"""formatters.py:26-153."""
	return _core.formatters_format_value(value, df, doc, currency, translated, format)
