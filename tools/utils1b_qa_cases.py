"""QA's independent batch 1b case list (internal/qa1b-cases.md in Rbench, section 1), copied
verbatim: tools/utils1b_corpus.py imports these groups and adds its PRELUDE (QA's 0.3 helpers,
tools/utils1b_qa_prelude.py), the builder's cases and the assembly. A case changed from QA's draft
says so at the case ("Changed:"), with the reason; docs/catalog/batch-1b-deviations.txt lists them."""

# CASES nestedset reads (every statement compared)
TREE_READ = [
	("qa1b tree descendants default order",  # nestedset.py:419-435, order_by "lft desc"
	 'r = [ns_.get_descendants_of(TREE, "t-root"), ns_.get_descendants_of(TREE, "t-a")]\nmust(len(r[0]) == 9 and r[1] == ["t-a2x", "t-a2", "t-a1"], r)\nr', "run"),
	("qa1b tree descendants of a leaf and an empty group",  # :423: rgt - lft <= 1 returns before get_list
	 '[ns_.get_descendants_of(TREE, "t-c"), ns_.get_descendants_of(TREE, "t-d")]', "run"),
	("qa1b tree descendants order and limit",
	 '[ns_.get_descendants_of(TREE, "t-root", order_by="lft"), ns_.get_descendants_of(TREE, "t-root", "lft asc", 3), ns_.get_descendants_of(TREE, "t-root", limit=2)]', "run"),
	("qa1b tree descendants app forms",  # erpnext: [x, *get_descendants_of(x)]; set(get_ancestors_of(...))
	 '[["t-b", *ns_.get_descendants_of(TREE, "t-b", ignore_permissions=True)], sorted(set(ns_.get_ancestors_of(TREE, "t-a2x")))]', "run"),
	("qa1b tree descendants no role",  # leaf: []; group: PermissionError; ignore_permissions: all
	 'r = as_user(OTHER, lambda: [out(lambda: ns_.get_descendants_of(TREE, "t-c")), out(lambda: ns_.get_descendants_of(TREE, "t-a")), out(lambda: ns_.get_descendants_of(TREE, "t-a", ignore_permissions=True))])\n[r, mlog()]', "run"),
	("qa1b tree descendants user permission",  # get_list keeps only t-a's subtree; ancestors are not filtered
	 'r = as_user(TREEUSER, lambda: [ns_.get_descendants_of(TREE, "t-root"), ns_.get_descendants_of(TREE, "t-b"), ns_.get_descendants_of(TREE, "t-root", ignore_permissions=True), ns_.get_ancestors_of(TREE, "t-a2x")])\n'
	 'must(len(r[0]) < len(r[2]) and r[0], r)\nr', "run"),
	("qa1b tree descendants hide_descendants",  # the User Permission then covers t-a only
	 'frappe.db.sql("update `tabUser Permission` set hide_descendants=1 where name=\'qa1b-up-tree\'"); forget_user(TREEUSER)\n'
	 'r = as_user(TREEUSER, lambda: out(lambda: ns_.get_descendants_of(TREE, "t-root")))\nforget_user(TREEUSER)\nr', "run"),
	("qa1b tree ancestors",  # :405-416: "lft desc" is nearest first; erpnext passes "lft asc"
	 '[ns_.get_ancestors_of(TREE, "t-a2x"), ns_.get_ancestors_of(TREE, "t-a2x", "lft asc"), ns_.get_ancestors_of(TREE, "t-a2x", limit=1), ns_.get_ancestors_of(TREE, "t-root")]', "run"),
	("qa1b tree ancestors no role",  # get_all: no permission check at all
	 'as_user(OTHER, lambda: ns_.get_ancestors_of(TREE, "t-a2x"))', "run"),
	("qa1b tree missing node",  # TypeError "cannot unpack non-iterable NoneType object"
	 '[out(lambda: ns_.get_descendants_of(TREE, "nope")), out(lambda: ns_.get_ancestors_of(TREE, "nope")), frappe.db.get_descendants(TREE, "nope")]', "run"),
	("qa1b tree name None",
	 '[out(lambda: ns_.get_descendants_of(TREE, None)), out(lambda: ns_.get_ancestors_of(TREE, None))]', "run"),
	("qa1b tree doctype without lft",  # the database's own error, class and text
	 '[out(lambda: ns_.get_descendants_of("M5 Order", "p3-o1")), out(lambda: ns_.get_root_of("M5 Order"))]', "run"),
	("qa1b tree root",  # :391-402; erpnext: get_root_of("Item Group") or default
	 'r = ns_.get_root_of(TREE)\nmust(r == "t-root", r)\nr', "run"),
	("qa1b tree root unset intervals",  # rgt > lft is false for 0, 0: None (the state crm's patch starts from)
	 'frappe.db.sql("update `tabM5 Tree` set lft=0, rgt=0")\nns_.get_root_of(TREE)', "run"),
	("qa1b tree root empty table", 'frappe.db.sql("delete from `tabM5 Tree`")\nns_.get_root_of(TREE)', "run"),
	("qa1b tree node methods",  # :375-388: get_children is get_list, permission checked
	 'n = frappe.get_doc(TREE, "t-a2")\n[n.get_ancestors(), n.get_parent().name, frappe.get_doc(TREE, "t-root").get_parent(), [c.name for c in frappe.get_doc(TREE, "t-root").get_children()],'
	 ' as_user(TREEUSER, lambda: [c.name for c in frappe.get_doc(TREE, "t-root").get_children()])]', "run"),
	("qa1b tree exception classes",  # :24-37: all four are ValidationError subclasses; apps catch them by name
	 '[[c.__name__, c.__module__, [b.__name__ for b in c.__mro__[1:3]], getattr(c, "http_status_code", None)] for c in (ns_.NestedSetRecursionError, ns_.NestedSetMultipleRootsError, ns_.NestedSetChildExistsError, ns_.NestedSetInvalidMergeError)]', "run"),
]

# CASES update_nsm and rebuild_tree (every statement compared: order, FOR UPDATE and plain reads all matter)
_MOVE = 'd = frappe.get_doc(TREE, "{0}"); d.parent_m5_tree = {1!r}\nr = out(lambda: ns_.update_nsm(d))\nt = tree()\nmust({2}, t)\n[r, t, d.lft, d.rgt, d.old_parent, d.parent_m5_tree]'
_AT = 'dict((x[0], x[1:3]) for x in t)'
TREE_NSM = [
	("qa1b nsm nothing changed",  # no before-save doc, same parent: only old_parent is written, then the reload
	 'd = frappe.get_doc(TREE, "t-a1"); b = tree()\nr = ns_.update_nsm(d)\nmust(tree() == b, "moved")\n[r, tree()]', "run"),
	("qa1b nsm move leaf right", _MOVE.format("t-a1", "t-b", _AT + '["t-a1"] == [13, 14]'), "run"),
	("qa1b nsm move group left", _MOVE.format("t-b", "t-a", _AT + '["t-b"][0] < 10'), "run"),
	("qa1b nsm move group right", _MOVE.format("t-a", "t-d", _AT + '["t-a"][0] > 9'), "run"),
	("qa1b nsm move up to the grandparent", _MOVE.format("t-a2x", "t-root", _AT + '["t-a2x"] == [18, 19]'), "run"),
	("qa1b nsm move to root empty string", _MOVE.format("t-b", "", _AT + '["t-b"] == [15, 20]'), "run"),  # :169-172: max(rgt) + 1 - lft
	("qa1b nsm move to root None", _MOVE.format("t-b", None, _AT + '["t-b"] == [15, 20]'), "run"),
	("qa1b nsm called twice moves back",  # 0.1 row 3: the reload restores the stored parent
	 'd = frappe.get_doc(TREE, "t-a1"); b = tree(); d.parent_m5_tree = "t-b"\nns_.update_nsm(d); one = tree(); ns_.update_nsm(d)\nmust(one != b, "no move")\n[one, tree(), d.parent_m5_tree, d.old_parent]', "run"),
	("qa1b nsm under itself and its descendant",  # :245-248, before any shift: the tree must not change
	 'b = tree()\ndef go(p):\n  d = frappe.get_doc(TREE, "t-a"); d.parent_m5_tree = p\n  return out(lambda: ns_.update_nsm(d))\nr = [go("t-a"), go("t-a2x")]\nmust(tree() == b, "changed")\n[r, mlog()]', "run"),
	("qa1b nsm move to a missing parent",  # :125 IndexError
	 'd = frappe.get_doc(TREE, "t-c"); d.parent_m5_tree = "nope"; b = tree()\nr = out(lambda: ns_.update_nsm(d))\n[r, tree() == b]', "run"),
	("qa1b nsm add under a group", 'd = frappe.get_doc(TREE, "t-new")\nr = ns_.update_nsm(d)\nt = tree()\nmust(sound(t), t)\n[r, t, d.lft, d.rgt]', "run"),
	("qa1b nsm add as a second root", 'd = frappe.get_doc(TREE, "t-new")\nns_.update_nsm(d)\nt = tree()\nmust(sound(t) and d.lft == 21, t)\nt', "run"),
	("qa1b nsm add into an empty tree", 'd = frappe.get_doc(TREE, "t-new")\nns_.update_nsm(d)\nmust(tree() == [["t-new", 1, 2, "", ""]], tree())\ntree()', "run"),  # Coalesce(Max(rgt), 0) + 1
	("qa1b nsm add under a missing parent",  # :90 TypeError unpacking None
	 'd = frappe.get_doc(TREE, "t-new")\n[out(lambda: ns_.update_nsm(d)), [x for x in tree() if x[0] == "t-new"]]', "run"),
	("qa1b nsm other old_parent field",  # :48-49
	 'd = frappe.get_doc(TREE, "t-a1"); d.nsm_oldparent_field = "kind"\nout(lambda: ns_.update_nsm(d)); [tree(), frappe.db.get_value(TREE, "t-a1", ["kind", "old_parent"])]', "run"),
	("qa1b nsm clears the document cache now and after rollback",  # document.py:4062-4080; the other doctype's key stays
	 'plant(TREE, OWN); d = frappe.get_doc(TREE, "t-a1"); before = planted(TREE, OWN)\nns_.update_nsm(d); now = planted(TREE, OWN)\nplant(TREE); frappe.db.rollback(); after = planted(TREE, OWN); unplant(TREE, OWN)\n'
	 'must(before == [True, True], before)\n[now, after]', "run"),
	("qa1b nsm value cache dropped",  # the same call empties db.value_cache for the doctype
	 'a = frappe.db.get_value(TREE, "t-a1", "lft", cache=True); d = frappe.get_doc(TREE, "t-a1"); d.parent_m5_tree = "t-b"\nns_.update_nsm(d)\nb = frappe.db.get_value(TREE, "t-a1", "lft", cache=True)\nmust(a != b, [a, b])\n[a, b]', "run"),
	("qa1b nsm parent row locked by another connection",  # :90, :118: the read waits and times out
	 'L = frappe.database.get_db(host=frappe.conf.db_host, port=frappe.conf.db_port, user=frappe.conf.db_user, password=frappe.conf.db_password, cur_db_name=frappe.conf.db_name)\n'
	 'L.sql("select name from `tabM5 Tree` where name=\'t-b\' for update")\nfrappe.db.sql("set session innodb_lock_wait_timeout = 1")\n'
	 'd = frappe.get_doc(TREE, "t-a1"); d.parent_m5_tree = "t-b"\ntry:\n  r = out(lambda: ns_.update_nsm(d))\nfinally:\n  frappe.db.sql("set session innodb_lock_wait_timeout = 50"); L.rollback(); L.close()\n'
	 'must(r[0] and r[0][0] == "raised", r)\nr', "run"),
	("qa1b rebuild after a wipe",  # :187-242: roots and children by name; post-order set_value
	 'b = tree(); frappe.db.sql("update `tabM5 Tree` set lft=0, rgt=0")\nr = ns_.rebuild_tree(TREE)\nt = tree()\nmust(sound(t) and t == b, t)\n[r, frappe.db.auto_commit_on_many_writes]', "run"),
	("qa1b rebuild two roots, NULL and empty parent",  # :204 takes both
	 'frappe.db.sql("update `tabM5 Tree Own` set lft=0, rgt=0"); ns_.rebuild_tree(OWN)\nt = tree(OWN)\nmust(sound(t), t)\nt', "run"),
	("qa1b rebuild leaves orphans and cycles alone",  # nodes no root reaches keep their old numbers
	 'rawnode("t-orphan", "nope", lft=77, rgt=78); rawnode("t-x", "t-y", lft=5, rgt=6); rawnode("t-y", "t-x", lft=7, rgt=8)\nns_.rebuild_tree(TREE)\nt = tree()\nmust(["t-orphan", 77, 78, None, "nope"] in t, t)\nt', "run"),
	("qa1b rebuild as Guest",  # no permission check in rebuild_tree itself
	 'frappe.db.sql("update `tabM5 Tree` set lft=0, rgt=0")\nr = as_user("Guest", lambda: out(lambda: ns_.rebuild_tree(TREE)))\nmust(sound(tree()), "not rebuilt")\nr', "run"),
	("qa1b rebuild_tree_for_doctype roles",  # :180-184 only_for System Manager
	 '[as_user(CLERK, lambda: out(lambda: ns_.rebuild_tree_for_doctype(TREE))), out(lambda: ns_.rebuild_tree_for_doctype(TREE)), mlog()]', "run"),
	("qa1b rebuild not a tree", '[out(lambda: ns_.rebuild_tree("M5 Order")), mlog(), frappe.db.auto_commit_on_many_writes]', "run"),  # title "Invalid Action"
	("qa1b rebuild failure leaves auto_commit on",  # :209-214: no finally
	 'def boom(*a, **k):\n  raise frappe.ValidationError("qa1b stop")\nwith patch_.object(ns_, "rebuild_node", boom):\n  r = out(lambda: ns_.rebuild_tree(TREE))\nmust(r[0] and r[0][0] == "raised", r)\n[r, frappe.db.auto_commit_on_many_writes]', "run"),
	("qa1b remove_subtree",  # :251-275: raw deletes, then the gap closes; clerk may delete, a user with no role may not
	 'r = as_user(OTHER, lambda: out(lambda: ns_.remove_subtree(TREE, "t-a")))\nn = len(tree()); ns_.remove_subtree(TREE, "t-a")\nt = tree()\nmust(n == 10 and len(t) == 6 and sound(t), t)\n[r, t, mlog()]', "run"),
]
SETUP = {
	"qa1b nsm add under a group": 'rawnode("t-new", "t-a")',
	"qa1b nsm add as a second root": 'rawnode("t-new", "")',
	"qa1b nsm add into an empty tree": 'frappe.db.sql("delete from `tabM5 Tree`"); rawnode("t-new", "")',
	"qa1b nsm add under a missing parent": 'rawnode("t-new", "nope")',
}
COLD_WARM, LIFECYCLE_QA, ALL_STATEMENTS = set(), set(), set()

