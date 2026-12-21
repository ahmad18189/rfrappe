"""frappe:frappe/core/doctype/has_role/has_role.py: a child table of User and Role; loading one needs no controller code (BOT-03 batch 5a, `frappe.get_user()`). Its `before_insert` (:23-25) is not built."""

from frappe.model.document import Document


class HasRole(Document):

	def before_insert(self, *args, **kwargs):
		raise NotImplementedError("HasRole.before_insert (frappe:frappe/core/doctype/has_role/has_role.py) is not implemented in RFrappe yet")
