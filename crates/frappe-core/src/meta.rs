//! A DocType's metadata built from its stored rows (ARC-01 metadata lookup, M5).
//!
//! Stock builds `Meta` from `tabDocType` and its child tables, DocFields ordered by `idx`
//! (`frappe:frappe/model/meta.py:68-89,145-181`). The PyO3 layer reads the rows; this module turns
//! them into the field lists the lifecycle needs. Custom Fields and Property Setters are not
//! applied here: the loader refuses a DocType that has any (fail visibly), and Custom DocPerm
//! rows replace DocPerm rows when there are any (`frappe:frappe/model/meta.py:638-650`).

use crate::schema::type_map;
use crate::value::Val;
use serde_json::{Map, Value};
use std::collections::BTreeMap;

/// `frappe:frappe/model/__init__.py:4-41`.
pub const DATA_FIELDTYPES: &[&str] = &[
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
/// `Meta.default_fields = list(default_fields)[1:]` (`frappe:frappe/model/meta.py:128`).
pub const DEFAULT_FIELDS: &[&str] = &[
    "name",
    "owner",
    "creation",
    "modified",
    "modified_by",
    "docstatus",
    "idx",
];
pub const CHILD_TABLE_FIELDS: &[&str] = &["parent", "parentfield", "parenttype"];

/// The fieldtype of `get_default_df(fieldname)` (`frappe:frappe/model/meta.py:970-981`): a
/// default or child-table field's, `None` for any other name. `get_invalid_links` reads it for a
/// `fetch_from` source that is not a DocField (`frappe:frappe/model/document.py:3109-3230`).
pub fn default_df_fieldtype(fieldname: &str) -> Option<&'static str> {
    match fieldname {
        "creation" | "modified" => Some("Datetime"),
        "idx" | "docstatus" => Some("Int"),
        "owner" | "modified_by" => Some("Link"),
        "doctype" | "name" | "parent" | "parentfield" | "parenttype" => Some("Data"),
        _ => None,
    }
}
/// `frappe:frappe/model/__init__.py` `optional_fields`.
pub const OPTIONAL_FIELDS: &[&str] = &["_user_tags", "_assign", "_liked_by", "_seen"];
pub const TABLE_FIELDTYPES: &[&str] = &["Table", "Table MultiSelect"];
pub const FLOAT_LIKE: &[&str] = &["Float", "Currency", "Percent"];
pub const DATETIME_FIELDS: &[&str] = &["Datetime", "Date", "Time"];
pub const NO_VALUE_FIELDS: &[&str] = &crate::schema::NO_VALUE_FIELDS;

fn text(row: &Map<String, Value>, key: &str) -> Option<String> {
    match row.get(key)? {
        Value::Null => None,
        Value::String(s) if s.is_empty() => None,
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some((*b as i64).to_string()),
        other => Some(other.to_string()),
    }
}

fn int(row: &Map<String, Value>, key: &str) -> i64 {
    crate::schema::cint(row.get(key))
}

/// One DocField, with the properties the lifecycle reads.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DocField {
    pub fieldname: String,
    pub fieldtype: String,
    pub label: Option<String>,
    pub options: Option<String>,
    pub default: Option<String>,
    pub reqd: bool,
    pub unique: bool,
    pub non_negative: bool,
    pub not_nullable: bool,
    pub length: i64,
    pub allow_on_submit: bool,
    pub set_only_once: bool,
    pub permlevel: i64,
    pub is_virtual: bool,
    pub fetch_from: Option<String>,
    pub fetch_if_empty: bool,
    pub in_global_search: bool,
    pub ignore_xss_filter: bool,
    pub oldfieldtype: Option<String>,
    pub mask: bool,
    pub ignore_user_permissions: bool,
}

