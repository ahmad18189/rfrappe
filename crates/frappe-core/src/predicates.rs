//! Frappe's own document-event side effects, rebuilt as checks (M5, "fail visibly").
//!
//! Stock runs handlers of its own on every document event: `doc_events["*"]` in
//! `frappe:frappe/hooks.py:221-269`, and in `run_method` notifications, webhooks, server scripts
//! and automations (`frappe:frappe/model/document.py:1587-1590`). RFrappe builds none of their
//! effects yet. Each is rebuilt as the predicate under which stock's handler is a no-op: when the
//! predicate holds the event passes silently, otherwise the caller raises `NotImplementedError`
//! naming the handler. A check is a query: any row means the handler would act.

/// A query whose rows mean a stock handler would act. `{dt}` in `sql` is the DocType, passed as
/// a parameter; `{event}` likewise.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Query {
    pub sql: &'static str,
    pub params: &'static [Param],
    /// The table may be absent on a site; stock's handler then returns (checked with
    /// `table_exists` first).
    pub table: Option<&'static str>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Param {
    Doctype,
    Event,
    /// The server-script name of the event (`EVENT_MAP`).
    ScriptEvent,
}

/// What a Frappe handler's no-op predicate depends on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Check {
    Rows(Query),
    /// No-op unless the save changed an Attach or Attach Image field: built (rust:attach).
    AttachFields,
    /// No-op unless the controller defines this attribute.
    ControllerAttr(&'static str),
    /// No-op unless the DocType is in a `notification_config` `for_doctype` list.
    NotificationConfig,
    /// No-op unless an app's `sqlite_search` hook lists the DocType; Frappe registers none.
    SqliteSearch,
    /// No-op unless `meta.enable_upload_first_workflow`.
    UploadFirstWorkflow,
    /// No-op only for some events.
    Events(&'static [&'static str], Box<Check>),
    /// A handler RFrappe has no predicate for: it always fails visibly.
    NotBuilt,
}

/// `log_types` (`frappe:frappe/model/__init__.py`), skipped by assignment rules.
pub const LOG_TYPES: &[&str] = &[
    "Version",
    "Error Log",
    "Scheduled Job Log",
    "Event Sync Log",
    "Event Update Log",
    "Access Log",
    "View Log",
    "Activity Log",
    "Energy Point Log",
    "Notification Log",
    "Email Queue",
    "DocShare",
    "Document Follow",
    "Console Log",
];

/// The core `notification_config` `for_doctype` keys (`frappe:frappe/core/notifications.py:7-16`).
pub const CORE_NOTIFICATION_DOCTYPES: &[&str] = &[
    "Error Log",
    "Communication",
    "ToDo",
    "Event",
    "Workflow Action",
];

const WORKFLOW: Query = Query {
    sql: "select `name` from `tabWorkflow` where `document_type`=%s and `is_active`=1 limit 1",
    params: &[Param::Doctype],
    table: None,
};

/// The predicate of one Frappe `doc_events` handler path.
pub fn frappe_handler(path: &str) -> Check {
    match path {
        // desk/notifications.py:165-176: built in frappe-py (rust:notifications), run before checks.
        "frappe.desk.notifications.clear_doctype_notifications" => Check::NotificationConfig,
        // workflow_action.py:92-95 and model/workflow.py:35-41.
        "frappe.workflow.doctype.workflow_action.workflow_action.process_workflow_actions" => {
            Check::Rows(WORKFLOW)
        }
        // core/doctype/file/utils.py:339-406: built in frappe-py (rust:attach), run before checks.
        "frappe.core.doctype.file.utils.attach_files_to_document" => Check::AttachFields,
        // assignment_rule.py:281-308.
        "frappe.automation.doctype.assignment_rule.assignment_rule.apply" => Check::Rows(Query {
            sql: "select `name` from `tabAssignment Rule` where `document_type`=%s and `disabled`=0 limit 1",
            params: &[Param::Doctype],
            table: None,
        }),
        // assignment_rule.py:378-401.
        "frappe.automation.doctype.assignment_rule.assignment_rule.update_due_date" => Check::Rows(Query {
            sql: "select `name` from `tabAssignment Rule` where `due_date_based_on` is not null \
                  and `due_date_based_on`!='' and `document_type`=%s and `disabled`=0 limit 1",
            params: &[Param::Doctype],
            table: None,
        }),
        // user_type.py:266-278.
        "frappe.core.doctype.user_type.user_type.apply_permissions_for_non_standard_user_type" => {
            Check::Rows(Query {
                sql: "select `name` from `tabUser Type` where `is_standard`=0 and `apply_user_permission_on`=%s limit 1",
                params: &[Param::Doctype],
                table: Some("tabUser Type"),
            })
        }
        // permission_log.py:34-36.
        "frappe.core.doctype.permission_log.permission_log.make_perm_log" => {
            Check::ControllerAttr("get_permission_log_options")
        }
        // search/sqlite_search.py:2050-2060, 2079-2089.
        "frappe.search.sqlite_search.update_doc_index" | "frappe.search.sqlite_search.delete_doc_index" => {
            Check::SqliteSearch
        }
        // flow/triggers/triggers.py:20-46,134-148.
        "frappe.flow.triggers.dispatch" => Check::Events(
            &["after_insert", "on_update", "on_submit", "on_cancel", "on_trash"],
            Box::new(Check::Rows(Query {
                sql: "select `name` from `tabFlow Trigger` where `event`='DocType Event' \
                      and `target_doctype`=%s and `enabled`=1 and `doc_event`=%s limit 1",
                params: &[Param::Doctype, Param::Event],
                table: Some("tabFlow Trigger"),
            })),
        ),
        // core/doctype/attachment_queue/attachment_queue.py:136.
        "frappe.core.doctype.attachment_queue.attachment_queue.unlink_deleted_document" => {
            Check::UploadFirstWorkflow
        }
        // automation/doctype/milestone_tracker/milestone_tracker.py:46-56.
        "frappe.automation.doctype.milestone_tracker.milestone_tracker.evaluate_milestone" => {
            Check::Rows(Query {
                sql: "select `name` from `tabMilestone Tracker` where `document_type`=%s and `disabled`=0 limit 1",
                params: &[Param::Doctype],
                table: None,
            })
        }
        _ => Check::NotBuilt,
    }
}

