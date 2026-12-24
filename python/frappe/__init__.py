"""The replacement `frappe` package over the Rust core (`frappe._core`).

What is here: package identity (ARC-02), the site context (BOT-05, decision 0004), a
`Database` and a document insert (the G1 probes). Everything else of stock's `frappe` is not here
yet, and fails visibly when used. Importing this module opens no connection and starts no
thread, so it is safe to preload before fork.
"""

import functools
import importlib
import json
import os
import sys
import threading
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

import frappe.deprecation_dumpster  # noqa: E402  (stock has it, and its warning filters, after `import frappe`)
from frappe.exceptions import *  # noqa: E402, F403
from frappe.exceptions import (  # noqa: E402
	DuplicateEntryError,
	ImplicitCommitError,
	TooManyWritesError,
	ValidationError,
)
from frappe.types import _dict  # noqa: E402
from frappe.query_builder.utils import get_query, get_query_builder  # noqa: E402, F401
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


def init(site, sites_path=".", new_site=False, force=False, *, is_request=False, is_job=False):
	"""Initialize frappe for the current site. Reset thread locals `frappe.local`.

	Stock's steps and attribute order (frappe:frappe/__init__.py:144-226). Rust checks the site
	name, reads the config and builds the module map.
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

	# Before the module map, which reads it (frappe:frappe/__init__.py:221-223).
	if cache is None and local.conf.redis_cache:
		setup_redis_cache_connection()

	setup_module_map(include_all_apps=not (is_request or is_job or flags.in_migrate))

	local.initialised = True


_redis_init_lock = threading.Lock()


def setup_redis_cache_connection():
	"""`frappe.cache` (a RedisWrapper) and `frappe.client_cache` (the part RFrappe builds), made once
	per process and connecting on first use (frappe:frappe/__init__.py:341-352)."""
	from frappe.utils.redis_wrapper import ClientCache, setup_cache

	global cache, client_cache

	with _redis_init_lock:
		if cache is None:
			cache = setup_cache()
			client_cache = ClientCache()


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
	"""frappe:frappe/database/__init__.py:63-97, which stock's `connect` imports (:236)."""
	from frappe.database import get_db

	return get_db(socket, host, user, password, port, cur_db_name)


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


def log(msg: str) -> None:
	"""Add to `debug_log` (frappe:frappe/__init__.py:373-378)."""
	return _core.frappe_log(msg)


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


def get_module_path(module, *joins):
	"""frappe:frappe/__init__.py:871-879 (BOT-03 batch 5c)."""
	from frappe.modules.utils import get_module_app

	app = get_module_app(module)
	return get_pymodule_path(app + "." + scrub(module), *joins)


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
	"""frappe:frappe/__init__.py:944-963: through `frappe.db.get_global`, the shared defaults
	cache of `__global`."""
	if getattr(flags, "in_install_db", True):
		return []

	if not db:
		connect()

	installed = json.loads(db.get_global("installed_apps") or "[]")

	if _ensure_on_bench:
		all_apps = get_all_apps()
		installed = [app for app in installed if app in all_apps]

	return installed


def _installed_apps_for_module_map():
	"""The site's installed apps, from the shared defaults of the site (`defaults::__global`, which a clear of
	the whole site leaves filled, decision 0005), else read through a connection of its own that is closed at once.

	Stock keeps the installed-app module map in its Redis client cache
	(frappe:frappe/__init__.py:1068-1070), so a request or job normally finds it there: no
	query, no `local.db`, and the user stays as it was. Only after the cache is cleared does
	stock fall back to `get_installed_apps()`, which binds `local.db` through `connect()` and so
	makes the user Administrator until the request authenticates. RFrappe keeps to the warm path's
	way there too (decision 0004).
	"""
	if getattr(flags, "in_install_db", True):
		return []
	all_apps = get_all_apps()
	shared = (_core.cache_get_shared("defaults::__global") or {}).get("installed_apps")
	if isinstance(shared, str):
		return [app for app in json.loads(shared) if app in all_apps]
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
	return [app for app in installed if app in all_apps]


