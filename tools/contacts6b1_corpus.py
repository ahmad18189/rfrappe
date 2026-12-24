"""The corpus of tools/db-diff for BOT-03 batch 6b1 (contacts and addresses: `frappe.contacts`, Dynamic Link,
the Contact of a User, the Files of Attach fields, class overrides by hooks): `tools/db-diff --corpus
contacts6b1_corpus`.

Same format and rules as tools/desk5e_corpus.py, whose PRELUDE, normalise and BEFORE_CASE this one extends.
Labels `b6b1 `. The records are the shapes the apps make: ERPNext's Customer, Supplier, Company, Lead, portal
and imports, CRM's leads and deals (each case names its source). COLD_WARM: a case runs cold (its SETUP starts
with `cold6()`), then warm (`... [warm]`, without it). ALL_STATEMENTS: every statement is compared in order;
the other cases write documents, and their writes, locking reads and transaction control are.
"""

import os as _os
import sys as _sys

_sys.path.insert(0, _os.path.dirname(_os.path.abspath(__file__)))
import desk5e_corpus as _5e  # noqa: E402

SCRATCH = _5e.SCRATCH
LOCK_WAIT = _5e.LOCK_WAIT
DUPLICATE = _5e.DUPLICATE
FORGET = {}
keep = _5e.keep
normalise = _5e.normalise

PRELUDE = _5e.PRELUDE + '''

from frappe.contacts import address_and_contact as ac
from frappe.contacts.address_and_contact import delete_contact_and_address, load_address_and_contact
from frappe.contacts.doctype.address import address as addr
from frappe.contacts.doctype.address.address import (Address, get_address_display, get_address_display_list,
	get_address_templates, get_company_address, get_default_address, render_address)
from frappe.contacts.doctype.contact import contact as con
from frappe.contacts.doctype.contact.contact import Contact, get_default_contact, get_full_name
from frappe.core.doctype.dynamic_link.dynamic_link import DynamicLink, deduplicate_dynamic_links

PLAIN, SMAN = "M5 Plain Doc", "m5-clerk2@example.com"
ACME, BETA, BARE = (TREE, "b6-acme"), (TREE, "b6-beta"), (PLAIN, "b6-plain")
CHILDREN = ("Contact Email", "Contact Phone", "Dynamic Link")


def cold6():
	"""Really cold for 6b1: 5e's, and what a Contact, an Address and a linked document are read from."""
	cold5eb()
	forget_links()
	for k in ("Contact", "Address"):
		for key in list(rraw().scan_iter(f"{frappe.conf.db_name}|document_cache::{k}::*")):
			rraw().unlink(key)


def parties():
	"""Three documents to link to: a title, an empty title, no title field."""
	ins(TREE, ACME[1], title="Acme & Söhne")
	ins(TREE, BETA[1], title="")
	ins(PLAIN, BARE[1])


def to(*links):
	return [{"link_doctype": dt, "link_name": dn} for dt, dn in links]


def contact(first="b6 Ada", /, *links, mail=(), phones=(), how=None, **kw):
	"""A Contact, inserted. mail: addresses, the first one primary; phones: (number, phone, mobile)."""
	return frappe.get_doc({"doctype": "Contact", "first_name": first, "links": to(*links),
		"email_ids": [{"email_id": m, "is_primary": int(i == 0)} for i, m in enumerate(mail)],
		"phone_nos": [{"phone": n, "is_primary_phone": p, "is_primary_mobile_no": m} for n, p, m in phones], **kw}).insert(**(how or {}))


def address(title="b6 Home", /, *links, how=None, **kw):
	return frappe.get_doc({"doctype": "Address", "address_title": title, "address_type": "Billing", "address_line1": "1 <Main> St",
		"city": "Pune", "country": "India", "links": to(*links), **kw}).insert(**(how or {}))


def template(country="India", text=None, default=1):
	text = "{{ address_line1 }}<br>{% if address_line2 %}{{ address_line2 }}<br>{% endif %}{{ city }}, {{ country }}" if text is None else text
	ins("Address Template", country, country=country, is_default=default, template=text)


_TIMES = ("creation", "modified")


def rows6(dt, where="1=1", *args):
	"""Every column of these rows, by name; a time as whether it is of today, a child row without its name."""
	child, out6 = dt in CHILDREN, []
	for r in frappe.db.sql(f"select * from `tab{dt}` where {where} order by " + ("parent, parenttype, parentfield, idx, creation, name" if child else "name"), args, as_dict=True):
		now = frappe.utils.now_datetime()
		out6.append({k: ((now - v).days == 0 if v and k in _TIMES else v) for k, v in sorted(r.items()) if not (child and k == "name")})
	return out6


def book(dt="Contact"):
	"""The Contacts (or Addresses) as they are in the database, with their rows."""
	return [rows6(dt)] + [rows6(c, "parenttype=%s", dt) for c in CHILDREN]


def brief(dt="Contact"):
	fields = "name, full_name, email_id, phone, mobile_no, user, is_primary_contact, company_name, owner, modified_by" if dt == "Contact" else \\
		"name, address_title, address_type, city, is_primary_address, is_shipping_address, disabled, owner, modified_by"
	return [sql5e(f"select {fields} from `tab{dt}` order by creation, name"),
		sql5e("select parent, idx, link_doctype, link_name, link_title from `tabDynamic Link` where parenttype=%s order by creation, idx, parent", dt)]


def told(fn):
	"""[fn's result or error, the messages it left]."""
	frappe.clear_messages()
	return [out(fn), mlog()]


def named(fn):
	"""fn's document by name."""
	return told(lambda: fn().name)


def everyone(fn, *users):
	"""fn as each kind of user: a System Manager, one with a role that may read contacts, a clerk, website users."""
	who = {"Administrator": lambda: fn(), "manager": lambda: with_role5e(SMAN, "System Manager", lambda: as_user(SMAN, fn)),
		"sales": lambda: with_role5e(CLERK2_, "Sales User", lambda: as_user(CLERK2_, fn)),
		**{u: (lambda u=u: as_user(u, fn)) for u in (CLERK, WEB, "Guest")}}
	return {u: told(who[u]) for u in (users or who)}


CLERK2_ = "m5-tree@example.com"


@contextmanager
def with_hooks6(**hooks):
	"""These hooks beside the site's, for get_hooks alone, and the controllers of Contact and Address read again."""
	real = frappe.get_hooks

	def get_hooks(hook=None, default="_KEEP_DEFAULT_LIST", app_name=None, **kw):
		return hooks[hook] if hook in hooks else real(hook, default, app_name, **kw)

	def forget_classes():
		for of in (frappe.controllers, frappe.lazy_controllers):
			for dt in ("Contact", "Address"):
				of.get(frappe.local.site, {}).pop(dt, None)
		for dt in ("Contact", "Address"):
			for key in list(rraw().scan_iter(f"{frappe.conf.db_name}|document_cache::{dt}::*")):
				rraw().unlink(key)

	frappe.get_hooks = get_hooks
	forget_classes()
	try:
		yield
	finally:
		frappe.get_hooks = real
		forget_classes()


def user_with(name="m5-clerk@example.com", **kw):
	"""A User's columns by SQL, and his document."""
	sets = ", ".join(f"`{k}`=%s" for k in kw)
	if kw:
		frappe.db.sql(f"update tabUser set {sets} where name=%s", (*kw.values(), name))
	forget(f"document_cache::User::{name}")
	return frappe.get_doc("User", name)
'''

WARM = _5e.WARM + '''
for _dt in ("Contact", "Contact Email", "Contact Phone", "Dynamic Link", "Address", "Address Template", "Country", "File", "Error Log",
		"Deleted Document", "Google Contacts", "M5 Plain Doc", "Comment"):
	frappe.get_meta(_dt)
	try:
		frappe.model.document.get_controller(_dt)
	except NotImplementedError:
		pass
'''

SETUP = {}
COLD_WARM = set()
ALL_STATEMENTS = set()
_P = "parties()\n"
_T = "parties(); template()\n"

