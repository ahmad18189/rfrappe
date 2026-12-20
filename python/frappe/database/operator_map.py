"""frappe:frappe/database/operator_map.py: the operators the query engine maps filters to. The
wrappers are Rust's (`frappe._core.operator_map`)."""

import operator
from collections.abc import Callable

from frappe import _core
from frappe.database.utils import NestedSetHierarchy

like = _core.operator_map.like
ilike = _core.operator_map.ilike
func_in = _core.operator_map.func_in
not_like = _core.operator_map.not_like
func_not_in = _core.operator_map.func_not_in
func_regex = _core.operator_map.func_regex
func_between = _core.operator_map.func_between
func_is = _core.operator_map.func_is
func_timespan = _core.operator_map.func_timespan

# default operators (operator_map.py:142-163)
OPERATOR_MAP: dict[str, Callable] = {
	"+": operator.add,
	"=": operator.eq,
	"-": operator.sub,
	"!=": operator.ne,
	"<": operator.lt,
	">": operator.gt,
	"<=": operator.le,
	"=<": operator.le,
	">=": operator.ge,
	"=>": operator.ge,
	"/": operator.truediv,
	"*": operator.mul,
	"in": func_in,
	"not in": func_not_in,
	"like": like,
	"ilike": ilike,
	"not like": not_like,
	"regex": func_regex,
	"between": func_between,
	"is": func_is,
	"timespan": func_timespan,
	# TODO: Add support for custom operators (WIP) - via filters_config hooks
}

NESTED_SET_OPERATORS = frozenset(NestedSetHierarchy)
