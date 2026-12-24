"""BOT-03 batch 6b1: what is not built raises, and what the comparison with stock
(tools/contacts6b1_corpus.py) cannot show. None of it is a comparison against the reference (SRS QA-04)."""

import importlib
from pathlib import Path

import pytest

import frappe
from frappe import _core

CONTACT = "frappe.contacts.doctype.contact.contact"
ADDRESS = "frappe.contacts.doctype.address.address"
GOOGLE = "frappe.integrations.doctype.google_contacts.google_contacts"


def test_bot03_6b1_every_method_of_stocks_controllers_is_there():
	"""crates/frappe-py/src/stock_attributes.txt lists the methods of stock's classes (tools/stock-attributes)."""
	path = Path(__file__).resolve().parents[2] / "crates" / "frappe-py" / "src" / "stock_attributes.txt"
	stock = dict(line.split("\t", 1) for line in path.read_text().splitlines() if "\t" in line)
	for module in (
		CONTACT,
		ADDRESS,
		"frappe.contacts.doctype.contact_email.contact_email",
		"frappe.contacts.doctype.contact_phone.contact_phone",
		"frappe.core.doctype.dynamic_link.dynamic_link",
		"frappe.core.doctype.role_profile.role_profile",
		"frappe.core.doctype.user_session_display.user_session_display",
	):
		(dotted,) = [k for k in stock if k.startswith(module + ".")]
		controller = getattr(importlib.import_module(module), dotted.rpartition(".")[2])
		missing = [m for m in stock[dotted].split("\t")[1].split() if not hasattr(controller, m)]
		assert not missing, dotted


@pytest.mark.parametrize(
	("module", "name"),
	[
		(CONTACT, "no_such_name"),
		(GOOGLE, "sync_contacts_from_google_contacts"),
		(GOOGLE, "authorize_access"),
	],
)
def test_bot03_6b1_a_name_a_module_does_not_have_raises(module, name):
	with pytest.raises(NotImplementedError, match=name):
		getattr(importlib.import_module(module), name)


def test_bot03_6b1_the_card_of_a_contact_raises():
	from frappe.contacts.doctype.contact.contact import Contact

	with pytest.raises(NotImplementedError, match="get_vcard"):
		Contact.get_vcard(object.__new__(Contact))


class _Asked:
	"""A Contact that asks for Google, as far as the two hooks read it."""

	google_contacts = "an account"
	pulled_from_google_contacts = 0
	sync_with_google_contacts = 1
	creation, modified = 1, 2


def test_bot03_6b1_a_contact_for_google_raises_and_another_does_not(monkeypatch):
	module = importlib.import_module(GOOGLE)
	known = [True]

	class DB:
		def exists(self, doctype, filters):
			assert (doctype, filters) == ("Google Contacts", {"name": "an account"})
			return known[0]

	monkeypatch.setattr(frappe.local, "db", DB(), raising=False)
	for hook in (module.insert_contacts_to_google_contacts, module.update_contacts_to_google_contacts):
		with pytest.raises(NotImplementedError, match="Google Contacts"):
			hook(_Asked())
	known[0] = False
	for hook in (module.insert_contacts_to_google_contacts, module.update_contacts_to_google_contacts):
		assert hook(_Asked()) is None


def test_bot03_6b1_the_messages_of_a_save_are_translated_before_they_are_filled(monkeypatch):
	"""The order matters: a translation has the numbered fields of the source text."""
	seen = []

	def translate(msg, lang=None, context=None):
		seen.append((msg, context))
		return msg

	monkeypatch.setattr(frappe, "_", translate)
	assert hasattr(_core, "contact_set_primary")
	from frappe.contacts.doctype.contact.contact import Contact

	class Row(frappe._dict):
		pass

	contact = object.__new__(Contact)
	contact.phone_nos = [Row(phone="1", is_primary_phone=1), Row(phone="2", is_primary_phone=1)]
	with pytest.raises(Exception):
		contact.set_primary("phone")
	assert ("Only one {0} can be set as primary.", None) in seen


class _User(frappe._dict):
	"""A User, as far as the check before a save reads it; anything else it is asked for fails the test."""

	def __setattr__(self, key, value):
		raise AssertionError(f"{key} was set before the refusal")


