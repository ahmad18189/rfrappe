"""frappe:frappe/desk/doctype/bulk_update/bulk_update.py: submitting, cancelling and updating many
documents (`rust:bulk_update`, BOT-03 batch 5c)."""

from typing import Any

import frappe
from frappe import _core
from frappe.core.doctype.submission_queue.submission_queue import queue_submission  # noqa: F401
from frappe.model.document import Document
from frappe.utils import cint  # noqa: F401
from frappe.utils.scheduler import is_scheduler_inactive  # noqa: F401


class BulkUpdate(Document):
	@frappe.whitelist()
	def bulk_update(self):
		"""bulk_update.py:30-48."""
		return _core.bulk_update_run(self)


@frappe.whitelist(methods=["POST"])
def submit_cancel_or_update_docs(
	doctype: str,
	docnames: str | list[str],
	action: str = "submit",
	data: str | dict[str, Any] | None = None,
	task_id: str | None = None,
):
	"""bulk_update.py:51-77."""
	return _core.bulk_update_submit_cancel_or_update_docs(doctype, docnames, action, data, task_id)


def _bulk_action(doctype, docnames, action, data, task_id=None):
	"""bulk_update.py:80-142."""
	return _core.bulk_update_bulk_action(doctype, docnames, action, data, task_id)


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise NotImplementedError(
		f"frappe.desk.doctype.bulk_update.bulk_update.{name} is not implemented in RFrappe yet"
	)