# ---- 1. get_full_name, the name and the fields of a Contact -----------------------------------------
CONTACT = [
	("b6b1 full name",
	 '[out(lambda: get_full_name(*a)) for a in ((), ("A",), ("A", None, "C"), (" A ", "", " C "), (None, None, None, "Co"), ("", " ", None, "Co"), ("A", None, None, "Co"),'
	 ' (5, 0, 1.5), (None, None, None, 7), ("", "", "", ""), ("Zoë", "ß", "漢"), (["x"],))]'
	 ' + [out(lambda: get_full_name(first="A", last="B", company="C")), out(lambda: get_full_name(name="A"))]', "run"),
	("b6b1 contact names",
	 _P + '[named(lambda: contact(*a, **k)) for a, k in ((("b6 Ada",), {}), (("b6 Ada",), {}), (("b6 Ada",), {}), ((" b6 Ada ",), {"last_name": " L ", "middle_name": "M"}),'
	 ' (("b6 Ada", ACME), {}), (("b6 Ada", ACME, BARE), {}), (("b6 Ada", BARE, ACME), {}), ((None,), {"company_name": "b6 Co"}), ((None,), {"company_name": "b6 Co"}),'
	 ' ((None,), {}), (("",), {}), ((None, ACME), {}), (("b6 <b>x</b>",), {}), (("b6 é/漢",), {}), (("b6 Ada",), {"name": "b6 given"}), (("b6 Ada",), {"salutation": "b6 none"}),'
	 ' (("x" * 141,), {}), (("New Contact",), {}))] + [brief()]', "run"),
	("b6b1 contact every column",
	 _P + 'c = contact("b6 Ada", ACME, BETA, BARE, mail=("b6.ada@example.com", "b6.two@example.com"), phones=(("+91 1", 1, 0), ("+91 2", 0, 1), ("+91 3", 0, 0)),'
	 ' last_name="L", company_name="Co", department="D", designation="Boss", status="Open", is_primary_contact=1, unsubscribed=1)\n'
	 '[book(), c.as_dict(no_default_fields=True, convert_dates_to_str=True, no_nulls=True), type(c).__name__, type(c.links[0]).__name__, type(c.email_ids[0]).__name__, type(c.phone_nos[0]).__name__]', "run"),
	("b6b1 contact primary email",
	 'def one(*rows, **kw):\n'
	 '    c = frappe.new_doc("Contact"); c.first_name = "b6 m"; c.update(kw)\n'
	 '    for mail, primary in rows: c.append("email_ids", {"email_id": mail, "is_primary": primary})\n'
	 '    r = told(c.insert)[1:] + [told(lambda: c.set_primary_email())]\n'
	 '    return [r, c.email_id, [x.is_primary for x in c.email_ids]]\n'
	 '[one(), one(("b6.a@example.com", 0)), one(("b6.a@example.com", 0), ("b6.b@example.com", 0)), one(("b6.a@example.com", 0), ("b6.b@example.com", 1)),'
	 ' one(("b6.a@example.com", 1), ("b6.b@example.com", 1)), one((" b6.a@example.com ", 1)), one((None, 1)), one(("nonsense", 1)), one(("b6.a@example.com", "1"), ("b6.b@example.com", 0)),'
	 ' one(("b6.a@example.com", 1), ("b6.a@example.com", 0)), one(email_id="b6.kept@example.com"), one(("b6.a@example.com", True), ("b6.b@example.com", 5))] + [brief()]', "run"),
	("b6b1 contact primary phones",
	 'def one(*rows, **kw):\n'
	 '    c = frappe.new_doc("Contact"); c.first_name = "b6 p"; c.update(kw)\n'
	 '    for n, p, m in rows: c.append("phone_nos", {"phone": n, "is_primary_phone": p, "is_primary_mobile_no": m})\n'
	 '    r = told(c.insert)[1:] + [told(lambda: c.set_primary("phone")), told(lambda: c.set_primary("mobile_no"))]\n'
	 '    return [r, c.phone, c.mobile_no]\n'
	 '[one(), one(("1", 0, 0)), one(("1", 1, 0), ("2", 0, 1)), one(("1", 1, 1)), one(("1", 1, 0), ("2", 1, 0)), one(("1", 0, 1), ("2", 0, 1)), one(("abc", 1, 0)), one((None, 1, 0)), one((" 7 ", 1, 0)),'
	 ' one(phone="9", mobile_no="8")] + [brief()]', "run"),
	("b6b1 contact set_primary of another field", 'c = contact("b6 Ada", phones=(("1", 1, 0),))\n[told(lambda: c.set_primary(f)) + [c.get(f)] for f in ("phone", "mobile_no", "b6_x", "email_id", None)]', "run"),
	("b6b1 contact user by email",
	 '[named(lambda: contact("b6 u", mail=(CLERK,))), named(lambda: contact("b6 u2", mail=("b6.nobody@example.com",))), named(lambda: contact("b6 u3", user="Guest", mail=(CLERK,))),'
	 ' named(lambda: contact("b6 u4", user="b6 nobody")), named(lambda: contact("b6 u5", mail=("admin@example.com",))), brief()]', "run"),
	("b6b1 contact links",
	 _P + 'dt = lambda *links, **kw: named(lambda: frappe.get_doc({"doctype": "Contact", "first_name": "b6 l", "links": list(links), **kw}).insert())\n'
	 'L = lambda d, n, **kw: {"link_doctype": d, "link_name": n, **kw}\n'
	 '[dt(L(*ACME), L(*ACME)), dt(L(*ACME), L(*BETA), L(*ACME), L(*BARE)), dt(L(*ACME, link_title="own")), dt(L(*BETA, link_title="own"), L(*BARE, link_title="own")), dt(L(TREE, "b6 none")), dt(L("B6 No Type", "x")),'
	 ' dt(L(TREE, None)), dt(L(None, "x")), dt({}), dt(L("User", CLERK)), dt(L("Contact", "b6 l-b6-acme")), dt(L("System Settings", "System Settings")), dt(L("M5 Tree", "B6-ACME")), brief()]', "run"),
	("b6b1 contact link statements", _P + 'c = contact("b6 Ada", ACME, BARE, mail=("b6.ada@example.com",))\nc.append("links", {"link_doctype": TREE, "link_name": BETA[1]})\nc.save()\nc.name', "run"),
	("b6b1 contact primary of a party",
	 _P + 'a, b, c = contact("b6 A", ACME, is_primary_contact=1), contact("b6 B", ACME, BARE), contact("b6 C", BARE, is_primary_contact=1)\n'
	 'seen = [brief()[0]]\n'
	 'b.is_primary_contact = 1; b.save(); seen.append(brief()[0])\n'
	 'd = contact("b6 D", is_primary_contact=1); seen.append(brief()[0])\n'
	 'a.reload(); a.is_primary_contact = 1; a.save(); seen.append(brief()[0])\n'
	 'b.reload(); b.save(); seen + [brief()[0], [out(lambda: get_default_contact(*p)) for p in (ACME, BETA)]]', "run"),
	("b6b1 contact primary statements", _P + 'contact("b6 A", ACME, BARE, BETA, is_primary_contact=1); contact("b6 B", BETA, ACME, BARE, is_primary_contact=1).name', "run"),
	("b6b1 contact private methods",
	 _P + 'a = contact("b6 A", ACME, is_primary_contact=1); b = contact("b6 B", ACME, BARE)\n'
	 '[out(lambda: b._get_linked_primary_contacts({ACME, BARE})), out(lambda: a._get_linked_primary_contacts({ACME})), out(lambda: b._lock_linked_documents({ACME, BARE, BETA})), out(lambda: b._lock_linked_documents(set())),'
	 ' out(lambda: b._lock_linked_documents({(TREE, None)})), out(lambda: b._lock_linked_documents({(TREE, None), ACME})), out(lambda: b.validate_primary_contact()), out(lambda: a._get_full_name()), out(lambda: b._get_linked_primary_contacts({("O\'x", "%s {}")}))]', "run"),
	("b6b1 contact questions",
	 _P + 'a, b, c = contact("b6 A", ACME, BARE), contact("b6 B", BARE), contact("b6 C")\n'
	 '[[a.get_link_for(d) for d in (TREE, PLAIN, "User", None)], [a.has_link(*x) for x in (ACME, BETA, BARE, (None, None))], [x.has_common_link(y) for x in (a, b, c) for y in (a, b, c)], out(lambda: a.has_common_link(None)), out(lambda: a.has_link(TREE))]', "run"),
	("b6b1 contact add rows",
	 'c = contact("b6 A", mail=("b6.a@example.com",), phones=(("1", 1, 0),))\n'
	 'r = [told(lambda: c.add_email("b6.a@example.com")), told(lambda: c.add_email("b6.b@example.com")), told(lambda: c.add_email("b6.b@example.com", is_primary=0, autosave=True)), told(lambda: c.add_email("b6.b@example.com", autosave=True)),'
	 ' told(lambda: c.add_phone("1")), told(lambda: c.add_phone("2", is_primary_mobile_no=1)), told(lambda: c.add_phone("3", is_primary_phone=1, autosave=True)), told(lambda: c.add_email(None)), told(lambda: c.add_phone("", autosave=1))]\n'
	 'n = frappe.new_doc("Contact"); n.first_name = "b6 N"\n'
	 'n.add_email("b6.n@example.com", is_primary=True); n.add_phone("5", is_primary_mobile_no=True); n.add_phone("5"); n.insert()\n'
	 '[r, book(), len(c.email_ids), len(c.phone_nos)]', "run"),
	("b6b1 contact edited", _P + 'c = contact("b6 A", ACME, mail=("b6.a@example.com", "b6.b@example.com"), phones=(("1", 1, 1),))\n'
	 'c.email_ids[0].is_primary, c.email_ids[1].is_primary = 0, 1\nc.phone_nos[0].is_primary_phone = 0\nc.last_name = "New"\nc.links = []\nc.save()\n'
	 'r = [book()]\nc.email_ids = []; c.phone_nos = []; c.save()\n[r, book(), mlog()]', "run"),
	("b6b1 contact events", _P + '[events_on(lambda: contact("b6 A", ACME, mail=("b6.a@example.com",)).name), events_on(lambda: frappe.get_doc("Contact", "b6 A-b6-acme").save().name), events_on(lambda: frappe.delete_doc("Contact", "b6 A-b6-acme")), brief()]', "run"),
	("b6b1 contact renamed and deleted",
	 _P + 'a = contact("b6 A", ACME); b = contact("b6 B", BARE)\n'
	 '[told(lambda: frappe.rename_doc("Contact", a.name, "b6 Z")), told(lambda: frappe.get_doc("Contact", "b6 Z").save().name), told(lambda: frappe.delete_doc("Contact", b.name)), told(lambda: frappe.get_doc("Contact", "b6 Z").delete()), book(),'
	 ' sql5e("select deleted_doctype, deleted_name, owner from `tabDeleted Document` where deleted_doctype=\'Contact\' order by deleted_name")]', "run"),
	("b6b1 contact google",
	 'ins("Google Contacts", "b6-g", email_id="b6.g@example.com")\n'
	 '[named(lambda: contact("b6 A", sync_with_google_contacts=1)), named(lambda: contact("b6 B", google_contacts="b6-g")), named(lambda: contact("b6 C", google_contacts="b6-none")),'
	 ' told(lambda: frappe.get_doc("Contact", "b6 B").save().name), named(lambda: contact("b6 D", google_contacts="b6-g", sync_with_google_contacts=0, pulled_from_google_contacts=1)), brief()]', "run"),
	("b6b1 contact in another language", _P + 'in_lang5e("de", lambda: [named(lambda: contact("b6 A", mail=("a@example.com", "b@example.com"), sync_with_google_contacts=1)), named(lambda: contact("b6 B", (TREE, "b6 none")))])', "run"),
]
ALL_STATEMENTS |= {"b6b1 full name"}
COLD_WARM |= {"b6b1 contact link statements", "b6b1 contact primary statements"}