impl DocField {
    pub fn from_row(row: &Map<String, Value>) -> Self {
        DocField {
            fieldname: text(row, "fieldname").unwrap_or_default(),
            fieldtype: text(row, "fieldtype").unwrap_or_else(|| "Data".into()),
            label: text(row, "label"),
            options: text(row, "options"),
            default: text(row, "default"),
            reqd: int(row, "reqd") != 0,
            unique: int(row, "unique") != 0,
            non_negative: int(row, "non_negative") != 0,
            not_nullable: int(row, "not_nullable") != 0,
            length: int(row, "length"),
            allow_on_submit: int(row, "allow_on_submit") != 0,
            set_only_once: int(row, "set_only_once") != 0,
            permlevel: int(row, "permlevel"),
            is_virtual: int(row, "is_virtual") != 0,
            fetch_from: text(row, "fetch_from"),
            fetch_if_empty: int(row, "fetch_if_empty") != 0,
            in_global_search: int(row, "in_global_search") != 0,
            ignore_xss_filter: int(row, "ignore_xss_filter") != 0,
            oldfieldtype: text(row, "oldfieldtype"),
            mask: int(row, "mask") != 0,
            ignore_user_permissions: int(row, "ignore_user_permissions") != 0,
        }
    }

    /// `_(df.label, context=df.parent)`; translation is the identity for English.
    pub fn label(&self) -> &str {
        self.label.as_deref().unwrap_or("")
    }

    pub fn is_table(&self) -> bool {
        TABLE_FIELDTYPES.contains(&self.fieldtype.as_str())
    }

    pub fn is_data(&self) -> bool {
        DATA_FIELDTYPES.contains(&self.fieldtype.as_str())
    }
}

/// One DocPerm (or Custom DocPerm) row.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DocPerm {
    pub role: String,
    pub permlevel: i64,
    pub if_owner: bool,
    /// Every integer column of the row, as stored and non-zero: the standard rights, `mask`,
    /// and the Check columns a Permission Type adds (`perm.get(ptype)`,
    /// frappe:frappe/permissions.py:317-327, frappe:frappe/model/meta.py:746-753).
    pub rights: BTreeMap<String, bool>,
}

impl DocPerm {
    pub fn from_row(row: &Map<String, Value>) -> Self {
        let mut rights: BTreeMap<String, bool> = crate::perm::STD_RIGHTS
            .iter()
            .map(|r| (r.to_string(), int(row, r) != 0))
            .collect();
        for (key, value) in row {
            if value.is_i64() || value.is_u64() || value.is_boolean() {
                rights.insert(key.clone(), int(row, key) != 0);
            }
        }
        DocPerm {
            role: text(row, "role").unwrap_or_default(),
            permlevel: int(row, "permlevel"),
            if_owner: int(row, "if_owner") != 0,
            rights,
        }
    }

    pub fn has(&self, right: &str) -> bool {
        self.rights.get(right).copied().unwrap_or(false)
    }
}

/// A DocType's metadata.
#[derive(Clone, Debug, Default)]
pub struct DocMeta {
    pub name: String,
    pub module: String,
    pub custom: bool,
    pub istable: bool,
    pub issingle: bool,
    pub is_virtual: bool,
    pub is_submittable: bool,
    pub is_tree: bool,
    pub allow_import: bool,
    pub autoname: String,
    pub track_changes: bool,
    pub track_seen: bool,
    pub title_field: Option<String>,
    pub search_fields: Option<String>,
    pub show_title_field_in_link: bool,
    pub show_name_in_global_search: bool,
    pub enable_upload_first_workflow: bool,
    pub fields: Vec<DocField>,
    pub permissions: Vec<DocPerm>,
    /// The `tabDocType` row as stored, for `frappe.get_meta(...).get(key)`.
    pub row: Map<String, Value>,
    /// The table fields' names in the order of `Meta._table_fields`, which stock fills before it
    /// sorts the fields (`table_field_order`); empty when the fields were not sorted.
    pub table_order: Vec<String>,
}