@pytest.mark.parametrize(
	("values", "missing"),
	[
		({"new_password": "x"}, "new password"),
		({"new_password": "", "enabled": 0, "name": "me@example.com"}, "disables himself"),
	],
)
def test_bot03_6b1_what_a_user_save_does_not_do_is_refused_first(monkeypatch, values, missing):
	"""Before the document is changed and before anything is written: what an app leaves uncommitted stays right."""
	monkeypatch.setattr(frappe.local, "login_manager", object(), raising=False)
	monkeypatch.setattr(frappe.local, "session", frappe._dict(user="me@example.com"), raising=False)
	with pytest.raises(NotImplementedError, match=missing):
		_core.user_validate(_User(values))


@pytest.mark.parametrize("in_job", [True, False])
@pytest.mark.parametrize("error", [NotImplementedError, frappe.ValidationError])
def test_bot03_6b1_a_role_goes_also_when_a_user_cannot_be_saved(monkeypatch, in_job, error):
	"""In the job of a changed Role Profile the profile is stored already. A user whose save needs a part that is
	not built must not keep a role his profiles no longer give; every other error ends the job as in stock."""
	users, did = ["a@example.com", "b@example.com", "Administrator"], []
	rows = {"User Role Profile": {"a@example.com": ["One"], "b@example.com": ["One", "Two"]}, "Has Role": {"One": ["Sales User"], "Two": []}}

	class DB:
		def rollback(self):
			did.append("rollback")

		def commit(self):
			did.append("commit")

		def delete(self, doctype, filters):
			did.append((doctype, filters))

	class User:
		def __init__(self, name):
			self.name = name

		def save(self):
			if self.name == "b@example.com":
				raise error("a part of the save")

	def get_all(doctype, filters, pluck):
		if doctype == "User Role Profile" and pluck == "parent":
			assert filters == {"role_profile": "One"}
			return users
		if doctype == "User Role Profile":
			assert (pluck, filters["parenttype"]) == ("role_profile", "User")
			return rows[doctype][filters["parent"]]
		assert (doctype, pluck, filters["parenttype"], filters["parent"][0]) == ("Has Role", "role", "Role Profile", "in")
		return [r for p in filters["parent"][1] for r in rows[doctype][p]]

	monkeypatch.setattr(frappe.local, "db", DB(), raising=False)
	monkeypatch.setattr(frappe.local, "job", frappe._dict(method="execute_action") if in_job else None, raising=False)
	monkeypatch.setattr(frappe, "get_all", get_all)
	monkeypatch.setattr(frappe, "get_doc", lambda doctype, name: User(name))
	monkeypatch.setattr(frappe, "clear_cache", lambda user=None: did.append(user))
	with pytest.raises(error, match="a part of the save"):
		_core.role_profile_update_all_users(frappe._dict(name="One"))
	lost = lambda user: ("Has Role", {"parent": user, "parenttype": "User", "role": ("not in", ["Sales User"])})
	assert did == (["rollback", lost("a@example.com"), lost("b@example.com"), "commit", *users] if in_job and error is NotImplementedError else [])


def test_bot03_6b1_the_dialog_of_session_defaults_raises():
	module = importlib.import_module("frappe.core.doctype.session_default_settings.session_default_settings")
	for name in ("get_session_default_values", "set_session_default_values"):
		with pytest.raises(NotImplementedError, match=name):
			getattr(module, name)


class _File:
	def __init__(self, error):
		self.error = error

	def insert(self, ignore_permissions=False):
		frappe.local.message_log.append("of the File")
		raise self.error


def test_bot03_6b1_what_the_file_of_a_save_needs_and_is_not_built_raises(monkeypatch):
	"""attach_files_to_document writes an Error Log for a File that cannot be made, so that the save goes on
	(frappe:frappe/core/doctype/file/utils.py:399-406). What RFrappe has not built is not one of those."""
	from frappe.core.doctype.file.utils import attach_files_to_document

	class DB:
		def exists(self, doctype, filters):
			return None

	class Meta:
		def get(self, key, filters):
			assert (key, list(filters)) == ("fields", ["fieldtype"])
			return [frappe._dict(fieldname="image")]

	class Doc(frappe._dict):
		meta = Meta()

		def has_value_changed(self, fieldname):
			return True

	for name, value in (("db", DB()), ("message_log", []), ("session", frappe._dict(user="Administrator"))):
		monkeypatch.setattr(frappe.local, name, value, raising=False)
	monkeypatch.setattr(frappe, "get_doc", lambda **kwargs: _File(NotImplementedError("a File of this kind")))
	doc = Doc(doctype="Contact", name="b6", image="/files/b6.png")
	with pytest.raises(NotImplementedError, match="a File of this kind"):
		attach_files_to_document(doc, "on_update")
	assert frappe.local.message_log == ["of the File"]