# ---- 2. as the apps do it ---------------------------------------------------------------------------
APPS = [
	# erpnext:erpnext/selling/doctype/customer/customer.py:1104-1146
	("b6b1 apps customer's contact",
	 _P + 'def make(args, primary=1):\n'
	 '    values = {"doctype": "Contact", "is_primary_contact": primary, "links": [{"link_doctype": args.get("doctype"), "link_name": args.get("name")}]}\n'
	 '    values.update({"first_name": "b6 Jo", "middle_name": None, "last_name": "Doe"} if args.get("person") else {"company_name": args.get("name")})\n'
	 '    c = frappe.get_doc(values)\n'
	 '    if args.get("email_id"): c.add_email(args.get("email_id"), is_primary=True)\n'
	 '    if args.get("mobile_no"): c.add_phone(args.get("mobile_no"), is_primary_mobile_no=True)\n'
	 '    return c.insert(ignore_permissions=args.get("ignore"))\n'
	 'D = lambda p, **kw: frappe._dict(doctype=p[0], name=p[1], **kw)\n'
	 '[everyone(lambda: make(D(ACME, email_id="b6.c@example.com", mobile_no="99")).name), named(lambda: make(D(ACME, person=1, ignore=True))), as_user("Guest", lambda: named(lambda: make(D(BARE, ignore=True)))), brief()]', "run"),
	# erpnext:erpnext/portal/utils.py:79-86
	("b6b1 apps portal's contact",
	 _P + 'def make(user, party):\n'
	 '    c = frappe.new_doc("Contact")\n'
	 '    c.update({"first_name": user, "email_id": user})\n'
	 '    c.append("links", dict(link_doctype=party[0], link_name=party[1]))\n'
	 '    c.append("email_ids", dict(email_id=user, is_primary=True))\n'
	 '    c.flags.ignore_mandatory = True\n'
	 '    c.insert(ignore_permissions=True)\n'
	 'as_user(WEB, lambda: [told(lambda: make(WEB, ACME)), told(lambda: make("Guest", ACME))]) + [book()]', "run"),
	# erpnext:erpnext/buying/doctype/request_for_quotation/request_for_quotation.py:291-306
	("b6b1 apps supplier's contact",
	 _P + 'def link(user, name=None):\n'
	 '    if name: c = frappe.get_doc("Contact", name)\n'
	 '    else:\n'
	 '        c = frappe.new_doc("Contact"); c.first_name = "b6 Supp"\n'
	 '        c.append("links", {"link_doctype": ACME[0], "link_name": ACME[1]}); c.append("email_ids", {"email_id": user, "is_primary": 1})\n'
	 '    if not c.email_id and not c.user: c.email_id = user; c.user = user\n'
	 '    c.save(ignore_permissions=True)\n'
	 '    return c.name\n'
	 '[told(lambda: link(WEB)), told(lambda: link(CLERK, "b6 Supp-b6-acme")), told(lambda: link(CLERK, "b6 none")), named(lambda: contact("b6 bare")), told(lambda: link(CLERK, "b6 bare")), brief()]', "run"),
	# erpnext:erpnext/crm/doctype/lead/lead.py:276-310, crm:crm/fcrm/doctype/crm_deal/crm_deal.py:451-478
	("b6b1 apps lead's contact",
	 'def make(lead):\n'
	 '    c = frappe.new_doc("Contact")\n'
	 '    c.update({"first_name": lead.get("first_name"), "last_name": lead.get("last_name"), "salutation": lead.get("salutation"), "gender": lead.get("gender"), "designation": lead.get("job"), "company_name": lead.get("company")})\n'
	 '    if lead.get("email"): c.append("email_ids", {"email_id": lead["email"], "is_primary": 1})\n'
	 '    if lead.get("phone"): c.append("phone_nos", {"phone": lead["phone"], "is_primary_phone": 1})\n'
	 '    if lead.get("mobile"): c.append("phone_nos", {"phone": lead["mobile"], "is_primary_mobile_no": 1})\n'
	 '    c.insert(ignore_permissions=True)\n'
	 '    c.reload()\n'
	 '    return c.name\n'
	 'ins("Gender", "b6 G", gender="b6 G"); ins("Salutation", "b6 S", salutation="b6 S")\n'
	 '[told(lambda: make({"first_name": "b6 Le", "last_name": "Ad", "email": "b6.lead@example.com", "phone": "1", "mobile": "2", "gender": "b6 G", "salutation": "b6 S", "company": "Co", "job": "CEO"})), told(lambda: make({"first_name": "b6 X", "gender": "b6 none"})),'
	 ' as_user(CLERK, lambda: told(lambda: make({"company": "b6 Only"}))), told(lambda: make({})), book()]', "run"),
	# crm:crm/api/contact.py:71-126
	("b6b1 apps CRM's changes",
	 'def create(name, field, value):\n'
	 '    if not frappe.has_permission("Contact", "write", name): frappe.throw(frappe._("Not permitted"), frappe.PermissionError)\n'
	 '    c = frappe.get_cached_doc("Contact", name)\n'
	 '    if field == "email": c.append("email_ids", {"email_id": value, "is_primary": 1 if len(c.email_ids) == 0 else 0})\n'
	 '    else: c.append("phone_nos", {"phone": value, "is_primary_mobile_no": 1 if len(c.phone_nos) == 0 else 0})\n'
	 '    c.save()\n    return True\n'
	 'def primary(name, value):\n'
	 '    if not frappe.has_permission("Contact", "write", name): frappe.throw(frappe._("Not permitted"), frappe.PermissionError)\n'
	 '    c = frappe.get_doc("Contact", name)\n'
	 '    for e in c.email_ids: e.is_primary = int(e.email_id == value)\n'
	 '    c.save()\n    return c.email_id\n'
	 'n = contact("b6 A").name\n'
	 '[told(lambda: create(n, "email", "b6.1@example.com")), told(lambda: create(n, "email", "b6.2@example.com")), told(lambda: create(n, "phone", "5")), told(lambda: primary(n, "b6.2@example.com")), told(lambda: primary(n, "b6.none@example.com")),'
	 ' everyone(lambda: create(n, "phone", "7"), "manager", "sales", CLERK, WEB, "Guest"), everyone(lambda: primary(n, "b6.1@example.com"), "sales", CLERK, "Guest"), brief()]', "run"),
	# crm:crm/api/contact.py:129-166, erpnext:erpnext/utilities/party_import_provider.py:200-210
	("b6b1 apps searches",
	 _P + 'contact("b6 A", ACME, mail=("b6.a@example.com",)); contact("b6 B", ACME, BARE, mail=("b6.b@example.com",), phones=(("5", 0, 1),))\n'
	 'as_user(CLERK, lambda: contact("b6 Own", mail=("b6.own@example.com",)))\n'
	 'find = lambda txt: [list(r) for r in frappe.get_list("Contact", filters=[["Contact", "email_id", "is", "set"]], fields=["full_name", "email_id", "name"], or_filters=[["Contact", f, "like", f"%{txt}%"] for f in ("full_name", "email_id", "name")],'
	 ' limit_start=0, limit_page_length=20, order_by="email_id, full_name, name", ignore_permissions=False, as_list=True, strict=False)]\n'
	 'linked = lambda party, **kw: frappe.db.get_value("Contact", [["Dynamic Link", "link_doctype", "=", party[0]], ["Dynamic Link", "link_name", "=", party[1]], *[[f, "=", v] for f, v in kw.items()]])\n'
	 '[everyone(lambda: find("b6")), find("b6.b"), linked(ACME, email_id="b6.b@example.com"), linked(BARE, mobile_no="5"), linked(BETA)]', "run"),
]

# ---- 3. who may do what with whose contact ----------------------------------------------------------
RIGHTS = [
	("b6b1 rights contact",
	 _P + 'mine = as_user(CLERK, lambda: contact("b6 Mine", mail=("b6.mine@example.com",))).name\n'
	 'web = as_user(WEB, lambda: told(lambda: contact("b6 Web").name))\n'
	 'boss = contact("b6 Boss", ACME).name\n'
	 'ask = lambda: [[frappe.has_permission("Contact", p, doc=n) for p in ("read", "write", "create", "delete", "share", "print")] for n in (mine, boss)]\n'
	 'change = lambda n: lambda: frappe.get_doc("Contact", n).update({"department": "b6"}).save().name\n'
	 '[web, everyone(ask), everyone(lambda: frappe.get_doc("Contact", boss).check_permission()), everyone(lambda: frappe.get_doc("Contact", mine).check_permission("write")), everyone(change(boss)), everyone(change(mine)),'
	 ' everyone(lambda: frappe.get_list("Contact", pluck="name", order_by="name")), everyone(lambda: contact("b6 New").name), everyone(lambda: frappe.delete_doc("Contact", boss), WEB, "Guest", CLERK, "sales"), brief()]', "run"),
	("b6b1 rights address",
	 _P + 'mine = as_user(CLERK, lambda: address("b6 Mine")).name\n'
	 'web = as_user(WEB, lambda: told(lambda: address("b6 Web").name))\n'
	 'boss = address("b6 Boss", ACME).name\n'
	 'ask = lambda: [[frappe.has_permission("Address", p, doc=n) for p in ("read", "write", "create", "delete", "share", "print")] for n in (mine, boss)]\n'
	 'change = lambda n: lambda: frappe.get_doc("Address", n).update({"county": "b6"}).save().name\n'
	 '[web, everyone(ask), everyone(lambda: frappe.get_doc("Address", boss).check_permission()), everyone(lambda: frappe.get_doc("Address", mine).check_permission("write")), everyone(change(boss)), everyone(change(mine)),'
	 ' everyone(lambda: frappe.get_list("Address", pluck="name", order_by="name")), everyone(lambda: address("b6 New").name), everyone(lambda: frappe.delete_doc("Address", boss), WEB, "Guest", CLERK, "sales"), brief("Address")]', "run"),
	("b6b1 rights details",
	 _P + 'c = contact("b6 Boss", ACME, mail=("b6.boss@example.com",), phones=(("1", 1, 0), ("2", 0, 1)), designation="D", department="E").name\n'
	 'mine = as_user(CLERK, lambda: contact("b6 Mine")).name\n'
	 '[everyone(lambda: con.get_contact_details(c)), everyone(lambda: con.get_contact_details(mine), CLERK, WEB), everyone(lambda: rcall("frappe.contacts.doctype.contact.contact.get_contact_details", contact=c)),'
	 ' [told(lambda: con.get_contact_details(x)) for x in ("b6 none", "", None, 5, ["x"])], [rcall("frappe.contacts.doctype.contact.contact.get_contact_details", contact=x) for x in ("b6 none", "", None, 5, ["x"])]]', "run"),
	("b6b1 rights the primary of a party by others",
	 _T + 'c = contact("b6 A", ACME, is_primary_contact=1).name; a = address("b6 A", ACME, is_primary_address=1, is_shipping_address=1).name\n'
	 'r = everyone(lambda: [contact(f"b6 {frappe.session.user[:7]}", ACME, is_primary_contact=1).name, address(f"b6 {frappe.session.user[:7]}", ACME, is_primary_address=1).name, get_default_contact(*ACME), get_default_address(*ACME)])\n'
	 '[r, brief(), brief("Address")]', "run"),
	("b6b1 rights invite", 'c = contact("b6 Boss").name\n[everyone(lambda: con.invite_user(c)), everyone(lambda: rcall("frappe.contacts.doctype.contact.contact.invite_user", contact="b6 none"), CLERK, "Guest")]', "run"),
	("b6b1 rights display",
	 _T + 'a = address("b6 Boss", ACME).name\n'
	 'mine = as_user(CLERK, lambda: address("b6 Mine")).name\n'
	 'http = lambda x: rcall("frappe.contacts.doctype.address.address.get_address_display", address_dict=x)\n'
	 '[everyone(lambda: get_address_display(a)), everyone(lambda: get_address_display(mine), CLERK, WEB, "Guest"), everyone(lambda: render_address(a)), everyone(lambda: render_address(a, check_permissions=False)), everyone(lambda: http(a)),'
	 ' everyone(lambda: get_address_display({"address_line1": "<x>", "city": "C", "country": "India"}), CLERK, WEB, "Guest"), [http(x) for x in ({"city": "C"}, "{}", "", None, 5, ["x"], "b6 none")]]', "run"),
	("b6b1 rights lists",
	 _T + 'a = address("b6 Boss", ACME, is_primary_address=1); c = contact("b6 Boss", ACME, is_primary_contact=1)\n'
	 'as_user(CLERK, lambda: [frappe.get_doc({"doctype": "Address", "address_title": "b6 Mine", "address_type": "Shop", "address_line1": "x", "city": "y", "country": "India", "links": to(ACME)}).insert(ignore_permissions=True)])\n'
	 'names = lambda rows: [[r.name, r.get("display"), r.owner] for r in rows]\n'
	 'def onload():\n'
	 '    d = frappe.get_doc(*ACME); load_address_and_contact(d); o = d.get("__onload")\n'
	 '    return [names(o.addr_list), names(o.contact_list), sorted(o)]\n'
	 '[everyone(lambda: names(get_address_display_list(*ACME))), everyone(lambda: names(con.get_contact_display_list(*ACME))), everyone(onload), everyone(lambda: get_default_address(*ACME)), everyone(lambda: get_default_contact(*ACME)), everyone(lambda: get_company_address(None))]', "run"),
	("b6b1 rights links and default over a request",
	 _P + 'address("b6 Boss", ACME)\n'
	 'http = lambda **kw: rcall("frappe.contacts.doctype.address.address.get_default_address", **kw)\n'
	 '[everyone(lambda: http(doctype=ACME[0], name=ACME[1])), http(doctype=ACME[0], name=None), http(doctype=ACME[0]), http(doctype=None, name="x"), http(doctype=ACME[0], name=ACME[1], sort_key="name; drop"), http(doctype=ACME[0], name=ACME[1], sort_key="is_shipping_address"), http(doctype=ACME[0], name=5), http(doctype=ACME[0], name=ACME[1], sort_key=None)]', "run"),
]

