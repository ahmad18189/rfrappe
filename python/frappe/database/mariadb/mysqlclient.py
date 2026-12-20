"""frappe:frappe/database/mariadb/mysqlclient.py: the mysqlclient `Database`. The methods are
Rust's (`frappe._core.Database`); this module keeps stock's class layout and the driver's own
objects, which stock names here (exception classes, conversions)."""

import datetime

import MySQLdb
from MySQLdb.constants import FIELD_TYPE
from MySQLdb.converters import conversions

from frappe import _core
from frappe.database.database import Database
from frappe.utils import get_datetime


class MariaDBExceptionUtil:
	"""mysqlclient.py:16-109; the checks are Rust's (`frappe._core.Database.is_*`)."""

	ProgrammingError = MySQLdb.ProgrammingError
	TableMissingError = MySQLdb.ProgrammingError
	OperationalError = MySQLdb.OperationalError
	InternalError = MySQLdb.InternalError
	SQLError = MySQLdb.ProgrammingError
	DataError = MySQLdb.DataError
	InterfaceError = MySQLdb.InterfaceError

	# match SEQUENCE_RUN_OUT - https://mariadb.com/kb/en/mariadb-error-codes/
	SequenceGeneratorLimitExceeded = MySQLdb.OperationalError


class MariaDBConnectionUtil:
	"""mysqlclient.py:112-166: the settings are Rust's; the driver opens the connection."""

	_driver = "mysqlclient"

	@staticmethod
	def _connect(settings):
		return MySQLdb.connect(**settings)


class MariaDBDatabase(MariaDBConnectionUtil, MariaDBExceptionUtil, Database):
	"""mysqlclient.py:198-581."""

	REGEX_CHARACTER = "regexp"
	CONVERSION_MAP = conversions | {
		FIELD_TYPE.NEWDECIMAL: float,
		FIELD_TYPE.DATETIME: get_datetime,
		dict: _core.escape_dict,
		frozenset: _core.escape_frozenset,
		datetime.timedelta: _core.escape_timedelta,  # not handled as desired by MySQLdb
		# no need to specify UnicodeWithAttrs, as it subclasses str - which is handled
	}
	default_port = "3306"
	MAX_ROW_SIZE_LIMIT = 65_535  # bytes
