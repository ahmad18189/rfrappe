//! What Frappe's own controllers and `Document` do to a record on its way into the database during
//! an import, ported one rule at a time. Each function names the stock code it follows.
//!
//! These act on the record as a JSON document, before `records::import_rows` turns it into rows,
//! because that is the shape stock's code sees it in (`self.__dict__`, `docdict`).

use crate::records::Meta;
use serde_json::{Map, Value};
use std::collections::HashMap;

/// A non-empty string value, the way Python tests a field for truth.
fn text(row: &Map<String, Value>, key: &str) -> Option<String> {
    match row.get(key) {
        Some(Value::String(s)) if !s.is_empty() => Some(s.clone()),
        _ => None,
    }
}

fn put(row: &mut Map<String, Value>, key: &str, value: Option<String>) {
    row.insert(key.into(), value.map_or(Value::Null, Value::String));
}

/// `Document._sync_autoname_field` (frappe:frappe/model/document.py:3378-3387), run by
/// `_validate` on every insert, an import included (`:1081`): a DocType named `field:X` keeps
/// `X` equal to the record's name. A shipped file may spell the two differently, as the Page
/// `print` does with `page_name: "Print"`, and the name wins.
pub fn sync_autoname_field(doc: &mut Value, meta: &Meta) -> Result<(), String> {
    let Some((_, fieldname)) = meta.autoname.split_once("field:") else {
        return Ok(());
    };
    let Some(map) = doc.as_object_mut() else {
        return Ok(());
    };
    let Some(name) = text(map, "name") else {
        return Ok(());
    };
    let value = match meta.fields.get(fieldname).map(|f| f.0.as_str()) {
        Some("Data" | "Link" | "Select" | "Small Text" | "Text" | "Read Only") | None => {
            Value::String(name)
        }
        Some(other) => {
            return Err(format!(
                "{}: autoname field {fieldname} is {other}; casting a name to it is not ported \
                 (frappe:frappe/model/document.py:3385)",
                meta.name
            ))
        }
    };
    map.insert(fieldname.into(), value);
    Ok(())
}

/// Sidebar Item's columns (frappe:frappe/desk/doctype/sidebar_item/sidebar_item.py:10-19).
const DESK_LINK_TYPES: [&str; 6] = ["DocType", "Page", "Report", "Workspace", "Dashboard", "URL"];

/// `OLD_VALUES.get(value.strip().lower(), value)` (sidebar_item.py:19,140).
fn old_value(value: &str) -> String {
    let key = value.trim().to_lowercase();
    ["Link", "Section Break", "Spacer"]
        .into_iter()
        .chain(DESK_LINK_TYPES)
        .find(|v| v.to_lowercase() == key)
        .map_or_else(|| value.to_string(), str::to_string)
}

/// `as_item_type_columns` (sidebar_item.py:136-151).
fn as_item_type_columns(
    kind: Option<String>,
    link_type: Option<String>,
) -> (Option<String>, Option<String>) {
    let kind = kind.map(|v| old_value(&v));
    let link_type = link_type.map(|v| old_value(&v));
    match kind.as_deref() {
        Some("Section Break") => return (Some("Section".into()), link_type),
        Some("Spacer") => return (kind, link_type),
        Some(k) if k != "Link" => return (kind, link_type),
        _ => {}
    }
    if link_type.as_deref() == Some("URL") {
        return (Some("URL".into()), None);
    }
    let link_type = link_type.filter(|v| !v.is_empty());
    (link_type.clone(), link_type)
}

/// `set_item_type` (sidebar_item.py:103-120), which `SidebarItem.__setup__` runs on every row
/// built from a dict (`:62-65`).
fn set_item_type(row: &mut Map<String, Value>) {
    if text(row, "item_type").is_some() {
        return;
    }
    let mut legacy = (text(row, "type"), text(row, "link_type"));
    if legacy.0.is_none() && legacy.1.is_none() {
        if text(row, "link_to").is_none() {
            return;
        }
        legacy = (Some("Link".into()), Some("DocType".into()));
    }
    let (item_type, link_doctype) = as_item_type_columns(legacy.0, legacy.1);
    put(row, "item_type", item_type);
    let link_doctype = text(row, "link_doctype").or(link_doctype);
    put(row, "link_doctype", link_doctype);
}

