"""frappe:frappe/deferred_insert.py: rows a read-only request puts aside in Redis, for the scheduled
`save_to_db` to insert. The queue's key and text are stock's, so stock's scheduler empties it;
`save_to_db` itself is not built (BOT-03 batch 5c)."""

import frappe
from frappe import _core

queue_prefix = "insert_queue_for_"


def deferred_insert(doctype: str, records):
	"""deferred_insert.py:15-25."""
	return _core.deferred_insert(doctype, records)


def insert_record(record, doctype: str):
	"""deferred_insert.py:55-66."""
	try:
		record.update({"doctype": doctype})
		doc = frappe.get_doc(record)
		doc.flags.keep_user_and_timestamp = True
		doc.insert()
		return True
	except (frappe.QueryDeadlockError, frappe.QueryTimeoutError, NotImplementedError):
		raise
	except Exception as e:
		frappe.logger().error(f"Error while inserting deferred {doctype} record: {e}")
		return False


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise NotImplementedError(f"frappe.deferred_insert.{name} is not implemented in RFrappe yet")
