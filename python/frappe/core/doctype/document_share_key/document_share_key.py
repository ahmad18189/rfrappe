"""frappe:frappe/core/doctype/document_share_key/document_share_key.py (BOT-03 batch 1c): the key that lets a
visitor print one document. frappe.www.printview.validate_key loads it."""

from frappe import _core
from frappe.model.document import Document
from frappe.utils import getdate


class DocumentShareKey(Document):
	def before_insert(self):
		_core.share_key_before_insert(self)


def is_expired(expires_on):
	return expires_on and expires_on < getdate()
