"""frappe:frappe/contacts/doctype/address/address.py: the Address controller and the functions of its
module, in Rust (`rust:address`, BOT-03 batch 6b1). The list of addresses on a website page needs
`frappe.www.list`, which is not built, and fails visibly."""

from typing import Any

import frappe
from frappe import _, _core
from frappe.contacts.address_and_contact import set_link_title  # noqa: F401  (read by `rust:address`)
from frappe.core.doctype.dynamic_link.dynamic_link import deduplicate_dynamic_links  # noqa: F401
from frappe.model.document import Document
from frappe.model.naming import make_autoname  # noqa: F401


class Address(Document):
	def __setup__(self):
		self.flags.linked = False

	def autoname(self):
		"""address.py:61-73."""
		_core.address_autoname(self)

	def validate(self):
		"""address.py:75-79."""
		_core.address_validate(self)

	def link_address(self):
		"""address.py:81-91."""
		return _core.address_link_to_owner(self)

	def validate_preferred_address(self):
		"""address.py:93-102."""
		_core.address_validate_preferred(self)

	def get_display(self):
		"""address.py:104-105."""
		return get_address_display(self.as_dict())

	def has_link(self, doctype, name):
		"""address.py:107-110."""
		return _core.contact_has_link(self, doctype, name)

	def has_common_link(self, doc):
		"""address.py:112-118."""
		return _core.contact_has_common_link(self, doc)


def get_preferred_address(doctype, name, preferred_key="is_primary_address"):
	"""address.py:121-140."""
	return _core.address_get_preferred(doctype, name, preferred_key)


@frappe.whitelist()
def get_default_address(doctype: str, name: str | None, sort_key: str = "is_primary_address") -> str | None:
	"""address.py:144-161."""
	return _core.address_get_default(doctype, name, sort_key)


@frappe.whitelist()
def get_address_display(address_dict: dict | str | None) -> str | None:
	"""address.py:165-166."""
	return render_address(address_dict)


def render_address(address: dict | str | None, check_permissions=True, address_template=None) -> str | None:
	"""address.py:169-184."""
	return _core.address_render(address, check_permissions, address_template)


def get_territory_from_address(address):
	"""address.py:187-202."""
	return _core.address_get_territory(address)


def get_list_context(context=None):
	"""address.py:205-216."""
	context = context or frappe._dict()
	context.update(
		{
			"title": _("Addresses"),
			"get_list": get_address_list,
			"list_template": "templates/includes/list/list.html",
			"row_template": "templates/includes/address_row.html",
			"no_breadcrumbs": True,
		}
	)
	return context


def get_address_list(doctype, txt, filters, limit_start, limit_page_length=20, order_by=None):
	"""address.py:219-238."""
	return _core.address_get_list(doctype, txt, filters, limit_start, limit_page_length)


def has_website_permission(doc, ptype, user, verbose=False):
	"""address.py:241-249."""
	return _core.address_has_website_permission(doc)


def get_address_templates(address):
	"""address.py:252-260."""
	return _core.address_get_templates(address)


def get_default_address_template():
	"""address.py:263-273."""
	return _core.address_get_default_template()


def get_address_template_map(addresses):
	"""address.py:276-297."""
	return _core.address_get_template_map(addresses)


def get_company_address(company):
	"""address.py:300-307."""
	return _core.address_of_company(company)


@frappe.whitelist()
@frappe.validate_and_sanitize_search_inputs
def address_query(
	doctype: str, txt: str, searchfield: str, start: int, page_len: int, filters: dict[str, Any]
):
	"""address.py:312-333."""
	return _core.address_query(txt, searchfield, start, page_len, filters)


def get_condensed_address(doc, no_title=False):
	"""address.py:336-348."""
	return _core.address_get_condensed(doc, no_title)


def update_preferred_address(address, field):
	"""address.py:351-352."""
	_core.address_update_preferred(address, field)


def get_address_display_list(doctype: str, name: str) -> list[dict]:
	"""address.py:355-372."""
	return _core.address_get_display_list(doctype, name)
