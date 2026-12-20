"""The replacement `frappe` package over the Rust core (`frappe._core`).

What is here: package identity (ARC-02), the site context (BOT-05, decision 0004), a
`Database` and a document insert (the G1 probes). Everything else of stock's `frappe` is not here
yet, and fails visibly when used. Importing this module opens no connection and starts no
thread, so it is safe to preload before fork.
"""

import importlib
import json
import os
import sys
import warnings
from collections import defaultdict

from frappe import _core

# One provider only (ARC-02): refuse to run beside another frappe package or distribution.
try:
	_cwd = os.getcwd()
except OSError:
	_cwd = ""
_core.check_single_provider(os.path.dirname(os.path.abspath(__file__)), list(sys.path), _cwd)
del _cwd

from werkzeug.datastructures import Headers  # noqa: E402

from frappe.exceptions import *  # noqa: E402, F403
from frappe.exceptions import (  # noqa: E402
	DuplicateEntryError,
	ImplicitCommitError,
	TooManyWritesError,
	ValidationError,
)
from frappe.types import _dict  # noqa: E402
from frappe.utils.caching import request_cache  # noqa: E402
from frappe.utils.local import Local, LocalProxy, release_local  # noqa: E402

# The compatibility target, as stock reports it (frappe:frappe/__init__.py:58-59): CRM and Bench
# read it. The replacement build is `_core.IMPLEMENTATION_VERSION` and `build_info()`.
__version__ = "16.66.0"
__title__ = "Frappe Framework"

controllers = {}
lazy_controllers = {}
local = Local()
cache = None
client_cache = None
STANDARD_USERS = ("Guest", "Administrator")

in_test = False


def sbool(x):
	"""frappe:frappe/utils/data.py:1218-1239."""
	try:
		val = x.lower()
		if val in ("true", "1"):
			return True
		elif val in ("false", "0"):
			return False
		return x
	except Exception:
		return x


_dev_server = int(sbool(os.environ.get("DEV_SERVER", False)))

if _dev_server:
	warnings.simplefilter("always", DeprecationWarning)
	warnings.simplefilter("always", PendingDeprecationWarning)

db = local("db")
qb = local("qb")
conf = local("conf")
form_dict = local("form_dict")
form = form_dict
request = local("request")
job = local("job")
response = local("response")
session = local("session")
user = local("user")
flags = local("flags")

error_log = local("error_log")
debug_log = local("debug_log")
message_log = local("message_log")

lang = local("lang")


def build_info():
	"""The replacement build, its compatibility target and where this package was loaded from,
	reported apart from `__version__` (ARC-02)."""
	info = _core.build_info()
	info["provider"] = os.path.dirname(os.path.abspath(__file__))
	return info


class _NotYet:
	"""Stands where stock keeps an object RFrappe has not built yet; any use fails visibly."""

	def __init__(self, what):
		object.__setattr__(self, "_what", what)

	def __getattr__(self, name):
		raise NotImplementedError(f"{self._what} is not implemented in RFrappe yet (used: .{name})")

	def __call__(self, *args, **kwargs):
		raise NotImplementedError(f"{self._what} is not implemented in RFrappe yet")


def get_query_builder(db_type):
	return _NotYet(f"frappe.qb for {db_type}")


