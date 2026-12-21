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
