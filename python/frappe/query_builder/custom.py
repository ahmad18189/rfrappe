"""frappe:frappe/query_builder/custom.py over Frappe's PyPika fork (decision 0006), MariaDB forms.

The Postgres and SQLite functions (STRING_AGG, SQLITE_GROUP_CONCAT, TO_TSVECTOR,
SQLiteFullTextMatch; custom.py:51-181) are not here: no pair uses them. The date parts keep stock's
`_sqlite` flag; it is always False, as `frappe.connect` refuses any db_type but mariadb.
"""

from typing import Any

from pypika.functions import DistinctOptionFunction, Function
from pypika.terms import Term
from pypika.utils import builder

from frappe import _core


class GROUP_CONCAT(DistinctOptionFunction):
	"""custom.py:11-48."""

	def __init__(self, column: str, alias: str | None = None):
		_core.qb_group_concat_init(self, super(), column, alias)

	@builder
	def separator(self, separator: str = ""):
		self._separator = separator

	def get_sql(self, **kwargs):
		return _core.qb_group_concat_sql(self, super().get_sql, kwargs)


class MATCH(DistinctOptionFunction):
	"""custom.py:87-112."""

	def __init__(self, column: str, *args, **kwargs):
		_core.qb_match_init(self, super(), column, args, kwargs)

	def get_function_sql(self, **kwargs):
		return _core.qb_match_sql(self, super(DistinctOptionFunction, self).get_function_sql, kwargs)

	@builder
	def Against(self, text: str):
		self._Against = text


class ConstantColumn(Term):
	"""custom.py:184-197."""

	alias = None

	def __init__(self, value: str) -> None:
		self.value = value

	def get_sql(self, quote_char: str | None = None, **kwargs: Any) -> str:
		return _core.qb_constant_column_sql(self, quote_char, kwargs)


class _IntegerDatePart:
	"""custom.py:226-240."""

	def get_sql(self, **kwargs):
		return _core.qb_date_part_sql(self, super().get_sql, kwargs)


class MonthName(Function):
	"""custom.py:243-255."""

	def __init__(self, field, alias=None):
		_core.qb_date_part_init(self, super(), "MONTHNAME", None, field, alias)

	def get_function_sql(self, **kwargs):
		return _core.qb_date_part_function_sql(self, super().get_function_sql, kwargs)


class Quarter(_IntegerDatePart, Function):
	def __init__(self, field, alias=None):
		_core.qb_date_part_init(self, super(), "QUARTER", "quarter", field, alias)


class Month(_IntegerDatePart, Function):
	def __init__(self, field, alias=None):
		_core.qb_date_part_init(self, super(), "MONTH", "month", field, alias)


class Year(_IntegerDatePart, Function):
	def __init__(self, field, alias=None):
		_core.qb_date_part_init(self, super(), "YEAR", "year", field, alias)
