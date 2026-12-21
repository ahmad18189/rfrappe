"""frappe:frappe/desk/doctype/tag_link/tag_link.py (BOT-03 batch 5b): the Tag Link controller and
`has_tags`, one call into Rust each (`rust:desk_form`, the shared `doctype_has_tags::{doctype}`
key, decision 0005); the permission handler is a Rust built-in. `on_doctype_update` is not built."""

from frappe import _core
from frappe.model.document import Document


class TagLink(Document):
	def clear_cache(self):
		"""tag_link.py:25-28."""
		super().clear_cache()
		_core.tag_link_clear_cache(self)


def get_permission_query_conditions(user: str | None = None) -> str:
	"""tag_link.py:35-45."""
	return _core.perm_builtin_query_conditions("frappe.desk.doctype.tag_link.tag_link.get_permission_query_conditions", user)


def has_tags(doctype: str):
	"""tag_link.py:48-54."""
	return _core.tag_link_has_tags(doctype)


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise NotImplementedError(f"frappe.desk.doctype.tag_link.tag_link.{name} is not implemented in RFrappe yet")
