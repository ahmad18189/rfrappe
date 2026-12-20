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
