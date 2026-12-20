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
