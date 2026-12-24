//! BOT-03 batch 4b: `frappe.model.mapper` (frappe:frappe/model/mapper.py), the document mapping
//! ERPNext's "Make" buttons run. Rust owns the order of the steps (ARC-01); the documents, their
//! metadata and the apps' callbacks (`postprocess`, `condition`, `filter`, the table maps'
//! own `postprocess`) are Python objects called back as stock calls them, through the instance,
//! so a controller's `before_mapping` / `after_mapping` and overrides still run. No Rust lock is
//! held across any of those calls (ARC-04).

use crate::imports::Modules;
use crate::links::{py_eq, R};
use crate::utils::{frappe, kw, local};
use pyo3::exceptions::PyNotImplementedError;
use pyo3::prelude::*;
use pyo3::types::{PyDict, PyList, PySet, PyString, PyTuple};

fn empty_value(v: &Bound<'_, PyAny>) -> PyResult<bool> {
    // `val in (None, "")`
    let py = v.py();
    PyTuple::new(
        py,
        [py.None().into_bound(py), PyString::new(py, "").into_any()],
    )?
    .contains(v)
}

fn new_doc<'py>(
    py: Python<'py>,
    doctype: &Bound<'py, PyAny>,
    parent: Option<(&Bound<'py, PyAny>, &Bound<'py, PyAny>)>,
) -> R<'py> {
    let f = frappe(py)?.getattr("new_doc")?;
    match parent {
        None => f.call1((doctype,)),
        Some((p, field)) => f.call(
            (doctype,),
            Some(&kw(
                py,
                &[("parent_doc", p.clone()), ("parentfield", field.clone())],
            )?),
        ),
    }
}

