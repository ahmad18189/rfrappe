"""`frappe.utils.dateutils` (frappe:frappe/utils/dateutils.py): the helpers the apps import."""

from frappe import _core
from frappe.utils.data import add_to_date, get_datetime, getdate  # noqa: F401  (stock imports them, :10)

_u = _core.utils


def parse_date(date):
	"""frappe:frappe/utils/dateutils.py:39-64."""
	return _u.parse_date(date)


def get_from_date_from_timespan(to_date, timespan):
	"""frappe:frappe/utils/dateutils.py:122-134."""
	return _u.get_from_date_from_timespan(to_date, timespan)


def get_period(date, interval="Monthly"):
	"""frappe:frappe/utils/dateutils.py:137-147."""
	return _u.get_period(date, interval)


def get_period_ending(date, timegrain):
	"""frappe:frappe/utils/dateutils.py:162-171."""
	return _u.get_period_ending(date, timegrain)


def get_dates_from_timegrain(from_date, to_date, timegrain="Daily"):
	"""frappe:frappe/utils/dateutils.py:95-119."""
	return _core.dateutils_get_dates_from_timegrain(from_date, to_date, timegrain)
