app_name = "qa_m5"
app_title = "QA M5"
app_publisher = "rbench QA"
app_description = "Test app for RFrappe M5"
app_email = "qa@example.com"
app_license = "mit"

_EVENTS = (
	"before_validate", "validate", "before_insert", "after_insert", "before_save", "on_update",
	"before_submit", "on_submit", "before_cancel", "on_cancel", "on_trash", "after_delete",
	"on_change", "before_naming",
)

doc_events = {
	"M5 Order": {event: "qa_m5.trace.doc_event" for event in _EVENTS},
	"*": {event: "qa_m5.trace.any_event" for event in _EVENTS},
}

has_permission = {"M5 Order": "qa_m5.trace.has_permission"}

# Piece 3 (tools/p3-serve): mark each request and job in the general log, and the ARC-04 re-entry.
before_request = ["qa_m5.p3.before_request"]
after_request = ["qa_m5.p3.after_request"]
before_job = ["qa_m5.p3.before_job"]
after_job = ["qa_m5.p3.after_job"]
doc_events["M5 Order"]["after_insert"] = ["qa_m5.trace.doc_event", "qa_m5.p3.reentry"]
# ARC-04, the SRS case (tools/p3-serve steps arc04-http and arc04-job): saving an existing order
# re-enters frappe from on_update; the note it inserts re-enters again from after_insert.
doc_events["M5 Order"]["on_update"] = ["qa_m5.trace.doc_event", "qa_m5.p3.arc04_on_update"]
doc_events["M5 Note"] = {"after_insert": "qa_m5.p3.arc04_b_after_insert"}

# BOT-03 batch 3 (tools/query-diff, tools/perm_fixture.py): permission hooks for the clerk.
has_permission["M5 Perm Doc"] = "qa_m5.perm.perm_doc_has_permission"
permission_query_conditions = {
	"M5 Perm Doc": "qa_m5.perm.perm_doc_query_conditions",
	"M5 Owner Doc": "qa_m5.perm.owner_doc_query_conditions",
}

# BOT-03 batch 4b (tools/docs4b_qa_cases.py): mapping and rename doc_events, the mapper's
# override_whitelisted_methods, ignore_links_on_delete and importable_doctypes.
for _dt in ("M5 Map Target", "M5 Rename Doc"):
	doc_events.setdefault(_dt, {})
	for _event in ("before_mapping", "after_mapping", "before_rename", "after_rename"):
		doc_events[_dt][_event] = "qa_m5.trace.qa4b_event"
for _event in ("before_mapping", "after_mapping", "before_rename", "after_rename"):
	doc_events["*"][_event] = "qa_m5.trace.qa4b_any_event"
override_whitelisted_methods = {"qa_m5.mapping.old_make": "qa_m5.mapping.make_map_target"}
ignore_links_on_delete = ["M5 Rename Log"]
importable_doctypes = ["M5 Toggle"]
notification_config = "qa_m5.notifications.get_notification_config"

# BOT-03 batch 5a (tools/desk5a_corpus.py): search_widget's standard query (the last entry wins,
# frappe:frappe/desk/search.py:178-181) and an overridden query method (:187).
standard_queries = {"M5 Toggle": ["qa_m5.search.query_first", "qa_m5.search.query_ok"]}
override_whitelisted_methods["qa_m5.search.query_old"] = "qa_m5.search.query_ok"

# BOT-03 batch 5b (tools/desk5b_corpus.py): the clerk is refused q5b-a2 of M5 Assign Doc; hooks on
# the desk DocTypes in CRM's forms (crm:crm/hooks.py:261-284), recorded in frappe.flags.qa5b_calls;
# a self-notify Notification Type.
has_permission["M5 Assign Doc"] = "qa_m5.perm.assign_has_permission"
for _dt, _events in (
	("ToDo", ("validate", "after_insert", "on_update")),
	("Comment", ("after_insert", "on_update")),
	("Notification Log", ("before_insert",)),
	("Tag Link", ("after_insert",)),
	("DocShare", ("after_insert",)),
	("Document Follow", ("after_insert",)),
):
	doc_events.setdefault(_dt, {})
	for _event in _events:
		doc_events[_dt][_event] = "qa_m5.trace.qa5b_event"
notification_self_notify_types = ["QA5B Self"]

# BOT-03 batch 5c (tools/desk5c_corpus.py): the hooks a form load reads, on M5 Form Doc (qa_m5/form5c.py).
additional_timeline_content = {
	"*": ["qa_m5.form5c.any_timeline"],
	"M5 Form Doc": ["qa_m5.form5c.form_timeline"],
}
override_doctype_dashboards = {"M5 Form Doc": "qa_m5.form5c.dashboard"}
doctype_js = {"M5 Form Doc": "public/js/q5c_hook.js"}
doctype_list_js = {"M5 Form Doc": "public/js/q5c_hook_list.js"}
auto_cancel_exempted_doctypes = ["M5 Form Exempt"]
has_permission["M5 Form Doc"] = "qa_m5.form5c.form_doc_has_permission"
has_permission["Comment"] = "qa_m5.form5c.comment_has_permission"
doc_events["View Log"] = {"after_insert": "qa_m5.form5c.view_log"}

# BOT-03 batch 1c (tools/utils1c_corpus.py): what the jinja hook takes and what it drops.
jinja = {
	"methods": ["qa_m5.jinja_methods", "qa_m5.jinja_extra.one", "qa_m5.jinja_extra.alias", "qa_m5.jinja_extra.part",
		"qa_m5.jinja_extra.Klass", "frappe.utils.cint"],
	"filters": ["qa_m5.jinja_extra.shout", "qa_m5.jinja_extra.wordcount", "qa_m5.jinja_extra.part"],
}
