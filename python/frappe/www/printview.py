"""`frappe.www.printview` (frappe:frappe/www/printview.py): the columns of a table that a print shows,
which scripts and templates ask for, and the right to print a document (BOT-03 batch 1c). The rest of
printing is not built.
"""

from frappe import _core
from frappe.core.doctype.document_share_key.document_share_key import is_expired  # noqa: F401  (validate_key)
from frappe.utils import strip_html  # noqa: F401  (column_has_value reads strip_html here)


def is_visible(df, doc):
	"""frappe:frappe/www/printview.py:811-819."""
	return _core.printview_is_visible(df, doc)


def get_visible_columns(data, table_meta, df):
	"""frappe:frappe/www/printview.py:1026-1054."""
	return _core.printview_get_visible_columns(data, table_meta, df)


def column_has_value(data, fieldname, col_df):
	"""frappe:frappe/www/printview.py:1057-1075."""
	return _core.printview_column_has_value(data, fieldname, col_df)


def validate_print_permission(doc) -> None:
	"""frappe:frappe/www/printview.py:612-626."""
	_core.printview_validate_print_permission(doc)


def validate_key(key: str, doc) -> None:
	"""frappe:frappe/www/printview.py:654-666: raises LinkExpired, or answers False for a key that is not
	this document's."""
	return _core.printview_validate_key(key, doc)


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise NotImplementedError(f"{__name__}.{name} is not implemented in RFrappe yet")
