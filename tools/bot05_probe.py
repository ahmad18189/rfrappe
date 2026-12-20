"""BOT-05 probe: run the site-context steps of each entry point in one process, as a reused
worker would, and print what `frappe.local` holds after each step as JSON.

Run by tools/bot05-context under stock Frappe's interpreter and under RFrappe's, with the
fixture sites folder as the working directory. The same file runs against both: it uses only
names both packages provide. Secrets in the config are replaced by "<redacted>".

The web request is followed up to `frappe.connect`, where the probe records the context and stops
the request: what stock does after that (form data, authentication, `before_request` hooks) is
not site context.
"""

import contextlib
import io
import json
import os
import re
import sys
import threading
import traceback

import frappe
import frappe.app
import frappe.config

SITES = os.getcwd()
SECRET = re.compile(r"password|secret|key|token", re.I)
out = {"implementation": "rfrappe" if hasattr(frappe, "_core") else "stock", "steps": []}


def plain(value, depth=0):
	"""A JSON-safe picture of a value: containers by content, other objects by type."""
	if depth > 4:
		return f"<{type(value).__name__}>"
	if value is None or isinstance(value, bool | int | float | str):
		return value
	if isinstance(value, dict):
		return {name_of(k): plain(v, depth + 1) for k, v in value.items()}
	if isinstance(value, list | tuple):
		return [plain(v, depth + 1) for v in value]
	return f"<{type(value).__name__}>"


def name_of(key):
	"""A key as text; a function by its qualified name, not its address."""
	if callable(key) and hasattr(key, "__qualname__"):
		return f"<function {key.__module__}.{key.__qualname__}>"
	return re.sub(r" at 0x[0-9a-f]+", "", str(key))


def redact(conf):
	return {k: ("<redacted>" if v else v) if SECRET.search(k) else plain(v) for k, v in conf.items()}


IMPLEMENTATION_OBJECTS = {"db", "qb", "primary_db", "replica_db"}


def context():
	"""Everything in `frappe.local`, attribute names in order."""
	items = list(frappe.local)
	picture = {"keys": [k for k, _ in items]}
	for key, value in items:
		if key == "conf":
			picture[key] = redact(value)
		elif key in IMPLEMENTATION_OBJECTS:
			picture[key] = "<present>" if value is not None else None
		elif key == "request":
			picture[key] = {"host": value.host, "path": value.path}
		elif key == "dev_server":
			picture[key] = value
		else:
			picture[key] = plain(value)
	return picture


def database():
	"""Which database and user the context's connection reaches, through `frappe.db.sql`."""
	if not frappe.db:
		return None
	row = frappe.db.sql("select database(), substring_index(current_user(), '@', 1)")[0]
	return list(row)


def failure(error):
	return {"type": type(error).__name__, "bases": [c.__name__ for c in type(error).__mro__[1:4]], "message": str(error)}


def step(name, fn):
	stdout = io.StringIO()
	entry = {"step": name}
	try:
		with contextlib.redirect_stdout(stdout), contextlib.redirect_stderr(stdout):
			result = fn()
		if result is not None:
			entry["result"] = result
	except BaseException as error:
		entry["error"] = failure(error)
	printed = stdout.getvalue()
	if printed:
		# Tracebacks name each implementation's own files: keep the first and last lines.
		lines = [line for line in printed.splitlines() if line.strip()]
		entry["printed"] = [lines[0], lines[-1]] if "Traceback" in printed else lines
	entry["after"] = context()
	out["steps"].append(entry)


def console(site):
	frappe.init(site, sites_path=SITES)
	frappe.connect()
	return {"db": database()}


def migrate(site):
	"""SiteMigration.run's context (frappe:frappe/migrate.py:275-277)."""
	frappe.init(site, sites_path=SITES)
	frappe.connect()
	return {"db": database()}


