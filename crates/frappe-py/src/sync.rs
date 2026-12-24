//! BOT-03 batch 4b: the two readers of `frappe.model.sync` that apps call
//! (frappe:frappe/model/sync.py:177-218 `get_doc_files`, :351-376 `create_entity_file_map`).
//! The walk is stock's: `os.listdir`, `os.path` and `glob.glob` through Python, so the file order
//! is the same as stock's on the same tree. Syncing itself (`sync_all`, `sync_for`) is not built.

use crate::imports::Modules;
use crate::links::R;
use crate::utils::frappe;
use pyo3::prelude::*;
use pyo3::types::{PyDict, PyList, PyTuple};

use frappe_core::model::{APP_ROOTED_DOCTYPES, IMPORTABLE_DOCTYPES};

fn pairs<'py>(py: Python<'py>, list: &[(&str, &str)]) -> PyResult<Bound<'py, PyList>> {
    let out = PyList::empty(py);
    for (m, d) in list {
        out.append(PyTuple::new(py, [*m, *d])?)?;
    }
    Ok(out)
}

/// `get_doc_files(files, start_path, doctypes=None)` (sync.py:177-218).
#[pyfunction]
#[pyo3(signature = (files, start_path, doctypes=None))]
fn get_doc_files<'py>(
    py: Python<'py>,
    files: Bound<'py, PyAny>,
    start_path: Bound<'py, PyAny>,
    doctypes: Option<Bound<'py, PyAny>>,
) -> R<'py> {
    let fr = frappe(py)?;
    let os = py.module("os")?;
    let path = os.getattr("path")?;
    let glob = py.module("glob")?.getattr("glob")?;
    // A walk inside RFrappe's own frappe tree would find none of the module JSON stock ships
    // there; an empty list would pass silently (as create_entity_file_map below).
    let real = path.getattr("realpath")?;
    let frappe_root: String = real
        .call1((fr.getattr("get_app_path")?.call1(("frappe",))?,))?
        .extract()?;
    let start: String = real.call1((&start_path,))?.extract()?;
    if start == frappe_root || start.starts_with(&format!("{frappe_root}/")) {
        return Err(crate::utils::not_built(
            "get_doc_files over the frappe app's own module files \
             (RFrappe's frappe tree ships no module JSON)",
            "frappe:frappe/model/sync.py:177-218",
        ));
    }
    let files = if files.is_truthy()? {
        files
    } else {
        PyList::empty(py).into_any()
    };
    let doctypes = doctypes.filter(|d| !d.is_none());
    let general_walk = doctypes.is_none();
    let doctypes = match doctypes {
        Some(d) => d,
        None => {
            let all = pairs(py, IMPORTABLE_DOCTYPES)?;
            for dt in fr
                .getattr("get_hooks")?
                .call1(("importable_doctypes",))?
                .try_iter()?
            {
                let scrubbed = fr.getattr("scrub")?.call1((dt?,))?;
                all.append(PyTuple::new(py, [py.None().into_bound(py), scrubbed])?)?;
            }
            all.into_any()
        }
    };
    let join = path.getattr("join")?;
    let exists = path.getattr("exists")?;
    let isdir = path.getattr("isdir")?;
    let add = |p: Bound<'py, PyAny>| -> PyResult<()> {
        if !files.contains(&p)? {
            files.call_method1("append", (p,))?;
        }
        Ok(())
    };
    for pair in doctypes.try_iter()? {
        let doctype = pair?.get_item(1)?;
        let doctype_path = join.call1((&start_path, &doctype))?;
        if exists.call1((&doctype_path,))?.is_truthy()? {
            for docname in os.call_method1("listdir", (&doctype_path,))?.try_iter()? {
                let docname = docname?;
                if isdir
                    .call1((join.call1((&doctype_path, &docname))?,))?
                    .is_truthy()?
                {
                    let doc_path = join
                        .call1((&doctype_path, &docname, &docname))?
                        .add(".json")?;
                    if exists.call1((&doc_path,))?.is_truthy()? {
                        add(doc_path)?;
                    }
                }
            }
        }
    }
    if !general_walk {
        return Ok(files);
    }
    for folder in ["list_filter", "kanban_board"] {
        let pattern = join.call1((&start_path, "doctype", "*", folder, "*.json"))?;
        for p in glob.call1((pattern,))?.try_iter()? {
            add(p?)?;
        }
    }
    let pattern = join.call1((&start_path, "doctype_settings_map", "*.json"))?;
    for p in glob.call1((pattern,))?.try_iter()? {
        add(p?)?;
    }
    Ok(files)
}

