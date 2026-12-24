"""frappe:frappe/model/utils/__init__.py: only what RFrappe builds."""

import frappe
from frappe import _core


def set_default(doc, key):
	"""utils/__init__.py:26-35."""
	return _core.model_utils_set_default(doc, key)


class InvalidIncludePath(frappe.ValidationError):
	pass


def render_include(content):
	"""utils/__init__.py:57-92 (BOT-03 batch 5c)."""
	return _core.model_utils_render_include(content)


def get_fetch_values(doctype, fieldname, value):
	"""utils/__init__.py:95-137."""
	return _core.model_utils_get_fetch_values(doctype, fieldname, value)


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise NotImplementedError(f"frappe.model.utils.{name} is not implemented in RFrappe yet")