impl DocMeta {
    /// Build from the DocType row, its DocField rows in `idx` order and its permission rows.
    pub fn from_rows(
        doctype: &Map<String, Value>,
        fields: &[Map<String, Value>],
        permissions: &[Map<String, Value>],
    ) -> Self {
        DocMeta {
            name: text(doctype, "name").unwrap_or_default(),
            module: text(doctype, "module").unwrap_or_default(),
            custom: int(doctype, "custom") != 0,
            istable: int(doctype, "istable") != 0,
            issingle: int(doctype, "issingle") != 0,
            is_virtual: int(doctype, "is_virtual") != 0,
            is_submittable: int(doctype, "is_submittable") != 0,
            is_tree: int(doctype, "is_tree") != 0,
            allow_import: int(doctype, "allow_import") != 0,
            autoname: text(doctype, "autoname").unwrap_or_default(),
            track_changes: int(doctype, "track_changes") != 0,
            track_seen: int(doctype, "track_seen") != 0,
            title_field: text(doctype, "title_field"),
            search_fields: text(doctype, "search_fields"),
            show_title_field_in_link: int(doctype, "show_title_field_in_link") != 0,
            show_name_in_global_search: int(doctype, "show_name_in_global_search") != 0,
            enable_upload_first_workflow: int(doctype, "enable_upload_first_workflow") != 0,
            fields: fields.iter().map(DocField::from_row).collect(),
            permissions: permissions.iter().map(DocPerm::from_row).collect(),
            row: doctype.clone(),
            table_order: Vec::new(),
        }
    }

    pub fn field(&self, fieldname: &str) -> Option<&DocField> {
        self.fields.iter().find(|f| f.fieldname == fieldname)
    }

