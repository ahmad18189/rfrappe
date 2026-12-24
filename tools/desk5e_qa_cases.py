"""QA's independent batch 5e case list (internal/qa5e-cases.md in Rbench, sections 1.1-1.5 and 1.6.1),
copied verbatim: tools/desk5e_corpus.py imports these groups and adds its PRELUDE (QA's 0.5 helpers), the
builder's cases and the assembly. A case changed from QA's draft says so at the case, with the reason. The
cases of `setup_complete` and `resolve_sidebar` (QA 1.6.2, 1.6.3) come with those names; the cases across
implementations (QA 2b) are in tools/form-cross."""

# Changed: the `try` around get_controller, as in desk5c_corpus.WARM.
WARM = """
for _dt in ("Gender", "Salutation", "Event", "Event Participants", "Event Notifications", "Google Calendar", "Kanban Board", "Kanban Board Column", "Kanban Board Field",
		"Kanban Board Group Field", "Global Search Settings", "Global Search DocType", "UTM Source", "Print Heading", "Email Template", "Address Template", "Email Account", "IMAP Folder",
		"Reply To Address", "Country", "M5 Tree", "M5 Tree Item", "M5 Tree Own", "M5 Order", "M5 Order Item", "M5 Form Doc", "M5 Perm Doc", "M5 Select Doc", "User", "User Email", "User Social Login",
		"User Role Profile", "Block Module", "User Session Display", "Has Role", "Role", "Notification Settings", "Notification Subscribed Document", "Permission Log", "Contact", "Contact Email", "Contact Phone",
		"Dynamic Link", "DocShare", "Version", "Error Log", "Address", "Web Page", "ToDo", "Note", "Sidebar", "Sidebar Item", "Custom Sidebar", "Workspace", "Module Onboarding", "System Settings", "Installed Application"):
	if frappe.db.exists("DocType", _dt):
		frappe.get_meta(_dt)
		try:
			frappe.model.document.get_controller(_dt)
		except NotImplementedError:
			pass    # a controller of Frappe's own that RFrappe has not built; stock has them all
"""

