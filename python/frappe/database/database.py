"""frappe:frappe/database/database.py: `Database` is Rust's (`frappe._core.Database`): the
connection's lease, its transaction state and the statement path (decision 0001, ARC-01). This
class adds stock's class constants; `savepoint` is stock's context manager over it."""

import random
import string
from contextlib import contextmanager

import frappe
from frappe import _core


class Database(_core.Database):
	"""frappe:frappe/database/database.py:86-139."""

	VARCHAR_LEN = 140
	MAX_COLUMN_LENGTH = 64

	OPTIONAL_COLUMNS = ("_user_tags", "_comments", "_assign", "_liked_by")
	DEFAULT_SHORTCUTS = ("_Login", "__user", "_Full Name", "Today", "__today", "now", "Now")
	STANDARD_VARCHAR_COLUMNS = ("name", "owner", "modified_by")
	DEFAULT_COLUMNS = ("name", "creation", "modified", "modified_by", "owner", "docstatus", "idx")
	CHILD_TABLE_COLUMNS = ("parent", "parenttype", "parentfield")

	class InvalidColumnName(frappe.ValidationError):
		pass

	def set_execution_timeout(self, seconds: float):
		"""frappe:frappe/database/mariadb/database.py:126-127."""
		self.sql("set session max_statement_time = %s", float(seconds))

	def get_execution_timeout(self) -> float:
		"""frappe:frappe/database/mariadb/database.py:129-130."""
		return self.sql("select @@session.max_statement_time")[0][0]

	@contextmanager
	def execution_timeout(self, seconds: float):
		"""database.py:171-179: apply an execution timeout inside the block, then restore the
		previous one."""
		previous_timeout = self.get_execution_timeout()
		self.set_execution_timeout(seconds)
		try:
			yield
		finally:
			self.set_execution_timeout(previous_timeout)

	def multisql(self, sql_dict, values=(), **kwargs):
		"""database.py:1492-1498. RFrappe serves MariaDB only."""
		return self.sql(sql_dict.get("mariadb") or sql_dict.get("*"), values, **kwargs)


@contextmanager
def savepoint(catch: type | tuple[type, ...] = Exception):
	"""frappe:frappe/database/database.py:1650-1673."""
	try:
		savepoint = "".join(random.sample(string.ascii_lowercase, 10))
		frappe.db.savepoint(savepoint)
		yield  # control back to calling function
	except catch:
		frappe.db.rollback(save_point=savepoint)
	else:
		frappe.db.release_savepoint(savepoint)