def setup_module_map(include_all_apps=True):
	"""frappe:frappe/__init__.py:1060-1103. The site's installed-app map is read from stock's own
	Redis key `{db}|installed_app_modules` (pickle 5 of `dict[str, list[str]]`); on a miss it is
	computed over 0004's separate connection and written back in that format (decision 0005).
	The all-apps map is computed every time: stock keeps it in `{db}|app_modules`, which RFrappe
	neither reads nor writes (only deletes, in `clear_cache`)."""
	if include_all_apps:
		apps = get_all_apps(with_internal_apps=True)
		cached = None
	else:
		cached = _core.cache_get_shared("installed_app_modules")
		apps = None if cached else _installed_apps_for_module_map()

	if cached:
		app_modules, module_app, clashes = _core.module_index(cached)
	else:
		pairs = [(app, get_app_path(app, "modules.txt")) for app in apps]
		try:
			app_modules, module_app, clashes = _core.module_map(pairs)
		except _core.FileReadError as error:
			read_file(error.args[1])
			raise
		if not include_all_apps:
			_core.cache_set_shared("installed_app_modules", app_modules)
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


# -- documents, metadata and hooks over the Rust core (M5) -----------------------------------


def get_doc(*args, **kwargs):
	"""`frappe.get_doc` (frappe:frappe/model/document.py:321-352)."""
	from frappe.model.document import get_doc as _get_doc

	return _get_doc(*args, **kwargs)


def new_doc(doctype, *, parent_doc=None, parentfield=None, as_dict=False, **kwargs):
	"""frappe:frappe/model/document.py:3996-4017."""
	from frappe.model.document import new_doc as _new_doc

	return _new_doc(doctype, parent_doc=parent_doc, parentfield=parentfield, as_dict=as_dict, **kwargs)


def get_meta_module(doctype):
	"""frappe:frappe/__init__.py:750-753 (BOT-03 batch 5c)."""
	import frappe.modules

	return frappe.modules.load_doctype_module(doctype)


def delete_doc(
	doctype=None,
	name=None,
	force=False,
	ignore_doctypes=None,
	for_reload=False,
	ignore_permissions=False,
	flags=None,
	ignore_on_trash=False,
	ignore_missing=True,
	delete_permanently=False,
):
	"""frappe:frappe/__init__.py:756-790; the deletion is Rust's (frappe:frappe/model/delete_doc.py)."""
	return _core.delete_doc(
		doctype,
		name,
		force,
		ignore_doctypes,
		for_reload,
		ignore_permissions,
		flags,
		ignore_on_trash,
		ignore_missing,
		delete_permanently,
	)


def get_meta(doctype, cached=True):
	"""frappe:frappe/model/meta.py:68-89."""
	from frappe.model.meta import get_meta as _get_meta

	return _get_meta(doctype, cached=cached)


def get_lazy_doc(doctype, name, *, for_update=None, check_permission=None):
	"""frappe:frappe/model/document.py:380-390."""
	from frappe.model.document import get_lazy_doc as _get_lazy_doc

	return _get_lazy_doc(doctype, name, for_update=for_update, check_permission=check_permission)


def get_cached_doc(*args, **kwargs):
	"""frappe:frappe/model/document.py:4020-4034."""
	return _core.model_get_cached_doc(*args, **kwargs)


def get_cached_value(doctype, name, fieldname="name", as_dict=False):
	"""frappe:frappe/model/document.py:4083-4100."""
	return _core.model_get_cached_value(doctype, name, fieldname, as_dict)


def get_single_value(setting, fieldname, /, *, as_dict=False):
	"""frappe:frappe/model/document.py:4103-4109."""
	return _core.model_get_single_value(setting, fieldname, as_dict=as_dict)


def get_single(doctype):
	"""frappe:frappe/model/document.py:4127-4129."""
	return _core.model_get_single(doctype)


def get_last_doc(doctype, filters=None, order_by="creation desc", *, for_update=False):
	"""frappe:frappe/model/document.py:4112-4124."""
	return _core.model_get_last_doc(doctype, filters, order_by, for_update=for_update)


def copy_doc(doc, ignore_no_copy=True):
	"""frappe:frappe/model/document.py:3954-3993."""
	return _core.model_copy_doc(doc, ignore_no_copy)


def get_document_cache_key(doctype, name):
	"""frappe:frappe/model/document.py:4058-4059."""
	return f"document_cache::{doctype}::{name}"


def get_precision(doctype, fieldname, currency=None, doc=None):
	"""frappe:frappe/__init__.py:719-725."""
	return _core.model_get_precision(doctype, fieldname, currency, doc)


def set_value(doctype, docname, fieldname, value=None):
	"""frappe:frappe/__init__.py:743-747: `frappe.client.set_value`."""
	import frappe.client

	return frappe.client.set_value(doctype, docname, fieldname, value)


