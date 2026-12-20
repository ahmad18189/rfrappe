"""Run with the stock environment from the bench's sites/: generate API keys through stock
(frappe:frappe/core/doctype/user/user.py:1701-1717) for Administrator and the clerk on each site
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
	for user in ("Administrator", "m5-clerk@example.com"):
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
