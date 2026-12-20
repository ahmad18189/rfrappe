"""BOT-03 batch 3: the permission fixture of tools/query-diff, on one stock-built site.

Usage (dev container, cwd the bench's sites folder, the bench's stock python):
  /benches/m5/b/env/bin/python /rfrappe/tools/perm_fixture.py SITE

Run by tools/m5-fixture for every M5 site, so the stock and RFrappe sites of each pair hold the
same records. Idempotent: DocTypes are reloaded from qa_m5's files (a no-op when unchanged) and
every record has a fixed name, owner and timestamps and is inserted only when missing. It never
reads or prints site_config.json values.

What it makes, for the role M5 Clerk and the user m5-clerk@example.com:
  - M5 Perm Ref: DocPerm for System Manager only; Custom DocPerm rows (System Manager full, M5
    Clerk read), which replace the DocPerm rows (frappe:frappe/model/meta.py:638-650).
  - M5 Perm Doc (clerk read/write/create/report at permlevel 0; `secret` at permlevel 1; `phone`,
    `email_addr` and `due` masked; child table M5 Perm Item with a masked `code`), with
    qa_m5.perm's has_permission and permission_query_conditions hooks.
  - M5 Owner Doc (clerk if_owner) and M5 Select Doc (clerk select only).
  - User Permissions of the clerk on M5 Perm Ref: ref-a for every DocType, ref-b only for
    M5 Perm Doc (applicable_for), ref-a the default.
  - DocShare rows: M5 Owner Doc own-admin and M5 Perm Doc d-c shared with the clerk for read,
    and M5 Owner Doc own-other shared with everyone (everyone=1) for read.
  - Custom Fields on M5 Select Doc, for the meta loader's sort_fields (frappe:frappe/model/
    meta.py:547-626): one mid-section (after title), a Section Break after code with a field
    after it, one after the last field (hidden), one pointing at a missing field, and a Select
    and a Data field with an empty default (frappe:frappe/model/create_new.py:98-115).
"""

import sys

import frappe

CLERK = "m5-clerk@example.com"
DOCTYPES = ("m5_perm_ref", "m5_perm_item", "m5_perm_doc", "m5_owner_doc", "m5_select_doc")
BASE = "2026-12-20 01:00:{:02d}.000000"


def stamp(doctype, name, n, owner="Administrator"):
	ts = BASE.format(n)
	frappe.db.sql(
		f"update `tab{doctype}` set creation=%s, modified=%s, owner=%s, modified_by='Administrator' where name=%s",
		(ts, ts, owner, name),
	)


def ensure(doctype, name, n, owner="Administrator", **values):
	if not frappe.db.exists(doctype, name):
		doc = frappe.get_doc({"doctype": doctype, **values})
		doc.insert(ignore_permissions=True, set_name=name)
	stamp(doctype, name, n, owner)


def ensure_children(parent, rows):
	for i, (row_name, values) in enumerate(rows, 1):
		if not frappe.db.exists("M5 Perm Item", row_name):
			frappe.db.sql(
				"insert into `tabM5 Perm Item` (name, parent, parenttype, parentfield, idx, item, ref, code,"
				" creation, modified, owner, modified_by, docstatus)"
				" values (%s, %s, 'M5 Perm Doc', 'lines', %s, %s, %s, %s, %s, %s, 'Administrator', 'Administrator', 0)",
				(row_name, parent, i, values["item"], values["ref"], values["code"], BASE.format(i), BASE.format(i)),
			)


