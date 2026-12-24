//! DocType to table schema, MariaDB (BOT-02, M4).
//!
//! A pure translation of stock's table builder: a DocType's definition in, SQL out. The database
//! side (what exists, running the SQL) is the caller's. Reference:
//! `frappe:frappe/database/schema.py:23-262,417-473` (columns, definitions),
//! `frappe:frappe/database/mariadb/schema.py:10-73` (CREATE TABLE), `:75-200` (ALTER),
//! `frappe:frappe/database/mariadb/mysqlclient.py:209-247` (type map).

use serde_json::Value;

pub const VARCHAR_LEN: i64 = 140;
/// `frappe:frappe/database/database.py:96-99`.
pub const OPTIONAL_COLUMNS: [&str; 4] = ["_user_tags", "_comments", "_assign", "_liked_by"];
pub const DEFAULT_SHORTCUTS: [&str; 7] = [
    "_Login",
    "__user",
    "_Full Name",
    "Today",
    "__today",
    "now",
    "Now",
];
pub const DEFAULT_COLUMNS: [&str; 7] = [
    "name",
    "creation",
    "modified",
    "modified_by",
    "owner",
    "docstatus",
    "idx",
];
/// `frappe:frappe/model/__init__.py:53-66`.
pub const NO_VALUE_FIELDS: [&str; 12] = [
    "Section Break",
    "Column Break",
    "Tab Break",
    "Attachment Gallery",
    "HTML",
    "Table",
    "Table MultiSelect",
    "Button",
    "Image",
    "Fold",
    "Heading",
    "Vue Component",
];
/// `frappe:frappe/database/schema.py:184`.
const NOT_NULL_TYPES: [&str; 5] = ["Check", "Int", "Currency", "Float", "Percent"];
/// `frappe:frappe/database/schema.py:13-15`.
const CONFIGURABLE_DECIMAL_TYPES: [&str; 3] = ["Currency", "Float", "Percent"];
const DEFAULT_DECIMAL_LENGTH: i64 = 21;
const DEFAULT_DECIMAL_PRECISION: i64 = 9;

/// The type map, `frappe:frappe/database/mariadb/mysqlclient.py:211-246`.
pub fn type_map(fieldtype: &str) -> Option<(&'static str, &'static str)> {
    Some(match fieldtype {
        "Currency" | "Float" | "Percent" | "Duration" => ("decimal", "21,9"),
        "Int" => ("int", "11"),
        "Long Int" => ("bigint", "20"),
        "Check" => ("tinyint", "4"),
        "Small Text" | "Text" | "Password" | "Attach" | "Attach Image" => ("text", ""),
        "Long Text" | "Code" | "Text Editor" | "Markdown Editor" | "HTML Editor" | "Signature"
        | "Barcode" | "Geolocation" => ("longtext", ""),
        "Date" => ("date", ""),
        "Datetime" => ("datetime", "6"),
        "Time" => ("time", "6"),
        "Data" | "Link" | "Dynamic Link" | "Select" | "Read Only" | "Color" | "Icon" | "Phone"
        | "Autocomplete" => ("varchar", "140"),
        "Rating" => ("decimal", "3,2"),
        "JSON" => ("json", ""),
        _ => return None,
    })
}

/// Python's `cint` on a JSON value: numbers, numeric strings, else 0.
pub fn cint(value: Option<&Value>) -> i64 {
    match value {
        Some(Value::Number(n)) => n
            .as_i64()
            .unwrap_or_else(|| n.as_f64().unwrap_or(0.0) as i64),
        Some(Value::Bool(b)) => *b as i64,
        Some(Value::String(s)) => cint_str(s),
        _ => 0,
    }
}

fn cint_str(s: &str) -> i64 {
    let s = s.trim();
    s.parse::<i64>()
        .unwrap_or_else(|_| s.parse::<f64>().map(|f| f as i64).unwrap_or(0))
}

fn flt_str(s: Option<&str>) -> f64 {
    s.and_then(|s| s.trim().replace(',', "").parse::<f64>().ok())
        .unwrap_or(0.0)
}

/// Python's `repr(float)` for the values a default can take.
fn py_float(f: f64) -> String {
    if f.fract() == 0.0 && f.abs() < 1e16 {
        format!("{f:.1}")
    } else {
        format!("{f}")
    }
}

fn text(value: Option<&Value>) -> Option<String> {
    match value? {
        Value::Null => None,
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some((*b as i64).to_string()),
        other => Some(other.to_string()),
    }
}

/// One DocField, as Meta gives it to the table builder after it was stored and read back: absent
/// integer properties are 0, absent text is None.
#[derive(Clone, Debug, PartialEq)]
pub struct Field {
    pub fieldname: String,
    pub fieldtype: String,
    pub length: i64,
    pub default: Option<String>,
    pub search_index: bool,
    pub options: Option<String>,
    pub unique: bool,
    pub precision: Option<String>,
    /// None for the optional columns stock adds without a DocField (`schema.py:88-93`).
    pub not_nullable: Option<bool>,
}

