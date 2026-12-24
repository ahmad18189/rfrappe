"""`frappe.utils.redis_wrapper` (frappe:frappe/utils/redis_wrapper.py): `RedisWrapper`, the class of
`frappe.cache` (BOT-03 batch 1b), and the part of `ClientCache` RFrappe builds.

RedisWrapper is a subclass of redis-py's client, as in stock; each method is one call into Rust.
The cache is shared with stock Frappe, so a value is written and read only if it is plain data
(decision 0005; the types are in crates/frappe-py/src/shared_value.rs): anything else raises
NotImplementedError naming the key and the type.

Stock's client cache keeps values in the process across requests and relies on Redis client
tracking to invalidate them (redis_wrapper.py:483-660). RFrappe keeps no cross-request local
tier (decision 0005): `get_doc` keeps the document for the request only, and `delete_value`
deletes the shared key. Every other method of it is not built and fails visibly.
"""

import io
import pickle
from typing import Any

import redis
import redis.exceptions
from redis.commands.search import Search

from frappe import _core

DEFAULT_PICKLE_PROTOCOL = 5

# The classes a shared pickle may name (the other shared types have pickle opcodes of their own).
_SHARED_CLASSES = {
	("datetime", "date"),
	("datetime", "datetime"),
	("datetime", "time"),
	("datetime", "timedelta"),
	("datetime", "timezone"),
	("zoneinfo", "ZoneInfo"),
	("decimal", "Decimal"),
	("uuid", "UUID"),
	("frappe.types.frappedict", "_dict"),
}


def _zone_info_attribute(owner, name):
	"""ZoneInfo pickles itself as `getattr(ZoneInfo, "_unpickle")(key, True)`: the only getattr a
	shared pickle may hold."""
	from zoneinfo import ZoneInfo

	if owner is not ZoneInfo or name != "_unpickle":
		raise NotImplementedError(f"frappe.cache: a pickle that reads {name} of {owner} is not shared")
	return ZoneInfo._unpickle


class _SharedUnpickler(pickle.Unpickler):
	def __init__(self, key, raw):
		super().__init__(io.BytesIO(raw))
		self.key = key

	def find_class(self, module, name):
		if (module, name) == ("builtins", "getattr"):
			return _zone_info_attribute
		if (module, name) not in _SHARED_CLASSES:
			raise NotImplementedError(
				f"frappe.cache: the stored value for {self.key} holds a {module}.{name}, which RFrappe does"
				" not read from the cache it shares with stock Frappe (only plain data is shared)"
			)
		return super().find_class(module, name)


def _loads(key, raw):
	return _SharedUnpickler(key, raw).load()


class RedisearchWrapper(Search):
	"""redis_wrapper.py:25-36."""

	def sugadd(self, key, *suggestions, **kwargs):
		return super().sugadd(self.client.make_key(key), *suggestions, **kwargs)

	def suglen(self, key):
		return super().suglen(self.client.make_key(key))

	def sugdel(self, key, string):
		return super().sugdel(self.client.make_key(key), string)

	def sugget(self, key, *args, **kwargs):
		return super().sugget(self.client.make_key(key), *args, **kwargs)


