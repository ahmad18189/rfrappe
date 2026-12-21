//! The constants of `frappe.model` (`frappe:frappe/model/__init__.py:8-160`), in stock's order.
//! `frappe.model` exposes them to apps as tuples (sets where stock has a set), built from these.

pub use crate::meta::{DATA_FIELDTYPES, NO_VALUE_FIELDS, OPTIONAL_FIELDS, TABLE_FIELDTYPES};
pub use crate::predicates::LOG_TYPES;

/// `float_like_fields` (`:45`), a set in stock.
pub const FLOAT_LIKE_FIELDS: &[&str] = crate::meta::FLOAT_LIKE;
/// `datetime_fields` (`:46`), a set in stock.
pub const DATETIME_FIELDS: &[&str] = crate::meta::DATETIME_FIELDS;
/// `attachment_fieldtypes` (`:48-51`).
pub const ATTACHMENT_FIELDTYPES: &[&str] = &["Attach", "Attach Image"];
/// `display_fieldtypes` (`:69-80`).
pub const DISPLAY_FIELDTYPES: &[&str] = &[
    "Section Break",
    "Column Break",
    "Tab Break",
    "Attachment Gallery",
    "HTML",
    "Button",
    "Image",
    "Fold",
    "Heading",
    "Vue Component",
];
/// `numeric_fieldtypes` (`:82`).
pub const NUMERIC_FIELDTYPES: &[&str] =
    &["Currency", "Int", "Long Int", "Float", "Percent", "Check"];
/// `data_field_options` (`:84`).
pub const DATA_FIELD_OPTIONS: &[&str] = &["Email", "Name", "Phone", "URL", "Barcode", "IBAN"];
/// `default_fields` (`:86-95`).
pub const DEFAULT_FIELDS: &[&str] = &[
    "doctype",
    "name",
    "owner",
    "creation",
    "modified",
    "modified_by",
    "docstatus",
    "idx",
];
/// `child_table_fields` (`:98`).
pub const CHILD_TABLE_FIELDS: &[&str] = crate::meta::CHILD_TABLE_FIELDS;
/// `core_doctypes_list` (`:105-124`).
pub const CORE_DOCTYPES_LIST: &[&str] = &[
    "DefaultValue",
    "DocType",
    "DocField",
    "DocPerm",
    "DocType Action",
    "DocType Link",
    "User",
    "Role",
    "Has Role",
    "Page",
    "Module Def",
    "Print Format",
    "Report",
    "Customize Form",
    "Customize Form Field",
    "Property Setter",
    "Custom Field",
    "Client Script",
];
/// `std_fields` (`:144-160`): (fieldname, fieldtype, label, options).
pub const STD_FIELDS: &[(&str, &str, &str, Option<&str>)] = &[
    ("name", "Link", "ID", None),
    ("owner", "Link", "Created By", Some("User")),
    ("idx", "Int", "Index", None),
    ("creation", "Datetime", "Created On", None),
    ("modified", "Datetime", "Last Updated On", None),
    ("modified_by", "Link", "Last Updated By", Some("User")),
    ("_user_tags", "Data", "Tags", None),
    ("_liked_by", "Data", "Liked By", None),
    ("_assign", "Text", "Assigned To", None),
    ("docstatus", "Int", "Document Status", None),
];

/// Every constant by its stock name, with whether stock makes it a set (else a tuple).
pub const CONSTANTS: &[(&str, &[&str], bool)] = &[
    ("data_fieldtypes", DATA_FIELDTYPES, false),
    ("float_like_fields", FLOAT_LIKE_FIELDS, true),
    ("datetime_fields", DATETIME_FIELDS, true),
    ("attachment_fieldtypes", ATTACHMENT_FIELDTYPES, false),
    ("no_value_fields", NO_VALUE_FIELDS, false),
    ("display_fieldtypes", DISPLAY_FIELDTYPES, false),
    ("numeric_fieldtypes", NUMERIC_FIELDTYPES, false),
    ("data_field_options", DATA_FIELD_OPTIONS, false),
    ("default_fields", DEFAULT_FIELDS, false),
    ("child_table_fields", CHILD_TABLE_FIELDS, false),
    ("optional_fields", OPTIONAL_FIELDS, false),
    ("table_fields", TABLE_FIELDTYPES, false),
    ("core_doctypes_list", CORE_DOCTYPES_LIST, false),
    ("log_types", LOG_TYPES, false),
];

