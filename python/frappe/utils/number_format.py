"""`frappe.utils.number_format` (frappe:frappe/utils/number_format.py): the map comes from Rust
(`frappe_core::utils::num::NUMBER_FORMAT_MAP`), in stock's order."""

from dataclasses import dataclass

from frappe import _core

NUMBER_FORMAT_MAP = dict(_core.utils.number_format_map())


@dataclass
class NumberFormat:
	precision: int
	decimal_separator: str
	thousands_separator: str
	string: str

	@classmethod
	def from_string(cls, number_format: str) -> "NumberFormat":
		decimal_separator, thousands_separator, precision = NUMBER_FORMAT_MAP[number_format]
		return NumberFormat(
			precision=precision,
			decimal_separator=decimal_separator,
			thousands_separator=thousands_separator,
			string=number_format,
		)

	def __str__(self) -> str:
		return self.string
