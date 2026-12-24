"""frappe:frappe/core/doctype/activity_log/activity_log.py: the ActivityLog controller and
`add_authentication_log`, in Rust (`rust:sessions`, BOT-03 batch 1b). Clearing old logs and the
DocType's indexes are not built."""

from frappe import _core
from frappe.core.utils import set_timeline_doc
from frappe.model.document import Document
from frappe.utils import get_fullname, now, strip_html  # noqa: F401


class ActivityLog(Document):
	def before_insert(self):
		_core.activity_before_insert(self)

	def validate(self):
		self.set_status()
		set_timeline_doc(self)
		self.set_ip_address()

	def set_status(self):
		_core.activity_set_status(self)

	def set_ip_address(self):
		_core.activity_set_ip_address(self)

	@staticmethod
	def clear_old_logs(days=None):
		raise NotImplementedError(
			"ActivityLog.clear_old_logs is not implemented in RFrappe yet (frappe:frappe/core/doctype/activity_log/activity_log.py:58-63)"
		)


def add_authentication_log(subject, user, operation="Login", status="Success"):
	"""activity_log.py:72-81."""
	_core.activity_add_authentication_log(subject, user, operation, status)


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise NotImplementedError(
		f"frappe.core.doctype.activity_log.activity_log.{name} is not implemented in RFrappe yet"
	)
