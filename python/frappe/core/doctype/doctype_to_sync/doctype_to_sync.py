"""frappe:frappe/core/doctype/doctype_to_sync/doctype_to_sync.py: a row of a snapshot report, without
logic of its own."""

from frappe.model.document import Document


class DoctypeToSync(Document):
	_DOCTYPE_NAME = "Synced Report Doctype Table"
