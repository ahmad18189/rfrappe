"""`frappe.utils.deprecations` (frappe:frappe/utils/deprecations.py)."""

from frappe.deprecation_dumpster import (
	_old_deprecated as deprecated,
)
from frappe.deprecation_dumpster import (
	_old_deprecation_warning as deprecation_warning,
)

__all__ = ["deprecated", "deprecation_warning"]
