"""Run a stock `bench new-site` and save tabSingles and tabDefaultValue as they are when
init_singles returns, with each Single's rows tagged by the Single being saved.

Usage (from the sites folder): ../env/bin/python record_singles.py OUT.json -- <new-site args>
Nothing in Frappe is changed on disk; init_singles and Document.save are wrapped in this process."""
import json, sys

out = sys.argv[1]
args = sys.argv[sys.argv.index("--") + 1 :]

import frappe
import frappe.installer as installer
from frappe.model.document import Document

snapshot = {}
order = []
orig_init = installer.init_singles
orig_save = Document.save


def save(self, *a, **k):
    if getattr(frappe.flags, "_rec_in_init", False) and self.meta.issingle:
        order.append(self.doctype)
    return orig_save(self, *a, **k)


def init_singles():
    before = frappe.db.sql("select count(*) from tabDefaultValue")[0][0]
    frappe.flags._rec_in_init = True
    try:
        return orig_init()
    finally:
        frappe.flags._rec_in_init = False
        snapshot["defaults_before"] = before
        snapshot["order"] = order
        snapshot["singles"] = [list(map(lambda v: None if v is None else str(v), r)) for r in frappe.db.sql(
            "select doctype, field, value from tabSingles order by doctype, field")]
        snapshot["defaults"] = [dict((k, None if v is None else str(v)) for k, v in r.items()) for r in frappe.db.sql(
            "select * from tabDefaultValue order by parent, defkey, defvalue", as_dict=True)]


installer.init_singles = init_singles
Document.save = save
sys.argv = ["frappe", "frappe", *args]
from frappe.utils.bench_helper import main

try:
    main()
except SystemExit:
    pass
finally:
    json.dump(snapshot, open(out, "w"), indent=1)
    print(f"saved {len(snapshot.get('order', []))} singles, {len(snapshot.get('singles', []))} Singles rows, "
          f"{len(snapshot.get('defaults', []))} DefaultValue rows (before: {snapshot.get('defaults_before')})")
