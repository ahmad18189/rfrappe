//! A document as rows, the way stock writes one on a fresh install (BOT-02, M4.2).
//!
//! Pure: a document (JSON, as in an app's files), the definitions of the DocTypes involved and
//! the columns each table has right now in; the rows to insert out. The caller supplies the
//! time, the user and the child names. Reference: `get_valid_dict`
//! (`frappe:frappe/model/document.py:2611-2694`), `db_insert` (`:2838-2880`),
//! `set_user_and_timestamp` (`:1039-1064`), `import_doc` and `update_modified`
//! (`frappe:frappe/modules/import_file.py:198-251`), `Meta._valid_columns`
//! (`frappe:frappe/model/meta.py:258-273`).

use crate::schema::{cint, ordered_fields};
use serde_json::Value;
use std::collections::HashMap;

/// `frappe:frappe/model/meta.py:129-139`: their valid columns are the table's own.
pub const SPECIAL_DOCTYPES: [&str; 7] = [
    "DocField",
    "DocPerm",
    "DocType",
    "Module Def",
    "DocType Action",
    "DocType Link",
    "DocType State",
];
/// `DOCTYPES_FOR_DOCTYPE`, `frappe:frappe/model/document.py:94`: NULLs are left out of the INSERT.
pub const DOCTYPES_FOR_DOCTYPE: [&str; 6] = [
    "DocType",
    "DocField",
    "DocPerm",
    "DocType Action",
    "DocType Link",
    "DocType State",
];
/// `frappe:frappe/model/__init__.py:8-44`.
pub const DATA_FIELDTYPES: [&str; 34] = [
    "Currency",
    "Int",
    "Long Int",
    "Float",
    "Percent",
    "Check",
    "Small Text",
    "Long Text",
    "Code",
    "Text Editor",
    "Markdown Editor",
    "HTML Editor",
    "Date",
    "Datetime",
    "Time",
    "Text",
    "Data",
    "Link",
    "Dynamic Link",
    "Password",
    "Select",
    "Rating",
    "Read Only",
    "Attach",
    "Attach Image",
    "Signature",
    "Color",
    "Barcode",
    "Geolocation",
    "Duration",
    "Icon",
    "Phone",
    "Autocomplete",
    "JSON",
];
const DEFAULT_FIELDS: [&str; 7] = [
    "name",
    "owner",
    "creation",
    "modified",
    "modified_by",
    "docstatus",
    "idx",
];
pub const FLOAT_LIKE: [&str; 3] = ["Float", "Currency", "Percent"];
const DATETIME_FIELDS: [&str; 3] = ["Datetime", "Date", "Time"];

/// What a DocType's definition says about its fields, for writing its documents.
#[derive(Clone, Debug, Default)]
pub struct Meta {
    pub name: String,
    pub istable: bool,
    /// fieldname -> (fieldtype, unique, not_nullable, default), every field with a fieldname.
    pub fields: HashMap<String, (String, bool, bool, Option<String>)>,
    /// Every fieldname in order (`meta.get("fields")`).
    pub order: Vec<String>,
    /// Value fields in order, not virtual.
    pub value_fields: Vec<String>,
    /// (fieldname, child doctype) of each Table and Table MultiSelect field, in order.
    pub tables: Vec<(String, String)>,
    /// fieldname -> first option, for each Select field with options (`new_doc`'s fallback).
    pub select_first: HashMap<String, String>,
    pub issingle: bool,
    pub is_virtual: bool,
    /// Virtual value fields in order. `get_valid_dict()` without `ignore_virtual` includes them,
    /// computed by the controller (frappe:frappe/model/document.py:2635-2646).
    pub virtual_fields: Vec<String>,
    /// The DocType's `autoname`, such as `field:page_name` or `hash`.
    pub autoname: String,
}

