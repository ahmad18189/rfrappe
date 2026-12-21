"""frappe:frappe/model/utils/rename_field.py, in Rust (`rust:rename`). Report Builder reports
naming the field (`update_reports`) are not rewritten yet and fail visibly."""

from frappe import _core


def rename_field(doctype, old_fieldname, new_fieldname, validate=True):
	"""utils/rename_field.py:11-56."""
	return _core.rename_rename_field(doctype, old_fieldname, new_fieldname, bool(validate))


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise NotImplementedError(f"frappe.model.utils.rename_field.{name} is not implemented in RFrappe yet")