def get_list(doctype, *args, **kwargs):
	"""frappe:frappe/__init__.py:1382-1402: `DatabaseQuery`, which is Rust's (decision 0006)."""
	import frappe.model.qb_query

	return frappe.model.qb_query.DatabaseQuery(doctype).execute(*args, **kwargs)


def get_all(doctype, *args, **kwargs):
	"""frappe:frappe/__init__.py:1405-1427."""
	kwargs["ignore_permissions"] = True
	if "limit_page_length" not in kwargs:
		kwargs["limit_page_length"] = 0
	return get_list(doctype, *args, **kwargs)


# frappe:frappe/__init__.py:1641: the same function.
delete_doc_if_exists = delete_doc


def is_table(doctype: str) -> bool:
	"""frappe:frappe/__init__.py:709-716."""
	return _core.is_table(doctype)


def get_value(*args, **kwargs):
	return local.db.get_value(*args, **kwargs)


def get_desk_link(doctype, name, show_title_with_name=False, open_in_new_tab=False):
	"""frappe:frappe/__init__.py:1517-1540 (BOT-03 batch 6a)."""
	return _core.perm_get_desk_link(doctype, name, show_title_with_name, open_in_new_tab)


def _evaluate_app_hooks(app):
	"""One app's `hooks` members as `_load_app_hooks` takes them (frappe:frappe/__init__.py:
	983-1009); Rust merges and keeps them (decision 0003)."""
	import inspect
	import types

	module = get_module(f"{app}.hooks")

	def _is_valid_hook(obj):
		return not isinstance(obj, types.ModuleType | types.FunctionType | type)

	return [(k, v) for k, v in inspect.getmembers(module, predicate=_is_valid_hook) if not k.startswith("_")]


def get_hooks(hook=None, default="_KEEP_DEFAULT_LIST", app_name=None):
	"""frappe:frappe/__init__.py:1014-1036; the merge is Rust's."""
	return _core.get_hooks(hook, [] if default == "_KEEP_DEFAULT_LIST" else default, app_name)


_original_get_hooks = get_hooks


def get_doc_hooks():
	"""frappe:frappe/__init__.py:966-980."""
	if not getattr(local, "doc_events_hooks", None):
		hooks = get_hooks("doc_events", {})
		out = {}
		for key, value in hooks.items():
			for doctype in key if isinstance(key, tuple) else (key,):
				append_hook(out, doctype, value)
		local.doc_events_hooks = out
	return local.doc_events_hooks


def append_hook(target, key, value):
	"""frappe:frappe/__init__.py:1039-1057."""
	if isinstance(value, dict):
		target.setdefault(key, {})
		for inkey in value:
			append_hook(target[key], inkey, value[inkey])
	else:
		target.setdefault(key, [])
		if not isinstance(value, list):
			value = [value]
		target[key].extend(value)


def get_roles(username=None):
	"""frappe:frappe/__init__.py:405-411."""
	if not local.session or not local.session.user:
		return ["Guest"]
	return _core.get_roles(username or local.session.user)


def has_permission(
	doctype=None,
	ptype="read",
	doc=None,
	user=None,
	throw=False,
	*,
	parent_doctype=None,
	debug=False,
	ignore_share_permissions=False,
):
	"""frappe:frappe/__init__.py:621-667; the decision is Rust's (frappe:frappe/permissions.py)."""
	return _core.perm_has_permission(
		doctype,
		ptype,
		doc,
		user,
		parent_doctype=parent_doctype,
		print_logs=throw,
		debug=debug,
		ignore_share_permissions=ignore_share_permissions,
		throw=throw,
	)


def only_has_select_perm(doctype, user=None, ignore_permissions=False):
	"""frappe:frappe/__init__.py:609-618."""
	return _core.only_has_select_perm_py(doctype, user, ignore_permissions)


def build_match_conditions(doctype, as_condition=True):
	"""frappe:frappe/__init__.py:1375-1379."""
	return _core.reportview_build_match_conditions(doctype, None, as_condition)


def get_attr(method_string):
	"""frappe:frappe/__init__.py:1151-1159."""
	app_name = method_string.split(".", 1)[0]
	if not local.flags.in_uninstall and not local.flags.in_install and app_name not in get_installed_apps():
		throw(_("App {0} is not installed").format(app_name), AppNotInstalledError)  # noqa: F405
	modulename = ".".join(method_string.split(".")[:-1])
	methodname = method_string.split(".")[-1]
	return getattr(get_module(modulename), methodname)