class RedisWrapper(redis.Redis):
	"""Redis client that will automatically prefix conf.db_name (redis_wrapper.py:39-397)."""

	def connected(self):
		try:
			self.ping()
			return True
		except redis.exceptions.ConnectionError:
			return False

	def __call__(self):
		"""WARNING: Added for backward compatibility to support frappe.cache().method(...)"""
		from frappe.deprecation_dumpster import deprecation_warning

		deprecation_warning(
			"2026-11-20",
			"v17",
			"`frappe.cache()` is deprecated, use `frappe.cache` instead.",
		)
		return self

	def make_key(self, key, user=None, shared=False):
		return _core.cache_make_key(key, user, shared)

	def set_value(self, key, val, user=None, expires_in_sec=None, shared=False) -> int:
		"""Set a cache value. Return the size of the serialized value in bytes."""
		return _core.cache_set_value(self, key, val, user, expires_in_sec, shared)

	def get_value(self, key, generator=None, user=None, expires=False, shared=False, *, use_local_cache=True):
		"""Return a cache value. If it is not found and a generator function is given, call it.

		:param expires: If the key is supposed to be with an expiry, don't store it in frappe.local
		"""
		return self._get_value_with_size(
			key,
			generator=generator,
			user=user,
			expires=expires,
			shared=shared,
			use_local_cache=use_local_cache,
		)[0]

	def _get_value_with_size(
		self, key, *, generator=None, user=None, expires=False, shared=False, use_local_cache=True
	) -> tuple[Any, int]:
		return _core.cache_get_value_with_size(self, key, generator, user, expires, shared, use_local_cache)

	def expire_key(self, key, time, *, user=None, shared=False):
		return _core.cache_expire_key(self, key, time, user, shared)

	def get_all(self, key):
		ret = {}
		for k in self.get_keys(key):
			ret[key] = self.get_value(k)

		return ret

	def get_keys(self, key, user=None, shared=False):
		"""Return keys starting with `key`."""
		return _core.cache_get_keys(self, key, user, shared)

	def delete_keys(self, key, user=None, shared=False):
		"""Delete keys with wildcard `*`."""
		self.delete_value(self.get_keys(key, user=user, shared=shared), make_keys=False)

	def delete_key(self, *args, **kwargs):
		self.delete_value(*args, **kwargs)

	def delete_value(self, keys, user=None, make_keys=True, shared=False):
		"""Delete value, list of values."""
		_core.cache_delete_value(self, keys, user, make_keys, shared)

	def lpush(self, key, value, user=None, shared=False):
		return _core.cache_command(self, "lpush", key, (value,), user, shared)

	def rpush(self, key, value):
		return _core.cache_command(self, "rpush", key, (value,))

	def lpop(self, key, user=None, shared=False):
		return _core.cache_command(self, "lpop", key, (), user, shared)

	def rpop(self, key):
		return _core.cache_command(self, "rpop", key, ())

	def blpop(self, key, timeout=0, user=None, shared=False):
		return _core.cache_command(self, "blpop", key, (), user, shared, {"timeout": timeout})

	def llen(self, key):
		return _core.cache_command(self, "llen", key, ())

	def lrange(self, key, start, stop):
		return _core.cache_command(self, "lrange", key, (start, stop))

	def ltrim(self, key, start, stop):
		return _core.cache_command(self, "ltrim", key, (start, stop))

	def hset(self, name: str, key: str, value, shared: bool = False, *args, **kwargs):
		_core.cache_hset(self, name, key, value, shared, args, kwargs)

	def hexists(self, name: str, key: str, shared: bool = False) -> bool:
		return _core.cache_hexists(self, name, key, shared)

	def exists(self, *names: str, user=None, shared=None) -> int:
		return _core.cache_exists(self, names, user, shared)

	def hgetall(self, name):
		return _core.cache_hgetall(self, name)

	def hget(self, name, key, generator=None, shared=False):
		return _core.cache_hget(self, name, key, generator, shared)

	def hdel(
		self,
		name: str,
		keys: str | list | tuple,
		shared=False,
		pipeline: redis.client.Pipeline | None = None,
	):
		"""redis' HDEL, for one key or several, in the caller's pipeline if there is one."""
		_core.cache_hdel(self, name, keys, shared, pipeline)

	def hdel_names(self, names: list | tuple, key: str):
		"""HDEL of a common key from several hashes, in a single pipeline."""
		_core.cache_hdel_names(self, names, key, False)

	def hdel_keys(self, name_starts_with, key):
		"""Delete hash names with wildcard `*` and key"""
		_core.cache_hdel_names(self, self.get_keys(name_starts_with), key, True)

	def hkeys(self, name):
		return _core.cache_hkeys(self, name)

	def sadd(self, name, *values):
		"""Add a member/members to a given set"""
		_core.cache_command(self, "sadd", name, values)

	def srem(self, name, *values):
		"""Remove a specific member/list of members from the set."""
		_core.cache_command(self, "srem", name, values)

	def sismember(self, name, value):
		"""Return True or False based on if a given value is present in the set."""
		return _core.cache_command(self, "sismember", name, (value,))

	def spop(self, name):
		"""Remove and returns a random member from the set."""
		return _core.cache_command(self, "spop", name, ())

	def srandmember(self, name, count=None):
		"""Return a random member from the set (stock leaves `count` out, :388-390)."""
		return _core.cache_command(self, "srandmember", name, ())

	def smembers(self, name):
		"""Return all members of the set."""
		return _core.cache_command(self, "smembers", name, ())

	def ft(self, index_name="idx"):
		return RedisearchWrapper(client=self, index_name=self.make_key(index_name))


def setup_cache() -> RedisWrapper:
	"""redis_wrapper.py:400-415, without Redis Sentinel."""
	return _core.cache_setup(RedisWrapper)


class ClientCache:
	def get_doc(self, doctype, name=None):
		"""frappe:frappe/utils/redis_wrapper.py:629-638."""
		return _core.model_client_cache_get_doc(doctype, name)

	def get_value(self, key, *, shared=False, generator=None):
		"""frappe:frappe/utils/redis_wrapper.py:567-602 with no local tier (decision 0005): Redis,
		then the generator on a miss, written back as stock's set_value."""
		if shared:  # the bench's key, not the site's
			import frappe

			val = frappe.cache.get_value(key, shared=True, use_local_cache=False)
			if val is None and generator:
				val = generator()
				frappe.cache.set_value(key, val, shared=True)
			return val
		val = _core.cache_get_shared(key)
		if val is None and generator:
			val = generator()
			_core.cache_set_shared(key, val)
		return val

	def delete_value(self, key):
		"""frappe:frappe/utils/redis_wrapper.py:622-627: the shared key and the request's copy."""
		_core.model_client_cache_delete_value(key)

	def delete_keys(self, pattern):
		"""frappe:frappe/utils/redis_wrapper.py:655-660."""
		_core.client_cache_delete_keys(pattern)

	def erase_persistent_caches(self, *, doctype=None):
		"""frappe:frappe/utils/redis_wrapper.py:676-689."""
		_core.client_cache_erase_persistent_caches(doctype)

	def __getattr__(self, name):
		if name.startswith("__"):
			raise AttributeError(name)
		raise NotImplementedError(f"ClientCache.{name} is not implemented in RFrappe yet")


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise NotImplementedError(f"frappe.utils.redis_wrapper.{name} is not implemented in RFrappe yet")
