"""frappe:frappe/core/doctype/docfield/docfield.py (BOT-03 batch 5d: a report's columns are `df.as_dict()`)."""

import frappe
from frappe.model.document import Document


class DocField(Document):
	def get_link_doctype(self):
		"""docfield.py:132-152: the Link DocType of a Link or of a Table MultiSelect's child table."""
		if self.fieldtype == "Link":
			return self.options
		if self.fieldtype == "Table MultiSelect":
			return frappe.db.get_value(
				"DocField",
				{"fieldtype": "Link", "parenttype": "DocType", "parent": self.options, "in_list_view": 1},
				"options",
			)

	def get_select_options(self):
		"""docfield.py:154-157."""
		if self.fieldtype == "Select":
			return [d for d in (self.options or "").split("\n") if d]

	def __repr__(self):
		"""docfield.py:159-166."""
		unsaved = "unsaved" if not self.name else ""
		docstatus = f" docstatus={self.docstatus}" if self.docstatus else ""
		parent = f" parent={self.parent}" if getattr(self, "parent", None) else ""
		return f"<{self.fieldtype}{self.__class__.__name__}: {self.fieldname}{docstatus}{parent}{unsaved}>"
