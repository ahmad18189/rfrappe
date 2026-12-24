import frappe
from frappe.utils.nestedset import NestedSet, update_nsm


class M5TreeOwn(NestedSet):
	nsm_parent_field = "reports_to"

	def on_update(self):
		how = frappe.flags.qa_tree or {}
		if frappe.local.flags.ignore_update_nsm:  # erpnext account.py:90-94, department.py:67
			return
		if how.get("update") == "plain":  # crm crm_sales_hierarchy.py:29-31, erpnext warehouse, task, employee
			update_nsm(self)
			return
		NestedSet.on_update(self)  # erpnext item_group.py:62-64
		if how.get("one_root"):
			self.validate_one_root()
		if "seen" in how:  # hrms goal.py: get_doc_before_save() after the reload
			before = self.get_doc_before_save()
			how["seen"].append([before.reports_to if before else None, self.reports_to, self.lft, self.rgt])

	def on_trash(self):
		how = frappe.flags.qa_tree or {}
		if how.get("trash") == "none":  # crm crm_sales_hierarchy.py:51-52
			return
		if how.get("trash") == "own":  # erpnext supplier_group, location, company
			self.validate_if_child_exists()
			update_nsm(self)
			return
		if how.get("trash") == "guard":
			self.allow_root_deletion = False
		NestedSet.on_trash(self, allow_root_deletion=True)  # erpnext item_group.py:67, hrms goal.py

	def before_rename(self, olddn, newdn, merge=False):
		super().before_rename(olddn, newdn, merge, "is_group")  # erpnext cost_center.py
		return newdn