# ---- 4. the User's Contact --------------------------------------------------------------------------
_PROFILES = ('bare5e(CLERK, "Administrator")\n'
	'p, q = [frappe.get_doc({"doctype": "Role Profile", "role_profile": n, "roles": [{"role": r} for r in rs]}).insert().name for n, rs in (("b6 Prof", ("Sales User", "Purchase User")), ("b6 Two", ("Purchase User", "Purchase Manager")))]\n'
	'from frappe.model.document import execute_action\n'
	'free = lambda n: frappe.get_doc("Role Profile", n).unlock()\nfree(p); free(q)\n'   # an insert locks it until its job has run
	'work = lambda n: told(lambda: execute_action("Role Profile", n, "update_all_users"))\n'
	'mine = lambda u=CLERK: [sorted(r[0] for r in frappe.db.sql("select role from `tabHas Role` where parent=%s and parenttype=\\\'User\\\'", u)), sql5e("select idx, role_profile from `tabUser Role Profile` where parent=%s order by idx", u), sql5e("select role_profile_name, user_type from tabUser where name=%s", u)]\n')
USERS = [
	("b6b1 user contact made",
	 'from frappe.core.doctype.user.user import create_contact\n'
	 'ins("Gender", "b6 G", gender="b6 G")\n'
	 'u = user_with(gender="b6 G", phone="+91 1", mobile_no="+91 2", last_name="L")\n'
	 '[told(lambda: create_contact(u)), book(), told(lambda: create_contact(u, ignore_mandatory=True)), brief(), told(lambda: create_contact(user_with("Guest"))), told(lambda: create_contact(user_with("Administrator"))), told(lambda: create_contact(user_with(WEB), ignore_links=True)), brief()]', "run"),
	("b6b1 user contact kept",
	 'from frappe.core.doctype.user.user import create_contact\n'
	 'def go(rows, **kw):\n'
	 '    frappe.db.sql("delete from tabContact"); [frappe.db.sql(f"delete from `tab{t}` where parenttype=\'Contact\'") for t in CHILDREN]\n'
	 '    contact("b6 Was", mail=("b6.other@example.com", CLERK), phones=rows, designation="Kept")\n'
	 '    return [told(lambda: create_contact(user_with(**kw))), brief(), [[p["phone"], p["is_primary_phone"], p["is_primary_mobile_no"]] for p in rows6("Contact Phone")]]\n'
	 '[go((), phone="1", mobile_no="2"), go((("1", 0, 0),), phone="1", mobile_no="1"), go((("9", 1, 1),), phone="1", mobile_no="2"), go((("9", 1, 0),), phone=None, mobile_no="3"), go((), phone="4", mobile_no="4"), go((), phone="", mobile_no=""), go((), phone="x", mobile_no="5")]', "run"),
	("b6b1 user contact found",
	 'from frappe.core.doctype.user.user import create_contact\n'
	 'ins("Contact Email", "b6-orphan", parent="b6 gone", parenttype="Contact", parentfield="email_ids", idx=1, email_id=CLERK)\n'
	 '[con.get_contact_name(CLERK), told(lambda: create_contact(user_with())), con.get_contact_name(CLERK), con.get_contact_name("b6 none"), con.get_contact_name(None), con.get_contact_name(""), brief()]', "run"),
	("b6b1 user contact twice the name",
	 'from frappe.core.doctype.user.user import create_contact\n'
	 'contact("M5 Clerk")\n'
	 'real = con.append_number_if_name_exists\n'
	 'con.append_number_if_name_exists = lambda dt, name: name\n'
	 'try: r = told(lambda: create_contact(user_with()))\n'
	 'finally: con.append_number_if_name_exists = real\n'
	 '[r, told(lambda: create_contact(user_with())), brief()]', "run"),
	("b6b1 user contact changed meanwhile",
	 'from frappe.core.doctype.user.user import create_contact\n'
	 'c = contact("b6 Was", mail=(CLERK,)).name\n'
	 'def later(doc, method):\n'
	 '    if doc.doctype == "Contact" and method == "before_validate": raise frappe.TimestampMismatchError("b6")\n'
	 'frappe.flags.qa5c_event = later\n'
	 'try:\n'
	 '    try: create_contact(user_with()); r = None\n'
	 '    except Exception as e: r = [type(e).__name__, list(e.args), type(e.__context__).__name__, frappe.RetryBackgroundJobError is type(e)]\n'
	 'finally: frappe.flags.pop("qa5c_event", None)\n'
	 '[r, brief()]', "run"),
	("b6b1 user saved by others",
	 'save = lambda who, **kw: lambda: frappe.get_doc("User", who).update(kw).save().name\n'
	 'bare5e(CLERK, WEB)\n'
	 'r = [as_user(CLERK, lambda: told(save(CLERK, phone="+91 5"))), as_user(CLERK, lambda: told(save(WEB, phone="1"))), as_user("Guest", lambda: told(save(CLERK, phone="1"))), as_user(WEB, lambda: told(save(WEB, first_name="b6 Web")))]\n'
	 '[r, user5e(CLERK), user5e(WEB), pending(), brief()]', "run"),
	("b6b1 user save's job", 'bare5e(CLERK)\nuser_jobs(lambda: user_with().update({"phone": "+91 5"}).save().name)', "run"),
	("b6b1 user save in tests", 'bare5e(CLERK)\nfrappe.in_test = True\ntry: r = told(lambda: user_with(phone="+91 7").update({"last_name": "New"}).save().name)\nfinally: frappe.in_test = False\n[r, book()]', "run"),
	# Role Profiles, as erpnext:erpnext/setup/install.py and hrms:hrms/setup.py make them
	("b6b1 user role profiles",
	 _PROFILES + 'd = lambda: frappe.get_doc("User", CLERK)\n'
	 'u = d(); u.append("role_profiles", {"role_profile": p}); r = [told(lambda: u.save().name), mine()]\n'
	 'u = d(); u.append("role_profiles", {"role_profile": q}); u.append("role_profiles", {"role_profile": q}); r += [told(lambda: u.save().name), mine()]\n'
	 'u = d(); u.append("roles", {"role": "Report Manager"}); r += [told(lambda: u.save().name), mine()]\n'
	 'u = d(); u.set("role_profiles", []); r += [told(lambda: u.save().name), mine()]\n'
	 'u = d(); u.role_profile_name = p; r += [told(lambda: u.save().name), mine()]\n'
	 'u = d(); u.append("role_profiles", {"role_profile": "b6 none"}); r += [told(lambda: u.save().name), mine()]\n'
	 'u = frappe.get_doc("User", "Administrator"); u.append("role_profiles", {"role_profile": p}); r + [told(lambda: u.save().name), mine("Administrator")]', "run"),
	("b6b1 user role profile changed",
	 _PROFILES + 'u = frappe.get_doc("User", CLERK); u.append("role_profiles", {"role_profile": p}); u.save()\nr = [mine()]\n'
	 'x = frappe.get_doc("Role Profile", p); x.append("roles", {"role": "Report Manager"}); x.roles = [y for y in x.roles if y.role != "Sales User"]\n'
	 'r += [user_jobs(lambda: x.save().name), mine(), told(lambda: frappe.get_doc("Role Profile", p).save().name), work(p), mine(), told(x.update_all_users), mine(), rows6("Role Profile"), x.get_permission_log_options()]\n'
	 'r += [everyone(lambda: [frappe.get_doc("Role Profile", p).save().name, free(p)]), told(lambda: frappe.get_doc({"doctype": "Role Profile", "role_profile": p}).insert().name), [x.split("]: ")[-1] for x in told(lambda: frappe.get_doc({"doctype": "Role Profile"}).insert().name)[0][0]]]\n'
	 'r + [told(lambda: frappe.delete_doc("Role Profile", p)), told(lambda: frappe.delete_doc("Role Profile", q)), sql5e("select name from `tabRole Profile` order by name")]', "run"),
	("b6b1 user role profile of a user with email accounts",
	 _PROFILES + 'ins("Email Account", "b6 Mail", email_id="b6.mail@example.com", email_account_name="b6 Mail", awaiting_password=1)\n'
	 'mail = lambda u, n, **kw: ins("User Email", n, parent=u, parenttype="User", parentfield="user_emails", idx=1, email_account="b6 Mail", email_id="b6.mail@example.com", **kw)\n'
	 'mail(WEB, "b6 m1", awaiting_password=1); mail(CLERK2_, "b6 m2", awaiting_password=1, used_oauth=1)\n'
	 'bare5e(WEB, CLERK2_)\nwho = (CLERK, WEB, CLERK2_)\n'
	 'for u in who: d = frappe.get_doc("User", u); d.append("role_profiles", {"role_profile": p}); d.save()\n'
	 'asked = lambda: sql5e("select defvalue, parent, parenttype from tabDefaultValue where defkey=\'email_user_password\'")\n'
	 'r = [[mine(u) for u in who], asked()]\n'
	 'x = frappe.get_doc("Role Profile", p); x.roles = [y for y in x.roles if y.role != "Sales User"]\n'
	 'r += [told(lambda: x.save().name), work(p), [mine(u) for u in who], asked()]\n'
	 'frappe.db.sql("update `tabEmail Account` set awaiting_password=0 where name=\'b6 Mail\'"); frappe.clear_document_cache("Email Account", "b6 Mail"); forget(f"document_cache::User::{WEB}")\n'
	 'u = frappe.get_doc("User", WEB); r += [told(lambda: u.save().name), asked()]\n'
	 'u = frappe.get_doc("User", WEB); u.append("user_emails", {"email_account": "b6 Mail"}); r += [told(lambda: u.save().name)]\n'
	 'u = frappe.get_doc("User", WEB); u.enabled = 0; r += [told(lambda: u.save().name), told(lambda: as_user(WEB, lambda: frappe.get_doc("User", WEB).save().name))]\n'
	 'r + [sql5e("select parent, email_account, email_id, awaiting_password, used_oauth, enable_outgoing from `tabUser Email` where parent in %s order by parent", who)]', "run"),
	("b6b1 user with an open session",
	 'bare5e(CLERK, WEB)\n'
	 'data = lambda u, n: frappe.as_json({"user": u, "session_ip": f"10.0.0.{n}", "last_updated": f"2026-01-0{n} 10:00:00", "creation": "2026-01-01 09:00:00", "user_agent": f"b6 {n}", "csrf_token": None}, indent=None)\n'
	 'for n, u in ((1, CLERK), (2, CLERK), (3, WEB)): frappe.db.sql("insert into tabSessions (user, sid, sessiondata, ipaddress, lastupdate) values (%s, %s, %s, %s, %s)", (u, f"b6{n}hash", data(u, n), "127.0.0.1", f"2026-01-0{n}"))\n'
	 'forget(f"document_cache::User::{CLERK}"); forget(f"document_cache::User::{WEB}")\n'
	 'plain = lambda d: {k: v for k, v in d.items() if k != "sid"}\n'
	 'def own(u, by):\n'
	 '    d = frappe.get_doc("User", u); s = d.active_sessions\n'
	 '    return [len(s), [[type(x).__name__, x.doctype, x.name, x.idx, x.parent, x.parentfield, x.parenttype, x.docstatus, plain(x.as_dict())] for x in s], d.active_sessions == s, d.get("active_sessions") == s, d.as_dict(no_nulls=True)["active_sessions"], d.as_dict(ignore_computed_child_tables=True).get("active_sessions"),'
	 ' [x.name for x in d.get_all_children(include_computed=True) if x.doctype == "User Session Display"], [x.name for x in d.get_all_children() if x.doctype == "User Session Display"], frappe.parse_json(d.as_json())["active_sessions"]]\n'
	 'def saved(u, **kw): d = frappe.get_doc("User", u); d.as_dict(); d.update(kw); d.save(); return [d.phone, d.as_dict()["active_sessions"]]\n'
	 'r = [as_user(by, lambda: told(lambda: own(u, by))) for u, by in ((CLERK, CLERK), (WEB, WEB), (WEB, CLERK), (CLERK, "Administrator"))]\n'
	 'r += [as_user(u, lambda: told(lambda: saved(u, phone="+91 6"))) for u in (CLERK, WEB)]\n'
	 'def odd(fn): return told(fn)\n'
	 'd = as_user(CLERK, lambda: (lambda x: (x.active_sessions, x)[1])(frappe.get_doc("User", CLERK)))\n'
	 'row = d.active_sessions[0]\n'
	 'left = lambda: sql5e("select user, sid from tabSessions where sid like \'b6%%\' order by sid")\n'
	 'r += [odd(row.db_insert), odd(row.db_update), odd(row.delete), odd(row.load_from_db), odd(lambda: setattr(d, "active_sessions", [])), left()]\n'
	 # an administrator saves both, then disables them, which ends their sessions, and saves the disabled one
	 # (LoginManager.logout itself commits: `user-disable` of tools/p3-serve)
	 'r += [told(lambda: saved(u, phone="+91 7")) for u in (CLERK, WEB)] + [left()]\n'
	 'class Manager:\n    def logout(self, arg="", user=None): frappe.db.sql("delete from tabSessions where user=%s", (user,))\nfrappe.local.login_manager = Manager()\n'
	 'try:\n'
	 '    for u in (CLERK, WEB): r += [told(lambda: saved(u, enabled=0)), left()]\n'
	 '    r += [told(lambda: saved(CLERK, phone="+91 8")), told(lambda: saved(CLERK, enabled=1))]\n'
	 'finally: del frappe.local.login_manager\n'
	 'r + [told(lambda: own(CLERK, CLERK)), user5e(CLERK), user5e(WEB)]', "run"),
	("b6b1 user disabled and enabled",
	 'bare5e(CLERK)\nclass Manager:\n    def __init__(self): self.seen = []\n    def logout(self, *a, **k): self.seen.append([a, k])\n'
	 'go = lambda **kw: told(lambda: frappe.get_doc("User", CLERK).update(kw).save().name)\n'
	 'r = [go(enabled=0), user5e(CLERK), go(last_name="b6"), go(enabled=1)]\n'
	 'frappe.local.login_manager = m = Manager()\n'
	 'try: r += [go(enabled=0), go(first_name="b6 D"), go(enabled=1), go(last_name="E")]\n'
	 'finally: del frappe.local.login_manager\n'
	 '[r, m.seen, user5e(CLERK), told(lambda: frappe.get_doc("User", "Administrator").update({"enabled": 0}).save()), sql5e("select enabled from `tabNotification Settings` where name=%s", CLERK)]', "run"),
	("b6b1 user logout hook",
	 'from frappe.core.doctype.session_default_settings.session_default_settings import clear_session_defaults\n'
	 'ins("Session Default", "b6 1", parent="Session Default Settings", parenttype="Session Default Settings", parentfield="session_defaults", idx=1, ref_doctype=TREE)\n'
	 'frappe.defaults.set_user_default("m5_tree", "b6-x"); frappe.defaults.set_user_default("b6_other", "y")\n'
	 'seen = lambda: sql5e("select parent, defkey, defvalue from tabDefaultValue where defkey in (\'m5_tree\', \'b6_other\') order by parent, defkey")\n'
	 '[seen(), told(clear_session_defaults), seen(), as_user(CLERK, lambda: told(clear_session_defaults)), seen(), frappe.get_hooks("on_logout")]', "run"),
	# erpnext:erpnext/hooks.py:452
	("b6b1 user update_contact",
	 'contact("b6 Was", mail=(CLERK,)); contact("b6 Web", mail=(WEB,), phones=(("1", 1, 0),))\n'
	 '[told(lambda: con.update_contact(user_with(phone="8", last_name="Upd"), "after_insert")), told(lambda: con.update_contact(user_with(WEB, last_name=None), None)), told(lambda: con.update_contact(user_with("Guest"), None)), told(lambda: con.update_contact(frappe._dict(name=CLERK, first_name="b6 D"), None)), brief()]', "run"),
]
LIFE = {"b6b1 user saved by others", "b6b1 user save's job", "b6b1 user save in tests"}

