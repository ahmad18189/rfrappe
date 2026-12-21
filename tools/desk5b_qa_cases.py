"""QA's independent batch 5b case list (internal/qa5b-cases.md in Rbench, sections 1.1-1.17),
copied verbatim: tools/desk5b_corpus.py imports these groups and adds its PRELUDE (QA's 0.3
helpers), the builder's cases and the assembly. A case changed from QA's draft says so at the
case, with the reason (and tools/desk5b_corpus.py's docstring lists them)."""

SETUP = {}
COLD_WARM = set()
ALL_STATEMENTS = set()
LIFECYCLE_QA = set()

IDENTITY = [
 ("qa5b assign_to module surface",
  'import frappe.desk.form.assign_to as m\n'
  '[sorted(n for n in ("add","_add","add_multiple","remove","_remove","remove_multiple","close","clear","close_all_assignments",'
  '"set_status","get","notify_assignment","reassign_assigned_to","is_endpoint_call","format_message_for_assign_to","DuplicateToDoError") if hasattr(m, n)),'
  ' issubclass(m.DuplicateToDoError, frappe.ValidationError), m.add.__module__, m._add.__module__,'
  ' sorted(f.__name__ for f in frappe.whitelisted if getattr(f, "__module__", "") == "frappe.desk.form.assign_to")]', "run"),
 ("qa5b get_title identity",           # notifications.py:9-13, assign_to.py:13-17
  'import frappe.desk.notifications as n, frappe.desk.form.assign_to as a\n'
  'from frappe.desk.doctype.notification_log import notification_log as l\n'
  '[n.get_title is l.get_title, a.get_title is l.get_title, n.get_title_html is l.get_title_html, a.enqueue_create_notification is l.enqueue_create_notification]', "run"),
 ("qa5b patched enqueue seen by assign_to",   # the module attribute is what _add calls: a test patch must be seen (ARC-02)
  'import frappe.desk.form.assign_to as a\nseen = []\norig = a.enqueue_create_notification\n'
  'a.enqueue_create_notification = lambda users, doc, dedupe_on=None: seen.append([users, sorted(doc)])\n'
  'try:\n  r = out(lambda: a._add({"assign_to": [CLERK], "doctype": AD, "name": "q5b-a1"}))\nfinally:\n  a.enqueue_create_notification = orig\n[r[0] and [x.owner for x in r[0]], seen]', "run"),
 ("qa5b desk module imports",
  'r = []\nfor m in ("frappe.desk.doctype.notification_log.notification_log", "frappe.desk.doctype.notification_settings.notification_settings",'
  ' "frappe.desk.doctype.tag.tag", "frappe.desk.doctype.tag_link.tag_link", "frappe.desk.doctype.todo.todo", "frappe.desk.like",'
  ' "frappe.desk.form.utils", "frappe.desk.form.document_follow", "frappe.desk.doctype.event_notifications.event_notifications"):\n'
  '  r.append([m, out(lambda: sorted(n for n in vars(__import__(m, fromlist=["x"])) if not n.startswith("__"))[:60])])\nr', "run"),
 ("qa5b controllers resolve",
  '[[dt, out(lambda: f"{frappe.get_doc({\'doctype\': dt}).__class__.__module__}.{frappe.get_doc({\'doctype\': dt}).__class__.__qualname__}")]'
  ' for dt in ("ToDo", "Notification Log", "Notification Settings", "Tag", "Tag Link", "Event Notifications", "Document Follow", "DocShare", "Comment", "File")]', "run"),
 ("qa5b whitelist flags",             # methods= of add_comment (form/utils.py:27); allow_guest none of them
  'import frappe.desk.form.utils as u, frappe.desk.like as l, frappe.desk.doctype.tag.tag as t, frappe.desk.form.assign_to as a\n'
  '[[f.__name__, f in frappe.whitelisted, f in frappe.guest_methods, sorted(frappe.allowed_http_methods_for_whitelisted_func.get(f, []))]'
  ' for f in (u.add_comment, u.update_comment, l.toggle_like, t.add_tag, t.get_tagged_docs, a.add, a.add_multiple, a.remove, a.remove_multiple, a.close)]', "run"),
]
ALL_STATEMENTS |= {"qa5b assign_to module surface", "qa5b get_title identity", "qa5b desk module imports"}

ADD = [
 ("qa5b _add A to clerk",              # clerk can read q5b-a1: no share; Assigned comment; _assign; notify job captured
  'from frappe.desk.form.assign_to import _add\n'
  'r = trace5b(lambda: captured(lambda: _add({"assign_to": [CLERK], "doctype": AD, "name": "q5b-a1", "description": "q5b d1"}))[1])\n'
  '[r, drows("q5b-a1"), mlog()]', "run"),
 ("qa5b _add A to outsider shares",    # m5-other has no access: DocShare read=1, msgprint "Shared with ...:<br><br>m5-other@example.com"
  'from frappe.desk.form.assign_to import _add\n'
  '[out(lambda: [x.owner for x in _add({"assign_to": [OTHER], "doctype": AD, "name": "q5b-a1"})]), drows("q5b-a1"), mlog()]', "run"),
 ("qa5b _add outsider sharing disabled",  # throws Missing Permission after ToDo insert (:125-132)
  'from frappe.desk.form.assign_to import _add\n'
  'with_setting("disable_document_sharing", "1", lambda: [out(lambda: _add({"assign_to": [OTHER], "doctype": AD, "name": "q5b-a1"})), drows("q5b-a1"), mlog()])', "run"),
 ("qa5b _add C outsider no share perm",   # SECURITY: clerk lacks share -> PermissionError from check_share_permission; no DocShare
  'from frappe.desk.form.assign_to import _add\n'
  'as_user(CLERK, lambda: [out(lambda: _add({"assign_to": [OTHER], "doctype": AD, "name": "q5b-a1"})), drows("q5b-a1"), mlog()])', "run"),
 ("qa5b _add C ignore_permissions outsider",  # crm_lead form as clerk: still share-checked (flags not passed)
  'from frappe.desk.form.assign_to import _add\n'
  'as_user(CLERK, lambda: [out(lambda: _add({"assign_to": [OTHER], "doctype": AD, "name": "q5b-a1"}, ignore_permissions=True)), drows("q5b-a1")])', "run"),
 ("qa5b _add C without read",          # check_permission on q5b-a2 (hook refuses clerk) -> PermissionError before any insert
  'from frappe.desk.form.assign_to import _add\n'
  'as_user(CLERK, lambda: [out(lambda: _add({"assign_to": [CLERK], "doctype": AD, "name": "q5b-a2"})), drows("q5b-a2")])', "run"),
 ("qa5b _add G appointment form",       # erpnext appointment.py:377-382: Guest, ignore_permissions, agent shared first with ignore_share_permission
  'from frappe.desk.form.assign_to import _add\nfrom frappe.share import add_docshare\n'
  'def go():\n  add_docshare(AD, "q5b-a1", OTHER, flags={"ignore_share_permission": True})\n'
  '  return _add({"doctype": AD, "name": "q5b-a1", "assign_to": [OTHER]}, ignore_permissions=True)\n'
  'as_user("Guest", lambda: [out(lambda: [x.owner for x in go()]), drows("q5b-a1"), mlog()])', "run"),
 ("qa5b _add G outsider not shared",    # Guest, ignore_permissions, assignee without access: check_share_permission as Guest -> PermissionError
  'from frappe.desk.form.assign_to import _add\n'
  'as_user("Guest", lambda: [out(lambda: _add({"doctype": AD, "name": "q5b-a1", "assign_to": [OTHER]}, ignore_permissions=True)), drows("q5b-a1")])', "run"),
 ("qa5b _add duplicate",                # second call: "Already in the following Users ToDo list"; one ToDo
  'from frappe.desk.form.assign_to import _add\n'
  'a = {"assign_to": [CLERK], "doctype": AD, "name": "q5b-a1"}\n_add(dict(a)); frappe.local.message_log = []\n'
  '[out(lambda: [x.owner for x in _add(dict(a))]), mlog(), len(drows("q5b-a1")["todo"])]', "run"),
 ("qa5b _add two users one call",       # loop: second user sees the mutated default description (:97-100)
  'from frappe.desk.form.assign_to import _add\na = {"assign_to": [CLERK, FOLLOW], "doctype": AD, "name": "q5b-a1"}\n'
  '[out(lambda: [x.owner for x in _add(a)]), a.get("description"), drows("q5b-a1")["todo"]]', "run"),
 ("qa5b _add descriptions",             # "", "<p> </p>", "<img src=x>", "<b>t</b>": strip_html / "<img" test
  'from frappe.desk.form.assign_to import _add\nr = []\n'
  'for i, d in enumerate(["", "<p> </p>", "<img src=x>", "<b>q5b</b>"]):\n'
  '  a = {"assign_to": [CLERK], "doctype": AD, "name": f"q5b-a{1 + i % 3}", "description": d}\n'
  '  frappe.db.sql("delete from tabToDo where reference_name=%s", a["name"])\n'
  '  _add(a); r.append([d, a["description"], frappe.db.get_value("ToDo", {"reference_name": a["name"]}, "description")])\nr', "run"),
 ("qa5b _add assigned_to field",        # set_value assigned_to (update_modified True: modified moves)
  'from frappe.desk.form.assign_to import _add\n_add({"assign_to": [CLERK], "doctype": AD, "name": "q5b-a3"})\ndrows("q5b-a3")["ref"]', "run"),
 ("qa5b _add self assignment",          # notify_assignment returns for assigned_by == allocated_to; ToDo comment "self assigned"
  'from frappe.desk.form.assign_to import _add\n'
  'as_user(CLERK, lambda: [captured(lambda: _add({"assign_to": [CLERK], "doctype": AD, "name": "q5b-a1"}))[1], drows("q5b-a1")["comment"]])', "run"),
 ("qa5b _add disabled assignee",        # ToDo inserted, notify skipped (enabled 0, :317)
  'from frappe.desk.form.assign_to import _add\n[captured(lambda: _add({"assign_to": [DISABLED], "doctype": AD, "name": "q5b-a1"}))[1], drows("q5b-a1")["todo"]]', "run"),
 ("qa5b _add missing user",             # ToDo Link validation on allocated_to: LinkValidationError
  'from frappe.desk.form.assign_to import _add\n[out(lambda: _add({"assign_to": ["nobody@example.com"], "doctype": AD, "name": "q5b-a1"})), drows("q5b-a1")["todo"], mlog()]', "run"),
 ("qa5b _add Guest assignee",           # Guest exists: DocShare to Guest; notification for Guest
  'from frappe.desk.form.assign_to import _add\n[out(lambda: [x.owner for x in _add({"assign_to": ["Guest"], "doctype": AD, "name": "q5b-a1"})]), drows("q5b-a1")["share"]]', "run"),
 ("qa5b _add assign_to forms",          # parse_json on list, JSON string, None, plain string (orjson error), dict
  'from frappe.desk.form.assign_to import _add\n'
  '[[repr(v), out(lambda: [x.owner for x in _add({"assign_to": v, "doctype": AD, "name": "q5b-a1"})])] for v in'
  ' ([CLERK], json.dumps([CLERK]), None, CLERK, {"a": 1}, [])]', "run"),
 ("qa5b _add missing reference",        # get_doc(...).check_permission raises DoesNotExistError before insert; ignore_permissions: ToDo inserted then get_doc fails
  'from frappe.desk.form.assign_to import _add\n'
  '[out(lambda: _add({"assign_to": [CLERK], "doctype": AD, "name": "q5b-nope"})), out(lambda: _add({"assign_to": [CLERK], "doctype": AD, "name": "q5b-nope"}, ignore_permissions=True)),'
  ' frappe.db.sql("select count(*) from tabToDo where reference_name=%s", "q5b-nope")]', "run"),
 ("qa5b _add single",                   # set_single_value _assign (todo.py:107-113); Single has no assigned_to field
  'from frappe.desk.form.assign_to import _add\n[out(lambda: [x.owner for x in _add({"assign_to": [CLERK], "doctype": AS, "name": AS})]), drows(AS, AS)]', "run"),
 ("qa5b _add follow",                   # m5-follow: follow_assigned_documents -> Document Follow + toast "Following document q5b-a1"
  'from frappe.desk.form.assign_to import _add\n_add({"assign_to": [FOLLOW], "doctype": AD, "name": "q5b-a1"})\n[drows("q5b-a1")["follow"], mlog()]', "run"),
 ("qa5b _add follow untracked",          # M5 Plain Doc: toast "Can't follow since changes are not tracked." and no row
  'from frappe.desk.form.assign_to import _add\n_add({"assign_to": [FOLLOW], "doctype": PLAIN, "name": "q5b-p1"})\n[drows("q5b-p1", PLAIN)["follow"], mlog()]', "run"),
 ("qa5b _add extra keys",               # priority, date, assigned_by, assignment_rule honoured; notify / bulk_assign / re_assign ignored (hrms form)
  'from frappe.desk.form.assign_to import _add\n'
  '_add({"assign_to": [CLERK], "doctype": AD, "name": "q5b-a1", "priority": "High", "date": "2026-12-31", "assigned_by": FOLLOW, "notify": 1, "bulk_assign": True})\n'
  'frappe.db.sql("select priority, `date`, assigned_by, assignment_rule from tabToDo where reference_name=%s", "q5b-a1", as_dict=True)', "run"),
 ("qa5b _add hooks order",              # controller validate -> doc_events validate -> ... after_insert -> on_update; Comment insert nested
  'from frappe.desk.form.assign_to import _add\ntrace5b(lambda: _add({"assign_to": [OTHER], "doctype": AD, "name": "q5b-a1"}) and None)', "run"),
 ("qa5b _add cold",                     # cold+warm: User reads (follow flag, full_name, language), System Settings, user_permissions
  'from frappe.desk.form.assign_to import _add\n[out(lambda: [x.owner for x in _add({"assign_to": [OTHER, FOLLOW], "doctype": AD, "name": "q5b-a1"})]), mlog()]', "run"),
]
SETUP.update({k: "cold5b()" for k in ("qa5b _add cold", "qa5b _add A to clerk", "qa5b _add C outsider no share perm")})
COLD_WARM |= {"qa5b _add cold", "qa5b _add A to clerk", "qa5b _add C outsider no share perm"}
LIFECYCLE_QA |= {label for label, _, _ in ADD}

