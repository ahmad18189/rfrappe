import frappe
from frappe.model.document import Document

form_grid_templates = {"lines": "templates/q5c_grid.html"}


class M5FormDoc(Document):
	def onload(self):
		# copied before the field-level removal (frappe:frappe/desk/form/load.py:48-49): stock lets it through
		self.set_onload("q5c", {"secret": self.get("secret"), "phone": self.get("phone")})
		if act := frappe.flags.get("qa5c_onload"):
			act(self)


def get_timeline_data(doctype, name):
	if frappe.flags.get("qa5c_slow"):
		frappe.db.sql("select sleep(2)")
	return {1767312000: 3}
