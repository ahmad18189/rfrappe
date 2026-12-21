"""frappe:frappe/desk/form/linked_with.py: `get_parent_doctypes`, in Rust (`rust:desk_search`, BOT-03
batch 5a). The rest of the module is not built."""

from frappe import _core


def get_parent_doctypes(child_doctypes, without_ignore_user_permissions_enabled=False):
	"""linked_with.py:953-969."""
	return _core.linked_with_get_parent_doctypes(child_doctypes, without_ignore_user_permissions_enabled)


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise NotImplementedError(f"frappe.desk.form.linked_with.{name} is not implemented in RFrappe yet")
