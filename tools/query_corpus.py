"""The corpus of tools/query-diff (BOT-03 batch 2b): the query engine (`frappe.qb.get_query`,
`Engine`), `DatabaseQuery` (`frappe.get_all`/`get_list`) and the `frappe.db` reads and writes that
run through it. Same case format and worker as tools/db-diff (see tools/db_corpus.py).

Shapes come from the apps' call sites, cited `app:path:line` (pinned mirrors), put on tables every
Frappe site has (ToDo, User and Has Role, DocType and DocField, Contact and Contact Email, Role).
Run as Administrator. The metas the cases read are loaded in WARM, outside the windows: stock keeps
them in the shared cache across processes, RFrappe per process, and the meta loader's own
statements are not this corpus's subject (docs/catalog/batch-2b-deviations.txt). Cases with permissions applied are marked `perm`; they are expected to fail
visibly until the permission slice is built.
"""

from db_corpus import DUPLICATE, LOCK_WAIT, PRELUDE, SCRATCH  # noqa: F401

PRELUDE = PRELUDE + '''
from frappe.database.query import Engine
'''

WARM = '''
frappe.qb.from_(ToDo).select(ToDo.name).where(ToDo.role == datetime.time(9, 30)).walk()
OPERATOR_MAP["timespan"](ToDo.date, "last week")
for _dt in ("ToDo", "User", "User Role Profile", "Has Role", "Role", "System Settings", "DocField", "DocType"):
	frappe.get_meta(_dt)
# table_columns::tabToDo is per site; a stock clear_cache(doctype="ToDo") on one site only (as
# tools/meta-invalidation does on m5b) must not make case "get_all comment count" differ.
frappe.db.get_table_columns("ToDo")
'''

SETUP = {}
FORGET = {"is_table cold": ["is_table"]}

Q = "frappe.qb.get_query"