def init(site, sites_path=".", new_site=False, force=False, *, is_request=False, is_job=False):
	"""Initialize frappe for the current site. Reset thread locals `frappe.local`.

	Stock's steps and attribute order (frappe:frappe/__init__.py:144-226). Rust checks the site
	name, reads the config and builds the module map. The Redis connections are not made: RFrappe
	has no Redis layer yet, so `frappe.cache` stays None.
	"""
	if force:
		release_local(local)

	if getattr(local, "initialised", None):
		return

	if site and not _core.is_valid_site_name(site):
		raise ValueError(f"Invalid site name `{site}`")

	local.error_log = []
	local.message_log = []
	local.debug_log = []
	local.flags = _dict(
		{
			"currently_saving": [],
			"redirect_location": "",
			"in_install_db": False,
			"in_import": False,
			"in_test": in_test,
			"mute_messages": False,
			"ignore_links": False,
			"mute_emails": False,
			"has_dataurl": False,
			"new_site": new_site,
			"read_only": False,
		}
	)
	local.locked_documents = []
	local.test_objects = defaultdict(list)

	local.site = site
	local.site_name = site
	local.sites_path = sites_path
	site_path = os.path.join(sites_path, site)
	local.site_path = site_path
	local.all_apps = None

	local.request_ip = None
	local.response = _dict({"docs": []})
	local.response_headers = Headers()
	local.task_id = None

	from frappe.config import get_site_config

	local.conf = get_site_config(sites_path=sites_path, site_path=site_path, cached=is_request)
	local.lang = local.conf.lang or "en"

	local.module_app = None
	local.app_modules = None

	local.user = None
	local.user_perms = None
	local.role_permissions = {}
	local.valid_columns = {}
	local.new_doc_templates = {}

	local.request_cache = defaultdict(dict)
	local.jenv_restricted = None
	local.jenv_unrestricted = None
	local.jloader = None
	local.cache = {}
	local.form_dict = _dict()
	local.preload_assets = {"style": [], "script": [], "icons": []}
	local.session = _dict(user="Guest", data=_dict())
	local.dev_server = _dev_server
	local.qb = get_query_builder(local.conf.db_type)

	setup_module_map(include_all_apps=not (is_request or is_job or flags.in_migrate))

	local.initialised = True


def connect(site=None, db_name=None, set_admin_as_user=True):
	"""Connect to site database instance (frappe:frappe/__init__.py:229-280). No socket is opened
	until the first query."""
	if site:
		warnings.warn(
			"Calling frappe.connect with the site argument is deprecated and will be removed in next major version. "
			"Instead, explicitly invoke frappe.init(site) prior to calling frappe.connect(), if initializing the site is necessary.",
			DeprecationWarning,
			stacklevel=2,
		)
		init(site)

	if db_name:
		warnings.warn(
			"Calling frappe.connect with the db_name argument is deprecated and will be removed in next major version. "
			"Instead, explicitly invoke frappe.init(site) with the right config prior to calling frappe.connect(), if necessary.",
			DeprecationWarning,
			stacklevel=2,
		)

	conf = local.conf
	db_user = conf.db_user or db_name
	db_name_ = conf.db_name or db_name
	db_password = conf.db_password

	assert db_name_, "site must be fully initialized, db_name missing"

	if frappe.conf.db_type in ("mariadb", "postgres"):
		assert db_user, "site must be fully initialized, db_user missing"
		assert db_password, "site must be fully initialized, db_password missing"

	local.db = get_db(
		socket=conf.db_socket,
		host=conf.db_host,
		port=conf.db_port,
		user=db_user,
		password=db_password,
		cur_db_name=db_name_,
	)

	if set_admin_as_user:
		set_user("Administrator")


def get_db(socket=None, host=None, user=None, password=None, port=None, cur_db_name=None):
	"""A `Database` that connects on its first query. The driver is chosen as stock chooses it:
	mysqlclient unless the site sets `use_mysqlclient: 0`, then PyMySQL
	(frappe:frappe/database/__init__.py:61-95). Only MariaDB is here."""
	if conf.db_type != "mariadb":
		raise NotImplementedError(f"db_type {conf.db_type!r} is not implemented in RFrappe yet")
	settings = {
		"socket": socket,
		"host": host,
		"port": port,
		"user": user,
		"password": password,
		"database": cur_db_name,
	}
	opener = _connect_mysqlclient if conf.get("use_mysqlclient", 1) else _connect_pymysql
	return _core.Database(connector=lambda: opener(settings))


def connect_replica():
	"""frappe:frappe/__init__.py:283-313."""
	if hasattr(local, "replica_db") and hasattr(local, "primary_db"):
		return False

	user = local.conf.db_user
	password = local.conf.db_password
	port = local.conf.replica_db_port

	if local.conf.different_credentials_for_replica:
		user = local.conf.replica_db_user or local.conf.replica_db_name
		password = local.conf.replica_db_password

	local.replica_db = get_db(
		socket=None,
		host=local.conf.replica_host,
		port=port,
		user=user,
		password=password,
		cur_db_name=local.conf.db_name,
	)

	local.primary_db = local.db
	local.db = local.replica_db

	if hasattr(frappe.local, "_recorder"):
		raise NotImplementedError("the recorder is not implemented in RFrappe yet")

	return True


