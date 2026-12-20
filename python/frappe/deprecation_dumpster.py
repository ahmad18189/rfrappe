"""The warning classes and `deprecation_warning` of frappe:frappe/deprecation_dumpster.py:28-98,
183-200, which stock code paths RFrappe rebuilds emit as stock does. The deprecated functions
themselves are not here."""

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
