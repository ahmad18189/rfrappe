"""`frappe._dict`: a dict whose keys are also attributes; a missing attribute is None.

Behaviour follows frappe:frappe/types/frappedict.py (Frappe 16.66.0).
"""


class _dict(dict):
	"""dict like object that exposes keys as attributes"""

	__slots__ = ()

	__getattr__ = dict.get
	__setattr__ = dict.__setitem__
	__delattr__ = dict.__delitem__
	__setstate__ = dict.update

	def __getstate__(self):
		return self

	def update(self, m=None, /, **kwargs):
		"""update and return self"""
		if m:
			super().update(m, **kwargs)
		else:
			super().update(**kwargs)
		return self

	def copy(self):
		return _dict(self)
