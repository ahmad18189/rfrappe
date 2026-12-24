//! App hooks: the merge of each app's `hooks.py` values in installed-app order and Frappe's own
//! hooks as Rust data (decision 0003, M5).
//!
//! Python evaluates each app's `hooks.py` (`frappe:frappe/__init__.py:982-1006`) and hands the
//! members over as `HookValue`s; this module merges them as `append_hook` does
//! (`:1039-1057`) and resolves `doc_events` (`:966-980`). Frappe's own hooks are rebuilt here only
//! where M5 reads them; asking for any other of Frappe's hooks fails visibly.

use std::fmt;

/// A hook value as Python holds it: tuples and non-string keys survive.
#[derive(Clone, Debug, PartialEq)]
pub enum HookValue {
    None,
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(String),
    List(Vec<HookValue>),
    Tuple(Vec<HookValue>),
    Dict(Vec<(HookValue, HookValue)>),
}

use HookValue as H;

impl HookValue {
    pub fn str(s: &str) -> HookValue {
        H::Str(s.into())
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            H::Str(s) => Some(s),
            _ => None,
        }
    }

    pub fn get(&self, key: &str) -> Option<&HookValue> {
        match self {
            H::Dict(items) => items
                .iter()
                .find(|(k, _)| k.as_str() == Some(key))
                .map(|(_, v)| v),
            _ => None,
        }
    }

    /// The strings of a list value; a single string counts as a list of one.
    pub fn strings(&self) -> Vec<String> {
        match self {
            H::Str(s) => vec![s.clone()],
            H::List(items) | H::Tuple(items) => items
                .iter()
                .filter_map(|v| v.as_str().map(String::from))
                .collect(),
            _ => Vec::new(),
        }
    }
}

/// Stock's `TypeError` when the same hook has a dict in one app and a list in another.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TypeClash {
    pub hook: String,
    pub app: String,
}

impl fmt::Display for TypeClash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "Hook {:?} in app {:?} has a different type than the same hook in another app",
            self.hook, self.app
        )
    }
}

fn slot<'a>(
    target: &'a mut Vec<(HookValue, HookValue)>,
    key: &HookValue,
    empty: HookValue,
) -> &'a mut HookValue {
    let at = match target.iter().position(|(k, _)| k == key) {
        Some(at) => at,
        None => {
            target.push((key.clone(), empty));
            target.len() - 1
        }
    };
    &mut target[at].1
}

/// Stock's `AttributeError` from `append_hook` when a hook has a dict in one app and a list in
/// another.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HookShapeClash;

/// `append_hook(target, key, value)` (frappe:frappe/__init__.py:1039-1057).
pub fn append_hook(
    target: &mut Vec<(HookValue, HookValue)>,
    key: &HookValue,
    value: &HookValue,
) -> Result<(), HookShapeClash> {
    match value {
        H::Dict(items) => {
            let inner = slot(target, key, H::Dict(Vec::new()));
            let H::Dict(inner) = inner else {
                return Err(HookShapeClash);
            };
            for (k, v) in items {
                append_hook(inner, k, v)?;
            }
            Ok(())
        }
        other => {
            let list = slot(target, key, H::List(Vec::new()));
            let H::List(list) = list else {
                return Err(HookShapeClash);
            };
            match other {
                H::List(items) => list.extend(items.iter().cloned()),
                single => list.push(single.clone()),
            }
            Ok(())
        }
    }
}

/// `_load_app_hooks()` over `(app, members)` in installed-app order; each app's members in
/// `inspect.getmembers` order. Frappe's members come from [`frappe_hooks`].
pub fn merge(
    apps: &[(String, Vec<(String, HookValue)>)],
) -> Result<Vec<(HookValue, HookValue)>, TypeClash> {
    let mut hooks = Vec::new();
    for (app, members) in apps {
        for (key, value) in members {
            append_hook(&mut hooks, &H::str(key), value).map_err(|HookShapeClash| TypeClash {
                hook: key.clone(),
                app: app.clone(),
            })?;
        }
    }
    Ok(hooks)
}

/// `get_doc_hooks()`: `doc_events` with tuple keys expanded (`frappe:frappe/__init__.py:966-980`).
pub fn doc_hooks(hooks: &[(HookValue, HookValue)]) -> Vec<(HookValue, HookValue)> {
    let mut out = Vec::new();
    let events = hooks
        .iter()
        .find(|(k, _)| k.as_str() == Some("doc_events"))
        .map(|(_, v)| v);
    if let Some(H::Dict(items)) = events {
        for (key, value) in items {
            match key {
                H::Tuple(doctypes) => {
                    for doctype in doctypes {
                        let _ = append_hook(&mut out, doctype, value);
                    }
                }
                key => {
                    let _ = append_hook(&mut out, key, value);
                }
            }
        }
    }
    out
}

/// The handlers `Document.hook` composes for `method` (`frappe:frappe/model/document.py:1984-1988`):
/// `doc_events[doctype][method]` then `doc_events["*"][method]`.
pub fn doc_event_handlers(
    doc_hooks: &[(HookValue, HookValue)],
    doctype: &str,
    method: &str,
) -> Vec<String> {
    let mut out = Vec::new();
    for key in [doctype, "*"] {
        if let Some((_, events)) = doc_hooks.iter().find(|(k, _)| k.as_str() == Some(key)) {
            if let Some(handlers) = events.get(method) {
                out.extend(handlers.strings());
            }
        }
    }
    out
}

