"""frappe:frappe/utils/translations.py: `N_` (BOT-03 batch 6b2). `_` is `frappe._`; `_lt` and `set_user_lang` are
not built."""

from frappe import _  # noqa: F401


def N_(msg: str, context: str | None = None) -> str:
	"""Mark a string for translation extraction without translating it (translations.py:51-53)."""
	return msg


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise NotImplementedError(f"frappe.utils.translations.{name} is not implemented in RFrappe yet")
