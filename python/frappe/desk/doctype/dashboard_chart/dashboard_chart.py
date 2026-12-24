"""frappe:frappe/desk/doctype/dashboard_chart/dashboard_chart.py: `get_result`, in Rust (`rust:desk`,
BOT-03 batch 5a). The Dashboard Chart controller loads a chart, which `cache_source` does (batch 1b);
saving one, its permission handlers and the rest of the module are not built and fail visibly."""

from frappe import _core
from frappe.model.document import Document
# The names stock imports from dateutils that RFrappe has (:19-24); get_period_beginning is not built.
from frappe.utils.dateutils import (  # noqa: F401
	get_dates_from_timegrain,
	get_from_date_from_timespan,
	get_period,
)


def _not_built(name):
	def method(self, *args, **kwargs):
		raise NotImplementedError(
			f"DashboardChart.{name} (frappe:frappe/desk/doctype/dashboard_chart/dashboard_chart.py) is not implemented in RFrappe yet"
		)

	method.__name__ = name
	return method


class DashboardChart(Document):
	on_update = _not_built("on_update")
	validate = _not_built("validate")
	check_required_field = _not_built("check_required_field")
	check_document_type = _not_built("check_document_type")
	validate_custom_options = _not_built("validate_custom_options")


def get_result(data, timegrain, from_date, to_date, chart_type):
	"""dashboard_chart.py:306-322."""
	return _core.dashboard_chart_get_result(data, timegrain, from_date, to_date, chart_type)


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise NotImplementedError(f"frappe.desk.doctype.dashboard_chart.dashboard_chart.{name} is not implemented in RFrappe yet")