/// `get_mapped_doc(...)` (mapper.py:55-172).
#[pyfunction]
// Every argument is passed by the Python layer, which carries stock's defaults.
#[allow(clippy::too_many_arguments)]
fn get_mapped_doc<'py>(
    py: Python<'py>,
    from_doctype: Bound<'py, PyAny>,
    from_docname: Bound<'py, PyAny>,
    table_maps: Bound<'py, PyAny>,
    target_doc: Option<Bound<'py, PyAny>>,
    postprocess: Option<Bound<'py, PyAny>>,
    ignore_permissions: Bound<'py, PyAny>,
    ignore_child_tables: Bound<'py, PyAny>,
    cached: Bound<'py, PyAny>,
) -> R<'py> {
    let fr = frappe(py)?;
    let strict = fr
        .getattr("get_system_settings")?
        .call1(("apply_strict_user_permissions",))?
        .is_truthy()?;
    let ignore_permissions = ignore_permissions.is_truthy()?;
    let json = py.module("json")?;

    // main
    let target_doc = target_doc.filter(|t| t.is_truthy().unwrap_or(true));
    let (target_doc, ret_doc) = match target_doc {
        None => {
            let main = table_maps.get_item(&from_doctype)?;
            let target_doctype = main.get_item("doctype")?;
            let on_parent = main.call_method1("get", ("on_parent",))?;
            if on_parent.is_truthy()? {
                let mut target_parent = on_parent;
                if target_parent.is_instance_of::<PyString>() {
                    target_parent = fr
                        .getattr("get_doc")?
                        .call1((json.call_method1("loads", (&target_parent,))?,))?;
                }
                let parentfield =
                    target_parent.call_method1("get_parentfield_of_doctype", (&target_doctype,))?;
                let target = new_doc(py, &target_doctype, Some((&target_parent, &parentfield)))?;
                target_parent.call_method1("append", (&parentfield, &target))?;
                (target, target_parent)
            } else {
                let target = new_doc(py, &target_doctype, None)?;
                (target.clone(), target)
            }
        }
        Some(t) if t.is_instance_of::<PyString>() => {
            let target = fr
                .getattr("get_doc")?
                .call1((json.call_method1("loads", (&t,))?,))?;
            (target.clone(), target)
        }
        Some(t) => (t.clone(), t),
    };

    if !strict && !ignore_permissions {
        target_doc.call_method1("check_permission", ("create",))?;
    }

    let source_doc = if cached.is_truthy()? {
        fr.getattr("get_cached_doc")?
            .call1((&from_doctype, &from_docname))?
    } else {
        fr.getattr("get_doc")?
            .call1((&from_doctype, &from_docname))?
    };

    if !ignore_permissions {
        source_doc.call_method1("check_permission", ("read",))?;
    }

    ret_doc.call_method1("run_method", ("before_mapping", &source_doc, &table_maps))?;

    map_doc(
        py,
        source_doc.clone(),
        target_doc.clone(),
        table_maps.get_item(source_doc.getattr("doctype")?)?,
        None,
    )?;

    let row_exists = PyDict::new(py);

    // children
    if !ignore_child_tables.is_truthy()? {
        let flags = local(py)?.getattr("flags")?;
        for df in source_doc
            .getattr("meta")?
            .call_method0("get_table_fields")?
            .try_iter()?
        {
            let df = df?;
            let source_child_doctype = df.getattr("options")?;
            let fieldname = df.getattr("fieldname")?;
            let mut table_map = table_maps.call_method1("get", (&source_child_doctype,))?;

            // if table_map isn't explicitly specified check if both source and target have the
            // same fieldname and same table options and both of them don't have no_copy
            if !table_map.is_truthy()? {
                let target_df = target_doc
                    .getattr("meta")?
                    .call_method1("get_field", (&fieldname,))?;
                if target_df.is_truthy()? {
                    let target_child_doctype = target_df.getattr("options")?;
                    if py_eq(&target_child_doctype, &source_child_doctype)?
                        && !df.getattr("no_copy")?.is_truthy()?
                        && !target_df.getattr("no_copy")?.is_truthy()?
                    {
                        let m = PyDict::new(py);
                        m.set_item("doctype", target_child_doctype)?;
                        table_map = m.into_any();
                    }
                }
            }

            if !table_map.is_truthy()? {
                continue;
            }
            let target_child_doctype = table_map.get_item("doctype")?;
            let target_parentfield =
                target_doc.call_method1("get_parentfield_of_doctype", (&target_child_doctype,))?;

            if table_map
                .call_method1("get", ("reset_value",))?
                .is_truthy()?
            {
                target_doc.setattr(target_parentfield.str()?, PyList::empty(py))?;
            }

            for source_d in source_doc.call_method1("get", (&fieldname,))?.try_iter()? {
                let source_d = source_d?;
                if table_map.contains("condition")?
                    && !table_map
                        .get_item("condition")?
                        .call1((&source_d,))?
                        .is_truthy()?
                {
                    continue;
                }

                // if children are selected (checked from UI) for this table type,
                // and this record is not in the selected children, then continue
                let selected = flags.getattr("selected_children")?;
                if selected.is_truthy()?
                    && selected.contains(&fieldname)?
                    && !selected
                        .get_item(&fieldname)?
                        .contains(source_d.getattr("name")?)?
                {
                    continue;
                }

                // does row exist for a parentfield?
                if !row_exists.contains(&target_parentfield)? {
                    let exists = target_doc
                        .call_method1("get", (&target_parentfield,))?
                        .is_truthy()?;
                    row_exists.set_item(&target_parentfield, exists)?;
                }

                if table_map.call_method1("get", ("ignore",))?.is_truthy()? {
                    continue;
                }

                if table_map
                    .call_method1("get", ("add_if_empty",))?
                    .is_truthy()?
                    && row_exists
                        .call_method1("get", (&target_parentfield,))?
                        .is_truthy()?
                {
                    continue;
                }

                let filter = table_map.call_method1("get", ("filter",))?;
                if filter.is_truthy()? && filter.call1((&source_d,))?.is_truthy()? {
                    continue;
                }

                map_child_doc(
                    py,
                    source_d,
                    target_doc.clone(),
                    table_map.clone(),
                    Some(source_doc.clone()),
                )?;
            }
        }
    }

    if let Some(post) = postprocess.filter(|p| p.is_truthy().unwrap_or(true)) {
        post.call1((&source_doc, &target_doc))?;
    }

    ret_doc.call_method1("run_method", ("after_mapping", &source_doc))?;
    ret_doc.call_method1("set_onload", ("load_after_mapping", true))?;

    if strict && !ignore_permissions {
        ret_doc.call_method1("check_permission", ("create",))?;
    }

    Ok(ret_doc)
}