    fn of_type<'a>(&'a self, types: &'a [&str]) -> impl Iterator<Item = &'a DocField> + 'a {
        self.fields
            .iter()
            .filter(move |f| types.contains(&f.fieldtype.as_str()))
    }

    /// `Meta._valid_fields` (`frappe:frappe/model/meta.py:278-289`).
    pub fn valid_fields(&self) -> Vec<String> {
        let mut out: Vec<String> = DEFAULT_FIELDS.iter().map(|s| s.to_string()).collect();
        out.extend(
            self.fields
                .iter()
                .filter(|f| f.is_data())
                .map(|f| f.fieldname.clone()),
        );
        if self.istable {
            out.extend(CHILD_TABLE_FIELDS.iter().map(|s| s.to_string()));
        }
        out
    }

    /// `Meta._valid_columns` (`frappe:frappe/model/meta.py:258-272`) for a DocType that is not
    /// one of `special_doctypes`: as `valid_fields`, without virtual fields.
    pub fn valid_columns(&self) -> Vec<String> {
        let mut out: Vec<String> = DEFAULT_FIELDS.iter().map(|s| s.to_string()).collect();
        out.extend(
            self.fields
                .iter()
                .filter(|f| !f.is_virtual && f.is_data())
                .map(|f| f.fieldname.clone()),
        );
        if self.istable {
            out.extend(CHILD_TABLE_FIELDS.iter().map(|s| s.to_string()));
        }
        out
    }

    /// `get_link_fields` (`frappe:frappe/model/meta.py:183-184`).
    pub fn link_fields(&self) -> Vec<&DocField> {
        self.of_type(&["Link"])
            .filter(|f| f.options.as_deref() != Some("[Select]"))
            .collect()
    }

    /// `get_search_fields` (`frappe:frappe/model/meta.py:330-336`).
    pub fn search_fields(&self) -> Vec<String> {
        let raw = self.search_fields.clone().unwrap_or_else(|| "name".into());
        let mut out: Vec<String> = raw.split(',').map(|d| d.trim().to_string()).collect();
        if !out.iter().any(|f| f == "name") {
            out.push("name".into());
        }
        out
    }

    /// `get_select_fieldnames` (`frappe:frappe/model/meta.py:732-744`): the search fields, plus
    /// the link title when its field is permitted.
    pub fn select_fieldnames(&self, with_virtual_fields: bool) -> Vec<String> {
        let fieldnames = self.search_fields();
        let title = if self.show_title_field_in_link {
            self.title_field.as_deref().and_then(|t| self.field(t))
        } else {
            None
        };
        let Some(title) = title else {
            return fieldnames;
        };
        if title.permlevel != 0 || (title.is_virtual && !with_virtual_fields) {
            return fieldnames
                .into_iter()
                .filter(|f| *f != title.fieldname)
                .collect();
        }
        let mut fieldnames = fieldnames;
        if !fieldnames.contains(&title.fieldname) {
            fieldnames.push(title.fieldname.clone());
        }
        fieldnames
    }

    /// `get_fieldnames_with_value(with_field_meta=True)` (`frappe:frappe/model/meta.py:653-662`).
    pub fn fields_with_value(&self, with_virtual_fields: bool) -> Vec<&DocField> {
        self.fields
            .iter()
            .filter(|f| {
                !NO_VALUE_FIELDS.contains(&f.fieldtype.as_str())
                    && (with_virtual_fields || !f.is_virtual)
            })
            .collect()
    }

    /// `is_nested_set` (`frappe:frappe/model/meta.py:863-864`).
    pub fn is_nested_set(&self) -> bool {
        self.field("lft").is_some() && self.field("rgt").is_some()
    }

    /// `get_table_fields(include_computed)` (`frappe:frappe/model/meta.py:244-245,519-530`).
    pub fn table_fields(&self, include_computed: bool) -> Vec<&DocField> {
        let mut out: Vec<&DocField> = self
            .of_type(TABLE_FIELDTYPES)
            .filter(|f| include_computed || !f.is_virtual)
            .collect();
        let at = |f: &DocField| {
            self.table_order
                .iter()
                .position(|n| *n == f.fieldname)
                .unwrap_or(usize::MAX)
        };
        out.sort_by_key(|f| at(f));
        out
    }

    /// `_link_fields_to_validate`: Link fields whose options are not `[Select]`, then Dynamic
    /// Links (`frappe:frappe/model/meta.py:183-184,217-218,361-362`).
    pub fn link_fields_to_validate(&self) -> Vec<&DocField> {
        let mut out: Vec<&DocField> = self
            .of_type(&["Link"])
            .filter(|f| f.options.as_deref() != Some("[Select]"))
            .collect();
        out.extend(self.of_type(&["Dynamic Link"]));
        out
    }

    /// Fields whose value is fetched through a link (`fetch_from` set).
    pub fn fetch_from_fields(&self) -> Vec<&DocField> {
        self.fields
            .iter()
            .filter(|f| f.fetch_from.is_some())
            .collect()
    }

    /// `high_permlevel_fields` (`frappe:frappe/model/meta.py:684-686`).
    pub fn high_permlevel_fields(&self) -> Vec<&DocField> {
        self.fields.iter().filter(|f| f.permlevel > 0).collect()
    }

    /// `get_global_search_fields` (`frappe:frappe/model/meta.py:247-253`): whether there is any.
    pub fn has_global_search_fields(&self) -> bool {
        self.show_name_in_global_search
            || self
                .fields
                .iter()
                .any(|f| f.in_global_search && !NO_VALUE_FIELDS.contains(&f.fieldtype.as_str()))
    }

    pub fn attach_fields(&self) -> Vec<&DocField> {
        self.of_type(&["Attach", "Attach Image"]).collect()
    }

    pub fn fields_of_type(&self, fieldtype: &str) -> Vec<&DocField> {
        self.fields
            .iter()
            .filter(|f| f.fieldtype == fieldtype)
            .collect()
    }

    /// `get_set_only_once_fields`: the DocType's own, then `creation` and `owner`
    /// (`frappe:frappe/model/meta.py:140-143,229-241`).
    pub fn set_only_once_fields(&self) -> Vec<DocField> {
        let mut out: Vec<DocField> = self
            .fields
            .iter()
            .filter(|f| f.set_only_once)
            .cloned()
            .collect();
        for (fieldname, fieldtype) in [("creation", "Datetime"), ("owner", "Data")] {
            if !out.iter().any(|f| f.fieldname == fieldname) {
                out.push(DocField {
                    fieldname: fieldname.into(),
                    fieldtype: fieldtype.into(),
                    ..Default::default()
                });
            }
        }
        out
    }

    /// `get_label` (`frappe:frappe/model/meta.py:301-309`).
    pub fn label(&self, fieldname: &str) -> String {
        if let Some(df) = self.field(fieldname) {
            return df.label.clone().unwrap_or_default();
        }
        match fieldname {
            "name" => "ID",
            "owner" => "Created By",
            "creation" => "Created On",
            "modified" => "Last Updated On",
            "modified_by" => "Last Updated By",
            "idx" => "Index",
            "docstatus" => "Document Status",
            _ => "No Label",
        }
        .into()
    }

    /// The column type and length `_validate_length` checks against
    /// (`frappe:frappe/model/document.py:3332-3365`).
    pub fn column_type(fieldtype: &str) -> Option<(&'static str, &'static str)> {
        type_map(fieldtype)
    }
}