# ---- 5. Address -------------------------------------------------------------------------------------
ADDRESS = [
	("b6b1 address names",
	 _P + '[named(lambda: address(*a, **k)) for a, k in ((("b6 Home",), {}), (("b6 Home",), {}), (("b6 Home",), {}), ((" b6 Home ",), {"address_type": "Shop"}), ((None, ACME), {}), ((None, BARE), {}), ((None, BETA), {}), ((None,), {}), (("",), {}),'
	 ' (("b6 é/漢",), {}), (("b6 Home",), {"name": "b6 given"}), (("b6 x",), {"address_type": "Nonsense"}), (("b6 x",), {"address_type": None}), (("b6 x",), {"city": None}), (("b6 x",), {"country": "b6 none"}), (("b6 x",), {"country": None}),'
	 ' (("b6 x",), {"email_id": "nonsense"}), (("b6 x",), {"phone": "abc"}), (("y" * 139,), {}), ((5,), {}))] + [brief("Address")]', "run"),
	("b6b1 address names in another language", 'in_lang5e("de", lambda: [named(lambda: address("b6 Haus")), named(lambda: address("b6 Haus")), named(lambda: address(None))]) + [brief("Address")]', "run"),
	("b6b1 address every column",
	 _P + 'a = address("b6 Home", ACME, BETA, BARE, address_line2="2", county="K", state="MH", pincode="411001", email_id="b6.a@example.com", phone="+91 1", fax="F", is_primary_address=1, is_shipping_address=1)\n'
	 '[book("Address"), a.as_dict(no_default_fields=True, convert_dates_to_str=True), type(a).__name__, a.flags.linked, a.doctype]', "run"),
	("b6b1 address of its owner's contact",
	 _P + 'contact("b6 Me", ACME, BARE, mail=(CLERK,)); contact("b6 Web", mail=(WEB,))\n'
	 'as_user(CLERK, lambda: [named(lambda: address("b6 Mine")), named(lambda: address("b6 Mine2", BETA)), named(lambda: address(None))]) + [as_user(WEB, lambda: named(lambda: address("b6 W"))), brief("Address"), out(lambda: frappe.new_doc("Address").link_address())]', "run"),
	("b6b1 address preferred",
	 _P + 'a = address("b6 A", ACME, is_primary_address=1, is_shipping_address=1); b = address("b6 B", ACME, BARE); seen = [brief("Address")[0]]\n'
	 'b.is_primary_address = 1; b.save(); seen.append(brief("Address")[0])\n'
	 'c = address("b6 C", BARE, is_primary_address=1, is_shipping_address=1, disabled=1); seen.append(brief("Address")[0])\n'
	 'd = address("b6 D", BARE, is_primary_address=1); seen.append(brief("Address")[0]); d.reload(); d.save()\n'
	 'seen + [brief("Address")[0], [out(lambda: addr.get_preferred_address(*p, *k)) for p in (ACME, BARE, BETA) for k in ((), ("is_shipping_address",), ("name",), (None,))]]', "run"),
	("b6b1 address statements", _P + 'a = address("b6 A", ACME, BARE, is_primary_address=1, is_shipping_address=1)\nb = address("b6 B", ACME, is_primary_address=1)\nb.address_line1 = "x"; b.save()\nb.name', "run"),
	("b6b1 address links", _P + '[named(lambda: address("b6 A", *l)) for l in ((ACME, ACME), (ACME, BARE, ACME, BETA), ((TREE, "b6 none"),), ((None, None),), (("User", CLERK),))] + [brief("Address")]', "run"),
	("b6b1 address questions",
	 _P + 'a, b, c, k = address("b6 A", ACME, BARE), address("b6 B", BARE), address("b6 C"), contact("b6 K", ACME)\n'
	 '[[a.has_link(*x) for x in (ACME, BETA)], [x.has_common_link(y) for x in (a, b, c, k) for y in (a, b, c, k)], [addr.get_condensed_address(a), addr.get_condensed_address(a, no_title=True), out(lambda: addr.get_condensed_address({})), out(lambda: addr.get_condensed_address({"city": 5, "state": "x"}))]]', "run"),
	("b6b1 address events", _P + '[events_on(lambda: address("b6 A", ACME, is_primary_address=1).name), events_on(lambda: frappe.get_doc("Address", "b6 A-Billing").save().name), told(lambda: frappe.rename_doc("Address", "b6 A-Billing", "b6 Z")), events_on(lambda: frappe.delete_doc("Address", "b6 Z")), brief("Address")]', "run"),
	# erpnext:erpnext/utilities/party_import_provider.py:163-195, erpnext:erpnext/crm/frappe_crm_api.py:68-96
	("b6b1 apps imported address",
	 _T + 'row = {"address_line1": "L1", "city": "Pune", "country": "India", "pincode": "", "state": None}\n'
	 'def make(row, party, primary):\n'
	 '    a = frappe.get_doc({"doctype": "Address", "address_type": "Billing", "address_title": party[1], **{k: v for k, v in row.items() if v not in (None, "")}, "links": to(party)})\n'
	 '    a.insert()\n'
	 '    if primary: a.is_primary_address = 1; a.save()\n'
	 '    return [a.name, get_address_display(a.name)]\n'
	 'def crm(address):\n'
	 '    d = frappe.new_doc("Address")\n'
	 '    for f in ("address_title", "address_type", "address_line1", "city", "country"):\n'
	 '        if address.get(f): d.set(f, address.get(f))\n'
	 '    d.append("links", {"link_doctype": ACME[0], "link_name": ACME[1]})\n'
	 '    d.insert(ignore_mandatory=True)\n'
	 '    return d.name\n'
	 '[told(lambda: make(row, ACME, True)), told(lambda: make(row, ACME, True)), told(lambda: make(row, BARE, False)), told(lambda: crm({"address_title": "b6 C", "city": "X"})), told(lambda: crm({"address_type": "Shop"})), everyone(lambda: crm({"address_type": "Office", "city": "Z"})), brief("Address")]', "run"),
]
COLD_WARM |= {"b6b1 address statements"}