impl Field {
    fn text_column(fieldname: &str) -> Self {
        Field {
            fieldname: fieldname.into(),
            fieldtype: "Text".into(),
            length: 0,
            default: None,
            search_index: false,
            options: None,
            unique: false,
            precision: None,
            not_nullable: None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct DocType {
    pub name: String,
    pub istable: bool,
    pub issingle: bool,
    pub is_virtual: bool,
    pub autoname: String,
    pub engine: String,
    pub row_format: String,
    pub sort_field: String,
    /// Columns in table order, as `DBTable.get_columns_from_docfields` builds them.
    pub columns: Vec<Field>,
}

impl DocType {
    /// From a DocType's JSON file. `frappe:frappe/database/schema.py:81-111`. Fields come in
    /// `field_order` order, the rest after it in file order, as `DocType.prepare_for_import`
    /// stores them (`frappe:frappe/core/doctype/doctype/doctype.py:889-909`).
    pub fn from_json(doc: &Value) -> Option<Self> {
        if doc.get("doctype")?.as_str()? != "DocType" {
            return None;
        }
        let get = |key: &str| doc.get(key);
        let string = |key: &str| text(get(key)).unwrap_or_default();
        let istable = cint(get("istable")) != 0;
        let mut columns: Vec<Field> = Vec::new();
        let mut push = |field: Field| {
            // Stock keys columns by fieldname in a dict: a repeat replaces the value and keeps
            // the first position.
            if let Some(existing) = columns.iter_mut().find(|c| c.fieldname == field.fieldname) {
                *existing = field;
            } else {
                columns.push(field);
            }
        };
        for df in ordered_fields(doc) {
            let fieldtype = text(df.get("fieldtype")).unwrap_or_default();
            if NO_VALUE_FIELDS.contains(&fieldtype.as_str()) || cint(df.get("is_virtual")) != 0 {
                continue;
            }
            let Some(fieldname) = text(df.get("fieldname")) else {
                continue;
            };
            push(Field {
                fieldname,
                fieldtype,
                length: cint(df.get("length")),
                default: text(df.get("default")),
                search_index: cint(df.get("search_index")) != 0,
                options: text(df.get("options")),
                unique: cint(df.get("unique")) != 0,
                precision: text(df.get("precision")),
                not_nullable: Some(cint(df.get("not_nullable")) != 0),
            });
        }
        if !istable {
            for name in OPTIONAL_COLUMNS {
                push(Field::text_column(name));
            }
            if cint(get("track_seen")) != 0 {
                push(Field::text_column("_seen"));
            }
        }
        let sort_field = match string("sort_field") {
            s if s.is_empty() => "creation".to_string(),
            s => s,
        };
        Some(DocType {
            name: string("name"),
            istable,
            issingle: cint(get("issingle")) != 0,
            is_virtual: cint(get("is_virtual")) != 0,
            autoname: string("autoname"),
            engine: string("engine"),
            row_format: string("row_format"),
            sort_field,
            columns,
        })
    }

    pub fn table_name(&self) -> String {
        format!("tab{}", self.name)
    }

    /// Single and virtual DocTypes have no table (`frappe:frappe/database/schema.py:45-48`,
    /// `updatedb` skips singles).
    pub fn has_table(&self) -> bool {
        !self.issingle && !self.is_virtual
    }
}

/// `prepare_for_import`: the first field of each name in `field_order`, then the fields left.
pub fn ordered_fields(doc: &Value) -> Vec<&Value> {
    let fields: Vec<&Value> = doc
        .get("fields")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .collect();
    let name = |f: &Value| text(f.get("fieldname")).unwrap_or_default();
    let order: Vec<String> = doc
        .get("field_order")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|v| text(Some(v)))
        .collect();
    if order.is_empty() {
        return fields;
    }
    let mut remaining: Vec<String> = fields.iter().map(|f| name(f)).collect();
    let mut out = Vec::new();
    for fieldname in &order {
        if let Some(f) = fields.iter().find(|f| &name(f) == fieldname) {
            out.push(*f);
            if let Some(i) = remaining.iter().position(|r| r == fieldname) {
                remaining.remove(i);
            }
        }
    }
    for fieldname in remaining {
        out.push(fields.iter().find(|f| name(f) == fieldname).unwrap());
    }
    out
}

/// `frappe.db.escape`: MySQLdb's `escape_string`, then backticks, then `%` doubled, then quoted
/// (`frappe:frappe/database/mariadb/mysqlclient.py:274-287`). The doubled `%` reaches the
/// database as is, because DDL runs without parameters.
pub fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('\'');
    for c in s.chars() {
        match c {
            '\0' => out.push_str("\\0"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\\' => out.push_str("\\\\"),
            '\'' => out.push_str("\\'"),
            '"' => out.push_str("\\\""),
            '\x1a' => out.push_str("\\Z"),
            '`' => out.push_str("\\`"),
            '%' => out.push_str("%%"),
            c => out.push(c),
        }
    }
    out.push('\'');
    out
}

/// `get_definition`, `frappe:frappe/database/schema.py:417-473`. `uuid_link` answers whether
/// a Link's target already exists and is named by UUID.
pub fn column_type(field: &Field, uuid_link: &dyn Fn(&str) -> bool) -> Option<String> {
    let fieldtype = field.fieldtype.as_str();
    let mut d = type_map(fieldtype);
    if fieldtype == "Link" {
        if let Some(target) = field.options.as_deref().filter(|o| !o.is_empty()) {
            if uuid_link(target) {
                d = Some(("uuid", ""));
            }
        }
    }
    let (mut coltype, size) = d?;
    let mut size = size.to_string();
    if fieldtype == "Int" && field.length > 11 {
        (coltype, size) = ("bigint", "20".into());
    }
    let length = field.length;
    if !size.is_empty() {
        if CONFIGURABLE_DECIMAL_TYPES.contains(&fieldtype) {
            let width = if length != 0 {
                length
            } else {
                DEFAULT_DECIMAL_LENGTH
            };
            let set = field.precision.as_deref().is_some_and(|p| !p.is_empty());
            let mut precision = if set {
                cint_str(field.precision.as_deref().unwrap())
            } else {
                DEFAULT_DECIMAL_PRECISION
            };
            if length == 0 {
                precision = precision.max(DEFAULT_DECIMAL_PRECISION);
            }
            if precision > width {
                precision = width;
            }
            size = format!("{width},{precision}");
        }
        if length != 0 {
            if coltype == "varchar" {
                size = length.max(64).to_string();
            } else if coltype == "int" && length < 11 {
                size = length.to_string();
            }
        }
    }
    Some(if size.is_empty() {
        coltype.to_string()
    } else {
        format!("{coltype}({size})")
    })
}

/// `DbColumn.get_definition`, `frappe:frappe/database/schema.py:212-262`.
pub fn column_definition(
    field: &Field,
    for_modification: bool,
    uuid_link: &dyn Fn(&str) -> bool,
) -> Option<String> {
    let mut def = column_type(field, uuid_link)?;
    let fieldtype = field.fieldtype.as_str();
    let mut null = !NOT_NULL_TYPES.contains(&fieldtype);
    let mut default: Option<String> = None;
    let given = field.default.as_deref();
    if matches!(fieldtype, "Check" | "Int") {
        default = Some(given.map(cint_str).unwrap_or(0).to_string());
    } else if CONFIGURABLE_DECIMAL_TYPES.contains(&fieldtype) {
        default = Some(py_float(flt_str(given)));
    } else if let Some(value) =
        given.filter(|v| !v.is_empty() && !DEFAULT_SHORTCUTS.contains(v) && !v.starts_with(':'))
    {
        default = Some(escape(value));
    }
    if field.not_nullable == Some(true) && null {
        if default.is_none() {
            default = not_null_default(fieldtype);
        }
        null = false;
    }
    let unique = field.unique && !for_modification && def != "text" && def != "longtext";
    if !null {
        def.push_str(" NOT NULL");
    }
    if let Some(default) = default {
        def.push_str(" DEFAULT ");
        def.push_str(&default);
    }
    if unique {
        def.push_str(" UNIQUE");
    }
    Some(def)
}

/// `get_not_null_defaults`, escaped as stock does: `frappe:frappe/utils/defaults.py:4-46`.
fn not_null_default(fieldtype: &str) -> Option<String> {
    match fieldtype.replace(' ', "").as_str() {
        "Check" | "Currency" | "Duration" | "Float" | "Int" | "Percent" | "Rating" => {
            Some("0".into())
        }
        "Table" | "TableMultiSelect" => None,
        _ => Some("''".into()),
    }
}

fn is_text(def: &str) -> bool {
    def == "text" || def == "longtext"
}

/// What to run for a DocType whose table does not exist yet: sequences first, then the table.
/// `frappe:frappe/database/mariadb/schema.py:10-73`.
pub fn create_table(dt: &DocType, uuid_link: &dyn Fn(&str) -> bool) -> Vec<String> {
    let mut sql = Vec::new();
    let mut extra = Vec::new();
    for col in &dt.columns {
        if DEFAULT_COLUMNS.contains(&col.fieldname.as_str()) {
            continue;
        }
        if let Some(def) = column_definition(col, false, uuid_link) {
            extra.push(format!("`{}` {}", col.fieldname, def));
        }
    }
    for col in &dt.columns {
        if col.search_index && !col.unique {
            if let Some((t, _)) = type_map(&col.fieldtype) {
                if !is_text(t) {
                    extra.push(format!("index `{0}`(`{0}`)", col.fieldname));
                }
            }
        }
    }
    let v = VARCHAR_LEN;
    if dt.istable {
        extra.push(format!("parent varchar({v})"));
        extra.push(format!("parentfield varchar({v})"));
        extra.push(format!("parenttype varchar({v})"));
        extra.push("index parent(parent)".into());
    } else {
        extra.push("index creation(creation)".into());
        if dt.sort_field == "modified" {
            extra.push("index modified(modified)".into());
        }
    }
    let mut name_column = format!("name varchar({v}) primary key");
    if dt.autoname == "autoincrement" {
        sql.push(format!(
            "create sequence if not exists {} nocache nocycle",
            sequence_name(&dt.name)
        ));
        name_column = "name bigint primary key".into();
    } else if dt.autoname == "UUID" {
        name_column = "name uuid primary key".into();
    }
    let engine = if dt.engine.is_empty() {
        "InnoDB"
    } else {
        &dt.engine
    };
    let row_format = if dt.row_format.is_empty() {
        "DYNAMIC".to_string()
    } else {
        dt.row_format.to_uppercase()
    };
    sql.push(format!(
        "create table `{}` (\n\t{name_column},\n\tcreation datetime(6),\n\tmodified datetime(6),\n\tmodified_by varchar({v}),\n\t\
         owner varchar({v}),\n\tdocstatus tinyint not null default '0',\n\tidx int not null default '0',\n\t{})\n\t\
         ENGINE={engine}\n\tROW_FORMAT={row_format}\n\tCHARACTER SET=utf8mb4\n\tCOLLATE=utf8mb4_unicode_ci",
        dt.table_name(),
        extra.join(",\n\t")
    ));
    sql
}

/// `scrub(doctype + "_id_seq")`, `frappe:frappe/database/sequence.py:41`.
pub fn sequence_name(doctype: &str) -> String {
    format!("{}_id_seq", doctype)
        .replace(' ', "_")
        .replace('-', "_")
        .to_lowercase()
}

/// A column as `get_table_columns_description` reports it
/// (`frappe:frappe/database/mariadb/mysqlclient.py`, `information_schema.columns`).
#[derive(Clone, Debug, Default)]
pub struct CurrentColumn {
    pub name: String,
    pub column_type: String,
    pub default: Option<String>,
    pub index: bool,
    pub unique: bool,
    pub not_nullable: bool,
    pub is_generated: bool,
}

/// What the ALTER reads from the database besides the columns.
pub trait TableState {
    /// A non-unique index whose first column is this one (`get_column_index(.., unique=False)`).
    fn has_plain_index(&self, column: &str) -> bool;
    /// The name of the non-unique index on this column, for a DROP.
    fn plain_index_name(&self, column: &str) -> Option<String>;
    fn unique_index_name(&self, column: &str) -> Option<String>;
    /// Names of non-unique indexes, any case.
    fn plain_index_names(&self) -> Vec<String>;
}

/// The ALTER statements for a table that exists: `MariaDBTable.alter` and
/// `DbColumn.build_for_alter_table`, `frappe:frappe/database/mariadb/schema.py:75-200` and
/// `frappe:frappe/database/schema.py:263-321`. Covers a fresh install: no data, so no
/// truncation checks, no null back-fill and no primary-key change.
pub fn alter_table(
    dt: &DocType,
    current: &[CurrentColumn],
    state: &dyn TableState,
    uuid_link: &dyn Fn(&str) -> bool,
) -> Vec<String> {
    let lookup = |name: &str| current.iter().find(|c| c.name.eq_ignore_ascii_case(name));
    let (mut add_column, mut change_type, mut set_default, mut change_nullability) =
        (vec![], vec![], vec![], vec![]);
    let (mut add_unique, mut add_index, mut drop_unique, mut drop_index): (
        Vec<&Field>,
        Vec<&Field>,
        Vec<Field>,
        Vec<&Field>,
    ) = (vec![], vec![], vec![], vec![]);
    for col in &dt.columns {
        let Some(column_type) = column_type(col, uuid_link) else {
            continue;
        };
        let text = is_text(&column_type);
        let Some(cur) = lookup(&col.fieldname) else {
            add_column.push(col);
            if !text {
                if col.unique {
                    add_unique.push(col);
                }
                if col.search_index {
                    add_index.push(col);
                }
            }
            continue;
        };
        if cur.column_type != column_type
            && !(cur.column_type == "longtext" && column_type == "json")
        {
            change_type.push(col);
        }
        if col.unique && !cur.unique && !text {
            add_unique.push(col);
        } else if cur.unique && !col.unique && !text {
            drop_unique.push(col.clone());
        }
        let given = col.default.as_deref();
        if default_changed(col, cur)
            && !given.is_some_and(|g| DEFAULT_SHORTCUTS.contains(&g))
            && !given.unwrap_or("").starts_with(':')
        {
            set_default.push(col);
        }
        if let Some(nn) = col.not_nullable {
            if nn != cur.not_nullable && !NOT_NULL_TYPES.contains(&col.fieldtype.as_str()) {
                change_nullability.push(col);
            }
        }
        if cur.index && !col.search_index && !text {
            drop_index.push(col);
        } else if !cur.index && col.search_index && !text {
            add_index.push(col);
        }
    }
    let table = dt.table_name();
    let add_column_query: Vec<String> = add_column
        .iter()
        .map(|c| {
            format!(
                "ADD COLUMN `{}` {}",
                c.fieldname,
                column_definition(c, false, uuid_link).unwrap()
            )
        })
        .collect();
    let mut modify: Vec<&Field> = Vec::new();
    for c in change_type
        .iter()
        .chain(&set_default)
        .chain(&change_nullability)
    {
        if !modify.iter().any(|m| m.fieldname == c.fieldname) {
            modify.push(c);
        }
    }
    let mut modify_query: Vec<String> = modify
        .iter()
        .map(|c| {
            format!(
                "MODIFY `{}` {}",
                c.fieldname,
                column_definition(c, true, uuid_link).unwrap()
            )
        })
        .collect();
    let mut add_index_query: Vec<String> = add_index
        .iter()
        .filter(|c| !state.has_plain_index(&c.fieldname))
        .map(|c| format!("ADD INDEX `{0}_index`(`{0}`)", c.fieldname))
        .collect();
    if dt.sort_field == "modified" && !state.has_plain_index("modified") {
        add_index_query.push("ADD INDEX `modified`(`modified`)".into());
    }
    // Unique keys of columns that left the DocType.
    for cur in current {
        let name = cur.name.to_lowercase();
        if !dt
            .columns
            .iter()
            .any(|c| c.fieldname.to_lowercase() == name)
            && !DEFAULT_COLUMNS.contains(&name.as_str())
            && !OPTIONAL_COLUMNS.contains(&name.as_str())
            && !cur.is_generated
            && state.unique_index_name(&cur.name).is_some()
        {
            drop_unique.push(Field {
                fieldname: cur.name.clone(),
                fieldtype: cur.column_type.clone(),
                search_index: cur.index,
                not_nullable: Some(cur.not_nullable),
                ..Field::text_column("")
            });
        }
    }
    let mut drop_index_query: Vec<String> = Vec::new();
    for col in drop_index.iter().copied().chain(drop_unique.iter()) {
        if col.fieldname == "name" {
            continue;
        }
        let Some(cur) = lookup(&col.fieldname) else {
            continue;
        };
        if cur.unique != col.unique && !col.unique {
            if let Some(name) = state.unique_index_name(&col.fieldname) {
                drop_index_query.push(format!("DROP INDEX `{name}`"));
            }
        }
        if cur.index != col.search_index && !col.search_index {
            if let Some(name) = state.plain_index_name(&col.fieldname) {
                drop_index_query.push(format!("DROP INDEX `{name}`"));
            }
        }
    }
    let mut seen = Vec::new();
    drop_index_query.retain(|q| {
        let fresh = !seen.contains(q);
        seen.push(q.clone());
        fresh
    });
    let plain: Vec<String> = if add_unique.is_empty() {
        vec![]
    } else {
        state.plain_index_names()
    };
    for col in add_unique {
        let clash = plain
            .iter()
            .find(|n| n.eq_ignore_ascii_case(&col.fieldname));
        match clash {
            Some(name) if !drop_index_query.contains(&format!("DROP INDEX `{name}`")) => {
                modify_query.push(format!(
                    "DROP INDEX `{name}`, ADD UNIQUE INDEX `{0}` (`{0}`)",
                    col.fieldname
                ))
            }
            _ => modify_query.push(format!(
                "ADD UNIQUE INDEX IF NOT EXISTS `{0}` (`{0}`)",
                col.fieldname
            )),
        }
    }
    [
        add_column_query,
        drop_index_query,
        modify_query,
        add_index_query,
    ]
    .into_iter()
    .filter(|parts| !parts.is_empty())
    .map(|parts| format!("ALTER TABLE `{table}` {}", parts.join(", ")))
    .collect()
}

/// `DbColumn.default_changed`, `frappe:frappe/database/schema.py:323-397`.
fn default_changed(col: &Field, cur: &CurrentColumn) -> bool {
    let given = col.default.as_deref();
    if cur.column_type.contains("decimal") {
        let cur_default = cur.default.as_deref().filter(|d| *d != "NULL");
        let empty = |v: Option<&str>| v.is_none_or(str::is_empty);
        return if (empty(cur_default) && empty(given))
            || (flt_str(cur_default) == 0.0 && flt_str(given) == 0.0)
        {
            false
        } else if empty(cur_default) {
            given.unwrap().trim().parse::<f64>().is_ok()
        } else if empty(given) {
            true
        } else {
            match (
                cur_default.unwrap().parse::<f64>(),
                given.unwrap().parse::<f64>(),
            ) {
                (Ok(a), Ok(b)) => a != b,
                _ => true,
            }
        };
    }
    let cur_default: Option<String> = match cur.default.as_deref() {
        None | Some("NULL") => None,
        Some(d) => Some(
            d.trim_start_matches('\'')
                .trim_end_matches('\'')
                .replace("\\\\", "\\"),
        ),
    };
    let fieldtype = col.fieldtype.as_str();
    if matches!(fieldtype, "Int" | "Check") {
        return cur_default.as_deref().map(cint_str).unwrap_or(0)
            != given.map(cint_str).unwrap_or(0);
    }
    if CONFIGURABLE_DECIMAL_TYPES.contains(&fieldtype) {
        return flt_str(cur_default.as_deref()) != flt_str(given);
    }
    if fieldtype == "Time" {
        return normalize_time(cur_default.as_deref()) != normalize_time(given);
    }
    if type_map(fieldtype).is_some_and(|(t, _)| matches!(t, "varchar" | "longtext" | "text")) {
        let new = given.unwrap_or("").to_string();
        let old = if cur.not_nullable {
            cur_default
        } else {
            Some(cur_default.unwrap_or_default())
        };
        return old.as_deref() != Some(new.as_str());
    }
    cur_default.as_deref() != given
}

fn normalize_time(value: Option<&str>) -> Option<String> {
    let value = value.filter(|v| !v.is_empty())?;
    let (clock, micros) = value.split_once('.').unwrap_or((value, "0"));
    let parts: Vec<&str> = clock.split(':').collect();
    if (2..=3).contains(&parts.len()) && parts.iter().all(|p| p.parse::<u32>().is_ok()) {
        let s = if parts.len() == 3 { parts[2] } else { "0" };
        let micros: String = format!("{micros:0<6}").chars().take(6).collect();
        return Some(format!(
            "{:02}:{:02}:{:02}.{}",
            parts[0].parse::<u32>().unwrap(),
            parts[1].parse::<u32>().unwrap(),
            s.parse::<u32>().unwrap(),
            micros
        ));
    }
    Some(value.to_string())
}

/// A key a Frappe controller adds in `on_doctype_update` after its table is synced. Under D8
/// those controllers are rebuilt in Rust; their keys are data.
#[derive(Debug, Clone, Copy)]
pub enum Key {
    /// `frappe.db.add_index`: `ALTER TABLE .. ADD INDEX IF NOT EXISTS name(cols)` if missing.
    Index,
    /// `frappe.db.add_unique`: `alter table .. add unique name(cols)` if missing.
    Unique,
}

/// `(doctype, key, name or None for the stock default, columns)`, in each controller's order.
pub const DOCTYPE_UPDATE_KEYS: &[(&str, Key, Option<&str>, &[&str])] = &[
    // frappe:frappe/automation/doctype/automation_event_subscription/automation_event_subscription.py:34-44
    (
        "Automation Event Subscription",
        Key::Index,
        Some("event_correlation_status"),
        &["event_name", "correlation_key", "status"],
    ),
    (
        "Automation Event Subscription",
        Key::Index,
        Some("event_expiry_status"),
        &["status", "expires_at"],
    ),
    // frappe:frappe/automation/doctype/automation_run/automation_run.py:50-52
    (
        "Automation Run",
        Key::Index,
        None,
        &["automation", "creation"],
    ),
    (
        "Automation Run",
        Key::Index,
        None,
        &["reference_doctype", "reference_name"],
    ),
    // frappe:frappe/automation/doctype/milestone/milestone.py:27-28
    (
        "Milestone",
        Key::Index,
        None,
        &["reference_type", "reference_name"],
    ),
    // frappe:frappe/core/doctype/activity_log/activity_log.py:66-69
    (
        "Activity Log",
        Key::Index,
        None,
        &["reference_doctype", "reference_name"],
    ),
    (
        "Activity Log",
        Key::Index,
        None,
        &["timeline_doctype", "timeline_name"],
    ),
    // frappe:frappe/core/doctype/comment/comment.py:124-125
    (
        "Comment",
        Key::Index,
        None,
        &["reference_doctype", "reference_name"],
    ),
    // frappe:frappe/core/doctype/communication/communication.py:498-506
    (
        "Communication",
        Key::Index,
        None,
        &["status", "communication_type"],
    ),
    ("Communication", Key::Index, None, &["message_id(140)"]),
    (
        "Communication",
        Key::Index,
        Some("comm_ref_type_date_idx"),
        &[
            "reference_doctype",
            "reference_name",
            "communication_date",
            "communication_type",
        ],
    ),
    // frappe:frappe/core/doctype/communication_link/communication_link.py:29-31
    (
        "Communication Link",
        Key::Index,
        None,
        &["link_doctype", "link_name"],
    ),
    (
        "Communication Link",
        Key::Index,
        None,
        &["link_doctype", "link_name", "communication_date", "parent"],
    ),
    // frappe:frappe/core/doctype/defaultvalue/defaultvalue.py:27-38
    (
        "DefaultValue",
        Key::Index,
        Some("defaultvalue_parent_defkey_index"),
        &["parent", "defkey"],
    ),
    (
        "DefaultValue",
        Key::Index,
        Some("defaultvalue_parent_parenttype_index"),
        &["parent", "parenttype"],
    ),
    // frappe:frappe/core/doctype/docshare/docshare.py:95-98
    ("DocShare", Key::Index, None, &["user", "share_doctype"]),
    (
        "DocShare",
        Key::Index,
        None,
        &["share_doctype", "share_name"],
    ),
    // frappe:frappe/core/doctype/dynamic_link/dynamic_link.py:28-29
    (
        "Dynamic Link",
        Key::Index,
        None,
        &["link_doctype", "link_name"],
    ),
    // frappe:frappe/core/doctype/file/file.py:1124-1126
    (
        "File",
        Key::Index,
        None,
        &["attached_to_doctype", "attached_to_name"],
    ),
    ("File", Key::Index, None, &["file_url(100)"]),
    // frappe:frappe/core/doctype/scheduled_job_type/scheduled_job_type.py:318-321
    (
        "Scheduled Job Type",
        Key::Unique,
        Some("unique_scheduled_job"),
        &["frequency", "cron_format", "method"],
    ),
    // frappe:frappe/core/doctype/version/version.py:228-229
    ("Version", Key::Index, None, &["ref_doctype", "docname"]),
    // frappe:frappe/desk/doctype/custom_sidebar/custom_sidebar.py:1177-1186
    (
        "Custom Sidebar",
        Key::Unique,
        Some("unique_sidebar_layer"),
        &["sidebar", "user"],
    ),
    ("Custom Sidebar", Key::Index, None, &["module", "user"]),
    // frappe:frappe/desk/doctype/dock/dock.py:343-352
    (
        "Dock",
        Key::Unique,
        Some("unique_layer_address"),
        &["app", "user", "standard"],
    ),
    // frappe:frappe/desk/doctype/tag_link/tag_link.py:31-32
    (
        "Tag Link",
        Key::Index,
        None,
        &["document_type", "document_name"],
    ),
    // frappe:frappe/desk/doctype/todo/todo.py:145-146
    (
        "ToDo",
        Key::Index,
        None,
        &["reference_type", "reference_name"],
    ),
    // frappe:frappe/email/doctype/email_account/email_account.py:1177-1182
    (
        "Email Account",
        Key::Unique,
        Some("unique_email_account_type"),
        &["email_id", "enable_incoming", "enable_outgoing"],
    ),
    // frappe:frappe/email/doctype/email_queue/email_queue.py:648-652
    (
        "Email Queue",
        Key::Index,
        Some("index_bulk_flush"),
        &["status", "send_after", "priority", "creation"],
    ),
    ("Email Queue", Key::Index, None, &["message_id(140)"]),
    // frappe:frappe/email/doctype/email_queue_recipient/email_queue_recipient.py:39-41
    ("Email Queue Recipient", Key::Index, None, &["modified"]),
    // frappe:frappe/studio/doctype/studio_app_file/studio_app_file.py:53-56
    (
        "Studio App File",
        Key::Unique,
        Some("unique_app_file_path"),
        &["studio_app", "file_path"],
    ),
    // frappe:frappe/workflow/doctype/workflow_action/workflow_action.py:52-56
    (
        "Workflow Action",
        Key::Index,
        None,
        &["reference_name", "reference_doctype", "status"],
    ),
    // after_doctype_insert, the only one: frappe:frappe/email/doctype/email_group_member/email_group_member.py:31-32
    (
        "Email Group Member",
        Key::Unique,
        None,
        &["email_group", "email"],
    ),
    // frappe:frappe/automation/doctype/automation_trigger_queue/automation_trigger_queue.py:66,72
    (
        "Automation Trigger Queue",
        Key::Index,
        Some("drain_scan"),
        &["status", "run_after", "triggered_at"],
    ),
    (
        "Automation Trigger Queue",
        Key::Index,
        Some("pending_lookup"),
        &["automation", "ref_doctype", "ref_name"],
    ),
];

/// The dedup key of Automation Trigger Queue, run before its two indexes above
/// (`frappe:frappe/automation/doctype/automation_trigger_queue/automation_trigger_queue.py:58-61,105-125`,
/// `WAITING_STATES` from `frappe:frappe/automation_engine/queue.py:17`).
pub const TRIGGER_QUEUE_DEDUP: [&str; 2] = [
    "ALTER TABLE `tabAutomation Trigger Queue`\n\t\tADD COLUMN `dedup_key` VARCHAR(420)\n\t\tAS (\n\t\t\tCASE WHEN `status` IN ('Pending', 'Scheduled') AND `resume_run` IS NULL\n\t\t\tTHEN CONCAT_WS(':', `automation`, `ref_doctype`, `ref_name`) END\n\t\t) VIRTUAL",
    "ALTER TABLE `tabAutomation Trigger Queue` ADD UNIQUE INDEX `unique_dedup_key` (`dedup_key`)",
];

/// The tables a Permission Type record adds its Check column to, through a Custom Field
/// (`frappe:frappe/core/doctype/permission_type/permission_type.py:13,64-111`).
pub const PERMISSION_TYPE_TARGETS: [&str; 3] = ["Custom DocPerm", "DocPerm", "DocShare"];

/// The column a Custom Field of type Check gets when it is added: `ADD COLUMN` through
/// `updatedb`, with the same definition rules as a DocField.
pub fn custom_check_column(doctype: &str, fieldname: &str) -> String {
    let field = Field {
        fieldname: fieldname.into(),
        fieldtype: "Check".into(),
        not_nullable: Some(false),
        ..Field::text_column("")
    };
    format!(
        "ALTER TABLE `tab{doctype}` ADD COLUMN `{fieldname}` {}",
        column_definition(&field, false, &|_| false).unwrap()
    )
}

/// Default name for `add_unique` without one: `frappe:frappe/database/mariadb/mysqlclient.py`
/// (`"unique_" + "_".join(fields)`).
pub fn unique_name(columns: &[&str]) -> String {
    format!("unique_{}", columns.join("_"))
}

/// Index name for `add_index` without one: `frappe:frappe/database/database.py:1454-1457`.
pub fn index_name(columns: &[&str]) -> String {
    let joined = columns.join("_") + "_index";
    let mut out = String::new();
    let mut depth = 0;
    for c in joined.chars() {
        match c {
            '(' => depth += 1,
            ')' if depth > 0 => depth -= 1,
            _ if depth == 0 => out.push(c),
            _ => {}
        }
    }
    out
}

/// SQL for one key, given whether it already exists.
pub fn key_sql(doctype: &str, key: Key, name: &str, columns: &[&str]) -> String {
    match key {
        Key::Index => format!(
            "ALTER TABLE `tab{doctype}`\n\t\t\t\tADD INDEX IF NOT EXISTS `{name}`({})",
            columns.join(", ")
        ),
        Key::Unique => format!(
            "alter table `tab{doctype}`\n\t\t\t\t\tadd unique `{name}`({})",
            columns.join(", ")
        ),
    }
}

/// The three tables stock creates with fixed SQL after the bootstrap file
/// (`frappe:frappe/database/mariadb/mysqlclient.py`, `create_auth_table`,
/// `create_global_search_table`, `create_user_settings_table`; called from
/// `frappe:frappe/installer.py:179-181`).
pub const FIXED_TABLES: [&str; 3] = [
    "create table if not exists `__Auth` (\n\t\t\t\t`doctype` VARCHAR(140) NOT NULL,\n\t\t\t\t`name` VARCHAR(255) NOT NULL,\n\t\t\t\t`fieldname` VARCHAR(140) NOT NULL,\n\t\t\t\t`password` TEXT NOT NULL,\n\t\t\t\t`encrypted` TINYINT NOT NULL DEFAULT 0,\n\t\t\t\tPRIMARY KEY (`doctype`, `name`, `fieldname`)\n\t\t\t) ENGINE=InnoDB ROW_FORMAT=DYNAMIC CHARACTER SET=utf8mb4 COLLATE=utf8mb4_unicode_ci",
    "create table __global_search(\n\t\t\t\tdoctype varchar(100),\n\t\t\t\tname varchar(140),\n\t\t\t\ttitle varchar(140),\n\t\t\t\tcontent text,\n\t\t\t\tfulltext(content),\n\t\t\t\troute varchar(140),\n\t\t\t\tpublished TINYINT not null default 0,\n\t\t\t\tunique `doctype_name` (doctype, name))\n\t\t\t\tCOLLATE=utf8mb4_unicode_ci\n\t\t\t\tENGINE=MyISAM\n\t\t\t\tCHARACTER SET=utf8mb4",
    "create table if not exists __UserSettings (\n\t\t\t`user` VARCHAR(180) NOT NULL,\n\t\t\t`doctype` VARCHAR(180) NOT NULL,\n\t\t\t`data` TEXT,\n\t\t\tUNIQUE(user, doctype)\n\t\t\t) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci",
];

/// The record folders `sync_for` walks in each module, in order: `IMPORTABLE_DOCTYPES`
/// (`frappe:frappe/model/sync.py:18-47`), without `doctype` (the DocType sync) and
/// `permission_type` (the Permission Type step), plus the `importable_doctypes` hook, which no
/// app on a Frappe-only site sets. Inside a folder stock takes `os.listdir` order (`:192-200`).
pub const RECORD_FOLDERS: &[&str] = &[
    "page",
    "report",
    "dashboard_chart_source",
    "print_format",
    "web_page",
    "website_theme",
    "web_form",
    "web_template",
    "notification",
    "print_style",
    "workspace",
    "workspace_sidebar",
    "sidebar_item_type",
    "sidebar",
    "onboarding_step",
    "module_onboarding",
    "form_tour",
    "client_script",
    "server_script",
    "custom_field",
    "property_setter",
];
/// The folders walked again at the top of the app (`APP_ROOTED_DOCTYPES`, `:62,153`).
pub const APP_ROOTED_FOLDERS: &[&str] = &["dock", "sidebar"];
/// `AUTOMATIC_ROLES` (`frappe:frappe/permissions.py:33-40`): every DocType's import makes them.
pub const AUTOMATIC_ROLES: &[&str] = &["Guest", "All", "Desk User", "Administrator"];

/// Frappe's `before_install` hook reloads these before `sync_for` runs
/// (`frappe:frappe/utils/install.py:13-22`, called from `frappe:frappe/installer.py:336-339`).
/// The sync then skips them: their `migration_hash` matches the file
/// (`frappe:frappe/modules/import_file.py:139-150`).
pub const BEFORE_INSTALL_DOCTYPES: &[&str] = &[
    "core/doctype/doctype_state",
    "core/doctype/docfield",
    "core/doctype/docperm",
    "core/doctype/doctype_action",
    "core/doctype/doctype_link",
    "desk/doctype/form_tour_step",
    "desk/doctype/form_tour",
    "core/doctype/doctype",
];

/// The DocTypes `sync_for("frappe")` imports first, in order (`frappe:frappe/model/sync.py:83-133`),
/// as paths under the app's package folder. The rest follow module by module.
pub const FIRST_DOCTYPES: &[&str] = &[
    "core/doctype/docfield",
    "core/doctype/docperm",
    "core/doctype/doctype_action",
    "core/doctype/doctype_link",
    "core/doctype/doctype_state",
    "core/doctype/role",
    "core/doctype/has_role",
    "core/doctype/doctype",
    "core/doctype/mcp_access_role",
    "core/doctype/user",
    "core/doctype/docshare",
    "core/doctype/custom_docperm",
    "core/doctype/permission_type",
    "custom/doctype/custom_field",
    "custom/doctype/property_setter",
    "website/doctype/web_form",
    "website/doctype/web_template",
    "website/doctype/web_form_field",
    "website/doctype/portal_menu_item",
    "desk/doctype/number_card",
    "desk/doctype/dashboard_chart",
    "desk/doctype/dashboard",
    "desk/doctype/onboarding_permission",
    "desk/doctype/onboarding_step",
    "desk/doctype/onboarding_step_map",
    "desk/doctype/module_onboarding",
    "desk/doctype/workspace_link",
    "desk/doctype/workspace_chart",
    "desk/doctype/workspace_shortcut",
    "desk/doctype/workspace_quick_list",
    "desk/doctype/workspace_number_card",
    "desk/doctype/workspace_custom_block",
    "desk/doctype/workspace",
    "desk/doctype/workspace_sidebar",
    "desk/doctype/workspace_sidebar_item",
    "desk/doctype/sidebar_item_type",
    "desk/doctype/sidebar_allowed_item_type",
    "desk/doctype/sidebar_item",
    "desk/doctype/sidebar",
];

/// `IMPORTABLE_DOCTYPES` (`frappe:frappe/model/sync.py:18-47`) as DocType paths: `sync_for("frappe")`
/// appends each one not already in its first list (`:136-139`), before the module walk.
pub const IMPORTABLE_DOCTYPES: &[&str] = &[
    "core/doctype/permission_type",
    "core/doctype/doctype",
    "core/doctype/page",
    "core/doctype/report",
    "desk/doctype/dashboard_chart_source",
    "printing/doctype/print_format",
    "website/doctype/web_page",
    "website/doctype/website_theme",
    "website/doctype/web_form",
    "website/doctype/web_template",
    "email/doctype/notification",
    "printing/doctype/print_style",
    "desk/doctype/workspace",
    "desk/doctype/workspace_sidebar",
    "desk/doctype/sidebar_item_type",
    "desk/doctype/sidebar",
    "desk/doctype/onboarding_step",
    "desk/doctype/module_onboarding",
    "desk/doctype/form_tour",
    "custom/doctype/client_script",
    "core/doctype/server_script",
    "custom/doctype/custom_field",
    "custom/doctype/property_setter",
];

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn no_uuid(_: &str) -> bool {
        false
    }

    fn field(fieldtype: &str, extra: Value) -> Field {
        let mut df = json!({"fieldname": "f", "fieldtype": fieldtype});
        df.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        let dt = DocType::from_json(
            &json!({"doctype": "DocType", "name": "T", "istable": 1, "fields": [df]}),
        )
        .unwrap();
        dt.columns[0].clone()
    }

    fn def(fieldtype: &str, extra: Value) -> String {
        column_definition(&field(fieldtype, extra), false, &no_uuid).unwrap()
    }

    #[test]
    fn bot03_a_time_default_with_letters_does_not_end_the_process() {
        let time = |t| normalize_time(Some(t)).unwrap();
        assert_eq!(time("1:02:03.5"), "01:02:03.500000");
        assert_eq!(time("1:02:03.1234567"), "01:02:03.123456");
        assert_eq!(time("1:02:03.12345\u{e9}7"), "01:02:03.12345\u{e9}");
        assert_eq!(time("1:02:03.\u{e9}"), "01:02:03.\u{e9}00000");
    }

    #[test]
    fn definitions_follow_stock_rules() {
        assert_eq!(def("Data", json!({})), "varchar(140)");
        assert_eq!(def("Data", json!({"length": 20})), "varchar(64)");
        assert_eq!(
            def("Data", json!({"default": "Open"})),
            "varchar(140) DEFAULT 'Open'"
        );
        assert_eq!(def("Date", json!({"default": "Today"})), "date");
        assert_eq!(def("Check", json!({})), "tinyint(4) NOT NULL DEFAULT 0");
        assert_eq!(
            def("Check", json!({"default": "1"})),
            "tinyint(4) NOT NULL DEFAULT 1"
        );
        assert_eq!(
            def("Int", json!({"length": 20})),
            "bigint(20) NOT NULL DEFAULT 0"
        );
        assert_eq!(
            def("Currency", json!({})),
            "decimal(21,9) NOT NULL DEFAULT 0.0"
        );
        assert_eq!(
            def("Float", json!({"precision": "2"})),
            "decimal(21,9) NOT NULL DEFAULT 0.0"
        );
        assert_eq!(
            def("Float", json!({"length": 18, "precision": "6"})),
            "decimal(18,6) NOT NULL DEFAULT 0.0"
        );
        assert_eq!(def("Data", json!({"unique": 1})), "varchar(140) UNIQUE");
        assert_eq!(def("Text", json!({"unique": 1})), "text");
        assert_eq!(
            def("Data", json!({"not_nullable": 1})),
            "varchar(140) NOT NULL DEFAULT ''"
        );
        assert_eq!(
            def("Select", json!({"default": "it's 100%"})),
            "varchar(140) DEFAULT 'it\\'s 100%%'"
        );
        assert!(column_definition(&field("Data", json!({})), false, &no_uuid).is_some());
        assert_eq!(
            column_type(&field("Link", json!({"options": "U"})), &|t| t == "U").as_deref(),
            Some("uuid")
        );
    }

    #[test]
    fn no_value_and_virtual_fields_have_no_column() {
        let dt = DocType::from_json(&json!({"doctype": "DocType", "name": "T", "fields": [
            {"fieldname": "s", "fieldtype": "Section Break"},
            {"fieldname": "v", "fieldtype": "Data", "is_virtual": 1},
            {"fieldname": "d", "fieldtype": "Data"}
        ]}))
        .unwrap();
        let names: Vec<&str> = dt.columns.iter().map(|c| c.fieldname.as_str()).collect();
        assert_eq!(
            names,
            ["d", "_user_tags", "_comments", "_assign", "_liked_by"]
        );
    }

    #[test]
    fn create_table_layout() {
        let dt = DocType::from_json(&json!({"doctype": "DocType", "name": "Note Seen", "autoname": "autoincrement",
            "sort_field": "modified", "fields": [{"fieldname": "title", "fieldtype": "Data", "search_index": 1}]}))
        .unwrap();
        let sql = create_table(&dt, &no_uuid);
        assert_eq!(
            sql[0],
            "create sequence if not exists note_seen_id_seq nocache nocycle"
        );
        assert!(sql[1].starts_with("create table `tabNote Seen` (\n\tname bigint primary key,"));
        assert!(sql[1].contains("`title` varchar(140),\n\t`_user_tags` text"));
        assert!(sql[1].contains(
            "index `title`(`title`),\n\tindex creation(creation),\n\tindex modified(modified))"
        ));
        assert!(sql[1].contains("ROW_FORMAT=DYNAMIC"));
    }

    #[test]
    fn field_order_sets_column_order() {
        let dt = DocType::from_json(&json!({"doctype": "DocType", "name": "T", "istable": 1,
            "field_order": ["b", "x", "a"],
            "fields": [{"fieldname": "a", "fieldtype": "Data"}, {"fieldname": "b", "fieldtype": "Data"},
                       {"fieldname": "c", "fieldtype": "Data"}]}))
        .unwrap();
        let names: Vec<&str> = dt.columns.iter().map(|c| c.fieldname.as_str()).collect();
        assert_eq!(names, ["b", "a", "c"]);
        assert_eq!(
            custom_check_column("DocPerm", "impersonate"),
            "ALTER TABLE `tabDocPerm` ADD COLUMN `impersonate` tinyint(4) NOT NULL DEFAULT 0"
        );
    }

    #[test]
    fn index_names() {
        assert_eq!(
            index_name(&["reference_type", "reference_name"]),
            "reference_type_reference_name_index"
        );
        assert_eq!(index_name(&["message_id(140)"]), "message_id_index");
    }
}
