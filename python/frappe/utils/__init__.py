"""The parts of `frappe.utils` that site context needs (BOT-05). The rest of stock's module is
not here yet; an import of a missing name fails visibly."""

import functools

import frappe
from frappe import _core


def get_sites(sites_path=None):
	"""Folders of the sites path that hold `site_config.json`, symlinks left out, sorted
	(frappe:frappe/utils/__init__.py:815-831). Rust decides; a listing error is stock's own."""
	if not sites_path:
		sites_path = getattr(frappe.local, "sites_path", None) or "."
	try:
		return _core.get_sites(str(sites_path))
	except _core.FileReadError:
		import os

		os.listdir(sites_path)
		raise


@functools.lru_cache
def get_site_name(hostname):
	"""The host up to its first colon (frappe:frappe/utils/__init__.py:700-702)."""
	return _core.request_site(None, None, hostname)