fn dict(items: Vec<(&str, HookValue)>) -> HookValue {
    H::Dict(items.into_iter().map(|(k, v)| (H::str(k), v)).collect())
}

fn list(items: &[&str]) -> HookValue {
    H::List(items.iter().map(|s| H::str(s)).collect())
}

/// Frappe's own hook names that RFrappe has not rebuilt yet. Asking for one fails visibly
/// (`frappe:frappe/hooks.py`).
pub const NOT_BUILT: &[&str] = &[
    "add_to_apps_screen",
    "after_app_build",
    "after_app_install",
    "after_app_uninstall",
    "after_install",
    "after_migrate",
    "app_include_css",
    "app_include_icons",
    "app_include_js",
    "base_template",
    "before_app_uninstall",
    "before_install",
    "before_migrate",
    "before_tests",
    "calendars",
    "code_only_modules",
    "default_log_clearing_doctypes",
    "email_append_to",
    "email_css",
    "export_python_type_annotations",
    "expose_discovery_source",
    "extend_bootinfo",
    "on_login",
    "on_session_creation",
    "otp_methods",
    "page_js",
    "page_renderer",
    "pdf_generator",
    "require_type_annotated_api_methods",
    "scheduler_events",
    "setup_wizard_exception",
    "sounds",
    "standard_help_items",
    "user_data_fields",
    "user_invitation",
    "web_include_css",
    "web_include_icons",
    "web_include_js",
    "website_redirects",
    "website_route_rules",
];

/// Frappe's own `override_whitelisted_methods` (`frappe:frappe/hooks.py:478-498`), in stock's
/// order: the legacy File and OAuth2 method names and what they now call.
pub const FRAPPE_OVERRIDE_WHITELISTED_METHODS: &[(&str, &str)] = &[
    ("frappe.utils.file_manager.download_file", "download_file"),
    (
        "frappe.core.doctype.file.file.download_file",
        "download_file",
    ),
    (
        "frappe.core.doctype.file.file.unzip_file",
        "frappe.core.api.file.unzip_file",
    ),
    (
        "frappe.core.doctype.file.file.get_attached_images",
        "frappe.core.api.file.get_attached_images",
    ),
    (
        "frappe.core.doctype.file.file.get_files_in_folder",
        "frappe.core.api.file.get_files_in_folder",
    ),
    (
        "frappe.core.doctype.file.file.get_files_by_search_text",
        "frappe.core.api.file.get_files_by_search_text",
    ),
    (
        "frappe.core.doctype.file.file.get_max_file_size",
        "frappe.core.api.file.get_max_file_size",
    ),
    (
        "frappe.core.doctype.file.file.create_new_folder",
        "frappe.core.api.file.create_new_folder",
    ),
    (
        "frappe.core.doctype.file.file.move_file",
        "frappe.core.api.file.move_file",
    ),
    (
        "frappe.core.doctype.file.file.zip_files",
        "frappe.core.api.file.zip_files",
    ),
    (
        "frappe.www.login.login_via_google",
        "frappe.integrations.oauth2_logins.login_via_google",
    ),
    (
        "frappe.www.login.login_via_github",
        "frappe.integrations.oauth2_logins.login_via_github",
    ),
    (
        "frappe.www.login.login_via_facebook",
        "frappe.integrations.oauth2_logins.login_via_facebook",
    ),
    (
        "frappe.www.login.login_via_frappe",
        "frappe.integrations.oauth2_logins.login_via_frappe",
    ),
    (
        "frappe.www.login.login_via_office365",
        "frappe.integrations.oauth2_logins.login_via_office365",
    ),
    (
        "frappe.www.login.login_via_salesforce",
        "frappe.integrations.oauth2_logins.login_via_salesforce",
    ),
    (
        "frappe.www.login.login_via_fairlogin",
        "frappe.integrations.oauth2_logins.login_via_fairlogin",
    ),
];

/// The Frappe-defined `doc_events["*"]` handler paths (`frappe:frappe/hooks.py:221-269`).
pub const FRAPPE_STAR_EVENTS: &[(&str, &[&str])] = &[
    ("after_insert", &["frappe.flow.triggers.dispatch"]),
    (
        "on_update",
        &[
            "frappe.desk.notifications.clear_doctype_notifications",
            "frappe.workflow.doctype.workflow_action.workflow_action.process_workflow_actions",
            "frappe.core.doctype.file.utils.attach_files_to_document",
            "frappe.automation.doctype.assignment_rule.assignment_rule.apply",
            "frappe.automation.doctype.assignment_rule.assignment_rule.update_due_date",
            "frappe.core.doctype.user_type.user_type.apply_permissions_for_non_standard_user_type",
            "frappe.core.doctype.permission_log.permission_log.make_perm_log",
            "frappe.search.sqlite_search.update_doc_index",
            "frappe.flow.triggers.dispatch",
        ],
    ),
    ("on_submit", &["frappe.flow.triggers.dispatch"]),
    (
        "after_rename",
        &["frappe.desk.notifications.clear_doctype_notifications"],
    ),
    (
        "on_cancel",
        &[
            "frappe.desk.notifications.clear_doctype_notifications",
            "frappe.workflow.doctype.workflow_action.workflow_action.process_workflow_actions",
            "frappe.automation.doctype.assignment_rule.assignment_rule.apply",
            "frappe.flow.triggers.dispatch",
        ],
    ),
    (
        "on_trash",
        &[
            "frappe.desk.notifications.clear_doctype_notifications",
            "frappe.workflow.doctype.workflow_action.workflow_action.process_workflow_actions",
            "frappe.search.sqlite_search.delete_doc_index",
            "frappe.core.doctype.attachment_queue.attachment_queue.unlink_deleted_document",
            "frappe.flow.triggers.dispatch",
        ],
    ),
    (
        "on_update_after_submit",
        &[
            "frappe.workflow.doctype.workflow_action.workflow_action.process_workflow_actions",
            "frappe.automation.doctype.assignment_rule.assignment_rule.apply",
            "frappe.automation.doctype.assignment_rule.assignment_rule.update_due_date",
            "frappe.core.doctype.file.utils.attach_files_to_document",
        ],
    ),
    (
        "on_change",
        &["frappe.automation.doctype.milestone_tracker.milestone_tracker.evaluate_milestone"],
    ),
    (
        "after_delete",
        &["frappe.core.doctype.permission_log.permission_log.make_perm_log"],
    ),
];

