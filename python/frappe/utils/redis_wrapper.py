"""frappe:frappe/utils/redis_wrapper.py: the part of `ClientCache` RFrappe builds.

Stock's client cache keeps values in the process across requests and relies on Redis client
tracking to invalidate them (redis_wrapper.py:483-660). RFrappe keeps no cross-request local
tier (decision 0005): `get_doc` keeps the document for the request only, and `delete_value`
deletes the shared key. Every other method is not built and fails visibly.
"""

from frappe import _core


class ClientCache:
	def get_doc(self, doctype, name=None):
		"""frappe:frappe/utils/redis_wrapper.py:629-638."""
		return _core.model_client_cache_get_doc(doctype, name)

	def get_value(self, key, *, shared=False, generator=None):
		"""frappe:frappe/utils/redis_wrapper.py:567-602 with no local tier (decision 0005): Redis,
		then the generator on a miss, written back as stock's set_value."""
		if shared:
			raise NotImplementedError("ClientCache.get_value(shared=True) is not implemented in RFrappe yet")
		val = _core.cache_get_shared(key)
		if val is None and generator:
			val = generator()
			_core.cache_set_shared(key, val)
		return val

	def delete_value(self, key):
		"""frappe:frappe/utils/redis_wrapper.py:622-627: the shared key and the request's copy."""
		_core.model_client_cache_delete_value(key)

	def __getattr__(self, name):
		if name.startswith("__"):
			raise AttributeError(name)
		raise NotImplementedError(f"ClientCache.{name} is not implemented in RFrappe yet")


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise NotImplementedError(f"frappe.utils.redis_wrapper.{name} is not implemented in RFrappe yet")