# CASES nestedset documents (LIFECYCLE: writes, locking reads and transaction control)
_SNAP = '[r, t, sound(t), mlog()]'
TREE_DOC = [
	("qa1b tree insert leaf", 'd = new("t-n1", "t-b", lines=[{"item": "x", "qty": 1}])\nr = out(lambda: d.insert().name)\nt = tree()\nmust(len(t) == 11 and sound(t), t)\n[r, t, d.lft, d.rgt, d.old_parent, len(d.lines)]', "run"),
	("qa1b tree insert client lft rgt ignored",  # SECURITY 0.1 row 1; stock test_insert_ignores_client_tree_fields
	 'd = new("t-n1", "t-b", lft=1, rgt=100, old_parent="t-a")\nr = out(lambda: d.insert().name)\nt = tree()\nmust(sound(t), t)\n[r, t]', "run"),
	("qa1b tree insert root parent stored as",  # NULL or '': decides whether validate_one_root ever counts it (0.1 row 7)
	 'new("t-n1", "").insert(); new("t-n2", None).insert()\n[tree(), frappe.db.sql("select name, parent_m5_tree is null, old_parent is null from `tabM5 Tree` where name like \'t-n%\' order by name")]', "run"),
	("qa1b tree insert under a missing parent",  # refused by link validation, before nestedset
	 'r = out(lambda: new("t-n1", "nope").insert())\n[r, mlog(), tree()]', "run"),
	("qa1b tree insert under a missing parent, links ignored",  # now nestedset raises, after the row exists
	 'd = new("t-n1", "nope"); d.flags.ignore_links = True\nr = out(lambda: d.insert())\nmust(r[0] and r[0][0] == "raised", r)\nr', "run"),
	("qa1b tree save unchanged",  # still writes lft, rgt and old_parent
	 'd = frappe.get_doc(TREE, "t-a1"); b = tree(); d.amount = 5\nr = out(lambda: d.save().amount)\nmust(tree() == b and frappe.db.get_value(TREE, "t-a1", "amount") == 5, "not saved")\nr', "run"),
	("qa1b tree save client lft rgt ignored",  # SECURITY; stock test_save_ignores_client_tree_fields
	 'd = frappe.get_doc(TREE, "t-c"); b = tree(); d.lft = 1; d.rgt = 100; d.old_parent = "t-b"; d.amount = 7\nr = out(lambda: d.save().name)\nmust(frappe.db.get_value(TREE, "t-c", "amount") == 7, "not saved")\n[r, tree() == b, tree(), d.lft, d.rgt, d.old_parent]', "run"),
	("qa1b tree save lft zero does not add",  # 0, 0 from the client must not take the "add" branch
	 'd = frappe.get_doc(TREE, "t-c"); b = tree(); d.lft = 0; d.rgt = 0\nr = out(lambda: d.save().name)\n[r, tree() == b, tree()]', "run"),
	("qa1b tree save moves a group", 'd = frappe.get_doc(TREE, "t-a"); d.parent_m5_tree = "t-b"\nr = out(lambda: d.save().name)\nt = tree()\nmust(sound(t) and dict((x[0], x[4]) for x in t)["t-a"] == "t-b", t)\n[r, t]', "run"),
	("qa1b tree save to root", 'd = frappe.get_doc(TREE, "t-a"); d.parent_m5_tree = None\nr = out(lambda: d.save().name)\nt = tree()\nmust(sound(t), t)\n[r, t]', "run"),
	("qa1b tree save under its own descendant", 'd = frappe.get_doc(TREE, "t-a"); d.parent_m5_tree = "t-a2x"\nr = out(lambda: d.save())\nt = tree()\n' + _SNAP, "run"),
	("qa1b tree save reload in the middle",  # :65: fresh child rows and stored values after the save, before-save doc kept
	 'd = frappe.get_doc(TREE, "t-a1"); row = d.lines[0]; d.lines[0].qty = 9; d.amount = "12"; d.parent_m5_tree = "t-b"; d.flags.qa = 1; d.not_a_field = "x"\nd.save()\n'
	 '[d.lines[0] is row, d.lines[0].qty, type(d.amount).__name__, d.flags.qa, getattr(d, "not_a_field", "gone"), d.get_doc_before_save().parent_m5_tree, d.has_value_changed("parent_m5_tree"), d.has_value_changed("amount"), d.has_value_changed("lft")]', "run"),
	("qa1b tree save version",  # track_changes: what the Version records after the reload
	 'd = frappe.get_doc(TREE, "t-a1"); d.parent_m5_tree = "t-b"; d.save()\nv = frappe.db.sql("select data from tabVersion where docname=\'t-a1\' and ref_doctype=\'M5 Tree\'")\nmust(v, "no version")\n[json.loads(x[0]).get("changed") for x in v]', "run"),
	("qa1b tree group with children made a leaf",  # :368-373
	 'd = frappe.get_doc(TREE, "t-a"); d.is_group = 0\nr = out(lambda: d.save())\nt = tree()\n' + _SNAP, "run"),
	("qa1b tree group with cancelled children made a leaf",  # docstatus != 2 is filtered out
	 'frappe.db.sql("update `tabM5 Tree` set docstatus=2 where parent_m5_tree=\'t-b\'")\nd = frappe.get_doc(TREE, "t-b"); d.is_group = 0\n[out(lambda: d.save().is_group), mlog()]', "run"),
	# Changed: deletes t-b1. QA's t-a1 is the `node` of the fixture's own M5 Goal Entry q1b-e3, so stock refuses
	# the delete with LinkExistsError and the case's `must` fails there ("b1b tree delete a linked leaf" keeps it).
	("qa1b tree delete leaf", 'r = out(lambda: frappe.delete_doc(TREE, "t-b1"))\nt = tree()\nmust(len(t) == 9 and sound(t), t)\n' + _SNAP, "run"),
	("qa1b tree delete group with children",  # :327-332 NestedSetChildExistsError
	 'r = out(lambda: frappe.delete_doc(TREE, "t-a"))\nt = tree()\nmust(len(t) == 10, t)\n' + _SNAP, "run"),
	("qa1b tree delete an empty root",  # allowed: no allow_root_deletion attribute
	 'new("t-n1", "").insert()\nr = out(lambda: frappe.delete_doc(TREE, "t-n1"))\nt = tree()\nmust(len(t) == 10, t)\n' + _SNAP, "run"),
	("qa1b tree rename a group",  # children's parent by the link update, old_parent by after_rename
	 'r = out(lambda: frappe.rename_doc(TREE, "t-a", "t-z"))\nt = tree()\nmust("t-z" in [x[0] for x in t] and sound(t), t)\n' + _SNAP, "run"),
	("qa1b tree merge leaf into leaf",  # 0.1 row 9: rebuilt with the old node, then on_trash shifts again
	 'r = out(lambda: frappe.rename_doc(TREE, "t-b1", "t-b2", merge=True))\nt = tree()\nmust(len(t) == 9, t)\n' + _SNAP, "run"),
	("qa1b tree merge group into group", 'r = out(lambda: frappe.rename_doc(TREE, "t-a", "t-b", merge=True))\nt = tree()\nmust(len(t) == 9, t)\n' + _SNAP, "run"),
	("qa1b tree merge group into leaf",  # :334-341 NestedSetInvalidMergeError
	 'r = out(lambda: frappe.rename_doc(TREE, "t-a", "t-c", merge=True))\nt = tree()\nmust(len(t) == 10, t)\n' + _SNAP, "run"),
	("qa1b tree merge leaf into group", 'r = out(lambda: frappe.rename_doc(TREE, "t-c", "t-b", merge=True))\nt = tree()\n' + _SNAP, "run"),
	("qa1b tree insert clears the user's permissions",  # :283-294: without the hdel the user cannot see the new node
	 'def go():\n  a = frappe.has_permission(TREE, "read", "t-a1")\n  d = new("t-n1", "t-a").insert()\n  return [a, bool(rraw().hexists(f"{frappe.conf.db_name}|user_permissions", TREEUSER)), frappe.has_permission(TREE, "read", d.name), frappe.has_permission(TREE, "read", "t-c")]\n'
	 'r = as_user(TREEUSER, go); forget_user(TREEUSER)\nmust(r[0] is True, r)\nr', "run"),
	("qa1b tree insert in import keeps the cache",  # frappe.flags.in_import returns early
	 'def go():\n  frappe.has_permission(TREE, "read", "t-a1"); frappe.flags.in_import = True\n  try:\n    new("t-n1", "t-a").insert()\n  finally:\n    frappe.flags.in_import = False\n  return bool(rraw().hexists(f"{frappe.conf.db_name}|user_permissions", TREEUSER))\n'
	 'r = as_user(TREEUSER, go); forget_user(TREEUSER)\nr', "run"),
	("qa1b tree create outside the permitted branch",  # permissions.py:394-399: the parent or an ancestor must be allowed
	 'r = as_user(TREEUSER, lambda: [out(lambda: new("t-n1", "t-a2").insert().name), out(lambda: new("t-n2", "t-b").insert().name), out(lambda: new("t-n3", "").insert().name)]); forget_user(TREEUSER)\n[r, mlog(), len(tree())]', "run"),
	("qa1b own second root allowed",  # no validate_one_root
	 'r = out(lambda: new("o-n", "", OWN).insert().name)\nt = tree(OWN)\n' + _SNAP, "run"),
	("qa1b own one_root",  # a new root with a None parent passes (only '' is counted), one with '' is refused
	 'frappe.flags.qa_tree = {"one_root": 1}\nr = [out(lambda: new("o-n1", None, OWN).insert().name), out(lambda: new("o-n2", "", OWN).insert().name)]\nt = tree(OWN)\n' + _SNAP, "run"),
	("qa1b own one_root both empty",  # two parents that are certainly '': NestedSetMultipleRootsError
	 'frappe.db.sql("update `tabM5 Tree Own` set reports_to=\'\' where name=\'o-1\'"); frappe.flags.qa_tree = {"one_root": 1}\nd = frappe.get_doc(OWN, "o-9"); r = out(lambda: d.save())\nt = tree(OWN)\nmust(r[0] and r[0][0] == "raised", r)\n' + _SNAP, "run"),
	("qa1b own ignore_update_nsm then rebuild",  # erpnext chart_of_accounts.py:69-74, company.py:632-635
	 'frappe.local.flags.ignore_update_nsm = True\nnew("o-n1", "o-9", OWN).insert(); new("o-n2", "o-n1", OWN).insert(); mid = tree(OWN)\nfrappe.local.flags.ignore_update_nsm = False\nns_.rebuild_tree(OWN)\nt = tree(OWN)\nmust(mid[0][1] == 0 and sound(t), [mid, t])\n[mid, t]', "run"),
	("qa1b own plain update_nsm",  # crm: no validate_ledger, so a leaf may keep children
	 'frappe.flags.qa_tree = {"update": "plain"}\nd = frappe.get_doc(OWN, "o-2"); d.is_group = 0; d.reports_to = "o-9"\nr = out(lambda: d.save().name)\nt = tree(OWN)\nmust(sound(t), t)\n' + _SNAP, "run"),
	("qa1b own before-save doc after the reload",  # hrms goal.py
	 'frappe.flags.qa_tree = {"seen": []}\nd = frappe.get_doc(OWN, "o-3"); d.reports_to = "o-9"; d.save()\nnew("o-n1", "o-9", OWN).insert()\nmust(frappe.flags.qa_tree["seen"], "on_update not run")\nfrappe.flags.qa_tree["seen"]', "run"),
	("qa1b own delete root, argument ignored",  # on_trash(allow_root_deletion=True), no attribute: allowed
	 'r = out(lambda: frappe.delete_doc(OWN, "o-9"))\nt = tree(OWN)\nmust(len(t) == 3, t)\n' + _SNAP, "run"),
	("qa1b own delete root, attribute False",  # "Root M5 Tree Own cannot be deleted", even with the argument True
	 'frappe.flags.qa_tree = {"trash": "guard"}\nr = out(lambda: frappe.delete_doc(OWN, "o-9"))\nt = tree(OWN)\nmust(len(t) == 4, t)\n' + _SNAP, "run"),
	("qa1b own on_trash validate then update_nsm",  # the parent is not cleared first, so nothing moves out of the way
	 'frappe.flags.qa_tree = {"trash": "own"}\nr = [out(lambda: frappe.delete_doc(OWN, "o-2")), out(lambda: frappe.delete_doc(OWN, "o-3"))]\nt = tree(OWN)\n' + _SNAP, "run"),
	("qa1b own on_trash without update_nsm",  # crm: the gap stays
	 'frappe.flags.qa_tree = {"trash": "none"}\nr = out(lambda: frappe.delete_doc(OWN, "o-3"))\nt = tree(OWN)\nmust(len(t) == 3, t)\n' + _SNAP, "run"),
	("qa1b own rename returns the new name", 'r = out(lambda: frappe.rename_doc(OWN, "o-2", "o-z"))\nt = tree(OWN)\nmust("o-z" in [x[0] for x in t], t)\n' + _SNAP, "run"),
	("qa1b tree on_trash rollback flag",  # :319-325: DoesNotExistError swallowed only with flags.on_rollback
	 'd = frappe.get_doc(TREE, "t-c"); frappe.db.sql("delete from `tabM5 Tree` where name=\'t-c\'")\na = out(lambda: d.on_trash()); m1 = mlog(); frappe.local.message_log = []\nd.flags.on_rollback = True\nb = out(lambda: d.on_trash())\n[a, m1, b, mlog()]', "run"),
]
LIFECYCLE_QA |= {c[0] for c in TREE_DOC}