MAKE_RECORDS = [
	("qa5e MR1 prompt names, as UTM Source", '''[mk([{"doctype": "UTM Source", "name": n} for n in ("Existing Customer", "Reference", "Advertisement", "Cold Calling")]),
	rows5e("UTM Source", "name", "slug", "owner", "docstatus", "idx")]''', "run"),
	("qa5e MR2 only the title field, as Print Heading", '''[mk(names5e("Print Heading", "print_heading", "Credit Note", "Debit Note")), rows5e("Print Heading", "name", "print_heading", "owner")]''', "run"),
	("qa5e MR3 the same list twice", '''recs = names5e("Print Heading", "print_heading", "Credit Note", "Debit Note")
one = [mk(recs), rows5e("Print Heading", "name", "creation", "modified")]
two = [mk(recs), rows5e("Print Heading", "name", "creation", "modified")]
[one[0], two[0], one[1] == two[1], len(two[1])]''', "run"),
	("qa5e MR4 a mail template with an owner of its own", '''rec = {"doctype": "Email Template", "name": "Dispatch Notification", "response": "<p>Dear {{ name }},</p>", "subject": "Your order is out for delivery!", "owner": CLERK}
[mk([rec]), rows5e("Email Template", "name", "subject", "response", "use_html", "owner", "modified_by"), mk([{**rec, "subject": "Another"}], CLERK), rows5e("Email Template", "name", "subject", "owner")]''', "run"),
	("qa5e MR5 an address template for a country", '''[mk([{"doctype": "Address Template", "country": "India"}]), [[n, d, len(t)] for n, d, t in rows5e("Address Template", "name", "is_default", "template")],
	mk([{"doctype": "Address Template", "country": "India"}, {"doctype": "Address Template", "country": "Austria"}]), rows5e("Address Template", "name", "is_default")]''', "run"),
	("qa5e MR6 an address template without its country", '''[mk([{"doctype": "Address Template", "country": None}, {"doctype": "Print Heading", "print_heading": "Credit Note"}]), rows5e("Address Template", "name"), rows5e("Print Heading", "name")]''', "run"),
	("qa5e MR7 an address template for an unknown country", '''[mk([{"doctype": "Address Template", "country": "Nowhere"}, {"doctype": "Print Heading", "print_heading": "Credit Note"}]), rows5e("Address Template", "name"), rows5e("Print Heading", "name")]''', "run"),
	("qa5e MR8 the mail account of HRMS's list", '''[mk([{"doctype": "Email Account", "email_id": "jobs@example.com", "append_to": "Job Applicant"}]), rows5e("Email Account", "name", "email_id", "email_account_name", "append_to", "enable_incoming", "enable_outgoing"),
	mk([{"doctype": "Email Account", "email_id": "jobs@example.com", "append_to": "ToDo"}]), rows5e("Email Account", "name", "email_id", "append_to")]''', "run"),
	("qa5e MR9 a name beside the title field", '''[mk([{"doctype": "Print Heading", "name": "Calls", "print_heading": "Calls"}, {"doctype": "Print Heading", "name": "Food", "print_heading": "Meals"}, {"doctype": "M5 Form Doc", "name": "q5e-x", "title": "q5e-y"}]),
	rows5e("Print Heading", "name", "print_heading"), rows5e("M5 Form Doc", "name", "title", like="q5e%")]''', "run"),
	("qa5e MR10 numbers and dates given as strings", '''[mk([{"doctype": "M5 Form Doc", "title": "q5e-s", "amount": "3", "starts_on": "2026-02-03", "state": "Open"}, {"doctype": "M5 Form Doc", "title": "q5e-d", "amount": 2.7, "starts_on": datetime.date(2026, 2, 4)}, {"doctype": "M5 Form Doc", "title": "q5e-n", "amount": None, "starts_on": None}]),
	rows5e("M5 Form Doc", "name", "amount", "starts_on", "state", like="q5e%")]''', "run"),
	("qa5e MR11 a tree with its root under a condition", '''root = "q5e root"
recs = [{"doctype": "M5 Tree", "title": root, "is_group": 1, "parent_m5_tree": "", "__condition": lambda: not frappe.db.exists("M5 Tree", root)}] + [{"doctype": "M5 Tree", "title": t, "is_group": 0, "parent_m5_tree": root} for t in ("q5e a", "q5e b")]
[mk(recs), tree5e(), mk(recs + [{"doctype": "M5 Tree", "title": "q5e c", "is_group": 0, "parent_m5_tree": root}]), tree5e()]''', "run"),
	("qa5e MR12 a tree in two calls and rebuilt, as Company makes its departments", '''from frappe.utils.nestedset import rebuild_tree
root = "q5e All Departments"
recs = [{"doctype": "M5 Tree", "title": root, "kind": "c", "is_group": 1, "parent_m5_tree": "", "__condition": lambda: not frappe.db.exists("M5 Tree", root)}] + [{"doctype": "M5 Tree", "title": f"q5e {t}", "kind": "c", "parent_m5_tree": root} for t in ("Accounts", "Marketing", "Sales", "Research & Development")]
r = [mk(recs[:1])]
frappe.local.flags.ignore_update_nsm = True
try:
	r.append(mk(recs))
finally:
	frappe.local.flags.ignore_update_nsm = False
r.append(tree5e())
rebuild_tree("M5 Tree")
r.append(tree5e())
frappe.local.flags.pop("ignore_update_nsm", None)
r''', "run"),
	("qa5e MR13 a tree root given again without a condition", '''recs = [{"doctype": "M5 Tree", "title": "q5e root", "name": "q5e root", "is_group": 1, "parent_m5_tree": ""}, {"doctype": "M5 Tree", "title": "q5e a", "is_group": 0, "parent_m5_tree": "q5e root"}]
[mk(recs), tree5e(), mk(recs), tree5e()]''', "run"),
	("qa5e MR14 a node whose parent is missing", '''[mk([{"doctype": "M5 Tree", "title": "q5e a", "parent_m5_tree": "q5e gone"}, {"doctype": "M5 Tree", "title": "q5e b", "parent_m5_tree": "t-root"}]), rows5e("M5 Tree", "name", "parent_m5_tree", like="q5e%")]''', "run"),
	("qa5e MR15 mandatory fields of a root and of a node", '''go = lambda: [mk([{"doctype": "M5 Tree", "title": "q5e root", "is_group": 1, "parent_m5_tree": ""}, {"doctype": "M5 Tree", "title": "q5e unset", "is_group": 1}, {"doctype": "M5 Tree", "title": "q5e a", "parent_m5_tree": "q5e root"}, {"doctype": "M5 Tree", "title": "q5e b", "kind": "k", "parent_m5_tree": "q5e root"}]),
	rows5e("M5 Tree", "name", "kind", like="q5e%")]
with_ps([ps("M5 Tree", "kind", "reqd", "1", "Check")], go, "M5 Tree")''', "run"),
	("qa5e MR16 a tree whose parent field has another name", '''go = lambda: [mk([{"doctype": "M5 Tree Own", "title": "q5e root", "is_group": 1, "reports_to": ""}, {"doctype": "M5 Tree Own", "title": "q5e a", "reports_to": "q5e root"}]), rows5e("M5 Tree Own", "name", "reports_to", "is_group", like="q5e%")]
with_ps([ps("M5 Tree Own", "is_group", "reqd", "1", "Check"), ps("M5 Tree Own", "old_parent", "reqd", "1", "Check")], go, "M5 Tree Own")''', "run"),
	("qa5e MR17 a condition that is not there, false or not called", '''seen = []
ph = lambda n, **kw: {"doctype": "Print Heading", "print_heading": n, **kw}
[mk([ph("a", __condition=None), ph("b", __condition=0), ph("c", __condition=lambda: seen.append("c")), ph("d", __condition=lambda: [seen.append("d")]), ph("e", __condition=lambda: ""), ph("f", __condition=lambda: 1)]), seen, rows5e("Print Heading", "name")]''', "run"),
	("qa5e MR18 a condition that fails or cannot be called", '''def bad():
	raise frappe.ValidationError("from the condition")
ph = lambda n, **kw: {"doctype": "Print Heading", "print_heading": n, **kw}
[mk([ph("a"), ph("b", __condition=bad), ph("c")]), rows5e("Print Heading", "name"), mk([ph("d", __condition=True), ph("e")]), rows5e("Print Heading", "name")]''', "run"),
	("qa5e MR19 an exception with a handler", '''seen = []
at = lambda n, exc, **kw: {"doctype": "Address Template", "country": n, "__exception": {"exception": exc, "handler": lambda: seen.append(n)}}
[mk([at("Nowhere", frappe.LinkValidationError), at("Neverland", (frappe.MandatoryError, frappe.ValidationError)), at("Elsewhere", frappe.MandatoryError), at("India", Exception)]), seen, rows5e("Address Template", "name")]''', "run"),
	("qa5e MR20 a handler that fails", '''def handler():
	raise frappe.DataError("from the handler")
[mk([{"doctype": "Address Template", "country": "Nowhere", "__exception": {"exception": Exception, "handler": handler}}, {"doctype": "Print Heading", "print_heading": "Credit Note"}]), rows5e("Print Heading", "name"),
	mk([{"doctype": "Address Template", "country": "Nowhere", "__exception": {"handler": handler}}])]''', "run"),
	("qa5e MR21 an unknown DocType in the list", '''ph = lambda n, **kw: {"doctype": "Print Heading", "print_heading": n, **kw}
[mk([ph("a"), {"doctype": "Q5E Missing", "name": "x"}, ph("b")]), rows5e("Print Heading", "name"), mk([ph("c"), {"print_heading": "no doctype"}, ph("d")]), rows5e("Print Heading", "name")]''', "run"),
	("qa5e MR22 records that are not a list of dicts", '''ph = lambda n, **kw: {"doctype": "Print Heading", "print_heading": n, **kw}
[mk(x) for x in ([], (), None, (ph("a"), frappe._dict(ph("b"))), (ph(n) for n in "cd"), [ph("e"), None], [ph("f"), "Print Heading"])] + [rows5e("Print Heading", "name")]''', "run"),
	("qa5e MR23 an unknown field and a value too long", '''[mk([{"doctype": "Print Heading", "print_heading": "a", "colour": "red", "__islocal": 0, "docstatus": 0}, {"doctype": "Print Heading", "print_heading": "b" * 141}, {"doctype": "Print Heading", "print_heading": "c"}]), rows5e("Print Heading", "name")]''', "run"),
	("qa5e MR24 another field is unique", '''us = lambda n, slug: {"doctype": "UTM Source", "name": n, "slug": slug}
[mk([us("Cold Calling", "Cold Calling"), us("Cold", "cold-calling"), us("Walk In", "walk")]), rows5e("UTM Source", "name", "slug")]''', "run"),
	("qa5e MR25 messages from before the call", '''def go():
	frappe.msgprint("one"); frappe.msgprint("two")
	return sw.make_records([{"doctype": "Print Heading", "print_heading": "a"}, {"doctype": "Address Template", "country": "Nowhere"}, {"doctype": "Print Heading", "print_heading": "b"}])
left5e(go)''', "run"),
	("qa5e MR26 a failure that leaves no message of its own", '''def hook(doc, method):
	if method == "validate" and doc.name == "q5e-x":
		raise frappe.ValidationError("no message")
def go():
	frappe.msgprint("one"); frappe.msgprint("two")
	frappe.flags.qa5c_event = hook
	try:
		return sw.make_records([{"doctype": "M5 Form Doc", "title": "q5e-x"}, {"doctype": "M5 Form Doc", "title": "q5e-y"}])
	finally:
		frappe.flags.pop("qa5c_event", None)
[left5e(go), rows5e("M5 Form Doc", "name", like="q5e%")]''', "run"),
	("qa5e MR27 a record with child rows, as Item Attribute", '''rec = {"doctype": "M5 Order", "title": "q5e Size", "items": [{"item": "Extra Small", "qty": 1}, {"item": "Small", "qty": 2}, {"item": "Medium", "qty": 3}]}
[mk([rec]), [r[1:] for r in rows5e("M5 Order Item", "parent", "idx", "item", "qty", "parenttype", "parentfield", order="parent, idx") if r[0] == "q5e Size"], sorted(rec), sorted(rec["items"][0])]''', "run"),
	("qa5e MR28 a child row that fails", '''rec = lambda t, item: {"doctype": "M5 Order", "title": t, "items": [{"item": "a", "qty": 1}, {"item": item, "qty": 2}]}
[mk([rec("q5e bad", None), rec("q5e good", "b")]), rows5e("M5 Order", "name", like="q5e%"), sorted(r[0] for r in rows5e("M5 Order Item", "parent") if r[0].startswith("q5e"))]''', "run"),
	("qa5e MR29 the events of a new record and of one that exists", '''recs = names5e("Print Heading", "print_heading", "Credit Note")
[fired5e(lambda: mk(recs)), fired5e(lambda: mk(recs))]''', "run"),
	("qa5e MR30 a user without the right to create", '''recs = [{"doctype": "Print Heading", "print_heading": "a"}, {"doctype": "M5 Tree", "title": "q5e a", "parent_m5_tree": "t-root"}]
[mk(recs[:1], CLERK), mk(recs[1:], OTHER), mk([{"doctype": "Print Heading", "print_heading": "b"}], "Guest"), rows5e("Print Heading", "name", "owner"), rows5e("M5 Tree", "name", "owner", like="q5e%")]''', "run"),
	("qa5e MR31 debug", '''[mk([{"doctype": "Print Heading", "print_heading": "a"}], debug=True), mk([], debug=True), mk([], debug=0)]''', "run"),
	("qa5e MR32 the flags and the locals after a failure", '''f = lambda: [frappe.flags.in_setup_wizard, frappe.local.flags.in_insert, list(frappe.flags.currently_saving or []), sorted(map(str, frappe.local.locked_documents))]
r = [f()]
r.append(mk([{"doctype": "Address Template", "country": "Nowhere"}, {"doctype": "Print Heading", "print_heading": "a"}]))
r + [f()]''', "run"),
	("qa5e MR33 what was cached before a failure", '''def go():
	a = frappe.db.get_value("Print Heading", "a", "print_heading", cache=True)
	sw.make_records([{"doctype": "Print Heading", "print_heading": "a"}])
	b = frappe.db.get_value("Print Heading", "a", "print_heading", cache=True)
	sw.make_records([{"doctype": "Address Template", "country": "Nowhere"}])
	return [a, b, frappe.db.get_value("Print Heading", "a", "print_heading", cache=True)]
left5e(go)''', "run"),
	# changed: `len` and `cut` of the queue, not its `_functions`, which RFrappe keeps in Rust
	("qa5e MR34 callbacks for after the commit, a failed record among them", '''seen = []
def hook(doc, method):
	if method == "validate" and doc.doctype == "M5 Form Doc":
		frappe.db.after_commit.add(lambda n=doc.name: seen.append(n))
		if doc.name == "q5e-x":
			raise frappe.ValidationError("no")
frappe.flags.qa5c_event = hook
n = len(frappe.db.after_commit)
try:
	r = mk([{"doctype": "M5 Form Doc", "title": "q5e-x"}, {"doctype": "M5 Form Doc", "title": "q5e-y"}])
finally:
	frappe.flags.pop("qa5c_event", None)
added = frappe.db.after_commit.cut(n)
[f() for f in added if f.__name__ == "<lambda>"]
[r[3], seen]''', "run"),
	("qa5e MR35 four hundred records", '''r = mk([{"doctype": "Print Heading", "print_heading": f"q5e {i:03}"} for i in range(400)] * 2)
[r, frappe.db.sql("select count(*), min(name), max(name) from `tabPrint Heading`")]''', "run"),
]

