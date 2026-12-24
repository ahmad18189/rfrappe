"""frappe:frappe/core/doctype/file/file.py: the File controller as far as a File is loaded, who may read
it and its content (`rust:xlsx`, BOT-03 batch 1b, and `rust:files`, batch 1c), inserted, saved without
a move and deleted (`rust:file_doc`, batch 5d). Thumbnails, zip files, optimising, copying, renaming and
the rest of the module are not built and fail visibly."""

import mimetypes  # noqa: F401
import os
import posixpath  # noqa: F401
import re  # noqa: F401
import shutil  # noqa: F401
from urllib.parse import quote, unquote  # noqa: F401

import frappe
from frappe import _, _core  # noqa: F401
from frappe.database.schema import SPECIAL_CHAR_PATTERN  # noqa: F401
from frappe.exceptions import DoesNotExistError  # noqa: F401
from frappe.model.document import Document
from frappe.utils import (  # noqa: F401
	call_hook_method,
	cint,
	cstr,
	get_files_path,
	get_hook_method,
	get_table_name,
	get_url,
)
from frappe.utils.file_manager import is_safe_path  # noqa: F401
from frappe.utils.html_utils import escape_html  # noqa: F401

from .exceptions import (  # noqa: F401
	AttachmentLimitReached,
	FileTypeNotAllowed,
	FolderNotEmpty,
	MaxFileSizeReachedError,
)
from .utils import *  # noqa: F403

exclude_from_linked_with = True

URL_PREFIXES = ("http://", "https://", "/api/method/")
FILE_ENCODING_OPTIONS = ("utf-8-sig", "utf-8", "windows-1250", "windows-1252")
# OLE2 Compound File Binary signature, used by legacy .xls/.doc/.ppt files
OLE_FILE_SIGNATURE = b"\xd0\xcf\x11\xe0\xa1\xb1\x1a\xe1"

_NOT_BUILT_METHODS = (
	"create_attachment_copy",
	"after_rename",
	"get_successors",
	"fetch_attached_to_field",
	"make_thumbnail",
	"unzip",
	"get_extension",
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
		"""file.py:89-92."""
		return _core.file_is_remote_file(self)

	def autoname(self):
		"""file.py:94-103."""
		_core.file_doc_autoname(self)

	def before_insert(self):
		"""file.py:105-146: the content is on the disk after this."""
		_core.file_doc_before_insert(self)

	def after_insert(self):
		"""file.py:148-150."""
		_core.file_doc_after_insert(self)

	def before_validate(self):
		"""file.py:175-177."""
		self.validate_attachment_change()

	def validate(self):
		"""file.py:179-205."""
		_core.file_doc_validate(self)

	def validate_attachment_change(self):
		"""file.py:207-221."""
		_core.file_doc_validate_attachment_change(self)

	def validate_attachment_references(self):
		"""file.py:223-241."""
		_core.file_doc_validate_attachment_references(self)

	def enforce_public_file_restrictions(self):
		"""file.py:243-250."""
		_core.file_doc_enforce_public_file_restrictions(self)

	def normalize_file_url(self):
		"""file.py:252-278."""
		_core.file_doc_normalize_file_url(self)

	def get_site_url_prefix(self) -> str:
		"""file.py:280-283."""
		return _core.file_doc_get_site_url_prefix(self)

	def validate_private_file_access(self):
		"""file.py:285-313."""
		_core.file_doc_validate_private_file_access(self)

	def on_trash(self):
		"""file.py:319-326."""
		_core.file_doc_on_trash(self)

	def on_rollback(self):
		"""file.py:328-360."""
		_core.file_doc_on_rollback(self)

	def get_name_based_on_parent_folder(self) -> str | None:
		"""file.py:362-364."""
		return _core.file_doc_get_name_based_on_parent_folder(self)

	def validate_file_path(self):
		"""file.py:369-382."""
		_core.file_validate_file_path(self)

	def validate_file_url(self):
		"""file.py:384-393."""
		_core.file_validate_file_url(self)

	def handle_is_private_changed(self):
		"""Moving the file is not built."""
		_core.file_doc_handle_is_private_changed(self)

	def validate_attachment_limit(self):
		_core.file_doc_validate_attachment_limit(self)

	def validate_remote_file(self):
		_core.file_doc_validate_remote_file(self)

	def set_folder_name(self):
		_core.file_doc_set_folder_name(self)

	def set_file_type(self):
		_core.file_doc_set_file_type(self)

	def validate_file_on_disk(self):
		return _core.file_doc_validate_file_on_disk(self)

	def validate_file_extension(self):
		_core.file_doc_validate_file_extension(self)

	def check_content(self):
		"""file.py:565-569."""
		_core.file_doc_check_content(self)

	def validate_duplicate_entry(self):
		_core.file_doc_validate_duplicate_entry(self)

	def set_file_name(self):
		_core.file_doc_set_file_name(self)

	def generate_content_hash(self):
		_core.file_doc_generate_content_hash(self)

	def validate_empty_folder(self):
		_core.file_doc_validate_empty_folder(self)

	def validate_protected_file(self):
		_core.file_doc_validate_protected_file(self)

	def _delete_file_on_disk(self):
		_core.file_doc_delete_file_on_disk(self)

	def exists_on_disk(self):
		"""file.py:801-802."""
		return os.path.exists(self.get_full_path())

	def get_content(self, encodings=None) -> bytes | str:
		"""file.py:804-840."""
		return _core.file_get_content(self, encodings)

	def get_full_path(self):
		"""file.py:842-875."""
		return _core.file_get_full_path(self)

	def write_file(self):
		return _core.file_doc_write_file(self)

	def save_file(
		self,
		content: bytes | str | None = None,
		decode=False,
		ignore_existing_file_check=False,
		overwrite=False,
	):
		return _core.file_doc_save_file(self, content, decode, ignore_existing_file_check, overwrite)

	def save_file_on_filesystem(self):
		return _core.file_doc_save_file_on_filesystem(self)

	def check_max_file_size(self):
		return _core.file_doc_check_max_file_size(self)

	def delete_file_data_content(self, only_thumbnail=False):
		_core.file_doc_delete_file_data_content(self, only_thumbnail)

	def delete_file_from_filesystem(self, only_thumbnail=False):
		_core.file_doc_delete_file_from_filesystem(self, only_thumbnail)

	def create_attachment_record(self):
		_core.file_doc_create_attachment_record(self)

	def add_comment_in_reference_doc(self, comment_type, text):
		_core.file_doc_add_comment_in_reference_doc(self, comment_type, text)

	def set_is_private(self):
		_core.file_doc_set_is_private(self)

	def is_downloadable(self):
		"""file.py:1017-1018."""
		return has_permission(self, "read")

	@property
	def unique_url(self):
		raise NotImplementedError("File.unique_url (frappe:frappe/core/doctype/file/file.py) is not implemented in RFrappe yet")


for _name in _NOT_BUILT_METHODS:
	setattr(File, _name, _not_built(_name))
del _name
# Whitelisted in stock (file.py:1058-1059), so a client's call says that it is not built, not that it is refused.
File.optimize_file = frappe.whitelist()(File.optimize_file)


def has_permission(doc, ptype=None, user=None, debug=False):
	"""file.py:1129-1166."""
	return _core.file_has_permission(doc, ptype, user, debug)


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise NotImplementedError(f"frappe.core.doctype.file.file.{name} is not implemented in RFrappe yet")