ADD_PUBLIC = [
 ("qa5b add python call no validate",     # no request: validate_assignees False -> clerk2 may assign m5-other (hidden by User Permission)
  'from frappe.desk.form.assign_to import add\nas_user(CLERK2, lambda: [out(lambda: add({"assign_to": [FOLLOW, OTHER], "doctype": AD, "name": "q5b-a1"})), drows("q5b-a1")["todo"]])', "run"),
 ("qa5b add inside other endpoint",       # request path /api/method/frappe.client.save: still not the endpoint
  'from frappe.desk.form.assign_to import add\n'
  'as_user(CLERK2, lambda: at_path("/api/method/frappe.client.save", lambda: [x.owner for x in add({"assign_to": [OTHER], "doctype": AD, "name": "q5b-a1"})]))', "run"),
 ("qa5b add as endpoint path",            # path matches -> validate_user_access -> LinkValidationError "Could not find Allocated To: m5-other@example.com"
  'from frappe.desk.form.assign_to import add\n'
  'as_user(CLERK2, lambda: [at_path("/api/method/frappe.desk.form.assign_to.add/", lambda: add({"assign_to": [OTHER], "doctype": AD, "name": "q5b-a1"})), drows("q5b-a1")["todo"]])', "run"),
 ("qa5b add as endpoint cmd",             # form_dict.cmd branch (path "/"): RPC through cmd is batch-5a deviation 25 over HTTP; here direct
  'from frappe.desk.form.assign_to import add\n'
  'as_user(CLERK2, lambda: at_path("/", lambda: add({"assign_to": [OTHER], "doctype": AD, "name": "q5b-a1"}), form={"cmd": "frappe.desk.form.assign_to.add"}))', "run"),
 ("qa5b add v2 path",                     # /api/v2/method/<name>: last segment matches too
  'from frappe.desk.form.assign_to import add\n'
  'as_user(CLERK2, lambda: at_path("/api/v2/method/frappe.desk.form.assign_to.add", lambda: add({"assign_to": [FOLLOW], "doctype": AD, "name": "q5b-a1"})))', "run"),
 ("qa5b add form_dict fallback",          # add() with no args reads form_dict and mutates it
  'from frappe.desk.form.assign_to import add\n'
  'as_user("Administrator", lambda: at_path("/api/method/frappe.desk.form.assign_to.add", lambda: [[x.owner for x in add()], dict(frappe.local.form_dict)],'
  ' form={"doctype": AD, "name": "q5b-a1", "assign_to": json.dumps([CLERK]), "cmd": "frappe.desk.form.assign_to.add"}))', "run"),
]
LIFECYCLE_QA |= {label for label, _, _ in ADD_PUBLIC}

ADD_MULTIPLE = [
 ("qa5b add_multiple two names",          # json.loads(args["name"]); validate_assignees=True even without a request
  'from frappe.desk.form.assign_to import add_multiple\na = {"doctype": AD, "name": json.dumps(["q5b-a1", "q5b-a3"]), "assign_to": [CLERK], "bulk_assign": True, "re_assign": True}\n'
  '[out(lambda: add_multiple(a)), a["name"], drows("q5b-a1")["todo"], drows("q5b-a3")["todo"]]', "run"),
 ("qa5b add_multiple C2 hidden user",     # validate_user_access raises on the first name: nothing inserted
  'from frappe.desk.form.assign_to import add_multiple\nas_user(CLERK2, lambda: [out(lambda: add_multiple({"doctype": AD, "name": json.dumps(["q5b-a1"]), "assign_to": [OTHER]})), drows("q5b-a1")["todo"]])', "run"),
 ("qa5b add_multiple bad name",           # name a list (not a JSON string) -> TypeError from json.loads; missing name -> KeyError
  'from frappe.desk.form.assign_to import add_multiple\n[out(lambda: add_multiple({"doctype": AD, "name": ["q5b-a1"], "assign_to": [CLERK]})), out(lambda: add_multiple({"doctype": AD, "assign_to": [CLERK]}))]', "run"),
 ("qa5b add_multiple partial failure",    # second name refused to the clerk: first ToDo stays in the transaction
  'from frappe.desk.form.assign_to import add_multiple\nas_user(CLERK, lambda: [out(lambda: add_multiple({"doctype": AD, "name": json.dumps(["q5b-a1", "q5b-a2"]), "assign_to": [CLERK]})),'
  ' drows("q5b-a1")["todo"], drows("q5b-a2")["todo"]])', "run"),
]
LIFECYCLE_QA |= {label for label, _, _ in ADD_MULTIPLE}

