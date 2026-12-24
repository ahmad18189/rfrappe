"""frappe:frappe/database/utils.py, the names batch 2a needs."""

from frappe import _core

Query = str
QueryValues = tuple | list | dict | None
FilterValue = str | int | bool

# utils.py:20-28.
EmptyQueryValues = _core.EmptyQueryValues
FallBackDateTimeStr = "0001-01-01 00:00:00.000000"
DefaultOrderBy = "KEEP_DEFAULT_ORDERING"
NestedSetHierarchy = (
	"ancestors of",
	"descendants of",
	"not ancestors of",
	"not descendants of",
	"descendants of (inclusive)",
)


def get_query_type(query: str) -> str:
	"""utils.py:88-89."""
	return _core.db_query_type(query)


def is_query_type(query: str, query_type: str | tuple[str, ...]) -> bool:
	"""utils.py:92-93."""
	return get_query_type(query).startswith(query_type)


CommitAfterResponseManager = _core.CommitAfterResponseManager


def commit_after_response(func):
	"""utils.py:220-239 (decision 0007, C)."""
	return _core.db_commit_after_response(func)


def drop_index_if_exists(table: str, index: str):
	"""utils.py:242-265."""
	return _core.db_drop_index_if_exists(table, index)
