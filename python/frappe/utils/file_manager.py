"""`frappe.utils.file_manager` (frappe:frappe/utils/file_manager.py): `is_safe_path`, which
`File.get_full_path` asks (BOT-03 batch 1b). The rest of the module is batch 1c and fails visibly."""

from frappe import _core


def is_safe_path(path: str) -> bool:
	"""file_manager.py:440-449."""
	return _core.file_is_safe_path(path)


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise NotImplementedError(f"frappe.utils.file_manager.{name} is not implemented in RFrappe yet")