/// Values of one document as the kernels read them: `get(fieldname)`.
pub trait Values {
    fn get(&self, fieldname: &str) -> Val;
}

impl Values for BTreeMap<String, Val> {
    fn get(&self, fieldname: &str) -> Val {
        BTreeMap::get(self, fieldname).cloned().unwrap_or(Val::Null)
    }
}

/// The DocTypes `Meta.process` does not sort or extend, except DocPerm's custom fields
/// (frappe:frappe/model/meta.py:129-139, 162-169).
pub const SPECIAL_DOCTYPES: &[&str] = &[
    "DocField",
    "DocPerm",
    "DocType",
    "Module Def",
    "DocType Action",
    "DocType Link",
    "DocType State",
];

fn row_str<'a>(row: &'a Map<String, Value>, key: &str) -> Option<&'a str> {
    row.get(key)
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
}

fn is_custom(row: &Map<String, Value>) -> bool {
    row.get("is_custom_field")
        .is_some_and(|v| v.as_i64().unwrap_or(0) != 0 || v.as_bool() == Some(true))
}

/// The names of the table fields among unsorted DocField rows: the order of
/// `Meta._table_fields`, which `init_field_caches` fills before `sort_fields`
/// (frappe:frappe/model/meta.py:170-171, 519-545).
pub fn table_field_order(fields: &[Map<String, Value>]) -> Vec<String> {
    fields
        .iter()
        .filter(|f| row_str(f, "fieldtype").is_some_and(|t| TABLE_FIELDTYPES.contains(&t)))
        .filter_map(|f| row_str(f, "fieldname").map(String::from))
        .collect()
}

/// The child rows in the order of their names in `order`, the others after them in theirs
/// (frappe:frappe/model/meta.py:481-493).
pub fn order_rows(rows: Vec<Map<String, Value>>, order: &[Value]) -> Vec<Map<String, Value>> {
    if order.is_empty() {
        return rows;
    }
    let mut left: Vec<Option<Map<String, Value>>> = rows.into_iter().map(Some).collect();
    let mut out = Vec::with_capacity(left.len());
    for name in order {
        let found = left.iter_mut().find(|r| {
            r.as_ref()
                .is_some_and(|r| r.get("name").is_some_and(|n| n == name))
        });
        out.extend(found.and_then(Option::take));
    }
    out.extend(left.into_iter().flatten());
    out
}

