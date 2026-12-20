"""`request_cache` (frappe:frappe/utils/caching.py:17-75): a function's result kept for the rest of
the current request, in `frappe.local.request_cache`; `site_cache` (:78-182): per site, for the
life of the process. Both are decorators, which stay in Python (D8). `redis_cache` (:170-224)
needs `frappe.cache`, the Redis wrapper, which is not built yet, so it is not here."""

import time
from collections import defaultdict
from contextlib import suppress
from functools import wraps

import frappe

_SITE_CACHE = defaultdict(dict)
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


def site_cache(ttl=None, maxsize=None):
	"""frappe:frappe/utils/caching.py:78-182."""

	def time_cache_wrapper(func=None):
		def clear_cache():
			"""Clear cache for this function for all sites if not specified."""
			_SITE_CACHE[func].clear()

		func.clear_cache = clear_cache

		if ttl is not None and not callable(ttl):
			func.ttl = ttl
			func.expiration = time.monotonic() + func.ttl

		if maxsize is not None and not callable(maxsize):
			func.maxsize = maxsize

		@wraps(func)
		def site_cache_wrapper(*args, **kwargs):
			site = getattr(frappe.local, "site", None)
			if not site:
				return func(*args, **kwargs)

			arguments_key = (site, _request_cache_key(args, kwargs))

			if hasattr(func, "ttl") and time.monotonic() >= func.expiration:
				func.clear_cache()
				func.expiration = time.monotonic() + func.ttl

			function_cache = _SITE_CACHE[func]

			try:
				return function_cache[arguments_key]
			except (KeyError, RuntimeError):
				pass

			if hasattr(func, "maxsize") and len(function_cache) >= func.maxsize:
				with suppress(RuntimeError):
					function_cache.pop(next(iter(function_cache)), None)

			result = func(*args, **kwargs)
			function_cache[arguments_key] = result

			return result

		return site_cache_wrapper

	if callable(ttl):
		return time_cache_wrapper(ttl)

	return time_cache_wrapper
