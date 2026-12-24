"""`frappe.core.utils` (frappe:frappe/core/utils.py) as far as the Activity Log and the
spreadsheet writer need it, in Rust (`rust:sessions`, BOT-03 batch 1b)."""

from frappe import _core


def get_parent_doc(doc):
	"""core/utils.py:11-18."""
	return _core.core_get_parent_doc(doc)


def set_timeline_doc(doc):
	"""core/utils.py:21-39."""
	_core.core_set_timeline_doc(doc)


def ljust_list(_list, length, fill_word=None):
	"""core/utils.py:72-86."""
	return _core.core_ljust_list(_list, length, fill_word)


def html2text(html: str, strip_links=False, wrap=True) -> str:
	"""core/utils.py:89-94: markdownify, called as stock calls it."""
	return _core.core_html2text(html, strip_links, wrap)


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise NotImplementedError(f"frappe.core.utils.{name} is not implemented in RFrappe yet")