SHAPES = [
	("qa5e FX1 the fixtures' own _", '''[fx._("Male"), fx._("Male", "de"), fx._("x", context="y", lang="de"), fx._(None), fx._(3), in_lang5e("de", lambda: fx._("Yes")), out(lambda: fx._())[0]]''', "run"),
	("qa5e FX2 the names HRMS and ERPNext import", '''import inspect
[[f.__module__, f.__name__, str(inspect.signature(f))] for f in (fx._, fx.install, fx.update_genders, fx.update_salutations, sw.make_records, sw.add_all_roles_to, sw.setup_complete, gss.update_global_search_doctypes, gss.get_doctypes_for_global_search)]''', "run"),
	("qa5e GN1 genders in an empty table", '''[left5e(fx.update_genders), rows5e("Gender", "name", "gender", "owner", "docstatus", "idx")]''', "run"),
	("qa5e GN2 genders twice", '''[left5e(fx.update_genders), rows5e("Gender", "name", "modified") == (left5e(fx.update_genders), rows5e("Gender", "name", "modified"))[1], len(rows5e("Gender", "name"))]''', "run"),
	("qa5e GN3 genders with some already there", '''ins("Gender", "Other", gender="Other", owner=CLERK)
ins("Gender", "male", gender="male", owner=CLERK)
[left5e(fx.update_genders), rows5e("Gender", "name", "gender", "owner")]''', "run"),
	("qa5e GN4 genders as a user without rights, in German", '''[in_lang5e("de", lambda: left5e(fx.update_genders, OTHER)), rows5e("Gender", "name", "owner")]''', "run"),
	("qa5e GN5 the events of a gender", '''[fired5e(fx.update_genders)[1][:12], fired5e(fx.update_genders)[1][:12]]''', "run"),
	("qa5e GN6 a gender kept under another name", '''ins("Gender", "Q5E", gender="Female")
[left5e(fx.update_genders), rows5e("Gender", "name", "gender")]''', "run"),
	("qa5e SL1 salutations in an empty table", '''[left5e(fx.update_salutations), rows5e("Salutation", "name", "salutation", "owner")]''', "run"),
	("qa5e SL2 salutations twice, as the guest the second time", '''[left5e(fx.update_salutations), left5e(fx.update_salutations, "Guest"), rows5e("Salutation", "name", "owner")]''', "run"),
	("qa5e SL3 what a contact finds after both", '''fx.update_genders(); fx.update_salutations()
[frappe.db.count("Gender"), frappe.db.count("Salutation"), frappe.get_all("Salutation", pluck="name", order_by="creation, name")[:3], out(lambda: frappe.get_doc({"doctype": "Contact", "first_name": "q5e", "gender": "Female", "salutation": "Dr"}).insert().full_name)[0]]''', "run"),
]

