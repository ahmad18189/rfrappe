"""BOT-03 batch 3: the permission fixture of tools/query-diff, on one stock-built site.

Usage (dev container, cwd the bench's sites folder, the bench's stock python):
  /benches/m5/b/env/bin/python /rfrappe/tools/perm_fixture.py SITE

Run by tools/m5-fixture for every M5 site, so the stock and RFrappe sites of each pair hold the
same records. Idempotent: DocTypes are reloaded from qa_m5's files (a no-op when unchanged) and
every record has a fixed name, owner and timestamps and is inserted only when missing (the batch
5c rows are also put back when a case changed them). It never reads or prints site_config.json
values.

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
# BOT-03 batch 4b (tools/docs_corpus.py, mapper, rename and workflow cases): child before parent.
DOCTYPES_4B = (
	"m5_map_target_item", "m5_map_target", "m5_rename_item", "m5_rename_doc", "m5_rename_link_item",
	"m5_rename_link", "m5_rename_settings", "m5_flow_doc",
	# QA's batch 4b cases (tools/docs4b_qa_cases.py)
	"m5_map_mirror", "m5_auto_doc", "m5_toggle", "m5_rename_log", "m5_sub_link", "m5_flow_sub",
)
WORKFLOW_STATES = ("M5 Draft", "M5 Approved", "M5 Rejected", "M5 Cancelled")
WORKFLOW_ACTIONS = ("M5 Approve", "M5 Reject", "M5 Reopen", "M5 Cancel")
BASE = "2026-12-20 01:00:{:02d}.000000"


def stamp(doctype, name, n, owner="Administrator", base=BASE):
	ts = base.format(n)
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
	workflow_fixture()
	frappe.db.commit()
	frappe.clear_cache()
	frappe.destroy()


def workflow_fixture():
	"""BOT-03 batch 4b: the Workflow "M5 Flow" on M5 Flow Doc (submittable, field workflow_state),
	with its states and actions. Each state's next transitions are allowed to one role only, so
	the Workflow Action stock creates has one permitted role. Inserted through stock, only when
	missing, with fixed timestamps."""
	for dt in DOCTYPES_4B:
		frappe.reload_doc("qa_m5", "doctype", dt)
	frappe.db.commit()
	for i, state in enumerate(WORKFLOW_STATES, 32):
		ensure("Workflow State", state, i, workflow_state_name=state, style="")
	for i, action in enumerate(WORKFLOW_ACTIONS, 36):
		ensure("Workflow Action Master", action, i, workflow_action_name=action)
	if not frappe.db.exists("Workflow", "M5 Flow"):
		frappe.get_doc(
			{
				"doctype": "Workflow",
				"workflow_name": "M5 Flow",
				"document_type": "M5 Flow Doc",
				"is_active": 1,
				"send_email_alert": 0,
				"workflow_state_field": "workflow_state",
				"states": [
					{"state": "M5 Draft", "doc_status": "0", "allow_edit": "System Manager"},
					{"state": "M5 Rejected", "doc_status": "0", "allow_edit": "M5 Clerk",
					 "update_field": "memo", "update_value": "rejected"},
					{"state": "M5 Approved", "doc_status": "1", "allow_edit": "System Manager"},
					{"state": "M5 Cancelled", "doc_status": "2", "allow_edit": "System Manager"},
				],
				"transitions": [
					{"state": "M5 Draft", "action": "M5 Approve", "next_state": "M5 Approved",
					 "allowed": "System Manager", "allow_self_approval": 1},
					{"state": "M5 Draft", "action": "M5 Reject", "next_state": "M5 Rejected",
					 "allowed": "System Manager", "allow_self_approval": 1},
					{"state": "M5 Rejected", "action": "M5 Reopen", "next_state": "M5 Draft",
					 "allowed": "M5 Clerk", "allow_self_approval": 0},
					{"state": "M5 Approved", "action": "M5 Cancel", "next_state": "M5 Cancelled",
					 "allowed": "System Manager", "allow_self_approval": 1},
				],
			}
		).insert(ignore_permissions=True)
	stamp("Workflow", "M5 Flow", 42)
	qa4b_fixture()
	qa5a_fixture()
	qa5b_fixture()
	qa5c_fixture()
	qa1b_fixture()


QA4B_STATES = ("S Draft", "S A", "S B", "S Approved", "S Revised", "S Expr", "S Broken", "S Clerk")
QA4B_ACTIONS = ("S Go", "S Cond", "S Submit", "S Revise", "S Back", "S Expr", "S Broken", "S Clerk Go", "S Cond DB")


BASE2 = "2026-12-20 01:01:{:02d}.000000"


def ensure2(doctype, name, n, **values):
	if not frappe.db.exists(doctype, name):
		frappe.get_doc({"doctype": doctype, **values}).insert(ignore_permissions=True, set_name=name)
	stamp(doctype, name, n, base=BASE2)


def qa4b_fixture():
	"""QA's batch 4b cases (tools/docs4b_qa_cases.py): the Workflow "M5 Flow 2" on M5 Flow Sub
	(two transitions with one action, a condition from S Expr, expression update values, 1 -> 1, and a 1 -> 0
	transition stock's Workflow.validate refuses, so its row is inserted by SQL), a Custom Field
	Link to M5 Rename Doc on M5 Rename Log, a custom DocType to rename, and an M5 Toggle record.
	Inserted through stock, only when missing, with fixed timestamps."""
	for i, state in enumerate(QA4B_STATES, 1):
		ensure2("Workflow State", state, i, workflow_state_name=state, style="")
	for i, action in enumerate(QA4B_ACTIONS, 11):
		ensure2("Workflow Action Master", action, i, workflow_action_name=action)
	sm = "System Manager"
	if not frappe.db.exists("Workflow", "M5 Flow 2"):
		st = lambda state, ds, **k: {"state": state, "doc_status": ds, "allow_edit": k.pop("allow_edit", sm), **k}
		tr = lambda state, action, nxt, **k: {"state": state, "action": action, "next_state": nxt,
			"allowed": k.pop("allowed", sm), "allow_self_approval": 1, **k}
		frappe.get_doc(
			{
				"doctype": "Workflow",
				"workflow_name": "M5 Flow 2",
				"document_type": "M5 Flow Sub",
				"is_active": 1,
				"send_email_alert": 0,
				"workflow_state_field": "workflow_state",
				"states": [
					st("S Draft", "0"), st("S A", "0"), st("S B", "0"), st("S Approved", "1"), st("S Revised", "1"),
					st("S Expr", "0", update_field="amount", update_value="doc.amount * 2", evaluate_as_expression=1),
					st("S Broken", "0", update_field="amount", update_value="doc.nope(", evaluate_as_expression=1),
					st("S Clerk", "0", allow_edit="M5 Clerk"),
				],
				"transitions": [
					tr("S Draft", "S Go", "S A"),
					tr("S Draft", "S Go", "S B"),
					# From S Expr: stock evaluates a condition (safe_eval) whenever a document reaches the
					# transition's state (get_transitions, process_workflow_actions), so it sits on a path
					# only the expression cases take.
					tr("S Expr", "S Cond", "S Approved", condition="doc.amount > 5"),
					tr("S B", "S Submit", "S Approved"),
					tr("S Approved", "S Revise", "S Revised"),
					tr("S Draft", "S Expr", "S Expr"),
					tr("S Draft", "S Broken", "S Broken"),
					tr("S Draft", "S Clerk Go", "S Clerk", allowed="M5 Clerk"),
				],
			}
		).insert(ignore_permissions=True)
	stamp("Workflow", "M5 Flow 2", 21, base=BASE2)
	# DocField rows get random names at each reload, so two sites list a DocType's Link fields in
	# different orders where stock reads them with no ORDER BY (get_link_fields,
	# frappe:frappe/model/rename_doc.py:458-515). Name qa_m5's rows the same on every site.
	frappe.db.sql(
		"update `tabDocField` set name = concat('qa-', parent, '-', fieldname)"
		" where parent in (select name from `tabDocType` where module = 'QA M5') and name not like 'qa-%'"
	)
	# A first version of this fixture had the condition on S Draft.
	frappe.db.sql(
		"update `tabWorkflow Transition` set state='S Expr', next_state='S Approved'"
		" where parent='M5 Flow 2' and action='S Cond'"
	)
	if not frappe.db.exists("Workflow Transition", "qa4b-illegal"):
		frappe.db.sql(
			"insert into `tabWorkflow Transition` (name, parent, parenttype, parentfield, idx, state, action,"
			" next_state, allowed, allow_self_approval, creation, modified, owner, modified_by, docstatus)"
			" values ('qa4b-illegal', 'M5 Flow 2', 'Workflow', 'transitions', 99, 'S Approved', 'S Back', 'S Draft',"
			" %s, 1, %s, %s, 'Administrator', 'Administrator', 0)",
			(sm, BASE2.format(22), BASE2.format(22)),
		)
	# A second condition, through frappe.db.get_value; added by SQL like qa4b-illegal, since the
	# Workflow exists already on sites made by an earlier run.
	if not frappe.db.exists("Workflow Transition", "qa4b-cond-db"):
		frappe.db.sql(
			"insert into `tabWorkflow Transition` (name, parent, parenttype, parentfield, idx, state, action,"
			" next_state, allowed, allow_self_approval, `condition`, creation, modified, owner, modified_by, docstatus)"
			" values ('qa4b-cond-db', 'M5 Flow 2', 'Workflow', 'transitions', 98, 'S Expr', 'S Cond DB', 'S Approved',"
			" %s, 1, %s, %s, %s, 'Administrator', 'Administrator', 0)",
			(sm, 'frappe.db.get_value("M5 Flow Sub", doc.name, "amount") > 5', BASE2.format(25), BASE2.format(25)),
		)
	if not frappe.db.exists("Custom Field", "M5 Rename Log-cf_rename_doc"):
		frappe.get_doc(
			{"doctype": "Custom Field", "dt": "M5 Rename Log", "fieldname": "cf_rename_doc", "label": "CF Rename Doc",
			 "fieldtype": "Link", "options": "M5 Rename Doc", "insert_after": "auto"}
		).insert(ignore_permissions=True)
	stamp("Custom Field", "M5 Rename Log-cf_rename_doc", 23, base=BASE2)
	if not frappe.db.exists("DocType", "M5 Scratch Type") and not frappe.db.exists("DocType", "M5 Scratch Type 2"):
		frappe.get_doc(
			{"doctype": "DocType", "name": "M5 Scratch Type", "module": "QA M5", "custom": 1, "autoname": "hash",
			 "fields": [{"fieldname": "note", "fieldtype": "Data", "label": "Note"}],
			 "permissions": [{"role": "System Manager", "read": 1, "write": 1, "create": 1, "delete": 1}]}
		).insert(ignore_permissions=True)
	ensure2("M5 Toggle", "tg-a", 24, title="tg-a")
	# Left by an earlier run of "qa4b fx rename DocType" on stock (the rename commits).
	frappe.db.sql("delete from `tabComment` where reference_doctype='DocType' and reference_name like 'M5 Scratch Type%%'")
	frappe.clear_cache()
	frappe.db.commit()


BASE3 = "2026-12-20 01:02:{:02d}.000000"
QA5A_ROWS = (
	# name, label_text, city, enabled, ref, other_ref, amount, idx, extra
	("s-alpha", "Alpha", "Cairo", 1, "ref-a", None, 3, 0,
	 {"_assign": '["m5-clerk@example.com", "nobody@example.com"]',
	  "_comments": '[{"comment": "c1", "by": "Administrator", "name": "q5c-1"}, {"comment": "c2", "by": "Administrator", "name": "q5c-2"}]',
	  "image": "/files/a.png", "starts_on": "2026-12-01 10:00:00", "kind": "A", "colour": "#ff0000"}),
	("s-alpine", "alpine", "Alpha City", 1, "ref-b", None, 1, 0, {"ends_on": "2026-12-05 09:00:00", "kind": "B"}),
	("s-beta", "Beta", "back\\", 0, None, None, None, 0, {"kind": "A"}),
	("s-gamma", "s-gamma", None, 1, "ref-c", "ref-c", None, 2, {}),
	("s-pct", "100% off @home", None, 1, None, None, None, 0, {}),
	("s-tie1", "Tie", None, 1, None, None, None, 0, {}),
	("s-tie2", "Tie", None, 1, None, None, None, 0, {}),
)


def qa5a_fixture():
	"""QA's batch 5a cases (tools/desk5a_corpus.py): M5 Search Doc and its child M5 Search Item, with
	the rows of QA's batch 5a case list (section 0.2), inserted by SQL with fixed names and timestamps
	(s-tie1 and s-tie2 share theirs, so only `name asc` orders them)."""
	for dt in ("m5_search_item", "m5_search_doc"):
		frappe.reload_doc("qa_m5", "doctype", dt)
	frappe.db.commit()
	for n, (name, label, city, enabled, ref, other_ref, amount, idx, extra) in enumerate(QA5A_ROWS, 1):
		if frappe.db.exists("M5 Search Doc", name):
			continue
		ts = BASE3.format(50 if name.startswith("s-tie") else n)
		values = {"name": name, "code": name, "label_text": label, "city": city, "enabled": enabled, "ref": ref,
			"other_ref": other_ref, "amount": amount, "idx": idx, "creation": ts, "modified": ts,
			"owner": "Administrator", "modified_by": "Administrator", "docstatus": 0, **extra}
		values = {k: v for k, v in values.items() if v is not None}  # NOT NULL Int/Check columns keep their default
		cols = ", ".join(f"`{k}`" for k in values)
		frappe.db.sql(f"insert into `tabM5 Search Doc` ({cols}) values ({', '.join(['%s'] * len(values))})", tuple(values.values()))
	frappe.db.sql(
		"update `tabDocField` set name = concat('qa-', parent, '-', fieldname)"
		" where parent in ('M5 Search Doc', 'M5 Search Item') and name not like 'qa-%'"
	)
	frappe.clear_cache()
	frappe.db.commit()


BASE4 = "2026-12-20 01:03:{:02d}.000000"
QA5B_DOCTYPES = ("m5_assign_doc", "m5_assign_single", "m5_plain_doc", "m5_nocols", "m5_event_holder")
# email, first_name, roles, extra User fields
QA5B_USERS = (
	("m5-other@example.com", "M5 Other", (), {"language": "de"}),
	("m5-follow@example.com", "M5 Follow", ("M5 Clerk",), {"follow_assigned_documents": 1, "follow_commented_documents": 1,
		"follow_liked_documents": 1, "follow_shared_documents": 1, "document_follow_notify": 1}),
	("m5-off@example.com", "M5 Off", ("M5 Clerk",), {}),
	("m5-disabled@example.com", "M5 Disabled", ("M5 Clerk",), {}),
	("m5-web@example.com", "M5 Web", (), {"user_type": "Website User"}),
	("m5-nomention@example.com", "M5 NoMention", ("M5 Clerk",), {"allowed_in_mentions": 0}),
	("m5-clerk2@example.com", "M5 Clerk2", ("M5 Clerk",), {}),
)
# name, subject, owner, extra
QA5B_ROWS = (
	("q5b-a1", "q5b-a1 subject", "Administrator", {}),
	("q5b-a2", "q5b-a2 subject", "Administrator", {}),
	("q5b-a3", "q5b-a3 subject", CLERK, {}),
	("q5b-route", "q5b-route subject", "Administrator", {"route": "qa5b/route"}),
	("q5b-html", '<i>x</i> & "y"', "Administrator", {}),
	("q5b-blank", None, "Administrator", {}),
)


def qa5b_fixture():
	"""QA's batch 5b cases (tools/desk5b_corpus.py, internal/qa5b-cases.md 0.2): M5 Assign Doc
	(track_changes, assigned_to) and its rows, M5 Assign Single, M5 Plain Doc, M5 NoCols (whose
	_user_tags, _liked_by, _assign and _comments columns are dropped), M5 Event Holder, the
	Notification Type "QA5B Self", and seven users made through stock's User controller (so each
	gets its Notification Settings), with fixed timestamps. m5-clerk2 has User Permissions on User
	for itself and m5-follow only."""
	for dt in QA5B_DOCTYPES:
		frappe.reload_doc("qa_m5", "doctype", dt)
	frappe.db.commit()
	for n, (email, first_name, roles, extra) in enumerate(QA5B_USERS, 1):
		if not frappe.db.exists("User", email):
			frappe.get_doc({"doctype": "User", "email": email, "first_name": first_name, "send_welcome_email": 0,
				"roles": [{"role": r} for r in roles], **{k: v for k, v in extra.items() if k != "user_type"}}).insert(ignore_permissions=True)
		if extra.get("user_type"):
			frappe.db.set_value("User", email, "user_type", extra["user_type"])
		ts = BASE4.format(n)
		frappe.db.sql("update tabUser set creation=%s, modified=%s where name=%s", (ts, ts, email))
	frappe.db.set_value("User", "m5-disabled@example.com", "enabled", 0)
	frappe.db.set_value("Notification Settings", "m5-off@example.com", "enabled", 0)
	frappe.db.sql("update `tabNotification Settings` set seen=1")
	for i, allowed in enumerate(("m5-clerk2@example.com", "m5-follow@example.com"), 20):
		name = f"qa5b-up-{i}"
		if not frappe.db.exists("User Permission", name):
			frappe.db.sql(
				"insert into `tabUser Permission` (name, user, allow, for_value, apply_to_all_doctypes, is_default,"
				" hide_descendants, creation, modified, owner, modified_by, docstatus)"
				" values (%s, 'm5-clerk2@example.com', 'User', %s, 1, 0, 0, %s, %s, 'Administrator', 'Administrator', 0)",
				(name, allowed, BASE4.format(i), BASE4.format(i)),
			)
	if not frappe.db.exists("Notification Type", "QA5B Self"):
		frappe.db.sql(
			"insert into `tabNotification Type` (name, type_name, enabled, creation, modified, owner, modified_by, docstatus)"
			" values ('QA5B Self', 'QA5B Self', 1, %s, %s, 'Administrator', 'Administrator', 0)",
			(BASE4.format(30), BASE4.format(30)),
		)
	for n, (name, subject, owner, extra) in enumerate(QA5B_ROWS, 31):
		if not frappe.db.exists("M5 Assign Doc", name):
			ts = BASE4.format(n)
			values = {"name": name, "code": name, "subject": subject, "creation": ts, "modified": ts, "owner": owner,
				"modified_by": "Administrator", "docstatus": 0, **extra}
			values = {k: v for k, v in values.items() if v is not None}
			cols = ", ".join(f"`{k}`" for k in values)
			frappe.db.sql(f"insert into `tabM5 Assign Doc` ({cols}) values ({', '.join(['%s'] * len(values))})", tuple(values.values()))
	for dt, name, n in (("M5 Plain Doc", "q5b-p1", 40), ("M5 NoCols", "q5b-n1", 41)):
		if not frappe.db.exists(dt, name):
			ts = BASE4.format(n)
			frappe.db.sql(
				f"insert into `tab{dt}` (name, code, creation, modified, owner, modified_by, docstatus)"
				" values (%s, %s, %s, %s, 'Administrator', 'Administrator', 0)", (name, name, ts, ts))
	for col in ("_user_tags", "_liked_by", "_assign", "_comments"):
		frappe.db.sql_ddl(f"alter table `tabM5 NoCols` drop column if exists {col}")
	frappe.db.sql(
		"update `tabDocField` set name = concat('qa-', parent, '-', fieldname)"
		" where parent in ('M5 Assign Doc', 'M5 Assign Single', 'M5 Plain Doc', 'M5 NoCols', 'M5 Event Holder')"
		" and name not like 'qa-%'"
	)
	frappe.clear_cache()
	frappe.db.commit()


FORM5C = ("M5 Form Item", "M5 Form Multi", "M5 Form Twin A", "M5 Form Twin B", "M5 Form Submit Item", "M5 Form Label", "M5 Form Doc",
	"M5 Form Link", "M5 Form Twin", "M5 Form Hidden", "M5 Form Submit", "M5 Form Exempt")
BASE5C = "2026-01-02 00:00:00.000000"
CLERK5C, OTHER5C = "m5-clerk@example.com", "m5-other@example.com"
FORM5C_ROWS = (
	("M5 Form Label", "q5c-l1", {"code": "q5c-l1", "label": "Label One"}),
	("M5 Form Label", "q5c-l2", {"code": "q5c-l2"}),
	("M5 Form Label", "q5c-l3", {"code": "q5c-l3", "label": "Label Three"}),
	# linked by q5c-f1, whose save checks its links; their names stay outside the q5c% clean-up
	("M5 Order", "m5f-order", {"title": "m5f-order"}),
	("M5 Form Submit", "m5f-submit", {"title": "m5f-submit", "amount": 1}),
	("M5 Form Doc", "q5c-f1", {"title": "q5c-f1", "subject": "F one", "state": "Open", "order": "m5f-order", "submit_ref": "m5f-submit",
		"label_ref": "q5c-l1", "secret_ref": "q5c-l3", "ref_type": "M5 Form Label", "ref_name": "q5c-l2", "party": OTHER5C, "amount": 5,
		"secret": "s-f1", "phone": "5551234567", "starts_on": "2026-01-03", "ends_on": "2026-01-04", "modified_by": CLERK5C}),
	("M5 Form Item", "q5c-f1-1", {"parent": "q5c-f1", "parenttype": "M5 Form Doc", "parentfield": "lines", "idx": 1, "item": "one",
		"label_ref": "q5c-l3", "order_ref": "m5f-order", "qty": 1, "cost": 7, "code": "code-1"}),
	("M5 Form Item", "q5c-f1-2", {"parent": "q5c-f1", "parenttype": "M5 Form Doc", "parentfield": "lines", "idx": 2, "item": "two", "qty": 2, "cost": 8}),
	("M5 Form Multi", "q5c-f1-l1", {"parent": "q5c-f1", "parenttype": "M5 Form Doc", "parentfield": "labels", "idx": 1, "label": "q5c-l1"}),
	("M5 Form Doc", "q5c-f2", {"title": "q5c-f2", "owner": CLERK5C}),
	("M5 Form Doc", "q5c-denied", {"title": "q5c-denied"}),
	("M5 Form Doc", "q5c-fail", {"title": "q5c-fail"}),
	("M5 Form Doc", "q5c-hookfail", {"title": "q5c-hookfail"}),
	("M5 Form Doc", "q5c f/3 &é", {"title": "q5c f/3 &é"}),
	("M5 Auto Doc", 900001, {}),
)


def qa5c_fixture():
	"""QA's batch 5c cases (tools/desk5c_corpus.py): the M5 Form DocTypes (views, seen, masks,
	permission levels, a dashboard with links, form assets, a background queue, an exempt DocType) and
	their rows by SQL, with fixed names and `modified` = `creation`, which the cases' clean-up relies on."""
	for dt in FORM5C:
		frappe.reload_doc("qa_m5", "doctype", frappe.scrub(dt))
	frappe.db.commit()
	for dt, name, values in FORM5C_ROWS:
		row = {"name": name, "creation": BASE5C, "modified": BASE5C, "owner": "Administrator", "modified_by": "Administrator",
			"docstatus": 0, "idx": 0, **values}
		if frappe.db.exists(dt, name):
			# an older version of the cases saved some of these rows and did not put them back
			frappe.db.sql(f"update `tab{dt}` set {', '.join(f'`{k}`=%s' for k in row)} where name=%s", (*row.values(), name))
		else:
			cols = ", ".join(f"`{k}`" for k in row)
			frappe.db.sql(f"insert into `tab{dt}` ({cols}) values ({', '.join(['%s'] * len(row))})", tuple(row.values()))
	frappe.db.sql(
		"update `tabDocField` set name = concat('qa-', parent, '-', fieldname)"
		" where parent in %s and name not like 'qa-%%'", (FORM5C,)
	)
	# the `links` rows have hash names; the cases read them back
	frappe.db.sql(
		"update `tabDocType Link` set name = concat('qa-', parent, '-', idx) where parent='M5 Form Doc' and name not like 'qa-%%'"
	)
	frappe.clear_cache()
	frappe.db.commit()