def call(fn, *args, **kwargs):
	"""frappe:frappe/__init__.py:1162-1169."""
	if isinstance(fn, str):
		fn = get_attr(fn)
	return fn(*args, **get_newargs(fn, kwargs))


def get_newargs(fn, kwargs):
	"""frappe:frappe/__init__.py:1190-1212."""
	import inspect

	parameters = inspect.signature(fn).parameters
	variable_kwargs_exist = any(p.kind == inspect.Parameter.VAR_KEYWORD for p in parameters.values())
	newargs = kwargs.copy() if variable_kwargs_exist else {k: v for k, v in kwargs.items() if k in parameters}
	newargs.pop("ignore_permissions", None)
	newargs.pop("flags", None)
	return newargs


def as_json(obj, indent=1, separators=None, ensure_ascii=True):
	"""frappe:frappe/__init__.py:1445-1471."""
	from frappe.utils.response import json_handler

	if separators is None:
		separators = (",", ": ")
	try:
		return json.dumps(
			obj, indent=indent, sort_keys=True, default=json_handler, separators=separators, ensure_ascii=ensure_ascii
		)
	except TypeError:
		sorted_obj = dict(sorted(obj.items(), key=lambda kv: str(kv[0])))
		return json.dumps(sorted_obj, indent=indent, default=json_handler, separators=separators, ensure_ascii=ensure_ascii)


def generate_hash(txt=None, length=56):
	"""frappe:frappe/__init__.py:728-740."""
	import math
	import secrets

	if txt:
		from frappe.deprecation_dumpster import deprecation_warning

		deprecation_warning(
			"unknown", "v17", "The `txt` parameter is deprecated and will be removed in a future release."
		)

	return secrets.token_hex(math.ceil(length / 2))[:length]


def _(msg, lang=None, context=None):
	"""frappe:frappe/utils/translations.py:4-48; the lookup is Rust's (`frappe._core.translate`)."""
	return _core.translate(msg, lang, context)


_.__module__ = "frappe.utils.translations"  # stock defines it there and names it so in a refusal


def unscrub(txt):
	"""frappe:frappe/__init__.py:866-868."""
	return txt.replace("_", " ").replace("-", " ").title()


def bold(text):
	"""frappe:frappe/utils/data.py:2922-2924."""
	return f"<strong>{text}</strong>"


def msgprint(
	msg,
	title=None,
	raise_exception=False,
	as_table=False,
	as_list=False,
	indicator=None,
	alert=False,
	primary_action=None,
	is_minimizable=False,
	wide=False,
	*,
	realtime=False,
	allow_dangerous_html=False,
):
	"""frappe:frappe/utils/messages.py:11-119. The message is sanitised by `clean_html` (nh3, as
	stock); `realtime=True` publishes it as the `msgprint` event instead of logging it."""
	import inspect
	from collections.abc import Sequence

	if isinstance(msg, bytes):
		msg = msg.decode("utf-8")
	out = _dict(message=msg)

	def _raise_exception():
		if raise_exception:
			if inspect.isclass(raise_exception) and issubclass(raise_exception, Exception):
				exc = raise_exception(msg)
			elif isinstance(raise_exception, Exception):
				exc = raise_exception
				exc.args = (msg,)
			else:
				exc = ValidationError(msg)
			if out.__frappe_exc_id:
				exc.__frappe_exc_id = out.__frappe_exc_id
			raise exc

	if flags.mute_messages:
		_raise_exception()
		return
	if isinstance(msg, Sequence):
		if as_list:
			out.as_list = as_list
		else:
			out.as_table = as_table
	if not allow_dangerous_html:
		if out.as_list:
			out.message = [_clean_html(cell) for cell in msg]
		elif out.as_table:
			out.message = [[_clean_html(cell) for cell in row] for row in msg]
		else:
			out.message = _clean_html(msg)
	if flags.print_messages and out.message:
		terminal_msg = msg
		if sys.stdin and sys.stdin.isatty():
			if out.as_list:
				terminal_msg = [_strip_html_tags(cell) for cell in msg]
			elif out.as_table:
				terminal_msg = [[_strip_html_tags(cell) for cell in row] for row in msg]
			else:
				terminal_msg = _strip_html_tags(msg)
		print(f"Message: {terminal_msg}")
	out.title = title or _("Message", context="Default title of the message dialog")
	if not indicator and raise_exception:
		indicator = "red"
	if indicator:
		out.indicator = indicator
	if is_minimizable:
		out.is_minimizable = is_minimizable
	if alert:
		out.alert = 1
	if raise_exception:
		out.raise_exception = 1
		out.__frappe_exc_id = generate_hash()
	if primary_action:
		out.primary_action = primary_action
	if wide:
		out.wide = wide
	if realtime:
		publish_realtime(event="msgprint", message=out)
	else:
		local.message_log.append(out)
	_raise_exception()