SET_STATUS = [
 ("qa5b remove only assignee",          # Assignment Completed comment "Assignment of M5 Clerk removed by Administrator"; _assign ""; assigned_to None
  'from frappe.desk.form.assign_to import _add, remove\n_add({"assign_to": [CLERK], "doctype": AD, "name": "q5b-a3"})\nfrappe.local.message_log = []\n'
  '[captured(lambda: remove(AD, "q5b-a3", CLERK))[1], drows("q5b-a3")]', "run"),
 ("qa5b remove reassigns oldest",       # assigned_to moves to the oldest open assignee (creation asc, :268-279)
  'from frappe.desk.form.assign_to import _add, remove\n'
  'for u in (CLERK, FOLLOW, OTHER):\n  _add({"assign_to": [u], "doctype": AD, "name": "q5b-a3"})\n'
  'frappe.db.set_value(AD, "q5b-a3", "assigned_to", OTHER)\n[[x.owner for x in remove(AD, "q5b-a3", OTHER)], drows("q5b-a3")["ref"]]', "run"),
 ("qa5b remove self",                   # clerk removes own: "M5 Clerk removed their assignment."
  'from frappe.desk.form.assign_to import _add, remove\n_add({"assign_to": [CLERK], "doctype": AD, "name": "q5b-a1"})\n'
  'as_user(CLERK, lambda: [out(lambda: remove(AD, "q5b-a1", CLERK)), drows("q5b-a1")["comment"]])', "run"),
 ("qa5b remove C someone else",          # read is enough to cancel another user's ToDo (set_status checks read only)
  'from frappe.desk.form.assign_to import _add, remove\n_add({"assign_to": [FOLLOW], "doctype": AD, "name": "q5b-a1"})\n'
  'as_user(CLERK, lambda: [out(lambda: remove(AD, "q5b-a1", FOLLOW)), drows("q5b-a1")["todo"]])', "run"),
 ("qa5b remove C without read",          # PermissionError before the ToDo lookup
  'from frappe.desk.form.assign_to import remove\nas_user(CLERK, lambda: out(lambda: remove(AD, "q5b-a2", CLERK)))', "run"),
 ("qa5b remove not assigned",            # no todo: still reassign_assigned_to; returns get()
  'from frappe.desk.form.assign_to import remove\nfrappe.db.set_value(AD, "q5b-a3", "assigned_to", CLERK)\n[out(lambda: remove(AD, "q5b-a3", CLERK)), drows("q5b-a3")["ref"]]', "run"),
 ("qa5b remove missing reference",        # DoesNotExistError from check_permission (outside the try)
  'from frappe.desk.form.assign_to import remove\nout(lambda: remove(AD, "q5b-nope", CLERK))', "run"),
 ("qa5b set_status crm form",             # set_status(..., todo=None, assign_to=a, status="Cancelled"); status != status lookup
  'from frappe.desk.form.assign_to import _add, set_status\n_add({"assign_to": [CLERK], "doctype": AD, "name": "q5b-a1"})\n'
  '[[x.owner for x in set_status(AD, "q5b-a1", todo=None, assign_to=CLERK, status="Cancelled")], [x.owner for x in set_status(AD, "q5b-a1", assign_to=CLERK, status="Open")], drows("q5b-a1")["todo"], drows("q5b-a1")["version"]]', "run"),
 ("qa5b close not assignee",              # route-only check (:223-224)
  'from frappe.desk.form.assign_to import _add, close\n_add({"assign_to": [FOLLOW], "doctype": AD, "name": "q5b-a1"})\n'
  '[as_user(CLERK, lambda: out(lambda: close(AD, "q5b-a1", FOLLOW))), as_user(FOLLOW, lambda: out(lambda: [x.owner for x in close(AD, "q5b-a1", FOLLOW)])), drows("q5b-a1")["todo"]]', "run"),
]
LIFECYCLE_QA |= {label for label, _, _ in SET_STATUS}

CLOSE_CLEAR = [
 ("qa5b close_all two open one cancelled",  # only not Cancelled/Closed rows; returns True
  'from frappe.desk.form.assign_to import _add, remove, close_all_assignments\n'
  'for u in (CLERK, FOLLOW, OTHER):\n  _add({"assign_to": [u], "doctype": AD, "name": "q5b-a1"})\nremove(AD, "q5b-a1", OTHER)\n'
  '[close_all_assignments(AD, "q5b-a1", ignore_permissions=True), drows("q5b-a1")["todo"], drows("q5b-a1")["comment"]]', "run"),
 ("qa5b close_all none",
  'from frappe.desk.form.assign_to import close_all_assignments, clear\n[close_all_assignments(AD, "q5b-a1"), clear(AD, "q5b-a1")]', "run"),
 ("qa5b clear all statuses",               # every ToDo of the reference, Closed ones too, become Cancelled
  'from frappe.desk.form.assign_to import _add, close_all_assignments, clear\n_add({"assign_to": [CLERK, FOLLOW], "doctype": AD, "name": "q5b-a1"})\n'
  'close_all_assignments(AD, "q5b-a1", ignore_permissions=True)\n[clear(AD, "q5b-a1", ignore_permissions=True), drows("q5b-a1")["todo"]]', "run"),
 ("qa5b clear deleted reference",          # ORPHAN: reference gone; ToDo saved, DoesNotExistError in on_update swallowed (0.1)
  'from frappe.desk.form.assign_to import _add, clear\n_add({"assign_to": [CLERK], "doctype": AD, "name": "q5b-a3"})\n'
  'frappe.db.sql("delete from `tabM5 Assign Doc` where name=%s", "q5b-a3")\n'
  '[out(lambda: clear(AD, "q5b-a3", ignore_permissions=True)), frappe.db.sql("select status from tabToDo where reference_name=%s", "q5b-a3"), drows("q5b-a3")["comment"], mlog()]', "run"),
 ("qa5b close_all C without read",         # ignore_permissions False -> PermissionError on the first row
  'from frappe.desk.form.assign_to import _add, close_all_assignments\n_add({"assign_to": [CLERK], "doctype": AD, "name": "q5b-a2"})\nas_user(CLERK, lambda: out(lambda: close_all_assignments(AD, "q5b-a2")))', "run"),
 ("qa5b clear single",
  'from frappe.desk.form.assign_to import _add, clear\n_add({"assign_to": [CLERK], "doctype": AS, "name": AS})\n[clear(AS, AS, ignore_permissions=True), drows(AS, AS)]', "run"),
]
LIFECYCLE_QA |= {label for label, _, _ in CLOSE_CLEAR}

REMOVE_MULTIPLE = [
 ("qa5b remove_multiple",                  # get() limit=5: a sixth assignee survives
  'from frappe.desk.form.assign_to import _add, remove_multiple\n'
  'for u in (CLERK, FOLLOW, OTHER, OFF, NOMENTION, CLERK2):\n  _add({"assign_to": [u], "doctype": AD, "name": "q5b-a1"})\n'
  '[remove_multiple(AD, json.dumps(["q5b-a1", "q5b-nope"])), [t["status"] for t in drows("q5b-a1")["todo"]]]', "run"),
 ("qa5b remove_multiple ignore_permissions dropped",   # frappe.call pops ignore_permissions (frappe:frappe/__init__.py:1208-1210)
  'from frappe.desk.form.assign_to import _add\n_add({"assign_to": [CLERK], "doctype": AD, "name": "q5b-a2"})\n'
  'as_user(CLERK, lambda: out(lambda: frappe.call("frappe.desk.form.assign_to.remove_multiple", doctype=AD, names=json.dumps(["q5b-a2"]), ignore_permissions=True)))', "run"),
 ("qa5b remove_multiple names list",       # names a list, direct call: json.loads TypeError (no type validation outside a request)
  'from frappe.desk.form.assign_to import remove_multiple\nout(lambda: remove_multiple(AD, ["q5b-a1"]))', "run"),
]
LIFECYCLE_QA |= {label for label, _, _ in REMOVE_MULTIPLE}

ENQUEUE = [
 ("qa5b enqueue captured list",            # frappe.enqueue args: dotted string, doc frappe._dict, users, now=False, enqueue_after_commit=True
  'from frappe.desk.doctype.notification_log.notification_log import enqueue_create_notification as e\n'
  'r = captured(lambda: e([CLERK, OTHER, CLERK], {"type": "Alert", "document_type": AD, "document_name": "q5b-a1", "subject": "q5b s", "from_user": "Administrator"}))[1]\n'
  '[[m, a, {k: (sorted(v) if k == "users" else [type(v).__module__ + "." + type(v).__qualname__, sorted(v.items())] if k == "doc" else v) for k, v in kw.items()}] for m, a, kw in r]', "run"),
 ("qa5b enqueue comma string",             # "a, b,,c" -> stripped, empties dropped
  'from frappe.desk.doctype.notification_log.notification_log import enqueue_create_notification as e\n'
  '[sorted(kw["users"]) for _, _, kw in captured(lambda: e(f" {CLERK}, ,{OTHER} ,", {"type": "Alert", "subject": "q5b"}))[1]]', "run"),
 ("qa5b enqueue dedupe_on",                # doc.dedupe_on set on the _dict
  'from frappe.desk.doctype.notification_log.notification_log import enqueue_create_notification as e\n'
  '[sorted(kw["doc"].items()) for _, _, kw in captured(lambda: e([CLERK], {"type": "Alert", "document_name": "q5b-a1"}, dedupe_on=["document_name"]))[1]]', "run"),
 ("qa5b enqueue in_install",               # returns before enqueue
  'from frappe.desk.doctype.notification_log.notification_log import enqueue_create_notification as e\n'
  'frappe.flags.in_install = "frappe"\ntry:\n  r = captured(lambda: e([CLERK], {"type": "Alert"}))\nfinally:\n  frappe.flags.in_install = False\nr', "run"),
 ("qa5b enqueue pending without commit",   # no job on the queue before commit (after-commit callback), queue length read
  'from frappe.desk.doctype.notification_log.notification_log import enqueue_create_notification as e\n'
  'b = rq_lengths()\ne([CLERK], {"type": "Alert", "subject": "q5b pending"})\n[b == rq_lengths(), frappe.in_test]', "run"),
 ("qa5b enqueue empty users",               # [] -> still enqueued with users []
  'from frappe.desk.doctype.notification_log.notification_log import enqueue_create_notification as e\n[kw["users"] for _, _, kw in captured(lambda: e([], {"type": "Alert"}))[1]]', "run"),
 ("qa5b enqueue users None",                # None is not a str: list(set(None)) TypeError
  'from frappe.desk.doctype.notification_log.notification_log import enqueue_create_notification as e\nout(lambda: e(None, {"type": "Alert"}))', "run"),
]

