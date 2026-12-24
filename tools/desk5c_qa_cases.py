"""QA's independent batch 5c case list (internal/qa5c-cases.md in Rbench, sections 1.1-1.6 and
1.8-1.12), copied verbatim: tools/desk5c_corpus.py imports these groups and adds its PRELUDE (QA's 0.3
helpers), the builder's cases and the assembly. A case changed from QA's draft says so at the case, with
the reason. The cases across implementations (QA 1.7) are in tools/form-cross."""

IDENTITY = [
 ("qa5c I1 whitelist flags", '''
import frappe.desk.form.load as l, frappe.desk.form.linked_with as w, frappe.desk.notifications as n
from frappe.desk.doctype.bulk_update import bulk_update as b
[[f.__module__, f.__name__, f in frappe.whitelisted, f in frappe.guest_methods, sorted(frappe.allowed_http_methods_for_whitelisted_func.get(f, []))]
 for f in (l.getdoc, l.getdoctype, l.get_docinfo, l.get_attachments, l.get_meta_bundle, w.get_submitted_linked_docs, w.cancel_all_linked_docs,
  w.get_linked_fields, w.get_child_tables_of_doctypes, w.process_linked_docs_in_background, n.get_open_count, b.submit_cancel_or_update_docs, b._bulk_action)]''', "run"),
 ("qa5c I2 job functions importable by name", '''
r = []
for path in ("frappe.desk.form.linked_with.process_linked_docs_in_background", "frappe.desk.doctype.bulk_update.bulk_update._bulk_action", "frappe.model.document.execute_action"):
    f = frappe.get_attr(path)
    r.append([path, f.__module__, f.__qualname__, pickle.loads(pickle.dumps(f)) is f])
r''', "run"),
 ("qa5c I3 patched docinfo seen by getdoc", '''
import frappe.desk.form.load as l
orig, seen = l.get_docinfo, []
l.get_docinfo = lambda doc=None, doctype=None, name=None: seen.append([doc.doctype, doc.name])
try:
    r = gd(FD, "q5c-f2")
finally:
    l.get_docinfo = orig
[seen, r["keys"], r["docinfo"]]''', "run"),
 ("qa5c I4 patched get_meta seen by the bundle", '''
import frappe.desk.form.meta as m
from frappe.desk.form.load import get_meta_bundle
orig, seen = m.get_meta, []
m.get_meta = lambda dt, cached=True: (seen.append([dt, cached]), orig(dt, cached))[1]
try:
    n = len(get_meta_bundle(FD))
finally:
    m.get_meta = orig
[n, seen]''', "run"),
]


GETDOC = [
 ("qa5c P1 A every field", 'gd("M5 Perm Doc", "d-a")', "run"),
 ("qa5c P2 C fields removed and masked", '[gd("M5 Perm Doc", n, CLERK) for n in ("d-a", "d-b")]', "run"),
 ("qa5c P3 C by share", 'gd("M5 Perm Doc", "d-c", CLERK)', "run"),
 ("qa5c P4 C refused by has_permission hook", 'gd("M5 Perm Doc", "hp-denied", CLERK)', "run"),
 ("qa5c P5 C hidden by query conditions only", 'gd("M5 Perm Doc", "pq-hidden", CLERK)', "run"),
 ("qa5c P6 C if_owner and shares", '[gd("M5 Owner Doc", n, CLERK) for n in ("own-admin", "own-clerk", "own-hidden", "own-other")]', "run"),
 ("qa5c P7 C select permission only", 'gd("M5 Select Doc", "s-1", CLERK)', "run"),
 ("qa5c P8 O no permission", '[gd("M5 Perm Doc", "d-a", OTHER), frappe.flags.get("error_message")]', "run"),
 ("qa5c P9 O by share only", 'seed5c()\ngd(FD, "q5c-f1", OTHER)', "run"),
 ("qa5c P10 W and G", '[gd("M5 Perm Doc", "d-a", u) for u in (WEB, "Guest")]', "run"),
 ("qa5c P11 A missing document", 'gd("M5 Perm Doc", "q5c-nope")', "run"),
 ("qa5c P12 C missing document", 'gd("M5 Perm Doc", "q5c-nope", CLERK)', "run"),
 ("qa5c P13 missing document keeps earlier messages", 'frappe.msgprint("q5c before")\ngd("M5 Perm Doc", "q5c-nope")["log"]', "run"),
 ("qa5c P14 O missing document no DocType permission", 'gd("M5 Perm Doc", "q5c-nope", OTHER)', "run"),
 ("qa5c P15 missing DocType", '[gd("M5 Nope", "x", u) for u in ("Administrator", CLERK)]', "run"),
 ("qa5c P16 empty arguments", '[gd(d, n) for d, n in (("", "d-a"), ("M5 Perm Doc", ""), ("M5 Perm Doc", None), ("M5 Perm Doc", 0), (None, None))]', "run"),
 ("qa5c P17 C name as filter, direct call", '[gd("M5 Perm Doc", x, CLERK) for x in ({"title": "hp-denied"}, {"title": "d-a"})]', "run"),
 ("qa5c P18 C name as filter, route types", '''
[route("frappe.desk.form.load.getdoc", {"doctype": d, "name": n}, CLERK) for d, n in
 (("M5 Perm Doc", {"title": "hp-denied"}), ("M5 Perm Doc", ["d-a"]), ("M5 Perm Doc", '{"title": "d-a"}'), (["M5 Perm Doc"], "d-a"), ("M5 Perm Doc", 5), ("M5 Perm Doc", True))]''', "run"),
 ("qa5c P19 C name and DocType in another case", '[gd(d, n, CLERK) for d, n in (("M5 Perm Doc", "HP-DENIED"), ("M5 Perm Doc", "D-A"), ("m5 perm doc", "d-a"), ("M5 Perm Doc", "d-a "))]', "run"),
 ("qa5c P20 C permlevel in parent, child, titles", '''
seed5c()
r = gd(FD, "q5c-f1", CLERK)
d = r["docs"][0]
[sorted(d), [sorted(x) for x in d["lines"]], d["__onload"], d.get("phone"), [x.get("code") for x in d["lines"]], r["response"].get("_link_titles")]''', "run"),
 ("qa5c P21 A the same fields present", '''
seed5c()
r = gd(FD, "q5c-f1")
d = r["docs"][0]
[d["secret"], d["secret_ref"], [x.get("cost") for x in d["lines"]], d["__onload"], d["phone"], r["response"].get("_link_titles")]''', "run"),
 ("qa5c P22 C versions are not filtered", 'seed5c()\n[v["data"] for v in gd(FD, "q5c-f1", CLERK)["docinfo"][1]["versions"]]', "run"),
 ("qa5c P23 C title of an unreadable linked document", '''
[frappe.has_permission(FLB, "read", "q5c-l1", user=CLERK), gd(FD, "q5c-f1", CLERK)["response"].get("_link_titles")]''', "run"),
 ("qa5c P24 link title empty and dynamic", '''
res = []
for lab, rt, rn in (("q5c-l2", FLB, "q5c-l3"), ("q5c-l2", None, "q5c-l3"), ("q5c-l1", FLB, "q5c-gone")):
    frappe.db.sql("update `tabM5 Form Doc` set label_ref=%s, ref_type=%s, ref_name=%s where name='q5c-f1'", (lab, rt, rn))
    res.append(gd(FD, "q5c-f1")["response"].get("_link_titles"))
res''', "run"),
 ("qa5c P25 single", '[gd("M5 Settings", "M5 Settings", u) for u in ("Administrator", CLERK)]', "run"),
 ("qa5c P26 child row as document", '[gd("M5 Perm Item", "d-a-1", u) for u in ("Administrator", CLERK, OTHER)]', "run"),
 ("qa5c P27 integer names", '[gd("M5 Auto Doc", n) for n in (900001, "900001", "0900001", 900002)]', "run"),
 ("qa5c P28 onload runs before the removal", '''
frappe.flags.qa5c_onload = lambda d: (d.set("subject", "from onload " + str(d.get("secret"))), frappe.msgprint("q5c onload"))
r = gd(FD, "q5c-f1", CLERK)
[r["docs"][0]["subject"], "secret" in r["docs"][0], r["log"]]''', "run"),
 ("qa5c P29 onload raises", '''
frappe.flags.qa5c_onload = lambda d: frappe.throw("q5c onload")
r = gd(FD, "q5c-f1")
[r, viewed()]''', "run"),
 ("qa5c P30 C docinfo doc argument as string", '''
[route("frappe.desk.form.load.get_docinfo", {"doc": x, "doctype": "M5 Perm Doc", "name": "hp-denied"}, CLERK) for x in
 ("hp-denied", '{"doctype": "M5 Perm Doc", "name": "hp-denied"}', "M5 Perm Doc")]''', "run"),
 ("qa5c P31 C docinfo doc argument as dict", '[route("frappe.desk.form.load.get_docinfo", {"doc": x}, CLERK) for x in ({"doctype": "M5 Perm Doc", "name": "hp-denied"}, {}, ["x"], 5)]', "run"),
 ("qa5c P32 C docinfo doc argument as frappe._dict", 'seed5c("hp-denied", "M5 Perm Doc")\ngi(None, None, CLERK, frappe._dict(doctype="M5 Perm Doc", name="hp-denied"))', "run"),
 ("qa5c P33 C docinfo of a loaded Document", 'd = frappe.get_doc("M5 Perm Doc", "hp-denied")\ngi(None, None, CLERK, d)', "run"),
 ("qa5c P34 docinfo permission", '[gi("M5 Perm Doc", n, u) for n, u in (("hp-denied", CLERK), ("pq-hidden", CLERK), ("d-a", OTHER), ("d-a", "Guest"), ("q5c-nope", CLERK), ("q5c-nope", OTHER))]', "run"),
 ("qa5c P35 user permission on a link", '''
ins("M5 Perm Doc", "q5c-up", title="q5c-up", ref="ref-c")
[[n, gd("M5 Perm Doc", n, CLERK)["result"]] for n in ("d-a", "d-b", "d-empty", "q5c-up")]''', "run"),
 ("qa5c P36 O language in the refusal", '''
def de():
    frappe.local.lang = "de"
    try:
        return [gd("M5 Perm Doc", "d-a", OTHER), str(frappe.flags.get("error_message"))]
    finally:
        frappe.local.lang = "en"
de()''', "run"),
 ("qa5c P37 cached document after getdoc in the same request", '''
key = f"document_cache::{FD}::q5c-f1"
def go(warm):
    forget_hash(key)
    if warm:
        frappe.get_cached_doc(FD, "q5c-f1")
    r = response_of(lambda: frappe.get_attr("frappe.desk.form.load.getdoc")(FD, "q5c-f1"))
    d = frappe.get_cached_doc(FD, "q5c-f1")
    return ["secret" in r["docs"][0], d.get("secret"), d.get("phone"), d.get("__onload")]
try:
    res = [as_user(CLERK, lambda: go(w)) for w in (True, False)]
finally:
    forget_hash(key)
res''', "run"),
 ("qa5c P38 two documents on one response", '''
from frappe.desk.form.load import getdoc
r = response_of(lambda: (getdoc(FD, "q5c-f1"), getdoc(FD, "q5c-f2")))
[[d["name"] for d in r["docs"]], r["docinfo"][1]["name"], r["response"].get("_link_titles")]''', "run"),
]
COLD_WARM = {"qa5c P1 A every field", "qa5c P2 C fields removed and masked", "qa5c P23 C title of an unreadable linked document"}
ALL_STATEMENTS = {"qa5c P1 A every field", "qa5c P2 C fields removed and masked", "qa5c P11 A missing document", "qa5c P14 O missing document no DocType permission"}
LIFECYCLE = {k for k, *_ in GETDOC} - ALL_STATEMENTS


