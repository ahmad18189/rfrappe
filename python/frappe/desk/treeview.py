"""frappe:frappe/desk/treeview.py: `make_tree_args`, in Rust (`rust:desk`, BOT-03 batch 5a). The
whitelisted tree calls are not built."""

from frappe import _core


def make_tree_args(**kwarg):
	"""treeview.py:81-96."""
	return _core.treeview_make_tree_args(kwarg)


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise NotImplementedError(f"frappe.desk.treeview.{name} is not implemented in RFrappe yet")
