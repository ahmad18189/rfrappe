"""frappe:frappe/query_builder/functions.py over Frappe's PyPika fork (decision 0006), MariaDB forms.

The classes subclass PyPika, so they stay Python. A constructor that only names its SQL function
to the PyPika base stays that one line; anything with a branch is Rust's (`frappe._core.qb_*`).
The Postgres and SQLite forms (functions.py:89-97, 146-171, 191-270, 292-335) are not here: no
pair uses them, and the mappers refuse them.
"""

from enum import Enum

from pypika.functions import *  # noqa: F403
from pypika.functions import Coalesce as PypikaCoalesce
from pypika.functions import IfNull
from pypika.functions import Now as PypikaNow
from pypika.terms import Arithmetic, ArithmeticExpression, CustomFunction, Function, Term  # noqa: F401
from pypika.terms import Interval as PypikaInterval

from frappe import _core
from frappe.query_builder.custom import (
	GROUP_CONCAT,
	MATCH,
	Month,  # noqa: F401
	MonthName,  # noqa: F401
	Quarter,  # noqa: F401
	Year,  # noqa: F401
)
from frappe.query_builder.utils import ImportMapper, db_type_is

from .utils import PseudoColumn  # noqa: F401


class Interval(PypikaInterval):
	"""functions.py:30-55; the SQLite modifiers are not built."""

	def sqlite_datetime_modifiers(self, operation_sign: int) -> list[str]:
		return _core.qb_not_for_mariadb("Interval.sqlite_datetime_modifiers")


class Now(PypikaNow):
	"""functions.py:58-76: on MariaDB, PyPika's NOW()."""


class Concat_ws(Function):
	def __init__(self, *terms, **kwargs):
		super().__init__("CONCAT_WS", *terms, **kwargs)


class Locate(Function):
	def __init__(self, needle, haystack, **kwargs):
		super().__init__("LOCATE", needle, haystack, **kwargs)


Locate = ImportMapper({db_type_is.MARIADB: Locate})


# for backward compatibility
Ifnull = IfNull


class Coalesce(PypikaCoalesce):
	"""functions.py:106-112: on MariaDB, PyPika's COALESCE."""


class _StandardTimestamp(Function):
	def __init__(self, term: str, time=None, alias=None):
		_core.qb_timestamp_init(super(), term, time, alias)


class Round(Function):
	def __init__(self, term, decimal=0, **kwargs):
		super().__init__("ROUND", term, decimal, **kwargs)


class Truncate(Function):
	def __init__(self, term, decimal, **kwargs):
		super().__init__("TRUNCATE", term, decimal, **kwargs)


GroupConcat = ImportMapper({db_type_is.MARIADB: GROUP_CONCAT})

Match = ImportMapper({db_type_is.MARIADB: MATCH})

Timestamp = ImportMapper({db_type_is.MARIADB: _StandardTimestamp})

CombineDatetime = ImportMapper({db_type_is.MARIADB: CustomFunction("TIMESTAMP", ["date", "time"])})

DateFormat = ImportMapper({db_type_is.MARIADB: CustomFunction("DATE_FORMAT", ["date", "format"])})


class YearWeek(Function):
	def __init__(self, term):
		super().__init__("YEARWEEK", term, 1)


UnixTimestamp = ImportMapper({db_type_is.MARIADB: CustomFunction("unix_timestamp", ["date"])})


class _MariaDBJSONExtract(Function):
	def __init__(self, field, path, **kwargs):
		super().__init__("JSON_EXTRACT", field, path, **kwargs)


class _MariaDBJSONValue(Function):
	def __init__(self, field, path, **kwargs):
		super().__init__("JSON_UNQUOTE", _MariaDBJSONExtract(field, path), **kwargs)


class _MariaDBJSONContains(Function):
	def __init__(self, target, candidate, **kwargs):
		_core.qb_json_contains_init(super(), target, candidate, kwargs)


JSONExtract = ImportMapper({db_type_is.MARIADB: _MariaDBJSONExtract})

JSONValue = ImportMapper({db_type_is.MARIADB: _MariaDBJSONValue})

JSONContains = ImportMapper({db_type_is.MARIADB: _MariaDBJSONContains})


class Cast_(Function):
	"""functions.py:362-386."""

	def __init__(self, value, as_type, alias=None):
		_core.qb_cast_init(self, super(), value, as_type, alias)

	def get_special_params_sql(self, **kwargs):
		return _core.qb_cast_special_params_sql(self, kwargs)


class SqlFunctions(Enum):
	DayOfYear = "dayofyear"
	Extract = "extract"
	Locate = "locate"
	Count = "count"
	Sum = "sum"
	Avg = "avg"
	Max = "max"
	Min = "min"
	Abs = "abs"
	Timestamp = "timestamp"
	IfNull = "ifnull"


def _max(dt, fieldname, filters=None, **kwargs):
	return _core.qb_aggregate(Max, dt, fieldname, filters, kwargs)  # noqa: F405


def _min(dt, fieldname, filters=None, **kwargs):
	return _core.qb_aggregate(Min, dt, fieldname, filters, kwargs)  # noqa: F405


def _avg(dt, fieldname, filters=None, **kwargs):
	return _core.qb_aggregate(Avg, dt, fieldname, filters, kwargs)  # noqa: F405


def _sum(dt, fieldname, filters=None, **kwargs):
	return _core.qb_aggregate(Sum, dt, fieldname, filters, kwargs)  # noqa: F405
