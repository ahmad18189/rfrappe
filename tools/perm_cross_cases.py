"""The cases of tools/perm-cross (BOT-03 batch 6a), whose docstring explains the steps: `W` writes, `X` reads."""

PRE = '''
import json, pickle, redis
from frappe import defaults as D
CLERK, CLERK2, OTHER = "m5-clerk@example.com", "m5-clerk2@example.com", "m5-other@example.com"
raw = redis.Redis.from_url(frappe.conf.redis_cache)
def key(k): return f"{frappe.conf.db_name}|{k}"
def as_(user, fn):
    frappe.set_user(user)
    frappe.local.message_log = []
    try:
        return fn()
    except Exception as e:
        return [type(e).__name__, str(e)]
    finally:
        frappe.set_user("Administrator")
def defaults(k="q6a_x"):
    """What every reader says of the key."""
    return [D.get_user_default(k, CLERK), D.get_user_default_as_list(k, CLERK), as_(CLERK, lambda: D.get_user_default(k)), as_(OTHER, lambda: D.get_user_default(k)),
        D.get_global_default(k), frappe.db.get_default(k), frappe.db.get_global(k), as_(CLERK, lambda: D.get_defaults().get(k))]
def entry(*parents, k="q6a_x"):
    """The shared entries as they are in Redis: missing, or the key's value in them."""
    values = [raw.get(key(f"defaults::{p}")) for p in parents]
    return ["none" if v is None else pickle.loads(v).get(k) for v in values]
from frappe import permissions as PM, share as SH
from frappe.core.doctype.user_permission import user_permission as UP
FOLLOW, PD, PR, OD = "m5-follow@example.com", "M5 Perm Doc", "M5 Perm Ref", "M5 Owner Doc"
def shared(user=FOLLOW):
    """What sharing own-admin lets the user do, and who it is shared with."""
    return [[frappe.has_permission(OD, p, "own-admin", user=user) for p in ("read", "write", "share")], as_(user, lambda: sorted(frappe.get_list(OD, pluck="name"))),
        SH.get_shared(OD, user), sorted([d.user or "everyone", d.read, d.write, d.share] for d in SH.get_users(OD, "own-admin"))]
def ruled(user=FOLLOW):
    """The user's rules, what follows from them, and whether their shared entry was there."""
    there = raw.hexists(key("user_permissions"), user)
    return [there, PM.get_user_permissions(user), as_(user, UP.get_current_user_permissions), D.get_user_default(PR, user), as_(user, lambda: D.get_user_default(PR)),
        as_(user, lambda: sorted(frappe.get_list(PD, pluck="name"))), frappe.has_permission(PD, "read", "d-b", user=user), UP.user_permission_exists(user, PR, "ref-a")]
def heard(fn):
    """The realtime messages fn and its commit publish: before the commit, then after it."""
    sub = redis.Redis.from_url(frappe.conf.redis_queue).pubsub(ignore_subscribe_messages=True)
    sub.subscribe("events"); sub.get_message(timeout=1)
    def take():
        out = []
        while (m := sub.get_message(timeout=0.3)):
            m = json.loads(m["data"])
            if m.get("event") == "update_user_permissions":
                out.append([m["event"], m.get("room"), m.get("message"), m.get("namespace")])
        return out
    try:
        fn(); before = take(); frappe.db.commit(); return [before, take()]
    finally:
        sub.close()
def map_(k):
    """A key of get_doctype_map as this worker's readers get it."""
    cc = getattr(frappe, "client_cache", None)
    v = raw.get(key(k))
    return [v is not None, cc.get_value(k) if cc else (None if v is None else pickle.loads(v))]
'''

# NAMES and JOBS: the rows and jobs before the first case, given by tools/perm-cross.
CLEAN = '''
for table, names in NAMES.items():
    if table in ("DefaultValue", "DocShare", "User Permission", "Comment", "Version", "Deleted Document", "Permission Log", "Notification Log", "Activity Log", "Error Log"):
        for name in frappe.db.sql(f"select name from `tab{table}`", pluck=True):
            if name not in names:
                frappe.db.sql(f"delete from `tab{table}` where name=%s", (name,))
from rq.job import Job
c = redis.Redis.from_url(frappe.conf.redis_queue)
for q in ("default", "short", "long"):
    full = f"rq:queue:{frappe.get_conf().get('bench_id')}:{q}"
    for j in c.lrange(full, 0, -1):
        if j.decode() not in JOBS:
            c.lrem(full, 0, j); Job.fetch(j.decode(), connection=c).delete()
frappe.db.commit(); frappe.clear_cache()
out(v=1)
'''

R = ("X", "out(v=defaults())")
S = ("X", "out(v=shared())")
U = ("X", "out(v=ruled())")
MAPS = '("assignment_rule_map::Q6A", "assignment_rule_map::Q6A Two", "document_naming_rule_map::Q6A")'
M = ("X", f"out(v=[map_(k) for k in {MAPS}])")
FOR = '{"user": FOLLOW, "doctype": PR, "docname": "ref-a", "is_default": 0, "hide_descendants": 0, '


def w(code):
	return ("W", f"r = {code}\nfrappe.db.commit(); out(v=r)")


