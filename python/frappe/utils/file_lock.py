"""frappe:frappe/utils/file_lock.py: the weak file locks behind `Document.lock`
(`rust:bulk_update`, BOT-03 batch 5c)."""

from frappe import _core, get_site_path  # noqa: F401

LOCKS_DIR = "locks"


class LockTimeoutError(Exception):
	pass


def create_lock(name):
	"""file_lock.py:25-37."""
	return _core.file_lock_create(name)


def lock_exists(name):
	"""file_lock.py:40-42."""
	return _core.file_lock_exists(name)


def lock_age(name) -> float:
	"""file_lock.py:45-47."""
	return _core.file_lock_age(name)


def check_lock(path, timeout=600):
	"""file_lock.py:50-55."""
	return _core.file_lock_check(path, timeout)


def delete_lock(name):
	"""file_lock.py:58-64."""
	return _core.file_lock_delete(name)


def get_lock_path(name):
	"""file_lock.py:67-68."""
	return _core.file_lock_path(name)


def release_document_locks():
	"""file_lock.py:71-74."""
	return _core.file_lock_release_document_locks()