/// Frappe's per-DocType `doc_events` (`frappe:frappe/hooks.py:258-277`); none is rebuilt, so a
/// document of these DocTypes fails visibly when one would run (DocShare: a share of a chat).
const FRAPPE_DOCTYPE_EVENTS: &[(&str, &[(&str, &str)])] = &[
    (
        "Event",
        &[
            ("after_insert", "frappe.integrations.doctype.google_calendar.google_calendar.insert_event_in_google_calendar"),
            ("on_update", "frappe.integrations.doctype.google_calendar.google_calendar.update_event_in_google_calendar"),
            ("on_trash", "frappe.integrations.doctype.google_calendar.google_calendar.delete_event_from_google_calendar"),
        ],
    ),
    (
        "Contact",
        &[
            ("after_insert", "frappe.integrations.doctype.google_contacts.google_contacts.insert_contacts_to_google_contacts"),
            ("on_update", "frappe.integrations.doctype.google_contacts.google_contacts.update_contacts_to_google_contacts"),
        ],
    ),
    ("DocType", &[("on_update", "frappe.cache_manager.build_domain_restricted_doctype_cache")]),
    ("Page", &[("on_update", "frappe.cache_manager.build_domain_restricted_page_cache")]),
    ("DocShare", &[("on_trash", "frappe.flow.doctype.flow_session.flow_session.on_share_removed")]),
];

/// `permission_query_conditions` of `frappe:frappe/hooks.py:140-172`. Only the handlers in
/// `BUILT_PERMISSION_QUERY_CONDITIONS` are rebuilt (in `frappe-py`); the others fail visibly.
const FRAPPE_PERMISSION_QUERY_CONDITIONS: &[(&str, &str)] = &[
    ("Event", "frappe.desk.doctype.event.event.get_permission_query_conditions"),
    ("ToDo", "frappe.desk.doctype.todo.todo.get_permission_query_conditions"),
    ("User", "frappe.core.doctype.user.user.get_permission_query_conditions"),
    ("Dashboard Settings", "frappe.desk.doctype.dashboard_settings.dashboard_settings.get_permission_query_conditions"),
    ("Notification Log", "frappe.desk.doctype.notification_log.notification_log.get_permission_query_conditions"),
    ("Dashboard", "frappe.desk.doctype.dashboard.dashboard.get_permission_query_conditions"),
    ("Dashboard Chart", "frappe.desk.doctype.dashboard_chart.dashboard_chart.get_permission_query_conditions"),
    ("Number Card", "frappe.desk.doctype.number_card.number_card.get_permission_query_conditions"),
    ("Notification Settings", "frappe.desk.doctype.notification_settings.notification_settings.get_permission_query_conditions"),
    ("Note", "frappe.desk.doctype.note.note.get_permission_query_conditions"),
    ("Kanban Board", "frappe.desk.doctype.kanban_board.kanban_board.get_permission_query_conditions"),
    ("Contact", "frappe.contacts.address_and_contact.get_permission_query_conditions_for_contact"),
    ("Address", "frappe.contacts.address_and_contact.get_permission_query_conditions_for_address"),
    ("Comment", "frappe.core.doctype.comment.comment.get_permission_query_conditions"),
    ("Communication", "frappe.core.doctype.communication.communication.get_permission_query_conditions_for_communication"),
    ("Workflow Action", "frappe.workflow.doctype.workflow_action.workflow_action.get_permission_query_conditions"),
    ("Prepared Report", "frappe.core.doctype.prepared_report.prepared_report.get_permission_query_condition"),
    ("File", "frappe.core.doctype.file.file.get_permission_query_conditions"),
    ("User Invitation", "frappe.core.doctype.user_invitation.user_invitation.get_permission_query_conditions"),
    ("Tag Link", "frappe.desk.doctype.tag_link.tag_link.get_permission_query_conditions"),
    ("Attachment Queue", "frappe.core.doctype.attachment_queue.attachment_queue.get_permission_query_conditions"),
    ("Document Follow", "frappe.email.doctype.document_follow.document_follow.get_permission_query_conditions"),
    ("Custom Sidebar", "frappe.desk.doctype.custom_sidebar.custom_sidebar.get_permission_query_conditions"),
    ("Dock", "frappe.desk.doctype.dock.dock.get_permission_query_conditions"),
    ("Workspace", "frappe.desk.doctype.workspace.workspace.get_permission_query_conditions"),
    ("Flow Session", "frappe.flow.permissions.session_query_conditions"),
    ("Flow Run", "frappe.flow.permissions.session_query_conditions"),
    ("Flow Agent Memory", "frappe.flow.permissions.memory_query_conditions"),
    ("Flow Agent", "frappe.flow.permissions.role_query_conditions"),
    ("Flow Model", "frappe.flow.permissions.role_query_conditions"),
    ("Flow Skill", "frappe.flow.permissions.skill_query_conditions"),
];