# ---- 6. templates and the functions that show an address ---------------------------------------------
_SHOW = 'A = {"address_title": "T", "address_line1": "1 <Main> St", "address_line2": "", "city": "Pune & Co", "country": "India", "state": None, "links": []}\n'
DISPLAY = [
	("b6b1 display templates",
	 'none = [told(lambda: get_address_templates(a)) for a in ({}, {"country": "India"})] + [told(lambda: addr.get_default_address_template())]\n'
	 'template("India", "IN {{ city }}", 0)\nr = [told(lambda: get_address_templates(a)) for a in ({"country": "India"}, {"country": "Nepal"}, {"country": None}, {})]\n'
	 'template("Nepal", "NP {{ city }}", 1)\n[none, r, [told(lambda: get_address_templates(a)) for a in ({"country": "India"}, {"country": "Germany"}, {"country": None}, {"country": 5}, frappe._dict(country="Nepal"))], told(lambda: addr.get_default_address_template()),'
	 ' told(lambda: get_address_templates(None)), [told(lambda: addr.get_address_template_map(a)) for a in ([], None, [{"country": "India"}], [{"country": "India"}, {"country": "Germany"}], [{}], [{"country": "India"}, {"country": "Nepal"}, {"country": ""}])]]', "run"),
	("b6b1 display text",
	 _SHOW + 'texts = ("{{ address_line1 }}|{{ city }}|{{ state }}|{{ nothing }}", "{% for l in links %}x{% endfor %}{{ address_line2 or \'-\' }}", "{{ city|upper }} {{ city|e }}", "{{ _(\'Address\') }}", "plain", "", None, "{{ frappe.utils.nowdate()[:2] }}",'
	 ' "{{ frappe.db.sql(\'select 1\') }}", "{{ frappe.session.user }}", "{% if city %", "{{ 1/0 }}", "{{ city.__class__ }}", "{% include \'x\' %}", "{{ doc.name }}", "{{ frappe.get_doc(\'User\', \'Administrator\').name }}", "{{ country.nope.nope }}")\n'
	 '[told(lambda: render_address(dict(A), address_template=("b6 T", t))) for t in texts]', "run"),
	("b6b1 display broken template", _SHOW + 'template("India", "{% if city %")\n[told(lambda: get_address_display(dict(A))), in_lang5e("de", lambda: told(lambda: render_address(dict(A)))), as_user("Guest", lambda: told(lambda: get_address_display(dict(A))))]', "run"),
	("b6b1 display arguments",
	 _T + _SHOW + 'n = address("b6 A", ACME).name\nd = frappe.get_doc("Address", n)\n'
	 '[told(lambda: get_address_display(x)) for x in (None, "", {}, 0, n, d.as_dict(), "b6 none", 5, d, [n], frappe._dict(A))] + [told(d.get_display), told(lambda: render_address(n, address_template=("x", "only {{ city }}"))),'
	 ' told(lambda: render_address(n, address_template="ab")), told(lambda: render_address(n, address_template=("a",))), told(lambda: render_address(n, True, ("a", "b", "c"))), sorted(A)]', "run"),
	("b6b1 display cached document", _T + 'n = address("b6 A", ACME).name\ncold6()\nr = [get_address_display(n), get_address_display(n)]\nfrappe.get_doc("Address", n).update({"city": "New"}).save()\n[r, get_address_display(n), get_address_display(n)]', "run"),
	("b6b1 display list",
	 _T + 'for i, kw in enumerate(({}, {"is_primary_address": 1}, {"disabled": 1}, {"country": "Nepal"})):\n'
	 '    n = address(f"b6 {i}", ACME, BARE, **kw).name; frappe.db.sql("update tabAddress set creation=%s where name=%s", (at5(9 - i), n))\n'
	 'strip = lambda rows: [{k: v for k, v in r.items() if k not in ("creation", "modified")} for r in rows]\n'
	 '[told(lambda: strip(get_address_display_list(*ACME))), told(lambda: get_address_display_list(*BETA)), told(lambda: get_address_display_list(None, None)), told(lambda: get_address_display_list(TREE, "b6 none")), type(get_address_display_list(*ACME)[0]).__name__]', "run"),
	("b6b1 display list of contacts",
	 _P + 'for i, kw in enumerate(({}, {"is_primary_contact": 1}, {"company_name": "Co"})):\n'
	 '    n = contact(f"b6 {i}", ACME, **kw).name; frappe.db.sql("update tabContact set creation=%s where name=%s", (at5(9 - i), n))\n'
	 'strip = lambda rows: [{k: v for k, v in r.items() if k not in ("creation", "modified")} for r in rows]\n'
	 '[told(lambda: strip(con.get_contact_display_list(*ACME))), told(lambda: con.get_contact_display_list(*BETA)), told(lambda: con.get_contact_display_list(None, None))]', "run"),
	("b6b1 display defaults",
	 _T + 'x = [out(lambda: get_default_address(*ACME))]\n'
	 'a, b, c = address("b6 A", ACME), address("b6 B", ACME, is_shipping_address=1), address("b6 C", ACME, BARE, is_primary_address=1); address("b6 D", BETA, disabled=1)\n'
	 'x + [told(lambda: get_default_address(*p, *k)) for p in (ACME, BARE, BETA, (TREE, None), (None, None), ("Company", "x")) for k in ((), ("is_shipping_address",), ("disabled",), (None,))] + [told(lambda: get_default_address({"a": 1}, "x")), told(lambda: get_default_address(ACME[0], [ACME[1]])), told(lambda: get_default_address(ACME[0]))]', "run"),
	("b6b1 default contact",
	 _P + 'x = [get_default_contact(*ACME)]\ncontact("b6 A", ACME); contact("b6 B", ACME, BARE, is_primary_contact=1); ins("Dynamic Link", "b6-orphan", parent="b6 gone", parenttype="Contact", parentfield="links", idx=1, link_doctype=TREE, link_name=BETA[1])\n'
	 'x + [told(lambda: get_default_contact(*p)) for p in (ACME, BARE, BETA, (TREE, None), (None, None), (TREE, "O\'x %s"), ({"a": 1}, "x"), ([TREE], "x"))]', "run"),
	("b6b1 company address",
	 _T + 'r = [told(lambda: get_company_address(c)) for c in (None, "", "b6 Co")]\n'
	 'ins("DocType", "Company", module="QA M5", custom=1)\n'
	 'n = address("b6 HQ").name; ins("Dynamic Link", "b6-co", parent=n, parenttype="Address", parentfield="links", idx=1, link_doctype="Company", link_name="b6 Co")\n'
	 '[r, everyone(lambda: get_company_address("b6 Co")), type(get_company_address("b6 Co")).__name__]', "run"),
	("b6b1 display territory", 'ins("DocType", "Territory", module="QA M5", custom=1)\n[told(lambda: addr.get_territory_from_address(a)) for a in (None, "", {}, "b6 none")]', "run"),
	("b6b1 display website list", '[told(lambda: sorted(addr.get_list_context())), told(lambda: sorted(addr.get_list_context(frappe._dict(a=1)))), told(lambda: addr.get_list_context()["get_list"].__name__)]', "run"),
	("b6b1 display website right", _P + 'contact("b6 W", ACME, mail=(WEB,)); contact("b6 C", mail=(CLERK,))\na, b = address("b6 A", ACME), address("b6 B", BARE)\n[everyone(lambda: [addr.has_website_permission(d, "read", "x") for d in (a, b)]), everyone(lambda: [frappe.has_website_permission(d) for d in (a, b)])]', "run"),
]
ALL_STATEMENTS |= {"b6b1 display templates", "b6b1 display text"}
COLD_WARM |= {"b6b1 display cached document"}