# CASES background jobs
_J = '{"job_id": "qa1b-j-1", "job_name": "qa1b-name", "queue": "short"}'
JOBS_1B = [
	("qa1b job ids",  # background_jobs.py:777-789  # ran
	 '[bj_.create_job_id("a:b:c"), bj_.create_job_id("x"), bj_.create_job_id(bj_.create_job_id("x")), len(bj_.create_job_id()) - len(frappe.local.site), bj_.create_job_id("") != bj_.create_job_id("")]', "run"),
	("qa1b job id not a string", 'out(lambda: bj_.create_job_id(5))', "run"),  # AttributeError on .replace  # ran
	("qa1b queues timeout",  # :101-121: order, values, one shared dict  # ran
	 '[list(bj_.get_queues_timeout().items()), bj_.get_queues_timeout() is bj_.get_queues_timeout()]', "run"),
	("qa1b queues timeout patched dict",  # erpnext test_process_payment_reconciliation.py:82-84
	 'with patch_.dict(bj_.get_queues_timeout(), {"qa1b-q": 77}):\n  a = [bj_.get_queue("qa1b-q").name, list(bj_.get_queues_timeout())]\n[a, out(lambda: bj_.get_queue("qa1b-q")), mlog()]', "run"),
	("qa1b get_queue",  # :663-672, :750-757
	 'q = bj_.get_queue("long")\n[q.name, type(q).__module__, type(q).__name__, q._is_async, bj_.get_queue("short", is_async=False)._is_async, bj_.get_queue(qtype="default").name, bool(q.connection.ping())]', "run"),
	("qa1b get_queue unknown",  # :686-687 the text lists the queues in order; case matters  # ran
	 '[out(lambda: bj_.get_queue("nope")), out(lambda: bj_.get_queue("Short")), out(lambda: bj_.get_queue(None)), out(lambda: bj_.get_queue("")), mlog()]', "run"),
	("qa1b get_job forms",  # erpnext transaction_deletion_record.py:682 .get_id(); hrms attendance.py:407 .id
	 f'r = with_jobs(lambda ids: [(j := bj_.get_job("qa1b-j-1")).id == ids[0], j.get_id(), j.origin, str(j.get_status()), j.kwargs["job_name"], j.kwargs["method"], sorted(j.kwargs), bj_.get_job(ids[0]), bj_.get_job("qa1b-none")], {_J})\nmust(r[0][0] is True, r)\nr', "run"),
	("qa1b get_job id with a colon",  # enqueue and get_job both turn ":" into "|"
	 'r = with_jobs(lambda ids: [ids[0], bj_.get_job("qa1b-j:1:x") is not None, bj_.is_job_enqueued("qa1b-j:1:x"), bj_.is_job_enqueued("qa1b-j|1|x")], {"job_id": "qa1b-j:1:x"})\nmust(r[0][1] is True, r)\nr', "run"),
	("qa1b is_job_enqueued by status",  # :792-793: queued and started only
	 f'def go(ids):\n  j = bj_.get_job("qa1b-j-1"); r = {{"new": bj_.is_job_enqueued("qa1b-j-1")}}\n  for s in ("started", "finished", "failed", "deferred", "scheduled", "canceled", "stopped", "queued"):\n    j.set_status(s); r[s] = bj_.is_job_enqueued("qa1b-j-1")\n  return r\n'
	 f'r = with_jobs(go, {_J})\nmust(r[0]["new"] is True and r[0]["finished"] is False, r)\nr', "run"),
	("qa1b is_job_enqueued missing", '[bj_.is_job_enqueued("qa1b-none"), bj_.is_job_enqueued(""), bj_.is_job_enqueued(None)]', "run"),
	("qa1b is_job_enqueued after it is gone", f'r = with_jobs(lambda ids: bj_.is_job_enqueued("qa1b-j-1"), {_J})\nmust(r[0] is True, r)\n[r, bj_.is_job_enqueued("qa1b-j-1")]', "run"),
	("qa1b get_jobs by job_name",  # erpnext: get_jobs(site=frappe.local.site, key="job_name")[frappe.local.site]
	 f'r = with_jobs(lambda ids: [bj_.get_jobs(site=frappe.local.site, key="job_name")[frappe.local.site], bj_.get_jobs(site=frappe.local.site, queue="short")[frappe.local.site], bj_.get_jobs(site=frappe.local.site, queue=["long"])[frappe.local.site]], {_J})\n'
	 'must("qa1b-name" in r[0][0], r)\nr', "run"),
	("qa1b get_jobs by inner argument",  # :602-604: a key found only in the job's own arguments
	 'r = with_jobs(lambda ids: [bj_.get_jobs(site=frappe.local.site, key="qa_arg")[frappe.local.site], bj_.get_jobs(site=frappe.local.site, key="user")[frappe.local.site]], {"qa_arg": "deep"}, {"qa_arg": "two", "queue": "long"}, {})\nmust(r[0][0] == ["deep", "two"], r)\nr', "run"),
	("qa1b get_jobs missing site is an empty list",  # defaultdict, and reading it adds the key
	 'r = bj_.get_jobs(site="qa1b-none.localhost")\n[type(r).__name__, dict(r), r["qa1b-none.localhost"], dict(r)]', "run"),
	("qa1b get_jobs other site",  # filtered by site; site=None returns every site
	 'def go(ids):\n  j = bj_.get_job("qa1b-j-1"); j.kwargs = {**j.kwargs, "site": "qa1b-other.localhost"}; j.save()\n  a = bj_.get_jobs(key="job_name")\n  return [bj_.get_jobs(site=frappe.local.site, key="job_name")[frappe.local.site], a["qa1b-other.localhost"]]\n'
	 f'r = with_jobs(go, {_J})\nmust(r[0][1] == ["qa1b-name"], r)\nr', "run"),
	("qa1b get_jobs job without a site",  # :616-617 prints and goes on; the printed dict is not compared
	 'def go(ids):\n  import contextlib, io\n  j = bj_.get_job("qa1b-j-1"); j.kwargs = {k: v for k, v in j.kwargs.items() if k != "site"}; j.save(); b = io.StringIO()\n  with contextlib.redirect_stdout(b):\n    x = bj_.get_jobs(site=frappe.local.site, key="job_name")[frappe.local.site]\n  return [x, b.getvalue().startswith("No site found in job")]\n'
	 f'with_jobs(go, {_J}, {{"job_name": "qa1b-two"}})', "run"),
	("qa1b get_jobs skips a job that no longer loads",  # :655-660; stock test_get_jobs_skips_job_with_renamed_method
	 'def go(ids):\n  import zlib\n  rqc().hset(f"rq:job:{ids[0]}", "data", zlib.compress(b"\\x80\\x05cqa1b_gone\\nfn\\n."))\n  return bj_.get_jobs(site=frappe.local.site, key="job_name")[frappe.local.site]\n'
	 f'r = with_jobs(go, {_J}, {{"job_name": "qa1b-two"}})\nmust(r[0] == ["qa1b-two"], r)\nr', "run"),
	("qa1b get_jobs unknown queue", '[out(lambda: bj_.get_jobs(queue="nope")), mlog()]', "run"),
	("qa1b FrappeWorker construction",  # erpnext test_process_payment_reconciliation.py:84
	 'import rq\nq = bj_.get_queue("short"); w = bj_.FrappeWorker([q], connection=q.connection, name="qa1b-w")\n[issubclass(bj_.FrappeWorker, rq.Worker), w.name, w.queue_names(), type(w).__name__, w.connection is q.connection]', "run"),
	("qa1b FrappeWorker running job seen",  # erpnext :90-120: a started job is still in get_jobs
	 'def go(ids):\n  q = bj_.get_queue("short"); w = bj_.FrappeWorker([q], connection=q.connection, name="qa1b-w"); j = bj_.get_job("qa1b-j-1")\n  w.register_birth()\n  try:\n    q.remove(j); a = bj_.get_jobs(site=frappe.local.site, key="job_name")[frappe.local.site]\n    w.prepare_job_execution(j); b = bj_.get_jobs(site=frappe.local.site, key="job_name")[frappe.local.site]\n    c = bj_.is_job_enqueued("qa1b-j-1"); w.set_current_job_id(None)\n    return [a, b, c]\n  finally:\n    w.register_death()\n'
	 f'r = with_jobs(go, {_J})\nmust(r[0][1] == ["qa1b-name"], r)\nr', "run"),
	("qa1b FrappeWorker work forces with_scheduler off",  # :472-489: starts frappe's scheduler thread, never rq's
	 'import rq\ngot = []\nq = bj_.get_queue("short"); w = bj_.FrappeWorker([q], connection=q.connection, name="qa1b-w")\n'
	 'with patch_.object(rq.Worker, "work", lambda self, *a, **k: got.append(["work", list(a), sorted(k.items())])), patch_.object(rq.Worker, "run_maintenance_tasks", lambda self, *a, **k: got.append(["maintenance"])), patch_.object(sch_, "start_scheduler", lambda: got.append(["scheduler"])):\n'
	 '  w.work(burst=True, with_scheduler=True); w.run_maintenance_tasks()\n  import time; time.sleep(0.3)\nmust(["scheduler"] in got, got)\nsorted(got, key=repr)', "run"),
	("qa1b scheduler inactive",  # scheduler.py:153-180: the first set flag wins; the value is a bool
	 'f = sch_.is_scheduler_inactive\noff = {"maintenance_mode": 0, "pause_scheduler": 0, "disable_scheduler": 0}\n'
	 'r = [with_setting("enable_scheduler", v, lambda: [with_conf({**off, **c}, f) for c in ({}, {"maintenance_mode": 1}, {"pause_scheduler": 1}, {"disable_scheduler": 1})]) for v in ("1", "0")]\n'
	 'must(r[0][0][0] is False and r[1][0][0] is True, r)\nr', "run"),
	("qa1b scheduler inactive message",  # cprint prints only with a terminal; patched so the texts compare
	 'import os\noff = {"maintenance_mode": 0, "pause_scheduler": 0, "disable_scheduler": 0}\nwith patch_.object(os, "get_terminal_size", lambda *a: (80, 24)):\n'
	 '  r = with_setting("enable_scheduler", "0", lambda: [with_conf({**off, **c}, lambda: sch_.is_scheduler_inactive()) for c in ({}, {"maintenance_mode": 1}, {"pause_scheduler": 1}, {"disable_scheduler": 1})] + [with_conf(off, lambda: sch_.is_scheduler_inactive(verbose=False))])\n'
	 'must(r[1][1], r)\nr', "run"),
]

