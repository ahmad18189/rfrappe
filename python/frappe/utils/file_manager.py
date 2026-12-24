"""`frappe.utils.file_manager` (frappe:frappe/utils/file_manager.py), in Rust (`rust:files`, BOT-03
batch 1c).

Reading, `save_file` and `remove_file` are complete, except for the contents the File controller refuses
(frappe.core.doctype.file.file). The old upload functions and `add_attachments` are not built.
"""

import copy  # noqa: F401
import mimetypes  # noqa: F401

import frappe
from frappe import _core
from frappe.utils import call_hook_method, cint, cstr, encode, get_files_path, get_hook_method  # noqa: F401


class MaxFileSizeReachedError(frappe.ValidationError):
	pass


def safe_b64decode(binary: bytes) -> bytes:
	"""file_manager.py:22-33."""
	return _core.file_safe_b64decode(binary)


def get_file_url(file_data_name):
	"""file_manager.py:36-38."""
	return _core.file_get_file_url(file_data_name)


def save_file(fname, content, dt, dn, folder=None, decode=False, is_private=0, df=None):
	"""file_manager.py:147-188 (`rust:file_doc`)."""
	return _core.file_manager_save_file(fname, content, dt, dn, folder, decode, is_private, df)


def get_file_data_from_hash(content_hash, is_private=0):
	"""file_manager.py:191-197."""
	return _core.file_get_file_data_from_hash(content_hash, is_private)


def save_file_on_filesystem(fname, content, content_type=None, is_private=0):
	"""file_manager.py:200-208."""
	return _core.file_save_file_on_filesystem(fname, content, is_private)


def get_max_file_size():
	"""file_manager.py:211-214."""
	from frappe.core.api.file import get_max_file_size

	return get_max_file_size()


def check_max_file_size(content):
	"""file_manager.py:217-227."""
	return _core.file_check_max_file_size(content)


def write_file(content, fname, is_private=0):
	"""file_manager.py:230-247."""
	return _core.file_write_file(content, fname, is_private)


def remove_all(dt, dn, from_delete=False, delete_permanently=False):
	"""file_manager.py:250-268."""
	_core.file_remove_all(dt, dn, from_delete, delete_permanently)


def remove_file(
	fid=None,
	attached_to_doctype=None,
	attached_to_name=None,
	from_delete=False,
	delete_permanently=False,
):
	"""file_manager.py:271-296."""
	return _core.file_remove_file(fid, attached_to_doctype, attached_to_name, from_delete, delete_permanently)


def delete_file_data_content(doc, only_thumbnail=False):
	"""file_manager.py:299-301."""
	_core.file_delete_file_data_content(doc, only_thumbnail)


def delete_file_from_filesystem(doc, only_thumbnail=False):
	"""file_manager.py:304-310."""
	_core.file_delete_file_from_filesystem(doc, only_thumbnail)


def delete_file(path):
	"""file_manager.py:313-330."""
	_core.file_delete_file(path)


def get_file(fname):
	"""`[file_name, content]` of a file of the site (file_manager.py:333-347)."""
	return _core.file_get_file(fname)


def get_file_path(file_name):
	"""file_manager.py:350-389."""
	return _core.file_get_file_path(file_name)


def get_content_hash(content):
	"""file_manager.py:392-395."""
	return _core.file_get_content_hash(content)


def get_file_name(fname, optional_suffix):
	"""file_manager.py:398-410."""
	return _core.file_get_file_name(fname, optional_suffix)


def is_safe_path(path: str) -> bool:
	"""file_manager.py:440-449."""
	return _core.file_is_safe_path(path)


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise NotImplementedError(f"frappe.utils.file_manager.{name} is not implemented in RFrappe yet")
