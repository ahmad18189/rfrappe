"""frappe:frappe/website/doctype/utm_source/utm_source.py: the controller, in Rust (`rust:setup_records`,
BOT-03 batch 5e)."""

from frappe import _core
from frappe.model.document import Document


class UTMSource(Document):
	def before_save(self):
		"""utm_source.py:21-23."""
		_core.utm_source_before_save(self)
