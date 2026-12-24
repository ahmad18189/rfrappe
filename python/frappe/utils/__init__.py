"""`frappe.utils` (frappe:frappe/utils/__init__.py): site context (BOT-05) and the helpers of BOT-03
batch 1a. The rest of stock's module is not here yet; an import of a missing name fails visibly."""

import functools

import frappe
from frappe import _core


def get_sites(sites_path=None):
	"""Folders of the sites path that hold `site_config.json`, symlinks left out, sorted
	(frappe:frappe/utils/__init__.py:815-831). Rust decides; a listing error is stock's own."""
	if not sites_path:
		sites_path = getattr(frappe.local, "sites_path", None) or "."
	try:
		return _core.get_sites(str(sites_path))
	except _core.FileReadError:
		import os

		os.listdir(sites_path)
		raise


@functools.lru_cache
def get_site_name(hostname):
	"""The host up to its first colon (frappe:frappe/utils/__init__.py:700-702)."""
	return _core.request_site(None, None, hostname)


# -- frappe:frappe/utils/__init__.py:36-38: the helpers of frappe.utils.data, and two of html_utils
from frappe.utils.data import *  # noqa: E402, F403
from frappe.utils.html_utils import has_html_tags, sanitize_html  # noqa: E402, F401

_u = _core.utils


def add_user_info(user, user_info):
	"""frappe:frappe/utils/__init__.py:1213-1237."""
	return _core.utils_add_user_info(user, user_info)


def get_fullname(user=None):
	"""frappe:frappe/utils/__init__.py:62-79."""
	return _u.get_fullname(user)


def get_email_address(user=None):
	"""frappe:frappe/utils/__init__.py:82-90 (BOT-03 batch 5b)."""
	return _core.utils_get_email_address(user)


def get_user_display_id(user: str | None = None) -> str:
	"""frappe:frappe/utils/__init__.py:93-105 (BOT-03 batch 5b)."""
	return _core.utils_get_user_display_id(user)


def get_formatted_email(user, mail=None):
	"""frappe:frappe/utils/__init__.py:146-163."""
	return _u.get_formatted_email(user, mail)


def validate_phone_number(phone_number, throw=False):
	"""frappe:frappe/utils/__init__.py:218-234."""
	return _u.validate_phone_number(phone_number, throw)


def validate_email_address(email_str, throw=False):
	"""frappe:frappe/utils/__init__.py:257-296."""
	return _u.validate_email_address(email_str, throw)


def split_emails(txt):
	"""frappe:frappe/utils/__init__.py:299-310."""
	return _u.split_emails(txt)


def random_string(length):
	"""frappe:frappe/utils/__init__.py:377-383."""
	return _u.random_string(length)


def strip_html_tags(text):
	"""frappe:frappe/utils/__init__.py:550-552."""
	return _u.strip_html_tags(text)


def get_files_path(*path, **kwargs):
	"""frappe:frappe/utils/__init__.py:652-653."""
	return _u.get_files_path(path, kwargs.get("is_private"))


def get_bench_path():
	"""frappe:frappe/utils/__init__.py:656-659 (BOT-03 batch 1b)."""
	return _core.utils_get_bench_path()


def get_bench_id():
	"""frappe:frappe/utils/__init__.py:662-663 (BOT-03 batch 1b)."""
	return _core.utils_get_bench_id()


def get_request_session(max_retries=5, max_redirects=5, adapter=None):
	"""frappe:frappe/utils/__init__.py:837-849."""
	return _u.get_request_session(max_retries, max_redirects, adapter)


def markdown(text, sanitize=True, linkify=True):
	"""frappe:frappe/utils/__init__.py:851-862: sanitized, unlike the one of `frappe.utils.data`."""
	return _u.markdown(text, sanitize, linkify)


def parse_addr(email_string):
	"""frappe:frappe/utils/__init__.py:877-893."""
	return _u.parse_addr(email_string)


def create_batch(iterable, size):
	"""frappe:frappe/utils/__init__.py:1037-1049: a generator, as stock's."""
	total_count = len(iterable)
	for i in range(0, total_count, size):
		yield iterable[i : min(i + size, total_count)]


def set_request(**kwargs):
	"""frappe:frappe/utils/__init__.py:1052-1057."""
	return _u.set_request(**kwargs)


def get_build_version():
	"""frappe:frappe/utils/__init__.py:1084-1090."""
	return _u.get_build_version()


def get_table_name(table_name, wrap_in_backticks=False):
	"""frappe:frappe/utils/__init__.py:1165-1171."""
	return _u.get_table_name(table_name, wrap_in_backticks)


def safe_json_loads(*args):
	"""frappe:frappe/utils/__init__.py:1181-1192."""
	return _u.safe_json_loads(*args)


# `CallbackManager` (frappe:frappe/utils/__init__.py:1246-1300): Rust's, so `frappe.db.after_commit`
# and the request's `after_response` queue are the same kind of object.
CallbackManager = _core.CallbackManager


def get_html_format(print_path):
	"""frappe:frappe/utils/__init__.py:784-798 (BOT-03 batch 5c)."""
	return _core.utils_get_html_format(print_path)
