"""`frappe.website.utils` (frappe:frappe/website/utils.py): the four helpers that scripts, templates and
Frappe's `jinja` hook use (BOT-03 batch 1c). They are Rust's (`crates/frappe-py/src/templates.rs`);
`abs_url` stays a `def`, because the hook collects plain functions. The website itself is not built.
"""

import re

from frappe import _core

H1_TAG_PATTERN = re.compile("<h1>([^<]*)")


def abs_url(path):
	"""frappe:frappe/website/utils.py:251-263."""
	return _core.website_abs_url(path)


def extract_title(source, path):
	"""frappe:frappe/website/utils.py:354-378."""
	return _core.website_extract_title(source, path)


def extract_comment_tag(source: str, tag: str):
	"""frappe:frappe/website/utils.py:381-388."""
	return _core.website_extract_comment_tag(source, tag)


def get_html_content_based_on_type(doc, fieldname, content_type):
	"""frappe:frappe/website/utils.py:391-405."""
	return _core.website_html_content(doc, fieldname, content_type)


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise NotImplementedError(f"{__name__}.{name} is not implemented in RFrappe yet")
