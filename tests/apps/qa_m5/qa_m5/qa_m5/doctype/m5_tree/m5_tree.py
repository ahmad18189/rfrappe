from frappe.utils.nestedset import NestedSet


class M5Tree(NestedSet):
	nsm_parent_field = "parent_m5_tree"