def _clean_html(html):
	"""frappe:frappe/utils/html_utils.py:30-57, nh3 with stock's allow-list."""
	from frappe.utils.html_utils import clean_html

	return clean_html(html)


def _strip_html_tags(text):
	"""frappe:frappe/utils/__init__.py:46,550-552."""
	import re

	return re.sub(r"\<[^>]*\>", "", text)


def throw(
	msg,
	exc=ValidationError,
	title=None,
	is_minimizable=False,
	wide=False,
	as_list=False,
	primary_action=None,
	*,
	allow_dangerous_html=False,
):
	"""frappe:frappe/utils/messages.py:139-171."""
	msgprint(
		msg,
		raise_exception=exc,
		title=title,
		indicator="red",
		is_minimizable=is_minimizable,
		wide=wide,
		as_list=as_list,
		primary_action=primary_action,
		allow_dangerous_html=allow_dangerous_html,
	)
	raise AssertionError("unreachable")


def clear_messages():
	local.message_log = []


def toast(message: str, indicator=None):
	"""frappe:frappe/utils/messages.py:122-123 (BOT-03 batch 5b)."""
	msgprint(message, indicator=indicator, alert=True)


def clear_last_message():
	if len(local.message_log) > 0:
		local.message_log = local.message_log[:-1]


def clear_cache(user=None, doctype=None):
	"""`frappe.clear_cache` (frappe:frappe/cache_manager.py:297-339), of one user, of one DocType or of
	everything.

	Everything, in Redis: every key of the site but the `persistent_cache_keys`, the bench's shared keys and a
	new `metadata_version`, as stock deletes them, so stock workers sharing the Redis see the
	change (decision 0005). Then RFrappe's own metadata and hook caches, and the `frappe.local` state
	stock resets. `frappe.controllers` stays, as in stock: only the doctype form clears it
	(cache_manager.py:202-212)."""
	if doctype:
		# in Rust (`rust:doctype_cache`, BOT-03 batch 5e)
		_core.cache_clear_cache_of_doctype(doctype)
		return
	if user:
		from frappe.cache_manager import clear_user_cache

		clear_user_cache(user)
		# cache_manager.py:331-339, which every form ends with.
		local.role_permissions = {}
		if hasattr(local, "request_cache"):
			local.request_cache.clear()
		for attr in ("system_settings", "website_settings"):
			if hasattr(local, attr):
				delattr(local, attr)
		_core.cache_clear_routing_cache()
		return
	_core.clear_site_cache()
	local.cache = {}
	local.valid_columns = {}
	local.new_doc_templates = {}
	# Stock's get_hooks loads the hooks again here, over the installed apps, and so fills
	# `defaults::__global` at once (frappe:frappe/__init__.py:987, 957; cache_manager.py:324). Not through
	# get_installed_apps: the request's copy of its answer may be there already, as it seldom is in stock.
	if db and not getattr(flags, "in_install_db", True):
		db.get_global("installed_apps")
	for fn in get_hooks("clear_cache"):
		get_attr(fn)()
	# frappe:frappe/cache_manager.py:328-329. RFrappe keeps no client_cache local tier
	# (decision 0005), so only the site_cache store is cleared here.
	import frappe.utils.caching

	frappe.utils.caching._SITE_CACHE.clear()
	_core.clear_cache()
	local.doc_events_hooks = None
	local.role_permissions = {}
	if hasattr(local, "request_cache"):
		local.request_cache.clear()
	# RFrappe's per-request copy of document rows stands in for stock's document cache.
	for attr in ("system_settings", "website_settings", "rfrappe_doc_rows"):
		if hasattr(local, attr):
			delattr(local, attr)


def clear_document_cache(doctype, name=None):
	"""frappe:frappe/model/document.py:4062-4080; the work is Rust's."""
	_core.clear_document_cache(doctype, name)


def get_system_settings(key):
	"""`frappe.get_system_settings` (frappe:frappe/core/doctype/system_settings/system_settings.py:
	280-290): kept on `frappe.local.system_settings`, loaded by Rust on first use."""
	return _core.get_system_settings(key)


