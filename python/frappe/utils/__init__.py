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


# -- frappe:frappe/utils/__init__.py:27-38: two removed helpers, frappe.utils.data, and two of html_utils
from frappe.deprecation_dumpster import get_gravatar_url, has_gravatar  # noqa: E402, F401
from frappe.utils.data import *  # noqa: E402, F403
from frappe.utils.html_utils import has_html_tags, sanitize_html  # noqa: E402, F401

_u = _core.utils


def safe_eval(code, eval_globals=None, eval_locals=None):
	"""frappe:frappe/utils/__init__.py:1307-1312."""
	from frappe.utils.safe_exec import safe_eval as run

	return run(code, eval_globals, eval_locals)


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


def get_email_addresses(users, *, enabled=True):
	"""frappe:frappe/utils/__init__.py:108-122."""
	return _core.utils_get_email_addresses(users, enabled)


def get_user_by_email(email, *, include_standard_users=False, enabled=None):
	"""frappe:frappe/utils/__init__.py:125-143."""
	return _core.utils_get_user_by_email(email, include_standard_users, enabled)


def get_formatted_email(user, mail=None):
	"""frappe:frappe/utils/__init__.py:146-162."""
	return _u.get_formatted_email(user, mail)


def get_mail_sender(user=None):
	"""frappe:frappe/utils/__init__.py:165-176."""
	return _core.utils_get_mail_sender(user)


def validate_phone_number(phone_number, throw=False):
	"""frappe:frappe/utils/__init__.py:218-234."""
	return _u.validate_phone_number(phone_number, throw)


def validate_email_address(email_str, throw=False):
	"""frappe:frappe/utils/__init__.py:257-296."""
	return _u.validate_email_address(email_str, throw)


def split_emails(txt):
	"""frappe:frappe/utils/__init__.py:299-309."""
	return _u.split_emails(txt)


def random_string(length):
	"""frappe:frappe/utils/__init__.py:377-383."""
	return _u.random_string(length)


def get_traceback(with_context=False) -> str:
	"""frappe:frappe/utils/__init__.py:393-413: the text of the error being handled."""
	return _core.utils_get_traceback(with_context)


def strip_html_tags(text):
	"""frappe:frappe/utils/__init__.py:550-552."""
	return _u.strip_html_tags(text)


def get_site_path(*path):
	"""frappe:frappe/utils/__init__.py:648-649."""
	return frappe.get_site_path(*path)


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
	"""frappe:frappe/utils/__init__.py:837-848."""
	return _u.get_request_session(max_retries, max_redirects, adapter)


def markdown(text, sanitize=True, linkify=True):
	"""frappe:frappe/utils/__init__.py:851-862: sanitized, unlike the one of `frappe.utils.data`."""
	return _u.markdown(text, sanitize, linkify)


def parse_addr(email_string):
	"""frappe:frappe/utils/__init__.py:877-893."""
	return _u.parse_addr(email_string)


def get_safe_filters(filters):
	"""frappe:frappe/utils/__init__.py:1024-1034."""
	return _core.utils_get_safe_filters(filters)


def create_batch(iterable, size):
	"""frappe:frappe/utils/__init__.py:1037-1049: a generator, as stock's."""
	total_count = len(iterable)
	for i in range(0, total_count, size):
		yield iterable[i : min(i + size, total_count)]


def touch_file(path):
	"""frappe:frappe/utils/__init__.py:714-717."""
	return _core.utils_touch_file(path)


def get_hook_method(hook_name, fallback=None):
	"""frappe:frappe/utils/__init__.py:729-735."""
	return _core.utils_get_hook_method(hook_name, fallback)


def call_hook_method(hook, *args, **kwargs):
	"""frappe:frappe/utils/__init__.py:738-743."""
	return _core.utils_call_hook_method(hook, args, kwargs)


def set_request(**kwargs):
	"""frappe:frappe/utils/__init__.py:1052-1057."""
	return _u.set_request(**kwargs)


def get_build_version():
	"""frappe:frappe/utils/__init__.py:1084-1090."""
	return _u.get_build_version()


def get_assets_json():
	"""frappe:frappe/utils/__init__.py:1093-1111."""
	return _core.utils_get_assets_json()


def get_table_name(table_name, wrap_in_backticks=False):
	"""frappe:frappe/utils/__init__.py:1165-1171."""
	return _u.get_table_name(table_name, wrap_in_backticks)


def safe_json_loads(*args):
	"""frappe:frappe/utils/__init__.py:1181-1192."""
	return _u.safe_json_loads(*args)


def create_folder(path, with_init=False):
	"""Create a folder, with an `__init__.py` in it if asked (frappe:frappe/utils/__init__.py:1315-1326)."""
	_core.utils_create_folder(path, with_init)


# `CallbackManager` (frappe:frappe/utils/__init__.py:1246-1300): Rust's, so `frappe.db.after_commit`
# and the request's `after_response` queue are the same kind of object.
CallbackManager = _core.CallbackManager


def get_html_format(print_path):
	"""frappe:frappe/utils/__init__.py:784-798 (BOT-03 batch 5c)."""
	return _core.utils_get_html_format(print_path)


def __getattr__(name):
	if name == "get_html_for_route":
		raise NotImplementedError(
			"frappe.utils.get_html_for_route (frappe:frappe/utils/__init__.py:1060-1071) needs the website's router, "
			"which is not implemented in RFrappe yet"
		)
	raise AttributeError(f"module {__name__!r} has no attribute {name!r}")
