"""frappe:frappe/database/mariadb/database.py: the PyMySQL `Database` (deprecated in stock, chosen
by `use_mysqlclient: 0`). The methods are Rust's (`frappe._core.Database`); this module keeps
stock's class layout and the driver's own objects."""

import pymysql
from pymysql.constants import FIELD_TYPE
from pymysql.converters import conversions, escape_string

from frappe import _core
from frappe.database.database import Database
from frappe.utils import UnicodeWithAttrs, get_datetime


class MariaDBExceptionUtil:
	"""frappe:frappe/database/mariadb/database.py:18-110."""

	ProgrammingError = pymysql.ProgrammingError
	TableMissingError = pymysql.ProgrammingError
	OperationalError = pymysql.OperationalError
	InternalError = pymysql.InternalError
	SQLError = pymysql.ProgrammingError
	DataError = pymysql.DataError
	InterfaceError = pymysql.InterfaceError

	# match ER_SEQUENCE_RUN_OUT - https://mariadb.com/kb/en/mariadb-error-codes/
	SequenceGeneratorLimitExceeded = pymysql.OperationalError
	SequenceGeneratorLimitExceeded.errno = 4084


class MariaDBConnectionUtil:
	"""frappe:frappe/database/mariadb/database.py:113-168."""

	_driver = "pymysql"

	@staticmethod
	def _connect(settings):
		return pymysql.connect(**settings)


class MariaDBDatabase(MariaDBConnectionUtil, MariaDBExceptionUtil, Database):
	"""frappe:frappe/database/mariadb/database.py:171-590."""

	REGEX_CHARACTER = "regexp"
	CONVERSION_MAP = conversions | {
		FIELD_TYPE.NEWDECIMAL: float,
		FIELD_TYPE.DATETIME: get_datetime,
		UnicodeWithAttrs: escape_string,
	}
	default_port = "3306"
	MAX_ROW_SIZE_LIMIT = 65_535  # bytes

	escape = staticmethod(_core.escape_pymysql)