/// `read_doc_from_file(path)` (frappe:frappe/modules/import_file.py:183-195).
fn read_doc_from_file<'py>(py: Python<'py>, path: &Bound<'py, PyAny>) -> R<'py> {
    if !py
        .module("os")?
        .getattr("path")?
        .call_method1("exists", (path,))?
        .is_truthy()?
    {
        return Err(pyo3::exceptions::PyOSError::new_err(format!(
            "{} missing",
            path.str()?
        )));
    }
    let builtins = py.module("builtins")?;
    let kwargs = PyDict::new(py);
    kwargs.set_item("encoding", "utf-8")?;
    let fh = builtins.getattr("open")?.call((path,), Some(&kwargs))?;
    let text = fh.call_method0("read");
    fh.call_method0("close")?;
    match py.module("orjson")?.call_method1("loads", (text?,)) {
        Ok(doc) => Ok(doc),
        Err(e) if e.is_instance_of::<pyo3::exceptions::PyValueError>(py) => {
            builtins
                .getattr("print")?
                .call1((format!("bad json: {}", path.str()?),))?;
            Err(e)
        }
        Err(e) => Err(e),
    }
}

/// `create_entity_file_map(entities)` (sync.py:351-376).
#[pyfunction]
fn create_entity_file_map<'py>(py: Python<'py>, entities: Bound<'py, PyAny>) -> R<'py> {
    let fr = frappe(py)?;
    let glob = py.module("glob")?.getattr("glob")?;
    let map = PyDict::new(py);
    let entities: Vec<Bound<'py, PyAny>> = entities.try_iter()?.collect::<PyResult<_>>()?;
    for entity in &entities {
        map.set_item(entity, PyDict::new(py))?;
    }
    let recursive = PyDict::new(py);
    recursive.set_item("recursive", true)?;
    for app in fr.getattr("get_installed_apps")?.call0()?.try_iter()? {
        let app = app?;
        // RFrappe's own frappe tree ships no module JSON files, so the frappe app's part of the
        // map (stock walks frappe's shipped files, frappe:frappe/model/sync.py:357-375) cannot
        // be built; an empty map would pass silently.
        if app.extract::<String>().ok().as_deref() == Some("frappe") {
            return Err(crate::utils::not_built(
                "create_entity_file_map over the frappe app's own entity files \
                 (RFrappe's frappe tree ships no module JSON)",
                "frappe:frappe/model/sync.py:351-376",
            ));
        }
        let app_path = fr.getattr("get_app_path")?.call1((app,))?;
        for entity in &entities {
            let mut folder: String = fr.getattr("scrub")?.call1((entity,))?.extract()?;
            if folder == "dashboard" {
                folder = format!("*_{folder}");
            }
            let pattern = format!("{}/**/{folder}/**/*.json", app_path.str()?);
            let found = PyList::new(
                py,
                glob.call((pattern,), Some(&recursive))?
                    .try_iter()?
                    .collect::<PyResult<Vec<_>>>()?,
            )?;
            let slot = map.get_item(entity)?.expect("set above");
            for file in found.iter() {
                let json = read_doc_from_file(py, &file)?;
                if json.is_instance_of::<PyDict>() {
                    slot.set_item(json.call_method1("get", ("name",))?, &file)?;
                } else if json.is_instance_of::<PyList>() && json.len()? > 0 {
                    slot.set_item(json.get_item(0)?.call_method1("get", ("name",))?, &file)?;
                }
            }
        }
    }
    Ok(map.into_any())
}

pub(crate) fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add(
        "sync_get_doc_files",
        wrap_pyfunction!(get_doc_files, module)?,
    )?;
    module.add(
        "sync_create_entity_file_map",
        wrap_pyfunction!(create_entity_file_map, module)?,
    )?;
    let py = module.py();
    module.add("sync_importable_doctypes", pairs(py, IMPORTABLE_DOCTYPES)?)?;
    module.add("sync_app_rooted_doctypes", pairs(py, APP_ROOTED_DOCTYPES)?)?;
    Ok(())
}