/// `payload_columns` (sidebar_item.py:162-183).
fn payload_columns(row: &Map<String, Value>) -> (Option<String>, Option<String>) {
    let Some(item_type) = text(row, "item_type") else {
        return (text(row, "type"), text(row, "link_type"));
    };
    let link_doctype = text(row, "link_doctype");
    match item_type.as_str() {
        "Section" => (Some("Section Break".into()), link_doctype),
        "Spacer" => (Some("Spacer".into()), link_doctype),
        "URL" => (Some("Link".into()), Some("URL".into())),
        t if DESK_LINK_TYPES.contains(&t) => {
            (Some("Link".into()), link_doctype.or(Some(item_type)))
        }
        _ => (Some(item_type), link_doctype),
    }
}

/// `set_legacy_columns` (sidebar_item.py:123-133).
fn set_legacy_columns(row: &mut Map<String, Value>) {
    let (mut kind, mut link_type) = payload_columns(row);
    if !matches!(kind.as_deref(), Some("Link" | "Section Break" | "Spacer")) {
        (kind, link_type) = (Some("Link".into()), None);
    }
    put(row, "type", kind);
    put(row, "link_type", link_type);
}

/// A Sidebar on its way in, as `import_doc` and `insert` treat it:
///
/// 1. `Sidebar.prepare_for_import` drops the `key` of an item written in the old shape
///    (frappe:frappe/desk/doctype/sidebar/sidebar.py:200-209).
/// 2. `SidebarItem.__setup__` converts each item to its item type (sidebar_item.py:62-65).
/// 3. `Sidebar.before_naming` titles an untitled sidebar after its module (sidebar.py:211-213,
///    240-251).
/// 4. `Sidebar._validate_links` runs `set_item_columns` with no previous rows, since an insert has
///    none (sidebar.py:215-220, sidebar_item.py:68-90): a missing `link_doctype` comes from the
///    item type's `target_doctype`, then the old columns are filled from the new.
///
/// `item_types` is `get_item_types()` (frappe:frappe/desk/doctype/sidebar_item_type/
/// sidebar_item_type.py:90-101): every Sidebar Item Type on the site by name, with its
/// `target_doctype`.
pub fn prepare_sidebar(doc: &mut Value, item_types: &HashMap<String, Option<String>>) {
    let Some(map) = doc.as_object_mut() else {
        return;
    };
    if text(map, "title").is_none() {
        let module = text(map, "module");
        put(map, "title", module);
    }
    let Some(Value::Array(items)) = map.get_mut("items") else {
        return;
    };
    for item in items.iter_mut().filter_map(Value::as_object_mut) {
        if text(item, "item_type").is_none()
            && (text(item, "type").is_some() || text(item, "link_type").is_some())
        {
            item.remove("key");
        }
        set_item_type(item);
    }
    for item in items.iter_mut().filter_map(Value::as_object_mut) {
        set_item_type(item);
        if let Some(target) = text(item, "item_type").and_then(|t| item_types.get(&t)) {
            if text(item, "link_doctype").is_none() {
                put(item, "link_doctype", target.clone());
            }
        }
        set_legacy_columns(item);
    }
}

/// `HTML_TAG_PATTERN.search` (frappe:frappe/utils/html_utils.py:13,138-140): `<[a-zA-Z][^>]*>`.
fn has_html_tags(s: &str) -> bool {
    let b = s.as_bytes();
    b.iter().enumerate().any(|(i, &c)| {
        c == b'<' && b.get(i + 1).is_some_and(u8::is_ascii_alphabetic) && b[i + 1..].contains(&b'>')
    })
}

/// The strings `sanitize_html` would have to work on: those with a tag that are not JSON
/// (frappe:frappe/utils/html_utils.py:165-180).
fn strings_with_markup(value: &Value, found: &mut Vec<String>) {
    match value {
        Value::String(s) if has_html_tags(s) && serde_json::from_str::<Value>(s).is_err() => {
            found.push(s.clone())
        }
        Value::Array(items) => items.iter().for_each(|v| strings_with_markup(v, found)),
        Value::Object(map) => map.values().for_each(|v| strings_with_markup(v, found)),
        _ => {}
    }
}

