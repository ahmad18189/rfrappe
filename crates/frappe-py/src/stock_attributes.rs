//! BOT-03 batch 1c: what stock's classes have and RFrappe's lack (decision 0008). A script, an
//! expression and a template read a missing attribute as nothing: None, or "undefined". That is right for
//! a name that stock lacks too. For one that stock has, the guards ask here and raise NotImplementedError
//! with the name. The list comes from stock's source (`tools/stock-attributes`); a test compares it.

use crate::imports::Modules;
use pyo3::prelude::*;
use pyo3::types::{PyDict, PyType};
use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Kind {
    Method,
    Value,
}

struct Class {
    bases: Vec<&'static str>,
    names: HashMap<&'static str, Kind>,
}

struct Table {
    classes: HashMap<&'static str, Class>,
    /// every name of every class: most misses end here
    names: HashSet<&'static str>,
}

fn table() -> &'static Table {
    static TABLE: OnceLock<Table> = OnceLock::new();
    TABLE.get_or_init(|| {
        let mut table = Table {
            classes: HashMap::new(),
            names: HashSet::new(),
        };
        for line in include_str!("stock_attributes.txt").lines() {
            let mut parts = line.split('\t');
            let mut part = || parts.next().unwrap_or_default();
            let (path, bases) = (part(), part().split_whitespace().collect());
            let methods = part().split_whitespace().map(|n| (n, Kind::Method));
            let names: HashMap<_, _> = methods
                .chain(part().split_whitespace().map(|n| (n, Kind::Value)))
                .collect();
            table.names.extend(names.keys());
            table.classes.insert(path, Class { bases, names });
        }
        table
    })
}

/// The class of stock that gives `name` to the class at `path`: itself or a base class, in the order
/// Python looks.
fn found(path: &str, name: &str) -> Option<(&'static str, Kind)> {
    let classes = &table().classes;
    let mut open: Vec<&'static str> = classes
        .get_key_value(path)
        .map(|(p, _)| *p)
        .into_iter()
        .collect();
    while let Some(path) = open.pop() {
        let Some(class) = classes.get(path) else {
            continue;
        };
        if let Some(kind) = class.names.get(name) {
            return Some((path, *kind));
        }
        open.extend(class.bases.iter().rev());
    }
    None
}

fn path_of(object: &Bound<'_, PyAny>) -> Option<String> {
    let part = |name: &str| object.getattr(name).ok()?.extract::<String>().ok();
    Some(format!("{}.{}", part("__module__")?, part("__qualname__")?))
}

/// The paths in the list that the object stands for.
fn stands_for(object: &Bound<'_, PyAny>) -> PyResult<Vec<String>> {
    if crate::safe_exec::is_meta_row(object)? {
        let doctype: String = object.get_item("doctype")?.extract()?;
        return Ok(vec![format!("frappe.model.meta.MetaRow:{doctype}")]);
    }
    let function = object.py().module("types")?.getattr("FunctionType")?;
    if object.is_instance(&function)? {
        return Ok(path_of(object).into_iter().collect());
    }
    // `__class__`, because `frappe.db` is a proxy
    let class = match object.cast::<PyType>() {
        Ok(class) => class.clone(),
        Err(_) => match object.getattr("__class__").map(|c| c.cast_into::<PyType>()) {
            Ok(Ok(class)) => class,
            _ => object.get_type(),
        },
    };
    Ok(class.mro().iter().filter_map(|c| path_of(&c)).collect())
}

/// Where stock has `name` for this object, when RFrappe's object lacks it.
pub(crate) fn unbuilt(
    object: &Bound<'_, PyAny>,
    name: &Bound<'_, PyAny>,
) -> PyResult<Option<(String, Kind)>> {
    let Ok(text) = name.extract::<String>() else {
        return Ok(None);
    };
    if !table().names.contains(text.as_str()) {
        return Ok(None);
    }
    let paths = stands_for(object)?;
    let Some((class, kind)) = paths.iter().find_map(|path| found(path, &text)) else {
        return Ok(None);
    };
    // An attribute whose value is None is no gap.
    let there = match object.cast::<PyDict>() {
        Ok(row) if crate::safe_exec::is_meta_row(object)? => row.contains(name)?,
        _ => object.hasattr(text.as_str())?,
    };
    Ok((!there).then(|| (format!("{class}.{text}"), kind)))
}

/// Raise NotImplementedError when stock's class has the name and RFrappe's object lacks it. The answer
/// says whether a row of `Meta`, which reads None for every name, lacks one that stock lacks too.
#[pyfunction]
pub(crate) fn safe_refuse_unbuilt(
    object: &Bound<'_, PyAny>,
    name: &Bound<'_, PyAny>,
) -> PyResult<bool> {
    match unbuilt(object, name)? {
        None => Ok(crate::safe_exec::is_meta_row(object)? && !object.contains(name)?),
        Some((path, _)) => Err(crate::safe_exec::reached(
            object.py(),
            &path,
            "an attribute of stock's",
        )),
    }
}

pub(crate) fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(safe_refuse_unbuilt, m)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bot03_1c_a_name_is_found_in_the_class_and_in_its_bases() {
        let document = "frappe.model.document.Document";
        assert!(found(document, "discard") == Some((document, Kind::Method)));
        assert!(found("frappe.model.meta.Meta", "add_comment") == Some((document, Kind::Method)));
        assert!(found("frappe.model.meta.Meta", "is_locked") == Some((document, Kind::Value)));
        assert!(found("frappe.model.meta.MetaRow:DocField", "as_dict").is_some());
        assert!(found("frappe._core.CallbackManager", "pop").is_none());
        assert!(found("frappe.model.meta.Meta", "is_submittable_doctype").is_none());
        assert!(found("erpnext.no.such.Class", "discard").is_none());
    }
}
