"""frappe:frappe/model/__init__.py: only what RFrappe builds."""

from frappe import _core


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
