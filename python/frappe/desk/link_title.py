"""frappe:frappe/desk/link_title.py: `show_title_field_in_link` titles for sets of link values
(`rust:desk_load`, BOT-03 batch 5c)."""

import frappe  # noqa: F401
from frappe import _core
from frappe.model import get_permitted_fields  # noqa: F401
from frappe.utils import create_batch  # noqa: F401

TITLE_BATCH_SIZE = 500


def get_link_title_field(doctype: str) -> str | None:
	"""link_title.py:13-25."""
	return _core.link_title_get_link_title_field(doctype)


def get_link_titles(
	doctype: str, title_field: str, names: set[str], *, ignore_user_permissions: bool = False
) -> dict[str, str]:
	"""link_title.py:28-42."""
	return _core.link_title_get_link_titles(doctype, title_field, names, ignore_user_permissions)


def send_link_titles(link_titles: dict[str, str]):
	"""link_title.py:45-50."""
	return _core.link_title_send_link_titles(link_titles)


def get_report_link_titles(columns, rows) -> dict[str, str]:
	"""link_title.py:53-65."""
	return _core.link_title_get_report_link_titles(columns, rows)


def get_link_names_by_doctype(columns, rows) -> dict[tuple[str, bool], set]:
	"""link_title.py:68-90."""
	return _core.link_title_get_link_names_by_doctype(columns, rows)