CASES = [
	("b6a X a user's default", [R, w('D.set_user_default("q6a_x", "one", CLERK)'), R, w('D.set_user_default("q6a_x", "two", CLERK)'), R,
		w('D.set_user_default("q6a_x", "two", CLERK)'), R, w("D.clear_user_default('q6a_x', CLERK)"), R]),
	("b6a X a user's list", [R, w('[D.add_user_default("q6a_x", v, CLERK) for v in ("a", "b", "a")]'), R, w('D.clear_default("q6a_x", value="a")'), R, w('D.set_default("q6a_x", None, CLERK)'), R]),
	("b6a X a site default", [R, w('D.set_global_default("q6a_x", 1)'), R, w('frappe.db.set_default("q6a_x", "2")'), R, w('D.add_global_default("q6a_x", "3")'), R, w('D.clear_default("q6a_x")'), R]),
	("b6a X a value of __global", [R, w('frappe.db.set_global("q6a_x", "g")'), R, w('D.clear_default("q6a_x", parent="__global")'), R]),
	("b6a X the site's value and the user's", [w('[D.set_global_default("q6a_x", "site"), D.set_user_default("q6a_x", "mine", CLERK)]'), R, w('D.clear_default("q6a_x", parent=CLERK)'), R, w('D.clear_default(name=frappe.db.get_value("DefaultValue", {"defkey": "q6a_x"}))'), R]),
	("b6a X a read between a write and its commit", [R, ("W", 'D.set_user_default("q6a_x", "late", CLERK); out(v=D.get_user_default("q6a_x", CLERK))', "hold"), R, ("W", "frappe.db.commit(); out(v=1)"), R,
		("X", 'out(v=entry(CLERK, "__default", "__global"))'), w('D.set_user_default("q6a_x", "later", CLERK)'), R]),
	("b6a X a write that is rolled back", [R, ("W", 'D.set_user_default("q6a_x", "never", CLERK); D.set_global_default("q6a_x", "never"); out(v=defaults())', "hold"), ("W", "frappe.db.rollback(); out(v=defaults())"), R]),
	("b6a X the entries one fills and the other reads", [("W", 'D.set_user_default("q6a_x", "v", CLERK); frappe.db.commit(); defaults(); out(v=entry(CLERK, "__default", "__global", OTHER))'),
		("X", 'out(v=[entry(CLERK), defaults()])'), ("X", 'D.clear_defaults_cache(); out(v=entry(CLERK, "__default", "__global", OTHER))'), ("W", 'out(v=[entry(CLERK), defaults()])'), ("X", 'out(v=entry(CLERK, "__default"))')]),
	("b6a X a share", [S, w('SH.add(OD, "own-admin", FOLLOW, write=1).share_name'), S, w('SH.add(OD, "own-admin", FOLLOW, share=1).share_name'), S, w('SH.add(OD, "own-admin", None, everyone=1).share_name'), S,
		w('SH.remove(OD, "own-admin", FOLLOW)'), S, w('SH.remove(OD, "own-admin", None)'), S]),
	("b6a X a share as an app gives and takes it", [S, w('SH.add(OD, "own-admin", FOLLOW, write=1, flags={"ignore_share_permission": True}).share_name'), S,
		("W", 'SH.remove(OD, "own-admin", FOLLOW, flags={"ignore_share_permission": True, "ignore_permissions": True}); out(v=shared())', "hold"), S, ("W", "frappe.db.commit(); out(v=1)"), S]),
	("b6a X a user permission", [U, w('PM.add_user_permission(PR, "ref-a", FOLLOW)'), U, U, w('PM.add_user_permission(PR, "ref-b", FOLLOW, is_default=1)'), U, w('PM.remove_user_permission(PR, "ref-a", FOLLOW)'), U,
		w('PM.add_user_permission(PR, "ref-a", FOLLOW, True, PD)'), U, w("PM.clear_user_permissions_for_doctype(PR, FOLLOW)"), U]),
	("b6a X add_user_permissions", [U, w("UP.add_user_permissions(" + FOR + '"apply_to_all_doctypes": 1, "applicable_doctypes": []})'), U,
		w("UP.add_user_permissions(" + FOR + '"apply_to_all_doctypes": 0, "applicable_doctypes": [PD, "M5 Order"]})'), U,
		w("UP.add_user_permissions(json.dumps(" + FOR + '"apply_to_all_doctypes": 0, "applicable_doctypes": ["M5 Order"]}))'), U,
		w("sorted(UP.check_applicable_doc_perm(FOLLOW, PR, 'ref-a'))"), w("UP.clear_user_permissions(FOLLOW, PR)"), U]),
	("b6a X a user permission between a write and its commit", [U, ("W", 'PM.add_user_permission(PR, "ref-a", FOLLOW); out(v=ruled())', "hold"), U, ("W", "frappe.db.commit(); out(v=1)"), U,
		("W", 'PM.remove_user_permission(PR, "ref-a", FOLLOW); out(v=ruled())', "hold"), ("W", "frappe.db.rollback(); out(v=1)"), U]),
	("b6a X the message to the browser", [("W", """out(v=[heard(f) for f in (lambda: PM.add_user_permission(PR, "ref-a", FOLLOW), lambda: PM.add_user_permission(PR, "ref-a", FOLLOW), lambda: PM.remove_user_permission(PR, "ref-a", FOLLOW),
		lambda: UP.add_user_permissions({"user": FOLLOW, "doctype": PR, "docname": "ref-b", "apply_to_all_doctypes": 0, "applicable_doctypes": [PD, "M5 Order"]}), lambda: PM.clear_user_permissions_for_doctype(PR, FOLLOW))])""")]),
	("b6a X the maps of a DocType", [("X", f"[raw.set(key(k), pickle.dumps([k], protocol=5)) for k in {MAPS}]; out(v=[map_(k) for k in {MAPS}])"), M,
		w('frappe.cache_manager.clear_doctype_map("Assignment Rule", "Q6A")'), M, w('frappe.cache_manager.clear_doctype_map("Assignment Rule")'), M, w('frappe.cache_manager.clear_doctype_map("Document Naming Rule", "Q6A")'), M]),
]