# CASES passwords (every statement compared, through normalise_1b)
_GOOD = 'pw_.update_password(OTHER, QA1B_PWD)\n'
PASSWORDS = [
	("qa1b pwd update then check",  # password.py:137-170, 100-130: returns the stored name
	 _GOOD + 'r = pw_.check_password(OTHER, QA1B_PWD)\nmust(r == OTHER, r)\n[r, pwrow("User", OTHER)]', "run"),
	("qa1b pwd app forms",  # crm api/user.py:33, 41
	 'pw_.update_password(user=OTHER, pwd=QA1B_PWD, logout_all_sessions=False)\n[pw_.check_password(OTHER, QA1B_PWD), out(lambda: pw_.check_password(OTHER, "wrong")), mlog()]', "run"),
	("qa1b pwd wrong and missing",  # one class, one text, no message log, and no timing hint in the text
	 _GOOD + '[out(lambda: pw_.check_password(OTHER, "wrong")), out(lambda: pw_.check_password("nobody@example.com", "x")), out(lambda: pw_.check_password(None, "x")), out(lambda: pw_.check_password("nobody@example.com", None)), mlog()]', "run"),
	("qa1b pwd wrong is 401", _GOOD + 'try:\n  pw_.check_password(OTHER, "wrong"); r = None\nexcept Exception as e:\n  r = [type(e).__module__, type(e).__name__, getattr(e, "http_status_code", None)]\nmust(r, "accepted")\nr', "run"),
	("qa1b pwd name in another case",  # "lettercase agnostic": the stored name comes back
	 _GOOD + 'pw_.check_password(OTHER.upper(), QA1B_PWD)', "run"),
	("qa1b pwd None against a stored hash", _GOOD + 'out(lambda: pw_.check_password(OTHER, None))', "run"),  # passlib's TypeError
	("qa1b pwd odd passwords",  # empty, NUL, non-ASCII composed and decomposed, bytes, 4096 and 4097 characters
	 'def one(p, q=None):\n  a = out(lambda: pw_.update_password(OTHER, p))\n  return [a, out(lambda: pw_.check_password(OTHER, p if q is None else q))]\n'
	 '[one(""), one("a\\0b"), one("p\\u00e9"), one("p\\u00e9", "pe\\u0301"), one(b"bytes"), one("bytes", b"bytes"), one("x" * 4096), one("x" * 4097), one(5), one(None)]', "run"),
	("qa1b pwd trailing space and case", _GOOD + '[out(lambda: pw_.check_password(OTHER, QA1B_PWD + " ")), out(lambda: pw_.check_password(OTHER, QA1B_PWD.upper()))]', "run"),
	("qa1b pwd fixed hash",  # a hash made outside passlib, 1000 rounds: accepted, and NOT rehashed (needs_update is False)  # ran
	 'rawauth(OTHER, pbkdf2("qa1b-fixed"))\nb = pwrow("User", OTHER)\nr = pw_.check_password(OTHER, "qa1b-fixed")\nmust(b[2] == "1000", b)\n[r, b, pwrow("User", OTHER)]', "run"),
	("qa1b pwd unusable stored value",  # passlib's own errors: not AuthenticationError
	 'r = []\nfor i, v in enumerate(("junk", "", "$2b$12$abcdefghijklmnopqrstuuDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDD")):\n  rawauth(f"qa1b-{i}", v); r.append(out(lambda: pw_.check_password(f"qa1b-{i}", "x")))\nr', "run"),
	("qa1b pwd other doctype and field",
	 'pw_.update_password("q1b-g1", QA1B_PWD, "M5 Goal", "pin")\n[pw_.check_password("q1b-g1", QA1B_PWD, "M5 Goal", "pin"), pw_.check_password("q1b-g1", QA1B_PWD, doctype="M5 Goal", fieldname="pin"), out(lambda: pw_.check_password("q1b-g1", QA1B_PWD)), pwrow("M5 Goal", "q1b-g1", "pin")]', "run"),
	("qa1b pwd update over an encrypted value",  # update_password resets encrypted to 0 (:151-155)
	 'pw_.set_encrypted_password("User", OTHER, "enc-1")\na = pwrow("User", OTHER); pw_.update_password(OTHER, QA1B_PWD)\nmust(a[0] == 1, a)\n[a, pwrow("User", OTHER), out(lambda: pw_.get_decrypted_password("User", OTHER)), pw_.check_password(OTHER, QA1B_PWD)]', "run"),
	("qa1b pwd encrypt over a hashed value",  # 0.1 row 14: encrypted stays 0, so neither reader works
	 _GOOD + 'pw_.set_encrypted_password("User", OTHER, "enc-1")\nb = pwrow("User", OTHER)\nmust(b[1] == "fernet", b)\n[b, out(lambda: pw_.get_decrypted_password("User", OTHER)), out(lambda: pw_.check_password(OTHER, "enc-1")), mlog()]', "run"),
	("qa1b pwd login failure counter",  # :120-124: dropped on success unless delete_tracker_cache=False
	 _GOOD + 'k = lambda: frappe.cache.hget("login_failed_count", OTHER)\nr = []\nfrappe.cache.hset("login_failed_count", OTHER, 2); out(lambda: pw_.check_password(OTHER, "wrong")); r.append(k())\npw_.check_password(OTHER, QA1B_PWD, delete_tracker_cache=False); r.append(k())\n'
	 'pw_.check_password(OTHER, QA1B_PWD); r.append(k())\nr.append(bool(rraw().hexists(f"{frappe.conf.db_name}|login_failed_count", OTHER)))\nmust(r[0] == 2, r)\nr', "run"),
	("qa1b pwd logout with no sessions",  # force=True, keep_current=True: one read, no commit
	 'pw_.update_password(OTHER, QA1B_PWD, logout_all_sessions=True)\npwrow("User", OTHER)', "run"),
	("qa1b enc round trip",  # :23-60; positional and keyword forms
	 'pw_.set_encrypted_password("M5 Goal", "q1b-g1", "s3cret", "token")\nr = [pw_.get_decrypted_password("M5 Goal", "q1b-g1", "token"), pw_.get_decrypted_password("M5 Goal", "q1b-g1", fieldname="token", raise_exception=False), pwrow("M5 Goal", "q1b-g1", "token")]\nmust(r[0] == "s3cret", r)\nr', "run"),
	("qa1b enc single doctype form",  # crm: (DT, DT, value, field)
	 'S = "M5 Settings"\npw_.set_encrypted_password(S, S, "tok", "auth_token"); pw_.set_encrypted_password(S, S, "tok2", "auth_token")\n[pw_.get_decrypted_password(S, S, "auth_token"), frappe.db.sql("select count(*) from __Auth where doctype=%s", S)]', "run"),
	("qa1b enc values",  # "" is stored and read back as ""; None and int raise TypeError in encode()  # ran
	 'def one(v):\n  a = out(lambda: pw_.set_encrypted_password("M5 Goal", "q1b-g1", v, "token"))\n  return [a, out(lambda: pw_.get_decrypted_password("M5 Goal", "q1b-g1", "token")), pw_.remove_encrypted_password("M5 Goal", "q1b-g1", "token")]\n'
	 '[one(""), one("\\u0645\\u0631\\u062d\\u0628\\u0627 \\U0001f511"), one("a\\nb\\0c"), one(b"by"), one(None), one(5)]', "run"),
	("qa1b enc missing",  # raises with a message; raise_exception=False gives None and no message  # ran
	 '[out(lambda: pw_.get_decrypted_password("Bank", "nope", "plaid_access_token")), mlog(), frappe.local.message_log.clear(), pw_.get_decrypted_password("Bank", "nope", "plaid_access_token", raise_exception=False), mlog()]', "run"),
	("qa1b enc undecryptable",  # 0.1 row 15: None, but the message stays
	 'rawauth("q1b-g1", "not-a-token", 1, "M5 Goal", "token")\na = [out(lambda: pw_.get_decrypted_password("M5 Goal", "q1b-g1", "token", raise_exception=False)), mlog()]\nfrappe.local.message_log.clear()\nb = [out(lambda: pw_.get_decrypted_password("M5 Goal", "q1b-g1", "token")), mlog()]\nmust(a[0][0] is None and len(a[1]) == 1, a)\n[a, b]', "run"),
	("qa1b enc made with another key",  # a valid token under a different key: same text
	 'from cryptography.fernet import Fernet\nrawauth("q1b-g1", pw_.encrypt("x", Fernet.generate_key().decode()), 1, "M5 Goal", "token")\n[out(lambda: pw_.get_decrypted_password("M5 Goal", "q1b-g1", "token", False)), mlog()]', "run"),
	("qa1b enc empty stored value", 'rawauth("q1b-g1", "", 1, "M5 Goal", "token")\n[out(lambda: pw_.get_decrypted_password("M5 Goal", "q1b-g1", "token")), pw_.get_decrypted_password("M5 Goal", "q1b-g1", "token", False)]', "run"),
	("qa1b enc too long",  # :68-73: __Auth.password is TEXT; frappe.throw(..., exc=e) raises the database's error object
	 'r = out(lambda: pw_.set_encrypted_password("M5 Goal", "q1b-g1", "x" * 60000, "token"))\nmust(r[0] and r[0][0] == "raised", r)\n[r[0][:2], str(r[0][2])[:80], mlog()]', "run"),
	("qa1b enc a hashed row is not decrypted", _GOOD + '[out(lambda: pw_.get_decrypted_password("User", OTHER)), pw_.get_decrypted_password("User", OTHER, raise_exception=False)]', "run"),
	("qa1b enc remove",  # :79-80: no encrypted filter, so a hashed row goes too; missing is silent
	 _GOOD + 'pw_.set_encrypted_password("M5 Goal", "q1b-g1", "x", "token"); a = [pwrow("User", OTHER) is not None, pwrow("M5 Goal", "q1b-g1", "token") is not None]\n'
	 'r = [pw_.remove_encrypted_password("M5 Goal", "q1b-g1", "token"), pw_.remove_encrypted_password("User", OTHER), pw_.remove_encrypted_password("User", OTHER)]\nmust(a == [True, True], a)\n[r, pwrow("User", OTHER), pwrow("M5 Goal", "q1b-g1", "token")]', "run"),
	("qa1b enc name comparison is the collation's", 'pw_.set_encrypted_password("M5 Goal", "q1b-g1", "x", "token")\n[pw_.get_decrypted_password("M5 Goal", "Q1B-G1", "token"), pw_.get_decrypted_password("m5 goal", "q1b-g1 ", "TOKEN", False)]', "run"),
]

# CASES users
_SM = 'mkuser("qa1b-s1@example.com", "Ann", "Lee", ["System Manager"], 1)\nmkuser("qa1b-s2@example.com", "S\\u00f8ren", "O\'Neil, Jr", ["System Manager", "M5 Clerk"], 2)\nmkuser("qa1b-s3@example.com", "Off", None, ["System Manager"], 3, enabled=0)\nmkuser("qa1b-s4@example.com", "Gone", None, ["System Manager"], 4, docstatus=2)\nmkuser("qa1b-s5@example.com", None, None, ["System Manager"], 5)\n'
USERS_1B = [
	("qa1b user fullname",  # user.py:314-323 CONCAT_WS(' ', first_name, last_name), or ""
	 'mkuser("qa1b-u1@example.com", "Ann", "Lee"); mkuser("qa1b-u2@example.com", None, "Lee", n=2); mkuser("qa1b-u3@example.com", None, None, n=3); mkuser("qa1b-u4@example.com", "", " x ", n=4)\n'
	 'r = [uu_.get_user_fullname(f"qa1b-u{i}@example.com") for i in (1, 2, 3, 4)]\nmust(r[0] == "Ann Lee", r)\nr', "run"),
	("qa1b user fullname session and missing",  # crm: get_user_fullname(frappe.session["user"])  # ran
	 '[as_user(CLERK, lambda: uu_.get_user_fullname(frappe.session["user"])), uu_.get_user_fullname("nobody"), uu_.get_user_fullname(None), uu_.get_user_fullname("")]', "run"),
	("qa1b user fullname ignores full_name", 'mkuser("qa1b-u1@example.com", "Ann", "Lee", full_name="Someone Else")\nuu_.get_user_fullname("qa1b-u1@example.com")', "run"),
	("qa1b user system managers",  # :339-372: enabled, not docstatus 2, newest first, formataddr quoting and encoding
	 _SM + 'r = [uu_.get_system_managers(), uu_.get_system_managers(only_name=True), uu_.get_system_managers(True), uu_.get_system_managers(only_email=True)]\nmust(r[1][-2:] == ["qa1b-s2@example.com", "qa1b-s1@example.com"], r)\nr', "run"),
	("qa1b user system managers both flags", _SM + 'uu_.get_system_managers(only_name=True, only_email=True)', "run"),  # only_name wins
	("qa1b user system managers duplicate role",  # a join with no DISTINCT: listed twice
	 _SM + 'hasrole("qa1b-dup", "qa1b-s1@example.com", "System Manager", idx=9)\nuu_.get_system_managers(only_name=True)', "run"),
	("qa1b user system managers parenttype",  # a Has Role row of another parent type is ignored here
	 'hasrole("qa1b-page", OTHER, "System Manager", parenttype="Page")\nr = [uu_.get_system_managers(only_name=True), sorted(uu_.get_users_with_role("System Manager"))]\nmust(r[1] == [OTHER], r)\nr', "run"),  # ... but not by get_users_with_role
	("qa1b user users with role",  # :463-479: DISTINCT, enabled, never Administrator. No ORDER BY, so sorted here
	 _SM + 'hasrole("qa1b-dup", "qa1b-s1@example.com", "System Manager", idx=9)\nr = [sorted(uu_.get_users_with_role(x)) for x in ("System Manager", "M5 Clerk", "nope", "", None, "system manager")]\nmust(r[0].count("qa1b-s1@example.com") == 1 and DISABLED not in r[1], r)\nr', "run"),
	("qa1b user administrator and guest left out",  # Administrator is skipped by name; Guest is not
	 'hasrole("qa1b-adm", "Administrator", "M5 Clerk", idx=99); hasrole("qa1b-gst", "Guest", "M5 Clerk", idx=99)\nr = sorted(uu_.get_users_with_role("M5 Clerk"))\nmust("Administrator" not in r, r)\nr', "run"),
	("qa1b user is_website_user",  # :430-431: a bool; missing user False; default is the session user  # ran
	 'r = [uu_.is_website_user(u) for u in (WEB, CLERK, "Guest", "Administrator", "nobody@example.com")]\nmust(r[0] is True, r)\n[r, uu_.is_website_user(), as_user(WEB, uu_.is_website_user), as_user("Guest", uu_.is_website_user), uu_.is_website_user(username=WEB), uu_.is_website_user("")]', "run"),
	("qa1b user is_website_user missing leaves no message", '[uu_.is_website_user("nobody@example.com"), mlog()]', "run"),
]
SETUP["qa1b user is_website_user"] = 'forget_user(WEB, CLERK, "Guest", "Administrator", "nobody@example.com"); cold5b()'
SETUP["qa1b user is_website_user missing leaves no message"] = 'forget_user("nobody@example.com"); cold5b()'
COLD_WARM |= {"qa1b user is_website_user"}

