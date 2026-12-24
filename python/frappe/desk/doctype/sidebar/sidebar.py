"""frappe:frappe/desk/doctype/sidebar/sidebar.py (the Sidebar controller, resolve_sidebar and the
desk's sidebar routes) is not built and fails visibly."""


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise NotImplementedError(f"frappe.desk.doctype.sidebar.sidebar.{name} is not implemented in RFrappe yet")