MAKE_LOGS = [
 ("qa5b make_logs basic",                  # one log per enabled user with settings enabled; app resolved; settings seen=0; realtime pending
  'from frappe.desk.doctype.notification_log.notification_log import make_notification_logs as m\n'
  'trace5b(lambda: m(frappe._dict(type="Assignment", document_type=AD, document_name="q5b-a1", subject="q5b <b>s</b>", from_user="Administrator", email_content="<div>c</div>"), [CLERK, OTHER, OFF, DISABLED]))\n'
  '[drows("q5b-a1")["nlog"], frappe.db.sql("select name, seen from `tabNotification Settings` where name in %s order by name", ([CLERK, OTHER, OFF],))]', "run"),
 ("qa5b make_logs patch form names",       # Administrator's name is not its email: dropped
  'from frappe.desk.doctype.notification_log.notification_log import make_notification_logs as m\n'
  'm({"type": "Alert", "subject": "q5b patch", "document_type": AD, "document_name": "q5b-a1"}, ["Administrator", CLERK])\ndrows("q5b-a1")["nlog"]', "run"),
 ("qa5b make_logs self notify",            # for_user == from_user: skipped for Assignment, kept for Alert and QA5B Self (hook)
  'from frappe.desk.doctype.notification_log.notification_log import make_notification_logs as m\n'
  'for t in ("Assignment", "Alert", "QA5B Self"):\n  m(frappe._dict(type=t, subject=f"q5b {t}", document_type=AD, document_name="q5b-a1", from_user=CLERK), [CLERK])\ndrows("q5b-a1")["nlog"]', "run"),
 ("qa5b make_logs dedupe",                 # second call with dedupe_on skipped; dict popped
  'from frappe.desk.doctype.notification_log.notification_log import make_notification_logs as m\n'
  'd = lambda: frappe._dict(type="Alert", subject="q5b d", document_type=AD, document_name="q5b-a1", dedupe_on=["document_name", "type"])\n'
  'x = d(); m(x, [CLERK]); m(d(), [CLERK])\n["dedupe_on" in x, len(drows("q5b-a1")["nlog"])]', "run"),
 ("qa5b make_logs title subject mirror",   # before_insert: title<-subject, description<-email_content and the reverse
  'from frappe.desk.doctype.notification_log.notification_log import make_notification_logs as m\n'
  'm({"type": "Alert", "title": "q5b t", "description": "q5b d", "document_type": AD, "document_name": "q5b-a1"}, [CLERK])\n'
  'm({"type": "Alert", "subject": "q5b s2", "document_type": PLAIN, "document_name": "q5b-a1"}, [OTHER])\ndrows("q5b-a1")["nlog"]', "run"),
 ("qa5b make_logs bad type",               # type is a Link to Notification Type: LinkValidationError
  'from frappe.desk.doctype.notification_log.notification_log import make_notification_logs as m\nout(lambda: m({"type": "Nope", "subject": "q5b"}, [CLERK]))', "run"),
 # Changed from QA's draft (this case, the muted one and "alert skips email"): each drops
 # frappe.local.outgoing_email_account at the end. EmailAccount.find_outgoing keeps the account it
 # found there for the process (cache_email_account, frappe:frappe/email/doctype/email_account/
 # email_account.py:32-54), and the rolled-back 'q5b out' row (or the muted dummy) reached
 # "qa5b make_logs cold" on stock, which then sent mail through it.
 ("qa5b make_logs email account",          # outgoing account exists + Notification Type preference -> sendmail -> Email Queue (stock); RFrappe: email batch not built -> must fail visibly
  'from frappe.desk.doctype.notification_log.notification_log import make_notification_logs as m\n'
  'frappe.db.sql("insert into `tabEmail Account` (name, email_id, enable_outgoing, default_outgoing, smtp_server, smtp_port, email_account_name, awaiting_password, login_id_is_different)'
  ' values (\'q5b out\', \'q5b@example.com\', 1, 1, \'localhost\', 25, \'q5b out\', 0, 0)")\n'
  'r = [out(lambda: m({"type": "Mention", "subject": "q5b mail", "document_type": AD, "document_name": "q5b-a1", "from_user": "Administrator"}, [CLERK])), drows("q5b-a1")["email_queue"]]\n'
  'if hasattr(frappe.local, "outgoing_email_account"):\n  del frappe.local.outgoing_email_account\nr', "run"),
 ("qa5b make_logs muted dummy account",    # mute_emails flag -> create_dummy() account -> sendmail path without any Email Account row
  'from frappe.desk.doctype.notification_log.notification_log import make_notification_logs as m\nfrappe.flags.mute_emails = True\n'
  'try:\n  r = out(lambda: m({"type": "Mention", "subject": "q5b muted", "document_type": AD, "document_name": "q5b-a1"}, [CLERK]))\nfinally:\n  frappe.flags.mute_emails = False\nr = [r, drows("q5b-a1")["email_queue"]]\nif hasattr(frappe.local, "outgoing_email_account"):\n  del frappe.local.outgoing_email_account\nr', "run"),
 ("qa5b make_logs alert skips email",      # notification_skip_email_types: Alert never emails even with an account
  'from frappe.desk.doctype.notification_log.notification_log import make_notification_logs as m\nfrappe.flags.mute_emails = True\n'
  'try:\n  m({"type": "Alert", "subject": "q5b alert", "document_type": AD, "document_name": "q5b-a1"}, [CLERK])\nfinally:\n  frappe.flags.mute_emails = False\nr = drows("q5b-a1")["email_queue"]\nif hasattr(frappe.local, "outgoing_email_account"):\n  del frappe.local.outgoing_email_account\nr', "run"),
 ("qa5b make_logs cold",                   # cold+warm: Notification Settings reads per user, hooks, module app
  'from frappe.desk.doctype.notification_log.notification_log import make_notification_logs as m\n'
  'm({"type": "Share", "subject": "q5b cold", "document_type": AD, "document_name": "q5b-a1", "from_user": "Administrator"}, [CLERK, OTHER])\ndrows("q5b-a1")["nlog"]', "run"),
]
SETUP["qa5b make_logs cold"] = "cold5b()"
COLD_WARM |= {"qa5b make_logs cold", "qa5b make_logs basic"}
SETUP["qa5b make_logs basic"] = "cold5b()"
LIFECYCLE_QA |= {label for label, _, _ in MAKE_LOGS}

