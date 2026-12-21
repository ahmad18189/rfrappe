"""frappe:frappe/model/dynamic_links.py: the map is Rust's, with stock's statements and key."""

from frappe import _core


def get_dynamic_link_map(for_delete=False):
	"""frappe:frappe/model/dynamic_links.py:28-52."""
	return _core.model_get_dynamic_link_map(for_delete)


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise NotImplementedError(f"frappe.model.dynamic_links.{name} is not implemented in RFrappe yet")