EFFECTS = [
 ("qa5c S1 view log and seen, direct call", 'r = gd(FD, "q5c-f1", CLERK)\n[r["docinfo"][1]["views"], r["docs"][0].get("_seen"), viewed()]', "run"),
 ("qa5c S2 seen twice and by two users", '[gd(FD, "q5c-f1", u)["result"] for u in (CLERK, CLERK, "Administrator")]\nviewed()', "run"),
 ("qa5c S3 no tracking", 'n = frappe.db.count("View Log")\ngd("M5 Perm Doc", "d-a")\nfrappe.db.count("View Log") - n', "run"),
 ("qa5c S4 refused or missing leaves no trace", '[gd(FD, n, CLERK)["result"] for n in ("q5c-denied", "q5c-nope")] + [viewed()]', "run"),
 ("qa5c S5 seen does not touch modified", '''
b = frappe.db.get_value(FD, "q5c-f1", ["modified", "modified_by"])
gd(FD, "q5c-f1", CLERK)
frappe.db.get_value(FD, "q5c-f1", ["modified", "modified_by"]) == b''', "run"),
 ("qa5c S6 read only flag", '''
key = f"{frappe.conf.db_name}|insert_queue_for_View Log"
assert not rraw().exists(key), "queued View Logs left from an earlier run"
frappe.flags.read_only = True
try:
    r = gd(FD, "q5c-f1", CLERK)["result"]
    q = [json.loads(x) for x in rraw().lrange(key, 0, -1)]
    q = [sorted(k for k in (x[0] if isinstance(x, list) else x)) for x in q]
finally:
    frappe.flags.pop("read_only", None)
    rraw().unlink(key)
[r, viewed(), q]''', "run"),
 ("qa5c S7 seen column holds junk", 'frappe.db.sql("update `tabM5 Form Doc` set _seen=%s where name=%s", ("not json", "q5c-f1"))\n[gd(FD, "q5c-f1", CLERK), viewed()]', "run"),
 ("qa5c S8 response docs is None", '''
from frappe.desk.form.load import getdoc
saved = frappe.local.response
frappe.local.response = frappe._dict({"docs": None, "q5c": 1})
try:
    r = out(lambda: getdoc(FD, "q5c-f1"))
    k = [r, sorted(frappe.local.response), len(frappe.local.response.docs)]
finally:
    frappe.local.response = saved
k''', "run"),
 ("qa5c S9 docinfo fails after the view", '[gd(FD, "q5c-fail"), viewed()]', "run"),
]
ALL_STATEMENTS |= {"qa5c S1 view log and seen, direct call"}
LIFECYCLE |= {k for k, *_ in EFFECTS} - ALL_STATEMENTS


