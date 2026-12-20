"""The cipher of `frappe.utils.password` (frappe:frappe/utils/password.py:205-238): Fernet from
the `cryptography` package with the site's `encryption_key`. Reading `__Auth` is in Rust."""

from cryptography.fernet import Fernet, InvalidToken

import frappe


def fernet_decrypt(encryption_key, txt, key=None):
	"""`decrypt` (password.py:218-237): an invalid token is stock's ValidationError."""
	_ = frappe._
	try:
		return Fernet(encryption_key.encode()).decrypt(txt.encode()).decode()
	except InvalidToken:
		frappe.throw(
			(_("Failed to decrypt key {0}").format(key) + "<br><br>" if key else "")
			+ _("Encryption key is invalid! Please check site_config.json")
			+ "<br><br>"
			+ _(
				"If you have recently restored the site, you may need to copy the site_config.json containing the original encryption key."
			)
			+ "<br><br>"
			+ _(
				"Please visit https://frappecloud.com/docs/sites/migrate-an-existing-site#encryption-key for more information."
			),
		)


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise NotImplementedError(f"frappe.utils.password.{name} is not implemented in RFrappe yet")
