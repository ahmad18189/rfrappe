"""frappe:frappe/model/utils/__init__.py: only what RFrappe builds."""

from frappe import _core


def set_default(doc, key):
	"""utils/__init__.py:26-35."""
	return _core.model_utils_set_default(doc, key)


def get_fetch_values(doctype, fieldname, value):
	"""utils/__init__.py:95-137."""
	return _core.model_utils_get_fetch_values(doctype, fieldname, value)


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise NotImplementedError(f"frappe.model.utils.{name} is not implemented in RFrappe yet")
