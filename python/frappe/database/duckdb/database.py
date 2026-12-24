"""frappe:frappe/database/duckdb/database.py: which copy of a DocType a snapshot report would read
(`rust:report_doc`, BOT-03 batch 5d, decision 0009 D). DuckDB itself is not built."""

from frappe import _core


def get_latest_sync(doctype: str | None = None):
	"""database.py:89-93. None without a complete sync, as in stock; the file is not opened."""
	return _core.duckdb_get_latest_sync(doctype)


def get_latest_complete_sync(doctype: str):
	"""database.py:96-109."""
	return _core.duckdb_get_latest_complete_sync(doctype)


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise NotImplementedError(f"frappe.database.duckdb.database.{name} is not implemented in RFrappe yet")