# ---- 7. address_and_contact and Dynamic Link --------------------------------------------------------
BOTH = [
	("b6b1 both onload",
	 _T + 'address("b6 A", ACME, is_primary_address=1); address("b6 B", ACME); contact("b6 C", ACME, mail=("b6.c@example.com",))\n'
	 'def load(p, *k):\n'
	 '    d = frappe.get_doc(*p); r = load_address_and_contact(d, *k); o = d.get("__onload")\n'
	 '    return [r, sorted(o), [[a.name, a.display, a.is_primary_address] for a in o.addr_list], [[c.name, c.email_id] for c in o.contact_list]]\n'
	 '[told(lambda: load(ACME)), told(lambda: load(BARE, "company")), everyone(lambda: load(ACME, "x")), told(lambda: load_address_and_contact(frappe._dict(doctype="x", name="y")))]', "run"),
	("b6b1 both deleted",
	 _P + 'address("b6 A", ACME); address("b6 B", ACME, BARE); contact("b6 C", ACME); contact("b6 D", BARE, ACME, BETA)\n'
	 '[told(lambda: delete_contact_and_address(*ACME)), brief(), brief("Address"), told(lambda: delete_contact_and_address(*ACME)), told(lambda: delete_contact_and_address(*BETA)), told(lambda: delete_contact_and_address(None, None)), brief(),'
	 ' sql5e("select deleted_doctype, deleted_name from `tabDeleted Document` where deleted_name like \'b6%%\' order by 1, 2")]', "run"),
	("b6b1 both deleted by others",
	 _P + 'address("b6 A", ACME); contact("b6 C", ACME); contact("b6 D", BARE, ACME); as_user(CLERK, lambda: contact("b6 M", BETA))\n'
	 '[everyone(lambda: delete_contact_and_address(*ACME), "Guest", WEB, CLERK, "sales"), everyone(lambda: delete_contact_and_address(*BETA), WEB, CLERK), brief(), brief("Address"), told(lambda: delete_contact_and_address(*BARE)), brief()]', "run"),
	("b6b1 both deleted events", _P + 'address("b6 A", ACME); contact("b6 C", ACME, BARE)\nevents_on(lambda: delete_contact_and_address(*ACME))', "run"),
	("b6b1 both deleted twice in one", _P + 'c = contact("b6 C", ACME, BARE); ins("Dynamic Link", "b6-again", parent=c.name, parenttype="Contact", parentfield="links", idx=3, link_doctype=TREE, link_name=ACME[1])\n[told(lambda: delete_contact_and_address(*ACME)), brief()]', "run"),
	("b6b1 link deduplicated",
	 'def one(*rows):\n'
	 '    d = frappe.new_doc("Contact")\n'
	 '    for r in rows: d.append("links", r)\n'
	 '    r = told(lambda: deduplicate_dynamic_links(d))\n'
	 '    return [r, [[l.idx, l.link_doctype, l.link_name, l.link_title, l.parentfield, type(l).__name__] for l in d.links]]\n'
	 'L = lambda d, n, **kw: {"link_doctype": d, "link_name": n, **kw}\n'
	 '[one(), one(L("a", 1)), one(L("a", 1, link_title="t"), L("b", 1)), one(L("a", 1, link_title="t"), L("b", 1), L("a", 1)), one(L("a", "1"), L("a", 1), L("a", None), L("a", None)), one({}, {}),'
	 ' out(lambda: deduplicate_dynamic_links(frappe._dict(links=None))), out(lambda: deduplicate_dynamic_links(None)), DynamicLink.__mro__[1].__name__]', "run"),
	("b6b1 link titles",
	 _P + 'c = frappe.new_doc("Contact")\nfor p in (ACME, BETA, BARE): c.append("links", {"link_doctype": p[0], "link_name": p[1], "link_title": "own"})\n'
	 'r = [told(lambda: ac.set_link_title(c)), [l.link_title for l in c.links]]\nc.append("links", {"link_doctype": TREE, "link_name": "b6 none"})\n[r, told(lambda: ac.set_link_title(c)), told(lambda: ac.set_link_title(frappe.new_doc("Contact")))]', "run"),
	("b6b1 both unlink",
	 _P + 'c, a = contact("b6 C", ACME, BARE).name, address("b6 A", ACME).name\n'
	 '[everyone(lambda: ac.remove_link("Contact", c, *ACME), "Guest", WEB, CLERK), told(lambda: ac.remove_link("Contact", c, *BETA)), told(lambda: ac.remove_link("User", CLERK, *ACME)), told(lambda: ac.remove_link("Contact", "b6 none", *ACME)),'
	 ' told(lambda: ac.remove_link("Contact", c, *ACME)), everyone(lambda: ac.remove_link("Address", a, *ACME), "sales"), rcall("frappe.contacts.address_and_contact.remove_link", doctype="Contact", name=c, link_doctype=None, link_name="x"), brief(), brief("Address")]', "run"),
	("b6b1 both unlink a stale primary",
	 _P + 'c = contact("b6 C", ACME).name\n'
	 'FL_ = "M5 Form Link"\n'
	 'def fields(dt, target): return [f.fieldname for f in ac.get_primary_link_fields(frappe.get_meta(dt), target)]\n'
	 '[fields("User", "Contact"), fields("Contact", "Address"), with_ps([ps(TREE, "kind", "fieldtype", "Link"), ps(TREE, "kind", "options", "Contact")], lambda: [fields(TREE, "Contact"), told(lambda: ac.clear_stale_primary_link("Contact", c, *ACME))]), told(lambda: ac.clear_stale_primary_link("Contact", c, "User", CLERK))]', "run"),
	("b6b1 both linkable doctypes",
	 'ask = lambda txt="", filters=None: ac.filter_dynamic_link_doctypes("DocType", txt, "name", 0, 20, filters if filters is not None else {"fieldtype": "HTML", "fieldname": "contact_html"})\n'
	 '[told(lambda: ask()), told(lambda: ask("m5", {"fieldname": "title"})), everyone(lambda: ask("", {"fieldname": "title"}), CLERK, WEB, "Guest"), told(lambda: ask("M5 T", {"fieldtype": "Data"})), told(lambda: ask(None, {"fieldname": "title"}))]', "run"),
	("b6b1 both queries",
	 _P + 'contact("b6 Ann", ACME, company_name="Co"); contact("b6 Bob", ACME, BARE); address("b6 A", ACME); address("b6 B", BARE, is_primary_address=1)\n'
	 'as_user(CLERK, lambda: [contact("b6 Mine", how={"ignore_permissions": True}), address("b6 Mine")])\n'
	 'q = lambda txt="", field="name", **f: con.contact_query("Contact", txt, field, 0, 20, dict(f))\n'
	 'L = {"link_doctype": TREE, "link_name": ACME[1]}\n'
	 'w = lambda txt="", field="name", **f: addr.address_query("Address", txt, field, 0, 20, dict(f))\n'
	 '[told(lambda: q(**L)), told(lambda: q("ann", **L)), told(lambda: q("b", "full_name", **L)), told(lambda: q("", "b6_none", **L)), told(lambda: q("%", "name", **L)), told(lambda: q()), everyone(lambda: q(**L), "sales", CLERK, WEB, "Guest"),'
	 ' told(lambda: w(**L)), told(lambda: w("b6 b", link_doctype=PLAIN)), told(lambda: w(is_primary_address=1)), told(lambda: w("", "city")), everyone(lambda: w(**L), "sales", CLERK, WEB, "Guest"),'
	 ' told(lambda: con.address_query(json.dumps([L, {"link_doctype": PLAIN, "link_name": BARE[1]}]))), everyone(lambda: con.address_query(json.dumps([L])), CLERK, "Guest"), told(lambda: con.address_query("[]")), told(lambda: con.address_query("x"))]', "run"),
	("b6b1 both lookups",
	 _P + 'contact("b6 A", ACME, phones=(("+91 123", 1, 0),)); contact("b6 B", ACME)\n'
	 '[[told(lambda: con.get_contact_with_phone_number(n)) for n in ("123", "23", None, "", "9999", 123)], told(lambda: con.get_contacts_linking_to(*ACME)), told(lambda: con.get_contacts_linking_to(*ACME, fields=["name", "full_name"])), told(lambda: con.get_contacts_linked_from(TREE, ACME[1])),'
	 ' told(lambda: con.get_contacts_linked_from("Address", "x")), everyone(lambda: con.get_contacts_linking_to(*ACME), CLERK, "sales", "Guest")]', "run"),
]

# ---- 8. a site whose Contact links to a Customer (its permission handlers) ---------------------------
_CUST = ('ins("DocPerm", "b6-perm", parent="Customer", parenttype="DocType", parentfield="permissions", idx=1, role="M5 Clerk", permlevel=0, read=1) if {0} else None\n'
	'LINK = [ps("Contact", "google_contacts", "options", "Customer"), ps("Address", "country", "options", "Supplier")]\n')
HANDLERS = [
	("b6b1 handler without a party field",
	 _P + 'c, a = contact("b6 C", ACME), address("b6 A", ACME)\n'
	 '[everyone(lambda: [ac.has_permission(d, "read", "x") for d in (c, a)]), everyone(lambda: [ac.get_permission_query_conditions(d) for d in ("Contact", "Address")]), ac.get_permission_query_conditions_for_contact(CLERK), ac.get_permission_query_conditions_for_address(None),'
	 ' told(lambda: ac.get_permitted_and_not_permitted_links("Contact")), told(lambda: ac.get_permitted_and_not_permitted_links("User"))]', "run"),
	("b6b1 handler with a party nobody may read",
	 _CUST.format(0) + 'c, a = contact("b6 C"), address("b6 A")\n'
	 'frappe.db.sql("update tabContact set google_contacts=\'b6-cust\' where name=%s", c.name)\nd = contact("b6 D")\n'
	 'def go():\n'
	 '    c.reload()\n'
	 '    return [everyone(lambda: [ac.has_permission(x, "read", "u") for x in (d,)]), everyone(lambda: ac.get_permission_query_conditions("Contact")), everyone(lambda: ac.get_permission_query_conditions("Address")), everyone(lambda: frappe.get_list("Contact", pluck="name", order_by="name")),\n'
	 '        [f.fieldname for f in ac.get_permitted_and_not_permitted_links("Contact")["not_permitted_links"]], everyone(lambda: d.has_permission("read")), everyone(lambda: d.check_permission("write"))]\n'
	 'with_ps(LINK, go)', "run"),
	("b6b1 handler with a party the clerk may read",
	 _CUST.format(1) + 'd = contact("b6 D")\n'
	 'go = lambda: [everyone(lambda: ac.get_permission_query_conditions("Contact")), everyone(lambda: [len(v) for v in ac.get_permitted_and_not_permitted_links("Contact").values()]), everyone(lambda: d.has_permission("read"))]\n'
	 'with_ps(LINK, go)', "run"),
]

