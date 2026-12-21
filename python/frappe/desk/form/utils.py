"""frappe:frappe/desk/form/utils.py (BOT-03 batch 5b): `add_comment` and `update_comment`, in Rust
(`rust:desk_form`). remove_attach, get_next and the other names are not built."""

from typing import TYPE_CHECKING

import frappe
import frappe.desk.form.load
import frappe.desk.form.meta
from frappe import _core
from frappe.core.doctype.file.utils import extract_images_from_html  # noqa: F401
from frappe.desk.form.document_follow import _follow_document  # noqa: F401

if TYPE_CHECKING:
	from frappe.core.doctype.comment.comment import Comment


@frappe.whitelist(methods=["POST", "PUT"])
def add_comment(
	reference_doctype: str, reference_name: str, content: str, comment_email: str, comment_by: str
) -> "Comment":
	"""utils.py:27-50."""
	return _core.form_add_comment(reference_doctype, reference_name, content, comment_email, comment_by)


@frappe.whitelist()
def update_comment(name: str | int, content: str):
	"""utils.py:53-68."""
	return _core.form_update_comment(name, content)


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise NotImplementedError(f"frappe.desk.form.utils.{name} is not implemented in RFrappe yet")