CASES = [
	# ---- fields ---------------------------------------------------------------------------------
	("fields default", f'{Q}("ToDo")', "both"),
	("fields str commas", f'{Q}("ToDo", fields="name, status,priority")', "both"),
	("fields star", f'{Q}("ToDo", fields="*", limit=1)', "walk"),
	("fields list alias", f'{Q}("ToDo", fields=["name", "status as s", "priority AS `p`"])', "both"),
	("fields backtick tab", f'{Q}("ToDo", fields=["`tabToDo`.`name`", "`tabToDo`.status"])', "both"),
	("fields tab child", f'{Q}("User", fields=["name", "`tabHas Role`.`role`"], filters={{"name": "Administrator"}}, order_by="`tabHas Role`.`role`")', "both"),
	# crm:crm/integrations/sla.py:65 (pluck); child field by table field name
	("fields child dot", f'{Q}("User", fields=["name", "roles.role as r"], filters={{"name": "Administrator"}}, order_by="r")', "both"),
	("fields link dot", f'{Q}("ToDo", fields=["name", "allocated_to.full_name", "assigned_by.full_name"])', "both"),
	("fields link twice", f'{Q}("ToDo", fields=["owner.full_name"], filters={{"owner.enabled": 1}})', "both"),
	("fields function dict", f'{Q}("ToDo", fields=[{{"COUNT": "*", "as": "n"}}, "status"], group_by="status", order_by="n desc")', "both"),
	("fields nested function", f'{Q}("ToDo", fields=[{{"IFNULL": ["description", "\'-\'"], "as": "d"}}, {{"MAX": "modified"}}])', "walk"),
	("fields operator dict", f'{Q}("ToDo", fields=[{{"ADD": ["idx", 1], "as": "i"}}, {{"DIV": [1, {{"NULLIF": [{{"LOCATE": ["\'x\'", "name"]}}, 0]}}]}}])', "walk"),
	("fields term", f'{Q}("ToDo", fields=[ToDo.name, fn.Count(ToDo.name).as_("c")], group_by="name")', "walk"),
	("fields child query", f'{Q}("DocType", fields=["name", {{"fields": ["fieldname", "fieldtype"]}}], filters={{"name": "Note"}})', "both"),
	("fields child query injected", f'{Q}("DocType", fields=["module", {{"permissions": ["role"]}}], filters={{"name": "Note"}})', "both"),
	("fields injected + distinct", f'{Q}("DocType", fields=["module", {{"permissions": ["role"]}}], distinct=True)', "walk"),
	("fields function string refused", f'{Q}("ToDo", fields=["count(name)"])', "walk"),
	("fields invalid refused", f'{Q}("ToDo", fields=["name; drop"])', "walk"),
	# ---- filters ----------------------------------------------------------------------------------
	("filters name", f'{Q}("User", filters="Administrator")', "both"),
	("filters int name", f'{Q}("ToDo", filters=0)', "walk"),
	("filters dict ops", f'{Q}("ToDo", filters={{"status": "Open", "priority": ["!=", "Low"], "idx": (">=", 0), "date": ("<", "2030-01-01")}})', "both"),
	("filters list 3", f'{Q}("ToDo", filters=["status", "=", "Open"])', "both"),
	("filters list of lists", f'{Q}("ToDo", filters=[["status", "in", ["Open", "Closed"]], ["ToDo", "priority", "not in", ("Low",)]])', "both"),
	("filters names list", f'{Q}("User", filters=["Administrator", "Guest"])', "both"),
	("filters in str", f'{Q}("ToDo", filters={{"status": ("in", "Open,Closed")}})', "both"),
	("filters in empty", f'{Q}("ToDo", filters={{"status": ("in", [])}})', "both"),
	("filters in with empty", f'{Q}("ToDo", filters={{"status": ("in", ["Open", "", None])}})', "both"),
	("filters like", f'{Q}("ToDo", filters={{"description": ("like", "%a%"), "status": ("not like", "C%")}})', "both"),
	("filters is set", f'{Q}("ToDo", filters={{"date": ("is", "set"), "priority": ("is", "not set"), "idx": ("is", "set")}})', "both"),
	("filters between", f'{Q}("ToDo", filters={{"date": ("between", ["2024-01-01", "2024-12-31"])}})', "both"),
	("filters between datetime", f'{Q}("ToDo", filters={{"modified": ("between", ["2024-01-01", "2024-12-31"])}})', "both"),
	("filters between datetime on date", f'{Q}("ToDo", filters={{"date": ("between", [datetime.datetime(2024, 1, 1, 10), datetime.datetime(2024, 2, 1, 10)])}})', "both"),
	("filters datetime on date", f'{Q}("ToDo", filters={{"date": (">", datetime.datetime(2024, 1, 1, 10))}})', "both"),
	("filters timespan", f'{Q}("ToDo", filters={{"modified": ("timespan", "this year")}}).walk()[0]', "run"),
	("filters previous", f'{Q}("ToDo", filters={{"modified": ("previous", "1 week")}}).walk()[0]', "run"),
	("filters regex", f'{Q}("ToDo", filters={{"name": ("regex", "^a")}})', "both"),
	("filters None eq", f'{Q}("ToDo", filters={{"date": None}})', "both"),
	("filters None ne", f'{Q}("ToDo", filters={{"date": ("!=", None), "status": ("!=", None)}})', "both"),
	("filters bool", f'{Q}("User", filters={{"enabled": True}}, fields=["name"])', "both"),
	("filters dict value json", f'{Q}("ToDo", filters={{"description": {{"a": 1}}}})', "walk"),
	("filters criterion", f'{Q}("ToDo", filters=ToDo.status == "Open")', "both"),
	("filters nested and/or", f'{Q}("ToDo", filters=[["status", "=", "Open"], "or", [["priority", "=", "High"], "and", ["idx", ">", 0]]])', "both"),
	("filters nested single group", f'{Q}("ToDo", filters=[[["status", "=", "Open"], "or", ["status", "=", "Closed"]]])', "both"),
	("filters nested bad op", f'{Q}("ToDo", filters=[["status", "=", "Open"], "xor", ["status", "=", "Closed"]])', "walk"),
	("filters child field auto", f'{Q}("User", filters={{"role": "System Manager"}})', "both"),
	("filters child doctype 4", f'{Q}("User", filters=[["Has Role", "role", "=", "System Manager"]])', "both"),
	("filters link dot", f'{Q}("ToDo", filters={{"allocated_to.enabled": 1}})', "both"),
	("filters backtick", f'{Q}("ToDo", filters={{"`tabToDo`.`status`": "Open"}})', "both"),
	("filters bad field", f'{Q}("ToDo", filters={{"status)": "Open"}})', "walk"),
	("filters _assign in", f'{Q}("ToDo", filters={{"_assign": ("in", ["a@x.com", ""])}})', "both"),
	("filters _assign eq", f'{Q}("ToDo", filters={{"_assign": "a_b@x.com"}})', "both"),
	("filters descendants", f'{Q}("ToDo", filters={{"name": ("descendants of", "x")}})', "walk"),
	("or_filters", f'{Q}("ToDo", filters={{"status": "Open"}}, or_filters={{"priority": "High", "idx": (">", 1)}})', "both"),
	("or_filters list", f'{Q}("ToDo", or_filters=[["priority", "=", "High"], ["description", "like", "%x%"]])', "both"),
	# ---- db_query_compat (frappe.get_list's mode) -----------------------------------------------------
	("compat ifnull ne", f'{Q}("ToDo", filters={{"description": ("!=", "x"), "priority": ""}}, db_query_compat=True)', "both"),
	("compat not in None", f'{Q}("ToDo", filters={{"description": ("not in", ["a", None])}}, db_query_compat=True)', "both"),
	("compat in None", f'{Q}("ToDo", filters={{"status": ("in", None)}}, db_query_compat=True)', "both"),
	("compat lt date", f'{Q}("ToDo", filters={{"date": ("<", "2024-01-01"), "modified": ("<", "2024-01-01")}}, db_query_compat=True)', "both"),
	("compat order asc default", f'{Q}("ToDo", order_by="modified", db_query_compat=True)', "walk"),
	("compat default order", f'{Q}("ToDo", order_by="KEEP_DEFAULT_ORDERING", db_query_compat=True)', "walk"),
	# ---- clauses -----------------------------------------------------------------------------------
	("order_by multi", f'{Q}("ToDo", order_by="status asc, modified desc, idx")', "both"),
	("order_by default", f'{Q}("ToDo", order_by="KEEP_DEFAULT_ORDERING")', "walk"),
	("order_by default DocType", f'{Q}("DocType", order_by="KEEP_DEFAULT_ORDERING", limit=2)', "both"),
	("order_by link", f'{Q}("ToDo", order_by="allocated_to.full_name")', "walk"),
	("order_by bad", f'{Q}("ToDo", order_by="status; drop")', "walk"),
	("group_by", f'{Q}("ToDo", fields=["status", {{"COUNT": "name", "as": "c"}}], group_by="status, priority")', "both"),
	("limit offset", f'{Q}("User", limit=2, offset=1, order_by="name")', "both"),
	("offset only", f'{Q}("User", offset=1, order_by="name")', "both"),
	("limit bad", f'{Q}("User", limit="2")', "walk"),
	("distinct", f'{Q}("DocField", fields=["fieldtype"], distinct=True, order_by="fieldtype", limit=3)', "both"),
	("for_update", f'{Q}("ToDo", for_update=True, skip_locked=True)', "walk"),
	("for_update nowait", f'{Q}("ToDo", filters={{"status": "Open"}}, for_update=True, wait=False)', "walk"),
	("update query", f'{Q}("ToDo", filters={{"name": "x"}}, update=True).set("status", "Closed")', "walk"),
	("delete query", f'{Q}("ToDo", filters={{"name": "x"}}, delete=True)', "walk"),
	("table object", f'{Q}(ToDo, fields=["name"])', "walk"),
	("chained", f'{Q}("ToDo", fields=["name"]).where(ToDo.idx > 0).orderby(ToDo.name)', "both"),
	("immutable", f'q = {Q}("ToDo"); q.immutable', "run"),
	# ---- Engine object (frappe:frappe/desk/reportview.py:1010-1075) --------------------------------------
	("Engine attributes", 'e = Engine(); q = e.get_query("ToDo", fields=["name"]); (e.doctype, e.table.get_sql(), e.query is q)', "run"),
	("Engine build_filter_conditions", 'e = Engine(); e.get_query("ToDo", db_query_compat=True); c = []; e.build_filter_conditions([["ToDo", "status", "=", "O\\\\pen"], ["ToDo", "date", "<", "2024-01-01"]], c); c', "run"),
	# ---- frappe.db through the engine ------------------------------------------------------------------
	("db.get_value name", 'frappe.db.get_value("User", "Administrator", "enabled")', "run"),
	("db.get_value list fields", 'frappe.db.get_value("User", "Administrator", ["name", "enabled", "user_type"])', "run"),
	("db.get_value as_dict", 'frappe.db.get_value("User", {"name": "Administrator"}, ["name", "enabled"], as_dict=True)', "run"),
	("db.get_value star", 'sorted(frappe.db.get_value("Role", "Guest", "*"))', "run"),
	("db.get_value list filters", 'frappe.db.get_value("User", [["name", "=", "Guest"]], "user_type")', "run"),
	("db.get_value order_by", 'frappe.db.get_value("Role", {"name": ("like", "%")}, "name", order_by="name desc")', "run"),
	("db.get_value cache", 'a = frappe.db.get_value("Role", "Guest", "desk_access", cache=True); b = frappe.db.get_value("Role", "Guest", "desk_access", cache=True); (a, b)', "run"),
	("db.get_value missing", 'frappe.db.get_value("User", "nobody@x", "name")', "run"),
	("db.get_value pluck", 'frappe.db.get_value("User", {"name": "Guest"}, "name", pluck=True)', "run"),
	("db.get_value run=False", 'frappe.db.get_value("User", "Guest", "name", run=False)', "run"),
	("db.get_value for_update", 'frappe.db.get_value("Role", "Guest", "name", for_update=True)', "run"),
	("db.get_value ignore missing column", 'frappe.db.get_value("Role", "Guest", "no_such_col", ignore=True)', "run"),
	("db.get_value single", 'frappe.db.get_value("System Settings", None, "country")', "run"),
	("db.get_value single list", 'frappe.db.get_value("System Settings", "System Settings", ["country", "language"])', "run"),
	("db.get_value single as_dict filters", 'sorted(frappe.db.get_value("System Settings", {"country": "x"}, "*", as_dict=True))', "run"),
	("db.get_values", 'frappe.db.get_values("Role", {"name": ("in", ["Guest", "All"])}, ["name", "desk_access"], order_by="name")', "run"),
	("db.get_values distinct", 'sorted(frappe.db.get_values("DocField", {"parent": "ToDo"}, "fieldtype", distinct=True, order_by="fieldtype"))', "run"),
	("db.get_values empty list", 'frappe.db.get_values("Role", [None], "name")', "run"),
	("db.exists name", 'frappe.db.exists("Role", "Guest")', "run"),
	("db.exists dict", 'frappe.db.exists({"doctype": "Role", "role_name": "Guest"})', "run"),
	("db.exists filters", 'frappe.db.exists("User", {"user_type": "System User", "enabled": 1})', "run"),
	("db.exists same", 'frappe.db.exists("System Settings", "System Settings")', "run"),
	("db.exists cache", 'frappe.db.exists("Role", "Guest", cache=True)', "run"),
	("db.count", 'frappe.db.count("Role")', "run"),
	("db.count filters", 'frappe.db.count("DocField", {"parent": "ToDo", "fieldtype": ("in", ["Data", "Link"])})', "run"),
	("db.count cache", 'frappe.db.count("Role", cache=True)', "run"),
	("db.count not distinct", 'frappe.db.count("Role", distinct=False)', "run"),
	("db.get_singles_dict", 'd = frappe.db.get_singles_dict("System Settings"); (type(d).__name__, d.get("country"))', "run"),
	("db.get_singles_dict cast", 'd = frappe.db.get_singles_dict("System Settings", cast=True); (d.get("float_precision"), d.get("enable_scheduler"))', "run"),
	("db.get_single_value", 'frappe.db.get_single_value("System Settings", "float_precision")', "run"),
	("db.get_single_value missing field", 'frappe.db.get_single_value("System Settings", "no_such_field")', "run"),
	("db.get_singles_value", 'frappe.db.get_singles_value("System Settings", "country", cache=False)', "run"),
	("db.field_exists", '(bool(frappe.db.field_exists("ToDo", "status")), frappe.db.field_exists("ToDo", "nope"))', "run"),
	("db.a_row_exists", 'bool(frappe.db.a_row_exists("Role"))', "run"),
	("db.set_value", f'frappe.db.set_value(SCRATCH, "s1", "title", "T", update_modified=False); frappe.db.get_value(SCRATCH, "s1", "title")', "run"),
	("db.set_value dict", f'frappe.db.set_value(SCRATCH, {{"value": 1}}, {{"title": "U", "value": 2}}, update_modified=False); frappe.db.count(SCRATCH, {{"value": 2}})', "run"),
	("db.set_single_value", 'frappe.db.set_single_value("System Settings", "country", "Egypt", update_modified=False); frappe.db.get_single_value("System Settings", "country", cache=False)', "run"),
	("db.delete", f'frappe.db.delete(SCRATCH, {{"name": "s1"}}); frappe.db.count(SCRATCH)', "run"),
	("db.delete conditions", f'frappe.db.delete(SCRATCH, conditions={{"name": "s2"}})', "run"),
	("db.get_all", 'frappe.db.get_all("Role", filters={"name": "Guest"}, pluck="name")', "run"),
	("is_table cold", '(frappe.is_table("Has Role"), frappe.is_table("User"))', "run"),
	# ---- frappe.get_all / DatabaseQuery ------------------------------------------------------------------
	("get_all default", 'frappe.get_all("Role", order_by="name", limit=3)', "run"),
	("get_all pluck", 'frappe.get_all("User", filters={"enabled": 1}, pluck="name", order_by="name")', "run"),
	("get_all as_list", 'frappe.get_all("Role", fields=["name", "desk_access"], filters={"name": ("in", ["Guest", "All"])}, as_list=True, order_by="name")', "run"),
	("get_all positional", 'frappe.get_all("Role", ["name"], {"name": "Guest"})', "run"),
	("get_all swapped", 'frappe.get_all("Role", {"name": "Guest"}, ["name", "role_name"])', "run"),
	("get_all limit_start page_length", 'frappe.get_all("Role", fields=["name"], order_by="name", limit_start=1, limit_page_length=2)', "run"),
	("get_all start page_length", 'frappe.get_all("Role", fields=["name"], order_by="name", start=1, page_length=2)', "run"),
	("get_all group_by", 'frappe.get_all("DocField", fields=["fieldtype", "count(name) as c"], filters={"parent": "ToDo"}, group_by="fieldtype")', "run"),
	("get_all group_by dict", 'frappe.get_all("DocField", fields=["fieldtype", {"COUNT": "name", "as": "c"}], filters={"parent": "ToDo"}, group_by="fieldtype", order_by="fieldtype")', "run"),
	("get_all distinct", 'frappe.get_all("DocField", fields=["fieldtype"], filters={"parent": "ToDo"}, distinct=True, order_by="fieldtype")', "run"),
	("get_all child field", 'frappe.get_all("User", fields=["name", "roles.role"], filters={"name": "Administrator", "roles.role": "System Manager"})', "run"),
	("get_all child table query", 'frappe.get_all("DocType", fields=["name", {"permissions": ["role", "read"]}], filters={"name": "Note"})', "run"),
	("get_all or_filters", 'frappe.get_all("Role", or_filters=[["name", "=", "Guest"], ["name", "=", "All"]], order_by="name")', "run"),
	("get_all comment count", 'frappe.get_all("ToDo", fields=["name"], with_comment_count=True, limit=1)', "run"),
	("get_all run=False", 'frappe.get_all("Role", filters={"name": "Guest"}, run=False)', "walk"),
	("get_all ignore_ddl", 'frappe.get_all("No Such Table", ignore_ddl=True)', "run"),
	("db.get_list", 'frappe.db.get_list("Role", filters={"name": "Guest"}, ignore_permissions=True)', "run"),
	# ---- QA additions -------------------------------------------------------------------------------
	("filters not descendants of", f'{Q}("ToDo", filters={{"name": ("not descendants of", "x")}})', "walk"),
	("filters ancestors of", f'{Q}("ToDo", filters={{"name": ("ancestors of", "x")}})', "walk"),
	("filters not ancestors of", f'{Q}("ToDo", filters={{"name": ("not ancestors of", "x")}})', "walk"),
	("filters not in empty", f'{Q}("ToDo", filters={{"status": ("not in", [])}})', "both"),
	("filters ne list", f'{Q}("ToDo", filters={{"status": ("!=", ["a"])}})', "walk"),
	("filters like int column", f'{Q}("ToDo", filters={{"idx": ("like", 1)}})', "both"),
	("get_all fields sum string", 'frappe.get_all("ToDo", fields=["sum(idx) as s"])', "run"),
	("get_all fields max string", 'frappe.get_all("ToDo", fields=["max(modified) as m"])', "run"),
	("get_all fields distinct string", 'frappe.get_all("DocField", fields=["distinct fieldtype"])', "run"),
	("get_all fields str", 'frappe.get_all("Role", fields="name", filters={"name": "Guest"})', "run"),
	("get_all fields star list", 'frappe.get_all("Role", fields=["*"], filters={"name": "Guest"})[0]["name"]', "run"),
	("get_all order_by None", 'sorted(frappe.get_all("Role", order_by=None, pluck="name"))', "run"),
	("get_all order_by empty", 'sorted(frappe.get_all("Role", order_by="", pluck="name"))', "run"),
	("get_all limit None", 'sorted(frappe.get_all("Role", limit=None, pluck="name"))', "run"),
	("get_all limit_page_length None", 'sorted(frappe.get_all("Role", limit_page_length=None, pluck="name"))', "run"),
	("get_query join chained", f'{Q}("ToDo", fields=["name"]).join(Role).on(Role.name == ToDo.role).where(Role.desk_access == 1)', "both"),
	("get_all run=0 child field walk", 'frappe.get_all("User", fields=["name", "roles.role"], filters={"name": "Administrator"}, run=0)', "walk"),
	("get_list ignore_permissions", 'frappe.get_list("Role", fields=["name", "desk_access"], filters={"desk_access": 1}, or_filters=[["name", "=", "Guest"], ["name", "like", "Sys%"]], order_by="name", ignore_permissions=True)', "run"),
	("m5-clerk get_all and get_value", 'block("frappe.set_user(\'m5-clerk@example.com\')\\ntry:\\n\\tr = (frappe.session.user, frappe.get_all(\'Role\', filters={\'name\': \'Guest\'}, pluck=\'name\'), frappe.db.get_value(\'User\', \'Administrator\', \'user_type\'))\\nfinally:\\n\\tfrappe.set_user(\'Administrator\')")', "run"),
	("get_all child doctype filter or_filters", 'frappe.get_all("User", filters=[["Has Role", "role", "=", "System Manager"]], or_filters=[["Has Role", "role", "=", "Guest"], ["name", "=", "Administrator"]], fields=["name"], distinct=True, order_by="name")', "run"),
	("get_all nested child field", 'frappe.get_all("User", filters=[["roles.role", "=", "System Manager"], "or", ["name", "=", "Guest"]], fields=["name"], distinct=True, order_by="name")', "run"),
	("get_all unknown kwarg", 'frappe.get_all("Role", no_such_arg=1)', "run"),
	("db.set_value update_modified", f'frappe.db.set_value(SCRATCH, "s1", "title", "M", modified="2024-01-01 00:00:00", update_modified=True); frappe.db.get_value(SCRATCH, "s1", ["title", "modified", "modified_by"])', "run"),
	("db.get_value as_dict for_update", 'frappe.db.get_value("Role", "Guest", ["name", "desk_access"], as_dict=True, for_update=True)', "run"),
	# ---- permissions applied (perm) ---------------------------------------------------------------------
	("perm get_list Administrator", 'frappe.get_list("Role", filters={"name": "Guest"})', "run"),
	# decision 0006 probe: get_list with a child-table filter and a child field
	("perm get_list child filter and field", 'frappe.get_list("User", fields=["name", "roles.role"], filters={"roles.role": "System Manager"})', "run"),
	("perm qb ignore_permissions=False", f'{Q}("ToDo", ignore_permissions=False)', "walk"),
	# decision 0006 probe: Engine().get_user_permission_conditions(...) combined with &
	("perm user permission conditions &", 'e = Engine(); e.get_query("ToDo"); cs = e.get_user_permission_conditions("ToDo", e.table); frappe.qb.from_(ToDo).select(ToDo.name).where(Criterion.all(cs) & (ToDo.status == "Open"))', "walk"),
	("perm build_match_conditions", 'e = Engine(); e.get_query("ToDo", db_query_compat=True); e.build_match_conditions()', "run"),
]
