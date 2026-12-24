"""frappe:frappe/core/doctype/user_type/user_type_dashboard.py: Frappe's one DocType dashboard."""

from frappe import _


def get_data():
	return {"fieldname": "user_type", "transactions": [{"label": _("Reference"), "items": ["User"]}]}
