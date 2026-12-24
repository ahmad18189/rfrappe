"""frappe:frappe/core/doctype/installed_applications/installed_applications.py: which apps have done their setup
wizard, read from the Single (BOT-03 batch 6b2). `update_versions`, which `bench migrate` calls to write it, the
order of the apps and the rest of the module are not built."""

import frappe
from frappe.model.document import Document


def _not_built(name):
	return NotImplementedError(
		f"frappe.core.doctype.installed_applications.installed_applications.{name} is not implemented in RFrappe yet"
	)


class InstalledApplications(Document):
	def update_versions(self):
		raise _not_built("InstalledApplications.update_versions")

	def get_app_wise_setup_details(self):
		raise _not_built("InstalledApplications.get_app_wise_setup_details")

	def reload_doc_if_required(self):
		raise _not_built("InstalledApplications.reload_doc_if_required")


def _apps():
	return frappe.client_cache.get_doc("Installed Applications").installed_applications


def get_setup_wizard_completed_apps():
	"""installed_applications.py:156-159."""
	return [a.app_name for a in _apps() if a.has_setup_wizard and a.is_setup_complete]


def get_setup_wizard_not_required_apps():
	"""installed_applications.py:162-165."""
	return [a.app_name for a in _apps() if not a.has_setup_wizard]


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise _not_built(name)