GLOBAL_SEARCH = [
	("qa5e GS1 the default list of the site", '''[gs5e(), rows5e("Global Search DocType", "idx", "document_type", "parent", "parenttype", "parentfield", "docstatus", order="idx")[:2], prios5e()]''', "run"),
	("qa5e GS2 the lists of ERPNext and HRMS on a site without their DocTypes", '''gs5e({"erpnext": ERPNEXT_GS, "hrms": HRMS_GS})''', "run"),
	("qa5e GS3 the same lists with stand-ins for their DocTypes", '''sub = stand5e(ERPNEXT_GS, HRMS_GS)
gs5e({"erpnext": sub[0], "hrms": sub[1]})''', "run"),
	("qa5e GS4 index past the end, negative, zero, none and a string", '''D = lambda *a: {"x": {"Default": [{"doctype": d, **({"index": i} if i != "-" else {})} for d, i in a]}}
[gs5e(D(("ToDo", 50), ("Note", 0), ("Event", -1), ("Contact", 1), ("Address", "-")), alone=True), gs5e(D(("ToDo", None), ("Note", 0), ("Q5E Missing", 0), ("Event", 1)), alone=True), gs5e(D(("ToDo", 1), ("Note", "0")), alone=True)]''', "run"),
	("qa5e GS5 the same DocType from two apps", '''D = lambda *a: {"Default": [{"doctype": d} for d in a]}
[gs5e({"x": D("ToDo", "M5 Order"), "y": D("M5 Note", "M5 Order", "ToDo")}, alone=True), gs5e({"x": D("ToDo")}), rows5e("Global Search DocType", "document_type", "idx", order="idx")]''', "run"),
	("qa5e GS6 DocTypes of the Core module", '''D = lambda *a: {"Default": [{"doctype": d} for d in a]}
[gs5e({"x": D("User", "File", "M5 Order")}, alone=True), gs5e({"x": D("User", "M5 Order", "M5 Order")}, alone=True), rows5e("Global Search DocType", "document_type", "idx", order="idx")]''', "run"),
	("qa5e GS7 an entry without a DocType, an app without a list, no lists at all", '''[gs5e({"x": {"Default": [{}, {"doctype": ""}, {"doctype": "M5 Order"}]}, "y": None, "z": {}, "w": {"Default": []}}, alone=True), gs5e({"x": {"Other": [{"doctype": "M5 Note"}]}}, alone=True), prios5e()]''', "run"),
	("qa5e GS8 active domains", '''lists = {"x": {"Default": [{"doctype": "M5 Order"}], "Q5E Domain": [{"doctype": "M5 Note"}], "Q5E Other": [{"doctype": "M5 Toggle"}]}, "y": {"Q5E Domain": [{"doctype": "ToDo", "index": 0}]}}
frappe.cache.set_value("active_domains", ["Q5E Domain", ""])
try:
	r = [gs5e(lists, alone=True)]
finally:
	forget("active_domains")
r + [gs5e(lists, alone=True), rstate("active_domains")]''', "run"),
	("qa5e GS9 the priorities kept in Redis", '''frappe.cache.hset("global_search", "search_priorities", ["Q5E"])
a = [gss.get_doctypes_for_global_search(), rstate("global_search")]
b = [gs5e()[0], rstate("global_search")]
[a, b, gss.get_doctypes_for_global_search() == [r[0] for r in rows5e("Global Search DocType", "document_type", order="idx")], rstate("global_search")[0][1:3], prios5e()]''', "run"),
	("qa5e GS10 the priorities after a list that is refused", '''frappe.cache.hset("global_search", "search_priorities", ["Q5E"])
[gs5e({"x": {"Default": [{"doctype": "User"}]}})[0], rstate("global_search"), forget_hash("global_search")]''', "run"),
	("qa5e GS11 the three messages, in German too", '''[realtime(gss.update_global_search_doctypes), in_lang5e("de", lambda: realtime(gss.update_global_search_doctypes)), as_user(CLERK, lambda: realtime(gss.update_global_search_doctypes))[:1]]''', "run"),
	("qa5e GS12 as a user without rights", '''[as_user(OTHER, lambda: gs5e()), frappe.db.sql("select field, value from tabSingles where doctype='Global Search Settings' and field in ('modified_by', 'owner')")]''', "run"),
	("qa5e GS13 the reset by its route's function", '''f = "frappe.desk.doctype.global_search_settings.global_search_settings.reset_global_search_settings_doctypes"
[as_user(u, lambda: [rcall5e(f, m) for m in ("POST", "GET")]) for u in ("Administrator", CLERK, WEB, "Guest")]''', "run"),
	("qa5e GS14 the settings saved by hand", '''def save(*dts, user="Administrator"):
	def go():
		s = frappe.get_doc("Global Search Settings")
		s.set("allowed_in_global_search", [{"document_type": d} for d in dts])
		s.save()
		return [[r.idx, r.document_type] for r in s.allowed_in_global_search]
	return left5e(go, user)
frappe.cache.hset("global_search", "search_priorities", ["Q5E"])
r = [save("M5 Order", "M5 Order", "M5 Note", "M5 Note"), save("User", "File", "User"), save("Q5E Missing"), save("M5 Order", user=CLERK), rstate("global_search"), save("M5 Note", "M5 Order"), rstate("global_search")]
r + [prios5e()]''', "run"),
]

