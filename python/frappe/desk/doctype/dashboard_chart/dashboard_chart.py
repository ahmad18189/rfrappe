"""frappe:frappe/desk/doctype/dashboard_chart/dashboard_chart.py: `get_result`, in Rust (`rust:desk`,
BOT-03 batch 5a). The Dashboard Chart controller, its permission handlers and the rest of the
module are not built and fail visibly."""

from frappe import _core
# The names stock imports from dateutils that RFrappe has (:19-24); get_period_beginning is not built.
from frappe.utils.dateutils import (  # noqa: F401
	get_dates_from_timegrain,
	get_from_date_from_timespan,
	get_period,
)


def get_result(data, timegrain, from_date, to_date, chart_type):
	"""dashboard_chart.py:306-322."""
	return _core.dashboard_chart_get_result(data, timegrain, from_date, to_date, chart_type)


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise NotImplementedError(f"frappe.desk.doctype.dashboard_chart.dashboard_chart.{name} is not implemented in RFrappe yet")