DOCINFO = [
 ("qa5c D1 A everything", 'seed5c()\ngi(FD, "q5c-f1")', "run"),
 ("qa5c D2 C everything", 'seed5c()\ngi(FD, "q5c-f1", CLERK)', "run"),
 ("qa5c D3 empty document", 'gi(FD, "q5c-f2")', "run"),
 ("qa5c D4 DocType without tracking", 'gi("M5 Perm Doc", "d-a")', "run"),
 ("qa5c D5 crm call form", 'seed5c()\nfrom frappe.desk.form.load import get_docinfo\nas_user(CLERK, lambda: response_of(lambda: get_docinfo("", FD, "q5c-f1")))["docinfo"][1]["comments"]', "run"),
 ("qa5c D6 more than 21 communications", '''
for i in range(25):
    ins("Communication", f"q5c-x{i:02d}", subject=f"q5c {i}", communication_type="Automated Message" if i % 5 == 0 else "Communication", communication_medium="Email",
        reference_doctype=FD, reference_name="q5c-f2", communication_date=at5(i), sender="q5c@example.com", content="c")
d = gi(FD, "q5c-f2")["docinfo"][1]
[[c["name"] for c in d["communications"]], [c["name"] for c in d["automated_messages"]]]''', "run"),
 ("qa5c D7 communication reached both ways", '''
seed5c()
ins("Communication Link", "q5c-ml1", parent="q5c-m1", parenttype="Communication", parentfield="timeline_links", link_doctype=FD, link_name="q5c-f1")
[[c["name"], c["attachments"]] for c in gi(FD, "q5c-f1")["docinfo"][1]["communications"]]''', "run"),
 ("qa5c D8 comment type refused by a hook", '''
seed5c()
frappe.flags.qa5c_deny_comment = "Comment"
d = gi(FD, "q5c-f1", CLERK)["docinfo"][1]
[len(d[k]) for k in ("comments", "share_logs", "assignment_logs", "attachment_logs", "info_logs", "like_logs", "workflow_logs")]''', "run"),
 ("qa5c D9 docinfo of a Comment", 'seed5c()\n[gi("Comment", "q5c-c00", u) for u in (CLERK, WEB)]', "run"),
 ("qa5c D10 markdown", '''
for i, c in enumerate(("**b**", "<p>a</p>", "", None, "<script>alert(1)</script>", "a\\nb", "`x` & <i>y</i>")):
    ins("Comment", f"q5c-k{i}", creation=at5(i), comment_type="Comment", reference_doctype=FD, reference_name="q5c-f2", content=c)
[[c["name"], c["content"]] for c in gi(FD, "q5c-f2")["docinfo"][1]["comments"]]''', "run"),
 ("qa5c D11 integer name", 'seed5c("900001", "M5 Auto Doc")\n[gi("M5 Auto Doc", n) for n in (900001, "900001")]', "run"),
 ("qa5c D12 document email", '''
ins("Email Account", "q5c-mail", email_account_name="q5c-mail", email_id="q5c+in@example.com", enable_incoming=1, enable_automatic_linking=1)
forget("automatic_linking_email")
try:
    r = [gi(FD, n)["docinfo"][1]["document_email"] for n in ("q5c-f2", "q5c f/3 &é")]
finally:
    forget("automatic_linking_email")
r''', "run"),
 ("qa5c D13 timeline hooks", '''
frappe.flags.qa5c_timeline = []
a = gi(FD, "q5c-f2")["docinfo"][1]["additional_timeline_content"]
b = gi("M5 Auto Doc", 900001)["docinfo"][1]["additional_timeline_content"]
[a, b, frappe.flags.qa5c_timeline]''', "run"),
 ("qa5c D14 followed by the session user", 'seed5c()\n[gi(FD, "q5c-f1", u)["docinfo"][1]["is_document_followed"] for u in (CLERK, "Administrator")]', "run"),
 ("qa5c D15 shares by reader", 'seed5c()\n[gi(FD, "q5c-f1", u)["docinfo"][1]["shared"] for u in ("Administrator", CLERK, OTHER)]', "run"),
 # Changed: d-a is refused to the clerk on stock (its second child row links ref-c, outside the clerk's
 # User Permissions), so there is no docinfo to index; the case shows None for it.
 ("qa5c D16 permissions object", '[(gi(d, n, CLERK)["docinfo"] or [0, {}])[1].get("permissions") for d, n in (("M5 Perm Doc", "d-a"), ("M5 Perm Doc", "d-c"), ("M5 Owner Doc", "own-admin"), ("M5 Owner Doc", "own-clerk"))]', "run"),
 ("qa5c D17 communications of a User", 'ins("Communication", "q5c-u1", communication_type="Communication", reference_doctype="User", reference_name=OTHER, communication_date=at5(1), subject="q5c")\nins("Communication", "q5c-u2", communication_type="Automated Message", reference_doctype="User", reference_name=OTHER, communication_date=at5(2), subject="q5c")\nd = gi("User", OTHER)["docinfo"][1]\n[[c["name"] for c in d["communications"]], [c["name"] for c in d["automated_messages"]]]', "run"),
 ("qa5c D18 child tables are not loaded", 'gi(FD, "q5c-f1")["docinfo"][1]["name"]', "run"),
 ("qa5c D19 tags cold and after a tag", '''
def tags():
    return gi(FD, "q5c-f1")["docinfo"][1]["tags"]
forget(f"doctype_has_tags::{FD}")
a = tags()
ins("Tag", "q5c-tz")
ins("Tag Link", "q5c-tlz", document_type=FD, document_name="q5c-f1", tag="q5c-tz")
b = tags()
forget(f"doctype_has_tags::{FD}")
c = tags()
forget(f"doctype_has_tags::{FD}")
[a, b, c]''', "run"),
 ("qa5c D20 attachments", '''
from frappe.desk.form.load import get_attachments
seed5c()
[plain(get_attachments(FD, "q5c-f1")), get_attachments(FD, "q5c-f2"), type(get_attachments(FD, "q5c-f1")[0]).__name__]''', "run"),
 ("qa5c D21 O attachments without permission", 'from frappe.desk.form.load import get_attachments\nseed5c()\nfrappe.db.sql("delete from tabDocShare where name=%s", "q5c-s1")\nas_user(OTHER, lambda: [f["name"] for f in get_attachments(FD, "q5c-f1")])', "run"),
 ("qa5c D22 attachments of an integer name", '''
from frappe.desk.form.load import get_attachments
ins("File", "q5c-fi", file_name="q.txt", file_url="/files/q.txt", attached_to_doctype="M5 Auto Doc", attached_to_name="900001")
[[f["name"] for f in get_attachments("M5 Auto Doc", n)] for n in (900001, "900001", 9)]''', "run"),
]
COLD_WARM |= {"qa5c D1 A everything", "qa5c D4 DocType without tracking"}
ALL_STATEMENTS |= {"qa5c D1 A everything", "qa5c D3 empty document", "qa5c D4 DocType without tracking", "qa5c D18 child tables are not loaded"}
LIFECYCLE |= {k for k, *_ in DOCINFO} - ALL_STATEMENTS


NODEV = 'with_conf("developer_mode", 0, lambda: '
META = [
 ("qa5c M1 A every asset", NODEV + 'bundle(FD))', "run"),
 ("qa5c M2 C every asset", NODEV + 'bundle(FD, user=CLERK))', "run"),
 ("qa5c M3 whole bundle", '''
from frappe.desk.form.load import get_meta_bundle
[sorted(d.items()) for d in plain(get_meta_bundle("M5 Perm Doc"))]''', "run"),
 ("qa5c M4 core DocTypes", '[[d["name"], sorted(k for k, v in d.items() if v)] for dt in ("ToDo", "User", "DocType", "Communication") for d in bundle(dt)[0]]', "run"),
 ("qa5c M5 core assets text", '[bundle(dt, "__js", "__list_js", "__css", "__templates", "__calendar_js") for dt in ("ToDo", "Event")]', "run"),
 ("qa5c M6 custom DocType", 'bundle("M5 Scratch Type")', "run"),
 ("qa5c M7 masked fields per user", NODEV + '[bundle("M5 Perm Doc", "masked_fields", user=u) for u in ("Administrator", CLERK, "Administrator", CLERK)])', "run"),
 ("qa5c M8 client scripts", '''
for i, (view, on, text) in enumerate((("Form", 1, "form one"), ("List", 1, "list one"), ("Form", 0, "disabled"), ("Form", 1, ""), ("Form", 1, "form two"))):
    ins("Client Script", f"q5c-cs{i}", creation=at5(i), dt=FD, view=view, enabled=on, script=text and f"// {text}")
fresh_form(FD, lambda: [bundle(FD, "__custom_js", "__custom_list_js"), bundle(FL, "__custom_js", "__custom_list_js")])''', "run"),
 ("qa5c M9 print formats", '''
for i, (dt, off) in enumerate(((FD, 0), (FD, 1), (FL, 0))):
    ins("Print Format", f"q5c-pf{i}", doc_type=dt, disabled=off, standard="No", html="<b>x</b>")
ins("Has Role", "q5c-hr1", parent="q5c-pf0", parenttype="Print Format", parentfield="roles", role="M5 Clerk")
fresh_form(FD, lambda: [[p["name"], p["doctype"], p["__roles"], sorted(p)] for p in bundle(FD, "__print_formats")[0][0]["__print_formats"]])''', "run"),
 ("qa5c M10 workflow documents", '[[w["doctype"], w["name"], sorted(w)] for w in bundle("M5 Flow Doc", "__workflow_docs")[0][0]["__workflow_docs"]]', "run"),
 ("qa5c M11 dashboard twice", 'fresh_form(FD, lambda: [bundle(FD, "__dashboard"), bundle(FD, "__dashboard")])', "run"),
 ("qa5c M12 first caller fills the kanban fields", '''
ins("Kanban Board", "q5c-kb1", kanban_board_name="q5c-kb1", reference_doctype=FD, field_name="state")
ins("Kanban Board", "q5c-kb2", kanban_board_name="q5c-kb2", reference_doctype=FD, field_name="subject", private=1)
def two(first, second):
    return fresh_form(FD, lambda: [bundle(FD, "__kanban_column_fields", user=u)[0][0]["__kanban_column_fields"] for u in (first, second)])
with_conf("developer_mode", 0, lambda: [two(CLERK, "Administrator"), two("Administrator", CLERK)])''', "run"),
 ("qa5c M13 refused kanban read, message on the cold call only", '''
ins("Kanban Board", "q5c-kb1", kanban_board_name="q5c-kb1", reference_doctype=FD, field_name="state")
def one(u):
    frappe.clear_messages()
    v = bundle(FD, "__kanban_column_fields", user=u)[0][0]["__kanban_column_fields"]
    return [v, mlog()]
with_conf("developer_mode", 0, lambda: fresh_form(FD, lambda: [one(u) for u in (WEB, WEB, "Administrator")]))''', "run"),
 ("qa5c M14 German user fills the cache first", '''
def labels(lang, user):
    frappe.local.lang = lang
    try:
        return [t.get("label") for t in bundle(FD, "__dashboard", user=user)[0][0]["__dashboard"]["transactions"]]
    finally:
        frappe.local.lang = "en"
with_conf("developer_mode", 0, lambda: fresh_form(FD, lambda: [labels("de", OTHER), labels("en", "Administrator")]))''', "run"),
 ("qa5c M15 developer mode rebuilds", '''
from frappe.desk.form.meta import get_meta
k = f"{frappe.conf.db_name}|doctype_form_meta::{FD}"
def keys():
    return bool(rraw().exists(k) or rraw().exists(k + "::rfrappe"))
def go(dev, **kw):
    return with_conf("developer_mode", dev, lambda: fresh_form(FD, lambda: (get_meta(FD, **kw).name, keys())))
[go(1), go(0), go(0, cached=False)]''', "run"),
 ("qa5c M16 regional script", 'fresh_form(FD, lambda: with_setting("country", "Germany", lambda: bundle(FD, "__js", "__list_js")))', "run"),
 ("qa5c M17 missing DocType", 'from frappe.desk.form.load import get_meta_bundle\n[out(lambda: get_meta_bundle(x)) for x in ("M5 Nope", "", None)]', "run"),
 ("qa5c M18 cheque template form", '''
from frappe.desk.form.load import get_meta_bundle
ins("Print Format", "q5c-pf9", doc_type="M5 Order", disabled=0, standard="No")
fresh_form("M5 Order", lambda: [[p.name, type(p.creation).__name__] for p in get_meta_bundle("M5 Order")[0]["__print_formats"]])''', "run"),
 ("qa5c M19 form meta after an app's bad dashboard value", '''
from frappe.desk.form.load import get_meta_bundle
frappe.flags.qa5c_set = True
with_conf("developer_mode", 0, lambda: fresh_form(FD, lambda: [sorted(get_meta_bundle(FD)[0]["__dashboard"]["q5c"]) for i in range(2)]))''', "run"),
 ("qa5c T1 getdoctype A", 'from frappe.desk.form.load import getdoctype\nr = response_of(lambda: getdoctype(FD))\n[r["result"], r["keys"], r["response"], [d["name"] for d in r["docs"]]]', "run"),
 ("qa5c T2 no permission needed", '''
from frappe.desk.form.load import getdoctype
[as_user(u, lambda: [d["name"] for d in response_of(lambda: getdoctype(FH))["docs"]]) for u in (OTHER, WEB, "Guest")]''', "run"),
 ("qa5c T3 with parent", '''
from frappe.desk.form.load import getdoctype
[[r["keys"], r["response"], [d["name"] for d in r["docs"]]] for r in [response_of(lambda: getdoctype(d, p)) for d, p in ((FI, 1), (FI, 0), (FD, 1), ("M5 Perm Item", True))]]''', "run"),
 ("qa5c T4 with_parent as strings", '''
[route("frappe.desk.form.load.getdoctype", {"doctype": FI, "with_parent": v, "cached_timestamp": ""}, CLERK)[0] for v in ("1", "0", "true", "false", "2", "abc", "", None)]''', "run"),
 ("qa5c T5 user settings", '''
frappe.db.sql("insert into `__UserSettings` (`user`, `doctype`, `data`) values (%s, %s, %s)", (CLERK, FD, json.dumps({"q5c": 1})))
from frappe.desk.form.load import getdoctype
forget_hash("_user_settings")
try:
    r = [as_user(u, lambda: response_of(lambda: getdoctype(d, p))["response"]) for u, d, p in ((CLERK, FD, 0), (CLERK, FI, 1), ("Administrator", FD, 0))]
finally:
    forget_hash("_user_settings")
r''', "run"),
 ("qa5c T6 missing DocType", 'from frappe.desk.form.load import getdoctype\n[response_of(lambda: getdoctype(x)) for x in ("M5 Nope", "")]', "run"),
]
COLD_WARM |= {"qa5c M1 A every asset", "qa5c M2 C every asset", "qa5c M3 whole bundle", "qa5c T1 getdoctype A"}
ALL_STATEMENTS |= {"qa5c M1 A every asset", "qa5c M3 whole bundle", "qa5c T1 getdoctype A"}
LIFECYCLE |= {k for k, *_ in META} - ALL_STATEMENTS