/// `Workspace.before_validate` → `sanitize_content` (frappe:frappe/desk/doctype/workspace/
/// workspace.py:79-83,594-638): the blocks are re-serialized by Python's `json.dumps`, with every
/// `<` and `>` written as its JSON escape.
///
/// The step before that, `sanitize_html` over each string (nh3), is not ported. Strings it would
/// work on are returned so the caller can say so; they are kept as they are, which is what stock's
/// sanitizer gave for every one of them in Frappe's own workspaces (`evidence/m4/STEPS.md`).
pub fn sanitize_workspace(doc: &mut Value) -> Vec<String> {
    let mut markup = Vec::new();
    let Some(Value::String(content)) = doc.get_mut("content") else {
        return markup;
    };
    if content.is_empty() {
        return markup;
    }
    let Ok(blocks) = serde_json::from_str::<Value>(content) else {
        return markup;
    };
    strings_with_markup(&blocks, &mut markup);
    *content = py_dumps(&blocks)
        .replace('<', "\\u003c")
        .replace('>', "\\u003e");
    markup
}

/// Python's `json.dumps(value)` with its defaults: `", "` and `": "` separators, keys in their
/// order, and `ensure_ascii`, so every character outside ASCII is a `\uXXXX` escape.
pub fn py_dumps(value: &Value) -> String {
    let mut out = String::new();
    dump(value, &mut out);
    out
}

fn dump(value: &Value, out: &mut String) {
    match value {
        Value::Null => out.push_str("null"),
        Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Value::Number(n) => match n.as_f64().filter(|_| n.is_f64()) {
            Some(f) => out.push_str(&py_float(f)),
            None => out.push_str(&n.to_string()),
        },
        Value::String(s) => dump_str(s, out),
        Value::Array(items) => {
            out.push('[');
            for (i, v) in items.iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                dump(v, out);
            }
            out.push(']');
        }
        Value::Object(map) => {
            out.push('{');
            for (i, (k, v)) in map.iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                dump_str(k, out);
                out.push_str(": ");
                dump(v, out);
            }
            out.push('}');
        }
    }
}

/// Python's `json.dumps(value, indent=indent, sort_keys=True)`: `","` between items and a new
/// line indented one level deeper for each, `": "` after keys, keys sorted, `ensure_ascii`.
pub fn py_dumps_indented(value: &Value, indent: usize) -> String {
    let mut out = String::new();
    dump_indented(value, indent, 0, &mut out);
    out
}

fn dump_indented(value: &Value, indent: usize, level: usize, out: &mut String) {
    let newline = |out: &mut String, level: usize| {
        out.push('\n');
        out.push_str(&" ".repeat(indent * level));
    };
    match value {
        Value::Array(items) if !items.is_empty() => {
            out.push('[');
            for (i, v) in items.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                newline(out, level + 1);
                dump_indented(v, indent, level + 1, out);
            }
            newline(out, level);
            out.push(']');
        }
        Value::Object(map) if !map.is_empty() => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort();
            out.push('{');
            for (i, k) in keys.into_iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                newline(out, level + 1);
                dump_str(k, out);
                out.push_str(": ");
                dump_indented(&map[k], indent, level + 1, out);
            }
            newline(out, level);
            out.push('}');
        }
        other => dump(other, out),
    }
}

/// `json.encoder.py_encode_basestring_ascii`.
fn dump_str(s: &str, out: &mut String) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            ' '..='~' => out.push(c),
            _ => {
                let mut units = [0u16; 2];
                for unit in c.encode_utf16(&mut units) {
                    out.push_str(&format!("\\u{unit:04x}"));
                }
            }
        }
    }
    out.push('"');
}