/// `map_doc(source_doc, target_doc, table_map, source_parent=None)` (mapper.py:175-186).
#[pyfunction]
#[pyo3(signature = (source_doc, target_doc, table_map, source_parent=None))]
fn map_doc<'py>(
    py: Python<'py>,
    source_doc: Bound<'py, PyAny>,
    target_doc: Bound<'py, PyAny>,
    table_map: Bound<'py, PyAny>,
    source_parent: Option<Bound<'py, PyAny>>,
) -> PyResult<()> {
    let validation = table_map.call_method1("get", ("validation",))?;
    if validation.is_truthy()? {
        for item in validation.call_method0("items")?.try_iter()? {
            let item = item?;
            let (key, condition) = (item.get_item(0)?, item.get_item(1)?);
            if condition.get_item(0)?.eq("=")?
                && !py_eq(
                    &source_doc.call_method1("get", (&key,))?,
                    &condition.get_item(1)?,
                )?
            {
                let cstr = crate::utils::cstr_obj(py, &condition.get_item(1)?)?;
                let msg = format!(
                    "{} {}={}",
                    crate::utils::tr_s(py, "Cannot map because following condition fails:")?,
                    key.str()?,
                    cstr.str()?
                );
                return Err(crate::utils::throw(py, &msg, None, None));
            }
        }
    }

    map_fields(
        py,
        &source_doc,
        &target_doc,
        &table_map,
        source_parent.as_ref(),
    )?;

    if table_map.contains("postprocess")? {
        let parent = source_parent.unwrap_or_else(|| py.None().into_bound(py));
        table_map
            .get_item("postprocess")?
            .call1((&source_doc, &target_doc, parent))?;
    }
    Ok(())
}

/// `map_fields` (mapper.py:189-240).
fn map_fields<'py>(
    py: Python<'py>,
    source_doc: &Bound<'py, PyAny>,
    target_doc: &Bound<'py, PyAny>,
    table_map: &Bound<'py, PyAny>,
    source_parent: Option<&Bound<'py, PyAny>>,
) -> PyResult<()> {
    let model = py.module("frappe.model")?;
    let table_fields = model.getattr("table_fields")?;
    let source_meta = source_doc.getattr("meta")?;
    let target_meta = target_doc.getattr("meta")?;
    let names = PyList::empty(py);
    for d in source_meta.call_method1("get", ("fields",))?.try_iter()? {
        let d = d?;
        if d.getattr("no_copy")?.eq(1)? || table_fields.contains(d.getattr("fieldtype")?)? {
            names.append(d.getattr("fieldname")?)?;
        }
    }
    for d in target_meta.call_method1("get", ("fields",))?.try_iter()? {
        let d = d?;
        if table_fields.contains(d.getattr("fieldtype")?)? {
            names.append(d.getattr("fieldname")?)?;
        }
    }
    for f in model.getattr("default_fields")?.try_iter()? {
        names.append(f?)?;
    }
    for f in model.getattr("child_table_fields")?.try_iter()? {
        names.append(f?)?;
    }
    let no_map = table_map.call_method1("get", ("field_no_map", PyList::empty(py)))?;
    for f in no_map.try_iter()? {
        names.append(f?)?;
    }
    let no_copy_fields = PySet::new(py, names.iter())?;

    let source_doctype = source_doc.getattr("doctype")?;
    for df in target_meta.call_method1("get", ("fields",))?.try_iter()? {
        let df = df?;
        let fieldname = df.getattr("fieldname")?;
        if no_copy_fields.contains(&fieldname)? {
            continue;
        }
        // map same fields
        let val = source_doc.call_method1("get", (&fieldname,))?;
        if !empty_value(&val)? {
            target_doc.call_method1("set", (&fieldname, &val))?;
        } else if df.getattr("fieldtype")?.eq("Link")?
            && !target_doc.call_method1("get", (&fieldname,))?.is_truthy()?
        {
            // map link fields having options == source doctype
            let options = df.getattr("options")?;
            if py_eq(&options, &source_doctype)? {
                target_doc.call_method1("set", (&fieldname, source_doc.getattr("name")?))?;
            } else if let Some(parent) = source_parent.filter(|p| p.is_truthy().unwrap_or(true)) {
                if py_eq(&options, &parent.getattr("doctype")?)? {
                    target_doc.call_method1("set", (&fieldname, parent.getattr("name")?))?;
                }
            }
        }
    }

    // map other fields
    let field_map = table_map.call_method1("get", ("field_map",))?;
    if field_map.is_truthy()? {
        if field_map.is_instance_of::<PyDict>() {
            for item in field_map.call_method0("items")?.try_iter()? {
                let item = item?;
                let val = source_doc.call_method1("get", (item.get_item(0)?,))?;
                if !empty_value(&val)? {
                    target_doc.call_method1("set", (item.get_item(1)?, val))?;
                }
            }
        } else {
            for fmap in field_map.try_iter()? {
                let fmap = fmap?;
                let val = source_doc.call_method1("get", (fmap.get_item(0)?,))?;
                if !empty_value(&val)? {
                    target_doc.call_method1("set", (fmap.get_item(1)?, val))?;
                }
            }
        }
    }

    // map idx
    let idx = source_doc.getattr("idx")?;
    if idx.is_truthy()? {
        target_doc.setattr("idx", idx)?;
    }

    // add fetch
    let links = PyDict::new(py);
    links.set_item("fieldtype", "Link")?;
    for df in target_meta
        .call_method1("get", ("fields", links))?
        .try_iter()?
    {
        let df = df?;
        if target_doc
            .call_method1("get", (df.getattr("fieldname")?,))?
            .is_truthy()?
        {
            map_fetch_fields(py, target_doc, &df, &no_copy_fields)?;
        }
    }
    Ok(())
}

