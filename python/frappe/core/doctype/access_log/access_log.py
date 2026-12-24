"""frappe:frappe/core/doctype/access_log/access_log.py: who exported or printed what
(`rust:report_export`, BOT-03 batch 5d). `clear_old_logs` is not built."""

from typing import Any

import frappe
from frappe import _core
from frappe.model.document import Document


class AccessLog(Document):
	@staticmethod
	def clear_old_logs(days=30):
		raise NotImplementedError("AccessLog.clear_old_logs is not implemented in RFrappe yet")


@frappe.whitelist()
@frappe.write_only()
def make_access_log(
	doctype: str | None = None,
	document: str | int | None = None,
	method: str | None = None,
	file_type: str | None = None,
	report_name: str | None = None,
	filters: str | list | dict[str, Any] | None = None,
	page: str | None = None,
	columns: str | None = None,
):
	"""access_log.py:42-77. The three attempts of its `tenacity.retry` are Rust's."""
	_core.access_log_make_access_log(
		{
			"doctype": doctype,
			"document": document,
			"method": method,
			"file_type": file_type,
			"report_name": report_name,
			"filters": filters,
			"page": page,
			"columns": columns,
		}
	)


# only for backward compatibility
_make_access_log = make_access_log