/// `Meta.sort_fields` (frappe:frappe/model/meta.py:547-626) with
/// `_update_field_order_based_on_insert_after` (meta.py:1041-1063): the DocField rows, custom
/// fields included, in stock's order with `idx` renumbered from 1.
pub fn sort_fields(
    fields: Vec<Map<String, Value>>,
    field_order: Option<&str>,
) -> Vec<Map<String, Value>> {
    // `self._fields`: fieldname to row, the last row of a name winning, in first-seen order.
    let mut by_name: Vec<(String, usize)> = Vec::new();
    for (i, f) in fields.iter().enumerate() {
        let name = row_str(f, "fieldname").unwrap_or_default().to_string();
        match by_name.iter_mut().find(|(n, _)| *n == name) {
            Some(e) => e.1 = i,
            None => by_name.push((name, i)),
        }
    }
    let index_of = |name: &str| by_name.iter().find(|(n, _)| n == name).map(|(_, i)| *i);
    let fieldname = |i: usize| {
        row_str(&fields[i], "fieldname")
            .unwrap_or_default()
            .to_string()
    };
    let fieldtype = |name: &str| {
        index_of(name)
            .and_then(|i| row_str(&fields[i], "fieldtype"))
            .unwrap_or_default()
            .to_string()
    };
    let mut field_order: Vec<String> = field_order
        .and_then(|t| serde_json::from_str::<Vec<Value>>(t).ok())
        .unwrap_or_default()
        .into_iter()
        .filter_map(|v| v.as_str().map(String::from))
        .filter(|n| index_of(n).is_some())
        .collect();
    let finish = |order: Vec<String>, fields: Vec<Map<String, Value>>| {
        let mut out = Vec::new();
        for (idx, name) in order.iter().enumerate() {
            if let Some(i) = by_name.iter().find(|(n, _)| n == name).map(|(_, i)| *i) {
                let mut row = fields[i].clone();
                row.insert("idx".into(), Value::from(idx as i64 + 1));
                out.push(row);
            }
        }
        out
    };
    if !field_order.is_empty() {
        if field_order.len() == fields.len() {
            return finish(field_order, fields);
        }
        if !fields.is_empty() && !field_order.contains(&fieldname(0)) {
            let mut prepend = Vec::new();
            let mut standard_found = false;
            for (name, i) in &by_name {
                if is_custom(&fields[*i]) {
                    break;
                }
                if field_order.contains(name) {
                    standard_found = true;
                    break;
                }
                prepend.push(name.clone());
            }
            field_order = if standard_found {
                prepend.into_iter().chain(field_order).collect()
            } else {
                prepend
            };
        }
    }
    let existing: Option<Vec<String>> = (!field_order.is_empty()).then(|| field_order.clone());
    let mut insertion: Vec<(String, Vec<String>)> = Vec::new();
    let push = |map: &mut Vec<(String, Vec<String>)>, target: String, name: String| match map
        .iter_mut()
        .find(|(t, _)| *t == target)
    {
        Some(e) => e.1.push(name),
        None => map.push((target, vec![name])),
    };
    for (index, field) in fields.iter().enumerate() {
        let name = fieldname(index);
        if existing.as_ref().is_some_and(|e| e.contains(&name)) {
            continue;
        }
        if !is_custom(field) {
            if existing.is_some() {
                // fields[index - 1]: Python's -1 is the last field.
                let prev = if index == 0 {
                    fields.len() - 1
                } else {
                    index - 1
                };
                push(&mut insertion, fieldname(prev), name);
            } else {
                field_order.push(name);
            }
        } else if let Some(target) = row_str(field, "insert_after") {
            let original = target.to_string();
            let mut target = original.clone();
            let ft = row_str(field, "fieldtype").unwrap_or_default();
            if let Some(pos) = field_order.iter().position(|n| *n == target) {
                if ft == "Section Break" || ft == "Column Break" {
                    for current in field_order[pos + 1..].iter() {
                        let cur = fieldtype(current);
                        if cur == "Section Break" || cur == fieldtype(&original) {
                            break;
                        }
                        target = current.clone();
                    }
                } else if ft == "Tab Break" {
                    for current in field_order[pos + 1..].iter() {
                        if fieldtype(current) == "Tab Break" {
                            break;
                        }
                        target = current.clone();
                    }
                }
            }
            push(&mut insertion, target, name);
        } else {
            field_order.insert(0, name);
        }
    }
    // _update_field_order_based_on_insert_after (meta.py:1041-1063).
    let mut retry = true;
    while retry {
        retry = false;
        let keys: Vec<String> = insertion.iter().map(|(k, _)| k.clone()).collect();
        for key in keys {
            let Some(mut at) = field_order.iter().position(|n| *n == key) else {
                continue;
            };
            let pos = insertion
                .iter()
                .position(|(k, _)| *k == key)
                .expect("listed");
            let (_, names) = insertion.remove(pos);
            for name in names {
                at += 1;
                field_order.insert(at, name);
            }
            retry = true;
        }
    }
    for (_, names) in insertion {
        field_order.extend(names);
    }
    finish(field_order, fields)
}