PROPERTY = [
 ("qa5c PS1 field properties and casts", '''
rows = [ps(FD, "amount", "hidden", "1", "Check"), ps(FD, "amount", "label", "Q5C Amount"), ps(FD, "amount", "precision", "3", "Int"), ps(FD, "state", "options", "Open\\nClosed\\nHeld", "Text"),
    ps(FD, "subject", "reqd", "true", "Check"), ps(FD, "subject", "length", "", "Int"), ps(FD, "order", "default", None, "Data"), ps(FD, "party", "q5c_unknown", "x", "Data"), ps(FD, "party", "bold", "1", None)]
def view():
    m = frappe.get_meta(FD)
    return [[f, p, type(m.get_field(f).get(p)).__name__, m.get_field(f).get(p)] for f, p in (("amount", "hidden"), ("amount", "label"), ("amount", "precision"), ("state", "options"),
        ("subject", "reqd"), ("subject", "length"), ("order", "default"), ("party", "q5c_unknown"), ("party", "bold"))]
[view(), with_ps(rows, view), view()]''', "run"),
 ("qa5c PS2 DocType properties", '''
rows = [ps(FD, None, p, v, t, doctype_or_field="DocType") for p, v, t in (("title_field", "title", "Data"), ("track_views", "0", "Check"), ("sort_field", "title", "Data"), ("sort_order", "ASC", "Data"), ("search_fields", "subject,state", "Data"))]
def view():
    m = frappe.get_meta(FD)
    return [m.title_field, m.track_views, m.sort_field, m.sort_order, m.get_search_fields(), m.get_title_field()]
[view(), with_ps(rows, view), view()]''', "run"),
 ("qa5c PS3 track_views off by property setter", 'with_ps([ps(FD, None, "track_views", "0", "Check", doctype_or_field="DocType")], lambda: [gd(FD, "q5c-f1")["docinfo"][1]["views"], viewed()])', "run"),
 ("qa5c PS4 C permlevel by property setter", '''
rows = [ps(FD, "subject", "permlevel", "1", "Int"), ps(FI, "item", "permlevel", "1", "Int")]
def view():
    d = gd(FD, "q5c-f1", CLERK)["docs"][0]
    return ["subject" in d, ["item" in x for x in d["lines"]]]
[view(), with_ps(rows, view), view()]''', "run"),
 ("qa5c PS5 C mask by property setter", '''
rows = [ps(FD, "subject", "mask", "1", "Check")]
def drop():
    for k in list(rraw().scan_iter(f"{frappe.conf.db_name}|masked_fields::{FD}::*")):
        forget_hash(k.decode().split("|", 1)[1])
def view():
    drop()
    try:
        return [gd(FD, "q5c-f1", CLERK)["docs"][0]["subject"], bundle(FD, "masked_fields", user=CLERK)]
    finally:
        drop()
[view(), with_ps(rows, view), view()]''', "run"),
 ("qa5c PS6 C permlevel lowered by property setter", '''
rows = [ps(FD, "secret", "permlevel", "0", "Int")]
with_ps(rows, lambda: gd(FD, "q5c-f1", CLERK)["docs"][0].get("secret"))''', "run"),
 ("qa5c PS7 field order", '''
order = lambda: [f.fieldname for f in frappe.get_meta(FD).fields]
base = order()
rows = lambda v: [ps(FD, None, "field_order", v, "Data", doctype_or_field="DocType")]
[base, with_ps(rows(json.dumps(base[::-1])), order), with_ps(rows(json.dumps(["amount", "title", "q5c_gone"])), order), with_ps(rows(json.dumps(["q5c_gone"])), order)]''', "run"),
 ("qa5c PS8 on a custom field", '''
f = frappe.db.sql("select fieldname, label from `tabCustom Field` where dt='M5 Select Doc' order by idx, name limit 1")[0]
[f, with_ps([ps("M5 Select Doc", f[0], "label", "Q5C on custom")], lambda: frappe.get_meta("M5 Select Doc").get_field(f[0]).label)]''', "run"),
 ("qa5c PS9 link rows", '''
row = frappe.db.sql("select name from `tabDocType Link` where parent=%s and link_doctype=%s", (FD, FL))[0][0]
links = lambda: [[l.link_doctype, l.hidden, l.group] for l in frappe.get_meta(FD).links]
rows = [ps(FD, None, "hidden", "1", "Check", doctype_or_field="DocType Link", row_name=row), ps(FD, None, "group", "Q5C", "Data", doctype_or_field="DocType Link", row_name="q5c-gone")]
def view():
    return [links(), [t.get("label") for t in frappe.get_meta(FD).get_dashboard_data().transactions]]
[view(), with_ps(rows, view)]''', "run"),
 ("qa5c PS10 link order", '''
names = frappe.db.sql("select name from `tabDocType Link` where parent=%s order by idx", FD, pluck=True)
links = lambda: [[l.link_doctype, l.link_fieldname] for l in frappe.get_meta(FD).links]
[links(), with_ps([ps(FD, None, "links_order", json.dumps(names[::-1][:2]), "Small Text", doctype_or_field="DocType")], links)]''', "run"),
 ("qa5c PS11 two rows for one property", '''
rows = [ps(FD, "amount", "label", "first"), ps(FD, "amount", "label", "second")]
a = with_ps(rows, lambda: frappe.get_meta(FD).get_label("amount"))
rows[0]["creation"], rows[1]["creation"] = at5(9), at5(3)
[a, with_ps(rows, lambda: frappe.get_meta(FD).get_label("amount"))]''', "run"),
 ("qa5c PS12 missing field and wrong kind", '''
rows = [ps(FD, "q5c_gone", "label", "x"), ps(FD, "amount", "label", "x", doctype_or_field="docfield"), ps(FD, "amount", "label", "y", doctype_or_field=None), ps(FD, "AMOUNT", "label", "z")]
with_ps(rows, lambda: [frappe.get_meta(FD).get_label("amount"), len(frappe.get_meta(FD).fields)])''', "run"),
 ("qa5c PS13 fieldtype and options change the bundle", '''
rows = [ps(FD, "labels", "options", "M5 Form Item", "Text"), ps(FD, "order", "fieldtype", "Data")]
def view():
    m = frappe.get_meta(FD)
    return [[d["name"] for d in bundle(FD)[0]], [f.fieldname for f in m.get_link_fields()], [f.options for f in m.get_table_fields(include_computed=True)]]
[view(), with_ps(rows, view)]''', "run"),
 ("qa5c PS14 special DocTypes take none", '''
rows = [ps("DocField", "label", "label", "Q5C"), ps("Custom Field", "label", "label", "Q5C")]
with_ps(rows, lambda: [frappe.get_meta(d).get_label("label") for d in ("DocField", "Custom Field")])''', "run"),
 ("qa5c PS15 bundle fields", '''
from frappe.desk.form.load import get_meta_bundle
rows = [ps(FD, "amount", "description", "q5c"), ps(FI, "qty", "label", "Q5C Qty")]
def view():
    return [[d["name"], [[f["fieldname"], f.get("label"), f.get("description")] for f in d["fields"] if f["fieldname"] in ("amount", "qty")]] for d in plain(get_meta_bundle(FD))]
with_ps(rows, view)''', "run"),
 ("qa5c PS16 save checks the property setter's rules", '''
def save():
    d = frappe.get_doc(FD, "q5c-f2")
    d.subject = None
    return out(lambda: d.save().name)
[save(), with_ps([ps(FD, "subject", "reqd", "1", "Check")], save)]''', "run"),
]
ALL_STATEMENTS |= {"qa5c PS1 field properties and casts"}
LIFECYCLE |= {k for k, *_ in PROPERTY} - ALL_STATEMENTS


