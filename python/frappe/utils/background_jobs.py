"""`frappe.utils.background_jobs` (frappe:frappe/utils/background_jobs.py). RQ's worker imports
`execute_job` and `truncate_failed_registry` from here by name, so these paths are part of the
payload stock writes; both are run by Rust."""

from frappe import _core

# RQ connection, one per process (background_jobs.py:47).
_redis_queue_conn = None


def enqueue(*args, **kwargs):
	return _core.enqueue(*args, **kwargs)


def execute_job(site, method, event, job_name, kwargs, user=None, is_async=True, retry=0):
	return _core.execute_job(site, method, event, job_name, kwargs, user=user, is_async=is_async, retry=retry)


def truncate_failed_registry(job, connection, type, value, traceback):
	return _core.truncate_failed_registry(job, connection, type, value, traceback)


def start_worker(queue=None, quiet=False, burst=False):
	return _core.start_worker(queue, quiet, burst)


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise NotImplementedError(f"frappe.utils.background_jobs.{name} is not implemented in RFrappe yet")
