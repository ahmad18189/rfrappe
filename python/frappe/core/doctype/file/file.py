"""frappe:frappe/core/doctype/file/file.py: the File controller as far as loading a File and finding
it on disk (`get_full_path`, :842-875), which reading an attached workbook needs, in Rust
(`rust:xlsx`, BOT-03 batch 1b). Every other method, so every save, rename and delete of a File, is
not built and fails visibly; so does the rest of the module."""

import frappe
from frappe import _core
from frappe.model.document import Document
from frappe.utils import get_files_path, get_url  # noqa: F401
from frappe.utils.file_manager import is_safe_path  # noqa: F401

exclude_from_linked_with = True

URL_PREFIXES = ("http://", "https://", "/api/method/")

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
	"validate_file_path",
	"validate_file_url",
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
	"exists_on_disk",
	"get_content",
	"write_file",
	"save_file",
	"save_file_on_filesystem",
	"check_max_file_size",
	"delete_file_data_content",
	"delete_file_from_filesystem",
	"is_downloadable",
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

	def get_full_path(self):
		"""file.py:842-875."""
		return _core.file_get_full_path(self)

	@property
	def unique_url(self):
		raise NotImplementedError("File.unique_url (frappe:frappe/core/doctype/file/file.py) is not implemented in RFrappe yet")


for _name in _NOT_BUILT_METHODS:
	setattr(File, _name, _not_built(_name))
del _name


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise NotImplementedError(f"frappe.core.doctype.file.file.{name} is not implemented in RFrappe yet")