/// Frappe's own `permission_query_conditions` and `has_permission` handlers RFrappe runs as Rust
/// (frappe:frappe/core/doctype/user/user.py:1546-1559, frappe:frappe/desk/doctype/todo/todo.py:149-172;
/// batch 5a: frappe:frappe/desk/doctype/event/event.py:286-308,
/// frappe:frappe/core/doctype/communication/communication.py:539-560,
/// frappe:frappe/workflow/doctype/workflow_action/workflow_action.py:59-81,
/// frappe:frappe/contacts/address_and_contact.py:92-139; batch 5b: Notification Log,
/// Notification Settings, Document Follow and Tag Link, frappe:frappe/hooks.py:145-194; batch 5c:
/// Kanban Board, frappe:frappe/desk/doctype/kanban_board/kanban_board.py:255-272, and Comment,
/// frappe:frappe/core/doctype/comment/comment.py:127-184; batch 1c: File's `has_permission`,
/// frappe:frappe/core/doctype/file/file.py:1129-1166; batch 6b1: Contact's and Address's `has_permission`,
/// frappe:frappe/contacts/address_and_contact.py:92-109).
pub const BUILT_PERMISSION_HANDLERS: &[&str] = &[
    "frappe.core.doctype.user.user.get_permission_query_conditions",
    "frappe.core.doctype.user.user.has_permission",
    "frappe.desk.doctype.todo.todo.get_permission_query_conditions",
    "frappe.desk.doctype.todo.todo.has_permission",
    "frappe.desk.doctype.event.event.get_permission_query_conditions",
    "frappe.desk.doctype.event.event.has_permission",
    "frappe.core.doctype.communication.communication.get_permission_query_conditions_for_communication",
    "frappe.workflow.doctype.workflow_action.workflow_action.get_permission_query_conditions",
    "frappe.contacts.address_and_contact.get_permission_query_conditions_for_contact",
    "frappe.contacts.address_and_contact.get_permission_query_conditions_for_address",
    "frappe.desk.doctype.notification_log.notification_log.get_permission_query_conditions",
    "frappe.desk.doctype.notification_log.notification_log.has_permission",
    "frappe.desk.doctype.notification_settings.notification_settings.get_permission_query_conditions",
    "frappe.desk.doctype.notification_settings.notification_settings.has_permission",
    "frappe.email.doctype.document_follow.document_follow.get_permission_query_conditions",
    "frappe.email.doctype.document_follow.document_follow.has_permission",
    "frappe.desk.doctype.tag_link.tag_link.get_permission_query_conditions",
    "frappe.desk.doctype.kanban_board.kanban_board.get_permission_query_conditions",
    "frappe.desk.doctype.kanban_board.kanban_board.has_permission",
    "frappe.core.doctype.comment.comment.get_permission_query_conditions",
    "frappe.core.doctype.comment.comment.has_permission",
    "frappe.core.doctype.file.file.has_permission",
    // Batch 5d: frappe:frappe/core/doctype/prepared_report/prepared_report.py:362-396.
    "frappe.core.doctype.prepared_report.prepared_report.get_permission_query_condition",
    "frappe.core.doctype.prepared_report.prepared_report.has_permission",
    "frappe.contacts.address_and_contact.has_permission",
];

