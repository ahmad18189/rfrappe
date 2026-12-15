"""Prototype `frappe` package over the Rust core (`frappe._core`).

Only what the G1 probes need exists: a context-local, site init, connect and
destroy, a `Database`, and a document insert. Importing this module opens no
connection and starts no thread, so it is safe to preload before fork.
"""

import json
import os
from contextvars import ContextVar

from werkzeug.local import LocalProxy

from frappe import _core
from frappe.exceptions import (
	DuplicateEntryError,
	ImplicitCommitError,
	TooManyWritesError,
	ValidationError,
)

__version__ = "0.0.0"

_context = ContextVar("frappe_local")


class Local:
	"""Attributes live in the current `contextvars` context, as in the reference
	(frappe:frappe/utils/local.py). Each thread and each request has its own."""

	def _values(self, create=False):
		try:
			return _context.get()
		except LookupError:
			if not create:
				raise
			values = {}
			_context.set(values)
			return values

	def __getattr__(self, name):
		try:
			return self._values()[name]
		except (LookupError, KeyError):
			raise AttributeError(name) from None

	def __setattr__(self, name, value):
		self._values(create=True)[name] = value

	def __delattr__(self, name):
		try:
			del self._values()[name]
		except (LookupError, KeyError):
			raise AttributeError(name) from None


local = Local()
db = LocalProxy(lambda: local.db)
conf = LocalProxy(lambda: local.conf)
flags = LocalProxy(lambda: local.flags)

# Prototype only: the reference resolves controllers by importing
# `<app>.<module>.doctype.<name>.<name>`.
controllers = {}


def _read_config(path):
	try:
		with open(path) as f:
			return json.load(f)
	except FileNotFoundError:
		return {}


def init(site, sites_path="."):
	"""Bind this context to a site. Site config overrides common config."""
	_context.set({})
	local.site = site
	local.sites_path = sites_path
	local.conf = _read_config(os.path.join(sites_path, "common_site_config.json")) | _read_config(
		os.path.join(sites_path, site, "site_config.json")
	)
	local.flags = {}


def connect():
	"""Open a connection for this context and bind it as `frappe.local.db`.

	Calling it again creates a second, independent `Database`; the caller keeps
	the first one and may rebind `frappe.local.db` to either.
	"""
	import pymysql

	config = local.conf
	connection = pymysql.connect(
		host=config.get("db_host", "127.0.0.1"),
		port=int(config.get("db_port", 3306)),
		user=config.get("db_user") or config["db_name"],
		password=config["db_password"],
		database=config["db_name"],
		charset="utf8mb4",
		use_unicode=True,
	)
	local.db = _core.Database(connection)


def destroy():
	"""Close this context's database and drop the context."""
	database = getattr(local, "db", None)
	if database is not None:
		database.close()
	_context.set({})


def get_doc(data):
	from frappe.model.document import Document

	return controllers.get(data["doctype"], Document)(data)