impl Meta {
    pub fn from_json(doc: &Value) -> Self {
        let mut meta = Meta {
            name: doc
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
            istable: cint(doc.get("istable")) != 0,
            issingle: cint(doc.get("issingle")) != 0,
            is_virtual: cint(doc.get("is_virtual")) != 0,
            autoname: doc
                .get("autoname")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
            ..Default::default()
        };
        for df in ordered_fields(doc) {
            let Some(name) = df.get("fieldname").and_then(Value::as_str) else {
                continue;
            };
            let fieldtype = df
                .get("fieldtype")
                .and_then(Value::as_str)
                .unwrap_or("Data")
                .to_string();
            let default = df.get("default").and_then(scalar);
            meta.order.push(name.into());
            meta.fields.insert(
                name.into(),
                (
                    fieldtype.clone(),
                    cint(df.get("unique")) != 0,
                    cint(df.get("not_nullable")) != 0,
                    default,
                ),
            );
            if fieldtype == "Select" {
                let options = df.get("options").and_then(Value::as_str).unwrap_or("");
                if !options.is_empty() && !matches!(options, "[Select]" | "Loading...") {
                    let first = options.split('\n').next().unwrap_or("").to_string();
                    meta.select_first.insert(name.into(), first);
                }
            }
            if matches!(fieldtype.as_str(), "Table" | "Table MultiSelect") {
                if let Some(options) = df.get("options").and_then(Value::as_str) {
                    meta.tables.push((name.into(), options.into()));
                }
            } else if DATA_FIELDTYPES.contains(&fieldtype.as_str()) {
                if cint(df.get("is_virtual")) == 0 {
                    meta.value_fields.push(name.into());
                } else {
                    meta.virtual_fields.push(name.into());
                }
            }
        }
        meta
    }

    /// `Meta._valid_columns`: the table's columns for the special DocTypes (without
    /// `_comments`), else the default fields, the value fields and, for a child, its parent links.
    pub fn valid_columns(&self, table_columns: &[String]) -> Vec<String> {
        if SPECIAL_DOCTYPES.contains(&self.name.as_str()) && !table_columns.is_empty() {
            return table_columns
                .iter()
                .filter(|c| *c != "_comments")
                .cloned()
                .collect();
        }
        let mut columns: Vec<String> = DEFAULT_FIELDS.iter().map(|s| s.to_string()).collect();
        columns.extend(self.value_fields.iter().cloned());
        if self.istable {
            columns.extend(["parent", "parentfield", "parenttype"].map(String::from));
        }
        columns
    }
}

/// A JSON scalar as the text the database receives: what MySQLdb would send for the Python value.
pub fn scalar(value: &Value) -> Option<String> {
    match value {
        Value::Null => None,
        Value::Bool(b) => Some(if *b { "1" } else { "0" }.into()),
        Value::Number(n) => Some(n.to_string()),
        Value::String(s) => Some(s.clone()),
        other => Some(other.to_string()),
    }
}

fn py_float(f: f64) -> String {
    if f.fract() == 0.0 && f.abs() < 1e16 {
        format!("{f:.1}")
    } else {
        format!("{f}")
    }
}

/// One value through `get_valid_dict`'s conversions (`frappe:frappe/model/document.py:2643-2692`).
/// `None` from the outer Option means "leave the column out" (a NULL under `ignore_nulls`).
pub fn convert(
    meta: &Meta,
    fieldname: &str,
    value: Option<&Value>,
    ignore_nulls: bool,
) -> Option<Option<String>> {
    let mut out: Option<String> = value.and_then(scalar);
    let field = meta.fields.get(fieldname);
    if let Some((fieldtype, unique, _, _)) = field {
        let ft = fieldtype.as_str();
        if ft == "Check" {
            out = Some(if cint(value) != 0 { "1" } else { "0" }.into());
        } else if ft == "Int" && !value.is_some_and(|v| v.is_i64() || v.is_u64()) {
            out = Some(cint(value).to_string());
        } else if ft == "JSON" && value.is_some_and(Value::is_object) {
            out = value.map(|v| serde_json::to_string(v).unwrap());
        } else if FLOAT_LIKE.contains(&ft) && !value.is_some_and(Value::is_f64) {
            let f = match value {
                Some(Value::Number(n)) => n.as_f64().unwrap_or(0.0),
                Some(Value::String(s)) => s.trim().replace(',', "").parse().unwrap_or(0.0),
                Some(Value::Bool(b)) => *b as i64 as f64,
                _ => 0.0,
            };
            out = Some(py_float(f));
        } else if (DATETIME_FIELDS.contains(&ft) && out.as_deref() == Some(""))
            || (*unique && out.as_deref().unwrap_or("").trim().is_empty())
        {
            out = None;
        }
    }
    if ignore_nulls && out.is_none() {
        return None;
    }
    if out.is_none() {
        if let Some((fieldtype, _, true, default)) = field {
            out = default
                .clone()
                .filter(|d| !d.is_empty())
                .or_else(|| not_null_default(fieldtype));
        }
    }
    Some(out)
}

