"""Batch 6b1 across implementations: stock and RFrappe workers on one site and one Redis, run by
`tools/form-cross --cases contacts6b1_cross_cases`, whose docstring explains the steps.

Contacts and Addresses one side saves and the other reads, shows, changes and deletes; the documents
stock keeps in Redis; a pickled document of an extended class; a User saved by one side whose Contact
the other side's worker makes; a Role Profile one side changes and whose users the other side's worker saves; the lock on the documents a Contact is the primary one of. The values are
stock's: with `--rfrappe-python` naming stock's Python too, the same cases pass."""

CROSS_PRE = '''
import pickle, redis, sys, types
from frappe.contacts.address_and_contact import delete_contact_and_address, load_address_and_contact
from frappe.contacts.doctype.address.address import get_address_display, get_address_display_list, get_default_address
from frappe.contacts.doctype.contact.contact import get_default_contact
CLERK = "m5-clerk@example.com"
ACME, BARE = ("M5 Tree", "x6-acme"), ("M5 Plain Doc", "x6-plain")
raw = redis.Redis.from_url(frappe.conf.redis_cache)
def key(k): return f"{frappe.conf.db_name}|{k}"
def party(p, title=None):
    names, values = ["name", "creation", "modified", "owner", "modified_by"], [p[1], "2026-01-01", "2026-01-01", "Administrator", "Administrator"]
    if title is not None: names.append("title"); values.append(title)
    frappe.db.sql(f"insert into `tab{p[0]}` (`{'`,`'.join(names)}`) values ({','.join(['%s'] * len(names))})", values)
def parties(): party(ACME, "Acme"); party(BARE)
def to(*links): return [{"link_doctype": a, "link_name": b} for a, b in links]
def contact(first, *links, mail=(), phones=(), **kw):
    return frappe.get_doc({"doctype": "Contact", "first_name": first, "links": to(*links), "email_ids": [{"email_id": m, "is_primary": int(i == 0)} for i, m in enumerate(mail)],
        "phone_nos": [{"phone": n, "is_primary_phone": p, "is_primary_mobile_no": m} for n, p, m in phones], **kw}).insert()
def address(title, *links, **kw):
    return frappe.get_doc({"doctype": "Address", "address_title": title, "address_type": "Billing", "address_line1": "1 St", "city": "Pune", "country": "India", "links": to(*links), **kw}).insert()
def template(text="{{ address_line1 }}, {{ city }}"):
    return frappe.get_doc({"doctype": "Address Template", "country": "India", "is_default": 1, "template": text})
def template_row(text="{{ address_line1 }}, {{ city }}"):
    frappe.db.sql("insert into `tabAddress Template` (name, creation, modified, owner, modified_by, country, is_default, template) values ('India', '2026-01-01', '2026-01-01', 'Administrator', 'Administrator', 'India', 1, %s)", (text,))
def row(dt, name):
    d = frappe.get_doc(dt, name).as_dict(no_default_fields=True)
    return {k: ([{a: b for a, b in c.items() if a not in ("name", "creation", "modified", "parent") and b is not None} for c in v] if isinstance(v, list) else v) for k, v in sorted(d.items()) if k not in ("creation", "modified") and v}
def cached(dt, name): return bool(raw.exists(key(f"document_cache::{dt}::{name}")))
USER = (("User", "name"), ("Has Role", "parent"), ("DefaultValue", "parent"), ("Notification Settings", "name"), ("Contact Email", "email_id"), ("User Role Profile", "parent"), ("User Email", "parent"),
    ("User Social Login", "parent"), ("DocShare", "share_name"))
THREE = (CLERK, "m5-web@example.com", "m5-clerk2@example.com")
def keep_user(*users):
    "The rows of these users as they are, for CLEAN to put back."
    raw.set("rfrappe-6b1-cross", pickle.dumps({u: [[dict(r) for r in frappe.db.sql(f"select * from `tab{t}` where `{f}`=%s", (u,), as_dict=True)] for t, f in USER] for u in users}))
def roles(): return [sorted(r[0] for r in frappe.db.sql("select role from `tabHas Role` where parent=%s and parenttype='User'", (u,))) for u in THREE]
def profile(*roles):
    d = frappe.get_doc("Role Profile", "x6 Prof"); d.set("roles", [{"role": r} for r in roles]); d.save(); frappe.db.commit(); return roles
def asked(): return [r[0] for r in frappe.db.sql("select defvalue from tabDefaultValue where parent='__default' and defkey='email_user_password'")]
def worker(method):
    "This side's worker does the queued jobs of this method; how many, for whom and through which function."
    from frappe.utils.background_jobs import execute_job
    from rq.job import Job
    site, c = frappe.local.site, redis.Redis.from_url(frappe.conf.redis_queue)
    queues = [f"rq:queue:{frappe.conf.bench_id}:{q}" for q in ("default", "short", "long")]
    found = [(q, Job.fetch(j.decode(), connection=c)) for q in queues for j in c.lrange(q, 0, -1)]
    found = [(q, j) for q, j in found if method in str(j.kwargs.get("method")) or method in str(j.kwargs.get("job_name"))]
    seen = [[j.kwargs.get("user"), str(j.func_name)] for q, j in found]
    for q, j in found:
        c.lrem(q, 0, j.id); execute_job(*j.args, **j.kwargs); j.delete(); frappe.init(site); frappe.connect()
    return seen
class Second(frappe.model.document.Document):
    def second(self): return f"second {self.first_name}"
'''

