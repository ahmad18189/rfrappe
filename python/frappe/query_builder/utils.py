"""frappe:frappe/query_builder/utils.py over Frappe's PyPika fork (decision 0006).

`run` and `walk` (execute_query, prepare_query, including the safe-exec checks) are Rust's; this
module keeps the names, the PyPika subclass and the patches, which stock applies here
(utils.py:259-305). `get_query` reaches the query engine, `frappe.database.query.Engine`, which
is BOT-03 batch 2b: until then it fails with the ImportError stock's own import would raise.
"""

from collections.abc import Callable  # noqa: F401  (stock's module namespace)
from enum import Enum
from importlib import import_module
from typing import Any  # noqa: F401

from pypika.queries import (  # nosemgrep: frappe-monkey-patching-not-allowed
	Column,  # noqa: F401  (re-exported by frappe.query_builder)
	QueryBuilder,
	_SetOperation,
)
from pypika.terms import PseudoColumn, Term  # nosemgrep: frappe-monkey-patching-not-allowed

import frappe
from frappe import _core
from frappe.query_builder.terms import EscapedValueWrapper, LikeCriterion, NamedParameterWrapper  # noqa: F401

from .builder import Base, MariaDB


class PseudoColumnMapper(PseudoColumn):
	"""utils.py:24-35."""

	def __init__(self, name: str) -> None:
		super().__init__(name)

	def get_sql(self, **kwargs):
		return _core.qb_pseudo_column_sql(self)


class db_type_is(Enum):
	MARIADB = "mariadb"
	POSTGRES = "postgres"
	SQLITE = "sqlite"


# utils.py:44-48, MariaDB only (see get_query_builder).
DB_TYPE_MAP = {
	db_type_is.MARIADB: MariaDB,
}

# utils.py:51-57.
ImportMapper = _core.ImportMapper


class BuilderIdentificationFailed(Exception):
	def __init__(self):
		super().__init__("Couldn't guess builder")


def get_query_builder(type_of_db: str) -> MariaDB:
	"""utils.py:65-71."""
	return _core.qb_get_query_builder(type_of_db)


def get_query(*args, **kwargs) -> QueryBuilder:
	from frappe.database.query import Engine

	return Engine().get_query(*args, **kwargs)


def get_attr(method_string):
	modulename = ".".join(method_string.split(".")[:-1])
	methodname = method_string.split(".")[-1]
	return getattr(import_module(modulename), methodname)


def DocType(*args, **kwargs):
	return frappe.qb.DocType(*args, **kwargs)


def Table(*args, **kwargs):
	return frappe.qb.Table(*args, **kwargs)


def execute_query(query, *args, **kwargs):
	"""utils.py:145-178 (`QueryBuilder.run`)."""
	return _core.qb_execute_query(query, args, kwargs)


def render_criterion(criterion: Term) -> str:
	"""utils.py:217-226."""
	return _core.qb_render_criterion(criterion)


def prepare_query(query):
	"""utils.py:229-256 (`QueryBuilder.walk`)."""
	return _core.qb_prepare_query(query)


def patch_query_execute():
	"""utils.py:259-270."""
	QueryBuilder.run = execute_query
	QueryBuilder.walk = prepare_query

	# To support running union queries
	_SetOperation.run = execute_query
	_SetOperation.walk = prepare_query


def patch_query_aggregation():
	"""utils.py:273-280."""
	from frappe.query_builder.functions import _avg, _max, _min, _sum

	Base.max = _max
	Base.min = _min
	Base.avg = _avg
	Base.sum = _sum


def patch_get_query():
	Base.get_query = get_query


def patch_like_operators():
	"""utils.py:287-298."""

	def like(self, expr: str):
		return _core.qb_like(LikeCriterion, self, expr, False)

	def not_like(self, expr: str):
		return _core.qb_like(LikeCriterion, self, expr, True)

	Term.like = like  # nosemgrep: frappe-monkey-patching-not-allowed
	Term.not_like = not_like  # nosemgrep: frappe-monkey-patching-not-allowed


def patch_all():
	patch_query_execute()
	patch_query_aggregation()
	patch_get_query()
	patch_like_operators()

