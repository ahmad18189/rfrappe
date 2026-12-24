"""frappe:frappe/desk/page/setup_wizard/setup_wizard.py: what the apps' setup calls of it, in Rust
(`rust:setup_wizard`, BOT-03 batch 5e). The wizard itself (`setup_complete` and its stages) is not built
and fails visibly."""

from typing import Any

import frappe
from frappe import _core
from frappe.permissions import AUTOMATIC_ROLES  # noqa: F401  (read by `rust:setup_wizard`)


def add_all_roles_to(name):
	"""setup_wizard.py:538-541."""
	_core.setup_add_all_roles_to(name)


def _get_default_roles() -> set[str]:
	"""setup_wizard.py:544-552."""
	return _core.setup_get_default_roles()


def make_records(records, debug=False):
	"""setup_wizard.py:692-730. The `try` is here, so that the traceback is still there for what handles the
	error."""
	if debug:
		print("make_records: in DEBUG mode")
	for record in records:
		doc = _core.setup_new_record(record)
		if doc is None:
			continue
		try:
			_core.setup_insert_record(doc)
		except NotImplementedError:
			# a part RFrappe has not built, which stock's `except` would print and pass over
			raise
		except Exception as e:
			_core.setup_insert_failed(record, e)


def show_document_insert_error():
	"""setup_wizard.py:733-736."""
	_core.setup_show_document_insert_error()


@frappe.whitelist()
def setup_complete(args: str | dict[str, Any]):
	"""setup_wizard.py:77-94: the wizard. Its name and signature are here for what imports it."""
	raise NotImplementedError(
		"frappe.desk.page.setup_wizard.setup_wizard.setup_complete is not implemented in RFrappe yet"
	)


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise NotImplementedError(
		f"frappe.desk.page.setup_wizard.setup_wizard.{name} is not implemented in RFrappe yet"
	)
