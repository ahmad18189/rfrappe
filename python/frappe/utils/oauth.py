"""`frappe.utils.oauth` (frappe:frappe/utils/oauth.py) as far as the link to a sign-in provider, in Rust
(`rust:oauth`, BOT-03 batch 1c). What happens when the user comes back is not built."""

import frappe
from frappe import _core
from frappe.utils.password import get_decrypted_password  # noqa: F401


class SignupDisabledError(frappe.PermissionError): ...


def build_oauth_url(base_url: str, url: str | None = None) -> str:
	"""oauth.py:23-46."""
	return _core.oauth_build_oauth_url(base_url, url)


def get_oauth2_providers() -> dict[str, dict]:
	"""oauth.py:49-80."""
	return _core.oauth_get_oauth2_providers()


def get_oauth_keys(provider: str) -> dict[str, str]:
	"""The client id and secret, from the site config or the Social Login Key (oauth.py:83-92)."""
	return _core.oauth_get_oauth_keys(provider)


OAUTH_LOGIN_FLOW_CACHE_PREFIX = "frappe_oauth_login"


def create_oauth_state(redirect_to: str | None) -> str:
	"""A single-use token that stands for this attempt to sign in (oauth.py:98-105)."""
	return _core.oauth_create_oauth_state(redirect_to)


def consume_oauth_state(state: str) -> str | None:
	"""oauth.py:108-118."""
	return _core.oauth_consume_oauth_state(state)


def get_oauth2_authorize_url(provider: str, redirect_to: str) -> str:
	"""oauth.py:121-136."""
	return _core.oauth_get_oauth2_authorize_url(provider, redirect_to)


def get_oauth2_flow(provider: str):
	"""oauth.py:139-151."""
	return _core.oauth_get_oauth2_flow(provider)


def get_redirect_uri(provider: str) -> str:
	"""oauth.py:154-165."""
	return _core.oauth_get_redirect_uri(provider)


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise NotImplementedError(f"frappe.utils.oauth.{name} is not implemented in RFrappe yet")