/// `_dynamic_link_map_key(doctype, fieldname)` (frappe:frappe/model/dynamic_links.py:64-65): the
/// shared key of the DocTypes a Dynamic Link field's rows link to (decision 0005, batch 4a).
pub fn dynamic_link_map_key(doctype: &str, fieldname: &str) -> String {
    format!("dynamic_link_map::{doctype}::{fieldname}")
}

/// The shared hash of each DocType's active Workflow name, "" for none
/// (frappe:frappe/model/workflow.py:35-41; decision 0005, batch 4b).
pub const WORKFLOW_HASH: &str = "workflow";

/// The shared hash of cached user settings (frappe:frappe/model/utils/user_settings.py:13-43;
/// decision 0005, batch 4b).
pub const USER_SETTINGS_HASH: &str = "_user_settings";

/// The field of a user's settings for a DocType in [`USER_SETTINGS_HASH`]: `{doctype}::{user}`
/// (user_settings.py:14, 43).
pub fn user_settings_field(doctype: &str, user: &str) -> String {
    format!("{doctype}::{user}")
}

/// The shared client-cache key of a DocType's enabled Notifications,
/// `notifications::{doctype}` (frappe:frappe/model/document.py:1620-1622; decision 0005, batch 4b).
pub fn notifications_key(doctype: &str) -> String {
    format!("notifications::{doctype}")
}

/// The docstatus a workflow state must carry for a document action, as a `Workflow Document
/// State.doc_status` string (`action_map`, frappe:frappe/model/workflow.py:455-456). None is
/// stock's KeyError.
pub fn workflow_action_docstatus(action: &str) -> Option<&'static str> {
    match action {
        "update_after_submit" | "submit" => Some("1"),
        "cancel" => Some("2"),
        _ => None,
    }
}

/// The split `_get_amended_name` makes of an amended document's `amended_from` when that
/// document was itself an amendment (frappe:frappe/model/naming.py:568-571): everything before
/// the last "-" is the prefix, the last part is the counter (stock passes it to `cint`).
pub fn amended_name_parts(amended_from: &str) -> (&str, &str) {
    match amended_from.rfind('-') {
        Some(i) => (&amended_from[..i], &amended_from[i + 1..]),
        None => ("", amended_from),
    }
}

/// `bulk_rename`'s row limit outside the console (frappe:frappe/model/rename_doc.py:700-703).
pub const BULK_RENAME_MAX_ROWS: usize = 500;

/// `IMPORTABLE_DOCTYPES` (frappe:frappe/model/sync.py:18-46), in stock's order.
pub const IMPORTABLE_DOCTYPES: &[(&str, &str)] = &[
    ("core", "permission_type"),
    ("core", "doctype"),
    ("core", "page"),
    ("core", "report"),
    ("desk", "dashboard_chart_source"),
    ("printing", "print_format"),
    ("website", "web_page"),
    ("website", "website_theme"),
    ("website", "web_form"),
    ("website", "web_template"),
    ("email", "notification"),
    ("printing", "print_style"),
    ("desk", "workspace"),
    ("desk", "workspace_sidebar"),
    ("desk", "sidebar_item_type"),
    ("desk", "sidebar"),
    ("desk", "onboarding_step"),
    ("desk", "module_onboarding"),
    ("desk", "form_tour"),
    ("custom", "client_script"),
    ("core", "server_script"),
    ("custom", "custom_field"),
    ("custom", "property_setter"),
];

