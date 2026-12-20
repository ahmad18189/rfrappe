"""frappe:frappe/query_builder/builder.py over Frappe's PyPika fork (decision 0006).

`Base` and `MariaDB` subclass PyPika's query classes, so they stay Python; the rules (DocType
validation, table names, `str` tables) are Rust's (`frappe._core.qb_*`). The Postgres and SQLite
builders (builder.py:95-263) are not here: no pair uses them, and `get_query_builder` refuses them.
"""

from pypika import MySQLQuery, Order, terms
from pypika.dialects import MySQLQueryBuilder
from pypika.queries import QueryBuilder, Schema, Table
from pypika.terms import Function

from frappe import _core
from frappe.query_builder.terms import ParameterizedValueWrapper


class Base:
	"""builder.py:32-73."""

	terms = _core.qb_flatten(terms)
	desc = Order.desc
	asc = Order.asc
	Schema = Schema
	Table = Table

	@staticmethod
	def functions(name: str, *args, **kwargs) -> Function:
		return Function(name, *args, **kwargs)

	@staticmethod
	def DocType(table_name: str, *args, **kwargs) -> Table:
		return _core.qb_doctype(table_name, args, kwargs)

	@classmethod
	def into(cls, table, *args, **kwargs) -> QueryBuilder:
		return _core.qb_with_table(cls, super().into, table, args, kwargs)

	@classmethod
	def update(cls, table, *args, **kwargs) -> QueryBuilder:
		return _core.qb_with_table(cls, super().update, table, args, kwargs)

	@staticmethod
	def validate_doctype(doctype) -> None:
		return _core.qb_validate_doctype(doctype)


class MariaDB(Base, MySQLQuery):
	"""builder.py:76-90."""

	Field = terms.Field

	_BuilderClasss = MySQLQueryBuilder

	@classmethod
	def _builder(cls, *args, **kwargs) -> "MySQLQueryBuilder":
		return super()._builder(*args, wrapper_cls=ParameterizedValueWrapper, **kwargs)

	@classmethod
	def from_(cls, table, *args, **kwargs):
		return _core.qb_with_table(cls, super().from_, table, args, kwargs)
