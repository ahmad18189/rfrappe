"""frappe:frappe/core/doctype/defaultvalue/defaultvalue.py: a child table (User defaults) with no controller code; `on_doctype_update` is not built."""

from frappe.model.document import Document


class DefaultValue(Document):
	pass


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise NotImplementedError(f"frappe.core.doctype.defaultvalue.defaultvalue.{name} is not implemented in RFrappe yet")