/// `float.__repr__`: the shortest digits that read back, fixed notation from 1e-4 up to 1e16,
/// scientific outside it with a signed exponent of at least two digits.
fn py_float(f: f64) -> String {
    let a = f.abs();
    if a == 0.0 || (1e-4..1e16).contains(&a) {
        let s = format!("{f}");
        return if s.contains('.') { s } else { s + ".0" };
    }
    let s = format!("{f:e}");
    let (mantissa, exp) = s.split_once('e').unwrap_or((&s, "0"));
    let (sign, digits) = match exp.strip_prefix('-') {
        Some(d) => ('-', d),
        None => ('+', exp),
    };
    format!("{mantissa}e{sign}{digits:0>2}")
}

/// `frappe.scrub`: spaces and hyphens to underscores, lower case.
pub fn scrub(text: &str) -> String {
    text.replace([' ', '-'], "_").to_lowercase()
}

/// What `User.validate` sets on a new user made at install (frappe:frappe/core/doctype/user/
/// user.py:233-278), for the inputs `install_basic_docs` gives: no role profiles, emails,
/// restricted IPs or markup in the names. Anything else fails rather than being stored wrong.
///
/// - `new_password` is always stored empty (`:234-236`).
/// - the email is trimmed and lower-cased (`:245-246`).
/// - `set_system_user`: with a standard user type, System User if any role has desk access,
///   else Website User (`:445-456,473-482`).
/// - `set_full_name` joins the first, middle and last names (`:391-392`).
/// - `validate_username`: a new user gets a free username from its scrubbed first name
///   (`:864-890`).
///
/// `desk_roles` says whether any of the roles has desk access, `user_type_is_standard` whether
/// a User Type is standard, and `username_taken` whether another user has a username.
pub fn validate_new_user(
    user: &mut Map<String, Value>,
    roles: &[String],
    desk_roles: &dyn Fn(&[String]) -> bool,
    user_type_is_standard: &dyn Fn(&str) -> bool,
    username_taken: &dyn Fn(&str) -> bool,
) -> Result<(), String> {
    for unported in [
        "role_profile_name",
        "restrict_ip",
        "username",
        "middle_name",
        "last_name",
    ] {
        if text(user, unported).is_some() {
            return Err(format!("User.validate with {unported} set is not ported"));
        }
    }
    for name in ["first_name", "middle_name", "last_name"] {
        if text(user, name).is_some_and(|v| v.contains('<') || v.contains('>')) {
            return Err(format!(
                "User.clean_name on {name} with markup is not ported"
            ));
        }
    }
    put(user, "new_password", Some(String::new()));
    if let Some(email) = text(user, "email") {
        put(user, "email", Some(email.trim().to_lowercase()));
    }
    let user_type = text(user, "user_type");
    if user_type
        .as_deref()
        .is_some_and(|t| !user_type_is_standard(t))
    {
        return Err("User.set_system_user with a non-standard user type is not ported".into());
    }
    let kind = if !roles.is_empty() && desk_roles(roles) {
        "System User"
    } else {
        "Website User"
    };
    put(user, "user_type", Some(kind.into()));
    let full_name: Vec<String> = ["first_name", "middle_name", "last_name"]
        .iter()
        .filter_map(|f| text(user, f))
        .collect();
    put(user, "full_name", Some(full_name.join(" ")));
    if let Some(first) = text(user, "first_name") {
        let base = scrub(&first);
        if username_taken(&base) {
            return Err(format!(
                "username {base} is taken; free_username's numbering is not ported"
            ));
        }
        put(
            user,
            "username",
            Some(base.trim_matches([' ', '@']).to_string()),
        );
    }
    Ok(())
}

