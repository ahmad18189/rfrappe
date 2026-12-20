"""`frappe.utils.formatters` (frappe:frappe/utils/formatters.py). `format_value` is not built yet
(it needs the field precision and currency of `frappe.model.meta`), so importing it fails."""

from frappe.utils.data import fmt_money  # noqa: F401  (stock imports it, :12)
