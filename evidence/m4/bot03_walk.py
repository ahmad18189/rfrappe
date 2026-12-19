"""BOT-03 verification case: walk what ERPNext, CRM and HRMS need from the framework.

    python -I bot03_walk.py <apps folder> <database> <ledger.csv> <out.json>

Run it with the Python whose `frappe` package is the framework under test, so the import and
route checks resolve names in that framework. Three checks; each lists every required framework
object it cannot resolve:

1. Link targets: DocTypes that the apps' DocType fields (Link, Table, Table MultiSelect), DocType
   links and records (ref_doctype, doc_type, document_type, reference_doctype) name, and that
   none of the three apps defines. Each must be a DocType in the site's database.
2. Imports: the `frappe` names the apps' Python reaches (PY-01 ledger rows of kind py-import or
   py-attribute that stock resolved). Each must import from the framework's `frappe` package.
3. Routes: the whitelisted methods the apps call by name over HTTP (ledger rows of kind rpc or
   py-string, whitelisted in stock). Each must resolve, and be whitelisted, in the framework.
"""

import csv
import importlib
import inspect
import re
import json
import os
import sys

APPS = ("erpnext", "hrms", "crm")
LINK_TYPES = {"Link", "Table", "Table MultiSelect"}
RECORD_KEYS = ("ref_doctype", "doc_type", "document_type", "reference_doctype")


def app_json(apps):
	for app in APPS:
		root = os.path.join(apps, app)
		for folder, dirs, files in os.walk(root):
			dirs[:] = [d for d in dirs if d not in ("node_modules", ".git", "public", "frontend")]
			for f in files:
				if f.endswith(".json"):
					path = os.path.join(folder, f)
					try:
						yield app, path, json.load(open(path, encoding="utf-8"))
					except (ValueError, UnicodeDecodeError):
						continue


def link_targets(apps):
	defined, wanted = set(), {}
	for app, path, doc in app_json(apps):
		docs = doc if isinstance(doc, list) else [doc]
		for d in docs:
			if not isinstance(d, dict):
				continue
			if d.get("doctype") == "DocType" and d.get("name"):
				defined.add(d["name"])
				for f in d.get("fields") or []:
					if f.get("fieldtype") in LINK_TYPES and f.get("options"):
						wanted.setdefault(f["options"].strip(), f"{app}:{os.path.relpath(path, apps)} field {f.get('fieldname')}")
				for link in d.get("links") or []:
					if link.get("link_doctype"):
						wanted.setdefault(link["link_doctype"], f"{app}:{os.path.relpath(path, apps)} link")
			elif d.get("doctype") == "Custom Field" and d.get("fieldtype") in LINK_TYPES and d.get("options"):
				wanted.setdefault(d["options"].strip(), f"{app}:{os.path.relpath(path, apps)} custom field {d.get('fieldname')}")
				if d.get("dt"):
					wanted.setdefault(d["dt"], f"{app}:{os.path.relpath(path, apps)} custom field on")
			else:
				for k in RECORD_KEYS:
					v = d.get(k)
					if isinstance(v, str) and v:
						wanted.setdefault(v, f"{app}:{os.path.relpath(path, apps)} {d.get('doctype')} {k}")
	return {k: v for k, v in wanted.items() if k not in defined}


# Request-local proxies resolve through their class, as the PY-01 ledger does
# (rbench:tools/symbol-ledger:216-225, from frappe:frappe/__init__.py:105-121).
PROXIES = {
	"db": "frappe.database.mariadb.mysqlclient:MariaDBDatabase",
	"qb": "frappe.query_builder.builder:MariaDB",
	"request": "werkzeug.wrappers:Request",
	"cache": "frappe.utils.redis_wrapper:RedisWrapper",
	"client_cache": "frappe.utils.redis_wrapper:ClientCache",
}


def load(path):
	module, _, name = path.partition(":")
	return getattr(importlib.import_module(module), name)


def framework_doctypes(frappe_app):
	names = set()
	for folder, dirs, files in os.walk(os.path.join(frappe_app, "frappe")):
		dirs[:] = [d for d in dirs if d not in ("node_modules", "public", "tests")]
		for f in files:
			if f.endswith(".json") and os.path.basename(folder) == f[:-5]:
				try:
					d = json.load(open(os.path.join(folder, f), encoding="utf-8"))
				except ValueError:
					continue
				if isinstance(d, dict) and d.get("doctype") == "DocType" and d.get("name"):
					names.add(d["name"])
	return names


