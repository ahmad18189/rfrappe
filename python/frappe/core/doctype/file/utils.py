"""frappe:frappe/core/doctype/file/utils.py (BOT-03 batch 5b): `extract_images_from_html`, in Rust
(`rust:desk_form`). A data-URI image that would become a File fails visibly: the File controller
(frappe:frappe/core/doctype/file/file.py) is not built. The other helpers are not built."""

from frappe import _core
from frappe.utils.file_manager import safe_b64decode  # noqa: F401


def extract_images_from_html(doc, content: str, is_private: bool = False):
	"""utils.py:255-312."""
	return _core.file_extract_images_from_html(doc, content, is_private)


def decode_file_content(content: bytes) -> bytes:
	"""utils.py:477-482."""
	return _core.file_decode_file_content(content)


def find_file_by_url(path: str, name: str | None = None):
	"""One of the Files with this URL that the user may read, else None (utils.py:485-498)."""
	return _core.file_find_file_by_url(path, name)


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise NotImplementedError(f"frappe.core.doctype.file.utils.{name} is not implemented in RFrappe yet")
