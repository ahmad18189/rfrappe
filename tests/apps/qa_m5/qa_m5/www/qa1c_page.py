import frappe

no_cache = 1


def get_context(context):
	if frappe.form_dict.x == "throw":
		frappe.throw("qa1c thrown")
	if frappe.form_dict.x == "refuse":
		raise frappe.PermissionError
	context.word = f"from {frappe.local.request.method}"