#[cfg(test)]
pub(crate) mod tests {
    #[test]
    fn bot03_5c_table_fields_keep_the_order_before_sorting() {
        let field = |name: &str, fieldtype: &str, custom: i64, after: Option<&str>| {
            let mut f = serde_json::Map::new();
            f.insert("fieldname".into(), name.into());
            f.insert("fieldtype".into(), fieldtype.into());
            f.insert("is_custom_field".into(), custom.into());
            f.insert("insert_after".into(), after.into());
            f
        };
        let rows = vec![
            field("title", "Data", 0, None),
            field("items", "Table", 0, None),
            field("cf_rows", "Table", 1, Some("title")),
        ];
        let order = super::table_field_order(&rows);
        let sorted = super::sort_fields(rows, None);
        let mut meta = super::DocMeta::from_rows(&serde_json::Map::new(), &sorted, &[]);
        let names = |m: &super::DocMeta| -> Vec<String> {
            m.table_fields(true)
                .iter()
                .map(|f| f.fieldname.clone())
                .collect()
        };
        assert_eq!(names(&meta), ["cf_rows", "items"]);
        meta.table_order = order;
        assert_eq!(names(&meta), ["items", "cf_rows"]);
    }

    #[test]
    fn bot03_5c_links_order_puts_unnamed_rows_last() {
        let row = |name: &str| {
            let mut r = serde_json::Map::new();
            r.insert("name".into(), name.into());
            r
        };
        let names = |order: &[&str]| -> Vec<String> {
            let order: Vec<serde_json::Value> = order.iter().map(|n| (*n).into()).collect();
            super::order_rows(vec![row("a"), row("b"), row("c")], &order)
                .iter()
                .map(|r| r["name"].as_str().unwrap_or_default().to_string())
                .collect()
        };
        assert_eq!(names(&[]), ["a", "b", "c"]);
        assert_eq!(names(&["c", "gone", "a"]), ["c", "a", "b"]);
    }

    #[test]
    fn bot03_5b_default_df_fieldtypes_are_stocks() {
        // frappe:frappe/model/meta.py:970-981 over default_fields + child_table_fields
        // (frappe:frappe/model/__init__.py).
        for (f, ft) in [
            ("creation", "Datetime"),
            ("modified", "Datetime"),
            ("idx", "Int"),
            ("docstatus", "Int"),
            ("owner", "Link"),
            ("modified_by", "Link"),
            ("doctype", "Data"),
            ("name", "Data"),
            ("parent", "Data"),
            ("parentfield", "Data"),
            ("parenttype", "Data"),
        ] {
            assert_eq!(default_df_fieldtype(f), Some(ft), "{f}");
        }
        for f in DEFAULT_FIELDS.iter().chain(CHILD_TABLE_FIELDS) {
            assert!(default_df_fieldtype(f).is_some(), "{f}");
        }
        assert_eq!(default_df_fieldtype("full_name"), None);
        assert_eq!(default_df_fieldtype("_assign"), None);
    }

    fn frow(name: &str, ft: &str, custom: Option<&str>) -> Map<String, Value> {
        let mut m = Map::new();
        m.insert("fieldname".into(), Value::from(name));
        m.insert("fieldtype".into(), Value::from(ft));
        if let Some(after) = custom {
            m.insert("is_custom_field".into(), Value::from(1));
            if !after.is_empty() {
                m.insert("insert_after".into(), Value::from(after));
            }
        }
        m
    }

    fn names(rows: &[Map<String, Value>]) -> Vec<String> {
        rows.iter()
            .map(|r| r["fieldname"].as_str().unwrap_or_default().to_string())
            .collect()
    }

    #[test]
    fn bot03_sort_fields_inserts_custom_fields_after_their_target() {
        let rows = vec![
            frow("a", "Data", None),
            frow("b", "Data", None),
            frow("c", "Check", Some("a")),
            frow("top", "Data", Some("")),
            frow("lost", "Data", Some("nowhere")),
        ];
        let out = sort_fields(rows, None);
        assert_eq!(names(&out), ["top", "a", "c", "b", "lost"]);
        assert_eq!(out[0]["idx"], Value::from(1));
        assert_eq!(out[4]["idx"], Value::from(5));
    }

