"""`frappe.locale` (frappe:frappe/locale.py): the formats of a language, else the site's, in Rust
(`rust:formatters`, `rust:utils`)."""

from frappe import _core
from frappe.utils.number_format import NumberFormat


def get_number_format(language: str | None = None) -> NumberFormat:
	"""locale.py:5-12."""
	return _core.locale_setting("number_format", language)


def get_date_format(language: str | None = None) -> str:
	"""locale.py:15-21."""
	return _core.locale_setting("date_format", language)


def get_time_format(language: str | None = None) -> str:
	"""locale.py:24-30."""
	return _core.locale_setting("time_format", language)


def get_first_day_of_the_week(language: str | None = None) -> str:
	"""locale.py:33-39."""
	return _core.locale_setting("first_day_of_the_week", language)


def get_locale_value(key: str, language: str | None = None) -> str | None:
	"""locale.py:42-52."""
	return _core.locale_get_locale_value(key, language)
