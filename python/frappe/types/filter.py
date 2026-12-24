"""`frappe.types.filter` (frappe:frappe/types/filter.py): the classes that hold filter conditions.

The classes are Python, because apps read them as tuples and lists; what goes into them, how a list is
collapsed and the text of the errors are Rust's (`crates/frappe-py/src/filters.rs`).
"""

from collections.abc import Iterable, Mapping, Sequence
from datetime import date, datetime
from typing import Any, NamedTuple, TypeAlias, override

from pypika import Column

from frappe import _core

DateTime: TypeAlias = datetime | date
_Value: TypeAlias = str | int | float | None | DateTime | Column
# frappe:frappe/types/filter.py:17: its members, in this order, are named in an error
_InputValue: TypeAlias = _Value | bool


class Sentinel:
	"""frappe:frappe/types/filter.py:28-34."""

	def __bool__(self) -> bool:
		return False

	@override
	def __str__(self) -> str:
		return "UNSPECIFIED"


UNSPECIFIED = Sentinel()


def is_unspecified(value) -> bool:
	"""frappe:frappe/types/filter.py:40-41."""
	return value is UNSPECIFIED


class _FilterTuple(NamedTuple):
	doctype: str
	fieldname: str
	operator: str
	value: Any


class FilterTuple(_FilterTuple):
	"""One condition (frappe:frappe/types/filter.py:62-149)."""

	def __new__(
		cls, s=None, /, *, doctype=UNSPECIFIED, fieldname=UNSPECIFIED, operator="=", value=UNSPECIFIED
	):
		return super().__new__(cls, *_core.filter_tuple_parts(s, doctype, fieldname, operator, value))

	@override
	def __str__(self) -> str:
		value = f"'{self.value}'" if isinstance(self.value, str) else repr(self.value)
		return f"<{self.doctype}>.{self.fieldname} {self.operator} {value}"


class Filters(list[FilterTuple]):
	"""Several conditions (frappe:frappe/types/filter.py:152-283)."""

	def __init__(self, /, *s, doctype=UNSPECIFIED) -> None:
		super().__init__()
		_core.filters_init(self, s, doctype)

	@override
	def extend(self, values: Iterable, doctype=UNSPECIFIED) -> None:
		for item in values:
			self.append(item, doctype)

	@override
	def append(self, value, doctype=UNSPECIFIED) -> None:
		for entry in _core.filters_entries(value, doctype):
			super().append(entry)

	def optimize(self) -> None:
		self[:] = _core.filters_optimized(self)

	@override
	def __str__(self) -> str:
		if not self:
			return "Filters()"
		lines = "\n".join(f"  {entry}" for entry in self)
		return f"Filters(\n{lines}\n)"


type FilterSignature = Filters | FilterTuple | Mapping | Sequence
