"""Site configuration (BOT-05, decision 0004).

Rust reads and merges the files and the environment, decides whether the site exists and keeps
stock's request cache; this module keeps stock's signatures, runs the `extra_config` hooks (app
code) and raises stock's own exceptions when a file cannot be read.
"""

import importlib
import json
import os
import traceback

import frappe
from frappe import _core


def _secho_red(message):
	from frappe.utils.bench_helper import _secho_red

	_secho_red(message)


def _run_extra_config(config):
	"""frappe:frappe/config.py:94-104."""
	extra_config = config.get("extra_config")
	if isinstance(extra_config, str):
		extra_config = [extra_config]
	for hook in extra_config:
		try:
			module, method = hook.rsplit(".", 1)
			config |= getattr(importlib.import_module(module), method)()
		except NotImplementedError:
			raise  # a hook that needs a part RFrappe has not built is not a failed hook
		except Exception:
			print(f"Config hook {hook} failed")
			traceback.print_exc()
	return config


def _reraise(error):
	"""Read the file Rust could not read the way stock does, to raise stock's exception."""
	which, path, detail = error.args
	if which == "listing":
		os.listdir(path)
		raise error
	if which == "text":
		with open(path) as f:
			f.read()
		raise error
	if which == "site":
		_secho_red(f"{frappe.local.site}/site_config.json is invalid")
	else:
		_secho_red("common_site_config.json is invalid")
	try:
		with open(path) as f:
			json.load(f)
	except Exception as e:
		print(e)
		raise
	raise NotImplementedError(f"{path}: RFrappe cannot read {detail or 'this file'} yet")


def get_site_config(sites_path=None, site_path=None, cached=False):
	"""Return `site_config.json` combined with `sites/common_site_config.json`
	(frappe:frappe/config.py:19-30)."""
	sites_path = sites_path or getattr(frappe.local, "sites_path", ".")
	site_path = site_path or getattr(frappe.local, "site_path", None)
	common_dir = sites_path or getattr(frappe.local, "sites_path", ".")
	site = getattr(frappe.local, "site", None)
	try:
		flags = frappe.local.flags
	except AttributeError:
		new_site = None
	else:
		new_site = bool(flags.new_site)
	try:
		return _core.get_site_config(
			str(sites_path or ""),
			str(common_dir),
			str(site_path or ""),
			site=site,
			new_site=new_site,
			listing_path=str(getattr(frappe.local, "sites_path", None) or "."),
			cached=cached,
			run_extra=_run_extra_config,
		)
	except _core.FileReadError as error:
		_reraise(error)


def get_common_site_config(sites_path=None, cached=False):
	"""Return common site config as dictionary (frappe:frappe/config.py:109-120)."""
	sites_path = sites_path or getattr(frappe.local, "sites_path", ".")
	try:
		return _core.get_common_site_config(
			str(sites_path), site=getattr(frappe.local, "site", None), cached=cached
		)
	except _core.FileReadError as error:
		_reraise(error)


def clear_site_config_cache():
	_core.clear_site_config_cache()


def get_conf(site=None):
	"""frappe:frappe/config.py:158-169."""
	if hasattr(frappe.local, "conf"):
		return frappe.local.conf

	sites_path = os.environ.get("SITES_PATH", ".")

	if site:
		with frappe.init_site(site):
			return frappe.local.conf
	else:
		return get_common_site_config(sites_path)
