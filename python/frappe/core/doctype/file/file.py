"""frappe:frappe/core/doctype/file/file.py: the File controller as far as loading a File, who may
read it, and reading its content from the disk, in Rust (`rust:xlsx`, BOT-03 batch 1b, and `rust:files`,
batch 1c). Every other method, so every save, rename and delete of a File, is not built and fails
visibly; so does the rest of the module."""

import os

import frappe
from frappe import _core
from frappe.core.doctype.file.utils import decode_file_content  # noqa: F401
from frappe.model.document import Document
from frappe.utils import get_files_path, get_url  # noqa: F401
from frappe.utils.file_manager import is_safe_path  # noqa: F401

exclude_from_linked_with = True

URL_PREFIXES = ("http://", "https://", "/api/method/")
FILE_ENCODING_OPTIONS = ("utf-8-sig", "utf-8", "windows-1250", "windows-1252")
# OLE2 Compound File Binary signature, used by legacy .xls/.doc/.ppt files
OLE_FILE_SIGNATURE = b"\xd0\xcf\x11\xe0\xa1\xb1\x1a\xe1"

_NOT_BUILT_METHODS = (
	"autoname",
	"before_insert",
	"after_insert",
	"create_attachment_copy",
	"before_validate",
	"validate",
	"validate_attachment_change",
	"validate_attachment_references",
	"enforce_public_file_restrictions",
	"normalize_file_url",
	"get_site_url_prefix",
	"validate_private_file_access",
	"after_rename",
	"on_trash",
	"on_rollback",
	"get_name_based_on_parent_folder",
	"get_successors",
	"handle_is_private_changed",
	"fetch_attached_to_field",
	"validate_attachment_limit",
	"validate_remote_file",
	"set_folder_name",
	"set_file_type",
	"validate_file_on_disk",
	"validate_file_extension",
	"check_content",
	"validate_duplicate_entry",
	"set_file_name",
	"generate_content_hash",
	"make_thumbnail",
	"validate_empty_folder",
	"validate_protected_file",
	"_delete_file_on_disk",
	"unzip",
	"write_file",
	"save_file",
	"save_file_on_filesystem",
	"check_max_file_size",
	"delete_file_data_content",
	"delete_file_from_filesystem",
	"get_extension",
	"create_attachment_record",
	"add_comment_in_reference_doc",
	"set_is_private",
	"validate_file_url_matches_record",
	"optimize_file",
	"zip_files",
)


def _not_built(name):
	def method(self, *args, **kwargs):
		raise NotImplementedError(f"File.{name} (frappe:frappe/core/doctype/file/file.py) is not implemented in RFrappe yet")

	method.__name__ = name
	return method


class File(Document):
	no_feed_on_delete = True

	def __init__(self, *args, **kwargs):
		"""file.py:80-86."""
		super().__init__(*args, **kwargs)
		self.content = self.get("content") or b""
		self.decode = self.get("decode", False)

	@property
	def is_remote_file(self):
		"""file.py:88-92."""
		return _core.file_is_remote_file(self)

	def validate_file_path(self):
		"""file.py:369-382."""
		_core.file_validate_file_path(self)

	def validate_file_url(self):
		"""file.py:384-393."""
		_core.file_validate_file_url(self)

	def exists_on_disk(self):
		"""file.py:801-802."""
		return os.path.exists(self.get_full_path())

	def get_content(self, encodings=None) -> bytes | str:
		"""file.py:804-840."""
		return _core.file_get_content(self, encodings)

	def get_full_path(self):
		"""file.py:842-875."""
		return _core.file_get_full_path(self)

	def is_downloadable(self):
		"""file.py:1017-1018."""
		return has_permission(self, "read")

	@property
	def unique_url(self):
		raise NotImplementedError("File.unique_url (frappe:frappe/core/doctype/file/file.py) is not implemented in RFrappe yet")


for _name in _NOT_BUILT_METHODS:
	setattr(File, _name, _not_built(_name))
del _name


def has_permission(doc, ptype=None, user=None, debug=False):
	"""file.py:1129-1166."""
	return _core.file_has_permission(doc, ptype, user, debug)


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise NotImplementedError(f"frappe.core.doctype.file.file.{name} is not implemented in RFrappe yet")