LINKS = [
 ("qa5c L1 A tree", 'tree5c(exempt=True)\nby_depth(linked(), [1, 2, 3])', "run"),
 ("qa5c L2 C tree", 'tree5c()\nas_user(CLERK, lambda: by_depth(linked(), [1, 2, 3]))', "run"),
 ("qa5c L3 root permission", '''
tree5c(exempt=True)
[as_user(u, lambda: out(lambda: linked(d, n)["count"])) for u, d, n in ((OTHER, "M5 Order", "q5c-o1"), (CLERK, FX, "q5c-x1"), ("Guest", "M5 Order", "q5c-o1"), ("Administrator", "M5 Order", "q5c-nope"), (CLERK, "M5 Order", "q5c-nope"), ("Administrator", "M5 Nope", "x"))]''', "run"),
 ("qa5c L4 ignored DocTypes, each form", '''
tree5c()
[sorted((d["doctype"], d["name"]) for d in linked(ignore_doctypes_on_cancel_all=v)["docs"]) for v in ([SL], json.dumps([SL]), json.dumps([FS]), [SL, FS], [], "[]", None)]''', "run"),
 ("qa5c L5 amended_from is not followed", 'tree5c()\nlinked(SL, "q5c-a")', "run"),
 ("qa5c L6 cycle back to the root", '''
tree5c()
frappe.db.sql("update `tabM5 Sub Link` set ref_type=%s, ref_name='q5c-d' where name='q5c-a'", SL)
[by_depth(linked(), [1, 2, 3]), sorted(d["name"] for d in linked(SL, "q5c-a")["docs"])]''', "run"),
 ("qa5c L7 root that is not submittable", 'tree5c()\nins("M5 Toggle", "q5c-tg", title="q5c-tg")\nfrappe.db.sql("update `tabM5 Sub Link` set toggle=%s where name in (%s, %s)", ("q5c-tg", "q5c-b", "q5c-e"))\nlinked("M5 Toggle", "q5c-tg")', "run"),
 ("qa5c L8 draft root", 'tree5c()\nfrappe.db.sql("update `tabM5 Order` set docstatus=0 where name=%s", "q5c-o1")\nlinked()["count"]', "run"),
 ("qa5c L9 ignore list that parses to plain text", 'tree5c()\n[linked(ignore_doctypes_on_cancel_all=json.dumps(v))["count"] for v in ("M5 Sub Links", "M5 Sub Link", "Sub", "")]', "run"),
 ("qa5c L10 ignore list that is junk", 'tree5c()\n[out(lambda: linked(ignore_doctypes_on_cancel_all=v)["count"]) for v in ("M5 Sub Link", "{}", "null", "5", "", " ")]', "run"),
 ("qa5c L11 500, 501 and 502 linked documents", '''
r = []
for n in (500, 501, 502):
    ins("M5 Order", f"q5c-big{n}", title=f"q5c-big{n}", docstatus=1)
    bulk_links(n, f"q5c-big{n}", prefix=f"q5c-{n}-")
    x = linked(name=f"q5c-big{n}")
    r.append([len(x["docs"]), x["count"], x["truncated"]])
r + [linked(name="q5c-big501", ignore_doctypes_on_cancel_all=[SL])]''', "run"),
 ("qa5c L12 300 and 201 on two levels", '''
ins("M5 Order", "q5c-big", title="q5c-big", docstatus=1)
bulk_links(300, "q5c-big", prefix="q5c-u")
bulk_links(201, "", prefix="q5c-w")
frappe.db.sql("update `tabM5 Sub Link` set ref_type=%s, ref_name='q5c-u0000' where name like 'q5c-w%%'", SL)
forget_links()
x = linked(name="q5c-big")
y = linked(name="q5c-big", ignore_doctypes_on_cancel_all=[SL])
frappe.db.sql("delete from `tabM5 Sub Link` where name='q5c-w0200'")
z = linked(name="q5c-big")
[[len(v["docs"]), v["count"], v["truncated"]] for v in (x, y, z)]''', "run"),
 ("qa5c L13 nothing linked", 'ins("M5 Order", "q5c-o9", title="q5c-o9", docstatus=1)\nlinked(name="q5c-o9")', "run"),
 ("qa5c L14 get_linked_fields", '''
from frappe.desk.form.linked_with import get_linked_fields as g
def view(x):
    return {k: {a: (sorted(b) if a == "fieldname" and isinstance(b, list) else b) for a, b in v.items() if a != "child_links"} | {"child_links": sorted(map(repr, v.get("child_links", [])))} for k, v in sorted(x.items())}
[view(g(d)) for d in ("M5 Order", FD, FLB, FS, "M5 Perm Ref", "M5 Nope")] + [view(g("M5 Perm Ref", True)), type(g("M5 Order")).__name__]''', "run"),
 ("qa5c L15 get_linked_fields and custom fields", '''
from frappe.desk.form.linked_with import get_linked_fields as g
ins("Custom Field", "q5c-cf1", dt=FL, fieldname="q5c_l", fieldtype="Link", options="M5 Toggle", ignore_user_permissions=1)
ins("Custom Field", "q5c-cf2", dt="Q5C Uninstalled", fieldname="q5c_l", fieldtype="Link", options="M5 Toggle")
ins("Custom Field", "q5c-cf3", dt=FI, fieldname="q5c_l", fieldtype="Link", options="M5 Toggle")
[sorted(g("M5 Toggle").items()), sorted(g("M5 Toggle", without_ignore_user_permissions_enabled=True).items())]''', "run"),
 ("qa5c L16 get_child_tables_of_doctypes", '''
from frappe.desk.form.linked_with import get_child_tables_of_doctypes as g
ins("Custom Field", "q5c-cf4", dt=FL, fieldname="q5c_t", fieldtype="Table", options=FI)
r = [g([FD]), g([FD, FT, FL]), g(["M5 Nope"]), g([])]
[[type(x).__name__, sorted(map(repr, x.items()))] for x in r[:3]] + [len(r[3]) == len(g()) == len(g(None)), g([FD])["M5 Nope"]]''', "run"),
 ("qa5c L17 route types", '''
tree5c()
[route("frappe.desk.form.linked_with.get_submitted_linked_docs", f)[0] for f in ({"doctype": "M5 Order", "name": 5}, {"doctype": "M5 Order", "name": "q5c-o9"},
 {"doctype": "M5 Order", "name": "q5c-o1", "ignore_doctypes_on_cancel_all": {"a": 1}}, {"doctype": "M5 Order"}, {"doctype": "M5 Order", "name": "q5c-o1", "limit": 1, "cached_timestamp": 1})]''', "run"),
]
ALL_STATEMENTS |= {"qa5c L1 A tree", "qa5c L14 get_linked_fields", "qa5c L16 get_child_tables_of_doctypes"}
LIFECYCLE |= {k for k, *_ in LINKS} - ALL_STATEMENTS