fn not_null_default(fieldtype: &str) -> Option<String> {
    match fieldtype.replace(' ', "").as_str() {
        "Check" | "Currency" | "Duration" | "Float" | "Int" | "Percent" | "Rating" => {
            Some("0".into())
        }
        "Table" | "TableMultiSelect" => None,
        _ => Some(String::new()),
    }
}

/// A row to insert: table (without `tab`) and its columns.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub doctype: String,
    pub values: Vec<(String, Option<String>)>,
}

/// What the caller supplies.
pub struct Context<'a> {
    pub metas: &'a HashMap<String, Meta>,
    /// The columns a table has now (empty if it does not exist).
    pub columns: &'a dyn Fn(&str) -> Vec<String>,
    pub now: String,
    pub user: String,
    pub new_name: &'a mut dyn FnMut() -> String,
}

fn row_for(
    meta: &Meta,
    doc: &serde_json::Map<String, Value>,
    set: &HashMap<&str, Option<String>>,
    ctx: &Context,
) -> Row {
    let ignore_nulls = DOCTYPES_FOR_DOCTYPE.contains(&meta.name.as_str());
    let mut values = Vec::new();
    for column in meta.valid_columns(&(ctx.columns)(&meta.name)) {
        let converted = match set.get(column.as_str()) {
            Some(v) => convert(
                meta,
                &column,
                v.as_ref().map(|s| Value::String(s.clone())).as_ref(),
                ignore_nulls,
            ),
            None => convert(meta, &column, doc.get(&column), ignore_nulls),
        };
        if let Some(value) = converted {
            values.push((column, value));
        }
    }
    Row {
        doctype: meta.name.clone(),
        values,
    }
}

/// The rows `import_doc` writes for a document from an app's files, parent first, then its
/// children table by table. `in_install` keeps the file's owner and creation, as stock does.
/// The parent's `modified` is the file's (`update_modified`), its children's the install time.
pub fn import_rows(doc: &Value, ctx: &mut Context) -> Vec<Row> {
    let Some(map) = doc.as_object() else {
        return vec![];
    };
    let doctype = map
        .get("doctype")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let Some(meta) = ctx.metas.get(doctype) else {
        return vec![];
    };
    let text = |key: &str| map.get(key).and_then(scalar).filter(|s| !s.is_empty());
    // db_insert: no creation means creation = modified = now, owner = modified_by = user.
    let creation = text("creation").unwrap_or_else(|| ctx.now.clone());
    let owner = if text("creation").is_some() {
        text("owner")
    } else {
        Some(ctx.user.clone())
    };
    let docstatus = cint(map.get("docstatus")).to_string();
    let modified = text("modified").unwrap_or_else(|| ctx.now.clone());
    let name = text("name").unwrap_or_default();
    let mut set: HashMap<&str, Option<String>> = HashMap::new();
    set.insert("name", Some(name.clone()));
    set.insert("creation", Some(creation.clone()));
    set.insert("owner", owner.clone());
    set.insert("modified", Some(modified));
    set.insert("modified_by", Some(ctx.user.clone()));
    set.insert("docstatus", Some(docstatus.clone()));
    set.insert("idx", Some(cint(map.get("idx")).to_string()));
    let mut rows = vec![row_for(meta, map, &set, ctx)];
    for (fieldname, child_doctype) in &meta.tables {
        let Some(child_meta) = ctx.metas.get(child_doctype) else {
            continue;
        };
        let children: Vec<Value> = if doctype == "DocType" && fieldname == "fields" {
            ordered_fields(doc).into_iter().cloned().collect()
        } else {
            map.get(fieldname)
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default()
        };
        for (i, child) in children.iter().enumerate() {
            let Some(child) = child.as_object() else {
                continue;
            };
            let child_text = |key: &str| child.get(key).and_then(scalar).filter(|s| !s.is_empty());
            let idx = match cint(child.get("idx")) {
                0 => (i + 1) as i64,
                n => n,
            };
            let mut set: HashMap<&str, Option<String>> = HashMap::new();
            set.insert("name", Some((ctx.new_name)()));
            set.insert("parent", Some(name.clone()));
            set.insert("parenttype", Some(doctype.to_string()));
            set.insert("parentfield", Some(fieldname.clone()));
            set.insert("idx", Some(idx.to_string()));
            set.insert("docstatus", Some(docstatus.clone()));
            set.insert("owner", child_text("owner").or_else(|| owner.clone()));
            set.insert(
                "creation",
                Some(child_text("creation").unwrap_or_else(|| creation.clone())),
            );
            set.insert("modified", Some(ctx.now.clone()));
            set.insert("modified_by", Some(ctx.user.clone()));
            rows.push(row_for(child_meta, child, &set, ctx));
        }
    }
    rows
}