GET_EVENTS = [
	("qa5e GE1 one event whole", '''ev5e("q5e-one", "2026-03-10", "2026-03-10 11:30:00", description="<p>d</p>", color="#ff0000", all_day=1, event_category="Meeting")
r = ge5e("2026-03-01", "2026-03-31", raw=True)
[r, type(r).__name__, [type(e).__name__ for e in r], [[k, type(v).__name__] for k, v in r[0].items()], r[0].starts, r[0] is not ge5e("2026-03-01", "2026-03-31", raw=True)[0]]''', "run"),
	("qa5e GE2 one repeating event whole", '''ev5e("q5e-one", "2026-03-10", "2026-03-10 11:30:00", repeat_on="Weekly", days=("tuesday", "friday"), repeat_till="2026-12-31")
r = ge5e("2026-03-16", "2026-03-20", raw=True)
[r, [[[k, type(v).__name__] for k, v in e.items()] for e in r[:1]]]''', "run"),
	("qa5e GE3 the borders of the range", '''for n, s, e in (("before", "2026-03-09 23:59:59", None), ("first", "2026-03-10 00:00:00", None), ("last", "2026-03-12 23:59:59", None), ("after", "2026-03-13 00:00:00", None), ("into", "2026-03-01", "2026-03-10 00:00:00"),
		("ended", "2026-03-01", "2026-03-09 23:59:59"), ("over", "2026-03-01", "2026-03-31"), ("out", "2026-03-12", "2026-03-20"), ("within", "2026-03-11", "2026-03-11 10:00:01")):
	ev5e(f"q5e-{n}", s, e)
[ge5e("2026-03-10", "2026-03-12"), ge5e("2026-03-10", "2026-03-10"), ge5e("2026-03-12", "2026-03-10")]''', "run"),
	("qa5e GE4 the forms start and end come in", '''ev5e("q5e-one", "2026-03-10 00:00:00"); ev5e("q5e-two", "2026-03-12 23:00:00")
D, T = datetime.date, datetime.datetime
[ge5e(a, b) for a, b in ((D(2026, 3, 10), D(2026, 3, 12)), (T(2026, 3, 10, 23), T(2026, 3, 12, 1)), ("2026-03-10 23:00:00", "2026-03-12 01:00:00"), ("2026-3-10", "2026-3-12"), ("20260310", "20260312"), ("10-03-2026", "12-03-2026"), ("nonsense", "2026-03-12"), ("0000-00-00", "2026-03-12"), ("2026-03-10", None))]''', "run"),
	("qa5e GE5 daily over the end of a month", '''ev5e("q5e-d", "2026-01-15", "2026-01-15 11:00:00", repeat_on="Daily"); ev5e("q5e-till", "2026-01-15", repeat_on="Daily", repeat_till="2026-02-01"); ev5e("q5e-new", "2026-02-01", repeat_on="Daily")
ge5e("2026-01-30", "2026-02-02")''', "run"),
	("qa5e GE6 weekly by its days", '''ev5e("q5e-mon", "2026-01-05", repeat_on="Weekly", days=("monday",)); ev5e("q5e-many", "2026-01-06", repeat_on="Weekly", days=("tuesday", "saturday", "sunday")); ev5e("q5e-none", "2026-01-05", repeat_on="Weekly"); ev5e("q5e-flags", "2026-01-07", days=("monday",))
[ge5e("2026-01-26", "2026-02-08"), ge5e("2026-01-01", "2026-01-11")]''', "run"),
	("qa5e GE7 weekly whose own day is not among them", '''ev5e("q5e-w", "2026-01-07", "2026-01-07 11:00:00", repeat_on="Weekly", days=("monday",))
[days5e(ge5e(a, b)) for a, b in (("2026-01-05", "2026-01-13"), ("2026-01-07", "2026-01-07"), ("2026-01-08", "2026-01-31"))]''', "run"),
	("qa5e GE8 monthly in the middle and at the end of a month", '''ev5e("q5e-15", "2025-11-15", repeat_on="Monthly"); ev5e("q5e-31", "2025-10-31", repeat_on="Monthly"); ev5e("q5e-30", "2026-01-30", repeat_on="Monthly")
[days5e(ge5e(a, b)) for a, b in (("2026-01-01", "2026-06-30"), ("2026-02-01", "2026-06-30"), ("2026-02-15", "2026-03-15"), ("2026-02-16", "2026-03-14"), ("2026-03-29", "2026-03-31"), ("2025-10-31", "2025-11-30"))]''', "run"),
	("qa5e GE9 monthly that begins inside the range", '''ev5e("q5e-m", "2026-03-20", repeat_on="Monthly")
[days5e(ge5e(a, b)) for a, b in (("2026-03-01", "2026-05-31"), ("2026-03-20", "2026-05-31"), ("2026-03-21", "2026-05-31"), ("2026-01-01", "2026-04-30"), ("2026-01-01", "2026-03-19"))]''', "run"),
	("qa5e GE10 quarterly and half-yearly", '''ev5e("q5e-q", "2025-01-31", repeat_on="Quarterly"); ev5e("q5e-h", "2025-08-31", repeat_on="Half Yearly")
[days5e(ge5e(a, b)) for a, b in (("2025-08-31", "2026-12-31"), ("2026-02-01", "2026-04-30"), ("2026-03-01", "2026-03-31"), ("2026-04-29", "2026-05-01"), ("2026-05-01", "2026-09-30"), ("2025-04-01", "2025-07-31"))]''', "run"),
	("qa5e GE11 yearly and the 29th of February", '''ev5e("q5e-y", "2020-02-29", repeat_on="Yearly"); ev5e("q5e-z", "2023-12-31 23:00:00", "2024-01-01 23:30:00", repeat_on="Yearly")
[ge5e(a, b) for a, b in (("2024-01-01", "2024-12-31"), ("2025-01-01", "2028-12-31"), ("2026-02-28", "2026-03-01"), ("2026-12-31", "2027-01-01"), ("2020-02-29", "2020-02-29"))]''', "run"),
	("qa5e GE12 repeat_till at, before and inside the range", '''for i, t in enumerate(("2026-03-09", "2026-03-10", "2026-03-11", "2026-03-12", "2026-03-20")):
	ev5e(f"q5e-{t}", f"2026-03-01 10:0{i}:00", repeat_on="Daily", repeat_till=t)
[days5e(ge5e("2026-03-10", "2026-03-12")), days5e(ge5e("2026-03-01", "2026-03-02")), days5e(ge5e("2026-02-20", "2026-03-10"))]''', "run"),
	("qa5e GE13 a repeating event of several days", '''ev5e("q5e-a", "2026-01-05", "2026-01-07 10:00:00", repeat_on="Weekly", days=("monday",)); ev5e("q5e-b", "2026-01-05 12:00:00", "2026-01-07 13:00:00", repeat_on="Weekly", days=("monday",), repeat_till="2026-02-03")
ev5e("q5e-c", "2026-01-31 12:00:00", "2026-02-02 12:00:00", repeat_on="Monthly", repeat_till="2026-04-29")
[ge5e(a, b) for a, b in (("2026-01-19", "2026-02-03"), ("2026-01-20", "2026-01-21"), ("2026-02-01", "2026-04-30"))]''', "run"),
	("qa5e GE14 repeating without a rhythm", '''ev5e("q5e-none", "2026-03-10", repeat_on=None); ev5e("q5e-empty", "2026-03-10", repeat_on=""); ev5e("q5e-odd", "2026-03-10", repeat_on="Fortnightly"); ev5e("q5e-off", "2026-03-10", repeat_on="Daily")
frappe.db.sql("update tabEvent set repeat_this_event=0 where name='q5e-off'")
[ge5e("2026-03-09", "2026-03-12"), ge5e("2026-03-11", "2026-03-12")]''', "run"),
	("qa5e GE15 the order of the answer", '''ev5e("q5e-b", "2026-03-03 08:00:00", repeat_on="Daily"); ev5e("q5e-a", "2026-03-11 07:00:00"); ev5e("q5e-c", "2026-03-10 09:00:00"); ev5e("q5e-m", "2026-02-10 06:00:00", repeat_on="Monthly")
[e[:2] for e in ge5e("2026-03-10", "2026-03-11")]''', "run"),
	("qa5e GE16 what each user is given", '''people5e()
{u: [e[0] for e in ge5e("2026-03-10", "2026-03-10", u)] for u in ("Administrator", CLERK, OTHER, CLERK2, WEB, "Guest")}''', "run"),
	("qa5e GE17 the events of another user", '''people5e()
go = lambda u, target: (r if (r := ge5e("2026-03-10", "2026-03-10", u, user=target)) and r[0] == "raised" else [e[0] for e in r])
[go("Administrator", CLERK), go("Administrator", OTHER), go("Administrator", "nobody@example.com"), go(CLERK, CLERK), go(CLERK, OTHER), go(CLERK, "Administrator"), go(CLERK, ""), go(WEB, CLERK), with_role5e(CLERK2, "System Manager", lambda: go(CLERK2, CLERK)), mlog()]''', "run"),
	("qa5e GE18 only open events", '''for i, s in enumerate(("Open", "Completed", "Closed", "Cancelled", None, "")):
	ev5e(f"q5e-{s}", f"2026-03-10 10:0{i}:00", status=s)
ev5e("q5e-rep", "2026-03-10 11:00:00", status="Closed", repeat_on="Daily")
ge5e("2026-03-10", "2026-03-10")''', "run"),
	("qa5e GE19 for a reminder", '''ev5e("q5e-yes", "2026-03-10", send_reminder=1); ev5e("q5e-no", "2026-03-10 11:00:00", send_reminder=0); ev5e("q5e-daily", "2026-03-01 12:00:00", send_reminder=1, repeat_on="Daily")
[[e[0] for e in ge5e("2026-03-10", "2026-03-10", for_reminder=x)] for x in (True, 1, "0", "", 0, None)]''', "run"),
	("qa5e GE20 filters as list, dict and JSON", '''ev5e("q5e-meet", "2026-03-10", event_category="Meeting", color="#111"); ev5e("q5e-call", "2026-03-10 11:00:00", event_category="Call"); ev5e("q5e-none", "2026-03-10 12:00:00")
go = lambda f: (r if (r := ge5e("2026-03-10", "2026-03-10", filters=f)) and r[0] == "raised" else [e[0] for e in r])
[go(f) for f in (None, [], {}, "", "[]", "null", [["Event", "event_category", "=", "Meeting"]], [["event_category", "=", "Meeting"]], {"event_category": "Meeting"}, {"event_category": "!Meeting"}, {"event_category": ["in", ["Meeting", "Call"]]}, {"event_category": ["is", "not set"]},
	'[["Event","event_category","=","Call"]]', '{"event_category": "Call"}', [["Event", "event_category", "in", "Meeting,Call"], ["Event", "event_category", "!=", "Call"]], {"starts_on": [">", "2026-03-10 10:30:00"]}, [["Event", "event_category", "=", "Meeting", False]])]''', "run"),
	("qa5e GE21 filters that cannot be used", '''ev5e("q5e-one", "2026-03-10")
[ge5e("2026-03-10", "2026-03-10", filters=f) for f in ("{", "[1", [["Event", "gone", "=", 1]], {"gone": 1}, [["Q5E Missing", "name", "=", 1]], [["Event", "subject", "~~", 1]], [["ToDo", "status", "=", "Open"]], 5)]''', "run"),
	("qa5e GE22 filters given by other users", '''people5e()
go = lambda u, f: (r if (r := ge5e("2026-03-10", "2026-03-10", u, filters=f)) and r[0] == "raised" else [e[0] for e in r])
[go(u, f) for u in (CLERK, OTHER, WEB, "Guest") for f in ({"event_type": "Private"}, [["Event", "owner", "=", "Administrator"]])]''', "run"),
	("qa5e GE23 filters with a repeating event", '''ev5e("q5e-a", "2026-01-05", repeat_on="Monthly", event_category="Meeting"); ev5e("q5e-b", "2026-01-06", repeat_on="Monthly", event_category="Call")
[days5e(ge5e("2026-02-01", "2026-03-31", filters=[["Event", "event_category", "=", "Meeting"]])), days5e(ge5e("2026-02-01", "2026-03-31", filters={"starts_on": [">=", "2026-02-01"]}))]''', "run"),
	("qa5e GE24 as the mail digest of ERPNext reads them", '''from frappe.utils import format_time, formatdate, get_url_to_form
ev5e("q5e-a", "2026-03-10 09:05:00", "2026-03-10 17:45:00", owner=CLERK, event_type="Private"); ev5e("q5e-b", "2026-03-01 08:00:00", repeat_on="Daily")
def digest():
	events = ev.get_events("2026-03-10", "2026-03-11")
	for e in events:
		e.starts_on_label = format_time(e.starts_on)
		e.ends_on_label = format_time(e.ends_on) if e.ends_on else None
		e.date = "today" if formatdate(e.starts) == formatdate(None) else formatdate(e.starts)
		e.link = get_url_to_form("Event", e.name).split("/", 3)[-1]
	return [[e.name, e.starts_on_label, e.ends_on_label, e.date, e.link] for e in events]
as_user(CLERK, digest)''', "run"),
	("qa5e GE25 a year of a daily and a weekly event", '''ev5e("q5e-d", "2026-01-01", repeat_on="Daily"); ev5e("q5e-w", "2026-01-01 11:00:00", repeat_on="Weekly", days=("thursday",))
r = days5e(ge5e("2026-01-01", "2026-12-31"))
{k: [len(v), v[0], v[-1]] for k, v in r.items()}''', "run"),
	("qa5e GE26 times with fractions, and no start", '''ev5e("q5e-frac", "2026-03-10 10:00:00.123456", "2026-03-10 10:00:00.654321", repeat_on="Daily"); ev5e("q5e-nostart", None); ev5e("q5e-onlyend", None, "2026-03-10")
[ge5e("2026-03-10", "2026-03-11")]''', "run"),
	("qa5e GE27 the cache header of a request", '''f = "frappe.desk.doctype.event.event.get_events"
def go(path, method, call=lambda: ev.get_events("2026-03-10", "2026-03-10")):
	from werkzeug.datastructures import Headers
	old, frappe.local.response_headers = frappe.local.response_headers, Headers()
	try:
		r = at_path(path, call, method=method)[0]
		return [r if r and r[0] == "raised" else len(r), list(frappe.local.response_headers)]
	finally:
		frappe.local.response_headers = old
[go(f"/api/method/{f}", "GET"), go(f"/api/method/{f}", "POST"), go(f"/api/v2/method/{f}", "GET"), go("/api/v2/method/Event/get_events", "GET"), go(f"/api/method/{f}", "HEAD"), go("/api/method/other", "GET"), go(f"/api/method/{f}", "GET", lambda: ev.get_events("nonsense", "x"))]''', "run"),
	("qa5e GE28 by its route's function, arguments as strings", '''ev5e("q5e-yes", "2026-03-10", send_reminder=1); ev5e("q5e-no", "2026-03-10 11:00:00", send_reminder=0, event_category="Call")
f = "frappe.desk.doctype.event.event.get_events"
go = lambda form, u="Administrator": (r[0] if (r := route(f, form, u)[0][0]) and r[0] == "raised" and False else (r if r and r[0] == "raised" else [e.name for e in r]))
D = {"start": "2026-03-10", "end": "2026-03-10"}
[go(D), go({**D, "for_reminder": "1"}), go({**D, "for_reminder": "0"}), go({**D, "for_reminder": "maybe"}), go({**D, "user": "Administrator"}), go({**D, "filters": '{"event_category": "Call"}'}), go({**D, "filters": "[]"}), go({"start": "2026-03-10"}), go({**D, "field_map": "{}", "doctype": "Event"}), go({**D, "user": OTHER}, CLERK)]''', "run"),
]