PERMS = [
 ("qa5b nlog get_list C",                   # pqc for_user = clerk (notification_log.py:105-112)
  '[as_user(CLERK, lambda: frappe.get_list("Notification Log", filters={"document_name": "q5b-a1"}, pluck="for_user")), frappe.get_list("Notification Log", filters={"document_name": "q5b-a1"}, pluck="for_user", order_by="for_user")]', "run"),
 ("qa5b nlog has_permission",
  'from frappe.desk.doctype.notification_log.notification_log import make_notification_logs as m\n'
  'm({"type": "Alert", "subject": "q5b h", "document_type": AD, "document_name": "q5b-a1"}, [OTHER])\nn = frappe.db.get_value("Notification Log", {"document_name": "q5b-a1"})\n'
  '[[u, as_user(u, lambda: frappe.has_permission("Notification Log", "read", doc=n)), as_user(u, lambda: frappe.has_permission("Notification Log", "write", doc=n))] for u in ("Administrator", OTHER, CLERK, "Guest")]', "run"),
 ("qa5b nsettings perms",                   # System Manager sees all but Administrator's; clerk own only
  '[[u, as_user(u, lambda: frappe.get_list("Notification Settings", pluck="name", order_by="name")), as_user(u, lambda: [frappe.has_permission("Notification Settings", doc=n) for n in ("Administrator", CLERK, OTHER)])] for u in ("Administrator", CLERK)]', "run"),
 ("qa5b nsettings on_update session user",  # clears notification_config field of the SESSION user, not the doc's user
  'r = rraw(); db = frappe.conf.db_name\nfor u in ("Administrator", CLERK):\n  r.hset(f"{db}|notification_config", u, pickle.dumps(frappe._dict(for_doctype={}), protocol=5))\n'
  'frappe.local.cache.clear()\nd = frappe.get_doc("Notification Settings", CLERK); d.enable_email_mention = 0; d.save()\n'
  'v = sorted(f.decode() for f in r.hkeys(f"{db}|notification_config"))\nforget_hash("notification_config")\nv', "run"),
 ("qa5b nsettings C own save",
  'r = rraw(); db = frappe.conf.db_name\nr.hset(f"{db}|notification_config", CLERK, pickle.dumps(frappe._dict(for_doctype={}), protocol=5))\nfrappe.local.cache.clear()\n'
  'x = as_user(CLERK, lambda: out(lambda: (lambda d: (setattr(d, "enable_email_mention", 0), d.save()))(frappe.get_doc("Notification Settings", CLERK)) and None))\n'
  'y = as_user(CLERK, lambda: out(lambda: frappe.get_doc("Notification Settings", OTHER).save()))\nv = r.hexists(f"{db}|notification_config", CLERK)\nforget_hash("notification_config")\n[x, y, v]', "run"),
 ("qa5b todo perms C",                       # ToDo pqc (todo.py:149-161) and has_permission (:164-172)
  'from frappe.desk.form.assign_to import _add\n_add({"assign_to": [FOLLOW], "doctype": AD, "name": "q5b-a1"}); _add({"assign_to": [CLERK], "doctype": AD, "name": "q5b-a3", "assigned_by": FOLLOW})\n'
  'names = frappe.get_all("ToDo", filters={"reference_name": ["like", "q5b-%"]}, pluck="name")\n'
  'as_user(CLERK, lambda: [frappe.get_list("ToDo", filters={"reference_name": ["like", "q5b-%"]}, pluck="allocated_to"), sorted(frappe.has_permission("ToDo", doc=n) for n in names)])', "run"),
]
ALL_STATEMENTS |= {"qa5b nlog get_list C", "qa5b nsettings perms"}
LIFECYCLE_QA |= {"qa5b nsettings on_update session user", "qa5b nsettings C own save", "qa5b nlog has_permission", "qa5b todo perms C"}

MENTIONS = [
 ("qa5b mentions erpnext form",            # one System User; users list; subject "<b>Administrator</b> mentioned you in a comment in <b>M5 Assign Doc</b> <b class=...>"
  'from frappe.desk.notifications import notify_mentions\ncaptured(lambda: notify_mentions(AD, "q5b-a1", "hi " + mention(CLERK)))', "run"),
 ("qa5b mentions filters",                  # disabled, website, nomention, unknown -> None entries kept in users
  'from frappe.desk.notifications import notify_mentions\n'
  '[sorted(map(str, kw["users"])) for _, _, kw in captured(lambda: notify_mentions(AD, "q5b-a1", "".join(mention(u) for u in (CLERK, DISABLED, WEB, NOMENTION, "nobody@example.com", CLERK))))[1]]', "run"),
 ("qa5b mentions previous content",         # only new mentions; none new -> no enqueue
  'from frappe.desk.notifications import notify_mentions\n'
  '[captured(lambda: notify_mentions(AD, "q5b-a1", mention(CLERK) + mention(FOLLOW), previous_content=mention(CLERK)))[1], captured(lambda: notify_mentions(AD, "q5b-a1", mention(CLERK), previous_content=mention(CLERK)))[1]]', "run"),
 ("qa5b mentions no data-id",               # KeyError 'data-id' (notifications.py:521)
  'from frappe.desk.notifications import notify_mentions\nout(lambda: notify_mentions(AD, "q5b-a1", \'<span class="mention">@x</span>\'))', "run"),
 ("qa5b mentions group",                    # data-is-group: User Group members; missing group swallowed
  'from frappe.desk.notifications import notify_mentions\n'
  'frappe.get_doc({"doctype": "User Group", "name": "q5b-grp", "user_group_members": [{"user": CLERK}, {"user": FOLLOW}]}).insert()\n'
  '[sorted(map(str, kw["users"])) for _, _, kw in captured(lambda: notify_mentions(AD, "q5b-a1", mention("q5b-grp", group=True) + mention("q5b-nogrp", group=True)))[1]]', "run"),
 ("qa5b mentions parser edges",              # multi-class, nested, uppercase CLASS, attribute order, unclosed tags (html.parser)
  'from frappe.desk.notifications import extract_mentions as x\n'
  '[x(\'<span class="mention foo" data-id="a">\'), x(\'<div><span class="mention" data-id="b"><span class="mention" data-id="c"></span></span>\'),'
  ' x(\'<SPAN CLASS="mention" DATA-ID="d">\'), x(\'<p data-id="e" class="mention">\'), x("plain @f@example.com"), x(\'<span class="Mention" data-id="g">\')]', "run"),
 ("qa5b mentions empty args",               # no ref / no content -> None, nothing read
  'from frappe.desk.notifications import notify_mentions\n[notify_mentions(AD, "", mention(CLERK)), notify_mentions(None, "q5b-a1", mention(CLERK)), notify_mentions(AD, "q5b-a1", "")]', "run"),
 ("qa5b get_title forms",                   # title_field, html subject, empty -> name, no title field -> name, explicit title_field, missing doc -> name
  'from frappe.desk.doctype.notification_log.notification_log import get_title, get_title_html\n'
  '[get_title(AD, "q5b-a1"), get_title(AD, "q5b-html"), get_title(AD, "q5b-blank"), get_title(PLAIN, "q5b-p1"), get_title(AD, "q5b-a1", "route"),'
  ' get_title(AD, "q5b-nope"), get_title_html(get_title(AD, "q5b-html")), out(lambda: get_title("Nope DocType", "x"))]', "run"),
 ("qa5b mentions self",                      # session user mentions self: enqueued, but make_notification_logs skips (Mention not self-notify)
  'from frappe.desk.notifications import notify_mentions\nfrom frappe.desk.doctype.notification_log.notification_log import make_notification_logs\n'
  'c = captured(lambda: as_user(CLERK, lambda: notify_mentions(AD, "q5b-a1", mention(CLERK))))[1]\n'
  'as_user(CLERK, lambda: [make_notification_logs(kw["doc"], kw["users"]) for _, _, kw in c])\n[len(c), drows("q5b-a1")["nlog"]]', "run"),
 ("qa5b mentions C sender name",              # sender_fullname of clerk (get_fullname, local.fullnames cache)
  'from frappe.desk.notifications import notify_mentions\n[kw["doc"]["subject"] for _, _, kw in captured(lambda: as_user(CLERK, lambda: notify_mentions(AD, "q5b-a1", mention(FOLLOW))))[1]]', "run"),
]
ALL_STATEMENTS |= {"qa5b mentions erpnext form", "qa5b mentions filters", "qa5b get_title forms"}
LIFECYCLE_QA |= {"qa5b mentions group", "qa5b mentions self"}