ADD_ROLE = [
	("qa1b add_role new role",  # user.py:375-376, core/doctype/user/user.py:826-830: a whole save
	 'frappe.db.sql("insert into tabRole (name, role_name, desk_access, creation, modified, owner, modified_by, docstatus) values (\'QA1B Role\', \'QA1B Role\', 0, now(), now(), \'Administrator\', \'Administrator\', 0)")\n'
	 'r = out(lambda: uu_.add_role(FOLLOW, "QA1B Role"))\nn = frappe.db.sql("select role from `tabHas Role` where parent=%s order by idx", FOLLOW, pluck=True)\nr2 = "QA1B Role" in frappe.get_roles(FOLLOW)\nforget_user(FOLLOW)\nmust("QA1B Role" in n, [r, n])\n[r, n, r2, mlog()]', "run"),
	("qa1b add_role already there",  # no new row, but the user is still saved
	 'r = out(lambda: uu_.add_role(FOLLOW, "M5 Clerk"))\nn = frappe.db.sql("select role from `tabHas Role` where parent=%s", FOLLOW, pluck=True); forget_user(FOLLOW)\n[r, n]', "run"),
	("qa1b add_role makes a website user a system user",  # set_system_user: M5 Clerk has desk access
	 'r = out(lambda: uu_.add_role(WEB, "M5 Clerk"))\nt = frappe.db.get_value("User", WEB, "user_type"); forget_user(WEB)\nmust(t == "System User", [r, t])\n[r, t]', "run"),
	("qa1b add_role unknown role", 'r = out(lambda: uu_.add_role(FOLLOW, "QA1B Nope")); forget_user(FOLLOW)\n[r, mlog()]', "run"),
	("qa1b add_role missing user", '[out(lambda: uu_.add_role("nobody@example.com", "M5 Clerk")), mlog()]', "run"),
	("qa1b add_role as a clerk",  # SECURITY: no ignore_permissions, so a clerk cannot give himself System Manager
	 'r = as_user(CLERK, lambda: [out(lambda: uu_.add_role(CLERK, "System Manager")), out(lambda: uu_.add_role(OTHER, "System Manager"))])\nn = frappe.db.sql("select parent from `tabHas Role` where role=\'System Manager\' and parent in %s", ((CLERK, OTHER),), pluck=True); forget_user(CLERK, OTHER)\n[r, n, mlog()]', "run"),
	("qa1b add_role disabled role", 'frappe.db.sql("update tabRole set disabled=1 where name=\'M5 Clerk\'")\nr = out(lambda: uu_.add_role(OTHER, "M5 Clerk")); n = frappe.db.sql("select role from `tabHas Role` where parent=%s", OTHER, pluck=True); forget_user(OTHER)\n[r, n, mlog()]', "run"),  # remove_disabled_roles drops it silently
]
LIFECYCLE_QA |= {c[0] for c in ADD_ROLE}

# CASES redis_cache (no SQL; every case ends in wipe_keys)
REDIS_CACHE = [
	("qa1b rc hit and key",  # caching.py:188-203: integer arguments give one key in every process
	 'f, c = counted(lambda x: {"x": x})\nr = [f(1), f(1), f(2)]; fresh(); r += [f(1), len(c), rkeys("qa1b."), rttl("qa1b.")]\nmust(r[4] == 2, r)\nwipe_keys(r)', "run"),
	("qa1b rc three decorator forms",  # @redis_cache, @redis_cache(), @redis_cache(ttl=...)
	 'g = lambda: 5\ng.__module__, g.__qualname__ = "qa1b", "g"\nh = ca_.redis_cache()(g)\na = [h(), h.ttl, rttl("qa1b.g")]\nf, c = counted(7, ttl=50); a += [f(), f.ttl, rttl("qa1b.fn")]\nf, c = counted(7, name="nn", ttl=None); a += [f(), f.ttl, rttl("qa1b.nn")]\nwipe_keys(a)', "run"),
	("qa1b rc None is cached",  # :195-198: an existing key holding None is a hit
	 'f, c = counted(None)\nr = [f(), f()]; fresh(); r += [f(), len(c)]\nmust(r[3] == 1, r)\nwipe_keys(r)', "run"),
	("qa1b rc falsy results", 'r = []\nfor i, v in enumerate((0, "", [], {}, False)):\n  f, c = counted(v, name=f"z{i}")\n  f(); fresh(); r.append([f(), len(c)])\nwipe_keys(r)', "run"),
	("qa1b rc keyword against positional",  # different keys; keyword keys hold hash(object()), so only counted
	 'f, c = counted(lambda x=0: x)\nr = [f(1), f(x=1), f(x=1), len(c), len(rkeys("qa1b."))]\nwipe_keys(r)', "run"),
	("qa1b rc one and true share a key", 'f, c = counted(lambda x: str(x))\nr = [f(1), f(True), f(1.0), len(c)]\nwipe_keys(r)', "run"),  # hash(1) == hash(True)
	("qa1b rc returned object is the cached one",  # the process copy is not a copy; Redis has the original
	 'f, c = counted(lambda: [1])\na = f(); a.append(2); b = list(f()); fresh()\nr = [b, f(), len(c)]\nwipe_keys(r)', "run"),
	("qa1b rc process copy outlives the ttl",  # frappe.local.cache is not expired
	 'import time\nf, c = counted(lambda: len(c), ttl=1)\nr = [f()]; time.sleep(1.2); r.append(f()); fresh(); r.append(f())\nwipe_keys(r)', "run"),
	("qa1b rc user", 'f, c = counted(lambda: frappe.session.user, user=True)\nr = [as_user(u, f) for u in (CLERK, OTHER, CLERK)] + [len(c), len(rkeys(f"user:{CLERK}:qa1b.")), len(rkeys("qa1b."))]\nmust(r[3] == 2, r)\nwipe_keys(r)', "run"),
	("qa1b rc user clear_cache clears one user",  # :182-183
	 'f, c = counted(1, user=True)\n[as_user(u, f) for u in (CLERK, OTHER)]; as_user(CLERK, f.clear_cache)\nr = [len(rkeys(f"user:{u}:qa1b.")) for u in (CLERK, OTHER)]\nmust(r[1] == 1, r)\nwipe_keys(r)', "run"),
	("qa1b rc shared",  # no database name in the key
	 'f, c = counted(1, shared=True)\nf(5); r = [len(rkeys("qa1b.")), len(rraw().keys("qa1b.fn::*"))]; f.clear_cache(); r.append(len(rraw().keys("qa1b.fn::*")))\nmust(r[:2] == [0, 1], r)\nwipe_keys(r)', "run"),
	("qa1b rc clear_cache is a prefix",  # delete_keys(func_key): fn also clears fn2 and fnx
	 'fs = [counted(1, name=n)[0] for n in ("fn", "fn2", "other")]\n[f(1) for f in fs]; a = len(rkeys("qa1b.")); v = fs[0].clear_cache()\nr = [a, v, [k.split("::")[0] for k in rkeys("qa1b.")]]\nmust(a == 3, r)\nwipe_keys(r)', "run"),
	("qa1b rc clear_cache forgets the process copy", 'f, c = counted(lambda: len(c))\nr = [f(), f.clear_cache(), f()]\nwipe_keys(r)', "run"),
	("qa1b rc unhashable argument", 'f, c = counted(1)\nr = [out(lambda: f([1])), out(lambda: f(a={})), len(c)]\nwipe_keys(r)', "run"),
	("qa1b rc error is not cached", 'def boom(x):\n  raise frappe.ValidationError("qa1b")\nf, c = counted(boom)\nr = [out(lambda: f(1)), out(lambda: f(1)), len(c), rkeys("qa1b.")]\nmust(r[2] == 2, r)\nwipe_keys(r)', "run"),
	("qa1b rc attributes",  # functools.wraps; ttl on the wrapper is a copy, changing it has no effect
	 'f, c = counted(1, ttl=50)\nf.ttl = 9000; f(1)\nr = [f.__name__, f.__qualname__, f.__module__, callable(f.clear_cache), f.__wrapped__.ttl, rttl("qa1b.")]\nwipe_keys(r)', "run"),
	("qa1b rc result types",  # hrms get_payroll_period caches rows with dates; decision 0005 has to allow or refuse each
	 'from decimal import Decimal\nr = []\nfor i, v in enumerate((datetime.date(2026, 1, 2), datetime.datetime(2026, 1, 2, 3), datetime.timedelta(1), Decimal("1.50"), (1, 2), {1, 2}, frappe._dict(a=1), [frappe._dict(d=datetime.date(2026, 1, 2))])):\n'
	 '  f, c = counted(v, name=f"t{i}"); f(); fresh(); g = f(); r.append([g, type(g).__name__, len(c)])\nwipe_keys(r)', "run"),
	("qa1b rc real function",  # utils/modules.py:147: one query, then none
	 'mods_.get_modules_from_app.clear_cache()\na = mods_.get_modules_from_app("qa_m5"); fresh(); b = mods_.get_modules_from_app("qa_m5")\nmust(a == b and a, [a, b])\nmods_.get_modules_from_app.clear_cache(); [a, type(a[0]).__name__, rkeys("frappe.utils.modules.")]', "run"),
]
# CASES RedisWrapper
WRAPPER = [
	("qa1b rw make_key",  # redis_wrapper.py:60-70
	 'c = frappe.cache\n[c.make_key("k"), c.make_key("k", user="u"), as_user(CLERK, lambda: c.make_key("k", user=True)), c.make_key("k", shared=True), c.make_key("k", "u", True), c.make_key(5)]', "run"),
	("qa1b rw class", 'import redis\n[isinstance(frappe.cache, redis.Redis), isinstance(frappe.cache, rw_.RedisWrapper), rw_.RedisWrapper.__module__, frappe.cache.connected()]', "run"),
	("qa1b rw called as a function",  # erpnext and hrms: frappe.cache().hget(...); a deprecation warning, the same object
	 'w = warned(lambda: frappe.cache() is frappe.cache)\nfrappe.cache().hset("qa1b-h", "a", 1)\nr = [w, frappe.cache().hget("qa1b-h", "a")]\nmust(r[1] == 1, r)\nwipe_keys(r)', "run"),
	("qa1b rw set and get",  # set_value returns the pickled size; the pickle is protocol 5
	 'c = frappe.cache\nn = c.set_value("qa1b-v", {"a": [1, None]}); fresh()\nraw = rraw().get(c.make_key("qa1b-v"))\nr = [n, len(raw), raw[1], c.get_value("qa1b-v"), c.get_value("qa1b-none"), rttl("qa1b-v")]\nmust(r[3] == {"a": [1, None]}, r)\nwipe_keys(r)', "run"),
	("qa1b rw expiry forms", 'c = frappe.cache\nc.set_value("qa1b-a", 1, expires_in_sec=50); c.set_value("qa1b-b", 1); c.expire_key("qa1b-b", 90)\nr = [rttl("qa1b-a"), rttl("qa1b-b"), c.expire_key("qa1b-none", 5)]\nwipe_keys(r)', "run"),
	("qa1b rw generator",  # :135-141: stored without expiry; not called with expires=True
	 'c = frappe.cache; n = []\ng = lambda: n.append(1) or "made"\nr = [c.get_value("qa1b-g", generator=g, expires=True), c.get_value("qa1b-g", generator=g), c.get_value("qa1b-g", g), len(n), rttl("qa1b-g")]\nmust(r[3] == 1, r)\nwipe_keys(r)', "run"),
	("qa1b rw a miss is remembered in the process",  # :140-141: None is kept until the next request
	 'c = frappe.cache\na = c.get_value("qa1b-m"); rraw().set(c.make_key("qa1b-m"), pickle.dumps(5, protocol=5)); b = c.get_value("qa1b-m"); d = c.get_value("qa1b-m", use_local_cache=False); e = c.get_value("qa1b-m"); fresh()\nr = [a, b, d, e, c.get_value("qa1b-m")]\nmust(r[4] == 5, r)\nwipe_keys(r)', "run"),
	("qa1b rw expires=True is not kept", 'c = frappe.cache\nc.set_value("qa1b-e", 1); fresh(); a = c.get_value("qa1b-e", expires=True); rraw().unlink(c.make_key("qa1b-e"))\nr = [a, c.get_value("qa1b-e", expires=True)]\nwipe_keys(r)', "run"),
	("qa1b rw value is not copied", 'c = frappe.cache; v = [1]\nc.set_value("qa1b-c", v); v.append(2)\nr = [c.get_value("qa1b-c")]; fresh(); r.append(c.get_value("qa1b-c"))\nwipe_keys(r)', "run"),
	("qa1b rw user and shared", 'c = frappe.cache\nc.set_value("qa1b-u", 1, user=CLERK); c.set_value("qa1b-s", 2, shared=True); fresh()\nr = [c.get_value("qa1b-u"), c.get_value("qa1b-u", user=CLERK), c.get_value("qa1b-s"), c.get_value("qa1b-s", shared=True)]\nc.delete_value("qa1b-u", user=CLERK); c.delete_value("qa1b-s", shared=True); fresh()\nr += [c.get_value("qa1b-u", user=CLERK), c.get_value("qa1b-s", shared=True)]\nmust(r[1] == 1 and r[3] == 2, r)\nwipe_keys(r)', "run"),
	("qa1b rw delete forms",  # str, list, tuple, nothing; delete_key; prefix (erpnext: "currency_exchange_rate_")
	 'c = frappe.cache\nfor i in range(8): c.set_value(f"qa1b-d{i}", i)\nr = [c.delete_value("qa1b-d0"), c.delete_value(["qa1b-d1", "qa1b-d2"]), c.delete_value(("qa1b-d3",)), c.delete_value([]), c.delete_value(None), c.delete_key("qa1b-d4"), c.delete_value([c.make_key("qa1b-d5")], make_keys=False), rkeys("qa1b-d")]\nr += [c.delete_keys("qa1b-d"), rkeys("qa1b-d"), c.get_value("qa1b-d6")]\nmust(r[7] == ["qa1b-d6", "qa1b-d7"], r)\nwipe_keys(r)', "run"),
	("qa1b rw get_keys and get_all",  # keys are bytes with the prefix; get_all prefixes them twice and finds nothing
	 'c = frappe.cache\nc.set_value("qa1b-k1", 1); c.set_value("qa1b-k2", 2)\nr = [sorted(c.get_keys("qa1b-k")), c.get_keys("qa1b-none"), out(lambda: c.get_all("qa1b-k"))]\nmust(len(r[0]) == 2, r)\nwipe_keys(r)', "run"),
	("qa1b rw hash forms",  # :220-289
	 'c = frappe.cache; n = []\nr = [c.hset("qa1b-h", "a", {"x": 1}), c.hset("qa1b-h", None, 1), c.hget("qa1b-h", "a"), c.hget("qa1b-h", None), c.hget("qa1b-h", ""), c.hget("qa1b-h", "b"), c.hget("qa1b-h", "b", lambda: n.append(1) or 7), c.hget("qa1b-h", "b", generator=lambda: 8), len(n)]\nfresh()\n'
	 'r += [c.hget("qa1b-h", "b"), sorted(c.hgetall("qa1b-h").items()), sorted(c.hkeys("qa1b-h")), c.hexists("qa1b-h", "a"), c.hexists("qa1b-h", "zz"), c.hexists("qa1b-h", None), c.hset("qa1b-h", 5, "int key"), sorted(c.hkeys("qa1b-h"))]\nmust(r[8] == 1, r)\nwipe_keys(r)', "run"),
	("qa1b rw hget None is not remembered", 'c = frappe.cache\na = c.hget("qa1b-h", "m"); rraw().hset(c.make_key("qa1b-h"), "m", pickle.dumps(3, protocol=5))\nr = [a, c.hget("qa1b-h", "m")]\nwipe_keys(r)', "run"),  # unlike get_value
	("qa1b rw hdel forms", 'c = frappe.cache\nfor k in "abcde": c.hset("qa1b-h", k, k)\nr = [c.hdel("qa1b-h", "a"), c.hdel("qa1b-h", ["b", "c"]), c.hdel("qa1b-h", ("d",)), c.hdel("qa1b-h", "none"), c.hdel("qa1b-none", "x"), c.hkeys("qa1b-h"), c.hget("qa1b-h", "b")]\nmust(r[5] == [b"e"], r)\nwipe_keys(r)', "run"),
	("qa1b rw hdel_names", 'c = frappe.cache\nfor h in ("qa1b-h1", "qa1b-h2"): c.hset(h, "u", 1); c.hset(h, "v", 1)\nr = [c.hdel_names(["qa1b-h1", "qa1b-h2", "qa1b-h3"], "u"), c.hkeys("qa1b-h1"), c.hkeys("qa1b-h2"), c.hget("qa1b-h1", "u")]\nwipe_keys(r)', "run"),
	("qa1b rw hdel_keys fails on a match",  # 0.1 row 20: bytes.split("|"); with no match it returns None
	 'c = frappe.cache\nc.hset("qa1b-h1", "u", 1)\nr = [out(lambda: c.hdel_keys("qa1b-h", "u")), out(lambda: c.hdel_keys("qa1b-none", "u")), c.hexists("qa1b-h1", "u")]\nwipe_keys(r)', "run"),
	("qa1b rw lists",  # raw bytes, never pickled
	 'c = frappe.cache\nr = [c.lpush("qa1b-l", "a"), c.rpush("qa1b-l", "b"), c.lpush("qa1b-l", 5), c.llen("qa1b-l"), c.lrange("qa1b-l", 0, -1), c.lpop("qa1b-l"), c.rpop("qa1b-l"), c.blpop("qa1b-l", timeout=1), c.rpop("qa1b-l"), c.llen("qa1b-l")]\nfor i in range(5): c.rpush("qa1b-l", str(i))\nr += [c.ltrim("qa1b-l", 0, 1), c.lrange("qa1b-l", 0, -1)]\nmust(r[3] == 3, r)\nwipe_keys(r)', "run"),
	("qa1b rw sets",  # sadd and srem return None; srandmember ignores its count
	 'c = frappe.cache\nr = [c.sadd("qa1b-s", "a", "b"), c.srem("qa1b-s", "b"), c.sismember("qa1b-s", "a"), c.sismember("qa1b-s", "b"), c.smembers("qa1b-s"), c.srandmember("qa1b-s", 2), c.spop("qa1b-s"), c.spop("qa1b-s")]\nmust(r[4] == {b"a"}, r)\nwipe_keys(r)', "run"),
	("qa1b rw exists", 'c = frappe.cache\nc.set_value("qa1b-x", 1); c.set_value("qa1b-y", None); c.set_value("qa1b-x", 1, user="u")\nr = [c.exists("qa1b-x"), c.exists("qa1b-x", "qa1b-y", "qa1b-z"), c.exists("qa1b-x", user="u"), c.exists("qa1b-x", shared=True)]\nwipe_keys(r)', "run"),
	("qa1b rw plain client methods keep the raw key",  # get, set, incrby, pipeline: no prefix, no pickle
	 'c = frappe.cache; k = c.make_key("qa1b-raw")\nr = [c.set(k, "v"), c.get(k), c.incrby(c.make_key("qa1b-n"), 2), c.ttl(k)]\nwith c.pipeline() as p:\n  p.set(k, "w"); p.get(k); r.append(p.execute())\nwipe_keys(r)', "run"),
	("qa1b rw lock",  # crm trial_feedback.py:163
	 'c = frappe.cache; k = c.make_key("qa1b-lock")\nwith c.lock(k, timeout=5, blocking_timeout=5):\n  held = [bool(rraw().exists(k)), c.lock(k, timeout=5, blocking_timeout=0.2).acquire()]\nr = [held, bool(rraw().exists(k))]\nmust(held[0] is True, r)\nwipe_keys(r)', "run"),
	("qa1b rw server down",  # connection errors are swallowed by the prefixed methods, not by the list ones
	 'w = rw_.RedisWrapper.from_url("redis://127.0.0.1:1")\nr = [w.connected(), w.set_value("qa1b-q", 1) > 0, w.get_value("qa1b-q"), w.get_value("qa1b-w", lambda: 4), w.delete_value("qa1b-q"), w.exists("qa1b-q"), w.hset("qa1b-h", "a", 1), w.hget("qa1b-h", "a"), w.hget("qa1b-h", "z"), w.hexists("qa1b-h", "a"), w.hkeys("qa1b-h"), w.hdel("qa1b-h", "a"), w.hdel_names(["qa1b-h"], "a"), sorted(map(str, w.get_keys("qa1b"))), w.expire_key("qa1b-q", 1)]\n'
	 'r += [out(lambda: w.lpush("qa1b-l", 1))[0][:2], out(lambda: w.llen("qa1b-l"))[0][:2], out(lambda: w.smembers("qa1b-l"))[0][:2]]\nmust(r[0] is False, r)\nwipe_keys(r)', "run"),
]

