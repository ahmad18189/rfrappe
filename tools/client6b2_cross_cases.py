"""Batch 6b2 across implementations: stock and RFrappe workers on one site and one Redis, run by
`tools/form-cross --cases client6b2_cross_cases`, whose docstring explains the steps.

What one side writes through a client's call (`frappe.client.save`, `run_doc_method`, `Document.discard`), the other
side's next call has to see, also where it keeps a copy: a Single, a document read before, the apps that have done
their setup. Every case runs in both directions; the expected values are stock's: with `--rfrappe-python` naming
stock's Python too, the same cases pass."""

CROSS_PRE = '''
import json, time
import frappe.client, frappe.handler
import frappe.core.doctype.installed_applications.installed_applications as ia
PD, ORD, ST, IA = "M5 Perm Doc", "M5 Order", "M5 Settings", "Installed Applications"
def sent(dt, name=None, **over):
    return json.dumps(json.loads(frappe.as_json(frappe.get_doc(dt, name or dt).as_dict())) | over)
def run(method, **kw):
    frappe.local.request = frappe._dict(method="POST")
    frappe.local.form_dict = frappe._dict(); frappe.local.response = frappe._dict(docs=[])
    frappe.handler.run_doc_method(method, **kw)
    return frappe.response.get("message")
def error(fn):
    try:
        fn()
    except Exception as e:
        frappe.db.rollback()
        return type(e).__name__
def title(): return [frappe.client.get_value(ST, "title")["title"], frappe.client.get_single_value(ST, "title"), frappe.get_cached_doc(ST).title]
def order(name="b62-x"):
    d = frappe.get_cached_doc(ORD, name)
    return [d.docstatus, d.amount, frappe.client.get_value(ORD, "docstatus", name)["docstatus"], frappe.get_cached_value(ORD, name, "amount")]
def new_order():
    frappe.get_doc({"doctype": ORD, "title": "b62-x", "amount": 1, "name": "b62-x", "items": [{"item": "a", "qty": 1}]}).insert(set_name="b62-x")
    frappe.db.commit()
def apps(): return [ia.get_setup_wizard_completed_apps(), ia.get_setup_wizard_not_required_apps()]
def change_apps(wizard, complete):
    frappe.db.sql("update `tabInstalled Application` set has_setup_wizard=%s, is_setup_complete=%s where app_name='qa_m5'", (wizard, complete))
    frappe.clear_document_cache(IA, IA); frappe.db.commit(); time.sleep(0.3)
'''

CLEAN = '''
frappe.db.sql("update tabSingles set value=null where doctype='M5 Settings' and field='title'")
for t, f in (("M5 Order", "name"), ("M5 Order Item", "parent"), ("Version", "docname"), ("Comment", "reference_name")):
    frappe.db.sql(f"delete from `tab{t}` where `{f}` like 'b62-%%'")
frappe.db.sql("update `tabInstalled Application` set has_setup_wizard=0, is_setup_complete=0 where app_name='qa_m5'")
frappe.clear_document_cache(IA, IA); frappe.clear_document_cache(ST, ST)
frappe.db.commit(); frappe.clear_cache()
'''


def both(label, steps, expected):
	"""The case, and with the two implementations changed over."""
	other = str.maketrans("SsRr", "RrSs")
	return [(label, steps, expected),
		(f"{label}, the other way round", [(w.translate(other), *rest) for w, *rest in steps], expected)]


CROSS = [
 *both("b62 X1 a Single saved by the client", [
  ("S", 'frappe.client.save(sent(ST, title="b62 none")); frappe.db.commit(); out(v=title())'),
  ("R", 'out(v=title())'),
  ("R", 'frappe.client.save(sent(ST, title="b62 one")); frappe.db.commit(); out(v=title())'),
  ("S", 'out(v=title())'),
  ("S", 'frappe.client.save(sent(ST, title="b62 two")); frappe.db.commit(); out(v=title())'),
  ("R", 'out(v=title())')],
  [["b62 none"] * 3, ["b62 none"] * 3, ["b62 one"] * 3, ["b62 one"] * 3, ["b62 two"] * 3, ["b62 two"] * 3]),
 *both("b62 X2 a document the other has read is saved and discarded", [
  ("S", 'new_order(); out(v=order())'),
  ("R", 'out(v=order())'),
  ("R", 'frappe.client.save(sent(ORD, "b62-x", amount=2)); frappe.db.commit(); out(v=order())'),
  ("S", 'out(v=order())'),
  ("S", 'run("discard", dt=ORD, dn="b62-x"); frappe.db.commit(); out(v=order())'),
  ("R", 'out(v=[order(), error(lambda: run("discard", dt=ORD, dn="b62-x"))])')],
  [[0, 1, 0, 1], [0, 1, 0, 1], [0, 2, 0, 2], [0, 2, 0, 2], [2, 2, 2, 2], [[2, 2, 2, 2], "ValidationError"]]),
 *both("b62 X3 the client's copy is old after the other's save", [
  ("s", 'new_order(); out(v=1)'),
  ("S", 'copy = sent(ORD, "b62-x"); open("/tmp/b62-copy.json", "w").write(copy); out(v=json.loads(copy)["amount"])'),
  ("R", 'copy = open("/tmp/b62-copy.json").read(); run("add_comment", docs=copy, args={"text": "b62"}); frappe.client.save(json.loads(copy) | {"amount": 3}); frappe.db.commit(); out(v=order())'),
  ("S", 'copy = open("/tmp/b62-copy.json").read(); out(v=[error(lambda: run("add_comment", docs=copy, args={"text": "b62"})), error(lambda: frappe.client.save(copy)), order()])'),
  ("r", 'import os; os.remove("/tmp/b62-copy.json"); out(v=order())')],
  [1, 1, [0, 3, 0, 3], ["TimestampMismatchError", "TimestampMismatchError", [0, 3, 0, 3]], [0, 3, 0, 3]]),
 *both("b62 X4 the apps that have done their setup", [
  ("S", 'out(v=apps())'),
  ("R", 'out(v=apps())'),
  ("R", 'change_apps(1, 1); out(v=apps())'),
  ("S", 'out(v=apps())'),
  ("S", 'change_apps(1, 0); out(v=apps())'),
  ("R", 'out(v=apps())')],
  [[[], ["qa_m5"]]] * 2 + [[["qa_m5"], []]] * 2 + [[[], []]] * 2),
]
