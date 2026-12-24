"""frappe:frappe/core/doctype/submission_queue/submission_queue.py: the queue a DocType with
`queue_in_background` is submitted through (`rust:bulk_update`, BOT-03 batch 5c). `clear_old_logs` is
not built."""

from urllib.parse import quote  # noqa: F401

from rq import get_current_job  # noqa: F401

import frappe
from frappe import _core
from frappe.desk.doctype.notification_log.notification_log import enqueue_create_notification  # noqa: F401
from frappe.model.document import Document
from frappe.utils import now, time_diff_in_seconds  # noqa: F401
from frappe.utils.data import cint  # noqa: F401


class SubmissionQueue(Document):
	@property
	def created_at(self):
		return self.creation

	@property
	def enqueued_by(self):
		return self.owner

	@property
	def queued_doc(self):
		return getattr(self, "to_be_queued_doc", frappe.get_doc(self.ref_doctype, self.ref_docname))

	@staticmethod
	def clear_old_logs(days=30):
		raise NotImplementedError("SubmissionQueue.clear_old_logs is not implemented in RFrappe yet")

	def insert(self, to_be_queued_doc: Document, action: str):
		"""submission_queue.py:56-60."""
		self.status = "Queued"
		self.to_be_queued_doc = to_be_queued_doc
		self.action_for_queuing = action
		super().insert(ignore_permissions=True)

	def lock(self):
		self.queued_doc.lock()

	def unlock(self):
		self.queued_doc.unlock()

	def update_job_id(self, job_id):
		"""submission_queue.py:68-75."""
		_core.submission_queue_update_job_id(self, job_id)

	def after_insert(self):
		"""submission_queue.py:77-84."""
		_core.submission_queue_after_insert(self)

	def background_submission(self, to_be_queued_doc: Document, action_for_queuing: str):
		"""submission_queue.py:86-110."""
		_core.submission_queue_background_submission(self, to_be_queued_doc, action_for_queuing)

	def notify(self, submission_status: str, action: str):
		"""submission_queue.py:112-151."""
		_core.submission_queue_notify(self, submission_status, action)

	@frappe.whitelist()
	def unlock_doc(self):
		"""submission_queue.py:153-163."""
		return _core.submission_queue_unlock_doc(self)


def queue_submission(doc: Document, action: str, alert: bool = True):
	"""submission_queue.py:166-191."""
	return _core.submission_queue_submission(doc, action, alert)


@frappe.whitelist()
def get_latest_submissions(doctype: str, docname: str | int):
	"""submission_queue.py:194-215."""
	return _core.submission_queue_get_latest_submissions(doctype, docname)


def format_tb(traceback: str | None = None):
	"""submission_queue.py:218-222."""
	return _core.submission_queue_format_tb(traceback)