/// `map_fetch_fields` (mapper.py:243-262). Stock's `except Exception: return` around the linked
/// document's load is kept for every error but NotImplementedError: a document RFrappe cannot
/// load yet fails visibly rather than as a silently skipped fetch.
fn map_fetch_fields<'py>(
    py: Python<'py>,
    target_doc: &Bound<'py, PyAny>,
    df: &Bound<'py, PyAny>,
    no_copy_fields: &Bound<'py, PySet>,
) -> PyResult<()> {
    let mut linked_doc: Option<Bound<'py, PyAny>> = None;
    let fieldname = df.getattr("fieldname")?;
    let filters = PyDict::new(py);
    filters.set_item("fetch_from", format!("^{}.", fieldname.str()?))?;
    let fields = target_doc
        .getattr("meta")?
        .call_method1("get", ("fields", filters))?;
    for fetch_df in fields.try_iter()? {
        let fetch_df = fetch_df?;
        let fetch_name = fetch_df.getattr("fieldname")?;
        let wants = !target_doc
            .call_method1("get", (&fetch_name,))?
            .is_truthy()?
            || fetch_df.getattr("fieldtype")?.eq("Read Only")?;
        if !wants || no_copy_fields.contains(&fetch_name)? {
            continue;
        }
        let source_fieldname = fetch_df
            .getattr("fetch_from")?
            .call_method1("split", (".",))?
            .get_item(1)?;
        if linked_doc.is_none() {
            let loaded = frappe(py)?.getattr("get_doc")?.call1((
                df.getattr("options")?,
                target_doc.call_method1("get", (&fieldname,))?,
            ));
            match loaded {
                Ok(d) => linked_doc = Some(d),
                Err(e) if e.is_instance_of::<PyNotImplementedError>(py) => return Err(e),
                Err(e) if e.is_instance_of::<pyo3::exceptions::PyException>(py) => return Ok(()),
                Err(e) => return Err(e),
            }
        }
        let val = linked_doc
            .as_ref()
            .expect("set above")
            .call_method1("get", (&source_fieldname,))?;
        if !empty_value(&val)? {
            target_doc.call_method1("set", (&fetch_name, val))?;
        }
    }
    Ok(())
}