TAGS = [
 ("qa5b add_tag new",                      # Tag master, _user_tags "q5b-t1", Tag Link title from title_field; returns tag
  'from frappe.desk.doctype.tag.tag import add_tag\n[trace5b(lambda: add_tag("q5b-t1", AD, "q5b-a1")), drows("q5b-a1")["ref"], drows("q5b-a1")["tag_link"], frappe.db.exists("Tag", "q5b-t1")]', "run"),
 ("qa5b add_tag existing master and second tag",
  'from frappe.desk.doctype.tag.tag import add_tag\nadd_tag("q5b-t1", AD, "q5b-a1"); add_tag("q5b-t2", AD, "q5b-a1"); add_tag("q5b-t1", AD, "q5b-a3")\n[drows("q5b-a1")["ref"], drows("q5b-a1")["tag_link"], drows("q5b-a3")["tag_link"]]', "run"),
 ("qa5b add_tag already on doc G",          # tag already present: returns before any permission check, even as Guest
  'from frappe.desk.doctype.tag.tag import add_tag\nadd_tag("q5b-t1", AD, "q5b-a1")\nas_user("Guest", lambda: out(lambda: add_tag("q5b-t1", AD, "q5b-a1")))', "run"),
 ("qa5b add_tag C without write",           # PermissionError from update_tags AFTER set_value _user_tags and the Tag insert
  'from frappe.desk.doctype.tag.tag import add_tag\nas_user(CLERK, lambda: [out(lambda: add_tag("q5b-t3", PLAIN, "q5b-p1")), drows("q5b-p1", PLAIN)["ref"], frappe.db.exists("Tag", "q5b-t3")])', "run"),
 ("qa5b add_tag C own write",               # clerk can write q5b-a1: Tag Link owner clerk; Tag Link pqc (IN list) in get_list
  'from frappe.desk.doctype.tag.tag import add_tag\nas_user(CLERK, lambda: [out(lambda: add_tag("q5b-t4", AD, "q5b-a1")), drows("q5b-a1")["tag_link"]])', "run"),
 ("qa5b add_tag comma",                     # master "q5b-x,q5b-y" inserted; Tag Links fail link validation
  'from frappe.desk.doctype.tag.tag import add_tag\n[out(lambda: add_tag("q5b-x,q5b-y", AD, "q5b-a1")), drows("q5b-a1")["ref"], frappe.db.exists("Tag", "q5b-x,q5b-y")]', "run"),
 ("qa5b add_tag case and spaces",            # "Q5B-T1" vs master "q5b-t1": no new master, Tag Link tag rewritten to master case; " q5b-s " stripped in Tag Link only
  'from frappe.desk.doctype.tag.tag import add_tag\nadd_tag("q5b-t1", AD, "q5b-a3")\n'
  '[out(lambda: add_tag("Q5B-T1", AD, "q5b-a1")), out(lambda: add_tag(" q5b-s ", AD, "q5b-a1")), drows("q5b-a1")["ref"], drows("q5b-a1")["tag_link"], frappe.get_all("Tag", filters={"name": ["like", "%q5b-%"]}, pluck="name", order_by="name")]', "run"),
 ("qa5b add_tag missing doc",               # Tag master inserted, set_value 0 rows, get_lazy_doc DoesNotExistError
  'from frappe.desk.doctype.tag.tag import add_tag\n[out(lambda: add_tag("q5b-t5", AD, "q5b-nope")), frappe.db.exists("Tag", "q5b-t5")]', "run"),
 ("qa5b add_tag existing leading comma",     # legacy _user_tags ",a,b" format
  'from frappe.desk.doctype.tag.tag import add_tag\nfrappe.db.sql("update `tabM5 Assign Doc` set _user_tags=\',q5b-old\' where name=\'q5b-a1\'")\nadd_tag("q5b-t1", AD, "q5b-a1")\n[drows("q5b-a1")["ref"], drows("q5b-a1")["tag_link"]]', "run"),
 ("qa5b add_tag doctype_has_tags key",       # Tag Link clear_cache deletes doctype_has_tags::<dt> only when has_tags (tag_link.py:25-28, 48-54)
  'from frappe.desk.doctype.tag.tag import add_tag\nfrom frappe.desk.doctype.tag_link.tag_link import has_tags\nforget(f"doctype_has_tags::{AD}")\n'
  'a = has_tags(AD)\nadd_tag("q5b-t1", AD, "q5b-a1")\nb = rstate(f"doctype_has_tags::{AD}")\nforget(f"doctype_has_tags::{AD}")\n[a, b]', "run"),
 ("qa5b get_tagged_docs forms",              # exact vs %wild%; rows not filtered by row permission
  'from frappe.desk.doctype.tag.tag import get_tagged_docs\n'
  '[get_tagged_docs(AD, "q5b-t1"), sorted(get_tagged_docs(AD, "%q5b-t1%")), sorted(get_tagged_docs(AD, "%q5b%"))]', "run"),
 ("qa5b get_tagged_docs C",                   # doctype read is enough: q5b-a2 (refused by the row hook) IS returned in stock
  'from frappe.desk.doctype.tag.tag import get_tagged_docs\nas_user(CLERK, lambda: out(lambda: sorted(get_tagged_docs(AD, "%q5b-t1%"))))', "run"),
 ("qa5b get_tagged_docs G and no read",       # Guest and clerk on a DocType without read -> PermissionError
  'from frappe.desk.doctype.tag.tag import get_tagged_docs\n[as_user("Guest", lambda: out(lambda: get_tagged_docs(AD, "%"))), as_user(CLERK, lambda: out(lambda: get_tagged_docs("M5 Settings", "%")))]', "run"),
 ("qa5b tag link get_list C",                  # Tag Link pqc for the clerk; normalised IN list
  'as_user(CLERK, lambda: frappe.get_list("Tag Link", filters={"tag": "q5b-t1"}, pluck="document_type", order_by="document_type"))', "run"),
]
ALL_STATEMENTS |= {"qa5b get_tagged_docs forms", "qa5b get_tagged_docs C", "qa5b tag link get_list C"}
# Changed from QA's draft: the writes these reads need (add_tag; make_notification_logs for "qa5b nlog
# get_list C") moved, unchanged, from the case body into SETUP, which runs in the same transaction
# before the case window. In the body their Tag/Tag Link/Notification Log inserts brought each
# implementation's own document-lifecycle reads (hook and link checks: compared by the writing
# cases under LIFECYCLE) into these ALL_STATEMENTS cases, where only the read under test is meant
# to be compared in full.
SETUP["qa5b get_tagged_docs forms"] = (
	'from frappe.desk.doctype.tag.tag import add_tag\n'
	'add_tag("q5b-t1", AD, "q5b-a1"); add_tag("q5b-t1", AD, "q5b-a2"); add_tag("q5b-t2", AD, "q5b-a2")')
SETUP["qa5b get_tagged_docs C"] = (
	'from frappe.desk.doctype.tag.tag import add_tag\nadd_tag("q5b-t1", AD, "q5b-a1"); add_tag("q5b-t1", AD, "q5b-a2")')
SETUP["qa5b tag link get_list C"] = (
	'from frappe.desk.doctype.tag.tag import add_tag\n'
	'add_tag("q5b-t1", AD, "q5b-a1"); add_tag("q5b-t1", "M5 Settings", "M5 Settings")')
LIFECYCLE_QA |= {l for l, _, _ in TAGS} - ALL_STATEMENTS

COMMENTS = [
 ("qa5b add_comment crm form",             # comment_email/by replaced by session values; returns the Comment (as_dict); _comments; trace
  'from frappe.desk.form.utils import add_comment\nr = trace5b(lambda: shown(add_comment(AD, "q5b-a1", "<p>q5b c</p>", comment_email="spoof@example.com", comment_by="Spoof")))\n[r, drows("q5b-a1")["comment"], drows("q5b-a1")["ref"]]', "run"),
 ("qa5b add_comment sanitize",              # script/form/input/button stripped, data-* kept (comment.py:72-74; html_utils.py:195-202)
  'from frappe.desk.form.utils import add_comment\nadd_comment(AD, "q5b-a1", \'<script>x()</script><form><input name=a><button>b</button></form><span class="mention" data-id="z" onclick="x">@z</span>\', "", "")\n[c["content"] for c in drows("q5b-a1")["comment"]]', "run"),
 ("qa5b add_comment mention",               # Comment after_insert -> notify_mentions with source Comment
  'from frappe.desk.form.utils import add_comment\n[[sorted(kw["users"]), kw["doc"]["source_doctype"], kw["doc"]["type"]] for _, _, kw in captured(lambda: add_comment(AD, "q5b-a1", "q5b " + mention(OTHER), "", ""))[1]]', "run"),
 ("qa5b add_comment data uri",              # File (private) + Attachment comment + content rewritten to the file url
  'from frappe.desk.form.utils import add_comment\nimport base64\npng = base64.b64encode(bytes.fromhex("89504e470d0a1a0a0000000d4948445200000001000000010806000000")).decode()\n'
  'c = add_comment(AD, "q5b-a1", f\'<p>q5b</p><img src="data:image/png;base64,{png}">\', "", "")\n[__import__("re").sub(r"/private/files/[^\\"]+", "<file>", c.content), drows("q5b-a1")["file"], [x["comment_type"] for x in drows("q5b-a1")["comment"]]]', "run"),
 ("qa5b add_comment data uri named and broken",   # filename= in headers (fixed name); corrupt base64 -> "#broken-image"
  'from frappe.desk.form.utils import add_comment\n'
  'a = add_comment(AD, "q5b-a1", \'<img src="data:image/png;filename=q5b-n.png;base64,iVBORw0KGgo=">\', "", "")\nb = add_comment(AD, "q5b-a1", \'<img src="data:image/png;base64,@@@">\', "", "")\n'
  '[__import__("re").sub(r"\\?fid=[0-9a-z]+", "?fid=<id>", a.content), b.content, frappe.get_all("File", filters={"attached_to_name": "q5b-a1"}, pluck="file_name")]', "run"),
 ("qa5b add_comment C without read",          # get_lazy_doc check_permission -> PermissionError, nothing inserted
  'from frappe.desk.form.utils import add_comment\nas_user(CLERK, lambda: [out(lambda: add_comment(AD, "q5b-a2", "q5b", "", "")), drows("q5b-a2")["comment"]])', "run"),
 ("qa5b add_comment G",
  'from frappe.desk.form.utils import add_comment\nas_user("Guest", lambda: out(lambda: add_comment(AD, "q5b-a1", "q5b", "", "")))', "run"),
 ("qa5b add_comment follow",                   # FOLLOW user comments: Document Follow + toast
  'from frappe.desk.form.utils import add_comment\nas_user(FOLLOW, lambda: [out(lambda: add_comment(AD, "q5b-a1", "q5b f", "", "").comment_email), mlog()])\n[drows("q5b-a1")["follow"]]', "run"),
 ("qa5b add_comment route ref and nocols",      # reference with route: website cache clear; table without _comments: raises outside a request, swallowed inside
  'from frappe.desk.form.utils import add_comment\n[out(lambda: add_comment(AD, "q5b-route", "q5b r", "", "").name and True), out(lambda: add_comment("M5 NoCols", "q5b-n1", "q5b n", "", "").name and True),'
  ' at_path("/api/method/frappe.desk.form.utils.add_comment", lambda: add_comment("M5 NoCols", "q5b-n1", "q5b n2", "", "").name and True)]', "run"),
 ("qa5b update_comment owner",                 # owner edits: Version row, docinfo update pending, mention diff (new mention only)
  'from frappe.desk.form.utils import add_comment, update_comment\nc = as_user(CLERK, lambda: add_comment(AD, "q5b-a1", "q5b " + mention(FOLLOW), "", ""))\n'
  'r = captured(lambda: as_user(CLERK, lambda: update_comment(c.name, "q5b2 " + mention(FOLLOW) + mention(OTHER))))\n[r[0], [sorted(kw["users"]) for _, _, kw in r[1]], drows("q5b-a1")["comment"], [v["ref_doctype"] for v in frappe.db.sql("select ref_doctype from tabVersion where docname=%s", c.name, as_dict=True)]]', "run"),
 ("qa5b update_comment other and admin",       # FOLLOW -> PermissionError "Comment can only be edited by the owner"; Administrator allowed
  'from frappe.desk.form.utils import add_comment, update_comment\nc = as_user(CLERK, lambda: add_comment(AD, "q5b-a1", "q5b o", "", ""))\n'
  '[as_user(FOLLOW, lambda: out(lambda: update_comment(c.name, "x"))), out(lambda: update_comment(c.name, "q5b admin")), frappe.db.get_value("Comment", c.name, ["content", "owner"])]', "run"),
 ("qa5b update_comment owner lost read",        # owner but no read on the reference -> PermissionError; comment without reference -> content set as is
  'from frappe.desk.form.utils import update_comment\n'
  'frappe.db.sql("insert into tabComment (name, comment_type, reference_doctype, reference_name, content, owner, creation, modified) values (\'q5b-c1\', \'Comment\', %s, \'q5b-a2\', \'x\', %s, now(), now()),'
  ' (\'q5b-c2\', \'Comment\', null, null, \'y\', %s, now(), now())", (AD, CLERK, CLERK))\n'
  '[as_user(CLERK, lambda: out(lambda: update_comment("q5b-c1", "z"))), as_user(CLERK, lambda: out(lambda: update_comment("q5b-c2", "<script>s</script>q5b"))), frappe.db.get_value("Comment", "q5b-c2", "content"), out(lambda: update_comment("q5b-nope", "z"))]', "run"),
]
LIFECYCLE_QA |= {l for l, _, _ in COMMENTS}