# CASES xlsx
_MD = ('md = x_.XLSXMetadata(column_map={0: {"fieldname": "acc", "fieldtype": "Data"}, 1: {"fieldname": "amt", "fieldtype": "Currency", "options": "cur"}, 2: {"fieldname": "pct", "fieldtype": "Percent"},'
	' 3: {"fieldname": "on", "fieldtype": "Date"}, 4: {"fieldname": "co", "fieldtype": "Currency", "options": "M5 Goal:goal:currency"}, 5: {"fieldname": "cur", "fieldtype": "Link"}}, ROWS, has_total_row=True, has_indentation=True)\n')
_DICT = _MD.replace("ROWS", 'row_map={1: {"acc": "a", "amt": 1, "cur": "INR", "goal": "q1b-g1", "indent": 1}, 2: {"acc": "b", "amt": 2, "indent": 2}, 3: {"acc": "T"}}')
_LIST = _MD.replace("ROWS", 'row_map={1: ["a", 1, 5, None, 1, "INR"], 2: ["b", 2, 5, None, 1, None], 3: ["T", 3, 5, None, 1, None]}')
XLSX = [
	("qa1b xl make types",  # xlsxutils.py:482-636  # ran
	 'cells(x_.make_xlsx([["a", 1, 2.5, None, True], ["x", datetime.date(2026, 1, 2), datetime.datetime(2026, 1, 2, 3, 4, 5), datetime.timedelta(hours=26), datetime.time(3, 4)]], "S").getvalue())', "run"),
	("qa1b xl make sheet names",  # []:*?/\\ become spaces, 31 characters  # ran
	 '[cells(x_.make_xlsx([["a"]], n).getvalue())[0][0] for n in ("My/Sheet[1]*?:name that is far too long for excel", "a\\\\b")] + [cells(x_.make_xlsx([["a"]], "").getvalue())[0][0], out(lambda: x_.make_xlsx([["a"]], "\'q\'"))[0][:2], out(lambda: x_.make_xlsx([["a"]], None))]', "run"),
	("qa1b xl make html",  # cleaned, except in the two data-import sheets  # ran
	 '[cells(x_.make_xlsx([["<b>x</b> y", "<p>a</p><p>b</p>", "a < b", "a &amp; b"]], n).getvalue())[0][1] for n in ("S", "Data Export", "Data Import Template")]', "run"),
	("qa1b xl make text that looks like something else",  # formulas stay text; a URL becomes a link; "" is no cell
	 'cells(x_.make_xlsx([["h"], ["=1+1", "+1", "-5", "@x", "\\tx", "007", "1e5", "", "http://example.com/a", "mailto:a@example.com", "x\\x07y", "line\\nbreak"]], "S").getvalue())', "run"),
	("qa1b xl make numbers", 'from decimal import Decimal\n[out(lambda: cells(x_.make_xlsx([["h"], [v]], "S").getvalue())[0][1][1]) for v in (Decimal("1.25"), 12345678901234567890, -0.0, float("nan"), float("inf"), 1e300)]', "run"),
	("qa1b xl make unsupported values", '[out(lambda: x_.make_xlsx([[["l"]]], "S")), out(lambda: x_.make_xlsx([[{"a": 1}]], "S")), out(lambda: x_.make_xlsx(None, "S")), out(lambda: x_.make_xlsx([None], "S"))]', "run"),  # ran (first two)
	("qa1b xl make empty and uneven", '[cells(x_.make_xlsx(d, "S").getvalue()) for d in ([], [[]], [["a"], [], ["b", "c", "d"]])]', "run"),
	("qa1b xl make long text", 'r = cells(x_.make_xlsx([["h"], ["x" * 32767], ["x" * 32768]], "S").getvalue())[0][1]\n[[len(c[0]) if c[0] else c[0] for c in row] for row in r]', "run"),
	("qa1b xl make column widths", '[cells(x_.make_xlsx([["a", "b", "c"]], "S", column_widths=w).getvalue())[0][2] for w in ([10, None, 30], [0, 12], None)]', "run"),
	("qa1b xl make into a workbook",  # returns None and leaves closing to the caller; a second sheet with the same name fails
	 'import io, xlsxwriter\nb = io.BytesIO(); wb = xlsxwriter.Workbook(b, {"constant_memory": True})\nr = [x_.make_xlsx([["a"]], "One", wb), x_.make_xlsx([["b"]], "Two", wb=wb), out(lambda: x_.make_xlsx([["c"]], "one", wb))[0][:2]]\nwb.close(); r + [cells(b.getvalue())]', "run"),
	("qa1b xl make with styles",  # no automatic bold header once styles are given; column < row < cell
	 's = {"styles": [{"bold": True}, {"num_format": "0.0"}, {"num_format": "0.000", "align": "right"}], "column_styles": {0: [1]}, "row_styles": {1: [0]}, "cell_styles": {(1, 0): [2], (2, 0): []}}\ncells(x_.make_xlsx([[1], [2], [3], [datetime.timedelta(hours=1)]], "S", styles=s).getvalue())', "run"),
	("qa1b xl date format setting", 'with_setting("date_format", "dd-mm-yyyy", lambda: cells(x_.make_xlsx([["h"], [datetime.date(2026, 1, 2)], [datetime.time(1, 2)]], "S").getvalue())[0][1])', "run"),
	("qa1b xl read forms",  # :660-680; erpnext and hrms pass fcontent=  # ran (all but the file ones)
	 'p = x_.make_xlsx([["a", 1], [None, "b"]], "S").getvalue()\nr = [x_.read_xlsx_file_from_attached_file(fcontent=p), x_.read_xlsx_file_from_attached_file(None, p, read_only=True), x_.read_xlsx_file_from_attached_file(), x_.read_xlsx_file_from_attached_file(fcontent=b""), out(lambda: x_.read_xlsx_file_from_attached_file(fcontent=b"junk"))]\nmust(r[0] == [["a", 1], [None, "b"]], r)\nr', "run"),
	("qa1b xl read attached file",  # as Administrator and as another user
	 'u = frappe.db.get_value("File", "qa1b-xlsx", "file_url")\nr = [x_.read_xlsx_file_from_attached_file(file_url=u), as_user(OTHER, lambda: out(lambda: x_.read_xlsx_file_from_attached_file(u)))]\nmust(r[0][0] == ["Code", "Qty", "When"], r)\nr', "run"),
	("qa1b xl read by path", 'import os\nu = frappe.db.get_value("File", "qa1b-xlsx", "file_url"); p = frappe.utils.get_files_path(u.rsplit("/", 1)[1], is_private=1)\nmust(os.path.exists(p), "no file")\n[x_.read_xlsx_file_from_attached_file(filepath=p), out(lambda: x_.read_xlsx_file_from_attached_file(filepath="/nope/x.xlsx"))]', "run"),
	("qa1b xl read missing file", '[out(lambda: x_.read_xlsx_file_from_attached_file("/private/files/none.xlsx")), mlog(), out(lambda: x_.read_xlsx_file_from_attached_file("/private/files/qa1b-lost.xlsx"))[0][:2]]', "run"),
	("qa1b xl read formula and dates", 'import io, openpyxl\nwb = openpyxl.Workbook(); ws = wb.active; ws.append(["=1+1", datetime.datetime(2026, 1, 2), 0.5, True]); wb.create_sheet("Second"); wb.active = 0; b = io.BytesIO(); wb.save(b)\nx_.read_xlsx_file_from_attached_file(fcontent=b.getvalue())', "run"),  # data_only: a formula never calculated reads None
	("qa1b xls read",  # :683-687: numbers are floats, blanks ""  # ran
	 'r = out(lambda: x_.read_xls_file_from_attached_file(biff([["a", 1, 2.5], [None, "b"]])))\nmust(r[0] == [["a", 1.0, 2.5], ["", "b", ""]], r)\n[r, out(lambda: x_.read_xls_file_from_attached_file(b"junk")), out(lambda: x_.read_xls_file_from_attached_file(None))[0][:2]]', "run"),
	("qa1b xl handle_html",  # :644-657  # ran (most)
	 '[out(lambda: x_.handle_html(v)) for v in ("<p>a</p><p>b</p>", "a < b", "a &lt;b&gt; <i>c</i>", "a &lt;b&gt;", "<a href=\'x\'>l</a>", "<h1>T</h1>x", "<ul><li>1</li><li>2</li></ul>", "<br>", "", "1 < 2 > 0", None, 5)]', "run"),
	("qa1b xl illegal characters",  # crm: next(ILLEGAL_CHARACTERS_RE.finditer(value), None)  # ran
	 'R = x_.ILLEGAL_CHARACTERS_RE\n[R.pattern, R.flags, [m.group() for m in R.finditer("a\\x00b\\x0bc\\x1f\\t\\n\\r\\ufeff")], next(R.finditer("ok"), None), R.sub("", "a\\x08b")]', "run"),
	("qa1b xl metadata",  # :33-81
	 'M = x_.XLSXMetadata\nm = M({0: {"fieldname": "a"}, 2: {"fieldname": "b", "x": 1}}, {4: [1], 7: [2]}, {0: ["f", "v"], 1: ["g", "w"]})\n[repr(M()), M() == M(), m.get_column("b"), m.get_column("z"), m.get_header_index(), M().get_header_index(), m.get_first_row_index(), m.get_last_row_index(), M().get_last_row_index(), hasattr(m, "__dict__"), M().column_map is M().column_map]', "run"),
	("qa1b xl styles for rows as dicts", _DICT + 'b = x_.XLSXStyleBuilder(md)\nmust(b.styles and b.cell_styles, b.result)\nb.result', "run"),  # INR from the row, from the linked goal, then the default
	("qa1b xl styles for rows as lists", _LIST + 'x_.XLSXStyleBuilder(md).result', "run"),
	("qa1b xl styles without defaults",  # erpnext financial_report_engine.py:1949; methods return the builder
	 _DICT + 'b = x_.XLSXStyleBuilder(md, default_styling=False)\ni = b.register_style({"italic": True})\nr = [i, b.style_column(1, i) is b, b.style_row(2, i) is b, b.style_cell(1, 1, i) is b, b.apply_default_styles(currency_formatting=False) is b, b.result, out(lambda: b.register_style({})), out(lambda: b.register_style(None))]\nr', "run"),
	("qa1b xl styles number formats",  # symbol left, right or hidden; precision from System Settings
	 'B = x_.XLSXStyleBuilder\nf = lambda: [B.get_number_format("Currency", "INR"), B.get_number_format("Currency"), B.get_number_format("Currency", "NOPE"), B.get_number_format("Float"), B.get_number_format("Percent"), B.get_number_format("Int"), B.get_date_format(), B.get_time_format(), B.get_datetime_format()]\n'
	 'frappe.db.sql("update tabCurrency set symbol_on_right=1 where name=\'USD\'")\n[f(), B.get_number_format("Currency", "USD"), with_setting("currency_precision", "3", f), with_setting("number_format", "#.###,##", f), with_setting("number_format", "####", f)]', "run"),
	("qa1b xl styles end to end", _LIST + 'cells(x_.make_xlsx([["Acc", "Amt", "Pct", "On", "Co", "Cur"], *md.row_map.values()], "S", styles=x_.XLSXStyleBuilder(md).result).getvalue())', "run"),
]

