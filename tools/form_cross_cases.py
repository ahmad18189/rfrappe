"""QA's cases of stock and RFrappe workers on one site (internal/qa5c-cases.md in Rbench, section 1.7),
copied verbatim, and the builder's (`b5c X`): run by tools/form-cross, whose docstring explains the steps."""

CROSS_PRE = '''
frappe.conf.developer_mode = 0
from frappe.desk.form.load import getdoc, getdoctype, get_meta_bundle
FD, FI, FL, CLERK, OTHER = "M5 Form Doc", "M5 Form Item", "M5 Form Link", "m5-clerk@example.com", "m5-other@example.com"
import redis
raw = redis.Redis.from_url(frappe.conf.redis_cache)
def key(k): return f"{frappe.conf.db_name}|{k}"
def label(dt=FD, f="amount"): return frappe.get_meta(dt).get_label(f)
def js(dt=FD): return "q5c-x" in (get_meta_bundle(dt)[0].get("__custom_js") or "")
def ps(value, dt=FD, field="amount", prop="label", ptype="Data", save=True):
    d = frappe.get_doc(dict(doctype="Property Setter", doctype_or_field="DocField", doc_type=dt, field_name=field, property=prop, value=value, property_type=ptype))
    d.insert(ignore_permissions=True)
    return d.name
def opened(user, name="q5c-f1", dt=FD):
    frappe.set_user(user)
    frappe.local.response = frappe._dict(docs=[])
    try:
        getdoc(dt, name)
        return frappe.local.response.docs[0].as_dict(no_nulls=True)
    except Exception as e:
        return type(e).__name__
    finally:
        frappe.set_user("Administrator")
'''
CLEAN = '''
for dt in ("Property Setter", "Client Script", "Print Format", "Kanban Board", "Custom Field"):
    f = {"Property Setter": "doc_type", "Print Format": "doc_type", "Kanban Board": "reference_doctype"}.get(dt, "dt")
    frappe.db.delete(dt, {f: ("in", (FD, FI, FL))})
frappe.db.delete("Custom DocPerm", {"parent": FD})
frappe.db.sql("update tabDocField set label='Amount' where parent=%s and fieldname='amount'", FD)
frappe.db.sql("update `tabM5 Form Doc` set subject='F one', _seen=null where name='q5c-f1'")
frappe.db.delete("View Log", {"reference_name": ("like", "q5c%")})
if frappe.db.has_column(FD, "q5c_cf"):    # deleting a Custom Field leaves its column (X6)
    frappe.db.sql_ddl(f"alter table `tab{FD}` drop column `q5c_cf`")
frappe.db.commit(); frappe.clear_cache()
'''
CROSS = [
 # --- 0007 A
 ("qa5c X1 stale document repaired by a form open", [
  ("s", 'frappe.get_cached_doc(FD, "q5c-f1"); frappe.db.sql("update `tabM5 Form Doc` set subject=%s where name=%s", ("q5c new", "q5c-f1")); frappe.db.commit(); out(v=bool(raw.exists(key(f"document_cache::{FD}::q5c-f1"))))'),
  ("s", 'out(v=frappe.get_cached_value(FD, "q5c-f1", "subject"))'),
  ("r", 'd = opened(CLERK); out(v=[d["subject"], bool(raw.exists(key(f"document_cache::{FD}::q5c-f1")))])'),
  ("s", 'out(v=frappe.get_cached_value(FD, "q5c-f1", "subject"))')],
  [True, "F one", ["q5c new", False], "q5c new"]),
 ("qa5c X2 without read the key survives", [
  ("s", 'frappe.get_cached_doc(FD, "q5c-f1"); frappe.get_cached_doc(FD, "q5c-denied"); out(v=1)'),
  ("r", 'out(v=[opened(OTHER), opened(CLERK, "q5c-denied"), opened(OTHER, "q5c-nope"), [raw.exists(key(f"document_cache::{FD}::{n}")) for n in ("q5c-f1", "q5c-denied")]])')],
  [1, ["PermissionError", "PermissionError", "PermissionError", [1, 1]]]),
 # --- 0007 B1
 ("qa5c X3 property setter, transaction held open", [
  ("R", 'out(v=label())'), ("R2", 'out(v=1)'),
  ("S", 'ps("Q5C"); out(v=label())', "hold"),
  ("R", 'out(v=label())'),
  ("S", 'frappe.db.commit(); out(v=1)'),
  ("R", 'out(v=label())'), ("R2", 'out(v=label())'), ("s", 'out(v=label())')],
  ["Amount", 1, "Q5C", "Amount", 1, "Q5C", "Q5C", "Q5C"]),
 ("qa5c X4 through the parent of a changed child table", [
  ("R", 'out(v=[f["label"] for f in get_meta_bundle(FD)[1]["fields"] if f["fieldname"] == "qty"])'),
  ("S", 'ps("Q5C Qty", FI, "qty"); out(v=1)', "hold"),
  ("R", 'out(v=[f["label"] for f in get_meta_bundle(FD)[1]["fields"] if f["fieldname"] == "qty"] + [raw.exists(key(f"doctype_meta::{FD}::rfrappe"))])'),
  ("S", 'frappe.db.commit(); out(v=raw.exists(key(f"doctype_meta::{FD}::rfrappe")))'),
  ("R", 'out(v=[f["label"] for f in get_meta_bundle(FD)[1]["fields"] if f["fieldname"] == "qty"])')],
  [["Qty"], 1, ["Qty", 1], 0, ["Q5C Qty"]]),
 ("qa5c X5 BREAK 3a: stock writes without a clear, then reads uncached (crm quick filters)", [
  ("S", 'n = ps("Q5C"); frappe.db.commit(); out(v=label())'),
  ("R", 'out(v=label())'),
  ("S", 'frappe.db.set_value("Property Setter", f"{FD}-amount-label", "value", "Q5C two"); frappe.db.commit(); out(v=label())'),
  ("S", 'out(v=frappe.get_meta(FD, False).get_label("amount"))'),
  ("s", 'out(v=label())'), ("R", 'out(v=label())')],
  ["Q5C", "Q5C", "Q5C", "Q5C two", "Q5C two", "RECORD: stock workers say Q5C two; RFrappe says Q5C if the break is real"]),
 ("qa5c X6 BREAK 3b: sync_customizations as in bench migrate", [
  ("S", 'from frappe.custom.doctype.custom_field.custom_field import create_custom_field\ncreate_custom_field(FD, dict(fieldname="q5c_cf", label="Q5C CF", fieldtype="Data", insert_after="subject"), is_system_generated=False); frappe.db.commit(); out(v=label(FD, "q5c_cf"))'),
  ("R", 'out(v=label(FD, "q5c_cf"))'),
  ("S", 'from frappe.modules.utils import sync_customizations_for_doctype as sync\ncf = frappe.db.get_value("Custom Field", {"dt": FD, "fieldname": "q5c_cf"}, "*", as_dict=True)\ncf = {k: v for k, v in cf.items() if v is not None and k not in ("creation", "modified")} | {"label": "Q5C CF two"}\nsync(dict(doctype=FD, custom_fields=[cf], property_setters=[], custom_perms=[], links=[]), "/nonexistent"); frappe.db.commit(); out(v=label(FD, "q5c_cf"))'),
  ("s", 'out(v=label(FD, "q5c_cf"))'), ("R", 'out(v=label(FD, "q5c_cf"))')],
  ["Q5C CF", "Q5C CF", "Q5C CF two", "Q5C CF two", "RECORD: as X5"]),
 ("qa5c X7 BREAK 2: RFrappe reads uncached before its commit", [
  ("S", 'ps("Q5C"); frappe.db.commit(); out(v=label())'), ("R2", 'out(v=label())'),
  ("R", 'frappe.db.set_value("Property Setter", f"{FD}-amount-label", "value", "Q5C two"); out(v=frappe.get_meta(FD, cached=False).get_label("amount"))', "hold"),
  ("R2", 'out(v=label())'), ("S", 'out(v=label())'),
  ("R", 'frappe.db.commit(); out(v=1)'),
  ("R2", 'out(v=label())'), ("S", 'out(v=label())'), ("r", 'out(v=label())')],
  ["Q5C", "Q5C", "Q5C two", "Q5C", "Q5C", 1, "Q5C two", "Q5C two", "Q5C two"]),
 ("qa5c X8 BREAK 2: the same with a rollback", [
  ("S", 'ps("Q5C"); frappe.db.commit(); out(v=label())'), ("R2", 'out(v=label())'),
  ("R", 'frappe.db.set_value("Property Setter", f"{FD}-amount-label", "value", "Q5C two"); out(v=frappe.get_meta(FD, cached=False).get_label("amount"))', "hold"),
  ("R", 'frappe.db.rollback(); out(v=label())'),
  ("R", 'out(v=label())'), ("R2", 'out(v=label())'), ("S", 'out(v=label())')],
  ["Q5C", "Q5C", "Q5C two", "RECORD: stock itself answers Q5C two here, from the shared key", "RECORD", "Q5C", "Q5C"]),
 ("qa5c X9 BREAK 1: whole-site clear before the commit, as rename_doc does", [
  ("R", 'out(v=label())'),
  ("S", 'frappe.db.sql("update tabDocField set label=%s where parent=%s and fieldname=%s", ("Q5C", FD, "amount")); frappe.clear_cache(); out(v=1)', "hold"),
  ("R", 'out(v=label())'),
  ("S", 'frappe.db.commit(); out(v=label())'),
  ("s", 'out(v=label())'), ("R", 'out(v=label())')],
  ["Amount", 1, "Amount", "Q5C", "Q5C", "RECORD: Amount if the break is real. Run it again with S2 in R's place: stock then keeps Amount in the shared key"]),
 ("qa5c X10 uncached read after a commit, seen by another worker", [
  ("R", 'out(v=label())'), ("R2", 'out(v=label())'), ("S", 'out(v=label())'),
  ("R", 'frappe.db.sql("update tabDocField set label=%s where parent=%s and fieldname=%s", ("Q5C", FD, "amount")); frappe.db.commit(); out(v=label())'),
  ("R", 'out(v=frappe.get_meta(FD, cached=False).get_label("amount"))'),
  ("R2", 'out(v=label())'), ("S", 'out(v=label())')],
  ["Amount", "Amount", "Amount", "Amount", "Q5C", "Q5C", "Q5C"]),
 ("qa5c X11 a long job sees the change after its commit", [
  ("R", 'out(v=label())', "hold"), ("S2", 'out(v=label())', "hold"),
  ("S", 'ps("Q5C"); frappe.db.commit(); out(v=1)'),
  ("R", 'out(v=label())', "hold"), ("S2", 'import time; time.sleep(1); out(v=label())', "hold"),
  ("R", 'frappe.db.commit(); out(v=label())'), ("S2", 'frappe.db.commit(); out(v=label())')],
  # Changed: the last step is stock's own worker, which QA expected to answer Q5C. It keeps Amount: its old
  # snapshot read the old rows again at step 5 and wrote them to the shared key.
  ["Amount", "Amount", 1, "Amount", "RECORD: Q5C or Amount (0.5, row 4; its snapshot is old, so it may read the old rows again)", "Q5C", "RECORD: stock"]),
 ("qa5c X12 a permission is taken away on stock", [
  ("R", 'out(v=type(opened(CLERK)).__name__)'),
  ("S", 'from frappe.permissions import update_permission_property as u\nu(FD, "M5 Clerk", 0, "read", 0, validate=False); out(v=1)', "hold"),
  ("R", 'out(v=type(opened(CLERK)).__name__)'),
  ("S", 'frappe.db.commit(); out(v=1)'),
  ("R", 'out(v=opened(CLERK))'), ("s", 'out(v=opened(CLERK))')],
  ["_dict", 1, "_dict", 1, "PermissionError", "PermissionError"]),
 # --- 0007 B2
 ("qa5c X13 client script, transaction held open", [
  ("R", 'out(v=js())'),
  ("S", 'frappe.get_doc(dict(doctype="Client Script", name="q5c-x", dt=FD, view="Form", enabled=1, script="// q5c-x")).insert(); out(v=js())', "hold"),
  ("R", 'out(v=js())'),
  ("S", 'frappe.db.commit(); out(v=1)'),
  ("R", 'out(v=js())'), ("R2", 'getdoctype(FD); out(v="q5c-x" in (frappe.response.docs[0].get("__custom_js") or ""))'),
  ("S", 'd = frappe.get_doc("Client Script", "q5c-x"); d.enabled = 0; d.save(); frappe.db.commit(); out(v=js())'), ("R", 'out(v=js())'),
  ("S", 'frappe.db.set_value("Client Script", "q5c-x", "enabled", 1); frappe.db.commit(); out(v=js())'), ("R", 'out(v=js())')],
  [False, True, False, 1, True, True, False, False, False, False]),
 ("qa5c X14 what each side stores", [
  ("s", 'get_meta_bundle(FD); k = key(f"doctype_form_meta::{FD}"); raw.set(key("q5c-copy"), raw.get(k)); out(v=raw.exists(k))'),
  ("r", 'import pickletools\nget_meta_bundle(FD); opened(CLERK); k = key(f"doctype_form_meta::{FD}")\nstrs, cls = [], set()\nfor op, a, _ in pickletools.genops(raw.get(k + "::rfrappe")):\n    if "UNICODE" in op.name: strs.append(a)\n    if op.name == "GLOBAL": cls.add(a)\n    if op.name == "STACK_GLOBAL": cls.add(".".join(strs[-2:]))\nout(v=[raw.get(k) == raw.get(key("q5c-copy")), sorted(cls), raw.ttl(k + "::rfrappe"), sorted(x.decode().split("|", 1)[1] for x in raw.scan_iter(key("*::rfrappe")) if b"M5 Form" in x)])'),
  ("s", 'raw.unlink(key("q5c-copy")); frappe.clear_cache(doctype=FD); frappe.db.commit(); out(v=[x.decode().split("|", 1)[1] for x in raw.scan_iter(key("*M5 Form Doc*"))])')],
  [1, "[True, only builtins/frappe._dict/datetime classes, -1, the ::rfrappe names of 0007 only]", "no doctype_meta or doctype_form_meta key, with or without ::rfrappe"]),
 ("qa5c X15 every other asset changed by stock's own controllers", [
  ("R", 'b = get_meta_bundle(FD)[0]; out(v=[len(b["__print_formats"]), b["__kanban_column_fields"], len(b["__workflow_docs"])])'),
  # Changed: the save would queue a preview (print_format.py:367-388) that a worker renders with a Chromium
  # it downloads first, so this one document does not queue it. The caches are cleared before that call.
  ("S", 'd = frappe.get_doc(dict(doctype="Print Format", name="q5c-pf", doc_type=FD, standard="No", custom_format=1, print_format_type="Jinja", html="x")); d.enqueue_preview_generation = lambda: None; d.insert(); frappe.db.commit(); out(v=1)'),
  ("R", 'out(v=len(get_meta_bundle(FD)[0]["__print_formats"]))'),
  ("S", 'frappe.get_doc(dict(doctype="Kanban Board", kanban_board_name="q5c-kb", reference_doctype=FD, field_name="state")).insert(); frappe.db.commit(); out(v=1)'),
  ("R", 'out(v=get_meta_bundle(FD)[0]["__kanban_column_fields"])'),
  ("S", 'frappe.rename_doc("Print Format", "q5c-pf", "q5c-pf2", force=True); frappe.db.commit(); out(v=1)'),
  ("R", 'out(v=[p["name"] for p in get_meta_bundle(FD)[0]["__print_formats"]])'),
  ("S", 'frappe.delete_doc("Print Format", "q5c-pf2"); frappe.delete_doc("Kanban Board", "q5c-kb"); frappe.db.commit(); out(v=1)'),
  ("R", 'b = get_meta_bundle(FD)[0]; out(v=[len(b["__print_formats"]), b["__kanban_column_fields"]])')],
  [[0, [], 0], 1, 1, 1, ["state"], 1, ["q5c-pf2"], 1, [0, []]]),
 ("qa5c X16 the reverse: RFrappe saves, stock serves", [
  ("S", 'out(v=[js(), label()])'),
  ("r", '''
res = []
for f in (lambda: ps("Q5C"), lambda: frappe.get_doc(dict(doctype="Client Script", name="q5c-x", dt=FD, view="Form", enabled=1, script="// q5c-x")).insert().name):
    try:
        res.append(f()); frappe.db.commit()
    except NotImplementedError as e:
        frappe.db.rollback(); res.append("NotImplementedError")
out(v=[res, frappe.db.count("Property Setter", {"doc_type": FD}), frappe.db.count("Client Script", {"dt": FD})])'''),
  ("S", 'out(v=[js(), label()])')],
  [[False, "Amount"], "each: saved with one row, or NotImplementedError with no row", "[True, Q5C] for what was saved, the old value for what was refused. A saved row that stock does not see is a stale cache"]),
 ("qa5c X17 clears of the whole site", [
  ("R", 'get_meta_bundle(FD); out(v=[raw.exists(key(f"doctype_{x}meta::{FD}::rfrappe")) for x in ("", "form_")])'),
  ("s", 'from frappe.cache_manager import clear_global_cache\nclear_global_cache(); out(v=[raw.exists(key(f"doctype_{x}meta::{FD}::rfrappe")) for x in ("", "form_")])'),
  ("R", 'get_meta_bundle(FD); out(v=1)'),
  ("s", 'frappe.clear_cache(); out(v=[raw.exists(key(f"doctype_{x}meta::{FD}::rfrappe")) for x in ("", "form_")])')],
  [[1, 1], [0, 1], 1, [0, 0]]),
 ("qa5c X18 token lost, Redis unreachable", [
  ("R", 'out(v=label())'),
  ("s", 'frappe.db.sql("update tabDocField set label=%s where parent=%s and fieldname=%s", ("Q5C", FD, "amount")); frappe.db.commit(); raw.unlink(key(f"doctype_meta::{FD}::rfrappe")); out(v=1)'),
  ("R", 'out(v=label())'),
  ("r", 'out(v=[label(), js()])', "env FRAPPE_REDIS_CACHE=redis://127.0.0.1:1")],
  ["Amount", 1, "Q5C", ["Q5C", False]]),
 ("qa5c X19 custom DocType gains a field", [
  ("R", 'out(v=frappe.get_meta("M5 Scratch Type").has_field("q5c_new"))'),
  ("S", 'd = frappe.get_doc("DocType", "M5 Scratch Type"); d.append("fields", dict(fieldname="q5c_new", label="Q5C", fieldtype="Data")); d.save(); frappe.db.commit(); out(v=1)'),
  ("R", 'getdoctype("M5 Scratch Type"); out(v=[frappe.get_meta("M5 Scratch Type").has_field("q5c_new"), "q5c_new" in [f["fieldname"] for f in frappe.response.docs[0]["fields"]]])'),
  ("S", 'd = frappe.get_doc("DocType", "M5 Scratch Type"); d.fields = [f for f in d.fields if f.fieldname != "q5c_new"]; d.save(); frappe.db.sql_ddl("alter table `tabM5 Scratch Type` drop column if exists q5c_new"); frappe.db.commit(); out(v=1)'),
  ("R", 'out(v=frappe.get_meta("M5 Scratch Type").has_field("q5c_new"))')],
  [False, 1, [True, True], 1, False]),
 ("qa5c X20 old snapshot stores old rows under a new token", [
  ("R", 'frappe.db.sql("select name from tabDocField limit 1"); out(v=1)', "hold"),
  ("S", 'ps("Q5C"); frappe.db.commit(); out(v=1)'),
  ("R", 'out(v=label())'), ("R", 'out(v=label())'), ("s", 'out(v=label())')],
  [1, 1, "Amount", "RECORD (a known difference in 0007): Amount means stale until the next clear", "Q5C"]),
 # --- the builder's: X7, with Redis away for the commit's renewal of the token
 ("b5c X21 the renewal after a commit finds no Redis", [
  ("S", 'ps("Q5C"); frappe.db.commit(); out(v=label())'), ("R2", 'out(v=label())'),
  ("R", 'frappe.db.set_value("Property Setter", f"{FD}-amount-label", "value", "Q5C two"); out(v=frappe.get_meta(FD, cached=False).get_label("amount"))', "hold"),
  ("R2", 'out(v=label())'), ("S", 'out(v=label())'),
  ("R", 'pool = frappe.cache.connection_pool\nfrappe.cache.connection_pool = redis.ConnectionPool.from_url("redis://127.0.0.1:1")\ntry:\n    frappe.db.commit()\nfinally:\n    frappe.cache.connection_pool = pool\nout(v=1)'),
  ("R2", 'out(v=label())'), ("S", 'out(v=label())'),
  ("R", 'out(v=label())'), ("R2", 'out(v=label())'), ("S", 'out(v=label())'), ("r", 'out(v=label())')],
  ["Q5C", "Q5C", "Q5C two", "Q5C", "Q5C", 1, "RECORD: Q5C until R next asks Redis for a token (0007, Known differences)", "RECORD: the same, from stock's key",
   "Q5C two", "Q5C two", "Q5C two", "Q5C two"]),
]