def _connect_mysqlclient(settings):
	"""The settings of frappe:frappe/database/mariadb/mysqlclient.py:129-165 and its conversions
	(:198-206) that the probes reach: decimals as float, dicts refused as parameters."""
	import MySQLdb
	from MySQLdb.constants import FIELD_TYPE
	from MySQLdb.converters import conversions

	def refuse_dict(obj, mapping=None):
		raise TypeError("dict can not be used as parameter")

	kwargs = {
		"user": settings["user"],
		"conv": conversions | {FIELD_TYPE.NEWDECIMAL: float, dict: refuse_dict},
		"charset": "utf8mb4",
		"use_unicode": True,
		"local_infile": False,
		"multi_statements": False,
		"database": settings["database"],
	}
	if settings["socket"]:
		kwargs["unix_socket"] = settings["socket"]
	else:
		kwargs["host"] = settings["host"]
		kwargs["port"] = int(settings["port"])
	if settings["password"]:
		kwargs["password"] = settings["password"]
	return MySQLdb.connect(**kwargs)


def _connect_pymysql(settings):
	"""The deprecated path: the settings of frappe:frappe/database/mariadb/database.py:132-168 and
	its conversion of decimals to float (:173-177)."""
	import pymysql
	from pymysql.constants import FIELD_TYPE
	from pymysql.converters import conversions

	kwargs = {
		"user": settings["user"],
		"conv": conversions | {FIELD_TYPE.NEWDECIMAL: float},
		"charset": "utf8mb4",
		"collation": "utf8mb4_unicode_ci",
		"use_unicode": True,
		"local_infile": False,
		"database": settings["database"],
	}
	if settings["socket"]:
		kwargs["unix_socket"] = settings["socket"]
	else:
		kwargs["host"] = settings["host"]
		kwargs["port"] = int(settings["port"])
	if settings["password"]:
		kwargs["password"] = settings["password"]
	return pymysql.connect(**kwargs)


class init_site:
	def __init__(self, site=None):
		"""If site is None, initialize it for empty site ('') to load common_site_config.json"""
		self.site = site or ""

	def __enter__(self):
		init(self.site)
		return local

	def __exit__(self, type, value, traceback):
		destroy()


def destroy():
	"""Closes connection and releases the local (frappe:frappe/__init__.py:329-335)."""
	try:
		if db:
			db.close()
	finally:
		release_local(local)


def set_user(username):
	"""Set current user (frappe:frappe/__init__.py:381-394)."""
	local.session.user = username
	local.session.sid = username
	local.cache = {}
	local.form_dict = _dict()
	local.jenv_restricted = None
	local.jenv_unrestricted = None
	local.session.data = _dict()
	local.role_permissions = {}
	local.new_doc_templates = {}
	local.user_perms = None


def get_module(modulename):
	return importlib.import_module(modulename)


def scrub(txt):
	"""`Sales Order` becomes `sales_order` (frappe:frappe/__init__.py:861-863)."""
	return ("" if txt is None else str(txt)).replace(" ", "_").replace("-", "_").lower()


def get_app_path(app_name, *joins):
	return get_pymodule_path(app_name, *joins)


def get_app_source_path(app_name, *joins):
	return get_app_path(app_name, "..", *joins)


def get_site_path(*joins):
	from os.path import join

	return join(local.site_path, *joins)


def get_pymodule_path(modulename, *joins):
	"""frappe:frappe/__init__.py:907-917: resource paths follow the import origin."""
	from os.path import abspath, dirname, join

	if "public" not in joins:
		joins = [scrub(part) for part in joins]

	return abspath(join(dirname(get_module(scrub(modulename)).__file__ or ""), *joins))


def get_module_list(app_name):
	return get_file_items(get_app_path(app_name, "modules.txt"))


def get_all_apps(with_internal_apps=True, sites_path=None):
	"""Get list of all apps via `sites/apps.txt` (frappe:frappe/__init__.py:925-941)."""
	if not sites_path:
		sites_path = local.sites_path
	site_path = local.site_path if with_internal_apps else ""
	try:
		apps = _core.all_apps(str(sites_path), str(site_path), with_internal_apps)
	except _core.FileReadError:
		read_file(os.path.join(sites_path, "apps.txt"))
		read_file(os.path.join(site_path, "apps.txt"))
		raise
	if apps is None:
		raise OSError(f"{os.path.join(sites_path, 'apps.txt').encode('utf-8')} Not Found")
	return apps


