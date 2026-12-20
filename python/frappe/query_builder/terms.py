"""frappe:frappe/query_builder/terms.py over Frappe's PyPika fork (decision 0006).

The parameter wrappers are Rust classes; the PyPika subclasses stay Python, as a PyO3 class can not
subclass a Python class, and each method body is one call into `frappe._core` (0006 item 3). The
SQLite value wrapper (terms.py:83-84) is not here: no pair runs SQLite, and `frappe.connect`
refuses any db_type but mariadb.
"""

from typing import Any

from pypika.queries import QueryBuilder  # noqa: F401  (stock's module namespace)
from pypika.terms import BasicCriterion, Criterion, Function, ValueWrapper

from frappe import _core

# terms.py:14-37 and :40-44.
NamedParameterWrapper = _core.NamedParameterWrapper
EscapedValueWrapper = _core.EscapedValueWrapper


class ParameterizedValueWrapper(ValueWrapper):
	"""terms.py:47-80: a `str` value becomes a `%(paramN)s` parameter when a param wrapper is given."""

	def get_sql(
		self,
		quote_char: str | None = None,
		secondary_quote_char: str = "'",
		param_wrapper=None,
		**kwargs: Any,
	) -> str:
		return _core.qb_value_wrapper_sql(self, quote_char, secondary_quote_char, param_wrapper, kwargs)


class ParameterizedFunction(Function):
	"""terms.py:87-117: passes `param_wrapper` on to `get_function_sql`."""

	def get_sql(self, **kwargs: Any) -> str:
		return _core.qb_function_sql(self, kwargs)


class SubQuery(Criterion):
	"""terms.py:120-131."""

	def __init__(self, subq: QueryBuilder, alias: str | None = None) -> None:
		_core.qb_subquery_init(self, super(), subq, alias)

	def get_sql(self, **kwg: Any) -> str:
		return _core.qb_subquery_sql(self, kwg)


subqry = SubQuery


class LikeCriterion(BasicCriterion):
	"""terms.py:137-150: LIKE / NOT LIKE; on MariaDB the backslash escape is the server's default."""

	def get_sql(self, **kwargs: Any) -> str:
		return _core.qb_like_sql(self, super().get_sql, kwargs)
