"""frappe:frappe/model/db_query.py: `get_order_by`, in Rust (`rust:desk`, BOT-03 batch 5a). The
legacy `DatabaseQuery` and the rest of the module are not built."""

from frappe import _core


def get_order_by(doctype, meta):
	"""db_query.py:1382-1403."""
	return _core.db_query_get_order_by(doctype, meta)


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise NotImplementedError(f"frappe.model.db_query.{name} is not implemented in RFrappe yet")