/// `has_permission` doctypes of `frappe:frappe/hooks.py:174-204`.
const FRAPPE_HAS_PERMISSION: &[(&str, &str)] = &[
    ("Event", "frappe.desk.doctype.event.event.has_permission"),
    ("ToDo", "frappe.desk.doctype.todo.todo.has_permission"),
    ("Note", "frappe.desk.doctype.note.note.has_permission"),
    ("User", "frappe.core.doctype.user.user.has_permission"),
    (
        "Dashboard Chart",
        "frappe.desk.doctype.dashboard_chart.dashboard_chart.has_permission",
    ),
    (
        "Number Card",
        "frappe.desk.doctype.number_card.number_card.has_permission",
    ),
    (
        "Kanban Board",
        "frappe.desk.doctype.kanban_board.kanban_board.has_permission",
    ),
    (
        "Contact",
        "frappe.contacts.address_and_contact.has_permission",
    ),
    (
        "Address",
        "frappe.contacts.address_and_contact.has_permission",
    ),
    (
        "Comment",
        "frappe.core.doctype.comment.comment.has_permission",
    ),
    (
        "Communication",
        "frappe.core.doctype.communication.communication.has_permission",
    ),
    (
        "Workflow Action",
        "frappe.workflow.doctype.workflow_action.workflow_action.has_permission",
    ),
    ("File", "frappe.core.doctype.file.file.has_permission"),
    (
        "Prepared Report",
        "frappe.core.doctype.prepared_report.prepared_report.has_permission",
    ),
    (
        "Notification Settings",
        "frappe.desk.doctype.notification_settings.notification_settings.has_permission",
    ),
    (
        "Dashboard Settings",
        "frappe.desk.doctype.dashboard_settings.dashboard_settings.has_permission",
    ),
    (
        "Notification Log",
        "frappe.desk.doctype.notification_log.notification_log.has_permission",
    ),
    (
        "User Invitation",
        "frappe.core.doctype.user_invitation.user_invitation.has_permission",
    ),
    (
        "Attachment Queue",
        "frappe.core.doctype.attachment_queue.attachment_queue.has_permission",
    ),
    (
        "Document Follow",
        "frappe.email.doctype.document_follow.document_follow.has_permission",
    ),
    (
        "Custom Sidebar",
        "frappe.desk.doctype.custom_sidebar.custom_sidebar.has_permission",
    ),
    ("Dock", "frappe.desk.doctype.dock.dock.has_permission"),
    (
        "Workspace",
        "frappe.desk.doctype.workspace.workspace.has_permission",
    ),
    (
        "Flow Session",
        "frappe.flow.permissions.has_session_permission",
    ),
    ("Flow Run", "frappe.flow.permissions.has_session_permission"),
    (
        "Flow Agent Memory",
        "frappe.flow.permissions.has_memory_permission",
    ),
    ("Flow Agent", "frappe.flow.permissions.has_role_permission"),
    ("Flow Model", "frappe.flow.permissions.has_role_permission"),
    ("Flow Skill", "frappe.flow.permissions.has_skill_permission"),
];

/// `frappe:frappe/hooks.py:500-536`.
pub const IGNORE_LINKS_ON_DELETE: &[&str] = &[
    "Attachment Queue",
    "Communication",
    "ToDo",
    "DocShare",
    "Email Unsubscribe",
    "Activity Log",
    "File",
    "Version",
    "Document Follow",
    "Comment",
    "View Log",
    "Tag Link",
    "Notification Log",
    "Email Queue",
    "Document Share Key",
    "Integration Request",
    "Unhandled Email",
    "Webhook Request Log",
    "Workspace",
    "Route History",
    "Access Log",
    "Permission Log",
    "Desktop Icon",
    "Sidebar",
    "Custom Sidebar",
    "Dock",
    "Flow Knowledge Chunk",
    "Flow Run",
    "Flow Session",
];

/// `frappe:frappe/hooks.py:461-476`: the DocTypes of the domain "Default", none with an `index`.
pub const FRAPPE_GLOBAL_SEARCH_DOCTYPES: &[&str] = &[
    "Contact",
    "Address",
    "ToDo",
    "Note",
    "Event",
    "Dashboard",
    "Country",
    "Currency",
    "Letter Head",
    "Workflow",
    "Web Page",
    "Web Form",
];

