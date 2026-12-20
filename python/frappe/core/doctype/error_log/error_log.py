"""The Error Log controller (frappe:frappe/core/doctype/error_log/error_log.py:13-47): the
validation `frappe.log_error` inserts through. onload and the whitelisted helpers are not built."""

from frappe.model.document import Document


class ErrorLog(Document):
	def validate(self):
		self.method = str(self.method)
		self.error = str(self.error)
		if len(self.method) > 140:
			self.error = f"{self.method}\n{self.error}"
			self.method = self.method[:140]
