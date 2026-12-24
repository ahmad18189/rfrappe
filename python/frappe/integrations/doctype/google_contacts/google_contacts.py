"""frappe:frappe/integrations/doctype/google_contacts/google_contacts.py: the two hooks that every save of
a Contact runs, as far as the Contacts that are not sent to Google; the check is Rust's (`rust:contact`,
BOT-03 batch 6b1). Google itself, and the rest of the module, is not built and fails visibly."""

from frappe import _core


def insert_contacts_to_google_contacts(doc, method=None):
	"""google_contacts.py:213-251."""
	_core.contact_push_to_google(doc, insert=True)


def update_contacts_to_google_contacts(doc, method=None):
	"""google_contacts.py:254-315."""
	_core.contact_push_to_google(doc, insert=False)


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise NotImplementedError(
		f"frappe.integrations.doctype.google_contacts.google_contacts.{name} is not implemented in RFrappe yet"
	)