/// `APP_ROOTED_DOCTYPES` (frappe:frappe/model/sync.py:62).
pub const APP_ROOTED_DOCTYPES: &[(&str, &str)] = &[("desk", "dock"), ("desk", "sidebar")];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bot03_4b_shared_keys_are_stocks() {
        assert_eq!(WORKFLOW_HASH, "workflow");
        assert_eq!(USER_SETTINGS_HASH, "_user_settings");
        assert_eq!(
            user_settings_field("M5 Order", "Administrator"),
            "M5 Order::Administrator"
        );
        assert_eq!(
            notifications_key("M5 Map Target"),
            "notifications::M5 Map Target"
        );
    }

    #[test]
    fn bot03_4b_workflow_action_map_is_stocks() {
        assert_eq!(workflow_action_docstatus("submit"), Some("1"));
        assert_eq!(workflow_action_docstatus("update_after_submit"), Some("1"));
        assert_eq!(workflow_action_docstatus("cancel"), Some("2"));
        assert_eq!(workflow_action_docstatus("save"), None);
        assert_eq!(BULK_RENAME_MAX_ROWS, 500);
    }

    #[test]
    fn bot03_4b_amended_name_parts_split_on_last_dash() {
        // "-".join(parts[:-1]) and parts[-1] of amended_from.split("-") (naming.py:568-571).
        assert_eq!(amended_name_parts("SO-0001-2"), ("SO-0001", "2"));
        assert_eq!(amended_name_parts("a-b-c-1"), ("a-b-c", "1"));
        assert_eq!(amended_name_parts("plain"), ("", "plain"));
        assert_eq!(amended_name_parts("x-"), ("x", ""));
    }

    #[test]
    fn bot03_4b_importable_doctypes_match_stock_order() {
        assert_eq!(IMPORTABLE_DOCTYPES.len(), 23);
        assert_eq!(IMPORTABLE_DOCTYPES[0], ("core", "permission_type"));
        assert_eq!(IMPORTABLE_DOCTYPES[1], ("core", "doctype"));
        assert_eq!(IMPORTABLE_DOCTYPES[22], ("custom", "property_setter"));
        // A module's sidebar item types import before its sidebars (sync.py:36-37).
        let pos = |d: &str| IMPORTABLE_DOCTYPES.iter().position(|(_, x)| *x == d);
        assert!(pos("sidebar_item_type") < pos("sidebar"));
        assert_eq!(APP_ROOTED_DOCTYPES, [("desk", "dock"), ("desk", "sidebar")]);
    }

    #[test]
    fn bot03_model_constants_match_stock_lengths_and_order() {
        assert_eq!(DATA_FIELDTYPES.len(), 34);
        assert_eq!(NO_VALUE_FIELDS.len(), 12);
        assert_eq!(DISPLAY_FIELDTYPES.len(), 10);
        assert_eq!(CORE_DOCTYPES_LIST.len(), 18);
        assert_eq!(LOG_TYPES.len(), 14);
        assert_eq!(&DEFAULT_FIELDS[1..], crate::meta::DEFAULT_FIELDS);
        assert_eq!(CHILD_TABLE_FIELDS, ["parent", "parentfield", "parenttype"]);
        assert_eq!(TABLE_FIELDTYPES, ["Table", "Table MultiSelect"]);
        // display_fieldtypes is no_value_fields without the two table types.
        let display: Vec<_> = NO_VALUE_FIELDS
            .iter()
            .filter(|f| !TABLE_FIELDTYPES.contains(f))
            .copied()
            .collect();
        assert_eq!(display, DISPLAY_FIELDTYPES);
        assert_eq!(CONSTANTS.len(), 14);
    }

    #[test]
    fn bot03_dynamic_link_map_key_is_stocks() {
        assert_eq!(
            dynamic_link_map_key("M5 Series Doc", "ref_type"),
            "dynamic_link_map::M5 Series Doc::ref_type"
        );
    }
}
