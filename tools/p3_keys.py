"""Run with the stock environment from the bench's sites/: generate API keys through stock
(frappe:frappe/core/doctype/user/user.py:1701-1717) for Administrator, the clerk and (where it exists) m5-clerk2 on each site
and write them to a mode-600 file outside the repository. Nothing secret is printed."""

import json
import os
import sys

import frappe
from frappe.core.doctype.user.user import generate_keys

out, sites = sys.argv[1], sys.argv[2:]
keys = {}
for site in sites:
	frappe.init(site, sites_path=".")
	frappe.connect()
	frappe.set_user("Administrator")
	keys[site] = {}
	# m5-clerk2 (BOT-03 batch 5b, tools/perm_fixture.py qa5b_fixture) exists where the 5b fixture ran.
	for user in ("Administrator", "m5-clerk@example.com", "m5-clerk2@example.com"):
		if not frappe.db.exists("User", user):
			continue
		pair = generate_keys(user)
		keys[site][user] = f"{pair['api_key']}:{pair['api_secret']}"
	# The sites skip the setup wizard, so System Settings cannot be saved whole (language and
	# time_zone are mandatory); set the one field.
	frappe.db.set_single_value("System Settings", "allow_error_traceback", 0)
	frappe.db.commit()
	frappe.destroy()
fd = os.open(out + ".tmp", os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600)
with os.fdopen(fd, "w") as f:
	json.dump(keys, f)
os.replace(out + ".tmp", out)
os.chmod(out, 0o600)
print(f"keys for {len(sites)} sites written")
