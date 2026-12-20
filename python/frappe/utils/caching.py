"""`request_cache` (frappe:frappe/utils/caching.py:17-75): a function's result kept for the rest of
the current request, in `frappe.local.request_cache`."""

from functools import wraps

import frappe

_KWD_MARK = object()


def _request_cache_key(args, kwargs):
	if not kwargs:
		return args
	return (args, _KWD_MARK, frozenset(kwargs.items()))


def request_cache(func):
	@wraps(func)
	def wrapper(*args, **kwargs):
		_cache = getattr(frappe.local, "request_cache", None)
		if _cache is None:
			return func(*args, **kwargs)
		try:
			args_key = _request_cache_key(args, kwargs)
		except Exception:
			return func(*args, **kwargs)

		try:
			return _cache[func][args_key]
		except TypeError:
			return func(*args, **kwargs)
		except KeyError:
			return_val = func(*args, **kwargs)
			_cache[func][args_key] = return_val
			return return_val

	return wrapper
