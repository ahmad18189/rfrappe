"""frappe:frappe/contacts/address_and_contact.py: the addresses and contacts of a party, and who may read
them, in Rust (`rust:address`, BOT-03 batch 6b1)."""

from typing import Any

import frappe
from frappe import _core


def load_address_and_contact(doc, key=None) -> None:
	"""address_and_contact.py:10-16."""
	_core.address_load_with_contact(doc)


@frappe.whitelist()
def remove_link(doctype: str, name: str, link_doctype: str, link_name: str) -> None:
	"""address_and_contact.py:20-37."""
	_core.address_remove_link(doctype, name, link_doctype, link_name)


def clear_stale_primary_link(doctype: str, name: str, link_doctype: str, link_name: str) -> None:
	"""address_and_contact.py:40-59."""
	_core.address_clear_stale_primary(doctype, name, link_doctype, link_name)


def get_primary_link_fields(meta, doctype: str) -> list:
	"""address_and_contact.py:62-68."""
	return _core.address_get_primary_link_fields(meta, doctype)


def has_permission(doc, ptype, user):
	"""address_and_contact.py:71-89, a hook of Contact and Address."""
	return _core.address_has_permission(doc, ptype)


def get_permission_query_conditions_for_contact(user):
	"""address_and_contact.py:92-93."""
	return get_permission_query_conditions("Contact")


def get_permission_query_conditions_for_address(user):
	"""address_and_contact.py:96-97."""
	return get_permission_query_conditions("Address")


def get_permission_query_conditions(doctype):
	"""address_and_contact.py:100-120, as the engine of the permissions has it (`rust:permissions`)."""
	if doctype not in ("Contact", "Address"):
		raise NotImplementedError(
			f"get_permission_query_conditions of {doctype} (frappe:frappe/contacts/address_and_contact.py:104) is not implemented in RFrappe yet"
		)
	return _core.perm_builtin_query_conditions(
		f"frappe.contacts.address_and_contact.get_permission_query_conditions_for_{doctype.lower()}"
	)


def get_permitted_and_not_permitted_links(doctype):
	"""address_and_contact.py:123-139."""
	return _core.address_get_permitted_links(doctype)


def delete_contact_and_address(doctype: str, docname: str) -> None:
	"""address_and_contact.py:142-161."""
	_core.address_delete_with_contact(doctype, docname)


@frappe.whitelist()
@frappe.validate_and_sanitize_search_inputs
def filter_dynamic_link_doctypes(
	doctype: str, txt: str, searchfield: str, start: int, page_len: int, filters: dict[str, Any]
) -> list[list[str]]:
	"""address_and_contact.py:166-194."""
	return _core.address_filter_link_doctypes(txt, filters)


def set_link_title(doc):
	"""address_and_contact.py:197-204."""
	_core.address_set_link_title(doc)
