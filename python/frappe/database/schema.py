"""frappe:frappe/database/schema.py: column names and definitions. The table sync (`DBTable`,
`DbColumn`, schema.py:23-398) is not built yet."""

import re

import frappe
from frappe import _core

SPECIAL_CHAR_PATTERN = re.compile(r"[\W]", flags=re.UNICODE)  # schema.py:9

CONFIGURABLE_DECIMAL_TYPES = ("Currency", "Float", "Percent")
DEFAULT_DECIMAL_LENGTH = 21
DEFAULT_DECIMAL_PRECISION = 9
MAX_DECIMAL_LENGTH = 65


class InvalidColumnName(frappe.ValidationError):
	pass


def validate_column_name(n):
	"""schema.py:400-409."""
	return _core.db_validate_column_name(n)


def validate_column_length(fieldname):
	"""schema.py:412-414."""
	return _core.db_validate_column_length(fieldname)


def get_definition(fieldtype, precision=None, length=None, *, options=None, duckdb=False):
	"""schema.py:417-473; the DuckDB map is batch 2c."""
	return _core.db_get_definition(fieldtype, precision, length, options, duckdb)


def add_column(doctype, column_name, fieldtype, precision=None, length=None, default=None, not_null=False):
	"""schema.py:476-498 (BOT-03 batch 5b): commits, then ALTER TABLE ... ADD COLUMN IF NOT EXISTS."""
	return _core.db_add_column(doctype, column_name, fieldtype, precision, length, default, not_null)
