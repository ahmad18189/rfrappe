"""`frappe.utils.dashboard` (frappe:frappe/utils/dashboard.py): `cache_source`, the decorator of the
apps' chart sources, and the job it queues (BOT-03 batch 1b). The decorator is Python's (D8), its steps
Rust's (`rust:utils_misc`). Syncing dashboards from an app's files is not built and fails visibly."""

from functools import wraps

from frappe import _core
from frappe.utils import cint, get_link_to_form  # noqa: F401


def cache_source(function):
	"""dashboard.py:14-36."""

	@wraps(function)
	def wrapper(*args, **kwargs):
		return _core.dashboard_cached_source(function, kwargs)

	return wrapper


def generate_and_cache_results(args, function, cache_key, chart):
	"""dashboard.py:39-77. It caches nothing, as in stock."""
	return _core.dashboard_generate_results(args, function, chart)


def update_last_synced_on(chart_name: str, synced_on: str):
	"""dashboard.py:80-82."""
	_core.dashboard_update_last_synced_on(chart_name, synced_on)


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise NotImplementedError(f"frappe.utils.dashboard.{name} is not implemented in RFrappe yet")
