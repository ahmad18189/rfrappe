"""`request_cache` (frappe:frappe/utils/caching.py:17-75): a function's result kept for the rest of
the current request, in `frappe.local.request_cache`; `site_cache` (:78-182): per site, for the
life of the process. Both are decorators, which stay in Python (D8). `redis_cache` (:170-224)
needs `frappe.cache`, the Redis wrapper, which is not built yet, so it is not here. `http_cache`
(:212-252) sets the response's Cache-Control header."""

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


def http_cache(*, public: bool = False, max_age: int | None = None, stale_while_revalidate: int | None = None):
	"""frappe:frappe/utils/caching.py:212-252: a decorator, which stays in Python (D8). The
	header goes out through `frappe.local.response_headers`, which RFrappe's response carries."""
	from types import NoneType

	assert isinstance(stale_while_revalidate, int | NoneType)
	assert isinstance(max_age, int | NoneType)

	cache_headers = []
	if public:
		cache_headers.append("public")
	else:
		cache_headers.append("private")
	if max_age is not None:
		cache_headers.append(f"max-age={max_age}")
	if stale_while_revalidate is not None:
		cache_headers.append(f"stale-while-revalidate={stale_while_revalidate}")
	cache_headers = ",".join(cache_headers)

	def outer(func):
		qualified_name = f"{func.__module__}.{func.__name__}"

		@wraps(func)
		def inner(*args, **kwargs):
			ret = func(*args, **kwargs)
			if frappe.request and frappe.request.method == "GET" and qualified_name in frappe.request.path:
				frappe.local.response_headers.set("Cache-Control", cache_headers)
			return ret

		return inner

	return outer