CLEAN = '''
kept = raw.get("rfrappe-6b1-cross")
if kept:
    kept = pickle.loads(kept)
    for u, tables in kept.items():
        for (t, f), rows in zip(USER, tables):
            frappe.db.sql(f"delete from `tab{t}` where `{f}`=%s", (u,))
            for r in rows:
                frappe.db.sql(f"insert into `tab{t}` (`{'`,`'.join(r)}`) values ({','.join(['%s'] * len(r))})", list(r.values()))
    raw.delete("rfrappe-6b1-cross")
if frappe.db.exists("Role Profile", "x6 Prof"):
    frappe.get_doc("Role Profile", "x6 Prof").unlock()
    frappe.db.sql("delete from `tabRole Profile` where name='x6 Prof'"); frappe.db.sql("delete from `tabHas Role` where parent='x6 Prof' and parenttype='Role Profile'"); raw.delete(key("document_cache::Role Profile::x6 Prof"))
    frappe.db.sql("delete from `tabEmail Account` where name='x6 Mail'"); frappe.db.sql("delete from tabDefaultValue where parent='__default' and defkey='email_user_password'")
for t in ("Contact", "Address"):
    names = [r[0] for r in frappe.db.sql(f"select name from `tab{t}` where name like 'x6%%'" + (" or user=%s" if t == "Contact" else ""), (CLERK,) if t == "Contact" else ())]
    for n in names:
        frappe.db.sql(f"delete from `tab{t}` where name=%s", (n,)); raw.delete(key(f"document_cache::{t}::{n}"))
        for c in ("Dynamic Link", "Contact Email", "Contact Phone"):
            frappe.db.sql(f"delete from `tab{c}` where parent=%s and parenttype=%s", (n, t))
frappe.db.sql("delete from `tabAddress Template` where name='India'"); raw.delete(key("document_cache::Address Template::India"))
frappe.db.sql("delete from `tabM5 Tree` where name like 'x6%%'"); frappe.db.sql("delete from `tabM5 Plain Doc` where name like 'x6%%'")
frappe.db.commit(); frappe.clear_cache(); [frappe.clear_cache(user=u) for u in kept or (CLERK,)]
'''
# A case has to leave these tables as they were.
STATE = '''
out(v={t: str(frappe.db.sql(f"checksum table `tab{t}`")[0][1]) for t in ("Contact", "Contact Email", "Contact Phone", "Dynamic Link", "Address", "Address Template", "M5 Tree", "M5 Plain Doc",
    "User", "Has Role", "DefaultValue", "Notification Settings", "Role Profile", "User Role Profile", "User Email", "Email Account", "User Social Login", "DocShare", "Error Log", "Version", "Permission Log", "Deleted Document", "Comment", "File")})
'''
_TURN = {"s": "r", "r": "s", "S": "R", "R": "S"}


def both(label, steps, values):
	"""The case with stock first and with RFrappe first."""
	return [(f"{label}, stock first", steps, values),
		(f"{label}, RFrappe first", [(_TURN[w], *rest) for w, *rest in steps], values)]


