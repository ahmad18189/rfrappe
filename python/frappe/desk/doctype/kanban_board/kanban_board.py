"""frappe:frappe/desk/doctype/kanban_board/kanban_board.py: the controller and `quick_kanban_board`, in
Rust (`rust:kanban_board`, BOT-03 batch 5e). The permission handlers are Rust built-ins (`frappe-core`
hooks). The file of a standard board in its app, which only a site in developer mode writes, and the
other routes of the module are not built and fail visibly."""

import frappe
from frappe import _core
from frappe.model.document import Document
from frappe.model.utils.user_settings import clear_user_settings_cache  # noqa: F401

TITLE_FIELDTYPES = ("Data", "Text", "Small Text", "Text Editor")


class KanbanBoard(Document):
	def validate(self):
		"""kanban_board.py:50-53."""
		_core.kanban_board_validate(self)

	def validate_standard(self):
		"""kanban_board.py:55-75."""
		_core.kanban_board_validate_standard(self)

	def _was_standard(self) -> bool:
		"""kanban_board.py:77-79."""
		return _core.kanban_board_was_standard(self)

	def on_change(self):
		"""kanban_board.py:81-83."""
		_core.kanban_board_on_change(self)

	def on_update(self):
		"""kanban_board.py:85-93."""
		_core.kanban_board_on_update(self)

	def on_trash(self):
		"""kanban_board.py:95-105."""
		_core.kanban_board_on_trash(self)

	def remove_export(self):
		"""kanban_board.py:107-110."""
		_core.kanban_board_export_not_built()

	def before_rename(self, old: str, new: str, merge: bool = False):
		"""kanban_board.py:112-114."""
		_core.kanban_board_before_rename(self)

	def get_export_path(self):
		"""kanban_board.py:116-124."""
		_core.kanban_board_export_not_built()

	def export_board(self):
		"""kanban_board.py:126-130."""
		_core.kanban_board_export_not_built()

	def before_insert(self):
		"""kanban_board.py:132-141."""
		_core.kanban_board_before_insert(self)

	def seed_title_and_image_fields(self):
		"""kanban_board.py:143-150."""
		_core.kanban_board_seed_title_and_image_fields(self)

	def seed_card_fields(self):
		"""kanban_board.py:152-153."""
		_core.kanban_board_seed(self, "card_fields", "default_card_fieldnames")

	def seed_preview_fields(self):
		"""kanban_board.py:155-156."""
		_core.kanban_board_seed(self, "preview_fields", "default_preview_fieldnames")

	def seed_group_by_fields(self):
		"""kanban_board.py:158-160."""
		_core.kanban_board_seed(self, "group_by_fields", "default_group_by_fieldnames")

	def _seed_field_table(self, tablefield: str, fieldnames: list[str]):
		"""kanban_board.py:162-175."""
		_core.kanban_board_seed_field_table(self, tablefield, fieldnames)

	def validate_column_name(self):
		"""kanban_board.py:177-180."""
		_core.kanban_board_validate_column_name(self)


def default_title_field(doctype: str) -> str:
	"""kanban_board.py:186-197."""
	return _core.kanban_default_title_field(doctype)


def default_image_field(doctype: str) -> str | None:
	"""kanban_board.py:200-205."""
	return _core.kanban_default_image_field(doctype)


def default_card_fieldnames(doctype: str) -> list[str]:
	"""kanban_board.py:208-225."""
	return _core.kanban_default_card_fieldnames(doctype)


def default_preview_fieldnames(doctype: str) -> list[str]:
	"""kanban_board.py:228-247."""
	return _core.kanban_default_preview_fieldnames(doctype)


def default_group_by_fieldnames(doctype: str) -> list[str]:
	"""kanban_board.py:250-252."""
	return _core.kanban_default_group_by_fieldnames(doctype)


def get_permission_query_conditions(user):
	"""kanban_board.py:255-262."""
	return _core.perm_builtin_query_conditions(
		"frappe.desk.doctype.kanban_board.kanban_board.get_permission_query_conditions", user
	)


def has_permission(doc, ptype, user):
	"""kanban_board.py:265-272."""
	return _core.perm_builtin_has_permission(
		"frappe.desk.doctype.kanban_board.kanban_board.has_permission", doc, ptype, user
	)


@frappe.whitelist()
def quick_kanban_board(
	doctype: str,
	board_name: str,
	field_name: str,
	project: str | None = None,
):
	"""kanban_board.py:684-721."""
	return _core.kanban_quick_board(doctype, board_name, field_name, project)


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise NotImplementedError(
		f"frappe.desk.doctype.kanban_board.kanban_board.{name} is not implemented in RFrappe yet"
	)
