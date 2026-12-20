"""frappe:frappe/desk/reportview.py: the match conditions, through the Rust query engine
(decision 0006). The rest of the module is not built."""

from frappe import _core


def get_match_cond(doctype, as_condition=True):
	"""frappe:frappe/desk/reportview.py:1012-1020."""
	return _core.reportview_get_match_cond(doctype, as_condition)


def build_match_conditions(doctype, user=None, as_condition=True):
	"""frappe:frappe/desk/reportview.py:1023-1031."""
	return _core.reportview_build_match_conditions(doctype, user, as_condition)
