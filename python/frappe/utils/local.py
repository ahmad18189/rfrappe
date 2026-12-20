"""`frappe.local`: one namespace per `contextvars` context (each thread, each request).

Behaviour follows frappe:frappe/utils/local.py (Frappe 16.66.0): any attribute can be set,
`hasattr` works, `release_local` empties the namespace, and a proxy to a missing attribute
raises `RuntimeError("object is not bound")` and is falsy (decision 0004).
"""

from contextvars import ContextVar

from werkzeug.local import LocalProxy as WerkzeugLocalProxy
from werkzeug.local import release_local as release_werkzeug_local

_contextvar = ContextVar("frappe_local")


class Local:
	"""For internal use only. Do not use this class directly."""

	__slots__ = ()

	def __getattribute__(self, name):
		obj = _contextvar.get(None)
		if obj is not None and name in obj:
			return obj[name]
		raise AttributeError(name)

	def __iter__(self):
		return iter((_contextvar.get({})).items())

	def __setattr__(self, name, value):
		obj = _contextvar.get(None)
		if obj is None:
			obj = {}
			_contextvar.set(obj)
		obj[name] = value

	def __delattr__(self, name):
		obj = _contextvar.get(None)
		if obj is not None and name in obj:
			del obj[name]
			return
		raise AttributeError(name)

	def __call__(self, name):
		def _get_current_object():
			obj = _contextvar.get(None)
			if obj is not None and name in obj:
				return obj[name]
			raise RuntimeError("object is not bound") from None

		lp = LocalProxy(_get_current_object)
		object.__setattr__(lp, "_get_current_object", _get_current_object)
		return lp


class LocalProxy(WerkzeugLocalProxy):
	__slots__ = ()

	def __getattr__(self, name):
		return getattr(self._get_current_object(), name)

	def __setattr__(self, name, value):
		setattr(self._get_current_object(), name, value)

	def __delattr__(self, name):
		delattr(self._get_current_object(), name)

	def __getitem__(self, key):
		return self._get_current_object()[key]

	def __setitem__(self, key, value):
		self._get_current_object()[key] = value

	def __delitem__(self, key):
		del self._get_current_object()[key]

	def __bool__(self):
		try:
			return bool(self._get_current_object())
		except RuntimeError:
			return False

	def __contains__(self, key):
		return key in self._get_current_object()

	def __str__(self):
		return str(self._get_current_object())


def release_local(local):
	if isinstance(local, Local):
		_contextvar.set({})
		return
	release_werkzeug_local(local)
