"""`frappe.translate` (frappe:frappe/translate.py): `print_language`, which a template, a script or a print
runs under (BOT-03 batch 1c). The lookup itself is `frappe._`. The rest of the module is not built.
"""

from contextlib import contextmanager

from frappe import _core


@contextmanager
def print_language(language: str):
	"""frappe:frappe/translate.py:952-990."""
	before = _core.translate_print_language_begin(language)
	try:
		yield
	finally:
		if before is not None:
			_core.translate_print_language_end(before)


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise NotImplementedError(f"{__name__}.{name} is not implemented in RFrappe yet")
