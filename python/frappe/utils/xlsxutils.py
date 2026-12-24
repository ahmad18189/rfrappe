"""`frappe.utils.xlsxutils` (frappe:frappe/utils/xlsxutils.py): writing and reading Excel files
(BOT-03 batch 1b). What a sheet gets and how it is styled is Rust's (`rust:xlsx`); the workbooks are
xlsxwriter's, openpyxl's and xlrd's, called as stock calls them. `build_xlsx_response` needs
`frappe.desk.utils.provide_binary_file` and fails visibly until that is built."""

import re
from dataclasses import dataclass
from dataclasses import field as dataclass_field
from io import BytesIO
from typing import Any, ClassVar, Literal

import xlrd  # noqa: F401  (stock's import time: xlrd keeps sys.stdout as its log)
import xlsxwriter

import frappe
from frappe import _, _core  # noqa: F401
from frappe.core.utils import html2text  # noqa: F401
from frappe.utils import cint  # noqa: F401
from frappe.utils.csvutils import FORMULA_TRIGGER_CHARS  # noqa: F401
from frappe.utils.data import get_currency_precision  # noqa: F401
from frappe.utils.html_utils import unescape_html  # noqa: F401

ILLEGAL_CHARACTERS_RE = re.compile(
	r"[\000-\010]|[\013-\014]|[\016-\037]|\uFEFF|\uFFFE|\uFFFF|[\uD800-\uDFFF]"
)

# as required by XLSXWriter
INVALID_SHEET_NAME_RE = re.compile(r"[\[\]:*?/\\]")
MAX_SHEET_NAME_LENGTH = 31

_FIELDTYPES = _core.model_constants()


@dataclass(slots=True)
class XLSXMetadata:
	"""xlsxutils.py:33-81: what a report's sheet holds, by 0-based index."""

	column_map: dict[int, dict] = dataclass_field(default_factory=dict)
	row_map: dict[int, dict | list] = dataclass_field(default_factory=dict)
	applied_filters_map: dict[int, list] = dataclass_field(default_factory=dict)

	has_total_row: bool = False
	has_indentation: bool = False

	# optional
	report_name: str = ""
	filters: dict = dataclass_field(default_factory=dict)

	def get_column(self, fieldname: str) -> dict | None:
		return _core.xlsx_metadata_get_column(self, fieldname)

	def get_header_index(self) -> int:
		return _core.xlsx_metadata_get_header_index(self)

	def get_first_row_index(self) -> int:
		return _core.xlsx_metadata_get_row_index(self, "min")

	def get_last_row_index(self) -> int:
		return _core.xlsx_metadata_get_row_index(self, "max")


class XLSXStyleBuilder:
	"""xlsxutils.py:84-440: `result` holds the styles and, by column, row and cell, their IDs.
	Apps subclass it, so each step calls the next through `self`, as in stock."""

	RIGHT_ALIGN_FIELDTYPES: ClassVar[set[str]] = {
		*_FIELDTYPES["numeric_fieldtypes"],
		*_FIELDTYPES["datetime_fields"],
		"Rating",
	}

	def __init__(self, metadata: XLSXMetadata, default_styling: bool = True):
		_core.xlsx_builder_init(self, metadata, default_styling)

	def _register_common_styles(self):
		_core.xlsx_builder_register_common_styles(self)

	def register_style(self, style: dict) -> int:
		return _core.xlsx_builder_register_style(self, style)

	def style_column(self, col_idx: int, style_id: int):
		return _core.xlsx_builder_add(self, "column_styles", col_idx, style_id)

	def style_row(self, row_idx: int, style_id: int):
		return _core.xlsx_builder_add(self, "row_styles", row_idx, style_id)

	def style_cell(self, row_idx: int, col_idx: int, style_id: int):
		return _core.xlsx_builder_add(self, "cell_styles", (row_idx, col_idx), style_id)

	def apply_default_styles(self, currency_formatting: bool = True):
		return _core.xlsx_builder_apply_default_styles(self, currency_formatting)

	def style_header(self):
		return _core.xlsx_builder_style_header(self)

	def style_filters(self):
		return _core.xlsx_builder_style_filters(self)

	def apply_indentations(self, col_idx: int = 0, field: str = "indent", pt: int = 2):
		return _core.xlsx_builder_apply_indentations(self, col_idx, field, pt)

	def style_total_row(self):
		return self.style_row(self.last_row_index, self.bold_style_id)

	def apply_default_fieldtype_formats(self, currency_formatting: bool = True):
		return _core.xlsx_builder_apply_default_fieldtype_formats(self, currency_formatting)

	def apply_currency_fieldtype_formats(self):
		return _core.xlsx_builder_apply_currency_fieldtype_formats(self)

	@staticmethod
	def _get_currency_symbol_info(currency: str | None) -> tuple[str, bool]:
		return _core.xlsx_currency_symbol_info(currency)

	@staticmethod
	def _build_currency_format(
		format_string: str,
		currency_symbol: str | None = None,
		symbol_on_right: bool = False,
	) -> str:
		return _core.xlsx_build_currency_format(format_string, currency_symbol, symbol_on_right)

	@staticmethod
	def get_number_format(
		fieldtype: Literal["Currency", "Float", "Percent"],
		currency: str | None = None,
	) -> str:
		return _core.xlsx_get_number_format(fieldtype, currency)

	@staticmethod
	def _build_number_format(thousands_sep: str, precision: int = 0) -> str:
		return _core.xlsx_build_number_format(thousands_sep, precision)

	@staticmethod
	def get_date_format() -> str:
		return frappe.get_system_settings("date_format")

	@staticmethod
	def get_time_format() -> str:
		return frappe.get_system_settings("time_format")

	@staticmethod
	def get_datetime_format() -> str:
		return _core.xlsx_get_datetime_format()


def get_default_xlsx_styles(
	columns: list[dict],
	data: list[list | dict],
	applied_filters: list[list] | None = None,
	*,
	has_total_row: bool = False,
	has_indentation: bool = False,
	currency_formatting: bool = True,
) -> dict:
	"""xlsxutils.py:443-478."""
	return _core.xlsx_get_default_styles(
		columns, data, applied_filters, has_total_row, has_indentation, currency_formatting
	)


def make_xlsx(
	data: list[list[Any]],
	sheet_name: str,
	wb: xlsxwriter.Workbook | None = None,
	column_widths: list[int] | None = None,
	styles: dict | None = None,
) -> BytesIO | None:
	"""xlsxutils.py:482-636: the file, or None when the sheet went into the caller's workbook."""
	return _core.xlsx_make_xlsx(data, sheet_name, wb, column_widths, styles)


def get_sanitized_sheet_name(name: str) -> str:
	"""xlsxutils.py:640-641."""
	return _core.xlsx_get_sanitized_sheet_name(name)


def handle_html(data: str) -> str:
	"""xlsxutils.py:644-657."""
	return _core.xlsx_handle_html(data)


def read_xlsx_file_from_attached_file(file_url=None, fcontent=None, filepath=None, *, read_only=False):
	"""xlsxutils.py:660-680."""
	return _core.xlsx_read_xlsx(file_url, fcontent, filepath, read_only)


def read_xls_file_from_attached_file(content):
	"""xlsxutils.py:683-687."""
	return _core.xlsx_read_xls(content)


def build_xlsx_response(data, filename, styles: dict | None = None):
	"""xlsxutils.py:690-693."""
	_core.xlsx_build_response(data)
