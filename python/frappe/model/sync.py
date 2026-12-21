"""`frappe.model.sync` (frappe:frappe/model/sync.py): the two readers apps call, in Rust
(`rust:sync`). Syncing DocTypes and fixtures (`sync_all`, `sync_for`) is not built."""

from frappe import _core

IMPORTABLE_DOCTYPES = list(_core.sync_importable_doctypes)
APP_ROOTED_DOCTYPES = list(_core.sync_app_rooted_doctypes)


def get_doc_files(files, start_path, doctypes=None):
	"""sync.py:177-218."""
	return _core.sync_get_doc_files(files, start_path, doctypes)


def create_entity_file_map(entities):
	"""sync.py:351-376."""
	return _core.sync_create_entity_file_map(entities)


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise NotImplementedError(f"frappe.model.sync.{name} is not implemented in RFrappe yet")
