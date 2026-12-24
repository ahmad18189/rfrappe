"""What a site holds, for tools/db-diff: `db_diff_state.py SITE OUT`, run with stock's Python in the bench's
sites folder. Read only. db-diff takes it before the first pass and after the last one when the corpus sets
STATE_CHECK, so that a case that commits cannot leave anything behind unnoticed."""

import json
import os
import sys

import frappe

SITE, OUT = sys.argv[1], sys.argv[2]
frappe.init(SITE)
frappe.connect()
sql = frappe.db.sql
tables = [r[0] for r in sql("select table_name from information_schema.tables where table_schema=database() and table_type='BASE TABLE' order by 1")]
rows, sums = {}, {}
for t in tables:
	rows[t] = sql(f"select count(*) from `{t}`")[0][0]
for i in range(0, len(tables), 50):
	for name, value in sql("checksum table " + ", ".join(f"`{t}`" for t in tables[i : i + 50])):
		sums[name.split(".", 1)[1]] = value
files = []
for private in (0, 1):
	base = frappe.utils.get_files_path(is_private=private)
	if os.path.isdir(base):
		files += [[private, n, os.path.getsize(os.path.join(base, n))] for n in sorted(os.listdir(base)) if os.path.isfile(os.path.join(base, n))]
state = {
	"System Settings": {f: v for f, v in sql("select field, value from tabSingles where doctype='System Settings'")},
	"rows": rows,
	"content": sums,
	"indexes": [list(r) for r in sql("select table_name, index_name, column_name from information_schema.statistics where table_schema=database() order by 1, 2, seq_in_index")],
	"files": files,
}
frappe.destroy()
with open(OUT, "w") as f:
	json.dump(state, f, indent=1, default=str)