def job(site, user):
	"""_execute_job's context (frappe:frappe/utils/background_jobs.py:307-316), with stock's
	client cache warm as a running worker has it. The job's own context is set up afterwards,
	so the warming request leaves nothing behind in it (init with force releases the local)."""
	warm_client_cache(site)
	frappe.init(site, sites_path=SITES, force=True, is_job=True)
	frappe.connect()
	if user:
		frappe.set_user(user)
	return {"db": database()}


class Stop(Exception):
	pass


def cold_client_cache(site):  # noqa: D401
	"""Stock keeps each site's installed-app modules in its Redis client cache, so a warm request
	skips the database query RFrappe always makes (it has no Redis layer yet). Clearing that one
	key compares against stock's cold path. RFrappe has no client cache, so nothing happens there."""
	if getattr(frappe, "client_cache", None) is None or not site:
		return
	frappe.init(site, sites_path=SITES)
	frappe.client_cache.delete_value("installed_app_modules")
	frappe.destroy()


def warm_client_cache(site):
	"""Stock's normal path: the installed-app modules are already in its client cache, as after
	any earlier request or job on the site. One cold request, not recorded, puts them there."""
	if getattr(frappe, "client_cache", None) is None or not site:
		return
	try:
		with contextlib.redirect_stdout(io.StringIO()), contextlib.redirect_stderr(io.StringIO()):
			request(host=site, site=site, cold=True)
	except Exception:
		pass  # a site that cannot start has no warm cache in stock either: the step meets it cold
	finally:
		frappe.destroy()


def request(host=None, header=None, site=None, cold=False):
	"""frappe.app.init_request (frappe:frappe/app.py:190-202) up to its own
	`frappe.connect(set_admin_as_user=False)`. `site` is the site the request should reach, for
	the cache. Stock's cache is warm, its normal path, unless `cold`."""
	if cold:
		cold_client_cache(site)
	else:
		warm_client_cache(site)
	from werkzeug.test import EnvironBuilder

	frappe.app._sites_path = SITES
	headers = {}
	if host:
		headers["Host"] = host
	if header:
		headers["X-Frappe-Site-Name"] = header
	req = EnvironBuilder(path="/api/method/ping", headers=headers).get_request()
	real_connect = frappe.connect
	seen = {}

	def connect_and_stop(*args, **kwargs):
		real_connect(*args, **kwargs)
		if kwargs.get("set_admin_as_user", True):
			return  # a connect made inside init, not the request's own
		seen["db"] = database()
		seen["connect_args"] = kwargs
		raise Stop

	frappe.connect = connect_and_stop
	try:
		frappe.app.init_request(req)
	except Stop:
		return seen
	finally:
		frappe.connect = real_connect


def destroy():
	frappe.destroy()


def write_json(path, data):
	with open(path, "w") as f:
		json.dump(data, f, indent=1)


def edit_config(path, **changes):
	with open(path) as f:
		data = json.load(f)
	for key, value in changes.items():
		if value is None:
			data.pop(key, None)
		else:
			data[key] = value
	write_json(path, data)


def in_thread(site):
	"""ERPNext's pattern (erpnext:erpnext/stock/tests/test_utils.py:139-142): a thread inits,
	connects, queries and destroys; the caller's context is untouched."""
	seen = {}

	def work():
		frappe.init(site, sites_path=SITES)
		frappe.connect()
		seen["thread_db"] = database()
		seen["thread_site"] = frappe.local.site
		frappe.destroy()

	t = threading.Thread(target=work)
	t.start()
	t.join()
	seen["caller_site"] = frappe.local.site
	seen["caller_db"] = database()
	return seen


def command_sites(arg):
	from frappe.utils.bench_helper import get_sites

	return get_sites(arg)


