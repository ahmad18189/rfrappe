"""The Document Naming Settings controller (frappe:frappe/core/doctype/document_naming_settings/
document_naming_settings.py:13-251). RFrappe reads the Single (the amendment naming rule,
frappe:frappe/model/naming.py:560-566); the class has no lifecycle methods in stock either. Its
whitelisted form methods (series lists, series update, amendment rules, preview) are not built
and fail visibly."""

import frappe
from frappe.model.document import Document


class NamingSeriesNotSetError(frappe.ValidationError):
	pass


def _not_built(method):
	raise NotImplementedError(
		f"RFrappe: DocumentNamingSettings.{method} (frappe:frappe/core/doctype/document_naming_settings/"
		"document_naming_settings.py) is not built yet"
	)


class DocumentNamingSettings(Document):
	@frappe.whitelist()
	def get_transactions_and_prefixes(self):
		_not_built("get_transactions_and_prefixes")

	@frappe.whitelist()
	def update_series(self):
		_not_built("update_series")

	@frappe.whitelist()
	def get_options(self, doctype: str | None = None):
		_not_built("get_options")

	@frappe.whitelist()
	def get_current(self):
		_not_built("get_current")

	@frappe.whitelist()
	def update_amendment_rule(self):
		_not_built("update_amendment_rule")

	@frappe.whitelist()
	def update_series_start(self):
		_not_built("update_series_start")

	@frappe.whitelist()
	def preview_series(self) -> str:
		_not_built("preview_series")