# QA's batch 1b cases (tools/utils1b_qa_cases.py), QA's code as given.
BASE5 = "2026-12-20 01:04:{:02d}.000000"
QA1B_DOCTYPES = ("m5_tree_item", "m5_tree", "m5_tree_own", "m5_goal", "m5_goal_entry")
TREEUSER = "m5-tree@example.com"
# name, parent, is_group, lft, rgt
QA1B_TREE = (
	("t-root", "", 1, 1, 20), ("t-a", "t-root", 1, 2, 9), ("t-a1", "t-a", 0, 3, 4), ("t-a2", "t-a", 1, 5, 8),
	("t-a2x", "t-a2", 0, 6, 7), ("t-b", "t-root", 1, 10, 15), ("t-b1", "t-b", 0, 11, 12), ("t-b2", "t-b", 0, 13, 14),
	("t-c", "t-root", 0, 16, 17), ("t-d", "t-root", 1, 18, 19),
)
# Two roots, one with a NULL parent and one with '': stock treats them differently (0.1 row 7).
QA1B_OWN = (("o-1", None, 1, 1, 6), ("o-2", "o-1", 1, 2, 5), ("o-3", "o-2", 0, 3, 4), ("o-9", "", 1, 7, 8))
QA1B_GOALS = (
	("q1b-g1", {"currency": "INR", "target": 200, "total": 150, "node": "t-a"}),
	("q1b-g2", {"target": 0, "total": 7.5}),  # its history: goal_dates()
	("q1b-g3", {"target": 10, "total": 3, "history": "junk {"}),
)
# name, goal, amount, months before this one, day, kind, node. Changed from QA's list, whose fixed dates of 2025-12 to
# 2026-12 leave the route's 12-month window from January 2027: goal_dates() sets the dates at each run.
QA1B_ENTRIES = (
	("q1b-e1", "q1b-g1", 100, 0, 3, "A", "t-a"), ("q1b-e2", "q1b-g1", 50, 0, 10, "A", "t-b"),
	("q1b-e3", "q1b-g1", 70, 1, 5, "B", "t-a1"), ("q1b-e4", "q1b-g1", 30, 5, 1, "B", None),
	("q1b-e5", "q1b-g1", 20, 12, 15, "A", "t-a"), ("q1b-e6", "q1b-g3", 9, 0, 1, "A", None),
)
# doctype, name, content. MyISAM ignores a word found in half the rows or more, so the fillers matter.
QA1B_SEARCH = (
	("M5 Search Doc", "s-alpha", "Label : quokkaword alphaonly"), ("M5 Search Doc", "s-beta", "Label : quokkaword betaonly"),
	("M5 Search Doc", "s-gone", "Label : quokkaword gone"), ("M5 Perm Doc", "d-a", "Title : quokkaword permdoc"),
	("M5 Perm Doc", "hp-denied", "Title : quokkaword denied"), ("M5 Owner Doc", "own-admin", "Title : quokkaword owned"),
	("M5 Goal", "q1b-g1", "Title : quokkaword notallowed"),
) + tuple(("M5 Order", f"q1b-filler-{i}", f"Title : fillerword{i} nothing") for i in range(20))