CANCEL = [
 ("qa5c CA1 A whole tree with root", 'tree5c()\ncancel5c(linked()["docs"])', "run"),
 ("qa5c CA2 A order does not matter", 'tree5c()\n[events_on(lambda: cancel5c(items5c("a", "b", "s1", "c", "s2", "d")))[1], ds(*ALL5C)]', "run"),
 ("qa5c CA3 docs as JSON text, no root", 'tree5c()\n[cancel5c(json.dumps(items5c("d", "c", "a")), root=False)]', "run"),
 ("qa5c CA4 permanent blocker, no root", 'tree5c()\nb = pending()\nr = cancel5c(items5c("b", "a"), root=False)\n[r, b, pending()]', "run"),
 ("qa5c CA5 root blocked by a document not in the list", 'tree5c()\ncancel5c(items5c("d", "c", "a"))', "run"),
 ("qa5c CA6 C without cancel on one DocType", 'tree5c()\ncancel5c(items5c("s2", "s1", "d", "c", "a", "b"), user=CLERK)', "run"),
 ("qa5c CA7 C with cancel on the DocType", 'tree5c()\ncancel5c(items5c("s1", "s2"), root=False, user=CLERK)', "run"),
 ("qa5c CA8 docstatus as text, no root", 'tree5c()\ncancel5c([dict(d, docstatus="1") for d in items5c("z")], root=False)', "run"),
 ("qa5c CA9 docstatus as text, with root", 'tree5c()\ncancel5c([dict(d, docstatus="1") for d in linked()["docs"]])', "run"),
 ("qa5c CA10 ignore list, each form", '''
tree5c()
[cancel5c(items5c("z"), root=False, ignore=v)[:2] for v in ([SL], json.dumps([SL]), json.dumps("M5 Sub Links"), "junk", json.dumps([FS]))]''', "run"),
 ("qa5c CA11 exempt document in the list", 'tree5c(exempt=True)\ncancel5c(items5c("x1", "d", "c", "a", "b", "s2", "s1"))', "run"),
 ("qa5c CA12 stale entry with and without root", '''
tree5c()
a = cancel5c(items5c("z") + linked()["docs"])
frappe.db.sql("update `tabM5 Order` set docstatus=1 where name='q5c-o1'")
[a, cancel5c(items5c("z"), root=False)]''', "run"),
 ("qa5c CA13 duplicate, missing and already cancelled entries", 'tree5c()\n[events_on(lambda: cancel5c(items5c("z", "z", "g"), root=False))[1], cancel5c(items5c("nope"), root=False)[0], cancel5c(items5c("e"), root=False)[1]]', "run"),
 ("qa5c CA14 empty and junk lists", 'tree5c()\n[cancel5c(v, root=False)[0] for v in ([], "[]", "null", "", "junk", "{}", "[1]", None)]', "run"),
 ("qa5c CA15 side effects of a failed attempt are taken back", '''
tree5c()
ran = []
def act(doc, method):
    if method == "before_cancel":
        frappe.msgprint("q5c try " + doc.name)
        frappe.publish_realtime("q5c", {"n": doc.name}, after_commit=True)
        frappe.db.after_commit.add(lambda: None)
        frappe.db.after_rollback.add(lambda: ran.append(doc.name))
        frappe.get_doc({"doctype": "ToDo", "description": "q5c " + doc.name}).insert()
b = pending()
frappe.flags.qa5c_event = act
r = cancel5c(items5c("a", "c", "d"), root=False)
frappe.flags.pop("qa5c_event")
[r, b, pending(), ran, frappe.db.sql("select description from tabToDo where description like 'q5c %' order by creation, name", pluck=True)]''', "run"),
 ("qa5c CA16 what is deferred and what is raised at once", '''
res = []
for exc in (frappe.ValidationError, frappe.PermissionError, frappe.QueryTimeoutError, frappe.DoesNotExistError, frappe.QueryDeadlockError, frappe.AuthenticationError):
    frappe.db.savepoint("q5c")
    tree5c()
    seen = []
    def act(doc, method, exc=exc):
        if method == "before_cancel":
            seen.append(doc.name)
            if doc.name == "q5c-d":
                raise exc("q5c " + exc.__name__)
    frappe.flags.qa5c_event = act
    res.append([exc.__name__, cancel5c(items5c("d", "z"), root=False)[:2], seen])
    frappe.flags.pop("qa5c_event")
    frappe.db.rollback(save_point="q5c")
res''', "run"),
 ("qa5c CA17 a hook cancels another entry first", '''
tree5c()
def act(doc, method):
    if method == "on_cancel" and doc.name == "q5c-z":
        frappe.get_doc(SL, "q5c-b").cancel()
frappe.flags.qa5c_event = act
r = cancel5c(items5c("z", "b"), root=False)
frappe.flags.pop("qa5c_event")
r''', "run"),
 ("qa5c CA18 C more than 50 documents, no permission check", '''
docs = [{"doctype": SL, "name": f"q5c-q{i}", "docstatus": 1} for i in range(51)]
tree5c()
r, calls = captured(lambda: cancel5c(docs, user=CLERK))
[r[0], [[c[0].__module__, c[0].__qualname__, c[1], {k: (len(v) if k == "docs" else v) for k, v in c[2].items()}] for c in calls]]''', "run"),
 ("qa5c CA19 exactly 50 run at once", '''
docs = [{"doctype": SL, "name": f"q5c-q{i}", "docstatus": 1} for i in range(50)]
r, calls = captured(lambda: cancel5c(docs + docs, root=False))
[r[0], len(calls)]''', "run"),
 ("qa5c CA20 discovery needs read on the root only", '''
tree5c()
r = [captured(lambda: cancel5c(None, user=u)) for u in (CLERK, OTHER, "Guest")]
[[x[0][0], [{k: v for k, v in c[2].items()} for c in x[1]]] for x in r]''', "run"),
 ("qa5c CA21 half a root", '''
from frappe.desk.form.linked_with import cancel_all_linked_docs as f
tree5c()
[out(lambda: f(d, root_doctype=a, root_name=b)) for d, a, b in ((None, "M5 Order", None), (None, None, "q5c-o1"), ([], "M5 Order", None), (items5c("z"), None, "q5c-o1"))] + [ds((SL, "q5c-z"))]''', "run"),
 ("qa5c CA22 root that queues its cancellations", '''
from frappe.desk.form.linked_with import cancel_all_linked_docs as f
tree5c()
def go():
    r, calls = captured(lambda: out(lambda: f(items5c("s2"), root_doctype=FS, root_name="q5c-s1")))
    return [r, len(calls), ds((FS, "q5c-s1"), (FS, "q5c-s2"))]
[with_setting("enable_scheduler", "1", go), with_setting("enable_scheduler", "0", go)]''', "run"),
 ("qa5c CA23 few entries, but the root has more than 500", '''
ins("M5 Order", "q5c-o1", title="q5c-o1", docstatus=1)
names = bulk_links(501, "q5c-o1")
r, calls = captured(lambda: cancel5c([{"doctype": SL, "name": names[0], "docstatus": 1}]))
[r[0], [[c[2]["docs"], c[2]["discover"], c[2]["job_id"], c[2]["deduplicate"], c[2]["queue"], c[2]["now"]] for c in calls], ds((SL, names[0]))]''', "run"),
 ("qa5c CA24 the job, run here", '''
from frappe.desk.form.linked_with import process_linked_docs_in_background as job
res = []
for user, root, docs, disc in ((CLERK, None, items5c("s1", "s2"), False), ("Administrator", ("M5 Order", "q5c-o1"), [], True), (CLERK, ("M5 Order", "q5c-o1"), [], True), ("Administrator", ("M5 Order", "q5c-o1"), items5c("z"), False), (DISABLED, None, items5c("z"), False)):
    frappe.db.savepoint("q5c")
    tree5c()
    r, calls = captured(lambda: as_user(user, lambda: out(lambda: job(docs, "cancel", root=root, discover=disc))))
    res.append([r, ds(*ALL5C), [[getattr(c[0], "__name__", c[0]), c[2].get("users"), (c[2].get("doc") or {}).get("subject")] for c in calls]])
    frappe.db.rollback(save_point="q5c")
res''', "run"),
 ("qa5c CA25 route types", '''
tree5c()
R = "frappe.desk.form.linked_with.cancel_all_linked_docs"
[route(R, f)[0] for f in ({"docs": {"a": 1}}, {"docs": 5}, {"docs": "null"}, {"docs": json.dumps(items5c("z")), "ignore_doctypes_on_cancel_all": "null"}, {"docs": items5c("z"), "root_doctype": 5}, {})] + [ds((SL, "q5c-z"))]''', "run"),
]
LIFECYCLE |= {k for k, *_ in CANCEL}


