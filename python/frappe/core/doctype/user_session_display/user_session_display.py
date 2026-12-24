"""frappe:frappe/core/doctype/user_session_display/user_session_display.py: a row of a User's open sessions,
which `User.active_sessions` computes and no table keeps. The four methods raise in stock too."""

from frappe.model.document import Document


class UserSessionDisplay(Document):
	def db_insert(self, *args, **kwargs):
		raise NotImplementedError

	def load_from_db(self, *args, **kwargs):
		raise NotImplementedError

	def db_update(self, *args, **kwargs):
		raise NotImplementedError

	def delete(self, *args, **kwargs):
		raise NotImplementedError
