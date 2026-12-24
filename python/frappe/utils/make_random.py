"""`frappe.utils.make_random` (frappe:frappe/utils/make_random.py): `get_random`, in Rust
(`rust:utils_misc`, BOT-03 batch 1b), which the apps' demo and test code calls. The rest of the
module fails visibly."""

from frappe import _core


def get_random(doctype: str, filters: dict | None = None, doc: bool = False):
	"""make_random.py:36-53. The filter values are not escaped, as in stock: never for request data."""
	return _core.random_get_random(doctype, filters, doc)


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise NotImplementedError(f"frappe.utils.make_random.{name} is not implemented in RFrappe yet")
