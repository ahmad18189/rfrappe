"""frappe:frappe/desk/doctype/todo/todo.py: the ToDo controller (BOT-03 batch 5b), each method one
call into Rust (`rust:desk_assign`); its permission handlers are Rust built-ins (batch 3,
frappe_core::hooks::BUILT_PERMISSION_HANDLERS). `new_todo` and `on_doctype_update` are not built."""

from frappe import _core
from frappe.model.document import Document

exclude_from_linked_with = True


class ToDo(Document):
	DocType = "ToDo"

	def validate(self):
		_core.todo_validate(self)

	def on_update(self):
		_core.todo_on_update(self)

	def on_trash(self):
		_core.todo_on_trash(self)

	def add_assign_comment(self, text, comment_type):
		return _core.todo_add_assign_comment(self, text, comment_type)

	def delete_communication_links(self):
		return _core.todo_delete_communication_links(self)

	def update_in_reference(self):
		return _core.todo_update_in_reference(self)

	@classmethod
	def get_owners(cls, filters=None):
		"""todo.py:137-141."""
		return _core.todo_get_owners(cls.DocType, filters)


def get_permission_query_conditions(user):
	"""todo.py:149-161."""
	return _core.perm_builtin_query_conditions("frappe.desk.doctype.todo.todo.get_permission_query_conditions", user)


def has_permission(doc, ptype="read", user=None):
	"""todo.py:164-172."""
	return _core.perm_builtin_has_permission("frappe.desk.doctype.todo.todo.has_permission", doc, ptype, user)


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise NotImplementedError(f"frappe.desk.doctype.todo.todo.{name} is not implemented in RFrappe yet")
