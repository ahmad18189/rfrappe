"""frappe:frappe/database/query.py: the query engine (`Engine`, query.py:252) and `ChildQuery` are
Rust's (decision 0006) and return PyPika objects. The criterion classes subclass PyPika's, so they
stay Python with bodies that call `frappe._core`; the constants are stock's module namespace."""

import re
from typing import Any

from pypika.terms import Criterion, Term

from frappe import _core

Engine = _core.Engine
ChildQuery = _core.ChildQuery
get_nested_set_hierarchy_result = _core.get_nested_set_hierarchy_result

# query.py:43-55, 58-63, 73, 177-194 (the patterns the Rust engine runs through `re`).
CORE_DOCTYPES = frozenset(
	(
		"DocType",
		"DocField",
		"DocPerm",
		"DocType Action",
		"DocType Link",
		"DocType State",
		"Custom Field",
		"Property Setter",
		"Module Def",
		"__Auth",
		"__global_search",
		"Singles",
		"Sessions",
		"Series",
	)
)
IS_SET_EMPTY_VALUES = {
	**dict.fromkeys(("Currency", "Int", "Long Int", "Float", "Percent", "Check", "Rating", "Duration"), 0),
	"Time": "00:00:00",
	"Date": None,
	"Datetime": None,
}
TABLES_WITHOUT_DOCTYPE = frozenset(("Singles", "Sessions", "Series"))
TAB_PATTERN = re.compile("^tab")
WORDS_PATTERN = re.compile(r"\w+")
COMMA_PATTERN = re.compile(r",\s*(?![^()]*\))")
SIMPLE_FIELD_PATTERN = re.compile(r"^\w+$")
FUNCTION_CALL_PATTERN = re.compile(r"^\s*[a-zA-Z_][a-zA-Z0-9_]*\s*\(", flags=re.ASCII)
ALLOWED_FIELD_PATTERN = re.compile(
	r"^(?:(`[\w\s-]+`|\w+)\.)?(`\w+`|\w+)(?:\s+as\s+(?:`[\w\s-]+`|'[\w\s:-]+'|\w+))?$",
	flags=re.IGNORECASE,
)
FIELD_PARSE_REGEX = re.compile(r"^(?:(`?)(tab[\w\s-]+)\1\.)?(`?)(\w+)\3$")
BACKTICK_FIELD_PARSE_REGEX = re.compile(r"^`tab([\w\s-]+)`\.(`?)(\w+)\2$")
CHILD_TABLE_FIELD_PATTERN = re.compile(r'^[`"]?tab([\w\s]+)[`"]?\.([`"]?)(\w+)\2$')
MAX_LIMIT = 18446744073709551615
STAR_ALLOWED_FUNCTIONS = frozenset(("COUNT",))


class EscapedLikeCriterion(Criterion):
	"""query.py:61-71: a LIKE whose pattern escapes with `!`."""

	def __init__(self, criterion: Criterion):
		super().__init__()
		self.criterion = criterion

	def nodes_(self):
		yield self
		yield from self.criterion.nodes_()

	def get_sql(self, **kwargs: Any) -> str:
		return _core.qb_escaped_like_sql(self.criterion, kwargs)


class RawCriterion(Term):
	"""query.py:2385-2406: a raw SQL string as a criterion."""

	def __init__(self, sql_string: str):
		_core.qb_raw_criterion_init(self, super(), sql_string)

	def get_sql(self, **kwargs: Any) -> str:
		return self.sql_string

	def __and__(self, other):
		return CombinedRawCriterion(self, other, "AND")

	def __or__(self, other):
		return CombinedRawCriterion(self, other, "OR")

	def __invert__(self):
		return _core.qb_raw_criterion_invert(RawCriterion, self)


class CombinedRawCriterion(RawCriterion):
	"""query.py:2409-2420."""

	def __init__(self, left, right, operator):
		_core.qb_combined_raw_criterion_init(self, super(RawCriterion, self), left, right, operator)

	def get_sql(self, **kwargs: Any) -> str:
		return _core.qb_combined_raw_criterion_sql(self, kwargs)
