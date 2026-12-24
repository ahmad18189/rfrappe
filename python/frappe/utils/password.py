"""`frappe.utils.password` (frappe:frappe/utils/password.py): the `__Auth` table, passlib's hashes
and the Fernet cipher (BOT-03 batch 1b). Each function is one call into the Rust kernel, which
calls the module's others back by name."""

from passlib.context import CryptContext

from frappe import _core
from frappe.query_builder import Table
from frappe.utils import cstr, encode  # noqa: F401

Auth = Table("__Auth")

# passlib's own algorithm, called where stock calls it (password.py:15-20).
passlibctx = CryptContext(
	schemes=[
		"pbkdf2_sha256",
		"argon2",
	],
)


def get_decrypted_password(doctype, name, fieldname="password", raise_exception=True):
	"""password.py:23-48."""
	return _core.password_get_decrypted_password(doctype, name, fieldname, raise_exception)


def set_encrypted_password(doctype, name, pwd, fieldname="password"):
	"""password.py:51-76."""
	_core.password_set_encrypted_password(doctype, name, pwd, fieldname)


def remove_encrypted_password(doctype, name, fieldname="password"):
	"""password.py:79-80."""
	_core.password_remove_encrypted_password(doctype, name, fieldname)


def has_password(user: str) -> bool:
	"""password.py:83-97."""
	return _core.password_has_password(user)


def check_password(user, pwd, doctype="User", fieldname="password", delete_tracker_cache=True):
	"""password.py:100-130: the user's stored name, or frappe.AuthenticationError."""
	return _core.password_check_password(user, pwd, doctype, fieldname, delete_tracker_cache)


def delete_login_failed_cache(user):
	"""password.py:133-134."""
	_core.password_delete_login_failed_cache(user)


def update_password(user, pwd, doctype="User", fieldname="password", logout_all_sessions=False):
	"""password.py:137-177."""
	_core.password_update_password(user, pwd, doctype, fieldname, logout_all_sessions)


def delete_all_passwords_for(doctype, name):
	"""password.py:180-185."""
	_core.password_delete_all_passwords_for(doctype, name)


def rename_password(doctype, old_name, new_name):
	"""password.py:188-192."""
	_core.password_rename_password(doctype, old_name, new_name)


def rename_password_field(doctype, old_fieldname, new_fieldname):
	"""password.py:195-198."""
	_core.password_rename_password_field(doctype, old_fieldname, new_fieldname)


def encrypt(txt, encryption_key=None):
	"""password.py:206-215."""
	return _core.password_encrypt(txt, encryption_key)


def decrypt(txt, encryption_key=None, key: str | None = None):
	"""password.py:218-237."""
	return _core.password_decrypt(txt, encryption_key, key)


def fernet_decrypt(encryption_key, txt, key=None):
	"""`decrypt` as Rust's API-key check calls it (serve.rs)."""
	return decrypt(txt, encryption_key, key)


def get_encryption_key():
	"""password.py:240-251."""
	return _core.password_get_encryption_key()


def get_password_reset_limit():
	"""password.py:254-259."""
	return _core.password_get_password_reset_limit()


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise NotImplementedError(f"frappe.utils.password.{name} is not implemented in RFrappe yet")
