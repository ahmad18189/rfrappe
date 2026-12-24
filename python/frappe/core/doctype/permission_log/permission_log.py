"""frappe:frappe/core/doctype/permission_log/permission_log.py (`rust:permission_log`, BOT-03 batch 5d)."""

from frappe import _core
from frappe.model.document import Document


class PermissionLog(Document):
	@property
	def changed_at(self):
		"""permission_log.py:29-31."""
		return self.creation


def make_perm_log(doc, method=None):
	"""permission_log.py:34-40, a `doc_events` handler of every DocType."""
	return _core.permission_log_make_perm_log(doc, method)


def insert_perm_log(doc, doc_before_save=None, for_doctype=None, for_document=None, fields=None):
	"""permission_log.py:43-72."""
	return _core.permission_log_insert_perm_log(doc, doc_before_save, for_doctype, for_document, fields)


def get_changes(doc, doc_before_save=None, fields=None):
	"""permission_log.py:75-98."""
	return _core.permission_log_get_changes(doc, doc_before_save, fields)


def get_changes_diff(current_changes, previous_changes):
	"""permission_log.py:101-124."""
	return _core.permission_log_get_changes_diff(current_changes, previous_changes)


def get_filtered_changes(changes, filters=None):
	"""permission_log.py:127-150."""
	return _core.permission_log_get_filtered_changes(changes, filters)