/// `EVENT_MAP` of `frappe:frappe/core/doctype/server_script/server_script_utils.py:6-25`.
pub fn server_script_event(method: &str) -> Option<&'static str> {
    Some(match method {
        "before_insert" => "Before Insert",
        "after_insert" => "After Insert",
        "before_validate" => "Before Validate",
        "validate" => "Before Save",
        "on_update" => "After Save",
        "before_rename" => "Before Rename",
        "after_rename" => "After Rename",
        "before_submit" => "Before Submit",
        "on_submit" => "After Submit",
        "before_cancel" => "Before Cancel",
        "on_cancel" => "After Cancel",
        "before_discard" => "Before Discard",
        "on_discard" => "After Discard",
        "on_trash" => "Before Delete",
        "after_delete" => "After Delete",
        "before_update_after_submit" => "Before Save (Submitted Document)",
        "on_update_after_submit" => "After Save (Submitted Document)",
        "before_print" => "Before Print",
        "on_payment_authorized" => "On Payment Authorization",
        _ => return None,
    })
}

/// The checks `run_method` makes after the handlers, for `method`
/// (`frappe:frappe/model/document.py:1587-1590`). Each is `(what, query)`.
pub fn run_method_extras(method: &str) -> Vec<(&'static str, Query)> {
    let mut out = Vec::new();
    // run_notifications (document.py:1596-1652): enabled Notifications of the DocType.
    if method != "onload" {
        out.push((
            "Notification (run_notifications)",
            Query {
                sql: "select `name` from `tabNotification` where `enabled`=1 and `document_type`=%s limit 1",
                params: &[Param::Doctype],
                table: None,
            },
        ));
    }
    // run_webhooks (integrations/doctype/webhook/__init__.py:33-51).
    if WEBHOOK_EVENTS.contains(&method) {
        out.push((
            "Webhook (run_webhooks)",
            Query {
                sql: "select `name` from `tabWebhook` where `enabled`=1 and `webhook_doctype`=%s limit 1",
                params: &[Param::Doctype],
                table: None,
            },
        ));
    }
    // run_server_script_for_doc_event (server_script_utils.py:34-49).
    if server_script_event(method).is_some() {
        out.push((
            "Server Script (run_server_script_for_doc_event)",
            Query {
                sql: "select `name` from `tabServer Script` where `disabled`=0 and `script_type`='DocType Event' \
                      and `reference_doctype`=%s and `doctype_event`=%s limit 1",
                params: &[Param::Doctype, Param::ScriptEvent],
                table: None,
            },
        ));
    }
    // run_automations (automation_engine/dispatch.py:11-37, registry.py:33-45): only the
    // methods with a trigger type.
    if AUTOMATION_METHODS.contains(&method) {
        out.push((
        "Automation Flow (run_automations)",
        Query {
            sql: "select `name` from `tabAutomation Flow` where `enabled`=1 and `document_type`=%s limit 1",
            params: &[Param::Doctype],
            table: Some("tabAutomation Flow"),
        },
        ));
    }
    out
}

/// `METHOD_TRIGGER` keys (`frappe:frappe/automation_engine/dispatch.py:11-18`).
const AUTOMATION_METHODS: &[&str] = &[
    "after_insert",
    "on_update",
    "on_change",
    "on_submit",
    "on_cancel",
    "on_trash",
];

/// `supported_events` of webhooks (`frappe:frappe/integrations/doctype/webhook/__init__.py:6-14`).
const WEBHOOK_EVENTS: &[&str] = &[
    "after_insert",
    "on_update",
    "on_submit",
    "on_cancel",
    "on_trash",
    "on_update_after_submit",
    "on_change",
];

/// Document Naming Rule (`frappe:frappe/model/naming.py:233-252`): rules of the DocType.
pub const NAMING_RULE: Query = Query {
    sql: "select `name` from `tabDocument Naming Rule` where `document_type`=%s and `disabled`=0 limit 1",
    params: &[Param::Doctype],
    table: None,
};

/// `meta.get_workflow()` for `validate_workflow` and `set_workflow_state_on_cancel`.
pub const ACTIVE_WORKFLOW: Query = WORKFLOW;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hooks::FRAPPE_STAR_EVENTS;

    #[test]
    fn doc_every_frappe_star_handler_has_a_predicate() {
        for (_, handlers) in FRAPPE_STAR_EVENTS {
            for handler in *handlers {
                assert_ne!(frappe_handler(handler), Check::NotBuilt, "{handler}");
            }
        }
        assert_eq!(
            frappe_handler("frappe.cache_manager.build_domain_restricted_doctype_cache"),
            Check::NotBuilt
        );
    }

    #[test]
    fn doc_run_method_extras_follow_the_event() {
        let names = |m| {
            run_method_extras(m)
                .into_iter()
                .map(|(n, _)| n)
                .collect::<Vec<_>>()
        };
        assert_eq!(names("before_naming").len(), 1, "notifications only");
        assert_eq!(names("on_update").len(), 4);
        assert_eq!(server_script_event("validate"), Some("Before Save"));
        assert_eq!(server_script_event("before_naming"), None);
    }
}