EVENT_RIGHTS = [
	("qa5e EH1 the text of the query condition", '''people5e()
[ev.get_permission_query_conditions(u) for u in ("Administrator", CLERK, OTHER, WEB, "Guest", "o'neil@example.com")] + [as_user(CLERK, lambda: ev.get_permission_query_conditions(None)) == ev.get_permission_query_conditions(CLERK)]''', "run"),
	("qa5e EH2 the list of events for each user", '''people5e()
go = lambda u: as_user(u, lambda: out(lambda: frappe.get_list("Event", filters={"starts_on": ["between", ["2026-03-10", "2026-03-10"]]}, pluck="name", order_by="starts_on"))[0])
{u: go(u) for u in ("Administrator", CLERK, OTHER, CLERK2, WEB, "Guest")}''', "run"),
	("qa5e EH3 the handler for each right", '''people5e()
go = lambda n, u: [[p, ev.has_permission(frappe.get_doc("Event", n), p, u)] for p in ("read", "write", "create", "delete", "share", "print", None)]
{n: [go(n, CLERK)[i][1] for i in range(7)] for n in ("q5e-public", "q5e-mine", "q5e-others", "q5e-share-read", "q5e-invited")} | {"names": [p for p, _ in go("q5e-public", CLERK)], "no user": ev.has_permission(frappe.get_doc("Event", "q5e-mine"), "read")}''', "run"),
	("qa5e EH4 the rights on a document with roles and shares", '''people5e()
go = lambda u, n: "".join("yn"[not as_user(u, lambda: frappe.has_permission("Event", p, doc=n))] for p in ("read", "write", "delete", "share", "print"))
{u: {n: go(u, f"q5e-{n}") for n in ("public", "mine", "others", "share-read", "share-write", "share-everyone", "invited")} for u in ("Administrator", CLERK, OTHER, CLERK2, WEB, "Guest")}''', "run"),
	("qa5e EH5 a count and a filter in the list", '''people5e()
as_user(CLERK, lambda: [frappe.get_list("Event", fields=[{"COUNT": "name", "as": "n"}]), frappe.get_list("Event", filters={"event_type": "Private"}, pluck="name", order_by="name"), frappe.get_list("Event", filters=[["Event Participants", "email", "=", CLERK]], pluck="name")])''', "run"),
	("qa5e EH6 an event saved by hand", '''def new(**kw):
	def go():
		d = frappe.get_doc({"doctype": "Event", "subject": "q5e", "event_type": "Private", "starts_on": "2026-03-10 10:00:00", **kw}).insert()
		return [d.name[:3], d.owner, str(d.starts_on), d.ends_on and str(d.ends_on), d.status, d.google_meet_link, d.add_video_conferencing, d.send_reminder]
	frappe.local.message_log = []
	return [out(go)[0], [m["message"] for m in mlog()]]
r = [new(), new(ends_on="2026-03-10 10:00:00"), new(ends_on="2026-03-09"), new(ends_on="2026-03-11", repeat_this_event=1, repeat_on="Daily"), new(sync_with_google_calendar=1), new(google_meet_link="http://meet", add_video_conferencing=1), new(google_meet_link="https://meet"), new(event_type="Odd"), new(subject=None), as_user(WEB, new), as_user(CLERK, new)]
frappe.local.message_log = []
r''', "run"),
]