/// A folder made with `File.insert` (frappe:frappe/core/doctype/file/file.py:94-124): named
/// after its parent folder's path, or after itself for the home folder, with an empty
/// `file_url`. Files that are not folders are not ported.
pub fn prepare_folder(file: &mut Map<String, Value>) -> Result<(), String> {
    if text(file, "is_folder").as_deref() != Some("1") {
        return Err("File.insert for a file that is not a folder is not ported".into());
    }
    if text(file, "file_url").is_some() {
        return Err("A folder cannot have a File URL".into());
    }
    let file_name = text(file, "file_name").ok_or("a folder needs a file_name")?;
    let name = match text(file, "folder") {
        Some(parent) => format!("{parent}/{file_name}"),
        None => file_name,
    };
    put(file, "name", Some(name));
    put(file, "file_url", Some(String::new()));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn dumps_like_python() {
        let v: Value = serde_json::from_str(
            r#"{"b": [1, 2.5, 1.0, true, null], "a": "é <span> \"q\"\n", "e": {}, "f": [], "x": 1e16, "y": 0.00001}"#,
        )
        .unwrap();
        // json.dumps of the same document, from CPython 3.14.
        assert_eq!(
            py_dumps(&v),
            r#"{"b": [1, 2.5, 1.0, true, null], "a": "\u00e9 <span> \"q\"\n", "e": {}, "f": [], "x": 1e+16, "y": 1e-05}"#
        );
        assert_eq!(py_dumps(&json!("😀")), r#""\ud83d\ude00""#);
    }

    #[test]
    fn sidebar_items_take_their_item_type() {
        let types: HashMap<String, Option<String>> = [
            ("DocType".to_string(), Some("DocType".to_string())),
            ("Section".to_string(), None),
            ("View".to_string(), None),
        ]
        .into();
        let mut doc = json!({"module": "Core", "items": [
            {"type": "Link", "link_type": "doctype", "link_to": "User", "key": "k1"},
            {"type": "Section Break", "label": "Setup"},
            {"link_to": "Role"},
            {"item_type": "View", "link_doctype": "User"},
        ]});
        prepare_sidebar(&mut doc, &types);
        let items = doc["items"].as_array().unwrap();
        assert_eq!(doc["title"], "Core");
        assert_eq!(items[0]["item_type"], "DocType");
        assert_eq!(items[0]["link_doctype"], "DocType");
        assert_eq!(items[0]["link_type"], "DocType");
        assert!(items[0].get("key").is_none());
        assert_eq!(items[1]["item_type"], "Section");
        assert_eq!(items[1]["type"], "Section Break");
        assert_eq!(items[2]["item_type"], "DocType");
        assert_eq!(items[3]["type"], "Link");
        assert_eq!(items[3]["link_type"], Value::Null);
    }

    #[test]
    fn markup_is_found_and_escaped() {
        let mut doc = json!({"content": r#"[{"data":{"text":"<span class=\"h4\">Hi</span>"}}]"#});
        let markup = sanitize_workspace(&mut doc);
        assert_eq!(markup.len(), 1);
        assert_eq!(
            doc["content"],
            r#"[{"data": {"text": "\u003cspan class=\"h4\"\u003eHi\u003c/span\u003e"}}]"#
        );
    }

    #[test]
    fn install_users_get_their_derived_fields() {
        let mut guest: Map<String, Value> = json!({"name": "Guest", "first_name": "Guest",
            "email": " Guest@Example.com", "user_type": "System User"})
        .as_object()
        .cloned()
        .unwrap();
        validate_new_user(
            &mut guest,
            &["Guest".into()],
            &|_| false,
            &|t| t == "System User",
            &|_| false,
        )
        .unwrap();
        assert_eq!(guest["user_type"], "Website User");
        assert_eq!(guest["full_name"], "Guest");
        assert_eq!(guest["username"], "guest");
        assert_eq!(guest["email"], "guest@example.com");
        assert_eq!(guest["new_password"], "");
        let mut taken = guest.clone();
        taken.remove("username");
        assert!(validate_new_user(&mut taken, &[], &|_| false, &|_| true, &|_| true).is_err());
        let mut folder = json!({"is_folder": "1", "folder": "Home", "file_name": "Attachments"})
            .as_object()
            .cloned()
            .unwrap();
        prepare_folder(&mut folder).unwrap();
        assert_eq!(folder["name"], "Home/Attachments");
        assert_eq!(folder["file_url"], "");
    }

    #[test]
    fn dumps_indented_like_python() {
        // json.dumps(v, indent=1, sort_keys=True), checked against Python 3.
        let v =
            json!({"db_type": "mariadb", "installed_apps": ["frappe"], "a": {}, "b": [], "n": 1});
        assert_eq!(
            py_dumps_indented(&v, 1),
            "{\n \"a\": {},\n \"b\": [],\n \"db_type\": \"mariadb\",\n \"installed_apps\": [\n  \"frappe\"\n ],\n \"n\": 1\n}"
        );
    }
}
