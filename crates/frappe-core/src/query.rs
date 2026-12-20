//! Pure parts of the query engine (frappe:frappe/database/query.py, decision 0006): the name and
//! type rules it applies before it builds PyPika objects in `frappe-py`.

/// `DEFAULT_FIELDS` and `CHILD_TABLE_FIELDS` (frappe:frappe/model/__init__.py:86-98).
const DEFAULT_FIELDS: &[&str] = &[
    "doctype",
    "name",
    "owner",
    "creation",
    "modified",
    "modified_by",
    "docstatus",
    "idx",
];
const CHILD_TABLE_FIELDS: &[&str] = &["parent", "parentfield", "parenttype"];

/// `get_doctype_name` (frappe:frappe/database/utils.py:107-111).
pub fn get_doctype_name(table_name: &str) -> String {
    let mut t = table_name.to_string();
    if t.starts_with("tab") || t.starts_with("`tab") || t.starts_with("\"tab") {
        t = t.replacen("tab", "", 1);
    }
    t.replace(['`', '"'], "")
}

/// The fieldtype `get_default_df` gives a standard field (frappe:frappe/model/meta.py:970-981).
pub fn default_df_type(fieldname: &str) -> Option<&'static str> {
    if !(DEFAULT_FIELDS.contains(&fieldname) || CHILD_TABLE_FIELDS.contains(&fieldname)) {
        return None;
    }
    Some(match fieldname {
        "creation" | "modified" => "Datetime",
        "idx" | "docstatus" => "Int",
        "owner" | "modified_by" => "Link",
        _ => "Data",
    })
}

/// `str.isdigit()` over ASCII digits.
pub fn isdigit(text: &str) -> bool {
    !text.is_empty() && text.chars().all(|c| c.is_ascii_digit())
}

/// `str.isalnum()`.
pub fn isalnum(text: &str) -> bool {
    !text.is_empty() && text.chars().all(char::is_alphanumeric)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bot03_get_doctype_name_matches_stock() {
        assert_eq!(get_doctype_name("`tabSales Invoice`"), "Sales Invoice");
        assert_eq!(get_doctype_name("tabUser"), "User");
        assert_eq!(get_doctype_name("\"tabUser\""), "User");
        assert_eq!(get_doctype_name("__Auth"), "__Auth");
    }

    #[test]
    fn bot03_default_df_type_matches_get_default_df() {
        assert_eq!(default_df_type("creation"), Some("Datetime"));
        assert_eq!(default_df_type("idx"), Some("Int"));
        assert_eq!(default_df_type("owner"), Some("Link"));
        assert_eq!(default_df_type("parent"), Some("Data"));
        assert_eq!(default_df_type("title"), None);
    }

    #[test]
    fn bot03_isdigit_and_isalnum_as_python() {
        assert!(isdigit("12"));
        assert!(!isdigit(""));
        assert!(!isdigit("1a"));
        assert!(isalnum("abc1"));
        assert!(!isalnum(""));
        assert!(!isalnum("a-b"));
    }
}
