"""Run a stock `bench new-site` and record every write `after_install` makes, tagged by the
after_install sub-step and the controller method that made it.

Usage (from the sites folder): ../env/bin/python record_after_install.py OUT.json -- <new-site args>
Nothing in Frappe is changed on disk; Database.sql is wrapped in this process only. Values are
not recorded, only statement kinds, tables and the code that ran them."""
import collections, json, re, sys, traceback

out = sys.argv[1]
args = sys.argv[sys.argv.index("--") + 1 :]

import frappe.database.database as dbmod
import frappe.utils.install as inst

SUBSTEPS = {"create_user_type", "install_basic_docs", "make_home_folder", "import_country_and_currency",
            "sync_languages", "add_roles", "update_password", "set_default", "_clear_test_log",
            "add_standard_navbar_items", "install_notification_types", "install_notification_templates", "save"}
WRITE = re.compile(r"^\s*(insert|replace|update|delete)\b(?:\s+ignore)?(?:\s+into|\s+from)?\s+`?([^`\s(]+)`?", re.I)
active = [False]
counts = collections.Counter()
order = []
orig_sql = dbmod.Database.sql
orig_after = inst.after_install


def where(stack):
    names = [(f.filename, f.name) for f in stack]
    sub = next((n for p, n in names if n in SUBSTEPS and ("frappe/utils/install.py" in p or n in ("add_roles", "update_password", "make_home_folder", "save", "set_default", "install_notification_types", "install_notification_templates", "_clear_test_log", "add_standard_navbar_items", "sync_languages", "import_country_and_currency"))), "other")
    # innermost frame inside a doctype controller
    ctrl = next((f"{p.split('frappe/')[-1]}:{n}" for p, n in reversed(names) if "/doctype/" in p), "")
    return sub, ctrl


def sql(self, query, *a, **k):
    if active[0] and isinstance(query, str):
        m = WRITE.match(query)
        if m:
            sub, ctrl = where(traceback.extract_stack()[:-1])
            key = (sub, m.group(1).lower(), m.group(2), ctrl)
            if key not in counts:
                order.append(key)
            counts[key] += 1
    return orig_sql(self, query, *a, **k)


def after_install():
    active[0] = True
    try:
        return orig_after()
    finally:
        active[0] = False


dbmod.Database.sql = sql
inst.after_install = after_install
sys.argv = ["frappe", "frappe", *args]
from frappe.utils.bench_helper import main

try:
    main()
except SystemExit:
    pass
finally:
    json.dump([[*k, counts[k]] for k in order], open(out, "w"), indent=1)
    print(f"recorded {sum(counts.values())} writes in {len(counts)} kinds")