@request_cache
def get_installed_apps(*, _ensure_on_bench=False):
	"""frappe:frappe/__init__.py:944-963. The value is read from `tabDefaultValue` directly;
	stock reads it through its defaults cache, which RFrappe does not have yet."""
	if getattr(flags, "in_install_db", True):
		return []

	if not db:
		connect()

	rows = db.sql(
		"select defvalue from `tabDefaultValue` where parent=%s and defkey=%s order by creation",
		("__global", "installed_apps"),
	)
	installed = json.loads((rows[0][0] if rows else None) or "[]")

	if _ensure_on_bench:
		all_apps = get_all_apps()
		installed = [app for app in installed if app in all_apps]

	return installed


def _installed_apps_for_module_map():
	"""The site's installed apps, read through a connection of its own that is closed at once.

	Stock keeps the installed-app module map in its Redis client cache
	(frappe:frappe/__init__.py:1068-1070), so a request or job normally finds it there: no
	query, no `local.db`, and the user stays as it was. Only after the cache is cleared does
	stock fall back to `get_installed_apps()`, which binds `local.db` through `connect()` and so
	makes the user Administrator until the request authenticates. RFrappe has no Redis layer yet;
	it reads the value every time, the warm path's way (decision 0004).
	"""
	if getattr(flags, "in_install_db", True):
		return []
	database = get_db(
		socket=conf.db_socket,
		host=conf.db_host,
		port=conf.db_port,
		user=conf.db_user,
		password=conf.db_password,
		cur_db_name=conf.db_name,
	)
	try:
		rows = database.sql(
			"select defvalue from `tabDefaultValue` where parent=%s and defkey=%s order by creation",
			("__global", "installed_apps"),
		)
	finally:
		database.close()
	installed = json.loads((rows[0][0] if rows else None) or "[]")
	all_apps = get_all_apps()
	return [app for app in installed if app in all_apps]


def setup_module_map(include_all_apps=True):
	"""frappe:frappe/__init__.py:1060-1103, computed every time: stock keeps the map in Redis,
	which RFrappe does not have yet."""
	if include_all_apps:
		apps = get_all_apps(with_internal_apps=True)
	else:
		apps = _installed_apps_for_module_map()

	pairs = [(app, get_app_path(app, "modules.txt")) for app in apps]
	try:
		app_modules, module_app, clashes = _core.module_map(pairs)
	except _core.FileReadError as error:
		read_file(error.args[1])
		raise
	for module, first, second in clashes:
		warnings.warn(f"WARNING: module `{module}` found in apps `{first}` and `{second}`", stacklevel=1)

	local.app_modules = app_modules
	local.module_app = module_app


def get_file_items(path, raise_not_found=False, ignore_empty_lines=True):
	"""Return items from text file as a list. Ignore empty lines (frappe:frappe/__init__.py:1106-1120)."""
	content = read_file(path, raise_not_found=raise_not_found)
	if content:
		content = (content or "").replace("\ufeff", "").replace("\u200b", "").strip()
		return [
			p.strip() for p in content.splitlines() if (not ignore_empty_lines) or (p.strip() and not p.startswith("#"))
		]
	else:
		return []


def get_file_json(path):
	"""Read a file and return parsed JSON object."""
	with open(path) as f:
		return json.load(f)


def read_file(path, raise_not_found=False, as_base64=False):
	"""Open a file and return its content (frappe:frappe/__init__.py:1129-1148)."""
	if isinstance(path, str):
		path = path.encode("utf-8")

	if os.path.exists(path):
		if as_base64:
			import base64

			with open(path, "rb") as f:
				return base64.b64encode(f.read()).decode("utf-8")
		with open(path) as f:
			return f.read()
	elif raise_not_found:
		raise OSError(f"{path} Not Found")
	else:
		return None


def get_conf(site=None):
	from frappe.config import get_conf as _get_conf

	return _get_conf(site)


def get_doc(data):
	from frappe.model.document import Document

	return controllers.get(data["doctype"], Document)(data)


import frappe  # noqa: E402
import frappe.utils  # noqa: E402