KANBAN = [
	("qa5e QK1 a board of a DocType with a list of states, whole", '''board5e("M5 Form Doc", "q5e board", "state")''', "run"),
	("qa5e QK2 with a project, as ERPNext's Project makes it", '''[board5e("ToDo", "q5e board", "status", "PROJ-0001"), rows5e("Kanban Board", "name", "filters", "owner"), rows5e("Kanban Board Column", "parent", "idx", "column_name", "status", "indicator", "order", order="parent, idx")]''', "run"),
	("qa5e QK3 the same DocType the project's filter does not name", '''[brief5e(board5e("M5 Form Doc", "q5e board", "state", "PROJ-0001")), brief5e(board5e("M5 Form Doc", "q5e board 2", "state", "")), brief5e(board5e("M5 Form Doc", "q5e board 3", "state", 0))]''', "run"),
	("qa5e QK4 private for two DocTypes", '''[brief5e(board5e(dt, f"q5e {dt} {f}", f)) for dt, f in (("ToDo", "status"), ("ToDo", "priority"), ("Note", "public"), ("Event", "status"))]''', "run"),
	("qa5e QK5 fields that have no list", '''[brief5e(board5e("M5 Form Doc", f"q5e {f}", f)) for f in ("gone", "party", "amount", "lines", "docstatus", "name", "title")]''', "run"),
	("qa5e QK6 the fields a new board is given", '''[brief5e(board5e(dt, f"q5e {dt}", f)) for dt, f in (("User", "user_type"), ("Contact", "status"), ("Address", "address_type"), ("M5 Perm Doc", "status"), ("M5 Select Doc", "cf_sel"), ("M5 Tree", "kind"), ("Web Page", "content_type"))]''', "run"),
	("qa5e QK7 a name that is taken, empty or missing", '''[brief5e(board5e("M5 Form Doc", n, "state")) for n in ("q5e board", "q5e board", "", None, "  q5e spaces  ", "b" * 141)] + [rows5e("Kanban Board", "name")]''', "run"),
	("qa5e QK8 a DocType or field that is missing", '''[board5e("Task", "q5e board", "status", "PROJ-0001"), board5e("Q5E Missing", "q5e board", "status"), board5e("M5 Form Doc", "q5e board", None), board5e("M5 Form Doc", "q5e board", ""), board5e(None, "q5e board", "status")]''', "run"),
	("qa5e QK9 as each user", '''[[u, brief5e(board5e("M5 Form Doc", f"q5e {u}", "state", None, u))[:3]] for u in (CLERK, CLERK2, OTHER, WEB, "Guest")] + [rows5e("Kanban Board", "name", "owner")]''', "run"),
	("qa5e QK10 a board of a settings DocType, as a clerk", '''[brief5e(board5e("System Settings", "q5e settings", "session_expiry", None, CLERK))[:4], as_user(CLERK, lambda: frappe.has_permission("System Settings", "read"))]''', "run"),
	("qa5e QK11 the board's events", '''fired5e(lambda: board5e("M5 Form Doc", "q5e board", "state")[1])''', "run"),
	("qa5e QK12 user settings of the DocType for every user", '''def left():
	return sorted(k.decode() for k in rraw().hkeys(f"{frappe.conf.db_name}|_user_settings"))
try:
	for f in ("M5 Form Doc::Administrator", f"M5 Form Doc::{CLERK}", "M5 Form Docs::Administrator", "M5 Order::Administrator", "Kanban Board::Administrator"):
		frappe.cache.hset("_user_settings", f, "{}")
	a = left()
	r = brief5e(board5e("M5 Form Doc", "q5e board", "state"))[:2]
	b = left()
finally:
	forget_hash("_user_settings")
[r, a, b]''', "run"),
	("qa5e QK13 the DocType's own keys, and another's", '''r, db = rraw(), frappe.conf.db_name
def left():
	return [[k, sorted(f.decode() for f in r.hkeys(f"{db}|{k}") if f in (b"M5 Form Doc", b"M5 Order"))] for k in ("last_modified", "linked_doctypes", "workflow")] + [sorted(k.decode().split("|", 1)[1] for k in r.scan_iter(f"{db}|q5e*"))]
def put():
	for k in ("last_modified", "linked_doctypes", "workflow"):
		for f in ("M5 Form Doc", "M5 Order"):
			frappe.cache.hset(k, f, "q5e")
	r.set(f"{db}|q5e::M5 Form Doc::x", pickle.dumps(1)); r.set(f"{db}|q5e::M5 Order::x", pickle.dumps(1))
try:
	put()
	a = left()
	board5e("M5 Form Doc", "q5e board", "state")
	b = left()
finally:
	for k in ("last_modified", "linked_doctypes", "workflow"):
		r.hdel(f"{db}|{k}", "M5 Form Doc", "M5 Order"); forget_hash(k)
	r.unlink(f"{db}|q5e::M5 Form Doc::x", f"{db}|q5e::M5 Order::x")
[a, b]''', "run"),
	("qa5e QK14 the project's board found again, and a name numbered", '''from frappe.model.naming import append_number_if_name_exists
def find(project):
	for board in frappe.get_list("Kanban Board", filters={"reference_doctype": "ToDo"}, fields=["name", "filters"]):
		if any(isinstance(f, list) and f[1:4] == ["project", "=", project] for f in frappe.parse_json(board.filters or "[]")):
			return board.name
one = append_number_if_name_exists("Kanban Board", "q5e Project")
a = kb.quick_kanban_board("ToDo", one, "status", "PROJ-0001").name
two = append_number_if_name_exists("Kanban Board", "q5e Project")
b = kb.quick_kanban_board("ToDo", two, "status", "PROJ-0002").name
[one, a, two, b, find("PROJ-0001"), find("PROJ-0002"), find("PROJ-0003"), as_user(CLERK, lambda: find("PROJ-0001"))]''', "run"),
	("qa5e QK15 the handlers for private and open boards", '''for n, o, p in (("open", OTHER, 0), ("mine", CLERK, 1), ("theirs", OTHER, 1)):
	ins("Kanban Board", f"q5e {n}", kanban_board_name=f"q5e {n}", reference_doctype="ToDo", field_name="status", owner=o, private=p, is_standard="No")
[[kb.get_permission_query_conditions(u) for u in ("Administrator", CLERK, "Guest")], as_user(CLERK, lambda: kb.get_permission_query_conditions(None)),
	{u: [kb.has_permission(frappe.get_doc("Kanban Board", f"q5e {n}"), "read", u) for n in ("open", "mine", "theirs")] for u in ("Administrator", CLERK, OTHER, WEB)},
	{u: as_user(u, lambda: out(lambda: frappe.get_list("Kanban Board", pluck="name", order_by="name"))[0]) for u in ("Administrator", CLERK, OTHER, WEB)},
	{u: ["".join("yn"[not as_user(u, lambda: frappe.has_permission("Kanban Board", p, doc=f"q5e {n}"))] for p in ("read", "write", "delete")) for n in ("open", "mine", "theirs")] for u in (CLERK, OTHER, WEB)}]''', "run"),
	("qa5e QK16 by its route's function", '''f = "frappe.desk.doctype.kanban_board.kanban_board.quick_kanban_board"
def go(form, u="Administrator"):
	frappe.local.message_log = []
	(r, _), log = route(f, form, u)
	frappe.local.message_log = []
	return [r if isinstance(r, list) else brief5e([shown5e(r), []])[:8], [m["message"] for m in log]]
[go({"doctype": "ToDo", "board_name": "q5e a", "field_name": "status", "project": "PROJ-0001", "cmd": "x"}), go({"doctype": "ToDo", "board_name": "q5e b"}), go({"doctype": "ToDo", "board_name": "q5e c", "field_name": "status"}, WEB), go({"doctype": "ToDo", "board_name": "q5e d", "field_name": "status"}, CLERK)]''', "run"),
	("qa5e QK17 during a data import", '''frappe.flags.in_import = True
try:
	r = brief5e(board5e("M5 Form Doc", "q5e board", "state"))
finally:
	frappe.flags.in_import = False
r''', "run"),
]

