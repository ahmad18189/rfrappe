"""`frappe.utils.scheduler` (frappe:frappe/utils/scheduler.py): whether a site's scheduler runs
(BOT-03 batch 1b), decided by Rust. The scheduler process is not built: `start_scheduler` and every
other name of the module fail visibly."""

import os

from frappe import _core


def cprint(*args, **kwargs):
	"""scheduler.py:26-32: prints only when the process has a terminal."""
	try:
		os.get_terminal_size()
		print(*args, **kwargs)
	except Exception:
		pass


def is_scheduler_inactive(verbose=True) -> bool:
	"""scheduler.py:153-167."""
	return _core.scheduler_is_scheduler_inactive(verbose)


def is_scheduler_disabled(verbose=True) -> bool:
	"""scheduler.py:170-180."""
	return _core.scheduler_is_scheduler_disabled(verbose)


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise NotImplementedError(f"frappe.utils.scheduler.{name} is not implemented in RFrappe yet")
