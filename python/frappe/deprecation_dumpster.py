"""The warning classes and `deprecation_warning` of frappe:frappe/deprecation_dumpster.py:28-98,
183-200, which stock code paths RFrappe rebuilds emit as stock does. The deprecated functions
themselves are not here."""

import functools
import inspect
import os
import re
import sys
import warnings


def colorize(text, color_code):
	if sys.stdout.isatty():
		return f"\033[{color_code}m{text}\033[0m"
	return text


class Color:
	RED = 91
	YELLOW = 93
	CYAN = 96


class FrappeDeprecationError(Warning):
	"""Deprecated feature in current version."""


class FrappeDeprecationWarning(Warning):
	"""Deprecated feature in next version"""


class PendingFrappeDeprecationWarning(FrappeDeprecationWarning):
	"""Deprecated feature in develop beyond next version. Warning ignored by default."""


warnings.simplefilter("error", FrappeDeprecationError)
warnings.simplefilter("ignore", PendingFrappeDeprecationWarning)


class V15FrappeDeprecationWarning(FrappeDeprecationError):
	pass


class V16FrappeDeprecationWarning(FrappeDeprecationWarning):
	pass


class V17FrappeDeprecationWarning(PendingFrappeDeprecationWarning):
	pass


def _deprecation_class(graduation=None):
	if graduation:
		name = re.sub(r"\W|^(?=\d)", "_", graduation.upper()) + "FrappeDeprecationWarning"
		return globals().get(name, PendingFrappeDeprecationWarning)
	return PendingFrappeDeprecationWarning


def deprecation_warning(marked, graduation, msg):
	warnings.warn(
		colorize(
			f"This codepath was marked (DATE: {marked}) deprecated for removal (from {graduation} onwards); note:\n ",
			Color.RED,
		)
		+ colorize(f"{msg}\n", Color.YELLOW),
		category=_deprecation_class(graduation),
		stacklevel=2,
	)


# ---- decorators (frappe:frappe/deprecation_dumpster.py:121-213) ----------------------------------

from warnings import deprecated as _deprecated  # noqa: E402  (Python 3.13+, PEP 702; stock :121-123)


def deprecated(original, marked, graduation, msg, stacklevel=1):
	"""frappe:frappe/deprecation_dumpster.py:145-180."""

	def decorator(func):
		frame = inspect.currentframe()
		caller_filepath = frame.f_back.f_code.co_filename
		if os.path.basename(caller_filepath) != "deprecation_dumpster.py":
			raise RuntimeError(
				colorize("The deprecated function ", Color.YELLOW)
				+ colorize(func.__name__, Color.CYAN)
				+ colorize(" can only be called from ", Color.YELLOW)
				+ colorize("frappe/deprecation_dumpster.py\n", Color.CYAN)
				+ colorize("Move the entire function there and import it back via adding\n ", Color.YELLOW)
				+ colorize(f"from frappe.deprecation_dumpster import {func.__name__}\n", Color.CYAN)
				+ colorize("to file\n ", Color.YELLOW)
				+ colorize(caller_filepath, Color.CYAN)
			)

		func.__name__ = original
		wrapper = _deprecated(
			colorize(f"It was marked on {marked} for removal from {graduation} with note: ", Color.RED)
			+ colorize(f"{msg}", Color.YELLOW),
			category=_deprecation_class(graduation),
			stacklevel=stacklevel,
		)

		return functools.update_wrapper(wrapper, func)(func)

	return decorator


def _old_deprecated(func):
	"""frappe:frappe/deprecation_dumpster.py:206-212."""
	return deprecated(
		"frappe.deprecations.deprecated",
		"2024-09-13",
		"v17",
		"Make use of the frappe/deprecation_dumpster.py file, instead. 🎉🗑️",
	)(_deprecated("")(func))


def _old_deprecation_warning(msg):
	"""frappe:frappe/deprecation_dumpster.py:215-224."""

	@deprecated(
		"frappe.deprecations.deprecation_warning",
		"2024-09-13",
		"v17",
		"Use frappe.deprecation_dumpster.deprecation_warning, instead. 🎉🗑️",
	)
	def deprecation_warning(message, category=DeprecationWarning, stacklevel=1):
		warnings.warn(message=message, category=category, stacklevel=stacklevel + 2)

	return deprecation_warning(msg)


@deprecated(
	"frappe.utils.data.get_number_format_info",
	"unknown",
	"v16",
	"Use `NumberFormat.from_string()` from `frappe.utils.number_format` instead",
)
def get_number_format_info(format: str) -> tuple[str, str, int]:
	"""frappe:frappe/deprecation_dumpster.py:989-1006."""
	from frappe.utils.number_format import NUMBER_FORMAT_MAP

	return NUMBER_FORMAT_MAP.get(format) or (".", ",", 2)


@deprecated(
	"frappe.utils.has_gravatar",
	"2026-06-13",
	"v17",
	"Gravatar integration has been removed. Always returns empty string.",
)
def has_gravatar(email: str) -> str:
	return ""


@deprecated(
	"frappe.utils.get_gravatar_url",
	"2026-06-13",
	"v17",
	"Gravatar integration has been removed. Always returns empty string. Use get_identicon instead.",
)
def get_gravatar_url(email: str, default: str = "mm") -> str:
	return ""