# CASES format_value, called as the apps do: frappe.format_value(...) and the direct import
_FV = {
	"guessed type": ["None", "5", "5.0", "5.25", "True", "'x'", "datetime.date(2026,1,2)", "datetime.datetime(2026,1,2,3,4,5)", "datetime.time(3,4)", "datetime.timedelta(hours=3)", "[1]"],
	"float": ["1234.5,'Float'", "5.0,'Float'", "None,'Float'", "'',' Float'.strip()", "1234567.891,'Float',format='#.###,##'", "1.123456789,{'fieldtype':'Float','precision':'2'}", "1.5,{'fieldtype':'Float','options':'x'}", "'12abc','Float'", "-0.4,'Float'", "1e-7,'Float'"],
	"currency": ["1234.5,{'fieldtype':'Currency'}", "1234.5,'Currency',currency='INR'", "1234.5,'Currency',None,'USD'", "None,'Currency'", "0,'Currency'", "-5,'Currency',currency='INR'", "'abc','Currency'", "1234567.891,'Currency',format='#.###,##'", "1.005,{'fieldtype':'Currency','precision':'3'}", "1,'Currency',currency='NOPE'"],
	"int and percent": ["5,'Int'", "None,'Int'", "'','Int'", "'7.9','Int'", "12.345,'Percent'", "None,'Percent'", "0,{'fieldtype':'Int','print_hide_if_no_value':1}", "0.0,{'fieldtype':'Currency','print_hide_if_no_value':1}", "1,'Check'", "0.5,'Rating'"],
	"dates": ["'2026-01-02','Date'", "None,'Date'", "'','Date'", "'junk','Date'", "'2026-01-02 03:04:05','Datetime'", "None,'Datetime'", "'junk','Datetime'", "'25:00:00','Time'", "'03:04','Time'", "None,'Time'", "'junk','Time'", "3661,'Duration'", "90061,{'fieldtype':'Duration','hide_days':1}", "None,'Duration'"],
	"text": ["'a\\nb','Text'", "'a\\nb','Small Text'", "'a\\nb','Long Text'", "'<p>a</p>\\nb','Text'", "'<br/>\\n','Text'", "None,'Text'", "5,'Text'", "'# x','Markdown Editor'", "1,'Text Editor'", "None,'Text Editor'", "'<x>','Data'", "'Open','Select'", "5,'Select'", "'x','No Such Type'", "'Home',None,None,None,True"],
}
_CALL = lambda es: "[" + ", ".join(f"out(lambda: frappe.format_value({e}))" for e in es) + "]"
FORMAT = [(f"qa1b fmt {k}", _CALL(v) + (", mlog()" if k == "dates" else ""), "run") for k, v in _FV.items()]
FORMAT += [
	("qa1b fmt same function", 'import inspect\n[str(inspect.signature(fmt_.format_value)), fmt_.format_value(5.0, "Float"), frappe.format(5.0, "Float"), frappe.format_value(value=5.0, df="Float")]', "run"),
	("qa1b fmt with a document",  # the currency comes from the document's field, else the default
	 'g = frappe.get_doc(GOAL, "q1b-g1"); h = frappe.get_doc(GOAL, "q1b-g2"); df = g.meta.get_field("total")\nr = [frappe.format_value(g.total, df, g), frappe.format_value(h.total, df, h), frappe.format_value(5, df=df, doc=g, currency="USD"), frappe.format_value(5, df)]\nmust("150" in r[0] and r[0] != "150.00", r)\nr', "run"),
	("qa1b fmt currency is remembered per document",  # model/meta.py:898-937: frappe.local.field_currency
	 'g = frappe.get_doc(GOAL, "q1b-g1"); df = g.meta.get_field("total")\na = frappe.format_value(1, df, g); g.currency = "USD"; b = frappe.format_value(1, df, g); frappe.local.field_currency = frappe._dict()\n[a, b, frappe.format_value(1, df, g)]', "run"),
	("qa1b fmt report row",  # hrms and erpnext: frappe.format_value(x, "Float", row) with a dict row that has no doctype
	 'row = frappe._dict(amount=5, currency="INR")\n[out(lambda: frappe.format_value(5, "Float", row)), out(lambda: frappe.format_value(5, {"fieldtype": "Currency", "fieldname": "amount", "options": "currency"}, row))]', "run"),
	("qa1b fmt child row currency", 'p = frappe._dict(doctype="M5 Goal", name="q1b-g1", currency="INR"); c = frappe._dict(doctype="M5 Tree Item", name="c1", parent="q1b-g1", parenttype="M5 Goal", parent_doc=p)\n[frappe.format_value(5, frappe._dict(fieldtype="Currency", fieldname="amount", options="currency"), c), frappe.format_value(5, frappe._dict(fieldtype="Currency", fieldname="amount", options="M5 Goal:parent:currency"), c)]', "run"),
	("qa1b fmt link titles",  # only with __link_titles on the document
	 'd = frappe._dict(__link_titles={"User::a": "Ann"}); L = {"fieldtype": "Link", "options": "User"}\n[frappe.format_value("a", L, d), frappe.format_value("b", L, d), frappe.format_value("a", L), frappe.format_value("a", {"fieldtype": "Dynamic Link", "options": "x"}, d)]', "run"),
	("qa1b fmt system settings", 'f = lambda: [frappe.format_value(1234567.891, "Float"), frappe.format_value(1234567.891, "Currency"), frappe.format_value(datetime.date(2026, 1, 2)), frappe.format_value("03:04:05", "Time"), frappe.format_value(datetime.datetime(2026, 1, 2, 3, 4, 5))]\n'
	 '[with_setting("number_format", "#.###,##", f), with_setting("number_format", "#,##,###.##", f), with_setting("currency_precision", "0", f), with_setting("float_precision", "5", f), with_setting("date_format", "dd.mm.yyyy", f), with_setting("time_format", "HH:mm", f)]', "run"),
	("qa1b fmt translated", 'frappe.local.lang = "de"\ntry:\n  r = [frappe.format_value("Home", "Data", translated=True), frappe.format_value("Open", {"fieldtype": "Select"}), frappe.format_value("Home", "Data")]\nfinally:\n  frappe.local.lang = "en"\nr', "run"),
]

# CASES telemetry
_ON = '{"pulse_api_key": "qa1b-made-up", "pulse_force_enabled": 1, "fc_team": "qa1b-team"}'
_POP = 'def take():\n  k = frappe.cache.make_key("pulse-client:events"); r = rraw(); v = [json.loads(x) for x in r.lrange(k, 0, -1)]; r.unlink(k)\n  for x in v:\n    x["captured_at"] = len(x["captured_at"]); x["user"] = [x["user"][:5], len(x["user"])] if x["user"].startswith("user_") else x["user"]\n  return v\n'
TELEMETRY = [
	("qa1b tele enabled",  # pulse/client.py:10-20: no key: False; forced; developer mode; System Settings
	 'f = tele_.is_pulse_enabled; K = {"pulse_api_key": "qa1b-made-up"}\nr = [f()] + [with_setting("enable_telemetry", v, lambda: [with_conf({**K, "developer_mode": 0}, f), with_conf({**K, "developer_mode": 1}, f), with_conf({**K, "developer_mode": 1, "pulse_force_enabled": 1}, f)]) for v in ("1", "0")]\nmust(r[1][0][0] is True and r[2][0][0] is False, r)\nr', "run"),
	("qa1b tele capture off", _POP + 'r = [tele_.capture("qa1b_event", "erpnext"), take()]\nmust(r[1] == [], r)\nr', "run"),
	("qa1b tele capture",  # apps: capture(event, app, properties=...); the user is anonymised, Administrator is not
	 _POP + f'r = [as_user(CLERK, lambda: with_conf({_ON}, lambda: tele_.capture("qa1b_event", "erpnext", properties={{"a": 1}}))), with_conf({_ON}, lambda: tele_.capture("qa1b_two", "hrms"))]\nr.append(take())\nmust(len(r[2]) == 2, r)\nr', "run"),
	("qa1b tele capture never raises", _POP + f'r = [with_conf({_ON}, lambda: tele_.capture("qa1b_event", "erpnext", properties={{"a": object()}})), with_conf({_ON}, lambda: tele_.capture("qa1b_event", app="erpnext", nope=1))]\ntake(); [x[0][:2] if isinstance(x[0], list) else x[0] for x in r]', "run"),
	("qa1b tele capture interval",  # rate limited: the second one is dropped
	 _POP + f'g = lambda: tele_.capture("qa1b_event", "erpnext", interval="1h")\n[with_conf({_ON}, g) for _ in range(2)]\nr = len(take()); frappe.cache.delete_keys("pulse-client:last_sent:qa1b_event")\nmust(r >= 1, r)\nr', "run"),
	("qa1b tele site age",  # @site_cache: kept for the process until cleared; today counts as day 1
	 'tele_.site_age.clear_cache()\nfrappe.db.sql("update tabUser set creation = now() - interval 10 day where name=\'Administrator\'")\na = tele_.site_age(); frappe.db.sql("update tabUser set creation = now() where name=\'Administrator\'"); b = tele_.site_age(); tele_.site_age.clear_cache(); c = tele_.site_age(); tele_.site_age.clear_cache()\nmust([a, b, c] == [11, 11, 1], [a, b, c])\n[a, b, c]', "run"),
]

