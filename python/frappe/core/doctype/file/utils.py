"""frappe:frappe/core/doctype/file/utils.py: `extract_images_from_html`, in Rust (`rust:desk_form`,
BOT-03 batch 5b), what reading a File needs (`rust:files`, batch 1c) and what inserting and deleting one
needs (`rust:file_doc`, batch 5d). A data-URI image that would become a File fails visibly: its thumbnail
and its optimising are not built. The other helpers are not built."""

import mimetypes  # noqa: F401
import os  # noqa: F401
import re  # noqa: F401
from urllib.parse import unquote  # noqa: F401

import frappe  # noqa: F401
from frappe import _, _core  # noqa: F401
from frappe.utils import cint, cstr, encode, get_files_path  # noqa: F401
from frappe.utils.file_manager import safe_b64decode  # noqa: F401


def delete_file(path: str) -> None:
	"""utils.py:179-196."""
	_core.file_utils_delete_file(path)


def get_content_hash(content: bytes | str) -> str:
	"""utils.py:213-216."""
	return _core.file_get_content_hash(content)


def generate_file_name(name: str, suffix: str | None = None, is_private: bool = False) -> str:
	"""utils.py:219-234: a name no file has. The suffix counts only when `name` is taken, and a random one
	is used when that is taken too."""
	return _core.file_utils_generate_file_name(name, suffix, is_private)


def get_file_name(fname: str, optional_suffix: str | None = None) -> str:
	"""utils.py:237-243."""
	return _core.file_utils_get_file_name(fname, optional_suffix)


def extract_images_from_html(doc, content: str, is_private: bool = False):
	"""utils.py:255-312."""
	return _core.file_extract_images_from_html(doc, content, is_private)


def attach_files_to_document(doc, event) -> None:
	"""utils.py:339-406: the File of every Attach field that the save changed (`rust:attach`, batch 6b1)."""
	_core.file_utils_attach_files_to_document(doc)


def decode_file_content(content: bytes) -> bytes:
	"""utils.py:477-482."""
	return _core.file_decode_file_content(content)


def find_file_by_url(path: str, name: str | None = None):
	"""One of the Files with this URL that the user may read, else None (utils.py:485-498)."""
	return _core.file_find_file_by_url(path, name)


def get_safe_file_name(file_name: str) -> str:
	"""utils.py:501-502."""
	return _core.file_utils_get_safe_file_name(file_name)


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise NotImplementedError(f"frappe.core.doctype.file.utils.{name} is not implemented in RFrappe yet")
