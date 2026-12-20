"""Permission Type (frappe:frappe/core/doctype/permission_type/permission_type.py).

`get_doctype_ptype_map` keeps stock's per-process `site_cache` (and so its `clear_cache`); its
body is Rust's. Saving a Permission Type is not built."""

from frappe import _core
from frappe.model.document import Document
from frappe.utils.caching import site_cache

CUSTOM_FIELD_TARGET = ["Custom DocPerm", "DocPerm", "DocShare"]


class PermissionType(Document):
	def autoname(self):
		raise NotImplementedError("PermissionType.autoname is not built in RFrappe yet (stock: permission_type.py:28-29)")

	def validate(self):
		raise NotImplementedError("PermissionType.validate is not built in RFrappe yet (stock: permission_type.py)")

	def on_update(self):
		raise NotImplementedError("PermissionType.on_update is not built in RFrappe yet (stock: permission_type.py)")

	def on_trash(self):
		raise NotImplementedError("PermissionType.on_trash is not built in RFrappe yet (stock: permission_type.py)")


@site_cache
def get_doctype_ptype_map():
	"""frappe:frappe/core/doctype/permission_type/permission_type.py:153-163."""
	return _core.doctype_ptype_map()