LIKES = [
 ("qa5b like add",                         # _liked_by, Like comment "Liked" (session language), no follow (flags 0)
  'from frappe.desk.like import toggle_like\n[trace5b(lambda: toggle_like(AD, "q5b-a1", "Yes")), drows("q5b-a1")["ref"], drows("q5b-a1")["comment"]]', "run"),
 ("qa5b like twice and unlike",             # second Yes: no second comment; No: comment force-deleted -> Deleted Document; _comments rewritten
  'from frappe.desk.like import toggle_like\ntoggle_like(AD, "q5b-a1", "Yes"); toggle_like(AD, "q5b-a1", "Yes")\nn = len(drows("q5b-a1")["comment"])\ntoggle_like(AD, "q5b-a1", "No")\n[n, drows("q5b-a1")["ref"], drows("q5b-a1")["comment"], drows("q5b-a1")["deleted"]]', "run"),
 ("qa5b like add forms",                    # True / "true" / 1 / "yes" -> all REMOVE paths (only the string "Yes" adds)
  'from frappe.desk.like import toggle_like\ntoggle_like(AD, "q5b-a1", "Yes")\n[[repr(v), (toggle_like(AD, "q5b-a1", v), frappe.db.get_value(AD, "q5b-a1", "_liked_by"))[1]] for v in (True, "true", 1, "yes", "Yes", False)]', "run"),
 ("qa5b like C and G",                       # clerk on q5b-a2 (no read) PermissionError; Guest PermissionError; clerk on a1 ok
  'from frappe.desk.like import toggle_like\n[as_user(CLERK, lambda: out(lambda: toggle_like(AD, "q5b-a2", "Yes"))), as_user("Guest", lambda: out(lambda: toggle_like(AD, "q5b-a1", "Yes"))),'
  ' as_user(CLERK, lambda: out(lambda: toggle_like(AD, "q5b-a1", "Yes"))), drows("q5b-a1")["ref"]]', "run"),
 ("qa5b like follow",                         # FOLLOW user: follow_liked_documents
  'from frappe.desk.like import toggle_like\nas_user(FOLLOW, lambda: toggle_like(AD, "q5b-a1", "Yes"))\n[drows("q5b-a1")["follow"], mlog()]', "run"),
 ("qa5b like single",                         # set_single_value
  'from frappe.desk.like import toggle_like\n[out(lambda: toggle_like(AS, AS, "Yes")), drows(AS, AS)]', "run"),
 ("qa5b like missing column",                  # OperationalError propagates (ProgrammingError caught only): NO add_column, no commit
  'from frappe.desk.like import toggle_like\nout(lambda: toggle_like("M5 NoCols", "q5b-n1", "Yes"))', "run"),
 ("qa5b like missing doc",                     # has_permission(doc=name) on a missing name
  'from frappe.desk.like import toggle_like\nout(lambda: toggle_like(AD, "q5b-nope", "Yes"))', "run"),
 ("qa5b like cold",                             # cold+warm: User follow flag, meta, roles
  'from frappe.desk.like import toggle_like\nas_user(CLERK, lambda: toggle_like(AD, "q5b-a1", "Yes"))\ndrows("q5b-a1")["ref"]', "run"),
]
SETUP["qa5b like cold"] = "cold5b()"
COLD_WARM |= {"qa5b like cold", "qa5b like twice and unlike"}
SETUP["qa5b like twice and unlike"] = "cold5b()"
LIFECYCLE_QA |= {l for l, _, _ in LIKES}

EVENT_NOTIF = [
 ("qa5b event_notifications class",
  'from frappe.desk.doctype.event_notifications.event_notifications import EventNotifications as E\nfrom frappe.model.document import Document\n'
  '[E.__module__, issubclass(E, Document), frappe.get_meta("Event Notifications").istable, type(frappe.get_doc({"doctype": "Event Notifications"})) is E]', "run"),
 ("qa5b event_notifications child save",       # child rows on M5 Event Holder; default type; interval with no options accepts any text
  'd = frappe.get_doc({"doctype": "M5 Event Holder", "title": "q5b-e1", "notifications": [{"before": 2, "interval": "anything"}, {"type": "Email", "time": "09:00"}]}).insert()\n'
  '[[type(r).__name__, r.type, r.interval, str(r.time)] for r in frappe.get_doc("M5 Event Holder", d.name).notifications]', "run"),
 ("qa5b event_notifications bad select",       # type "Nope" -> ValidationError from select validation
  'out(lambda: frappe.get_doc({"doctype": "M5 Event Holder", "title": "q5b-e2", "notifications": [{"type": "Nope"}]}).insert())', "run"),
]
LIFECYCLE_QA |= {"qa5b event_notifications child save", "qa5b event_notifications bad select"}

PREREQ = [
 ("qa5b follow conditions",                # each early return of _follow_document (document_follow.py:28-73), with its toast
  'from frappe.desk.form.document_follow import _follow_document as f\nr = []\n'
  'for dt, n, u in (("ToDo", "x", FOLLOW), ("Version", "x", FOLLOW), (PLAIN, "q5b-p1", FOLLOW), (AD, "q5b-a1", "Administrator"), (AD, "q5b-a2", CLERK), (AD, "q5b-a1", CLERK)):\n'
  '  frappe.local.message_log = []\n  x = f(dt, n, u)\n  r.append([dt, u, x if x is False else type(x).__name__, mlog()])\nr', "run"),
 # Changed from QA's draft: the last two calls of "qa5b follow conditions" (the Document Follow save
 # and the already-followed return) are this case, under the LIFECYCLE rule for writing cases; the
 # early returns stay in the ALL_STATEMENTS case above.
 ("qa5b follow conditions save",
  'from frappe.desk.form.document_follow import _follow_document as f\nr = []\n'
  'for dt, n, u in ((AD, "q5b-a1", FOLLOW), (AD, "q5b-a1", FOLLOW)):\n'
  '  frappe.local.message_log = []\n  x = f(dt, n, u)\n  r.append([dt, u, x if x is False else type(x).__name__, mlog()])\nr', "run"),
 ("qa5b follow ignore_permissions kw",       # keyword-only argument exists in the signature
  'from frappe.desk.form.document_follow import _follow_document as f\nimport inspect\nstr(inspect.signature(f))', "run"),
 ("qa5b add_docshare forms",                  # new, update existing (same row), everyone, custom ptype ignored, notify -> Share notification
  'from frappe.share import add_docshare\n'
  'a = add_docshare(AD, "q5b-a1", OTHER); b = add_docshare(AD, "q5b-a1", OTHER, write=1, notify=1)\nc = captured(lambda: add_docshare(AD, "q5b-a1", everyone=1, notify=1))[1]\n'
  '[a.name == b.name, drows("q5b-a1")["share"], c, mlog()]', "run"),
 ("qa5b add_docshare C grant more",            # clerk with share? no: PermissionError; flags ignore_share_permission allows
  'from frappe.share import add_docshare\n[as_user(CLERK, lambda: out(lambda: add_docshare(AD, "q5b-a1", OTHER))), as_user(CLERK, lambda: out(lambda: add_docshare(AD, "q5b-a1", OTHER, flags={"ignore_share_permission": True}).user)), drows("q5b-a1")["share"]]', "run"),
 ("qa5b add_docshare follow shared",           # follow_shared_documents of FOLLOW; user == name and doctype User skips follow
  'from frappe.share import add_docshare\nadd_docshare(AD, "q5b-a1", FOLLOW)\n[drows("q5b-a1")["follow"], mlog()]', "run"),
 ("qa5b validate_user_access",                 # clerk2's User Permission on User; empty user; Administrator unrestricted
  'from frappe.share import validate_user_access as v\n[as_user(CLERK2, lambda: [out(lambda: v(u, "Allocated To")) for u in (FOLLOW, OTHER, None, "")]), out(lambda: v(OTHER, "Allocated To"))]', "run"),
 ("qa5b get_user_display_id",                  # standard users by id, emails, unknown user, session user default
  'from frappe.utils import get_user_display_id as g\n[g("Administrator"), g("Guest"), g(CLERK), g("nobody@example.com"), g(None), as_user(CLERK, lambda: g())]', "run"),
 ("qa5b todo validate messages",               # self assigned / assigned / removed by / removed their (todo.py:40-66), full names
  'd = frappe.get_doc({"doctype": "ToDo", "allocated_to": CLERK, "assigned_by": CLERK, "description": "q5b self", "reference_type": AD, "reference_name": "q5b-a1"}).insert()\n'
  'e = frappe.get_doc({"doctype": "ToDo", "allocated_to": OTHER, "description": "q5b other", "reference_type": AD, "reference_name": "q5b-a1"}).insert()\n'
  'e.status = "Closed"; e.save()\nd.description = "q5b edit"; d.save()\ndrows("q5b-a1")["comment"]', "run"),
 ("qa5b todo on_trash",                         # delete: Communication Link delete, _assign recomputed
  'd = frappe.get_doc({"doctype": "ToDo", "allocated_to": CLERK, "description": "q5b t", "reference_type": AD, "reference_name": "q5b-a1"}).insert()\n'
  'a = frappe.db.get_value(AD, "q5b-a1", "_assign")\nd.delete()\n[a, frappe.db.get_value(AD, "q5b-a1", "_assign")]', "run"),
 # Changed from QA's draft: the finally also runs wipe5b(), since the ToDo's "Assigned" Comment on
 # q5b-n1 is committed too and failed the next case's clean-trail SETUP on both sides.
 ("qa5b todo missing _assign column",           # update_in_reference -> add_column(Text) after COMMIT, then retry (group D)
  'd = frappe.get_doc({"doctype": "ToDo", "allocated_to": CLERK, "description": "q5b nc", "reference_type": "M5 NoCols", "reference_name": "q5b-n1"})\n'
  'try:\n  r = out(lambda: d.insert() and None)\n  cols = frappe.db.get_table_columns("M5 NoCols")\nfinally:\n  frappe.db.sql("delete from tabToDo where reference_name=\'q5b-n1\'"); frappe.db.commit(); wipe5b()\n[r, "_assign" in cols]', "run"),
 ("qa5b tag missing _user_tags column",           # DocTags.update: setup() -> add_column(Data) commits, retry (group D)
  'from frappe.desk.doctype.tag.tag import add_tag\ntry:\n  r = out(lambda: add_tag("q5b-dd", "M5 NoCols", "q5b-n1"))\n  cols = frappe.db.get_table_columns("M5 NoCols")\nfinally:\n  wipe5b()\n[r, "_user_tags" in cols]', "run"),
]
SETUP["qa5b todo missing _assign column"] = SETUP["qa5b tag missing _user_tags column"] = (
  "assert_clean5b(); [frappe.db.sql_ddl(f'alter table `tabM5 NoCols` drop column if exists {c}') for c in ('_assign', '_user_tags', '_liked_by', '_comments')]")