def main():
	one, two = "one.localhost", "two.localhost"

	# The console: two sites in turn in one process.
	step("console one", lambda: console(one))
	step("destroy", destroy)
	step("console two", lambda: console(two))
	step("destroy", destroy)

	# Setup throws, then the same process serves another site.
	step("console broken json", lambda: console("broken.localhost"))
	step("console two after a failure", lambda: (frappe.init(two, sites_path=SITES, force=True), frappe.connect(), database())[2])
	step("destroy", destroy)
	step("console missing site", lambda: console("nosuch.localhost"))
	step("destroy", destroy)
	common = os.path.join(SITES, "common_site_config.json")
	edit_config(common, developer_mode=1)
	step("console missing site, developer mode", lambda: console("nosuch.localhost"))
	edit_config(common, developer_mode=None)
	step("destroy", destroy)
	step("console invalid name", lambda: console("bad name"))
	step("destroy", destroy)

	# Jobs: a user is set; a site whose database refuses the login; then another site.
	step("job one as a user", lambda: job(one, "qa-user@example.com"))
	step("destroy", destroy)
	# Known difference: a site whose database stock cannot reach never has a warm cache, so stock
	# meets it on the cold path, as Administrator with db bound, before the query fails.
	step("job bad password, stock cache cold (known difference)", lambda: job("badpw.localhost", None))
	step("job two after a failure", lambda: job(two, None))
	step("destroy", destroy)

	# Migrate's entry.
	step("migrate two", lambda: migrate(two))
	step("destroy", destroy)

	# Web requests: the host, the header over the host, a missing site, an invalid name, then a
	# good request in the same process.
	step("request host one", lambda: request(host="one.localhost:8000", site=one))
	step("destroy", destroy)
	step("request header two over host one", lambda: request(host="one.localhost:8000", header=two, site=two))
	step("destroy", destroy)
	step("request missing site", lambda: request(host="nosuch.localhost"))
	step("request invalid name in header", lambda: request(host="one.localhost", header="bad/name"))
	step("request one after failures", lambda: request(host="one.localhost", site=one))
	step("destroy", destroy)
	step("request broken json", lambda: request(host="broken.localhost", site="broken.localhost"))
	step("request two after a failure", lambda: request(host="two.localhost", site=two))
	step("destroy", destroy)

	# The request cache: a change to the site config is not seen until the cache is cleared.
	site_one = os.path.join(SITES, one, "site_config.json")
	edit_config(site_one, qa_late="added")
	step("request one, config changed", lambda: request(host="one.localhost", site=one))
	step("destroy", destroy)
	step("console one, config changed", lambda: console(one))
	step("destroy", destroy)
	frappe.config.clear_site_config_cache()
	step("request one, cache cleared", lambda: request(host="one.localhost", site=one))
	edit_config(site_one, qa_late=None)
	frappe.config.clear_site_config_cache()
	step("destroy", destroy)

	# Known difference: with its client cache cold (only after a cache clear), stock reads the
	# installed apps through connect() inside init, which leaves the request as Administrator
	# until it authenticates. RFrappe always takes the warm path: the request stays Guest.
	step("request one, stock cache cold (known difference)", lambda: request(host="one.localhost", site=one, cold=True))
	step("destroy", destroy)

	# extra_config hooks: one adds a key, one raises and is skipped.
	step("console hooked", lambda: console("hooked.localhost"))
	step("destroy", destroy)

	# A thread has its own context.
	step("console two", lambda: console(two))
	step("thread one", lambda: in_thread(one))
	step("destroy", destroy)

	# Command-line site choice.
	step("command --site all", lambda: command_sites("all"))
	step("command --site one", lambda: command_sites(one))
	os.environ["FRAPPE_SITE"] = one
	step("command FRAPPE_SITE", lambda: command_sites(None))
	del os.environ["FRAPPE_SITE"]
	step("command default_site", lambda: command_sites(None))
	step("destroy", destroy)

	json.dump(out, sys.stdout, indent=1)


if __name__ == "__main__":
	try:
		main()
	except Exception:
		traceback.print_exc()
		sys.exit(1)
