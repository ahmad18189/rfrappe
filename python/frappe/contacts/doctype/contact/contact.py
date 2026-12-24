"""frappe:frappe/contacts/doctype/contact/contact.py: the Contact controller and the functions of its
module, in Rust (`rust:contact`, BOT-03 batch 6b1). A Contact's vCard is not built and fails visibly."""

from typing import Any

import frappe
from frappe import _core
from frappe.contacts.address_and_contact import set_link_title  # noqa: F401  (read by `rust:contact`)
from frappe.core.doctype.dynamic_link.dynamic_link import deduplicate_dynamic_links  # noqa: F401
from frappe.model.document import Document
from frappe.model.naming import append_number_if_name_exists  # noqa: F401


class Contact(Document):
	def autoname(self):
		"""contact.py:54-63."""
		_core.contact_autoname(self)

	def validate(self):
		"""contact.py:65-78."""
		_core.contact_validate(self)

	def validate_primary_contact(self) -> None:
		"""contact.py:80-92."""
		_core.contact_validate_primary(self)

	def _lock_linked_documents(self, links: set[tuple[str, str]]) -> None:
		"""contact.py:94-107."""
		_core.contact_lock_linked_documents(links)

	def _get_linked_primary_contacts(self, links: set[tuple[str, str]]) -> list[str]:
		"""contact.py:109-129."""
		return _core.contact_get_linked_primary(self, links)

	def set_user(self):
		"""contact.py:131-133."""
		_core.contact_set_user(self)

	def get_link_for(self, link_doctype):
		"""contact.py:135-141."""
		return _core.contact_get_link_for(self, link_doctype)

	def has_link(self, doctype, name):
		"""contact.py:143-146."""
		return _core.contact_has_link(self, doctype, name)

	def has_common_link(self, doc):
		"""contact.py:148-152."""
		return _core.contact_has_common_link(self, doc) or None

	def add_email(self, email_id, is_primary=0, autosave=False):
		"""contact.py:154-159."""
		row = {"email_id": email_id, "is_primary": is_primary}
		_core.contact_add_row(self, "Contact Email", "email_ids", "email_id", row, autosave)

	def add_phone(self, phone, is_primary_phone=0, is_primary_mobile_no=0, autosave=False):
		"""contact.py:161-173."""
		row = {
			"phone": phone,
			"is_primary_phone": is_primary_phone,
			"is_primary_mobile_no": is_primary_mobile_no,
		}
		_core.contact_add_row(self, "Contact Phone", "phone_nos", "phone", row, autosave)

	def set_primary_email(self):
		"""contact.py:175-194."""
		_core.contact_set_primary_email(self)

	def set_primary(self, fieldname):
		"""contact.py:196-219."""
		_core.contact_set_primary(self, fieldname)

	def _get_full_name(self) -> str:
		"""contact.py:221-222."""
		return get_full_name(self.first_name, self.middle_name, self.last_name, self.company_name)

	def get_vcard(self):
		"""contact.py:224-271."""
		raise NotImplementedError(
			"Contact.get_vcard (frappe:frappe/contacts/doctype/contact/contact.py:232) is not implemented in RFrappe yet"
		)


def get_default_contact(doctype, name):
	"""contact.py:317-339."""
	return _core.contact_get_default(doctype, name)


@frappe.whitelist()
def invite_user(contact: str):
	"""contact.py:343-361."""
	return _core.contact_invite_user(contact)


@frappe.whitelist()
def get_contact_details(contact: str):
	"""contact.py:365-377."""
	return _core.contact_get_details(contact)


def update_contact(doc, method):
	"""contact.py:380-389."""
	_core.contact_update_from_user(doc)


@frappe.whitelist()
@frappe.validate_and_sanitize_search_inputs
def contact_query(
	doctype: str, txt: str, searchfield: str, start: int, page_len: int, filters: dict[str, Any]
):
	"""contact.py:394-430."""
	return _core.contact_query(txt, searchfield, start, page_len, filters)


@frappe.whitelist()
def address_query(links: str):
	"""contact.py:434-466."""
	return _core.contact_address_query(links)


def get_contact_with_phone_number(number):
	"""contact.py:469-477."""
	return _core.contact_with_phone_number(number)


def get_contact_name(email_id: str) -> str | None:
	"""contact.py:480-486."""
	return _core.contact_get_name(email_id)


def get_contacts_linking_to(doctype, docname, fields=None):
	"""contact.py:489-498."""
	return _core.contact_linking_to(doctype, docname, fields)


def get_contacts_linked_from(doctype, docname, fields=None):
	"""contact.py:501-511."""
	return _core.contact_linked_from(doctype, docname, fields)


def get_full_name(
	first: str | None = None,
	middle: str | None = None,
	last: str | None = None,
	company: str | None = None,
) -> str:
	"""contact.py:514-524."""
	return _core.contact_get_full_name(first, middle, last, company)


def get_contact_display_list(doctype: str, name: str) -> list[dict]:
	"""contact.py:527-540."""
	return _core.contact_get_display_list(doctype, name)


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise NotImplementedError(
		f"frappe.contacts.doctype.contact.contact.{name} is not implemented in RFrappe yet"
	)
