"""frappe:frappe/email/doctype/email_template/email_template.py: what inserting and saving a template
runs, in Rust (`rust:setup_records`, BOT-03 batch 5e). The check of its texts is `frappe.utils.jinja`'s
and fails visibly until that is built, as do rendering a template and the module's functions."""

from frappe import _core
from frappe.model.document import Document


def _not_built(name):
	return NotImplementedError(
		f"frappe.email.doctype.email_template.email_template.{name} is not implemented in RFrappe yet"
	)


class EmailTemplate(Document):
	@property
	def response_(self):
		"""email_template.py:29-31."""
		return self.response_html if self.use_html else self.response

	def validate(self):
		"""email_template.py:33-35."""
		_core.email_template_validate(self)

	def get_formatted_subject(self, doc):
		raise _not_built("EmailTemplate.get_formatted_subject")

	def get_formatted_response(self, doc):
		raise _not_built("EmailTemplate.get_formatted_response")

	def get_formatted_email(self, doc, sender=None):
		raise _not_built("EmailTemplate.get_formatted_email")

	def inject_email_account(self, doc, sender=None):
		raise _not_built("EmailTemplate.inject_email_account")


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise _not_built(name)