/// Frappe's own hook members, in `inspect.getmembers` (alphabetical) order, for the hooks M5
/// reads. `version` is `frappe.__version__` (`frappe:frappe/hooks.py:1,3`).
pub fn frappe_hooks(version: &str) -> Vec<(String, HookValue)> {
    let mut events: Vec<(&str, HookValue)> = vec![(
        "*",
        dict(
            FRAPPE_STAR_EVENTS
                .iter()
                .map(|(event, handlers)| {
                    let value =
                        if handlers.len() == 1 && !matches!(*event, "on_change" | "after_delete") {
                            H::str(handlers[0])
                        } else {
                            list(handlers)
                        };
                    (*event, value)
                })
                .collect(),
        ),
    )];
    for (doctype, handlers) in FRAPPE_DOCTYPE_EVENTS {
        events.push((
            doctype,
            dict(handlers.iter().map(|(e, h)| (*e, H::str(h))).collect()),
        ));
    }
    let mut out: Vec<(String, HookValue)> = vec![
        (
            "app_description".into(),
            H::str("Full stack web framework with Python, Javascript, MariaDB, Redis, Node"),
        ),
        ("app_email".into(), H::str("developers@frappe.io")),
        ("app_home".into(), H::str("/desk/build")),
        ("app_license".into(), H::str("MIT")),
        (
            "app_logo_url".into(),
            H::str("/assets/frappe/images/frappe-framework-logo.svg"),
        ),
        ("app_name".into(), H::str("frappe")),
        ("app_publisher".into(), H::str("Frappe Technologies")),
        ("app_title".into(), H::str("Frappe Framework")),
        ("app_version".into(), H::str(version)),
        ("develop_version".into(), H::str("15.x.x-develop")),
        ("doc_events".into(), dict(events)),
        (
            "doctype_js".into(),
            dict(
                ["Web Page", "Website Settings"]
                    .map(|d| (d, H::str("public/js/frappe/utils/web_template.js")))
                    .to_vec(),
            ),
        ),
        (
            "has_permission".into(),
            dict(
                FRAPPE_HAS_PERMISSION
                    .iter()
                    .map(|(d, h)| (*d, H::str(h)))
                    .collect(),
            ),
        ),
        (
            "permission_query_conditions".into(),
            dict(
                FRAPPE_PERMISSION_QUERY_CONDITIONS
                    .iter()
                    .map(|(d, h)| (*d, H::str(h)))
                    .collect(),
            ),
        ),
        (
            "ignore_links_on_delete".into(),
            list(IGNORE_LINKS_ON_DELETE),
        ),
        // frappe:frappe/hooks.py:461-476, read by rust:setup_wizard (BOT-03 batch 5e).
        (
            "global_search_doctypes".into(),
            dict(vec![(
                "Default",
                H::List(
                    FRAPPE_GLOBAL_SEARCH_DOCTYPES
                        .iter()
                        .map(|d| dict(vec![("doctype", H::str(d))]))
                        .collect(),
                ),
            )]),
        ),
        // frappe:frappe/hooks.py:208-215: what Frappe gives to every template (rust:templates, BOT-03
        // batch 1c).
        (
            "jinja".into(),
            dict(vec![
                ("methods", H::str("frappe.utils.jinja_globals")),
                (
                    "filters",
                    list(&[
                        "frappe.utils.data.global_date_format",
                        "frappe.utils.markdown",
                        "frappe.website.utils.abs_url",
                    ]),
                ),
            ]),
        ),
        // frappe:frappe/hooks.py:206, read by `frappe.has_website_permission` (rust:doc_print, batch 1c).
        (
            "has_website_permission".into(),
            dict(vec![(
                "Address",
                H::str("frappe.contacts.doctype.address.address.has_website_permission"),
            )]),
        ),
        // frappe:frappe/hooks.py:129-131, read by frappe.utils.pdf (rust:pdf, batch 1c).
        (
            "pdf_header_html".into(),
            H::str("frappe.utils.pdf.pdf_header_html"),
        ),
        (
            "pdf_body_html".into(),
            H::str("frappe.utils.pdf.pdf_body_html"),
        ),
        (
            "pdf_footer_html".into(),
            H::str("frappe.utils.pdf.pdf_footer_html"),
        ),
        // frappe:frappe/hooks.py:98, read by frappe.utils.file_manager (rust:files, batch 1c).
        ("write_file_keys".into(), list(&["file_url", "file_name"])),
        // frappe:frappe/hooks.py:100, read by rust:notifications.
        (
            "notification_config".into(),
            H::str("frappe.core.notifications.get_notification_config"),
        ),
        // frappe:frappe/hooks.py:104, 109, read by rust:desk_assign (BOT-03 batch 5b).
        ("notification_self_notify_types".into(), list(&["Alert"])),
        ("notification_skip_email_types".into(), list(&["Alert"])),
        (
            "override_whitelisted_methods".into(),
            dict(
                FRAPPE_OVERRIDE_WHITELISTED_METHODS
                    .iter()
                    .map(|(m, o)| (*m, H::str(o)))
                    .collect(),
            ),
        ),
        // Request and job hooks (frappe:frappe/hooks.py:538-568). `frappe-py` runs each as the
        // check that stock's does nothing (`frappe_core::serve::BUILT_IN_HOOKS`).
        (
            "before_request".into(),
            list(&[
                "frappe.recorder.record",
                "frappe.monitor.start",
                "frappe.rate_limiter.apply",
                "frappe.integrations.oauth2.set_cors_for_privileged_requests",
            ]),
        ),
        (
            "after_request".into(),
            list(&["frappe.monitor.stop", "frappe.flow.launcher.add_to_page"]),
        ),
        (
            "before_job".into(),
            list(&["frappe.recorder.record", "frappe.monitor.start"]),
        ),
        // frappe:frappe/hooks.py:219, read by search_widget (rust:desk, BOT-03 batch 5a).
        (
            "standard_queries".into(),
            dict(vec![(
                "User",
                H::str("frappe.core.doctype.user.user.user_query"),
            )]),
        ),
        // frappe:frappe/hooks.py:126, read by LoginManager.logout (rust:serve, BOT-03 batch 6b1).
        (
            "on_logout".into(),
            H::str("frappe.core.doctype.session_default_settings.session_default_settings.clear_session_defaults"),
        ),
        // Kept by frappe.clear_cache (frappe:frappe/hooks.py:621-632, decision 0005).
        ("persistent_cache_keys".into(), list(PERSISTENT_CACHE_KEYS)),
        (
            "after_job".into(),
            list(&[
                "frappe.recorder.dump",
                "frappe.monitor.stop",
                "frappe.utils.file_lock.release_document_locks",
            ]),
        ),
    ];
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

/// `persistent_cache_keys` (frappe:frappe/hooks.py:622-632).
pub const PERSISTENT_CACHE_KEYS: &[&str] = &[
    "changelog-*",
    "insert_queue_for_*",
    "recorder-*",
    "global_search_queue",
    "monitor-transactions",
    "rate-limit-counter-*",
    "rl:*",
    "concurrency:*",
    "pulse-client:*",
];

/// Whether a handler path is one of Frappe's own (rebuilt as Rust checks, never imported).
pub fn is_frappe_handler(path: &str) -> bool {
    path.starts_with("frappe.")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(name: &str, members: Vec<(&str, HookValue)>) -> (String, Vec<(String, HookValue)>) {
        (
            name.into(),
            members.into_iter().map(|(k, v)| (k.into(), v)).collect(),
        )
    }

    #[test]
    fn arc01_request_and_job_hooks_are_stocks_built_ins_first() {
        let hooks = frappe_hooks("16.66.0");
        let get = |n: &str| hooks.iter().find(|(k, _)| k == n).unwrap().1.strings();
        assert_eq!(get("before_request")[0], "frappe.recorder.record");
        assert_eq!(get("after_job").len(), 3);
        for name in ["before_request", "after_request", "before_job", "after_job"] {
            assert!(!NOT_BUILT.contains(&name));
            for handler in get(name) {
                assert!(
                    crate::serve::BUILT_IN_HOOKS.contains(&handler.as_str())
                        || crate::serve::BUILT_IN_NOOP_WHEN.contains(&handler.as_str()),
                    "{handler} has no check"
                );
            }
        }
    }

    #[test]
    fn bot03_4b_override_whitelisted_methods_are_frappes_and_merge_last_wins() {
        let frappe = ("frappe".to_string(), frappe_hooks("16.66.0"));
        let qa = app(
            "qa_m5",
            vec![(
                "override_whitelisted_methods",
                dict(vec![(
                    "frappe.core.doctype.file.file.get_max_file_size",
                    H::str("qa_m5.mapping.size"),
                )]),
            )],
        );
        assert!(!NOT_BUILT.contains(&"override_whitelisted_methods"));
        assert_eq!(FRAPPE_OVERRIDE_WHITELISTED_METHODS.len(), 17);
        let merged = merge(&[frappe.clone(), qa]).unwrap();
        let hook = &merged
            .iter()
            .find(|(k, _)| k.as_str() == Some("override_whitelisted_methods"))
            .unwrap()
            .1;
        // Each app's value is appended (frappe:frappe/__init__.py:1601-1604 takes the last).
        assert_eq!(
            hook.get("frappe.core.doctype.file.file.get_max_file_size")
                .unwrap()
                .strings(),
            vec![
                "frappe.core.api.file.get_max_file_size",
                "qa_m5.mapping.size"
            ]
        );
        assert_eq!(
            hook.get("frappe.www.login.login_via_google")
                .unwrap()
                .strings(),
            vec!["frappe.integrations.oauth2_logins.login_via_google"]
        );
    }

    #[test]
    fn bot03_5e_global_search_doctypes_are_frappes_and_each_apps_follow() {
        assert!(!NOT_BUILT.contains(&"global_search_doctypes"));
        let of = |names: &[&str]| {
            dict(vec![(
                "Default",
                H::List(
                    names
                        .iter()
                        .map(|d| dict(vec![("doctype", H::str(d))]))
                        .collect(),
                ),
            )])
        };
        let frappe = ("frappe".to_string(), frappe_hooks("16.66.0"));
        let qa = app(
            "qa_m5",
            vec![("global_search_doctypes", of(&["M5 Search Doc"]))],
        );
        let find = |merged: &[(HookValue, HookValue)]| {
            merged
                .iter()
                .find(|(k, _)| k.as_str() == Some("global_search_doctypes"))
                .unwrap()
                .1
                .get("Default")
                .unwrap()
                .clone()
        };
        let H::List(own) = find(&merge(std::slice::from_ref(&frappe)).unwrap()) else {
            panic!("a list");
        };
        assert_eq!(own.len(), 12);
        assert_eq!(own[0].get("doctype"), Some(&H::str("Contact")));
        assert_eq!(own[11].get("doctype"), Some(&H::str("Web Form")));
        let H::List(both) = find(&merge(&[frappe, qa]).unwrap()) else {
            panic!("a list");
        };
        assert_eq!(both.len(), 13);
        assert_eq!(both[12].get("doctype"), Some(&H::str("M5 Search Doc")));
    }

    #[test]
    fn bot03_5a_standard_queries_are_frappes() {
        // frappe:frappe/hooks.py:219: search_widget reads it for a DocType without a query.
        assert!(!NOT_BUILT.contains(&"standard_queries"));
        let merged = merge(&[("frappe".to_string(), frappe_hooks("16.66.0"))]).unwrap();
        let hook = &merged
            .iter()
            .find(|(k, _)| k.as_str() == Some("standard_queries"))
            .unwrap()
            .1;
        assert_eq!(
            hook.get("User").unwrap().strings(),
            vec!["frappe.core.doctype.user.user.user_query"]
        );
    }

    #[test]
    fn bot03_5a_built_permission_handlers_are_frappes() {
        // Every handler RFrappe runs as Rust is one Frappe's hooks name (frappe:frappe/hooks.py:
        // 140-204), for the DocType stock registers it under; get_notifications counts
        // Communication, Event and Workflow Action through them.
        for method in BUILT_PERMISSION_HANDLERS {
            let pqc = FRAPPE_PERMISSION_QUERY_CONDITIONS
                .iter()
                .any(|(_, m)| m == method);
            let hp = FRAPPE_HAS_PERMISSION.iter().any(|(_, m)| m == method);
            assert!(pqc || hp, "{method} is not a Frappe permission hook");
        }
        for (doctype, method) in [
            ("Event", "frappe.desk.doctype.event.event.get_permission_query_conditions"),
            ("Communication", "frappe.core.doctype.communication.communication.get_permission_query_conditions_for_communication"),
            ("Workflow Action", "frappe.workflow.doctype.workflow_action.workflow_action.get_permission_query_conditions"),
        ] {
            assert!(FRAPPE_PERMISSION_QUERY_CONDITIONS.contains(&(doctype, method)));
            assert!(BUILT_PERMISSION_HANDLERS.contains(&method));
        }
        assert!(FRAPPE_HAS_PERMISSION
            .contains(&("Event", "frappe.desk.doctype.event.event.has_permission")));
        assert!(
            BUILT_PERMISSION_HANDLERS.contains(&"frappe.desk.doctype.event.event.has_permission")
        );
    }

    #[test]
    fn bot03_5b_notification_type_hooks_and_handlers_are_frappes() {
        // frappe:frappe/hooks.py:104 and 109: Alert is self-notified and never emailed.
        let hooks = frappe_hooks("16.66.0");
        for name in [
            "notification_self_notify_types",
            "notification_skip_email_types",
        ] {
            assert!(!NOT_BUILT.contains(&name));
            let v = &hooks.iter().find(|(k, _)| k == name).unwrap().1;
            assert_eq!(v.strings(), vec!["Alert"], "{name}");
        }
        // The 5b handlers built as Rust (frappe:frappe/hooks.py:140-204).
        for (doctype, method, pqc) in [
            ("Notification Log", "frappe.desk.doctype.notification_log.notification_log.get_permission_query_conditions", true),
            ("Notification Log", "frappe.desk.doctype.notification_log.notification_log.has_permission", false),
            ("Notification Settings", "frappe.desk.doctype.notification_settings.notification_settings.get_permission_query_conditions", true),
            ("Notification Settings", "frappe.desk.doctype.notification_settings.notification_settings.has_permission", false),
            ("Tag Link", "frappe.desk.doctype.tag_link.tag_link.get_permission_query_conditions", true),
        ] {
            let table = if pqc { FRAPPE_PERMISSION_QUERY_CONDITIONS } else { FRAPPE_HAS_PERMISSION };
            assert!(table.contains(&(doctype, method)), "{doctype} {method}");
            assert!(BUILT_PERMISSION_HANDLERS.contains(&method), "{method}");
        }
    }

    #[test]
    fn arc06_persistent_cache_keys_are_stocks_and_built() {
        let hooks = frappe_hooks("16.66.0");
        let got = hooks
            .iter()
            .find(|(k, _)| k == "persistent_cache_keys")
            .unwrap()
            .1
            .strings();
        assert_eq!(got, PERSISTENT_CACHE_KEYS);
        assert!(!NOT_BUILT.contains(&"persistent_cache_keys"));
    }

    #[test]
    fn doc_hooks_merge_in_app_order_and_listify() {
        let qa = app(
            "qa_m5",
            vec![
                (
                    "doc_events",
                    dict(vec![(
                        "*",
                        dict(vec![("on_update", H::str("qa_m5.trace.any_event"))]),
                    )]),
                ),
                ("ignore_links_on_delete", H::str("M5 Note")),
            ],
        );
        let merged = merge(&[("frappe".into(), frappe_hooks("16.66.0")), qa]).unwrap();
        let docs = doc_hooks(&merged);
        let handlers = doc_event_handlers(&docs, "M5 Order", "on_update");
        assert_eq!(handlers.len(), 10);
        assert_eq!(
            handlers[0],
            "frappe.desk.notifications.clear_doctype_notifications"
        );
        assert_eq!(handlers[9], "qa_m5.trace.any_event");
        assert_eq!(
            doc_event_handlers(&docs, "M5 Order", "after_insert"),
            ["frappe.flow.triggers.dispatch"]
        );
        let ignored = merged
            .iter()
            .find(|(k, _)| k.as_str() == Some("ignore_links_on_delete"))
            .unwrap();
        assert_eq!(
            ignored.1.strings().last().map(String::as_str),
            Some("M5 Note")
        );
    }

    #[test]
    fn doc_hooks_doctype_handlers_come_before_star() {
        let qa = app(
            "qa_m5",
            vec![(
                "doc_events",
                dict(vec![
                    ("*", dict(vec![("validate", H::str("b"))])),
                    ("M5 Order", dict(vec![("validate", H::str("a"))])),
                ]),
            )],
        );
        let docs = doc_hooks(&merge(&[qa]).unwrap());
        assert_eq!(
            doc_event_handlers(&docs, "M5 Order", "validate"),
            ["a", "b"]
        );
    }

    #[test]
    fn doc_hooks_tuple_keys_expand_and_type_clash_is_refused() {
        let a = app("a", vec![("doc_events", dict(vec![]))]);
        let tuple_events = vec![(
            H::Tuple(vec![H::str("X"), H::str("Y")]),
            dict(vec![("on_update", H::str("h"))]),
        )];
        let b = (
            "b".to_string(),
            vec![("doc_events".to_string(), H::Dict(tuple_events))],
        );
        let docs = doc_hooks(&merge(&[a, b]).unwrap());
        assert_eq!(doc_event_handlers(&docs, "Y", "on_update"), ["h"]);
        let clash = merge(&[
            app("a", vec![("x", H::str("1"))]),
            app("b", vec![("x", dict(vec![]))]),
        ]);
        assert_eq!(
            clash,
            Err(TypeClash {
                hook: "x".into(),
                app: "b".into()
            })
        );
    }
}