def resolve(name, kind=""):
	"""The object `name` names in the framework under test, or None. As in the PY-01 ledger, an
	instance attribute or a property resolves at its class, and the rest of the name is not
	followed (the attribute exists once an object does)."""
	parts = name.split(".")
	for i in range(len(parts), 0, -1):
		try:
			obj = importlib.import_module(".".join(parts[:i]))
		except Exception:
			continue
		for p in parts[i:]:
			try:
				if obj is sys.modules.get("frappe") and p in PROXIES:
					obj = load(PROXIES[p])
				else:
					obj = getattr(obj, p)
			except Exception:
				if kind in ("instance attribute", "property") and (inspect.isclass(obj) or isinstance(obj, property)):
					return obj
				return None
		return obj
	return None


def whitelisted(obj):
	try:
		import frappe
		wl = getattr(frappe, "whitelisted", None)
		fn = getattr(obj, "__func__", obj)
		return wl is not None and (fn in wl or obj in wl)
	except Exception:
		return False


def main():
	apps, database, ledger, out = sys.argv[1:5]
	# Frappe prints and sets up faulthandler on import: keep the output to the counts below.
	quiet, real = open(os.devnull, "w"), (sys.stdout, sys.stderr)
	import pymysql
	conn = pymysql.connect(host="mariadb", user="root", password=os.environ["DB_ROOT_PASSWORD"], database=database)
	cur = conn.cursor()
	cur.execute("select name from `tabDocType`")
	doctypes = {r[0] for r in cur.fetchall()}

	# A required framework object is one the framework itself defines: the DocTypes in stock
	# Frappe's source at the pinned commit. Targets that belong to other apps (Lending, Payments),
	# which ERPNext and HRMS link to when those are installed, are listed apart.
	framework = framework_doctypes(os.path.join(apps, "frappe"))
	every = link_targets(apps)
	targets = {k: v for k, v in every.items() if k in framework}
	other_apps = sorted(k for k in every if k not in framework)
	missing_links = {k: v for k, v in sorted(targets.items()) if k not in doctypes}

	rows = [r for r in csv.DictReader(open(ledger, encoding="utf-8")) if r["status"] == "resolved"]
	kinds = {r["symbol"]: r["type"] for r in rows}
	# A method path an app calls may be redirected by `override_whitelisted_methods` (the ledger
	# records where to); the route then resolves at the target.
	redirect = {r["symbol"]: m.group(1) for r in rows if (m := re.match(r"redirected to (\S+) by override_whitelisted_methods", r["detail"]))}
	imports = sorted({r["symbol"] for r in rows if {"py-import", "py-attribute"} & set(r["kinds"].split())})
	routes = sorted({r["symbol"] for r in rows if {"rpc", "py-string"} & set(r["kinds"].split()) and r["whitelisted"] == "yes"})
	missing_imports = [n for n in imports if resolve(n, kinds[n]) is None]
	missing_routes = []
	for n in routes:
		obj = resolve(redirect.get(n, n), kinds[n])
		if obj is None:
			missing_routes.append([n, "not found"])
		elif not whitelisted(obj):
			missing_routes.append([n, "not whitelisted"])

	try:
		import frappe
		origin = os.path.dirname(frappe.__file__)
	except Exception as e:
		origin = f"no frappe package: {e}"
	result = {
		"framework package": origin,
		"database": database,
		"link targets": {"required": len(targets), "unresolved": missing_links, "other apps": other_apps},
		"imports": {"required": len(imports), "unresolved": missing_imports},
		"routes": {"required": len(routes), "unresolved": missing_routes},
	}
	json.dump(result, open(out, "w"), indent=1)
	print(f"framework package: {origin}")
	for k in ("link targets", "imports", "routes"):
		print(f"{k:12}: {result[k]['required']} required, {len(result[k]['unresolved'])} unresolved")
	failed = any(result[k]["unresolved"] for k in ("link targets", "imports", "routes"))
	print("BOT-03:", "FAIL" if failed else "pass")


if __name__ == "__main__":
	main()
