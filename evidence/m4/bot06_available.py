"""BOT-06: is a site available to stock Frappe? Run with stock Frappe's Python, in the sites folder.

    python -I bot06_available.py <site> [<site> ...]

For each: whether `get_sites` lists it (what `--site all`, the scheduler and bench use), and
whether `frappe.init` and `frappe.connect` succeed for it (what a request does,
frappe:frappe/app.py:190-203).
"""
import io, sys, contextlib
import frappe
from frappe.utils import get_sites

listed = get_sites(".")
for site in sys.argv[1:]:
	try:
		with contextlib.redirect_stdout(io.StringIO()):
			frappe.init(site, sites_path=".", force=True)
			frappe.connect()
			n = frappe.db.sql("select count(*) from tabDocType")[0][0]
		opens = f"opens ({n} DocTypes)"
	except BaseException as e:
		opens = f"refused ({type(e).__name__})"
	finally:
		try:
			frappe.destroy()
		except BaseException:
			pass
	print(f"  {site}: listed by get_sites {site in listed}; init and connect: {opens}")
