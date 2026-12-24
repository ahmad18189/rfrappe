"""frappe:frappe/contacts/doctype/address_template/address_template.py: the controller, in Rust
(`rust:setup_records`, BOT-03 batch 5e). A template with a text is checked by `frappe.utils.jinja` and
fails visibly until that is built."""

import frappe
from frappe import _core
from frappe.model.document import Document


class AddressTemplate(Document):
	def validate(self):
		"""address_template.py:26-35."""
		_core.address_template_validate(self)

	def on_update(self):
		"""address_template.py:37-39."""
		_core.address_template_on_update(self)

	def on_trash(self):
		"""address_template.py:41-43."""
		_core.address_template_on_trash(self)

	def _get_previous_default(self) -> str | None:
		"""address_template.py:45-46."""
		return _core.address_template_get_previous_default(self)


@frappe.whitelist()
def get_default_address_template() -> str:
	"""address_template.py:49-54: stock's file, beside this one."""
	from pathlib import Path

	return (Path(__file__).parent / "address_template.jinja").read_text()