ROLES = [
	("qa5e RL1 Administrator", '''roles_after5e("Administrator")''', "run"),
	("qa5e RL2 a user with one role", '''roles_after5e(CLERK)''', "run"),
	("qa5e RL3 a second time", '''[roles_after5e(CLERK)[2:4], roles_after5e(CLERK), rows5e("Has Role", "parent", order="name").count([CLERK]) == len(roles5e(CLERK))]''', "run"),
	("qa5e RL4 the roles that are left out", '''for r in ("Customer", "Supplier", "Partner", "Employee", "Employee Self Service", "q5e role"):
	if not frappe.db.exists("Role", r):
		ins("Role", r, role_name=r, desk_access=0)
ins("Role", "q5e disabled", role_name="q5e disabled", disabled=1)
r = roles_after5e(CLERK)
[r[0], [x for x in r[2] if x in ("Customer", "Supplier", "Partner", "Employee", "Employee Self Service", "q5e role", "q5e disabled", "Administrator", "All", "Guest", "Desk User")], len(r[2])]''', "run"),
	("qa5e RL5 a website user becomes a user of the desk", '''[frappe.db.get_value("User", WEB, "user_type"), roles_after5e(WEB)]''', "run"),
	("qa5e RL6 a missing user, no name", '''[roles_after5e("nobody@example.com")[0], left5e(lambda: sw.add_all_roles_to(None))]''', "run"),
	("qa5e RL7 called by users themselves", '''[roles_after5e(CLERK, CLERK), roles_after5e(CLERK, OTHER), roles_after5e(WEB, "Guest")[0]]''', "run"),
	("qa5e RL8 as ERPNext's test setup asks for it", '''def again():
	all_roles = set(frappe.get_all("Role", pluck="name"))
	admin_roles = set(frappe.db.get_values("Has Role", {"parent": "Administrator"}, fieldname="role", pluck="role"))
	missing = sorted(all_roles.difference(admin_roles))
	if missing:
		sw.add_all_roles_to("Administrator")
	return missing
[again(), again()]''', "run"),
	("qa5e RL9 during an app's installation", '''frappe.flags.in_install = "erpnext"
try:
	r = roles_after5e(CLERK)
finally:
	frappe.flags.in_install = False
[r[0], r[1], len(r[2])]''', "run"),
	("qa5e RL10 the contact made at once during an installation", '''frappe.flags.in_install = "erpnext"
frappe.local.message_log = []
try:
	r = out(lambda: sw.add_all_roles_to(OTHER))[0]
finally:
	frappe.flags.in_install = False
[r, rows5e("Contact", "first_name", "last_name", "user", "email_id", "owner"), rows5e("Contact Email", "email_id", "is_primary"), [m["message"] for m in mlog()]]''', "run"),
	("qa5e RL11 the caches of the user", '''r, db = rraw(), frappe.conf.db_name
def put():
	for k in ("roles", "user_permissions", "bootinfo", "home_page"):
		for u in (CLERK, OTHER):
			r.hset(f"{db}|{k}", u, pickle.dumps(["q5e"]))
	for k in ("users_for_mentions", "enabled_users"):
		r.set(f"{db}|{k}", pickle.dumps(["q5e"]))
	r.set(f"{db}|user:{CLERK}:q5e", pickle.dumps(1)); r.set(f"{db}|user:{OTHER}:q5e", pickle.dumps(1))
def left():
	return [[k, sorted(f.decode() for f in r.hkeys(f"{db}|{k}") if f.decode() in (CLERK, OTHER))] for k in ("roles", "user_permissions", "bootinfo", "home_page")] + [[k, r.exists(f"{db}|{k}")] for k in ("users_for_mentions", "enabled_users", f"user:{CLERK}:q5e", f"user:{OTHER}:q5e")]
put()
try:
	a = left()
	x = roles_after5e(CLERK)[0]
	b = left()
finally:
	for k in ("roles", "user_permissions", "bootinfo", "home_page"):
		r.hdel(f"{db}|{k}", CLERK, OTHER); forget_hash(k)
	r.unlink(*(f"{db}|{k}" for k in ("users_for_mentions", "enabled_users", f"user:{CLERK}:q5e", f"user:{OTHER}:q5e")))
[a, x, b]''', "run"),
	("qa5e RL12 the names it takes", '''[type(sw._get_default_roles()).__name__, sorted(sw._get_default_roles())]''', "run"),
]

SIDEBAR_FILES = [
	("qa5e EP1 a module, with and without a title", '''[path5e(*a) for a in (("Core",), ("Desk", "Desk"), ("Contacts", "People"), ("QA M5",), ("QA M5", "Quality"))]''', "run"),
	("qa5e EP2 a title with other characters, as HRMS's two", '''[path5e("Contacts", t) for t in ("Shift & Attendance", "Tax & Benefits", "Shift and Attendance", "a-b c", "Über Uns", "A.B", "  x ")]''', "run"),
	("qa5e EP3 no title", '''[path5e("Contacts", t) for t in (None, "", 0)]''', "run"),
	("qa5e EP4 modules that are missing or written another way", '''[path5e(m) for m in ("Q5E Missing", "contacts", "qa_m5", "Contacts ", "", None)]''', "run"),
	("qa5e EP5 the files the site's sidebars came from", '''[[n, m, path5e(m, t), os.path.exists(cf5e.export_path(m, t))] for n, m, t in rows5e("Sidebar", "name", "module", "title")]''', "run"),
]
