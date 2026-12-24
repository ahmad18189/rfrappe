"""frappe:frappe/deferred_insert.py: rows a read-only request puts aside in Redis, for the scheduled
`save_to_db` to insert. The queue's key and text are stock's, so either side's scheduler empties it."""

import frappe
from frappe import _core
from frappe.utils import cstr

queue_prefix = "insert_queue_for_"


def deferred_insert(doctype: str, records):
	"""deferred_insert.py:15-25."""
	return _core.deferred_insert(doctype, records)


def save_to_db():
	"""deferred_insert.py:28-52."""
	return _core.deferred_insert_save_to_db()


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


def get_key_name(key: str) -> str:
	"""deferred_insert.py:69-70."""
	return cstr(key).split("|")[1]


def get_doctype_name(key: str) -> str:
	"""deferred_insert.py:73-74."""
	return cstr(key).split(queue_prefix)[1]


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise NotImplementedError(f"frappe.deferred_insert.{name} is not implemented in RFrappe yet")
