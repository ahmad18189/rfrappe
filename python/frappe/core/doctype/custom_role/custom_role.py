"""frappe:frappe/core/doctype/custom_role/custom_role.py (`rust:report_doc`, BOT-03 batch 5d)."""

import frappe
from frappe import _core
from frappe.model.document import Document


class CustomRole(Document):
	def validate(self):
		"""custom_role.py:24-26."""
		if self.report and not self.ref_doctype:
			self.ref_doctype = frappe.db.get_value("Report", self.report, "ref_doctype")

	def get_permission_log_options(self, event=None):
		"""custom_role.py:28-31."""
		if self.report:
			return {"for_doctype": "Report", "for_document": self.report, "fields": ["roles"]}
		return {"for_doctype": "Page", "for_document": self.page, "fields": ["roles"]}


def get_custom_allowed_roles(field, name):
	"""custom_role.py:34-41."""
	return _core.custom_role_get_custom_allowed_roles(field, name)
