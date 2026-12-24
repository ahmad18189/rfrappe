"""`json_handler` (frappe:frappe/utils/response.py:222-262). The HTTP response builders are
not here yet."""

import datetime
from collections.abc import Iterable
from decimal import Decimal
from pathlib import Path
from re import Match
from uuid import UUID

from frappe import _core
from frappe.utils.local import LocalProxy

DateOrTimeTypes = (datetime.date, datetime.datetime, datetime.time)


def is_traceback_allowed():
	"""frappe:frappe/utils/response.py:68-78."""
	return _core.response_is_traceback_allowed()


def json_handler(obj):
	"""serialize non-serializable data for json"""
	if isinstance(obj, DateOrTimeTypes):
		return str(obj)
	elif isinstance(obj, datetime.timedelta):
		raise NotImplementedError("serialising timedelta (format_timedelta) is not built in RFrappe yet")
	elif isinstance(obj, LocalProxy):
		return str(obj)
	elif hasattr(obj, "__json__"):
		return obj.__json__()
	elif isinstance(obj, Iterable):
		return list(obj)
	elif isinstance(obj, Decimal):
		return float(obj)
	elif isinstance(obj, Match):
		return obj.string
	elif type(obj) is type or isinstance(obj, Exception):
		return repr(obj)
	elif callable(obj):
		return repr(obj)
	elif isinstance(obj, Path):
		return str(obj)
	elif isinstance(obj, UUID):
		return str(obj)
	else:
		raise TypeError(f"""Object of type {type(obj)} with value of {obj!r} is not JSON serializable""")