def insert_rows(doctype, rows, base, first):
	for n, (name, values) in enumerate(rows, first):
		if frappe.db.exists(doctype, name):
			continue
		ts = base.format(n)
		values = {"name": name, "creation": ts, "modified": ts, "owner": "Administrator", "modified_by": "Administrator",
			"docstatus": 0, **{k: v for k, v in values.items() if v is not None}}
		cols = ", ".join(f"`{k}`" for k in values)
		frappe.db.sql(f"insert into `tab{doctype}` ({cols}) values ({', '.join(['%s'] * len(values))})", tuple(values.values()))


def goal_dates():
	"""The goal rows' dates, relative to the site's current month: written at every run, `modified` left alone."""
	today = frappe.utils.now_datetime()

	def month(back):
		n = today.year * 12 + today.month - 1 - back
		return n // 12, n % 12 + 1

	for name, _goal, _amount, back, day, _kind, _node in QA1B_ENTRIES:
		frappe.db.sql("update `tabM5 Goal Entry` set posting_date=%s where name=%s", ("{:04d}-{:02d}-{:02d}".format(*month(back), day), name))
	(y1, m1), (y0, m0) = month(1), month(0)
	frappe.db.sql("update `tabM5 Goal` set history=%s where name='q1b-g2'", (f'{{"{m1:02d}-{y1}": 5, "{m0:02d}-{y0}": 1}}',))