import frappe  # noqa: E402
import frappe.utils  # noqa: E402

# The same objects as frappe.utils.data's, as stock imports them (frappe:frappe/__init__.py:43,1631).
from frappe.utils.data import as_unicode, bold, cint, cstr, safe_encode, sbool  # noqa: E402, F811
from frappe.utils.caching import deprecated_local_cache as local_cache  # noqa: E402
from frappe.utils.translations import N_  # noqa: E402
from frappe.utils import parse_json  # noqa: E402, F811


# ---- piece 3: requests and jobs ------------------------------------------------------------------

whitelisted = set()
guest_methods = set()
xss_safe_methods = set()
allowed_http_methods_for_whitelisted_func = {}


def _in_request_or_test():
	"""frappe:frappe/__init__.py:428-435."""
	return getattr(local, "request", None) or in_test


@functools.lru_cache
def _get_cached_signature_params(fn):
	"""frappe:frappe/__init__.py:1172-1187."""
	import inspect

	signature = inspect.signature(fn)
	variable_kwargs_exist = any(
		parameter.kind == inspect.Parameter.VAR_KEYWORD for parameter in signature.parameters.values()
	)
	return dict(signature.parameters), variable_kwargs_exist


def whitelist(allow_guest=False, xss_safe=False, methods=None, rate_limit=None):
	"""Register a function as callable over HTTP (frappe:frappe/__init__.py:438-490). The sets are
	the registry Rust checks (`is_whitelisted`, `is_valid_http_method`). The registered function
	is stock's `validate_argument_types` wrapper, applied in a request or a test
	(frappe.utils.typing_validations, Rust)."""
	if rate_limit is not None:
		raise TypeError(
			"Use the @rate_limit(...) decorator to rate limit a method; "
			"rate_limit=None only marks a guest method as deliberately not rate limited."
		)
	if not methods:
		methods = ("GET", "POST", "PUT", "DELETE", "QUERY")
	elif isinstance(methods, str):
		methods = (methods,)
	else:
		methods = tuple(methods)
	if "GET" in methods and "QUERY" not in methods:
		methods = (*methods, "QUERY")

	def innerfn(fn):
		from frappe.utils.typing_validations import validate_argument_types

		# validate argument types if request is present or in test context
		fn = validate_argument_types(fn, apply_condition=_in_request_or_test)

		whitelisted.add(fn)
		allowed_http_methods_for_whitelisted_func[fn] = methods
		if allow_guest:
			guest_methods.add(fn)
			if xss_safe:
				xss_safe_methods.add(fn)
		return fn

	return innerfn


def get_message_log() -> list[dict]:
	"""frappe:frappe/utils/messages.py:130-131: a list of its own over the messages themselves."""
	return list(local.message_log)


def get_request_header(key, default=None):
	"""frappe:frappe/__init__.py:414-419."""
	return request.headers.get(key, default)


def errprint(msg):
	"""frappe:frappe/__init__.py:355-363."""
	if not request or ("cmd" not in local.form_dict) or conf.developer_mode:
		print(msg)
	error_log.append({"exc": msg})


def throw_permission_error():
	"""frappe:frappe/utils/messages.py:174-175."""
	throw(_("Not permitted"), PermissionError)  # noqa: F405


def safe_decode(param, encoding="utf-8", fallback_map=None):
	"""frappe:frappe/utils/data.py:2935-2953, without the fallback map."""
	if fallback_map:
		raise NotImplementedError("safe_decode(fallback_map=...) is not built in RFrappe yet")
	try:
		return param.decode(encoding)
	except (UnicodeDecodeError, AttributeError):
		return param


def enqueue(*args, **kwargs):
	"""frappe:frappe/utils/background_jobs.py:124-258, run by Rust."""
	return _core.enqueue(*args, **kwargs)


def enqueue_doc(*args, **kwargs):
	"""frappe:frappe/utils/background_jobs.py:261-281 (stock re-exports it, frappe:frappe/__init__.py)."""
	from frappe.utils.background_jobs import enqueue_doc as _enqueue_doc

	return _enqueue_doc(*args, **kwargs)


def log_error(title=None, message=None, reference_doctype=None, reference_name=None, *, defer_insert=False):
	"""frappe:frappe/utils/error.py:39-100, run by Rust."""
	return _core.log_error(title, message, reference_doctype, reference_name, defer_insert=defer_insert)


