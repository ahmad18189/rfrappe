"""frappe:frappe/core/doctype/file/utils.py (BOT-03 batch 5b): `extract_images_from_html`, in Rust
(`rust:desk_form`). A data-URI image that would become a File fails visibly: the File controller
(frappe:frappe/core/doctype/file/file.py) is not built. The other helpers are not built."""

from frappe import _core


def extract_images_from_html(doc, content: str, is_private: bool = False):
	"""utils.py:255-312."""
	return _core.file_extract_images_from_html(doc, content, is_private)


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise NotImplementedError(f"frappe.core.doctype.file.utils.{name} is not implemented in RFrappe yet")