SETUP_COUNT = '''
for i, (f, o, st, own) in enumerate((("q5c-f1", None, "Open", CLERK), (None, "q5c-f1", "Open", "Administrator"), (None, "q5c-f1", "Closed", "Administrator"), ("q5c-f2", "q5c-f2", "Open", CLERK))):
    ins(FL, f"q5c-l{i}", title=f"q5c-l{i}", form_doc=f, other_doc=o, status=st, owner=own)
for dt, n, own in ((FT, "q5c-t1", CLERK), (FT, "q5c-t2", "Administrator"), (FH, "q5c-h1", "Administrator")):
    ins(dt, n, title=n, owner=own)
    ins("M5 Form Twin A", n + "-a", parent=n, parenttype=dt, parentfield="rows_a", idx=1, form_doc="q5c-f1")
    ins("M5 Form Twin B", n + "-b", parent=n, parenttype=dt, parentfield="rows_b", idx=1, form_doc="q5c-f1")
ins(SL, "q5c-k1", title="q5c-k1", ref_type=FD, ref_name="q5c-f1")
ins(SL, "q5c-k2", title="q5c-k2", ref_type="M5 Order", ref_name="q5c-f1")
ins(FX, "q5c-x1", title="q5c-x1", form_doc="q5c-f1")
def oc(items=None, name="q5c-f1", dt=FD, user="Administrator"):
    from frappe.desk.notifications import get_open_count
    return as_user(user, lambda: out(lambda: get_open_count(dt, name, items)))
'''
COUNTS = [
 ("qa5c O1 A every link", 'oc()', "run"),
 ("qa5c O2 C refused by the hidden table", 'oc(user=CLERK)', "run"),
 ("qa5c O3 items, each form", '[oc(v) for v in ([FL], json.dumps([FL]), "[]", [], json.dumps([FL, FL, SL]))]', "run"),
 ("qa5c O4 items that are junk", '[oc(v) for v in ("", FL, "null", "5", "{}", json.dumps({FL: 1}), json.dumps(FL))]', "run"),
 ("qa5c O5 internal links", '''
frappe.db.sql("update `tabM5 Form Item` set label_ref='q5c-l3' where parent='q5c-f1'")
[oc(["M5 Order", FLB]), oc(["M5 Order", FLB], name="q5c-f2")]''', "run"),
 ("qa5c O6 external, then internal", '''
frappe.db.sql("update `tabM5 Form Doc` set submit_ref=null where name='q5c-f1'")
ins(FS, "q5c-s1", title="q5c-s1", form_doc="q5c-f1", docstatus=1)
a = oc([FS])
frappe.db.sql("update `tabM5 Form Doc` set submit_ref='q5c-s9' where name='q5c-f1'")
[a, oc([FS])]''', "run"),
 ("qa5c O7 dynamic link", 'oc([SL])', "run"),
 ("qa5c O8 field name per group and open count", 'oc([FL])', "run"),
 ("qa5c O9 more than 100", '''
for i in range(105):
    ins(FL, f"q5c-m{i:03d}", title=f"q5c-m{i:03d}", other_doc="q5c-f1", status="Open" if i % 2 else "Closed")
oc([FL])''', "run"),
 ("qa5c O10 C counts of a DocType without permission", '[frappe.has_permission(FX, "read", user=CLERK), oc([FX], user=CLERK)]', "run"),
 ("qa5c O11 several child tables apply permissions", '[oc([FT], user=u) for u in ("Administrator", CLERK)]', "run"),
 ("qa5c O12 C one refused DocType fails the call", '[oc([FL, FH], user=CLERK), timeout_now()]', "run"),
 ("qa5c O13 unknown DocType", '[oc(["M5 Nope"]), oc([FL], dt="M5 Nope"), timeout_now()]', "run"),
 ("qa5c O14 migrate and install", '''
r = []
for f in ("in_migrate", "in_install"):
    frappe.flags[f] = True
    try:
        r.append(oc(name="q5c-denied", user=CLERK))
    finally:
        frappe.flags.pop(f, None)
r''', "run"),
 ("qa5c O15 timeout in the timeline", 'frappe.flags.qa5c_slow = True\n[oc([FL]), timeout_now(), frappe.db.sql("select 1")[0][0]]', "run"),
 ("qa5c O16 the old limit comes back", '''
r = []
frappe.db.sql("set session max_statement_time = 30")
try:
    for f in (lambda: oc([FL]), lambda: oc(name="q5c-denied", user=CLERK), lambda: oc(["M5 Nope"]), lambda: (frappe.flags.update(qa5c_slow=True), oc([FL]))[1]):
        r.append([f(), timeout_now()])
finally:
    frappe.db.sql("set session max_statement_time = default")
r''', "run"),
 ("qa5c O17 work before a timeout is kept", '''
ins("M5 Note", "q5c-n7", note="q5c")
frappe.flags.qa5c_slow = True
[oc([FL]), frappe.db.exists("M5 Note", "q5c-n7")]''', "run"),
 ("qa5c O18 one count too slow", '''
c = second_conn()
try:
    c.cursor().execute("lock tables `tabM5 Form Exempt` write")   # no other case of this transaction may have read it
    r = [oc([FL, FX]), timeout_now()]
finally:
    c.close()
r''', "run"),
 ("qa5c O19 permissions of the document", '[oc([FL], name=n, user=u) for n, u in (("q5c-denied", CLERK), ("q5c-f1", OTHER), ("q5c-f1", "Guest"), ("q5c-nope", CLERK), ("q5c-nope", OTHER))]', "run"),
 ("qa5c O20 other kinds of documents", '[oc(dt="M5 Order", name="q5c-nope"), oc(dt="M5 Settings", name="M5 Settings"), oc(dt="M5 Auto Doc", name=900001), oc(dt="M5 Perm Doc", name="d-a")]', "run"),
 ("qa5c O21 open count follows the user's config", '''
forget_hash("notification_config")
try:
    r = [oc([FL], user=u) for u in ("Administrator", CLERK)]
finally:
    forget_hash("notification_config")
r''', "run"),
]
SETUP = {k: SETUP_COUNT for k, *_ in COUNTS}
# this one must not touch M5 Form Exempt before the other connection locks it: a metadata lock would block it
SETUP["qa5c O18 one count too slow"] = SETUP_COUNT.replace('ins(FX, "q5c-x1", title="q5c-x1", form_doc="q5c-f1")', 'frappe.db.sql("set session lock_wait_timeout=10")')
COLD_WARM |= {"qa5c O1 A every link"}
ALL_STATEMENTS |= {"qa5c O1 A every link", "qa5c O12 C one refused DocType fails the call", "qa5c O15 timeout in the timeline"}
LIFECYCLE |= {k for k, *_ in COUNTS} - ALL_STATEMENTS