# ---- 9. subclasses, from the apps' hooks and by hand --------------------------------------------------
# erpnext:erpnext/accounts/custom/address.py:14-83 on the fixture's DocTypes; crm:crm/overrides/contact.py
_CLASSES = '''
import types, sys
mod = types.ModuleType("qa_m5.b6_classes"); sys.modules["qa_m5.b6_classes"] = mod
calls = []
class Mine(Address):
	def validate(self):
		calls.append(["validate", self.name, self.is_new()])
		if self.get("county") == "own" and not [r for r in self.links if r.link_doctype == TREE]:
			frappe.throw(frappe._("Address needs to be linked to a Company. Please add a row for Company in the Links table."), title=frappe._("Company Not Linked"))
		if hasattr(super(), "validate"):
			super().validate()
	def link_address(self):
		if self.get("county"):
			return
		return super().link_address()
	def on_update(self):
		if hasattr(super(), "on_update"):
			super().on_update()
		calls.append(["on_update", get_address_display(self.as_dict())])
class Second:
	def get_display(self):
		return ["second", super().get_display()]
class Custom(Contact):
	@staticmethod
	def default_list_data():
		return {"rows": ["name"]}
	def _get_full_name(self):
		return "b6 own " + super()._get_full_name()
for c in (Mine, Second, Custom):
	c.__module__ = "qa_m5.b6_classes"; setattr(mod, c.__name__, c)
mod.Other = types.new_class("Other", (frappe.model.document.Document,))
def view(d):
	t = type(d)
	return [t.__name__, t.__module__, [b.__name__ for b in t.__mro__][:5]]
'''
CLASSES = [
	("b6b1 classes extended",
	 _CLASSES + _T + 'with with_hooks6(extend_doctype_class={"Address": ["qa_m5.b6_classes.Mine", "qa_m5.b6_classes.Second"]}):\n'
	 '    contact("b6 Me", ACME, mail=("admin@example.com",))\n'
	 '    a = address("b6 A", ACME, is_primary_address=1); b = frappe.new_doc("Address")\n'
	 '    r = [view(a), view(b), told(a.get_display), told(lambda: address("b6 B", county="own").name), told(lambda: address("b6 C", county="x").name), told(lambda: address("b6 D", ACME, county="own").name),\n'
	 '        told(lambda: get_address_display(a.name)), told(lambda: frappe.get_cached_doc("Address", a.name).get_display()), told(lambda: view(frappe.get_cached_doc("Address", a.name))), view(frappe.get_lazy_doc("Address", a.name)),\n'
	 '        type(a) is type(b), type(pickle.loads(pickle.dumps(a))) is type(a), [x.__name__ if hasattr(x, "__name__") else [y.__name__ for y in x[0]] for x in a.__reduce__()[:2]], everyone(lambda: address("b6 E", ACME).name, CLERK, WEB), brief("Address"), calls]\n'
	 'r', "run"),
	("b6b1 classes overridden",
	 _CLASSES + _P + 'with with_hooks6(override_doctype_class={"Contact": ["qa_m5.b6_classes.Other", "qa_m5.b6_classes.Custom"]}):\n'
	 '    c = contact("b6 A", ACME, mail=("b6.a@example.com",))\n'
	 '    r = [view(c), c.name, c.full_name, c.default_list_data(), view(frappe.get_doc("Contact", c.name)), out(lambda: frappe.get_doc("Contact", c.name).save().full_name), brief(), type(pickle.loads(pickle.dumps(c))).__name__]\n'
	 'r + [view(frappe.get_doc("Contact", c.name))]', "run"),
	("b6b1 classes both hooks",
	 _CLASSES + _T + 'with with_hooks6(override_doctype_class={"Address": ["qa_m5.b6_classes.Mine"]}, extend_doctype_class={"Address": ["qa_m5.b6_classes.Second"]}):\n'
	 '    a = address("b6 A", ACME); r = [view(a), told(a.get_display), calls]\nr', "run"),
	("b6b1 classes that are wrong",
	 _CLASSES + 'def go(**hooks):\n'
	 '    with with_hooks6(**hooks): return told(lambda: view(frappe.new_doc("Contact")))\n'
	 '[go(override_doctype_class={"Contact": ["qa_m5.b6_classes.Other"]}), go(override_doctype_class={"Contact": ["qa_m5.b6_classes.Missing"]}), go(override_doctype_class={"Contact": ["b6_nowhere.Custom"]}), go(override_doctype_class={"Contact": []}), go(override_doctype_class={"Address": ["b6_nowhere.X"]}),'
	 ' go(extend_doctype_class={"Contact": ["b6_nowhere.X"]}), go(extend_doctype_class={"Contact": ["qa_m5.b6_classes.Missing"]}), go(extend_doctype_class={"Contact": []}), go(override_doctype_class={}, extend_doctype_class=[])]', "run"),
	("b6b1 classes of an older controller",
	 'import warnings\no = frappe.new_doc("Contact")\nwith warnings.catch_warnings(record=True) as seen:\n'
	 '    warnings.simplefilter("always"); r = super(frappe.model.document.Document, o).__init__({"doctype": "Contact", "first_name": "b6 O", "email_ids": [{"email_id": "b6.o@example.com", "is_primary": 1}]})\n'
	 '[r, o.doctype, o.first_name, [[type(e).__name__, e.email_id, e.parentfield] for e in o.email_ids], [[w.category.__name__, str(w.message)] for w in seen], o.insert().name, brief()]', "run"),
	("b6b1 classes made by hand",
	 _CLASSES + _T + 'c = Custom({"doctype": "Contact", "first_name": "b6 H", "links": to(ACME)}).insert()\na = Mine({"doctype": "Address", "address_title": "b6 H", "address_type": "Shop", "address_line1": "1", "city": "P", "country": "India", "links": to(ACME)}).insert()\n[c.name, a.name, calls, brief(), brief("Address")]', "run"),
]

# ---- 10. the File of an Attach field ------------------------------------------------------------------
_FILES = ('files = lambda: sql5e("select file_url, file_name, attached_to_doctype, attached_to_name, attached_to_field, is_private, folder, owner from tabFile where file_url like \'%%b6%%\' order by file_url, attached_to_name")\n'
	'errors = lambda: [sql5e("select method, reference_doctype, reference_name from `tabError Log` where reference_name like \'b6%%\' order by creation"), frappe.db.sql("delete from `tabError Log` where reference_name like \'b6%%\'")][0]\n')
ATTACH = [
	("b6b1 attach a contact's picture",
	 _FILES + 'c = contact("b6 A")\n'
	 'def pic(url, who=None):\n'
	 '    def go(): d = frappe.get_doc("Contact", c.name); d.image = url; d.save(); return d.image\n'
	 '    return [told(go), files(), errors()]\n'
	 'ins("File", "b6-free", file_url="/files/b6-free.png", file_name="b6-free.png", is_private=0); ins("File", "b6-priv", file_url="/private/files/b6-priv.png", file_name="b6-priv.png", is_private=0)\n'
	 'ins("File", "b6-other", file_url="/files/b6-other.png", file_name="b6-other.png", owner=CLERK); ins("File", "b6-has", file_url="/files/b6-has.png", file_name="b6-has.png", attached_to_doctype="Contact", attached_to_name=c.name, attached_to_field="image")\n'
	 '[pic("/files/b6-free.png"), pic("/files/b6-free.png"), pic("/private/files/b6-priv.png"), pic("/files/b6-has.png"), pic("https://example.com/b6.png"), pic("/files/b6-missing.png"), pic("data:x"), pic("/assets/b6.png"), pic(None), pic("")]', "run"),
	("b6b1 attach on insert",
	 _FILES + 'ins("File", "b6-free", file_url="/files/b6-free.png", file_name="b6-free.png", is_private=0)\n'
	 '[named(lambda: contact("b6 A", image="/files/b6-free.png")), named(lambda: contact("b6 B", image="/files/b6-free.png")), files(), errors()]', "run"),
	("b6b1 attach called by an app",
	 _FILES + 'from frappe.core.doctype.file.utils import attach_files_to_document\n'
	 'c = contact("b6 A"); u = user_with()\n'
	 'def go(d, **kw): d.update(kw); return [told(lambda: attach_files_to_document(d, None)), files(), errors()]\n'
	 '[go(c, image="https://example.com/b6-1.png"), go(c, image="https://example.com/b6-1.png"), go(c, image="/files/b6-missing.png"), go(u, user_image="https://example.com/b6-2.png"), go(address("b6 A"), county="/files/x"), go(frappe.new_doc("Contact"), image="https://example.com/b6-3.png")]', "run"),
]

_GROUPS = (CONTACT, APPS, RIGHTS, USERS, ADDRESS, DISPLAY, BOTH, HANDLERS, CLASSES, ATTACH)
CASES, _LIFE = [], set()
for _label, _code, _mode in (c for g in _GROUPS for c in g):
	SETUP[_label] = "\n".join(("cold6()", "metas5c()"))
	CASES.append((_label, _code, _mode))
	if _label not in ALL_STATEMENTS:
		_LIFE.add(_label)
	if _label == "b6b1 display text":
		# It reads a User through the sandbox: the metadata RFrappe reads for a document's child rows
		# and the System Settings are not what the case compares.
		SETUP[_label] += "\nfrappe.get_doc('User', 'Administrator'); frappe.get_system_settings('language')"
	if _label in COLD_WARM:
		CASES.append((f"{_label} [warm]", _code, _mode))
		(ALL_STATEMENTS if _label in ALL_STATEMENTS else _LIFE).add(f"{_label} [warm]")
assert len({c[0] for c in CASES}) == len(CASES), "duplicate label"

BEFORE_CASE = _5e.BEFORE_CASE + "; frappe.in_test = False"
LIFECYCLE = _LIFE
