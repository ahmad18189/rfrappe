"""The View Log controller (frappe:frappe/core/doctype/view_log/view_log.py:8-31), which a form load
inserts through (BOT-03 batch 5c). `clear_old_logs` is not built."""

from frappe.model.document import Document


class ViewLog(Document):
	@staticmethod
	def clear_old_logs(days=180):
		raise NotImplementedError("ViewLog.clear_old_logs is not implemented in RFrappe yet")