def main(site):
	frappe.init(site)
	frappe.connect()
	frappe.set_user("Administrator")
	for dt in DOCTYPES:
		frappe.reload_doc("qa_m5", "doctype", dt)
	frappe.db.commit()

	if not frappe.db.exists("Custom DocPerm", {"parent": "M5 Perm Ref"}):
		for name, values in (
			("m5-cdp-sm", {"role": "System Manager", "read": 1, "write": 1, "create": 1, "delete": 1}),
			("m5-cdp-clerk", {"role": "M5 Clerk", "read": 1}),
		):
			frappe.get_doc(
				{"doctype": "Custom DocPerm", "parent": "M5 Perm Ref", "parenttype": "DocType",
				 "parentfield": "permissions", "permlevel": 0, **values}
			).insert(ignore_permissions=True, set_name=name)
	for i, name in enumerate(("m5-cdp-sm", "m5-cdp-clerk"), 5):
		stamp("Custom DocPerm", name, i)

	for i, name in enumerate(("ref-a", "ref-b", "ref-c"), 1):
		ensure("M5 Perm Ref", name, i, title=name)
	docs = (
		("d-a", {"ref": "ref-a", "other_ref": "ref-c", "amount": 10, "phone": "5551234567",
				 "email_addr": "a@example.com", "due": "2026-01-02", "secret": "s-a"}),
		("d-b", {"ref": "ref-b", "amount": 20, "phone": "12", "secret": "s-b"}),
		("d-c", {"ref": "ref-c", "amount": 30, "secret": "s-c"}),
		("d-empty", {"amount": 40}),
		("pq-hidden", {"ref": "ref-a", "amount": 50}),
		("hp-denied", {"ref": "ref-a", "amount": 60}),
	)
	for i, (name, values) in enumerate(docs, 10):
		ensure("M5 Perm Doc", name, i, title=name, **values)
	ensure_children(
		"d-a",
		(("d-a-1", {"item": "i1", "ref": "ref-a", "code": "c-1"}),
		 ("d-a-2", {"item": "i2", "ref": "ref-c", "code": "c-2"})),
	)
	ensure_children("d-b", (("d-b-1", {"item": "i3", "ref": "ref-b", "code": "c-3"}),))
	for i, (name, owner) in enumerate(
		(("own-clerk", CLERK), ("own-admin", "Administrator"), ("own-other", "Administrator"), ("own-hidden", CLERK)),
		20,
	):
		ensure("M5 Owner Doc", name, i, owner=owner, title=name, amount=i)
	for i, name in enumerate(("s-1", "s-2"), 30):
		ensure("M5 Select Doc", name, i, title=name, code=f"C{i}", hidden=f"H{i}")

	for i, (name, values) in enumerate(
		(
			("m5-up-a", {"allow": "M5 Perm Ref", "for_value": "ref-a", "apply_to_all_doctypes": 1, "is_default": 1}),
			("m5-up-b", {"allow": "M5 Perm Ref", "for_value": "ref-b", "apply_to_all_doctypes": 0,
						 "applicable_for": "M5 Perm Doc"}),
		),
		40,
	):
		ensure("User Permission", name, i, user=CLERK, **values)
	for i, (name, dt, docname) in enumerate(
		(("m5-share-a", "M5 Owner Doc", "own-admin"), ("m5-share-b", "M5 Perm Doc", "d-c")), 50
	):
		ensure("DocShare", name, i, user=CLERK, share_doctype=dt, share_name=docname, read=1, notify_by_email=0)
	ensure("DocShare", "m5-share-c", 52, everyone=1, share_doctype="M5 Owner Doc", share_name="own-other", read=1,
		   notify_by_email=0)

	for i, (fieldname, fieldtype, insert_after, extra) in enumerate(
		(
			("cf_mid", "Data", "title", {"default": ""}),
			("cf_sec", "Section Break", "code", {}),
			("cf_after_sec", "Data", "cf_sec", {}),
			("cf_last", "Int", "hidden", {}),
			("cf_missing", "Data", "no_such_field", {}),
			("cf_sel", "Select", "cf_last", {"options": "A\nB", "default": ""}),
		),
		53,
	):
		name = f"M5 Select Doc-{fieldname}"
		if not frappe.db.exists("Custom Field", name):
			frappe.get_doc(
				{"doctype": "Custom Field", "dt": "M5 Select Doc", "fieldname": fieldname, "label": fieldname,
				 "fieldtype": fieldtype, "insert_after": insert_after, **extra}
			).insert(ignore_permissions=True)
		stamp("Custom Field", name, i)
	frappe.db.commit()
	frappe.clear_cache()
	frappe.destroy()


main(sys.argv[1])
