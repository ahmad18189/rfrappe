//! Validation kernels of `Document._validate` (M5). Each returns what stock would raise, as data;
//! the PyO3 layer raises it with stock's exception class. Sources are in
//! `frappe:frappe/model/document.py`, cited per function.

use crate::meta::{DocField, DocMeta, Values};
use crate::value::{bold, strip_html, Val};

/// Where a document sits: a child row has a `parentfield` and reports its row number.
#[derive(Clone, Copy, Debug)]
pub struct Row<'a> {
    pub doctype: &'a str,
    /// `self.get("parentfield")` is truthy.
    pub is_child_row: bool,
    pub idx: &'a Val,
}

/// `frappe._(text, context=context)`, given by the caller: a message is put together only when it
/// is raised, in the language of the request.
pub type Translate<'a> = &'a dyn Fn(&str, Option<&str>) -> String;

/// `str.format` for the numbered fields of a (translated) message.
pub fn fill(template: &str, args: &[&str]) -> String {
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(start) = rest.find('{') {
        out.push_str(&rest[..start]);
        rest = &rest[start..];
        let field = rest.find('}').and_then(|end| {
            let index: usize = rest[1..end].parse().ok()?;
            Some((args.get(index)?, end))
        });
        match field {
            Some((arg, end)) => {
                out.push_str(arg);
                rest = &rest[end + 1..];
            }
            None => {
                out.push('{');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// `_(df.label, context=df.parent)`.
fn label_of(meta: &DocMeta, df: &DocField, say: Translate) -> String {
    say(df.label(), Some(&meta.name))
}

/// `_get_missing_mandatory_fields` (`frappe:frappe/model/document.py:3063-3107`): `(fieldname,
/// message)` for each required field without content, then `parent` and `parenttype` of a child.
pub fn missing_mandatory(
    meta: &DocMeta,
    values: &dyn Values,
    row: Row,
    say: Translate,
) -> Vec<(String, String)> {
    let msg = |df: Option<&DocField>, label: &str| -> String {
        let label_text = say(label, df.map(|_| meta.name.as_str()));
        if df.is_some_and(DocField::is_table) {
            fill(
                &say("Error: Data missing in table {0}", None),
                &[&label_text],
            )
        } else if row.is_child_row {
            fill(
                &say("Error: {0} Row #{1}: Value missing for: {2}", None),
                &[
                    &bold(&say(row.doctype, None)),
                    &row.idx.cstr_py(),
                    &label_text,
                ],
            )
        } else {
            // `_(df.parent)`: the DocType, or None for the synthetic parent fields.
            let parent = if df.is_some() {
                say(&meta.name, None)
            } else {
                "None".into()
            };
            fill(
                &say("Error: Value missing for {0}: {1}", None),
                &[&parent, &label_text],
            )
        }
    };
    let mut missing = Vec::new();
    for df in meta.fields.iter().filter(|f| f.reqd) {
        let value = values.get(&df.fieldname);
        let empty = matches!(value, Val::Null | Val::List(0));
        if empty || !has_content(df, &value) {
            missing.push((df.fieldname.clone(), msg(Some(df), df.label())));
        }
    }
    if meta.istable {
        for fieldname in ["parent", "parenttype"] {
            if !values.get(fieldname).truthy() {
                missing.push((fieldname.into(), msg(None, fieldname)));
            }
        }
    }
    missing
}

fn has_content(df: &DocField, value: &Val) -> bool {
    let text = value.cstr();
    let has_text = !strip_html(&text).trim().is_empty();
    let has_text_or_img = has_text || text.contains("<img");
    match df.fieldtype.as_str() {
        "Text Editor" if has_text_or_img => true,
        "Code" if df.options.as_deref() == Some("HTML") && has_text_or_img => true,
        "Check" => true,
        _ => has_text,
    }
}

/// The `MandatoryError` text (`frappe:frappe/model/document.py:1487-1491`).
pub fn mandatory_error(doctype: &str, name: &Val, missing: &[(String, String)]) -> String {
    let fields: Vec<&str> = missing.iter().map(|(f, _)| f.as_str()).collect();
    format!("[{doctype}, {}]: {}", name.cstr_py(), fields.join(", "))
}

/// `_validate_non_negative` (`frappe:frappe/model/document.py:1106-1126`): the message of the first
/// negative field, if any.
pub fn non_negative(
    meta: &DocMeta,
    values: &dyn Values,
    row: Row,
    say: Translate,
) -> Option<String> {
    let types = ["Int", "Float", "Currency", "Percent"];
    meta.fields
        .iter()
        .filter(|f| f.non_negative && types.contains(&f.fieldtype.as_str()))
        .find(|f| values.get(&f.fieldname).flt() < 0.0)
        .map(|df| {
            let label = bold(&label_of(meta, df, say));
            if row.is_child_row {
                format!(
                    "{} {} #{}: {} {label}",
                    bold(&say(row.doctype, None)),
                    say("Row", None),
                    row.idx.cstr_py(),
                    say("Value cannot be negative for", None),
                )
            } else {
                fill(
                    &say("Value cannot be negative for {0}: {1}", None),
                    &[&say(&meta.name, None), &label],
                )
            }
        })
}

/// `max_positive_value` (`frappe:frappe/model/document.py`, module constant).
fn max_positive(column: &str) -> i64 {
    match column {
        "smallint" => (1 << 15) - 1,
        "bigint" => i64::MAX,
        _ => (1 << 31) - 1,
    }
}

/// `_validate_length` (`frappe:frappe/model/document.py:3332-3365`) over `(fieldname, value)` of
/// `get_valid_dict(ignore_virtual=True)`: the first field too long, with the limit.
pub fn too_long<'a>(
    meta: &DocMeta,
    valid: impl IntoIterator<Item = (&'a str, &'a Val)>,
) -> Option<(String, i64)> {
    for (fieldname, value) in valid {
        let Some(df) = meta.field(fieldname) else {
            continue;
        };
        if df.fieldtype == "Check" {
            continue;
        }
        let Some((column, default_len)) = DocMeta::column_type(&df.fieldtype) else {
            continue;
        };
        if column == "varchar" {
            let max = if df.length != 0 {
                df.length
            } else {
                Val::Str(default_len.into()).cint()
            };
            if value.cstr().chars().count() as i64 > max {
                return Some((fieldname.into(), max));
            }
        } else if matches!(column, "int" | "bigint" | "smallint") {
            let column = if df.length > 11 { "bigint" } else { column };
            let max = max_positive(column);
            if value.cint().unsigned_abs() > max as u64 {
                return Some((fieldname.into(), max));
            }
        }
    }
    None
}

/// The `CharacterLengthExceededError` text (`frappe:frappe/model/document.py:3378-3392`).
pub fn too_long_message(
    meta: &DocMeta,
    row: Row,
    name: &Val,
    fieldname: &str,
    max: i64,
    value: &str,
    say: Translate,
) -> String {
    let doctype = say(row.doctype, None);
    let reference = if row.is_child_row {
        fill(&say("{0}, Row {1}", None), &[&doctype, &row.idx.cstr_py()])
    } else {
        format!("{doctype} {}", name.cstr_py())
    };
    let label = say(&meta.label(fieldname), Some(&meta.name));
    fill(
        &say(
            "{0}: '{1}' ({3}) will get truncated, as max characters allowed is {2}",
            None,
        ),
        &[&reference, &bold(&label), &max.to_string(), value],
    )
}

/// One Select field `_validate_selects` checks (`frappe:frappe/model/document.py:3232-3260`):
/// `Ok(stripped)` to store, or the `ValidationError` text.
pub fn select_value(
    meta: &DocMeta,
    df: &DocField,
    value: &Val,
    row: Row,
    in_test: bool,
    say: Translate,
) -> Option<Result<String, String>> {
    let options = df.options.as_deref()?;
    if df.fieldname == "naming_series" || !value.truthy() || options.is_empty() {
        return None;
    }
    if matches!(options, "[Select]" | "Loading...") {
        return None;
    }
    let options: Vec<&str> = options.split('\n').collect();
    let stripped = value.cstr().trim().to_string();
    if options.contains(&stripped.as_str()) || (in_test && stripped.starts_with("_T-")) {
        return Some(Ok(stripped));
    }
    let prefix = if row.is_child_row {
        fill(&say("Row #{0}:", None), &[&row.idx.cstr_py()])
    } else {
        String::new()
    };
    let options: Vec<String> = options.iter().map(|o| say(o, None)).collect();
    Some(Err(fill(
        &say(
            "{0} {1} cannot be \"{2}\". It should be one of \"{3}\"",
            None,
        ),
        &[
            &prefix,
            &say(&meta.label(&df.fieldname), None),
            &stripped,
            &options.join("\", \""),
        ],
    )))
}

/// The text `get_invalid_links` reports for a link (`frappe:frappe/model/document.py:3114-3119`).
pub fn link_message(
    meta: &DocMeta,
    df: &DocField,
    docname: &str,
    row: Row,
    say: Translate,
) -> String {
    let label = label_of(meta, df, say);
    if row.is_child_row {
        let word = say("Row", None);
        format!("{word} #{}: {label}: {docname}", row.idx.cstr_py())
    } else {
        format!("{label}: {docname}")
    }
}

impl Val {
    /// `str(value)` for a value Python formats into a message (None is "None").
    pub fn cstr_py(&self) -> String {
        match self {
            Val::Null => "None".into(),
            other => other.cstr(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::meta::tests::{m5_item, m5_order};
    use std::collections::BTreeMap;

    fn vals(pairs: &[(&str, Val)]) -> BTreeMap<String, Val> {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.clone()))
            .collect()
    }

    /// The source texts themselves, as for an English request.
    const EN: Translate = &|text, _| text.to_string();

    #[test]
    fn messages_are_filled_after_translation() {
        assert_eq!(
            fill("{1} vor {0} {x} {2}", &["a", "{0}"]),
            "{0} vor a {x} {2}"
        );
        let order = m5_order();
        let say: Translate = &|text, context| match (text, context) {
            ("Row", None) => "Zeile".into(),
            ("Party", Some("M5 Order")) => "Partei".into(),
            _ => text.to_string(),
        };
        let row = Row {
            is_child_row: true,
            idx: &Val::Int(2),
            ..PARENT
        };
        let party = order.field("party").unwrap();
        assert_eq!(
            link_message(&order, party, "nobody", row, say),
            "Zeile #2: Partei: nobody"
        );
    }

    const PARENT: Row = Row {
        doctype: "M5 Order",
        is_child_row: false,
        idx: &Val::Int(0),
    };

    #[test]
    fn doc_mandatory_collects_parent_and_child_messages() {
        let order = m5_order();
        let got = missing_mandatory(
            &order,
            &vals(&[("title", Val::Str("  ".into()))]),
            PARENT,
            EN,
        );
        assert_eq!(
            got,
            [(
                "title".into(),
                "Error: Value missing for M5 Order: Title".into()
            )]
        );
        let item = m5_item();
        let row = Row {
            doctype: "M5 Order Item",
            is_child_row: true,
            idx: &Val::Int(1),
        };
        let child = vals(&[
            ("item", Val::Str(String::new())),
            ("parent", Val::Str("O-3".into())),
            ("parenttype", Val::Str("M5 Order".into())),
        ]);
        assert_eq!(
            missing_mandatory(&item, &child, row, EN),
            [(
                "item".into(),
                "Error: <strong>M5 Order Item</strong> Row #1: Value missing for: Item".into()
            )]
        );
        assert_eq!(
            mandatory_error(
                "M5 Order",
                &Val::Str("O-3".into()),
                &[("item".into(), String::new())]
            ),
            "[M5 Order, O-3]: item"
        );
        let html_only = vals(&[("title", Val::Str("<p></p>".into()))]);
        assert_eq!(missing_mandatory(&order, &html_only, PARENT, EN).len(), 1);
    }

    #[test]
    fn doc_non_negative_message_matches_stock() {
        let order = m5_order();
        assert_eq!(
            non_negative(&order, &vals(&[("amount", Val::Int(-1))]), PARENT, EN).as_deref(),
            Some("Value cannot be negative for M5 Order: <strong>Amount</strong>")
        );
        assert_eq!(
            non_negative(&order, &vals(&[("amount", Val::Int(0))]), PARENT, EN),
            None
        );
    }

    #[test]
    fn doc_length_limits_varchar_and_int() {
        let order = m5_order();
        let long = Val::Str("x".repeat(141));
        assert_eq!(
            too_long(&order, [("title", &long)]),
            Some(("title".into(), 140))
        );
        let ok = Val::Str("é".repeat(140));
        assert_eq!(
            too_long(&order, [("title", &ok)]),
            None,
            "characters, not bytes"
        );
        let big = Val::Int(1 << 31);
        assert_eq!(
            too_long(&order, [("amount", &big)]),
            Some(("amount".into(), (1 << 31) - 1))
        );
        assert_eq!(
            too_long(&order, [("owner", &long)]),
            None,
            "standard fields are skipped"
        );
    }

    #[test]
    fn doc_select_and_link_messages() {
        let mut order = m5_order();
        order.fields.push(DocField {
            fieldname: "status".into(),
            fieldtype: "Select".into(),
            label: Some("Status".into()),
            options: Some("Open\nClosed".into()),
            ..Default::default()
        });
        let df = order.field("status").unwrap().clone();
        assert_eq!(
            select_value(&order, &df, &Val::Str(" Open ".into()), PARENT, false, EN),
            Some(Ok("Open".into()))
        );
        assert_eq!(
            select_value(&order, &df, &Val::Str("X".into()), PARENT, false, EN),
            Some(Err(
                " Status cannot be \"X\". It should be one of \"Open\", \"Closed\"".into()
            ))
        );
        assert_eq!(
            select_value(&order, &df, &Val::Null, PARENT, false, EN),
            None
        );
        let party = order.field("party").unwrap();
        assert_eq!(
            link_message(&order, party, "nobody@example.com", PARENT, EN),
            "Party: nobody@example.com"
        );
    }
}