ADA = {"company_name": "Co", "email_id": "x6.a@example.com", "first_name": "x6 Ada", "full_name": "x6 Ada L", "last_name": "L", "mobile_no": "2", "phone": "1", "status": "Passive",
	"email_ids": [{"email_id": "x6.a@example.com", "is_primary": 1, "parentfield": "email_ids", "parenttype": "Contact"}],
	"links": [{"link_doctype": "M5 Tree", "link_name": "x6-acme", "link_title": "Acme", "parentfield": "links", "parenttype": "Contact"}],
	"phone_nos": [{"is_primary_mobile_no": m, "is_primary_phone": p, "parentfield": "phone_nos", "parenttype": "Contact", "phone": n} for n, p, m in (("1", 1, 0), ("2", 0, 1))]}
_N = '"x6 A-Billing"'
_DONE = ["Administrator", "frappe.utils.background_jobs.execute_job"]

CROSS = [
	*both("b6b1 X1 a contact read, changed and deleted by the other", [
		("s", 'parties(); n = contact("x6 Ada", ACME, mail=("x6.a@example.com",), phones=(("1", 1, 0), ("2", 0, 1)), last_name="L", company_name="Co").name; frappe.db.commit(); out(v=n)'),
		("r", 'out(v=row("Contact", "x6 Ada L-x6-acme"))'),
		("r", 'd = frappe.get_doc("Contact", "x6 Ada L-x6-acme"); d.add_email("x6.b@example.com", autosave=True); d.append("links", to(BARE)[0]); d.last_name = "M"; d.save(); frappe.db.commit(); out(v=1)'),
		("s", 'd = frappe.get_doc("Contact", "x6 Ada L-x6-acme"); out(v=[d.full_name, [e.email_id for e in d.email_ids], [[l.link_name, l.link_title] for l in d.links], get_default_contact(*BARE)])'),
		("s", 'r = [[delete_contact_and_address(*p), frappe.db.commit(), frappe.db.exists("Contact", "x6 Ada L-x6-acme"), frappe.db.count("Contact Email", {"parent": "x6 Ada L-x6-acme"})] for p in (BARE, ACME)]; out(v=r)'),
		("r", 'out(v=[frappe.db.exists("Contact", "x6 Ada L-x6-acme"), get_default_contact(*ACME)])')],
		["x6 Ada L-x6-acme", ADA, 1, ["x6 Ada M", ["x6.a@example.com", "x6.b@example.com"], [["x6-acme", "Acme"], ["x6-plain", "x6-plain"]], "x6 Ada L-x6-acme"], [[None, None, "x6 Ada L-x6-acme", 2], [None, None, None, 0]], [None, None]]),
	*both("b6b1 X2 an address both keep in their processes", [
		("S", 'parties(); template_row(); address("x6 A", ACME); frappe.db.commit(); out(v=1)'),
		("S", f'out(v=[get_address_display({_N}), frappe.get_cached_doc("Address", {_N}).city])'),
		("R", f'out(v=[get_address_display({_N}), frappe.get_cached_doc("Address", {_N}).city])'),
		("R", f'd = frappe.get_doc("Address", {_N}); d.city = "Goa"; d.save(); frappe.db.commit(); out(v=[get_address_display({_N}), frappe.get_cached_doc("Address", {_N}).city])'),
		("S", f'out(v=[get_address_display({_N}), frappe.get_cached_doc("Address", {_N}).city])'),
		("S", f'd = frappe.get_doc("Address", {_N}); d.city = "Agra"; d.save(); frappe.db.commit(); out(v=get_address_display({_N}))'),
		("R", f'out(v=[get_address_display({_N}), frappe.get_cached_doc("Address", {_N}).city])')],
		[1, ["1 St, Pune", "Pune"], ["1 St, Pune", "Pune"], ["1 St, Goa", "Goa"], ["1 St, Goa", "Goa"], "1 St, Agra", ["1 St, Agra", "Agra"]]),
	*both("b6b1 X3 an address the other deletes", [
		("S", f'parties(); template_row(); address("x6 A", ACME, is_primary_address=1); frappe.db.commit(); out(v=[get_address_display({_N}), frappe.get_cached_doc("Address", {_N}).name])'),
		("R", f'out(v=[get_default_address(*ACME), frappe.delete_doc("Address", {_N}), frappe.db.commit()])'),
		("S", f'''
try:
    out(v=frappe.get_cached_doc("Address", {_N}).name)
except frappe.DoesNotExistError as e:
    out(v=[type(e).__name__, str(e), get_default_address(*ACME)])
''')],
		[["1 St, Pune", "x6 A-Billing"], ["x6 A-Billing", None, None], ["DoesNotExistError", "Address x6 A-Billing not found", None]]),
	*both("b6b1 X4 the primary address and contact moved by the other", [
		("s", 'parties(); template_row(); address("x6 A", ACME, is_primary_address=1); contact("x6 C", ACME, is_primary_contact=1); frappe.db.commit(); out(v=[get_default_address(*ACME), get_default_contact(*ACME)])'),
		("r", 'address("x6 B", ACME, is_primary_address=1, is_shipping_address=1); contact("x6 D", ACME, is_primary_contact=1); frappe.db.commit(); out(v=[get_default_address(*ACME), get_default_contact(*ACME)])'),
		("s", 'd = frappe.get_doc(*ACME); load_address_and_contact(d); o = d.get("__onload"); out(v=[[[a.name, a.is_primary_address, a.is_shipping_address] for a in o.addr_list], sorted([c.name, c.is_primary_contact] for c in o.contact_list), get_default_address(*ACME, "is_shipping_address")])'),
		("r", 'd = frappe.get_doc(*ACME); load_address_and_contact(d); o = d.get("__onload"); out(v=[[[a.name, a.is_primary_address, a.is_shipping_address] for a in o.addr_list], sorted([c.name, c.is_primary_contact] for c in o.contact_list), get_default_address(*ACME, "is_shipping_address")])')],
		[["x6 A-Billing", "x6 C-x6-acme"], ["x6 B-Billing", "x6 D-x6-acme"]] + [[[["x6 B-Billing", 1, 1], ["x6 A-Billing", 0, 0]], [["x6 C-x6-acme", 0], ["x6 D-x6-acme", 1]], "x6 B-Billing"]] * 2),
	*both("b6b1 X5 a document of an extended class, pickled by the other", [
		("S", '''
parties(); contact("x6 P", ACME, mail=("x6.p@example.com",)); frappe.db.commit()
sys.modules["qa_m5.x6_classes"] = m = types.ModuleType("qa_m5.x6_classes"); Second.__module__ = "qa_m5.x6_classes"; m.Second = Second
real = frappe.get_hooks
frappe.get_hooks = lambda hook=None, *a, **k: {"Contact": ["qa_m5.x6_classes.Second"]} if hook == "extend_doctype_class" else real(hook, *a, **k)
[of.get(frappe.local.site, {}).pop("Contact", None) for of in (frappe.controllers, frappe.lazy_controllers)]
d = frappe.get_doc("Contact", "x6 P-x6-acme")
raw.set("rfrappe-6b1-pickle", pickle.dumps(d))
out(v=[type(d).__name__, [b.__name__ for b in type(d).__bases__], d.second()])
'''),
		("R", '''
sys.modules["qa_m5.x6_classes"] = m = types.ModuleType("qa_m5.x6_classes"); Second.__module__ = "qa_m5.x6_classes"; m.Second = Second
d = pickle.loads(raw.get("rfrappe-6b1-pickle")); raw.delete("rfrappe-6b1-pickle")
out(v=[type(d).__name__, [b.__name__ for b in type(d).__bases__], d.second(), d.full_name, [e.email_id for e in d.email_ids], d.has_link(*ACME)])
''')],
		[["ExtendedContact", ["Second", "Contact"], "second x6 P"], ["ExtendedContact", ["Second", "Contact"], "second x6 P", "x6 P", ["x6.p@example.com"], True]]),
	*both("b6b1 X6 the contact of a user the other saved, made by this side's worker", [
		("s", 'keep_user(CLERK); d = frappe.get_doc("User", CLERK); d.phone, d.mobile_no = "+91 6", "+91 7"; d.save(); frappe.db.commit(); out(v=[d.full_name, frappe.db.exists("Contact", {"user": CLERK})])'),
		("r", 'out(v=worker("create_contact"))'),
		("s", 'n = frappe.db.get_value("Contact", {"user": CLERK}); d = row("Contact", n); out(v=[{k: v for k, v in d.items() if not isinstance(v, list) and k != "name"}, [e["email_id"] for e in d["email_ids"]], [[p["phone"], p["is_primary_phone"], p["is_primary_mobile_no"]] for p in d["phone_nos"]]])')],
		[["M5 Clerk", None], [_DONE],
			[{"email_id": "m5-clerk@example.com", "first_name": "M5 Clerk", "full_name": "M5 Clerk", "mobile_no": "+91 7", "phone": "+91 6", "status": "Passive", "user": "m5-clerk@example.com"},
				["m5-clerk@example.com"], [["+91 6", 1, 0], ["+91 7", 0, 1]]]]),
	*both("b6b1 X7 the lock on the documents of a primary contact", [
		("S", 'parties(); frappe.db.commit(); contact("x6 A", ACME, is_primary_contact=1); out(v=1)', "hold"),
		("R", '''
frappe.db.sql("set innodb_lock_wait_timeout=1")
r = []
for primary in (0, 1):
    try:
        r.append(contact(f"x6 B{primary}", ACME, is_primary_contact=primary).name)
    except Exception as e:
        r.append(type(e).__name__)
    frappe.db.rollback()
frappe.db.sql("set innodb_lock_wait_timeout=default")
out(v=r)
'''),
		("S", 'frappe.db.commit(); out(v=get_default_contact(*ACME))'),
		("R", 'contact("x6 B", ACME, is_primary_contact=1); frappe.db.commit(); out(v=get_default_contact(*ACME))')],
		[1, ["x6 B0-x6-acme", "QueryTimeoutError"], "x6 A-x6-acme", "x6 B-x6-acme"]),
	*both("b6b1 X8 the list of addresses with a template the other changed", [
		("S", 'parties(); template_row(); address("x6 A", ACME); frappe.db.commit(); out(v=[a["display"] for a in get_address_display_list(*ACME)])'),
		("R", 'out(v=[a["display"] for a in get_address_display_list(*ACME)])'),
		("S", 'frappe.db.set_value("Address Template", "India", "template", "at {{ city }}"); frappe.db.commit(); out(v=[a["display"] for a in get_address_display_list(*ACME)])'),
		("R", f'out(v=[[a["display"] for a in get_address_display_list(*ACME)], get_address_display({_N})])')],
		[["1 St, Pune"], ["1 St, Pune"], ["at Pune"], [["at Pune"], "at Pune"]]),
	*both("b6b1 X9 the users of a Role Profile the other changed, one with an email account, saved by this side's worker", [
		("s", '''
keep_user(*THREE)
frappe.db.sql("insert into `tabEmail Account` (name, creation, modified, owner, modified_by, email_id, email_account_name, awaiting_password) values ('x6 Mail', '2026-01-01', '2026-01-01', 'Administrator', 'Administrator', 'x6.mail@example.com', 'x6 Mail', 1)")
frappe.db.sql("insert into `tabUser Email` (name, creation, modified, owner, modified_by, parent, parenttype, parentfield, idx, email_account, email_id, awaiting_password) values ('x6 m', '2026-01-01', '2026-01-01', 'Administrator', 'Administrator', %s, 'User', 'user_emails', 1, 'x6 Mail', 'x6.mail@example.com', 1)", (THREE[1],))
frappe.get_doc({"doctype": "Role Profile", "role_profile": "x6 Prof", "roles": [{"role": r} for r in ("Sales User", "Purchase User")]}).insert(); frappe.db.commit()
out(v=1)
'''),
		("r", 'out(v=worker("execute_action"))'),
		("s", '''
for u in THREE:
    d = frappe.get_doc("User", u); d.append("role_profiles", {"role_profile": "x6 Prof"}); d.save()
frappe.db.commit(); out(v=roles())
'''),
		("s", 'out(v=[profile("Purchase User"), roles()])'),
		("r", 'out(v=[worker("execute_action"), roles(), asked()])'),
		("s", 'out(v=[roles(), ["Sales User" in frappe.get_roles(u) for u in THREE], frappe.get_doc("Role Profile", "x6 Prof").is_locked])'),
		("r", 'out(v=[profile("Report Manager"), roles()])'),
		("s", 'out(v=[worker("execute_action"), roles(), asked()])'),
		("r", 'out(v=[roles(), ["Purchase User" in frappe.get_roles(u) for u in THREE], frappe.get_doc("Role Profile", "x6 Prof").is_locked])')],
		[1, [_DONE], [["Purchase User", "Sales User"]] * 3, [["Purchase User"], [["Purchase User", "Sales User"]] * 3], [[_DONE], [["Purchase User"]] * 3, ["m5-web@example.com"]], [[["Purchase User"]] * 3, [False] * 3, False],
			[["Report Manager"], [["Purchase User"]] * 3], [[_DONE], [["Report Manager"]] * 3, ["m5-web@example.com"]], [[["Report Manager"]] * 3, [False] * 3, False]]),
]