# ---- BOT-03 batch 4b ------------------------------------------------------------------------------


def is_whitelisted(method):
	"""frappe:frappe/__init__.py:493-511, in Rust (the check `execute_cmd` runs)."""
	return _core.is_whitelisted(method)


def override_whitelisted_method(original_method: str) -> str:
	"""frappe:frappe/__init__.py:1601-1604."""
	return _core.override_whitelisted_method(original_method)


@whitelist(methods=["POST", "PUT"])
def rename_doc(
	doctype: str,
	old: str | int,
	new: str | int,
	force: bool = False,
	merge: bool = False,
	*,
	ignore_if_exists: bool = False,
	show_alert: bool = True,
	rebuild_search: bool = True,
) -> str:
	"""frappe:frappe/__init__.py:825-853: `frappe.model.rename_doc.rename_doc` (in Rust)."""
	return _core.rename_frappe_rename_doc(
		doctype,
		old,
		new,
		force,
		merge,
		ignore_if_exists=ignore_if_exists,
		show_alert=show_alert,
		rebuild_search=rebuild_search,
	)


def publish_progress(percent, title=None, doctype=None, docname=None, description=None, task_id=None):
	"""frappe:frappe/realtime/__init__.py:19-27 (BOT-03 batch 5c)."""
	publish_realtime(
		"progress",
		{"percent": percent, "title": title, "description": description},
		user=None if doctype and docname else session.user,
		doctype=doctype,
		docname=docname,
		task_id=task_id,
	)


def publish_realtime(
	event=None,
	message=None,
	room=None,
	user=None,
	doctype=None,
	docname=None,
	task_id=None,
	after_commit=False,
):
	"""frappe:frappe/realtime/__init__.py:30-90, in Rust: the payload goes to the bench's
	`redis_queue` channel `events`, as stock's `emit_via_redis`."""
	return _core.realtime_publish(event, message, room, user, doctype, docname, task_id, bool(after_commit))


# ---- BOT-03 batch 5a ------------------------------------------------------------------------------


def get_user():
	"""frappe:frappe/__init__.py:397-402."""
	from frappe.utils.user import UserPermissions

	if not local.user_perms:
		local.user_perms = UserPermissions(local.session.user)
	return local.user_perms


def read_only():
	"""frappe:frappe/__init__.py:514-539: a decorator, which stays in Python (D8)."""
	import functools

	def innfn(fn):
		@functools.wraps(fn)
		def wrapper_fn(*args, **kwargs):
			# frappe.read_only could be called from nested functions, in such cases don't swap the
			# connection again.
			switched_connection = False
			if conf.read_from_replica:
				switched_connection = connect_replica()

			try:
				retval = fn(*args, **get_newargs(fn, kwargs))
			finally:
				if switched_connection and hasattr(local, "primary_db"):
					local.db.close()
					local.db = local.primary_db

			return retval

		wrapper_fn.read_only = True
		return wrapper_fn

	return innfn


def write_only():
	"""frappe:frappe/__init__.py:542-567: a decorator, which stays in Python (D8)."""
	import functools

	# if replica connection exists, we have to replace it momentarily with the primary connection
	def innfn(fn):
		@functools.wraps(fn)
		def wrapper_fn(*args, **kwargs):
			primary_db = getattr(local, "primary_db", None)
			replica_db = getattr(local, "replica_db", None)
			in_read_only = getattr(local, "db", None) != primary_db

			# switch to primary connection
			if in_read_only and primary_db:
				local.db = local.primary_db

			try:
				retval = fn(*args, **get_newargs(fn, kwargs))
			finally:
				# switch back to replica connection
				if in_read_only and replica_db:
					local.db = replica_db

			return retval

		return wrapper_fn

	return innfn


def respond_as_web_page(
	title,
	html,
	success=None,
	http_status_code=None,
	context=None,
	indicator_color=None,
	primary_action="/",
	primary_label=None,
	fullpage=False,
	width=None,
	template="message",
):
	"""frappe:frappe/__init__.py:1278-1333, in Rust: the response state. Rendering a response of
	type "page" over HTTP is not built (the response builder fails visibly)."""
	return _core.respond_as_web_page(
		title,
		html,
		success,
		http_status_code,
		context,
		indicator_color,
		primary_action,
		primary_label,
		fullpage,
		width,
		template,
	)


loggers: dict = {}
log_level: int | None = None