LIFECYCLE_QA |= {l for l, _, _ in PREREQ}
ALL_STATEMENTS |= {"qa5b follow conditions", "qa5b validate_user_access", "qa5b get_user_display_id"}

COMMITTED = [
 ("qa5b C1 _add job payload",               # job: execute_job, kwargs.method dotted string, inner.doc frappe._dict, users [OTHER], queue default, timeout 300
  'from frappe.desk.form.assign_to import _add\ncommitted5b(lambda: [x.owner for x in _add({"assign_to": [OTHER], "doctype": AD, "name": "q5b-a1", "description": "q5b j"})])', "run"),
 ("qa5b C2 _add realtime",                  # docinfo_update (assignment_logs) to doc room; list/doc updates of ToDo; order
  'from frappe.desk.form.assign_to import _add\ncommitted5b(lambda: _add({"assign_to": [CLERK], "doctype": AD, "name": "q5b-a1"}) and None)[2]', "run"),
 ("qa5b C3 remove job and realtime",
  'from frappe.desk.form.assign_to import _add, remove\n_add({"assign_to": [OTHER], "doctype": AD, "name": "q5b-a1"}); frappe.db.commit(); drop_jobs(queue_ids())\ncommitted5b(lambda: remove(AD, "q5b-a1", OTHER) and None)', "run"),
 ("qa5b C4 mention job via comment",          # Mention job with source_doctype Comment, source_name <hash>
  'from frappe.desk.form.utils import add_comment\ncommitted5b(lambda: add_comment(AD, "q5b-a1", "q5b " + mention(OTHER) + mention(WEB), "", "").name and None)', "run"),
 ("qa5b C5 hrms enqueue form",
  'from frappe.desk.doctype.notification_log.notification_log import enqueue_create_notification as e\n'
  'committed5b(lambda: e(frappe.get_all("User", filters={"name": ["in", [CLERK, OTHER]]}, pluck="email"), {"type": "Alert", "document_type": AD, "document_name": "q5b-a1", "subject": "q5b hr", "email_content": "m", "from_user": "Administrator"}))', "run"),
 ("qa5b C6 rollback drops job",               # enqueue then rollback: no job, no realtime
  'from frappe.desk.form.assign_to import _add\nb = queue_ids()\nm = realtime(lambda: (_add({"assign_to": [OTHER], "doctype": AD, "name": "q5b-a1"}), frappe.db.rollback()))\n[queue_ids() == b, m]', "run"),
 ("qa5b C7 make_logs realtime",               # 'notification' event to user room after commit; seen=0 committed
  'from frappe.desk.doctype.notification_log.notification_log import make_notification_logs as m\ncommitted5b(lambda: m(frappe._dict(type="Assignment", subject="q5b rt", document_type=AD, document_name="q5b-a1", from_user="Administrator"), [CLERK, OTHER]))', "run"),
 ("qa5b C8 like realtime",                    # like add, then unlike: docinfo_update add/delete, doc_update/list_update of Comment
  'from frappe.desk.like import toggle_like\ncommitted5b(lambda: (toggle_like(AD, "q5b-a1", "Yes"), frappe.db.commit(), toggle_like(AD, "q5b-a1", "No")) and None)', "run"),
 ("qa5b C9 tag realtime",                     # add_tag publishes nothing itself; Tag/Tag Link inserts: list_update?
  'from frappe.desk.doctype.tag.tag import add_tag\ncommitted5b(lambda: add_tag("q5b-t9", AD, "q5b-a1"))', "run"),
 ("qa5b C10 share notify job",                # add_docshare notify=1 -> Share notification job
  'from frappe.share import add_docshare\ncommitted5b(lambda: add_docshare(AD, "q5b-a1", OTHER, notify=1) and None)', "run"),
 ("qa5b C11 run own job",                     # the job this side queued, executed in-process through execute_job: Notification Log rows
  'from frappe.desk.form.assign_to import _add\nb = set(queue_ids())\n_add({"assign_to": [OTHER], "doctype": AD, "name": "q5b-a1"}); frappe.db.commit()\n'
  'from rq.job import Job\nimport redis\nc = redis.Redis.from_url(frappe.conf.redis_queue)\nj = [Job.fetch(x, connection=c) for x in queue_ids() if x not in b]\n'
  'try:\n  r = [out(lambda: frappe.call(x.kwargs["method"], **x.kwargs["kwargs"])) for x in j]\n  frappe.db.commit()\n  return_ = [r, drows("q5b-a1")["nlog"]]\nfinally:\n  drop_jobs([x.id for x in j]); wipe5b()\nreturn_', "run"),
 ("qa5b C12 dedupe across commits",
  'from frappe.desk.doctype.notification_log.notification_log import enqueue_create_notification as e\ncommitted5b(lambda: (e([CLERK], {"type": "Alert", "document_name": "q5b-a1"}, dedupe_on=["document_name"]), e([CLERK], {"type": "Alert", "document_name": "q5b-a1"})))', "run"),
 ("qa5b C13 add_multiple jobs",               # one job per name, in order
  'from frappe.desk.form.assign_to import add_multiple\ncommitted5b(lambda: add_multiple({"doctype": AD, "name": json.dumps(["q5b-a1", "q5b-a3"]), "assign_to": [OTHER]}))', "run"),
 ("qa5b C14 committed trail empty",           # after all of group C: nothing left (rows, Redis, queue, disk files)
  '[trail5b(), queue_ids(), sorted(k.decode().split("|", 1)[1] for k in rraw().scan_iter(f"{frappe.conf.db_name}|doctype_has_tags::*"))]', "run"),
]

SETUP["qa5b nlog get_list C"] = (
	'from frappe.desk.doctype.notification_log.notification_log import make_notification_logs as m\n'
	'm({"type": "Alert", "subject": "q5b p", "document_type": AD, "document_name": "q5b-a1"}, [CLERK, OTHER])\n'
	# ... and warms what the clerk's get_list reads from each side's caches (the User row, stock's
	# document cache; RFrappe's server script map), as the WARM rule of 4a/5a does.
	'as_user(CLERK, lambda: frappe.get_list("Notification Log", limit=1))')
# Changed from QA's draft: SETUP reads the users' rows _follow_document's permission checks take
# from the document cache (stock: get_cached_value("User", ...) in is_system_user, frappe:frappe/
# permissions.py:920-921; RFrappe: its request row cache, decision 0005), so the case's window
# does not depend on which earlier case loaded them first.
SETUP["qa5b follow conditions"] = SETUP["qa5b follow conditions save"] = (
	'[frappe.get_cached_value("User", u, "user_type") for u in (FOLLOW, CLERK)]')