    #[test]
    fn bot03_sort_fields_follows_field_order_and_appends_new_standard_fields() {
        let rows = vec![
            frow("a", "Data", None),
            frow("b", "Data", None),
            frow("n", "Data", None),
            frow("c", "Check", Some("b")),
        ];
        let out = sort_fields(rows, Some(r#"["b", "a"]"#));
        // n goes after b, its predecessor in the DocField rows (meta.py:582-585), then c.
        assert_eq!(names(&out), ["b", "n", "c", "a"]);
    }

    use super::*;
    use serde_json::json;

    pub fn m5_order() -> DocMeta {
        let dt = json!({"name": "M5 Order", "module": "QA M5", "autoname": "field:title",
            "is_submittable": 1});
        let fields = [
            json!({"fieldname": "title", "fieldtype": "Data", "label": "Title", "reqd": 1, "unique": 1}),
            json!({"fieldname": "party", "fieldtype": "Link", "label": "Party", "options": "User"}),
            json!({"fieldname": "amount", "fieldtype": "Int", "label": "Amount", "non_negative": 1}),
            json!({"fieldname": "items", "fieldtype": "Table", "label": "Items", "options": "M5 Order Item"}),
            json!({"fieldname": "amended_from", "fieldtype": "Link", "label": "Amended From",
                "options": "M5 Order", "no_copy": 1, "read_only": 1}),
        ];
        let perms = [
            json!({"role": "M5 Clerk", "read": 1, "write": 1, "create": 1, "submit": 1,
            "cancel": 1, "delete": 1}),
        ];
        let obj = |v: &Value| v.as_object().unwrap().clone();
        DocMeta::from_rows(
            &obj(&dt),
            &fields.iter().map(obj).collect::<Vec<_>>(),
            &perms.iter().map(obj).collect::<Vec<_>>(),
        )
    }

    pub fn m5_item() -> DocMeta {
        let dt =
            json!({"name": "M5 Order Item", "module": "QA M5", "autoname": "hash", "istable": 1});
        let fields = [
            json!({"fieldname": "item", "fieldtype": "Data", "label": "Item", "reqd": 1}),
            json!({"fieldname": "qty", "fieldtype": "Int", "label": "Qty"}),
        ];
        let obj = |v: &Value| v.as_object().unwrap().clone();
        DocMeta::from_rows(&obj(&dt), &fields.iter().map(obj).collect::<Vec<_>>(), &[])
    }

    #[test]
    fn doc_valid_fields_are_default_then_data_then_parent_links() {
        assert_eq!(
            m5_order().valid_fields(),
            [
                "name",
                "owner",
                "creation",
                "modified",
                "modified_by",
                "docstatus",
                "idx",
                "title",
                "party",
                "amount",
                "amended_from"
            ]
        );
        let item = m5_item().valid_fields();
        assert_eq!(
            &item[7..],
            ["item", "qty", "parent", "parentfield", "parenttype"]
        );
    }

    #[test]
    fn doc_meta_field_lists() {
        let meta = m5_order();
        assert_eq!(
            meta.table_fields(false)[0].options.as_deref(),
            Some("M5 Order Item")
        );
        let links: Vec<_> = meta
            .link_fields_to_validate()
            .iter()
            .map(|f| f.fieldname.clone())
            .collect();
        assert_eq!(links, ["party", "amended_from"]);
        assert!(meta.high_permlevel_fields().is_empty());
        assert!(!meta.has_global_search_fields());
        assert_eq!(meta.label("amount"), "Amount");
        assert_eq!(meta.label("owner"), "Created By");
        let once: Vec<_> = meta
            .set_only_once_fields()
            .into_iter()
            .map(|f| f.fieldname)
            .collect();
        assert_eq!(once, ["creation", "owner"]);
        assert!(meta.permissions[0].has("submit"));
    }
}