BULK5C = [
 ("qa5c B1 C update", 'bulk5c(CLERK, FD, ["q5c-f1", "q5c-f2"], "update", {"subject": "q5c up"})', "run"),
 ("qa5c B2 C submit drafts", 'bulk5c(CLERK, FS, ["q5c-s1", "q5c-s2"], setup=drafts5c("q5c-s1", "q5c-s2"))', "run"),
 ("qa5c B3 C cancel", 'bulk5c(CLERK, FS, ["q5c-s1"], "cancel", setup=drafts5c("q5c-s1", docstatus=1))', "run"),
 ("qa5c B4 cancel blocked by a link", 'bulk5c("Administrator", FS, ["q5c-s1", "q5c-s2"], "cancel", setup=lambda: (drafts5c("q5c-s1", docstatus=1)(), drafts5c("q5c-s2", docstatus=1, parent_submit="q5c-s1")()))', "run"),
 ("qa5c B5 unknown action", '[bulk5c(CLERK, FD, ["q5c-f1"], a, {"subject": "q5c x"}) for a in ("delete", "", "Submit", "discard")]', "run"),
 ("qa5c B6 wrong docstatus", 'bulk5c(CLERK, FS, ["q5c-s1", "q5c-s2"], "submit", setup=lambda: (drafts5c("q5c-s1", docstatus=1)(), drafts5c("q5c-s2")()))', "run"),
 ("qa5c B7 update a cancelled document", 'bulk5c(CLERK, FS, ["q5c-s1"], "update", {"amount": 5}, setup=drafts5c("q5c-s1", docstatus=2), read=(FS, "amount"))', "run"),
 ("qa5c B8 the middle document fails", '''
bulk5c("Administrator", FD, ["q5c-f1", "q5c-f2", "q5c-denied"], "update", {"subject": "q5c mid"}, setup=lambda: setattr(frappe.flags, "qa5c_event",
    lambda doc, method: frappe.throw("q5c blocked", title="Q5C") if doc.name == "q5c-f2" and method == "on_update" else None))''', "run"),
 ("qa5c B9 a missing name in the middle", 'bulk5c("Administrator", FD, ["q5c-f1", "q5c-nope", "q5c-f2"], "update", {"subject": "q5c part"})', "run"),
 ("qa5c B10 C field above the user's permission level", 'bulk5c(CLERK, FD, ["q5c-f1"], "update", {"secret": "stolen", "phone": "999", "subject": "q5c ok"}, read=(FD, "secret", "phone", "subject"))', "run"),
 ("qa5c B11 data changes the name", 'bulk5c(CLERK, FD, ["q5c-f1"], "update", {"name": "q5c-f2", "subject": "q5c renamed"})', "run"),
 ("qa5c B12 data changes the docstatus", '[bulk5c(u, FS, ["q5c-s1"], "update", {"docstatus": v}, setup=drafts5c("q5c-s1")) for u, v in ((CLERK, 1), (CLERK, 2), ("Administrator", "1"))]', "run"),
 ("qa5c B13 C data changes the owner", 'bulk5c(CLERK, FD, ["q5c-f1"], "update", {"owner": CLERK, "creation": "2020-01-01", "doctype": "User", "flags": {"ignore_permissions": 1}}, read=(FD, "owner", "creation"))', "run"),
 ("qa5c B14 child table updates", '''
[bulk5c(u, FD, ["q5c-f1"], "update", {"child_table_updates": {FI: {"qty": 42, "cost": 99, "q5c_gone": 1}, "M5 Nope Item": {"a": 1}}}, read=(FI, "qty", "cost")) for u in (CLERK, "Administrator")]''', "run"),
 ("qa5c B15 data, each form", '[bulk5c(CLERK, FD, ["q5c-f1"], "update", v)[:4] for v in (json.dumps({"subject": "q5c js"}), "", None, "null", "{}", "[1]", "junk", json.dumps("text"))]', "run"),
 ("qa5c B16 docnames, each form", '[bulk5c(CLERK, FD, v, "update", {"subject": "q5c dn"})[:4] for v in ("[]", [], json.dumps(["q5c-f1"]), json.dumps("q5c-f1"), "q5c-f1", "null", "5", json.dumps({"q5c-f2": 1}), ["q5c-f1", "q5c-f1"])]', "run"),
 ("qa5c B17 19, 20, 500 and 501 names", '''
r = []
for n in (19, 20, 500, 501):
    x = bulk5c("Administrator", FD, [f"q5c-n{i}" for i in range(n)], "update", {"subject": "x"}, task_id="q5c-t")
    r.append([n, x[0], x[1], [[j["func_name"], j["origin"], j["timeout"], j["kwargs"].get("job_name"), j["kwargs"].get("user"), sorted(j["inner"])] for j in x[6]]])
r''', "run"),
 ("qa5c B18 submit with the scheduler on", '''
def go():
    return bulk5c(CLERK, FS, ["q5c-s1", "q5c-s2"], "submit", setup=lambda: (drafts5c("q5c-s1", "q5c-s2")(), ins("Submission Queue", "q5c-sq", status="Queued", ref_doctype=FS, ref_docname="q5c-s2")))
setting5c("enable_scheduler", "1", go)''', "run"),
 ("qa5c B19 no permission at all", '[bulk5c(u, dt, [n], a, {"subject": "q5c no"} if a == "update" else None, setup=(lambda: ins(FX, "q5c-x1", title="q5c-x1"))) for u, dt, n, a in ((CLERK, FD, "q5c-denied", "update"), (OTHER, FD, "q5c-f1", "update"), (CLERK, FX, "q5c-x1", "submit"))]', "run"),
 ("qa5c B20 progress room", '[bulk5c("Administrator", FD, ["q5c-f1", "q5c-f2"], "update", {"subject": "q5c pr"}, task_id=t)[2] for t in (None, "q5c-task")]', "run"),
 ("qa5c B21 validation reaches save", 'bulk5c(CLERK, FD, ["q5c-f1"], "update", {"order": "q5c-no-order", "state": "Nope"})', "run"),
]
LIFECYCLE |= {k for k, *_ in BULK5C}
SETUP |= {k: "assert_clean5c()" for k, *_ in BULK5C}


COMMITTED = [
 ("qa5c C1 view and seen after the response", 'try:\n    r = as_user(CLERK, lambda: deferred(lambda: gd(FD, "q5c-f1", CLERK)["docinfo"][1]["views"]))\nfinally:\n    wipe5c()\nr', "run"),
 ("qa5c C2 docinfo fails, the view is still written", 'try:\n    r = deferred(lambda: gd(FD, "q5c-fail")["result"])\nfinally:\n    wipe5c()\nr', "run"),
 ("qa5c C3 one callback fails, the next still runs", '''
from frappe.database.utils import commit_after_response
def go():
    commit_after_response(lambda: (ins("M5 Note", "q5c-n1", note="q5c"), frappe.throw("q5c callback")))
    return gd(FD, "q5c-f1", CLERK)["result"]
try:
    r = [as_user(CLERK, lambda: deferred(go)), frappe.db.exists("M5 Note", "q5c-n1")]
finally:
    wipe5c()
r''', "run"),
 ("qa5c C4 the view log's own hook fails", '''
def act(doc, method):
    if doc.doctype == "View Log" and method == "after_insert":
        frappe.throw("q5c view hook")
frappe.flags.qa5c_event = act
try:
    r = as_user(CLERK, lambda: deferred(lambda: gd(FD, "q5c-f1", CLERK)["result"]))
finally:
    frappe.flags.pop("qa5c_event", None)
    wipe5c()
r''', "run"),
 ("qa5c C5 cancel-all job on the queue, twice", '''
from frappe.desk.form.linked_with import cancel_all_linked_docs as f
docs = [{"doctype": SL, "name": f"q5c-q{i}", "docstatus": 1} for i in range(51)]
want = "linked_docs_" + hashlib.sha256(str(("cancel", "M5 Order", "q5c-o1")).encode()).hexdigest()[:16]
def go():
    return as_user(CLERK, lambda: [f(docs, root_doctype="M5 Order", root_name="q5c-o1") for i in range(2)])
r = committed5c(lambda: [go(), [j.split("||")[1] == want for j in queue_ids("long")]])
r''', "run"),
 ("qa5c C6 discovery job run from the queue", '''
from rq.job import Job
import redis
from frappe.desk.form.linked_with import cancel_all_linked_docs as f
before = all_jobs()
try:
    tree5c()
    f(None, root_doctype="M5 Order", root_name="q5c-o1")
    frappe.db.commit()
    c = redis.Redis.from_url(frappe.conf.redis_queue)
    jobs = [Job.fetch(j, connection=c) for j in queue_ids("long") if j not in before]
    kw = [j.kwargs["kwargs"] for j in jobs]
    ran = [out(lambda: frappe.get_attr("frappe.desk.form.linked_with.process_linked_docs_in_background")(**k)) for k in kw]
    frappe.db.commit()
    r = [len(jobs), ran, ds(*ALL5C), jobs_since(before, ("default",))]
finally:
    wipe5c(before)
r''', "run"),
 ("qa5c C7 bulk job payload", '''
from frappe.desk.doctype.bulk_update.bulk_update import submit_cancel_or_update_docs as f
committed5c(lambda: as_user(CLERK, lambda: f(FD, [f"q5c-n{i}" for i in range(20)], "update", {"subject": "x"}, "q5c-task")))''', "run"),
 ("qa5c C8 bulk job run with a missing name", '''
from frappe.desk.doctype.bulk_update.bulk_update import _bulk_action
saved = form5c()
try:
    r = out(lambda: _bulk_action(FD, ["q5c-f1", "q5c-nope", "q5c-f2"], "update", {"subject": "q5c job"}))
    frappe.db.rollback()
    r = [r, frappe.db.sql("select name, subject from `tabM5 Form Doc` where name in ('q5c-f1', 'q5c-f2') order by name")]
finally:
    restore_form5c(saved)
    wipe5c()
r''', "run"),
 ("qa5c C9 realtime of a cancel-all", 'tree5c()\nfrappe.db.commit()\ncommitted5c(lambda: cancel5c(linked()["docs"])[1])', "run"),
 ("qa5c C10 blocked cancel-all publishes nothing late", '''
tree5c()
frappe.db.commit()
from frappe.desk.form.linked_with import process_linked_docs_in_background as job
committed5c(lambda: [job(items5c("a"), "cancel"), ds(*ALL5C)][1])''', "run"),
 ("qa5c C11 nothing left", '[{k: v for k, v in trail5c().items() if v}, changed5c(), sorted(all_jobs()), sorted(k.decode().split("|", 1)[1] for k in rraw().scan_iter(f"{frappe.conf.db_name}|insert_queue_for_*")), sorted(__import__("os").listdir(frappe.get_site_path("locks"))) if __import__("os").path.exists(frappe.get_site_path("locks")) else []]', "run"),
]
LIFECYCLE |= {k for k, *_ in COMMITTED}
# C11 too: what both sides leave behind is the same on both, so only the assertion shows it.
SETUP |= {k: "assert_clean5c()" for k, *_ in COMMITTED}