/// A document made in code during the install (`frappe.get_doc({...}).insert()` with
/// `in_import` set, so no defaults): the given values, times and user now.
pub fn new_rows(doctype: &str, values: &[(&str, &str)], ctx: &mut Context) -> Vec<Row> {
    let mut doc = serde_json::Map::new();
    doc.insert("doctype".into(), Value::String(doctype.into()));
    for (k, v) in values {
        doc.insert((*k).into(), Value::String((*v).into()));
    }
    let Some(meta) = ctx.metas.get(doctype) else {
        return vec![];
    };
    let mut set: HashMap<&str, Option<String>> = HashMap::new();
    for key in ["creation", "modified"] {
        set.insert(key, Some(ctx.now.clone()));
    }
    for key in ["owner", "modified_by"] {
        set.insert(key, Some(ctx.user.clone()));
    }
    set.insert("docstatus", Some("0".into()));
    set.insert("idx", Some("0".into()));
    for (key, _) in values {
        set.remove(key);
    }
    vec![row_for(meta, &doc, &set, ctx)]
}

/// The values of a document made with `frappe.new_doc`: those given, plus the defaults `new_doc`
/// fills in from the DocType: a field's literal default, else a Select
/// field's first option (`get_static_default_value`, `frappe:frappe/model/create_new.py:99-118`).
/// User defaults and user permissions (`:50-97`) are empty on a fresh install.
/// Only literal defaults are applied; a dynamic one (`Today`, `__user`, `:Link`) is an error, so
/// a caller that needs it fails visibly rather than writing a wrong value.
pub fn new_doc_values(
    meta: &Meta,
    values: &[(&str, &str)],
) -> Result<Vec<(String, String)>, String> {
    let doctype = &meta.name;
    let mut all: Vec<(String, String)> = values
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
    for fieldname in &meta.value_fields {
        if values.iter().any(|(k, _)| k == fieldname) {
            continue;
        }
        let default = meta
            .fields
            .get(fieldname)
            .and_then(|f| f.3.clone())
            .filter(|d| !d.is_empty());
        if default.is_none() {
            if let Some(first) = meta.select_first.get(fieldname) {
                all.push((fieldname.clone(), first.clone()));
            }
            continue;
        }
        if let Some(default) = default {
            let dynamic = default.starts_with(':')
                || matches!(default.as_str(), "Today" | "Now" | "__user" | "user");
            if dynamic {
                return Err(format!(
                    "{doctype}.{fieldname}: dynamic default {default:?} is not supported"
                ));
            }
            all.push((fieldname.clone(), default));
        }
    }
    Ok(all)
}