# CASES small names
SMALL = [
	("qa1b random one match",  # make_random.py:36-53: the SQL text compares, RAND() included
	 'r = [rand_.get_random(GOAL, {"title": "q1b-g2"}), rand_.get_random(GOAL, {"title": "q1b-g2"}, True).total, rand_.get_random(GOAL, filters={"title": "nope"}), rand_.get_random(GOAL, {"title": "nope"}, doc=True)]\nmust(r[0] == "q1b-g2", r)\nr', "run"),
	("qa1b random any", 'r = rand_.get_random(GOAL)\nmust(r in ("q1b-g1", "q1b-g2", "q1b-g3"), r)\n[rand_.get_random(GOAL, {}) is not None, type(rand_.get_random(GOAL, {"title": "q1b-g1"}, doc=True)).__name__]', "run"),
	("qa1b random quote in a filter",  # :39: the escape is a no-op. A quote breaks the query; crafted text widens it
	 '[out(lambda: rand_.get_random(GOAL, {"title": "it\'s"}))[0][:2], rand_.get_random(GOAL, {"title": "nope\' or name=\'q1b-g1"})]', "run"),
	("qa1b random no permission check", 'as_user(OTHER, lambda: rand_.get_random(GOAL, {"title": "q1b-g1"}))', "run"),
	("qa1b modules for user",  # modules.py:120-125: the user's own block list; default is the session user  # ran (Administrator)
	 'f = mods_.get_modules_from_all_apps_for_user\nn = lambda x: [m["module_name"] for m in x]\nr = [f(), n(f(TREEUSER)), n(f(CLERK)), n(as_user(TREEUSER, f)), n(f(user=TREEUSER))]\nmust("QA M5" in r[2] and "QA M5" not in r[1], r)\nr', "run"),
	("qa1b modules administrator's blocks are his own",  # no union with Administrator's list
	 'frappe.db.sql("insert into `tabBlock Module` (name, parent, parenttype, parentfield, idx, module) values (\'qa1b-x\', \'Administrator\', \'User\', \'block_modules\', 1, \'QA M5\')"); forget_user("Administrator", CLERK)\n'
	 'f = mods_.get_modules_from_all_apps_for_user\nr = ["QA M5" in [m["module_name"] for m in f(u)] for u in ("Administrator", CLERK)]\nforget_user("Administrator", CLERK)\nmust(r[1] is True, r)\nr', "run"),
	("qa1b modules missing user", '[out(lambda: mods_.get_modules_from_all_apps_for_user("nobody@example.com")), mlog()]', "run"),
	("qa1b goal results by aggregation",  # 0.1 row 19: only count is right  # ran (on M5 Order)
	 'r = {a: goal_.get_monthly_results(ENTRY, "amount", "posting_date", {"goal": "q1b-g1"}, a) for a in ("sum", "SUM", "avg", "count", "Min", "max")}\nmust(r["count"][frappe.utils.now_datetime().strftime("%m-%Y")] == 2, r)\nr', "run"),
	("qa1b goal results app form",  # erpnext company.py:1020-1023: positional, list operators
	 'goal_.get_monthly_results(ENTRY, "amount", "posting_date", {"goal": "q1b-g1", "kind": ["!=", "B"], "docstatus": 0}, "sum")', "run"),
	("qa1b goal results refused",  # plain f-strings, not translated  # ran
	 '[out(lambda: goal_.get_monthly_results(ENTRY, *a)) for a in (("amount", "posting_date", {}, "group_concat"), ("nope", "posting_date", {}), ("amount", "nope", {}), ("amount) from x --", "posting_date", {}))] + [mlog()]', "run"),
	("qa1b goal results filters", '[out(lambda: goal_.get_monthly_results(ENTRY, "amount", "posting_date", f, "count")) for f in (None, {}, [["kind", "=", "A"]], {"goal": "nope"}, {"nope": 1}, "{}")]', "run"),
	("qa1b goal results undated rows",  # a NULL date groups under the key None
	 'frappe.db.sql("insert into `tabM5 Goal Entry` (name, title, goal, amount) values (\'q1b-nodate\', \'q1b-nodate\', \'q1b-g1\', 5)")\ngoal_.get_monthly_results(ENTRY, "amount", "posting_date", {"goal": "q1b-g1"}, "count")', "run"),
	("qa1b goal results permissions",  # ignore_permissions=False: SECURITY. The User Permission user counts fewer rows
	 'f = lambda: goal_.get_monthly_results(ENTRY, "amount", "posting_date", {"goal": "q1b-g1"}, "count")\nr = [as_user(u, lambda: out(f)) for u in ("Administrator", CLERK, TREEUSER, OTHER, "Guest")]\nM0 = frappe.utils.now_datetime().strftime("%m-%Y"); must(r[0][0][M0] == 2 and r[2][0][M0] < 2, r)\n[r, mlog()]', "run"),
	("qa1b goal graph",  # goal.py:53-157 through the route helper, string arguments
	 'a = {"title": "T", "doctype": GOAL, "goal_value_field": "target", "goal_total_field": "total", "goal_history_field": "history", "goal_doctype": ENTRY, "goal_doctype_link": "goal", "goal_field": "amount", "date_field": "posting_date"}\n'
	 'r = [route(GRAPH, {**a, "docname": n, "aggregation": g}) for n in ("q1b-g1", "q1b-g2", "q1b-g3") for g in ("count", "sum")]\nmust(len(r[0][0][0]["data"]["labels"]) == 12, r)\nr', "run"),
	("qa1b goal graph users", 'a = {"title": "T", "doctype": GOAL, "docname": "q1b-g1", "goal_value_field": "target", "goal_total_field": "total", "goal_history_field": "history", "goal_doctype": ENTRY, "goal_doctype_link": "goal", "goal_field": "amount", "date_field": "posting_date", "aggregation": "count"}\n[route(GRAPH, a, user=u) for u in (CLERK, TREEUSER, OTHER)]', "run"),
	("qa1b goal graph filters",  # JSON text; junk is ignored; a list then fails on item assignment; the caller's dict is changed
	 'g = goal_.get_monthly_goal_graph_data\nf = {"kind": "A"}; a = ("T", GOAL, "q1b-g1", "target", "total", "history", ENTRY, "goal", "amount", "posting_date", "count")\n'
	 '[out(lambda: g(*a, filters=x)) for x in (\'{"kind": ["!=", "B"]}\', "junk", "", None, [["kind", "=", "A"]])] + [out(lambda: g(*a, filters=f)), f]', "run"),
	("qa1b goal graph same doctype and odd fields",  # no link filter; a field that is not on the document
	 'g = goal_.get_monthly_goal_graph_data\n[out(lambda: g("T", GOAL, "q1b-g1", "target", "total", "history", GOAL, "", "total", "creation", "count")), out(lambda: g("T", GOAL, "q1b-g1", "nope", "nope", "nope", ENTRY, "goal", "amount", "posting_date", "count")), out(lambda: g("T", GOAL, "none", "target", "total", "history", ENTRY, "goal", "amount", "posting_date")), mlog()]', "run"),
	("qa1b search one doctype",  # global_search.py:510-573. Rows with the same rank have no order: sorted here
	 'f = lambda *a, **k: sorted((x.doctype, x.name, x.content, x.get("title"), x.get("image")) for x in gs_.search(*a, **k))\nr = [f("quokkaword", 0, 20, "M5 Search Doc"), f("alphaonly", doctype="M5 Search Doc"), f("quokkaword", doctype="M5 Goal"), f("quokkaword", doctype="Nope")]\nmust(len(r[0]) == 2 and len(r[1]) == 1, r)\nr', "run"),  # s-gone has no document: dropped, and its message cleared
	("qa1b search all doctypes and users",  # allowed list, then has_permission per document (hp-denied)
	 'f = lambda: sorted((x.doctype, x.name) for x in gs_.search("quokkaword"))\nr = [as_user(u, f) for u in ("Administrator", CLERK, TREEUSER, OTHER)]\nmust(r[0] and ("M5 Perm Doc", "hp-denied") not in r[1] and r[3] == [], r)\n[r, mlog()]', "run"),
	("qa1b search words",  # split on "&", empty parts skipped; a document matching both words is listed twice
	 'f = lambda *a: sorted((x.doctype, x.name) for x in gs_.search(*a))\nr = [f("alphaonly&betaonly"), f(" alphaonly & "), f("quokkaword&alphaonly"), f(""), f("&"), f("abc"), f("fillerword1"), f("quokkaword nothing"), f("+quokkaword -alphaonly"), f("it\'s \\"x\\" %")]\nmust(len(r[0]) == 2, r)\nr', "run"),
	("qa1b search limit and start", '[len(gs_.search("quokkaword", 0, 1)), len(gs_.search("quokkaword", limit=2)), len(gs_.search("quokkaword", "1", "2")), len(gs_.search("quokkaword", 100, 20)), len(gs_.search("quokkaword", -1, 20))]', "run"),
	("qa1b chart source computes",  # dashboard.py:14-77: the arguments the function really receives, and the job
	 'seen = []\nf = dash_.cache_source(lambda **k: seen.append(k) or {"v": 1})\nr = captured(lambda: f(chart_name="q1b-chart", filters=\'{"a": 1}\', from_date="", timespan="Last Year", heatmap_year="2026", unknown=1))\nmust(seen, r)\n[r, seen, rkeys("chart-data:")]', "run"),
	("qa1b chart source reads a stored value", 'n = []\nf = dash_.cache_source(lambda **k: n.append(1) or "new")\nfrappe.cache.set_value("chart-data:q1b-chart", json.dumps({"v": "old"})); a = f(chart_name="q1b-chart"); frappe.cache.set_value("chart-data:q1b-chart", b\'{"v": "bytes"}\'); b = f(chart_name="q1b-chart")\n'
	 'c = captured(lambda: f(chart_name="q1b-chart", refresh="1")); d = captured(lambda: f(chart_name="q1b-chart", refresh="0")); frappe.cache.delete_value("chart-data:q1b-chart")\nmust(a == {"v": "old"}, [a, b])\n[a, b, c, d, len(n)]', "run"),
	("qa1b chart source no_cache and chart forms",  # no_cache passes only chart and no_cache on
	 'seen = []\nf = dash_.cache_source(lambda **k: seen.append(sorted(k)) or 1)\nr = [f(chart={"name": "q1b-z"}, no_cache=1), captured(lambda: f(chart=\'{"name": "q1b-z"}\')), out(lambda: f()), out(lambda: f(chart_name="nope")), out(lambda: f("q1b-chart"))]\n[r, seen, f.__name__]', "run"),
	("qa1b chart source bad filters",  # only this exact TypeError text is translated into a message
	 'def none(**k):\n  return list(None)\ndef other(**k):\n  return 1 + None\nr = [out(lambda: dash_.cache_source(none)(chart_name="q1b-chart")), mlog(), out(lambda: dash_.cache_source(other)(chart_name="q1b-chart"))]\nr', "run"),
	("qa1b chart source read only", 'frappe.flags.read_only = True\ntry:\n  r = captured(lambda: dash_.cache_source(lambda **k: 1)(chart_name="q1b-chart"))\nfinally:\n  frappe.flags.read_only = False\nr', "run"),  # no job
]
COLD_WARM |= {"qa1b modules for user", "qa1b search one doctype", "qa1b search all doctypes and users"}
SETUP["qa1b modules for user"] = 'mods_.get_modules_from_app.clear_cache(); forget_user(TREEUSER, CLERK); cold5b()'
for _l in ("qa1b search one doctype", "qa1b search all doctypes and users"):
	SETUP[_l] = 'must(frappe.db.sql("select count(*) from __global_search where content like \'%quokkaword%\'")[0][0] == 7, "fixture rows"); forget_hash("global_search"); cold5b()'

# CASES committed: each SETUP asserts a clean start, each case restores the fixture in a finally
_WIPE = 'frappe.db.sql("delete from tabSessions where sid like \'qa1b%\'"); frappe.db.sql("delete from `tabActivity Log` where user=%s and operation=\'Logout\'", OTHER); frappe.db.sql("delete from __Auth where doctype=\'User\' and name=%s", OTHER); frappe.db.commit()'
COMMITTED_1B = [
	("qa1b c logout all sessions",  # sessions.py:46-128: newest first, one Activity Log row and one COMMIT for each
	 'for i in (1, 2, 3): frappe.db.sql("insert into tabSessions (user, sid, lastupdate, status) values (%s, %s, %s, \'Active\')", (OTHER, f"qa1b-sess-{i}", f"2026-12-20 03:00:0{i}"))\nfrappe.db.sql("insert into tabSessions (user, sid, lastupdate, status) values (%s, \'qa1b-sess-9\', now(), \'Active\')", CLERK)\nfrappe.db.commit()\ntry:\n'
	 '  a = out(lambda: pw_.update_password(OTHER, QA1B_PWD, logout_all_sessions=True)); frappe.db.rollback()\n  r = [a, frappe.db.sql("select sid from tabSessions where sid like \'qa1b%\'", pluck=True), frappe.db.sql("select subject, status, operation from `tabActivity Log` where user=%s and operation=\'Logout\'", OTHER), pwrow("User", OTHER)]\n'
	 'finally:\n  ' + _WIPE + '\nmust(r[1] == ["qa1b-sess-9"] and r[3], r)\nr', "run"),  # the new password survives the rollback: it was committed
	("qa1b c rebuild over the write limit",  # database.py:495-503: commits part way instead of failing
	 'b = tree()\ntry:\n  frappe.db.sql("update `tabM5 Tree` set lft=0, rgt=0"); frappe.db.MAX_WRITES_PER_TRANSACTION = frappe.db.transaction_writes + 3\n  r = out(lambda: ns_.rebuild_tree(TREE)); frappe.db.MAX_WRITES_PER_TRANSACTION = 200_000; frappe.db.rollback(); t = tree()\n'
	 'finally:\n  frappe.db.MAX_WRITES_PER_TRANSACTION = 200_000; ns_.rebuild_tree(TREE); frappe.db.commit()\nmust(tree() == b, "fixture not restored")\n[r, t]', "run"),
	("qa1b c document cache after commit",  # the third deletion of 0.1 row 10
	 'b = tree()\ntry:\n  d = frappe.get_doc(TREE, "t-a1"); ns_.update_nsm(d); plant(TREE); m = planted(TREE); frappe.db.commit(); r = planted(TREE)\nfinally:\n  unplant(TREE); frappe.db.commit()\nmust(m == [True] and tree() == b, [m, r])\n[m, r]', "run"),
]
SETUP["qa1b c logout all sessions"] = 'must(not frappe.db.sql("select 1 from tabSessions where sid like \'qa1b%\'") and not frappe.db.sql("select 1 from __Auth where doctype=\'User\' and name=%s", OTHER), "left over")'
SETUP["qa1b c rebuild over the write limit"] = 'must(sound(tree()), "tree not clean")'
SETUP["qa1b c document cache after commit"] = 'must(sound(tree()), "tree not clean")'
LIFECYCLE_QA |= {"qa1b c logout all sessions"}

GROUPS = (TREE_READ, TREE_NSM, TREE_DOC, JOBS_1B, PASSWORDS, USERS_1B, ADD_ROLE, REDIS_CACHE, WRAPPER, XLSX, FORMAT, TELEMETRY, SMALL, COMMITTED_1B,)
