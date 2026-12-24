"""frappe:frappe/core/doctype/file/exceptions.py."""

import frappe
from frappe.exceptions import *  # noqa: F403


class MaxFileSizeReachedError(frappe.ValidationError):
	pass


class FolderNotEmpty(frappe.ValidationError):
	pass


class FileTypeNotAllowed(frappe.ValidationError):
	pass