def logger(module=None, with_more_info=False, allow_site=True, filter=None, max_size=100_000, file_count=20):
	"""frappe:frappe/__init__.py:1501-1514."""
	from frappe.utils.logger import get_logger

	return get_logger(
		module=module,
		with_more_info=with_more_info,
		allow_site=allow_site,
		filter=filter,
		max_size=max_size,
		file_count=file_count,
	)


def only_for(roles, message=False):
	"""frappe:frappe/__init__.py:569-592, in Rust."""
	return _core.only_for(roles, message)


def get_active_domains():
	"""frappe:frappe/__init__.py:1554-1557."""
	from frappe.core.doctype.domain_settings.domain_settings import get_active_domains

	return get_active_domains()


@request_cache
def is_setup_complete():
	"""frappe:frappe/__init__.py:1560-1575, in Rust; the request cache stays here."""
	return _core.is_setup_complete()


@whitelist(allow_guest=True)
def ping():
	"""frappe:frappe/__init__.py:1578-1580."""
	return "pong"


def validate_and_sanitize_search_inputs(fn):
	"""frappe:frappe/__init__.py:1583-1598: a decorator, which stays in Python (D8)."""
	import functools

	@functools.wraps(fn)
	def wrapper(*args, **kwargs):
		from frappe.desk.search import sanitize_searchfield

		kwargs.update(dict(zip(fn.__code__.co_varnames, args, strict=False)))
		sanitize_searchfield(kwargs["searchfield"])
		kwargs["start"] = cint(kwargs["start"])
		kwargs["page_len"] = cint(kwargs["page_len"])

		if kwargs["doctype"] and not db.exists("DocType", kwargs["doctype"]):
			return []

		return fn(**kwargs)

	return wrapper


# -- frappe:frappe/__init__.py:50-56, 1612, 1631, 1634, 1640
from frappe.config import get_common_site_config, get_site_config  # noqa: E402, F401


def has_website_permission(doc=None, ptype="read", user=None, verbose=False, doctype=None):
	"""frappe:frappe/__init__.py:670-706."""
	return _core.frappe_has_website_permission(doc, ptype, user, verbose, doctype)


from frappe.utils import create_folder, get_traceback, safe_eval  # noqa: E402, F401
from frappe.utils.formatters import format_value  # noqa: E402
from frappe.utils.jinja import (  # noqa: E402, F401
	get_email_from_template,
	get_jenv,
	get_jloader,
	get_template,
	render_template,
)

format = format_value

# The submodules that stock's own imports leave as attributes of `frappe` (frappe:frappe/__init__.py:
# 1608-1637 and what those modules import), so that an app that wrote only `import frappe` finds them.
# `__getattr__` below names the ones that are not built.
import frappe.cache_manager  # noqa: E402
import frappe.config  # noqa: E402
import frappe.core.doctype.domain_settings.domain_settings  # noqa: E402
import frappe.core.doctype.permission_type.permission_type  # noqa: E402
import frappe.core.doctype.system_settings.system_settings  # noqa: E402
import frappe.database.utils  # noqa: E402
import frappe.defaults  # noqa: E402
import frappe.desk.doctype.notification_log.notification_log  # noqa: E402
import frappe.desk.form.document_follow  # noqa: E402
import frappe.email  # noqa: E402
import frappe.integrations  # noqa: E402
import frappe.locale  # noqa: E402
import frappe.model.docstatus  # noqa: E402
import frappe.model.document  # noqa: E402
import frappe.model.dynamic_links  # noqa: E402
import frappe.model.meta  # noqa: E402
import frappe.model.naming  # noqa: E402
import frappe.model.utils  # noqa: E402
import frappe.model.workflow  # noqa: E402
import frappe.modules.utils  # noqa: E402
import frappe.monitor  # noqa: E402
import frappe.permissions  # noqa: E402
import frappe.realtime  # noqa: E402
import frappe.share  # noqa: E402
import frappe.utils.background_jobs  # noqa: E402
import frappe.utils.deprecations  # noqa: E402
import frappe.utils.file_lock  # noqa: E402
import frappe.utils.file_manager  # noqa: E402
import frappe.utils.logger  # noqa: E402
import frappe.utils.user  # noqa: E402

_NOT_BUILT = (
	"_optimizations",
	"automation_engine",
	"concurrency_limiter",
	"sendmail",
)


def __getattr__(name):
	if name in _NOT_BUILT:
		raise NotImplementedError(f"frappe.{name} is not implemented in RFrappe yet")
	raise AttributeError(f"module 'frappe' has no attribute {name!r}")
