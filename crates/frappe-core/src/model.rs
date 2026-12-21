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

#[cfg(test)]
mod tests {
    use super::*;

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