/// A document made with `frappe.new_doc` and inserted during the install: the values given plus
/// [`new_doc_values`]' defaults, as rows.
pub fn new_doc_rows(
    doctype: &str,
    values: &[(&str, &str)],
    ctx: &mut Context,
) -> Result<Vec<Row>, String> {
    let Some(meta) = ctx.metas.get(doctype) else {
        return Err(format!("no DocType {doctype}"));
    };
    let all = new_doc_values(meta, values)?;
    let pairs: Vec<(&str, &str)> = all.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    Ok(new_rows(doctype, &pairs, ctx))
}

/// What `update_single` stores for a new Single saved during the install: `get_valid_dict()` of
/// the document, one `tabSingles` row per field (frappe:frappe/model/document.py:733-734,
/// 1022-1034). In an install `set_user_and_timestamp` leaves `creation` empty (`:1039-1052`).
pub fn single_values(
    meta: &Meta,
    values: &[(&str, &str)],
    ctx: &Context,
) -> Vec<(String, Option<String>)> {
    let mut doc = serde_json::Map::new();
    for (k, v) in values {
        doc.insert((*k).into(), Value::String((*v).into()));
    }
    let mut set: HashMap<&str, Option<String>> = HashMap::new();
    set.insert("name", Some(meta.name.clone()));
    set.insert("creation", None);
    set.insert("modified", Some(ctx.now.clone()));
    set.insert("owner", Some(ctx.user.clone()));
    set.insert("modified_by", Some(ctx.user.clone()));
    set.insert("docstatus", Some("0".into()));
    set.insert("idx", Some("0".into()));
    row_for(meta, &doc, &set, ctx).values
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn metas() -> HashMap<String, Meta> {
        let parent = json!({"name": "P", "fields": [
            {"fieldname": "title", "fieldtype": "Data"}, {"fieldname": "on", "fieldtype": "Check"},
            {"fieldname": "rate", "fieldtype": "Float"}, {"fieldname": "rows", "fieldtype": "Table", "options": "C"}]});
        let child = json!({"name": "C", "istable": 1, "fields": [{"fieldname": "label", "fieldtype": "Data"}]});
        [("P", parent), ("C", child)]
            .into_iter()
            .map(|(n, d)| (n.to_string(), Meta::from_json(&d)))
            .collect()
    }

    #[test]
    fn import_writes_parent_then_children() {
        let metas = metas();
        let mut n = 0;
        let mut name = || {
            n += 1;
            format!("h{n}")
        };
        let columns = |_: &str| vec![];
        let mut ctx = Context {
            metas: &metas,
            columns: &columns,
            now: "2026-12-19 10:00:00".into(),
            user: "Administrator".into(),
            new_name: &mut name,
        };
        let doc = json!({"doctype": "P", "name": "x", "creation": "2020-01-01 00:00:00", "modified": "2021-01-01 00:00:00",
            "owner": "Administrator", "on": true, "rows": [{"label": "a"}, {"label": "b"}]});
        let rows = import_rows(&doc, &mut ctx);
        let get = |r: &Row, c: &str| {
            r.values
                .iter()
                .find(|(k, _)| k == c)
                .and_then(|(_, v)| v.clone())
        };
        assert_eq!(rows.len(), 3);
        assert_eq!(get(&rows[0], "on").as_deref(), Some("1"));
        assert_eq!(get(&rows[0], "rate").as_deref(), Some("0.0"));
        assert_eq!(get(&rows[0], "title"), None);
        assert_eq!(
            get(&rows[0], "modified").as_deref(),
            Some("2021-01-01 00:00:00")
        );
        assert_eq!(get(&rows[2], "idx").as_deref(), Some("2"));
        assert_eq!(
            get(&rows[2], "creation").as_deref(),
            Some("2020-01-01 00:00:00")
        );
        assert_eq!(
            get(&rows[2], "modified").as_deref(),
            Some("2026-12-19 10:00:00")
        );
        assert_eq!(get(&rows[2], "parentfield").as_deref(), Some("rows"));
    }
}