/// `map_child_doc(source_d, target_parent, table_map, source_parent=None)` (mapper.py:265-274).
#[pyfunction]
#[pyo3(signature = (source_d, target_parent, table_map, source_parent=None))]
fn map_child_doc<'py>(
    py: Python<'py>,
    source_d: Bound<'py, PyAny>,
    target_parent: Bound<'py, PyAny>,
    table_map: Bound<'py, PyAny>,
    source_parent: Option<Bound<'py, PyAny>>,
) -> R<'py> {
    let target_child_doctype = table_map.get_item("doctype")?;
    let target_parentfield =
        target_parent.call_method1("get_parentfield_of_doctype", (&target_child_doctype,))?;
    let target_d = new_doc(
        py,
        &target_child_doctype,
        Some((&target_parent, &target_parentfield)),
    )?;
    map_doc(py, source_d, target_d.clone(), table_map, source_parent)?;
    target_d.setattr("idx", py.None())?;
    target_parent.call_method1("append", (&target_parentfield, &target_d))?;
    Ok(target_d)
}

fn resolve_method<'py>(py: Python<'py>, method: &str) -> R<'py> {
    let resolved = crate::serve::override_whitelisted_method(py, method)?;
    let f = frappe(py)?.getattr("get_attr")?.call1((resolved,))?;
    crate::serve::is_whitelisted(py, &f)?;
    Ok(f)
}

/// `map_docs(method, source_names, target_doc, args=None)` (mapper.py:36-52).
#[pyfunction]
#[pyo3(signature = (method, source_names, target_doc, args=None))]
fn map_docs<'py>(
    py: Python<'py>,
    method: &str,
    source_names: Bound<'py, PyAny>,
    target_doc: Bound<'py, PyAny>,
    args: Option<Bound<'py, PyAny>>,
) -> R<'py> {
    let method = resolve_method(py, method)?;
    let json = py.module("json")?;
    let mut target_doc = target_doc;
    let args = args.filter(|a| a.is_truthy().unwrap_or(false));
    for src in json.call_method1("loads", (source_names,))?.try_iter()? {
        let src = src?;
        target_doc = match &args {
            Some(a) => method.call1((src, &target_doc, json.call_method1("loads", (a,))?))?,
            None => method.call1((src, &target_doc))?,
        };
    }
    Ok(target_doc)
}

/// `make_mapped_doc(method, source_name, selected_children=None, args=None)` (mapper.py:12-33).
#[pyfunction]
#[pyo3(signature = (method, source_name, selected_children=None, args=None))]
fn make_mapped_doc<'py>(
    py: Python<'py>,
    method: &str,
    source_name: Bound<'py, PyAny>,
    selected_children: Option<Bound<'py, PyAny>>,
    args: Option<Bound<'py, PyAny>>,
) -> R<'py> {
    let method = resolve_method(py, method)?;
    let json = py.module("json")?;
    let flags = local(py)?.getattr("flags")?;
    let mut selected = selected_children.unwrap_or_else(|| py.None().into_bound(py));
    if selected.is_truthy()? {
        selected = json.call_method1("loads", (&selected,))?;
    }
    if let Some(a) = args.filter(|a| a.is_truthy().unwrap_or(false)) {
        let d = frappe(py)?
            .getattr("_dict")?
            .call1((json.call_method1("loads", (a,))?,))?;
        flags.setattr("args", d)?;
    }
    let selected = if selected.is_truthy()? {
        selected
    } else {
        py.None().into_bound(py)
    };
    flags.setattr("selected_children", selected)?;
    method.call1((source_name,))
}

pub(crate) fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add(
        "mapper_get_mapped_doc",
        wrap_pyfunction!(get_mapped_doc, module)?,
    )?;
    module.add("mapper_map_doc", wrap_pyfunction!(map_doc, module)?)?;
    module.add(
        "mapper_map_child_doc",
        wrap_pyfunction!(map_child_doc, module)?,
    )?;
    module.add("mapper_map_docs", wrap_pyfunction!(map_docs, module)?)?;
    module.add(
        "mapper_make_mapped_doc",
        wrap_pyfunction!(make_mapped_doc, module)?,
    )?;
    Ok(())
}
