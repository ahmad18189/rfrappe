"""`frappe.utils.html_utils` (frappe:frappe/utils/html_utils.py): the helpers ERPNext, CRM and
HRMS import; Rust calls nh3 with stock's allow-lists. The rest of stock's module is not here."""

from frappe import _core
from frappe.utils.data import escape_html  # noqa: F401  (stock imports it, :8)

_u = _core.utils


def clean_html(html):
	"""frappe:frappe/utils/html_utils.py:30-57."""
	return _u.clean_html(html)


def sanitize_html(html, linkify=False, always_sanitize=False, disallowed_tags=None):
	"""frappe:frappe/utils/html_utils.py:165-210."""
	return _u.sanitize_html(html, linkify, always_sanitize, disallowed_tags)


def has_html_tags(html: str) -> bool:
	"""frappe:frappe/utils/html_utils.py:138-140."""
	return _u.has_html_tags(html)


def get_icon_html(icon, small=False):
	"""frappe:frappe/utils/html_utils.py:239-254."""
	return _u.get_icon_html(icon, small)


def unescape_html(value):
	"""frappe:frappe/utils/html_utils.py:257-260."""
	return _core.html_unescape_html(value)
