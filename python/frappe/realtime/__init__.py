"""frappe:frappe/realtime/__init__.py: the names of the rooms (BOT-03 batch 6b2). `publish_realtime` and
`publish_progress` are `frappe`'s own (batch 5c); the publishers named after a room, the calls of the realtime
server and its handlers are not built."""

from frappe import publish_progress, publish_realtime  # noqa: F401
from frappe.utils.data import cstr


def get_doctype_room(doctype):
	return f"doctype:{doctype}"


def get_doc_room(doctype, docname):
	return f"doc:{doctype}/{cstr(docname)}"


def get_user_room(user):
	return f"user:{user}"


def get_site_room():
	return "all"


def get_task_progress_room(task_id):
	return f"task_progress:{task_id}"


def get_website_room():
	return "website"


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise NotImplementedError(f"frappe.realtime.{name} is not implemented in RFrappe yet")