def qa1b_fixture():
	"""QA's batch 1b cases (internal/qa1b-cases.md section 0.2)."""
	for dt in QA1B_DOCTYPES:
		frappe.reload_doc("qa_m5", "doctype", dt)
	frappe.db.commit()
	node = lambda pf: lambda r: (r[0], {"title": r[0], pf: r[1], "is_group": r[2], "lft": r[3], "rgt": r[4], "old_parent": r[1]})
	insert_rows("M5 Tree", [node("parent_m5_tree")(r) for r in QA1B_TREE], BASE5, 1)
	insert_rows("M5 Tree Own", [node("reports_to")(r) for r in QA1B_OWN], BASE5, 11)
	insert_rows("M5 Tree Item", [(f"t-a1-{i}", {"parent": "t-a1", "parenttype": "M5 Tree", "parentfield": "lines", "idx": i,
		"item": f"i{i}", "qty": i}) for i in (1, 2)], BASE5, 15)
	insert_rows("M5 Goal", [(n, {"title": n, **v}) for n, v in QA1B_GOALS], BASE5, 17)
	insert_rows("M5 Goal Entry", [(n, {"title": n, "goal": g, "amount": a, "kind": k, "node": t})
		for n, g, a, _back, _day, k, t in QA1B_ENTRIES], BASE5, 20)
	goal_dates()
	if not frappe.db.exists("User", TREEUSER):
		frappe.get_doc({"doctype": "User", "email": TREEUSER, "first_name": "M5", "last_name": "Tree", "send_welcome_email": 0,
			"roles": [{"role": "M5 Clerk"}]}).insert(ignore_permissions=True)
	frappe.db.sql("update tabUser set creation=%s, modified=%s where name=%s", (BASE5.format(30), BASE5.format(30), TREEUSER))
	insert_rows("User Permission", [("qa1b-up-tree", {"user": TREEUSER, "allow": "M5 Tree", "for_value": "t-a",
		"apply_to_all_doctypes": 1, "is_default": 0, "hide_descendants": 0})], BASE5, 31)
	insert_rows("Block Module", [("qa1b-block", {"parent": TREEUSER, "parenttype": "User", "parentfield": "block_modules",
		"idx": 1, "module": "QA M5"})], BASE5, 32)
	insert_rows("Global Search DocType", [(f"qa1b-gs-{i}", {"parent": "Global Search Settings", "parenttype": "Global Search Settings",
		"parentfield": "allowed_in_global_search", "idx": i, "document_type": dt})
		for i, dt in enumerate(("M5 Search Doc", "M5 Perm Doc", "M5 Owner Doc"), 1)], BASE5, 33)
	insert_rows("Dashboard Chart", [("q1b-chart", {"chart_name": "q1b-chart", "chart_type": "Custom"})], BASE5, 36)
	for doctype, name, content in QA1B_SEARCH:
		frappe.db.sql("replace into __global_search (doctype, name, title, content, route, published) values (%s, %s, %s, %s, '', 0)",
			(doctype, name, name, content))
	from frappe.utils.xlsxutils import make_xlsx
	if not frappe.db.exists("File", "qa1b-xlsx"):
		content = make_xlsx([["Code", "Qty", "When"], ["a", 1, None], [None, 2.5, "x"]], "Sheet One").getvalue()
		frappe.get_doc({"doctype": "File", "file_name": "qa1b.xlsx", "is_private": 1, "content": content}).insert(
			ignore_permissions=True, set_name="qa1b-xlsx")
	insert_rows("File", [("qa1b-lost", {"file_name": "qa1b-lost.xlsx", "is_private": 1, "file_url": "/private/files/qa1b-lost.xlsx"})], BASE5, 37)
	frappe.db.sql("update `tabDocField` set name = concat('qa-', parent, '-', fieldname)"
		" where parent in ('M5 Tree Item', 'M5 Tree', 'M5 Tree Own', 'M5 Goal', 'M5 Goal Entry') and name not like 'qa-%'")
	frappe.clear_cache()
	frappe.db.commit()


main(sys.argv[1])
