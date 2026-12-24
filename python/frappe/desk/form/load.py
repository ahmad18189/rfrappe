"""frappe:frappe/desk/form/load.py: what the desk reads to open a form. The logic is Rust's
(`rust:desk_load`, BOT-03 batch 5c); this module keeps stock's names and annotations, and Rust
calls back into them by name. What it does with cached documents is decision 0007, A."""

from urllib.parse import quote  # noqa: F401

import frappe
import frappe.desk.form.meta
import frappe.utils
from frappe import _core
from frappe.core.doctype.comment.comment import get_document_comments  # noqa: F401
from frappe.desk.form.document_follow import is_document_followed  # noqa: F401
from frappe.desk.link_title import send_link_titles  # noqa: F401
from frappe.model.document import Document
from frappe.model.utils.user_settings import get_user_settings  # noqa: F401
from frappe.permissions import check_doctype_permission, get_doc_permissions, has_permission  # noqa: F401
from frappe.utils.data import cstr  # noqa: F401


@frappe.whitelist()
def getdoc(doctype: str, name: str | int):
	"""load.py:23-59."""
	return _core.load_getdoc(doctype, name)


@frappe.whitelist()
def getdoctype(doctype: str, with_parent: int | bool = False):
	"""load.py:62-79."""
	return _core.load_getdoctype(doctype, with_parent)


def get_meta_bundle(doctype):
	"""load.py:82-90."""
	return _core.load_get_meta_bundle(doctype)


@frappe.whitelist()
def get_docinfo(
	doc: Document | dict | str | None = None,
	doctype: str | None = None,
	name: str | int | None = None,
):
	"""load.py:93-138."""
	return _core.load_get_docinfo(doc, doctype, name)


def add_comments(doc, docinfo):
	"""load.py:141-175."""
	return _core.load_add_comments(doc, docinfo)


def get_milestones(doctype, name, start=0, limit=20):
	"""load.py:178-188."""
	return _core.load_get_milestones(doctype, name, start, limit)


def get_attachments(dt, dn):
	"""load.py:191-205."""
	return _core.load_get_attachments(dt, dn)


@frappe.whitelist()
def get_filtered_attachments(dt: str, dn: str | int, filters: str):
	"""load.py:208-240."""
	return _core.load_get_filtered_attachments(dt, dn, filters)


def get_versions(doc: "Document") -> list[dict]:
	"""load.py:243-252."""
	return _core.load_get_versions(doc)


@frappe.whitelist()
def get_communications(doctype: str, name: str | int, start: str | int = 0, limit: str | int = 20):
	"""load.py:255-261."""
	return _core.load_get_communications(doctype, name, start, limit)


def get_comments(doctype: str, name: str, comment_type: str | list[str] = "Comment") -> list[frappe._dict]:
	"""load.py:264-292."""
	return _core.load_get_comments(doctype, name, comment_type)


def _get_communications(doctype, name, start=0, limit=20):
	"""load.py:295-307."""
	return _core.load_private_get_communications(doctype, name, start, limit)


def get_communication_data(
	doctype, name, start=0, limit=20, after=None, fields=None, group_by=None, as_dict=True
):
	"""load.py:310-397."""
	return _core.load_get_communication_data(doctype, name, start, limit, after, fields, group_by, as_dict)


def get_assignments(dt, dn):
	"""load.py:400-410."""
	return _core.load_get_assignments(dt, dn)


def run_onload(doc):
	"""load.py:413-415."""
	return _core.load_run_onload(doc)


def get_view_logs(doc: "Document") -> list[dict]:
	"""load.py:418-431."""
	return _core.load_get_view_logs(doc)


def get_tags(doctype: str, name: str) -> str:
	"""load.py:434-447."""
	return _core.load_get_tags(doctype, name)


def get_document_email(doctype, name):
	"""load.py:450-458."""
	return _core.load_get_document_email(doctype, name)


def get_additional_timeline_content(doctype, docname):
	"""load.py:461-470."""
	return _core.load_get_additional_timeline_content(doctype, docname)


def set_link_titles(doc):
	"""load.py:473-478."""
	return _core.load_set_link_titles(doc)


def get_title_values_for_link_and_dynamic_link_fields(doc, link_fields=None):
	"""load.py:481-501."""
	return _core.load_get_title_values_for_links(doc, link_fields)


def get_title_values_for_table_and_multiselect_fields(doc, table_fields=None):
	"""load.py:504-518."""
	return _core.load_get_title_values_for_tables(doc, table_fields)


def update_user_info(docinfo, doc=None):
	"""load.py:521-541."""
	return _core.load_update_user_info(docinfo, doc)


@frappe.whitelist()
def get_user_info_for_viewers(users: str | list[str]):
	"""load.py:544-550."""
	return _core.load_get_user_info_for_viewers(users)


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise NotImplementedError(f"frappe.desk.form.load.{name} is not implemented in RFrappe yet")
