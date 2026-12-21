"""frappe:frappe/model/__init__.py: only what RFrappe builds."""

from frappe import _core

# The constants of frappe:frappe/model/__init__.py:8-160, in stock's types.
globals().update(_core.model_constants())


def get_permitted_fields(
	doctype: str,
	parenttype: str | None = None,
	user: str | None = None,
	permission_type: str | None = None,
	*,
	ignore_virtual=False,
) -> list[str]:
	"""frappe:frappe/model/__init__.py:219-264."""
	return _core.model_get_permitted_fields(
		doctype, parenttype, user, permission_type, ignore_virtual=ignore_virtual
	)


def delete_fields(args_dict, delete=0):
	"""frappe:frappe/model/__init__.py:163-218: delete the DocField rows and, with `delete`, the
	columns or Singles values."""
	return _core.model_delete_fields(args_dict, delete)


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise NotImplementedError(f"frappe.model.{name} is not implemented in RFrappe yet")
