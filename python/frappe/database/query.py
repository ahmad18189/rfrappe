"""frappe:frappe/database/query.py, the raw criteria only. The query engine (`Engine`,
query.py:252) is BOT-03 batch 2b; until then `frappe.qb.get_query` fails on its import."""

from typing import Any

from pypika.terms import Term

from frappe import _core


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
