//! BOT-03 batch 1c: the decisions of `frappe.utils.safe_exec` (frappe:frappe/utils/safe_exec.py),
//! decision 0008. RestrictedPython compiles the script or expression and CPython runs it; what the
//! guards allow, which checks run and in what order is here. The Python module keeps the subclasses
//! of library classes, the name tables, the namespaces and the frames that call `eval` and `exec`.
//! Nothing is held in Rust across those calls (ARC-04).

use crate::desk_assign::{mattr, none, o, tr};
use crate::imports::Modules;
use crate::stock_attributes::{safe_refuse_unbuilt, unbuilt, Kind};
use crate::utils::{frappe, kw, local, local_opt, pystr, s, R};
use pyo3::exceptions::{
    PyAssertionError, PyAttributeError, PyKeyError, PyNotImplementedError, PySyntaxError,
    PyTypeError, PyValueError,
};
use pyo3::prelude::*;
use pyo3::sync::PyOnceLock;
use pyo3::types::{PyBool, PyDict, PyList, PySet, PyString, PyTuple};
use std::collections::BTreeSet;
use std::sync::Mutex;

const SAFE_EXEC: &str = "frappe.utils.safe_exec";

fn sibling<'py>(py: Python<'py>, name: &str) -> R<'py> {
    mattr(py, SAFE_EXEC, name)
}

fn is_str(v: &Bound<'_, PyAny>) -> bool {
    v.is_instance_of::<PyString>()
}

/// `assert condition`, without a message as stock writes it.
fn assert_that(condition: bool) -> PyResult<()> {
    if condition {
        Ok(())
    } else {
        Err(PyAssertionError::new_err(()))
    }
}

// ---- the switches (safe_exec.py:89-95): common_site_config.json only -----------------------------

fn common_config<'py>(py: Python<'py>) -> R<'py> {
    frappe(py)?.getattr("get_common_site_config")?.call(
        (),
        Some(&kw(
            py,
            &[("cached", PyBool::new(py, true).to_owned().into_any())],
        )?),
    )
}

#[pyfunction]
fn safe_is_safe_exec_enabled(py: Python<'_>) -> PyResult<bool> {
    common_config(py)?
        .call_method1("get", ("server_script_enabled",))?
        .is_truthy()
}

#[pyfunction]
fn safe_is_render_exec_enabled(py: Python<'_>) -> PyResult<bool> {
    Ok(!common_config(py)?
        .call_method1("get", ("disable_render_safe_exec", 1))?
        .is_truthy()?)
}

// ---- safe_exec and safe_eval up to the call of exec and eval -------------------------------------

/// `safe_exec` (:106-125): the switch, a new namespace for this script, and the file name its frames
/// carry.
#[pyfunction]
fn safe_exec_prepare<'py>(
    py: Python<'py>,
    globals: Option<Bound<'py, PyAny>>,
    restrict_commit_rollback: Bound<'py, PyAny>,
    script_filename: Option<Bound<'py, PyAny>>,
) -> PyResult<(Bound<'py, PyAny>, String)> {
    if !sibling(py, "is_safe_exec_enabled")?.call0()?.is_truthy()? {
        let msg = tr(
            py,
            "Server Scripts are disabled. Please enable server scripts from bench configuration.",
        )?;
        let docs = tr(py, "Read the documentation to know more")?;
        let msg = format!(
            "{}<br><a href='https://frappeframework.com/docs/user/en/desk/scripting/server-script' \
             target='_blank' rel='noopener noreferrer'>{}</a>",
            pystr(&msg)?,
            pystr(&docs)?
        );
        frappe(py)?.getattr("throw")?.call(
            (msg, sibling(py, "ServerScriptNotEnabled")?),
            Some(&kw(py, &[("title", s(py, "Server Scripts Disabled"))])?),
        )?;
    }
    let namespace = sibling(py, "get_safe_globals")?.call0()?;
    if let Some(extra) = globals {
        if extra.is_truthy()? {
            namespace.call_method1("update", (extra,))?;
        }
    }
    if restrict_commit_rollback.is_truthy()? {
        let db = namespace.getattr("frappe")?.getattr("db")?;
        for name in ["commit", "rollback", "add_index"] {
            db.call_method1("pop", (name, none(py)))?;
        }
    }
    let mut filename = pystr(&sibling(py, "SERVER_SCRIPT_FILE_PREFIX")?)?;
    if let Some(name) = script_filename {
        if name.is_truthy()? {
            let scrubbed = frappe(py)?.getattr("scrub")?.call1((name,))?;
            filename.push_str(": ");
            filename.push_str(&pystr(&scrubbed)?);
        }
    }
    Ok((namespace, filename))
}

/// `safe_eval` (:140-150): NFKC, the syntax check, the namespaces without the excluded utilities, and
/// the names every expression has. They are written into the caller's own dict unless a utility was
/// removed from it, as in stock.
#[pyfunction]
fn safe_eval_prepare<'py>(
    py: Python<'py>,
    code: Bound<'py, PyAny>,
    globals: Option<Bound<'py, PyAny>>,
    locals: Option<Bound<'py, PyAny>>,
) -> PyResult<(Bound<'py, PyAny>, Bound<'py, PyAny>, Bound<'py, PyAny>)> {
    let code = py
        .module("unicodedata")?
        .getattr("normalize")?
        .call1(("NFKC", code))?;
    sibling(py, "_validate_safe_eval_syntax")?.call1((&code,))?;
    let globals = match globals {
        Some(g) if g.is_truthy()? => g,
        _ => PyDict::new(py).into_any(),
    };
    let excluded = excluded_ids(py)?;
    let globals = remove_excluded(py, globals, 0, &excluded)?;
    let locals = remove_excluded(py, locals.unwrap_or_else(|| none(py)), 0, &excluded)?;
    globals.set_item("__builtins__", PyDict::new(py))?;
    globals.call_method1("update", (sibling(py, "WHITELISTED_SAFE_EVAL_GLOBALS")?,))?;
    Ok((code, globals, locals))
}

/// `_validate_safe_eval_syntax` (:186-192).
#[pyfunction]
fn safe_validate_syntax(py: Python<'_>, code: Bound<'_, PyAny>) -> PyResult<()> {
    let ast = py.module("ast")?;
    let tree = ast
        .getattr("parse")?
        .call((code,), Some(&kw(py, &[("mode", s(py, "eval"))])?))?;
    let blocked = PyTuple::new(py, [ast.getattr("NamedExpr")?, ast.getattr("Lambda")?])?;
    for node in ast.getattr("walk")?.call1((tree,))?.try_iter()? {
        let node = node?;
        if node.is_instance(&blocked)? {
            return Err(PySyntaxError::new_err(format!(
                "Operation not allowed: line {} column {}",
                node.getattr("lineno")?.str()?,
                node.getattr("col_offset")?.str()?
            )));
        }
    }
    Ok(())
}

fn excluded_ids(py: Python<'_>) -> PyResult<Vec<usize>> {
    sibling(py, "EXCLUDED_EXPRESSION_UTILS")?
        .try_iter()?
        .map(|f| Ok(f?.as_ptr() as usize))
        .collect()
}

/// `_remove_excluded_utils` (:163-183): a copy without the utilities that write, or the dict itself
/// when it holds none.
fn remove_excluded<'py>(
    py: Python<'py>,
    namespace: Bound<'py, PyAny>,
    depth: usize,
    excluded: &[usize],
) -> R<'py> {
    let Ok(dict) = namespace.cast::<PyDict>() else {
        return Ok(namespace);
    };
    if depth > 3 {
        return Ok(namespace);
    }
    let mut removed = Vec::new();
    let mut changed = Vec::new();
    for (key, value) in dict.iter() {
        if excluded.contains(&(value.as_ptr() as usize)) {
            removed.push(key);
        } else if value.is_instance_of::<PyDict>() {
            let filtered = remove_excluded(py, value.clone(), depth + 1, excluded)?;
            if !filtered.is(&value) {
                changed.push((key, filtered));
            }
        }
    }
    if removed.is_empty() && changed.is_empty() {
        return Ok(namespace);
    }
    let copy = py.module("copy")?.getattr("copy")?.call1((&namespace,))?;
    let target = copy.cast::<PyDict>().map_err(PyErr::from)?;
    for key in removed {
        target.del_item(key)?;
    }
    for (key, value) in changed {
        target.set_item(key, value)?;
    }
    Ok(copy)
}

#[pyfunction]
fn safe_remove_excluded_utils<'py>(
    py: Python<'py>,
    namespace: Bound<'py, PyAny>,
    depth: usize,
) -> R<'py> {
    let excluded = excluded_ids(py)?;
    remove_excluded(py, namespace, depth, &excluded)
}

// ---- the guards (safe_exec.py:904-1028) ----------------------------------------------------------

/// The one list of attributes that lead out of the sandbox (:923-949). Python's `UNSAFE_ATTRIBUTES`
/// is built from it: hrms calls `.union` and `-` on that set.
const UNSAFE_ATTRIBUTES: [&str; 19] = [
    "gi_frame",
    "gi_code",
    "gi_yieldfrom",
    "cr_frame",
    "cr_code",
    "cr_origin",
    "cr_await",
    "ag_code",
    "ag_frame",
    "tb_frame",
    "tb_next",
    "format",
    "format_map",
    "f_back",
    "f_builtins",
    "f_code",
    "f_globals",
    "f_locals",
    "f_trace",
];

#[pyfunction]
fn safe_refused_attributes(py: Python<'_>) -> PyResult<Bound<'_, PySet>> {
    PySet::new(py, UNSAFE_ATTRIBUTES)
}

/// The classes the guards know, looked up once a process: they are the interpreter's own.
struct GuardTypes {
    /// `ModuleType | CodeType | TracebackType | FrameType`
    internals: Py<PyTuple>,
    /// the same and `type | FunctionType | MethodType | BuiltinFunctionType`
    unwritable: Py<PyTuple>,
}

fn guard_types(py: Python<'_>) -> PyResult<&'static GuardTypes> {
    static TYPES: PyOnceLock<GuardTypes> = PyOnceLock::new();
    TYPES.get_or_try_init(py, || {
        let types = py.module("types")?;
        let mut all = Vec::new();
        for name in ["ModuleType", "CodeType", "TracebackType", "FrameType"] {
            all.push(types.getattr(name)?);
        }
        let internals = PyTuple::new(py, &all)?.unbind();
        all.push(crate::utils::builtin(py, "type")?);
        for name in ["FunctionType", "MethodType", "BuiltinFunctionType"] {
            all.push(types.getattr(name)?);
        }
        Ok(GuardTypes {
            internals,
            unwritable: PyTuple::new(py, &all)?.unbind(),
        })
    })
}

fn is_internal(value: &Bound<'_, PyAny>) -> PyResult<bool> {
    let py = value.py();
    value.is_instance(guard_types(py)?.internals.bind(py))
}

/// `_validate_attribute_read` (:1003-1011).
fn validate_attribute_read(object: &Bound<'_, PyAny>, name: &Bound<'_, PyAny>) -> PyResult<()> {
    let text: Option<String> = if is_str(name) {
        // A str with surrogates is not in the list and has no Rust form.
        name.extract().ok()
    } else {
        None
    };
    if let Some(text) = &text {
        if UNSAFE_ATTRIBUTES.contains(&text.as_str()) {
            return Err(PySyntaxError::new_err(format!(
                "{text} is an unsafe attribute"
            )));
        }
    }
    if is_internal(object)? {
        return Err(PySyntaxError::new_err(format!(
            "Reading {} attributes is not allowed",
            pystr(object)?
        )));
    }
    let hidden = match &text {
        Some(text) => text.starts_with('_'),
        None => name.call_method1("startswith", ("_",))?.is_truthy()?,
    };
    if hidden {
        return Err(PyAttributeError::new_err(format!(
            "\"{}\" is an invalid attribute name because it starts with \"_\"",
            pystr(name)?
        )));
    }
    Ok(())
}

/// The methods of a dict that a document does not have.
const DICT_ONLY: [&str; 9] = [
    "clear",
    "copy",
    "fromkeys",
    "items",
    "keys",
    "pop",
    "popitem",
    "setdefault",
    "values",
];

/// Whether the value is a row of `Meta`: a document in stock, a dict of its own class in RFrappe.
pub(crate) fn is_meta_row(value: &Bound<'_, PyAny>) -> PyResult<bool> {
    Ok(value.is_instance_of::<PyDict>()
        && value.is_instance(&mattr(value.py(), "frappe.model.meta", "MetaRow")?)?)
}

/// The name of the row's class in stock: its DocType without spaces.
fn row_class(row: &Bound<'_, PyAny>) -> PyResult<String> {
    Ok(pystr(&row.get_item("doctype")?)?.replace(' ', ""))
}

/// CPython's error for an attribute that stock's row lacks.
fn row_has_no(row: &Bound<'_, PyAny>, name: &Bound<'_, PyAny>) -> PyResult<PyErr> {
    let class = row_class(row)?;
    let name = pystr(name)?;
    Ok(PyAttributeError::new_err(format!(
        "'{class}' object has no attribute '{name}'"
    )))
}

/// Whether the name is there only because RFrappe's row of `Meta` is a dict: absent in stock.
#[pyfunction]
fn safe_is_dict_only(object: &Bound<'_, PyAny>, name: &Bound<'_, PyAny>) -> PyResult<bool> {
    let Ok(text) = name.extract::<String>() else {
        return Ok(false);
    };
    Ok(DICT_ONLY.contains(&text.as_str()) && is_meta_row(object)?)
}

/// `_getattr_for_safe_exec` (:952-963).
#[pyfunction]
fn safe_getattr_script<'py>(
    py: Python<'py>,
    object: Bound<'py, PyAny>,
    name: Bound<'py, PyAny>,
    default: Bound<'py, PyAny>,
) -> R<'py> {
    validate_attribute_read(&object, &name)?;
    if safe_is_dict_only(&object, &name)? {
        return Ok(default);
    }
    let value = mattr(py, "RestrictedPython.Guards", "safer_getattr")?.call(
        (&object, &name),
        Some(&kw(py, &[("default", default.clone())])?),
    )?;
    if value.is_none() || value.is(&default) {
        safe_refuse_unbuilt(&object, &name)?;
    }
    if is_internal(&value)? {
        return Err(PySyntaxError::new_err(format!(
            "Reading {} is not allowed",
            value.get_type().str()?
        )));
    }
    Ok(value)
}

/// Whether the document filter applies: stock's `isinstance(x, BaseDocument)`. RFrappe's `Meta` and its
/// rows are none, so they are named here (decision 0008).
fn is_document(value: &Bound<'_, PyAny>) -> PyResult<bool> {
    let py = value.py();
    if value.is_instance_of::<PyDict>() {
        return is_meta_row(value);
    }
    Ok(value.is_instance(&sibling(py, "BaseDocument")?)?
        || value.is_instance(&mattr(py, "frappe.model.meta", "Meta")?)?)
}

const EXPRESSION_DOCUMENT_METHODS: [&str; 5] = [
    "get",
    "get_doc_before_save",
    "get_formatted",
    "has_value_changed",
    "is_new",
];

#[pyfunction]
fn safe_expression_document_methods(py: Python<'_>) -> PyResult<Bound<'_, PyAny>> {
    crate::utils::builtin(py, "frozenset")?.call1((EXPRESSION_DOCUMENT_METHODS.to_vec(),))
}

/// `_validate_document_attribute` (:996-1000).
#[pyfunction]
fn safe_validate_document_attribute(
    py: Python<'_>,
    name: &Bound<'_, PyAny>,
    value: &Bound<'_, PyAny>,
) -> PyResult<()> {
    let text = if is_str(name) { pystr(name).ok() } else { None };
    if refused_in_expression(text.as_deref().unwrap_or_default(), value.is_callable()) {
        return Err(document_refusal(py, name)?);
    }
    Ok(())
}

fn refused_in_expression(name: &str, callable: bool) -> bool {
    name == "flags" || (callable && !EXPRESSION_DOCUMENT_METHODS.contains(&name))
}

fn document_refusal(py: Python<'_>, name: &Bound<'_, PyAny>) -> PyResult<PyErr> {
    let f = frappe(py)?;
    let msg = tr(py, "Expressions cannot use {0} of a document")?
        .call_method1("format", (f.getattr("bold")?.call1((name,))?,))?;
    Ok(crate::frappe_exception(
        py,
        "DocumentAccessNotAllowedError",
        (msg,),
    ))
}

/// `_copy_if_container` (:988-993): a list or dict of a document is handed out as a copy, the
/// documents in a list as they are.
#[pyfunction]
fn safe_copy_if_container<'py>(py: Python<'py>, value: Bound<'py, PyAny>) -> R<'py> {
    let deepcopy = || mattr(py, "copy", "deepcopy");
    if value.is_instance_of::<PyList>() {
        let deepcopy = deepcopy()?;
        let out = PyList::empty(py);
        for item in value.try_iter()? {
            let item = item?;
            if is_document(&item)? {
                out.append(item)?;
            } else {
                out.append(deepcopy.call1((item,))?)?;
            }
        }
        return Ok(out.into_any());
    }
    if value.is_instance_of::<PyDict>() {
        return deepcopy()?.call1((value,));
    }
    Ok(value)
}

/// `_get_attr_for_eval` (:966-977): the plain `getattr`, so that a missing attribute raises CPython's
/// own error; a document shows its fields and five methods.
#[pyfunction]
fn safe_getattr_eval<'py>(
    py: Python<'py>,
    object: Bound<'py, PyAny>,
    name: Bound<'py, PyAny>,
    default: Bound<'py, PyAny>,
    not_set: Bound<'py, PyAny>,
) -> R<'py> {
    validate_attribute_read(&object, &name)?;
    if safe_is_dict_only(&object, &name)? {
        if !default.is(&not_set) {
            return Ok(default);
        }
        return Err(row_has_no(&object, &name)?);
    }
    let getattr = crate::utils::builtin(py, "getattr")?;
    let value = if default.is(&not_set) {
        getattr.call1((&object, &name))
    } else {
        getattr.call1((&object, &name, &default))
    };
    let missing = match &value {
        Ok(value) => value.is_none() || value.is(&default),
        Err(e) => e.is_instance_of::<PyAttributeError>(py),
    };
    if missing {
        // Stock refuses a method of a document before it matters that RFrappe has not built it.
        if let Some((path, kind)) = unbuilt(&object, &name)? {
            if is_document(&object)? && refused_in_expression(&pystr(&name)?, kind == Kind::Method)
            {
                return Err(document_refusal(py, &name)?);
            }
            return Err(reached(py, &path, "an attribute of stock's"));
        }
        if is_meta_row(&object)? && !object.contains(&name)? && default.is(&not_set) {
            return Err(row_has_no(&object, &name)?);
        }
    }
    let value = value?;
    if is_document(&object)? {
        safe_validate_document_attribute(py, &name, &value)?;
        if is_str(&name) && name.eq("get")? {
            return mattr(py, "functools", "partial")?
                .call1((sibling(py, "_get_document_field")?, object));
        }
        return safe_copy_if_container(py, value);
    }
    Ok(value)
}

/// `_get_document_field` (:980-985): `doc.get(...)` in an expression.
#[pyfunction]
#[pyo3(signature = (doc, fieldname, args, kwargs))]
fn safe_get_document_field<'py>(
    py: Python<'py>,
    doc: Bound<'py, PyAny>,
    fieldname: Bound<'py, PyAny>,
    args: Bound<'py, PyTuple>,
    kwargs: Bound<'py, PyDict>,
) -> R<'py> {
    let mut all = vec![fieldname.clone()];
    all.extend(args.iter());
    let value = doc
        .getattr("get")?
        .call(PyTuple::new(py, all)?, Some(&kwargs))?;
    if is_str(&fieldname) && !sibling(py, "OPTIONAL_FIELDS")?.contains(&fieldname)? {
        validate_attribute_read(&doc, &fieldname)?;
        safe_validate_document_attribute(py, &fieldname, &value)?;
    }
    safe_copy_if_container(py, value)
}

/// `_getitem` (:904-909).
#[pyfunction]
fn safe_getitem<'py>(obj: Bound<'py, PyAny>, key: Bound<'py, PyAny>) -> R<'py> {
    if is_str(&key) && key.call_method1("startswith", ("_",))?.is_truthy()? {
        return Err(PySyntaxError::new_err("Key starts with _"));
    }
    if is_meta_row(&obj)? {
        return Err(PyTypeError::new_err(format!(
            "'{}' object is not subscriptable",
            row_class(&obj)?
        )));
    }
    obj.get_item(key)
}

/// `_write` (:1014-1028).
#[pyfunction]
fn safe_write<'py>(py: Python<'py>, obj: Bound<'py, PyAny>) -> R<'py> {
    if obj.is_instance(guard_types(py)?.unwritable.bind(py))? {
        return Err(PySyntaxError::new_err(format!(
            "Not allowed to write to object {} of type {}",
            pystr(&obj)?,
            obj.get_type().str()?
        )));
    }
    Ok(obj)
}

/// `protected_inplacevar` (frappe:frappe/utils/inplacevar.py:111-124): `x += y` and its kin. An object
/// with an in-place method of its own is refused, unless it is a list or a set.
#[pyfunction]
fn safe_inplacevar<'py>(
    py: Python<'py>,
    op: Bound<'py, PyAny>,
    var: Bound<'py, PyAny>,
    expr: Bound<'py, PyAny>,
) -> R<'py> {
    let (slot, function) = match op.extract::<String>().unwrap_or_default().as_str() {
        "+=" => ("__iadd__", "iadd"),
        "-=" => ("__isub__", "isub"),
        "*=" => ("__imul__", "imul"),
        "/=" => ("__itruediv__", "itruediv"),
        "//=" => ("__ifloordiv__", "ifloordiv"),
        "%=" => ("__imod__", "imod"),
        "**=" => ("__ipow__", "ipow"),
        "<<=" => ("__ilshift__", "ilshift"),
        ">>=" => ("__irshift__", "irshift"),
        "&=" => ("__iand__", "iand"),
        "^=" => ("__ixor__", "ixor"),
        "|=" => ("__ior__", "ior"),
        _ => return Err(PyKeyError::new_err(op.unbind())),
    };
    if var.hasattr(slot)? && !var.is_instance_of::<PyList>() && !var.is_instance_of::<PySet>() {
        let class = match var.getattr("__class__") {
            Ok(class) => class,
            Err(e) if e.is_instance_of::<PyAttributeError>(py) => var.get_type().into_any(),
            Err(e) => return Err(e),
        };
        return Err(PyTypeError::new_err(format!(
            "Augmented assignment to {} objects is not allowed in untrusted code",
            pystr(&class.getattr("__name__")?)?
        )));
    }
    mattr(py, "operator", function)?.call1((var, expr))
}

// ---- what the namespaces hand out (safe_exec.py:320-392, 777-869) --------------------------------

/// `remove_unsafe_fields` (:320-321): a field with a bracket is a function call in SQL.
#[pyfunction]
fn safe_remove_excluded_fields<'py>(
    py: Python<'py>,
    fields: Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyList>> {
    let out = PyList::empty(py);
    for field in fields.try_iter()? {
        let field = field?;
        if !field.contains("(")? {
            out.append(field)?;
        }
    }
    Ok(out)
}

/// `safe_get_list` (:324-337). `run` is forced, so that a script cannot take the query unsent.
#[pyfunction]
fn safe_get_list<'py>(
    py: Python<'py>,
    args: Bound<'py, PyTuple>,
    kwargs: Bound<'py, PyDict>,
) -> R<'py> {
    let scrub = |fields: Bound<'py, PyAny>| sibling(py, "remove_unsafe_fields")?.call1((fields,));
    let mut args: Vec<Bound<'py, PyAny>> = args.iter().collect();
    if args.len() > 1 && args[1].is_instance_of::<PyList>() {
        args[1] = scrub(args[1].clone())?;
    }
    kwargs.set_item("run", true)?;
    if let Some(fields) = kwargs.get_item("fields")? {
        if fields.is_truthy()? {
            kwargs.set_item("fields", scrub(fields)?)?;
        }
    }
    crate::desk_assign::db(py)?
        .getattr("get_list")?
        .call(PyTuple::new(py, args)?, Some(&kwargs))
}

/// `safe_get_value` and `safe_get_single_value` (:385-392).
#[pyfunction]
fn safe_db_read<'py>(
    py: Python<'py>,
    method: &str,
    args: Bound<'py, PyTuple>,
    kwargs: Bound<'py, PyDict>,
) -> R<'py> {
    kwargs.set_item("run", true)?;
    crate::desk_assign::db(py)?
        .getattr(method)?
        .call(args, Some(&kwargs))
}

/// `safer_get_meta` (:348-353).
#[pyfunction]
fn safer_get_meta<'py>(
    py: Python<'py>,
    doctype: Bound<'py, PyAny>,
    cached: Bound<'py, PyAny>,
) -> R<'py> {
    assert_that(is_str(&doctype))?;
    assert_that(cached.is_instance_of::<PyBool>())?;
    let meta = frappe(py)?
        .getattr("get_meta")?
        .call((doctype,), Some(&kw(py, &[("cached", cached)])?))?;
    if meta.is_truthy()? {
        meta.call_method0("as_dict")
    } else {
        Ok(none(py))
    }
}

/// `safer_log_error` (:356-372): plain values only, and nothing of the row is handed back.
#[pyfunction]
fn safer_log_error<'py>(
    py: Python<'py>,
    title: Bound<'py, PyAny>,
    message: Bound<'py, PyAny>,
    reference_doctype: Bound<'py, PyAny>,
    reference_name: Bound<'py, PyAny>,
    defer_insert: Bound<'py, PyAny>,
) -> R<'py> {
    for text in [&title, &message, &reference_doctype] {
        assert_that(is_str(text) || text.is_none())?;
    }
    assert_that(
        is_str(&reference_name)
            || reference_name.is_none()
            || reference_name.is_instance_of::<pyo3::types::PyInt>(),
    )?;
    assert_that(defer_insert.is_instance_of::<PyBool>())?;
    frappe(py)?.getattr("log_error")?.call(
        (),
        Some(&kw(
            py,
            &[
                ("title", title),
                ("message", message),
                ("reference_doctype", reference_doctype),
                ("reference_name", reference_name),
                ("defer_insert", defer_insert),
            ],
        )?),
    )?;
    Ok(PyDict::new(py).into_any())
}

/// `safer_get_visible_columns` (:375-382): the table's own meta, never the one the caller passes.
#[pyfunction]
fn safer_get_visible_columns<'py>(
    py: Python<'py>,
    data: Bound<'py, PyAny>,
    df: Bound<'py, PyAny>,
) -> R<'py> {
    let options = df.call_method1("get", ("options",))?;
    if !options.is_truthy()? {
        return Ok(PyList::empty(py).into_any());
    }
    let meta = frappe(py)?.getattr("get_meta")?.call1((options,))?;
    let columns = sibling(py, "get_visible_columns")?.call1((data, meta, df))?;
    if columns.is_none() {
        return Ok(columns);
    }
    let out = PyList::empty(py);
    for column in columns.try_iter()? {
        let column = column?;
        if is_meta_row(&column)? {
            // stock's `as_dict()` of the row
            out.append(column.call_method0("copy")?)?;
        } else if column.is_instance_of::<PyDict>() {
            out.append(column)?;
        } else {
            out.append(column.call_method0("as_dict")?)?;
        }
    }
    Ok(out.into_any())
}

/// `get_hooks` (:854-862): a copy, so that a script cannot change what the process keeps.
#[pyfunction]
fn safe_get_hooks<'py>(
    py: Python<'py>,
    hook: Bound<'py, PyAny>,
    default: Bound<'py, PyAny>,
    app_name: Bound<'py, PyAny>,
) -> R<'py> {
    let hooks = frappe(py)?.getattr("get_hooks")?.call(
        (),
        Some(&kw(
            py,
            &[("hook", hook), ("default", default), ("app_name", app_name)],
        )?),
    )?;
    mattr(py, "copy", "deepcopy")?.call1((hooks,))
}

/// `read_sql` (:865-869).
#[pyfunction]
fn safe_read_sql<'py>(
    py: Python<'py>,
    query: Bound<'py, PyAny>,
    args: Bound<'py, PyTuple>,
    kwargs: Bound<'py, PyDict>,
) -> R<'py> {
    let query = query.str()?.into_any();
    sibling(py, "check_safe_sql_query")?.call1((&query,))?;
    let mut all = vec![query];
    all.extend(args.iter());
    crate::desk_assign::db(py)?
        .getattr("sql")?
        .call(PyTuple::new(py, all)?, Some(&kwargs))
}

/// `check_safe_sql_query` (:872-901), the check the query builder uses too (`qb::check_builder_sql`).
#[pyfunction]
fn safe_check_sql_query(py: Python<'_>, query: Bound<'_, PyAny>, throw: bool) -> PyResult<bool> {
    crate::qb::check_safe_sql_query(py, &query, throw)
}

/// `is_job_queued` (:777-785).
#[pyfunction]
fn safe_is_job_queued<'py>(
    py: Python<'py>,
    job_name: Bound<'py, PyAny>,
    queue: Bound<'py, PyAny>,
) -> R<'py> {
    let site = local(py)?.getattr("site")?;
    let queued = sibling(py, "get_jobs")?
        .call(
            (),
            Some(&kw(
                py,
                &[
                    ("site", site.clone()),
                    ("queue", queue),
                    ("key", s(py, "job_name")),
                ],
            )?),
        )?
        .call_method1("get", (site,))?;
    if queued.is_truthy()? {
        o(py, queued.contains(job_name)?)
    } else {
        Ok(queued)
    }
}

/// `call_with_form_dict` (:812-821): `frappe.form_dict` holds the call's arguments while it runs, and
/// is put back whatever happens.
#[pyfunction]
fn safe_call_with_form_dict<'py>(
    py: Python<'py>,
    function: Bound<'py, PyAny>,
    kwargs: Bound<'py, PyAny>,
) -> R<'py> {
    let local = local(py)?;
    let form_dict = match local_opt(py, "form_dict")? {
        Some(form) => form,
        None => frappe(py)?.getattr("_dict")?.call0()?,
    };
    if kwargs.is_truthy()? {
        let merged = form_dict
            .call_method0("copy")?
            .call_method1("update", (kwargs,))?;
        local.setattr("form_dict", merged)?;
    }
    let result = function.call0();
    local.setattr("form_dict", form_dict)?;
    result
}

// ---- requests a script sends (safe_exec.py:400-514) ----------------------------------------------

fn blocked(py: Python<'_>, message: &str) -> PyErr {
    match sibling(py, "BlockedRequest").and_then(|class| class.call1((message,))) {
        Ok(value) => PyErr::from_value(value),
        Err(e) => e,
    }
}

/// `validate_request_address` (:410-419), with Python's `ipaddress`, as stock.
#[pyfunction]
fn safe_validate_request_address(py: Python<'_>, ip: Bound<'_, PyAny>) -> PyResult<()> {
    let address = match mattr(py, "ipaddress", "ip_address")?.call1((&ip,)) {
        Ok(address) => address,
        Err(e) if e.is_instance_of::<PyValueError>(py) => {
            return Err(blocked(
                py,
                &format!("Could not parse address: {}", pystr(&ip)?),
            ))
        }
        Err(e) => return Err(e),
    };
    if !address.getattr("is_global")?.is_truthy()? {
        return Err(blocked(
            py,
            "Requests to internal network addresses are not permitted",
        ));
    }
    Ok(())
}

/// `validate_request_url` (:422-450): every address of the name has to be a public one.
#[pyfunction]
fn safe_validate_request_url(py: Python<'_>, url: Bound<'_, PyAny>) -> PyResult<()> {
    let parsed = mattr(py, "urllib.parse", "urlparse")?.call1((url,))?;
    let scheme = parsed.getattr("scheme")?;
    if !sibling(py, "ALLOWED_SCHEMES")?.contains(&scheme)? {
        return Err(blocked(
            py,
            &format!("URL scheme '{}' is not permitted", pystr(&scheme)?),
        ));
    }
    let hostname = parsed.getattr("hostname")?;
    if !hostname.is_truthy()? {
        return Err(blocked(py, "Invalid URL: no hostname"));
    }
    let port = match parsed.getattr("port") {
        Ok(port) if port.is_truthy()? => port,
        Ok(_) => o(py, if scheme.eq("https")? { 443 } else { 80 })?,
        Err(e) if e.is_instance_of::<PyValueError>(py) => {
            return Err(blocked(py, "Invalid URL: bad port"))
        }
        Err(e) => return Err(e),
    };
    let socket = py.module("socket")?;
    let unresolved = |py| -> PyResult<PyErr> {
        Ok(blocked(
            py,
            &format!("Could not resolve host: {}", pystr(&hostname)?),
        ))
    };
    let found = socket.getattr("getaddrinfo")?.call(
        (&hostname, port),
        Some(&kw(py, &[("proto", socket.getattr("IPPROTO_TCP")?)])?),
    );
    let found = match found {
        Ok(found) => found,
        Err(e) if e.is_instance(py, &socket.getattr("gaierror")?) => return Err(unresolved(py)?),
        Err(e) => return Err(e),
    };
    if !found.is_truthy()? {
        return Err(unresolved(py)?);
    }
    let check = sibling(py, "validate_request_address")?;
    for record in found.try_iter()? {
        check.call1((record?.get_item(4)?.get_item(0)?,))?;
    }
    Ok(())
}

/// `make_safe_request` (:510-514).
#[pyfunction]
fn safe_make_request<'py>(
    py: Python<'py>,
    method: Bound<'py, PyAny>,
    url: Bound<'py, PyAny>,
    kwargs: Bound<'py, PyDict>,
) -> R<'py> {
    sibling(py, "validate_request_url")?.call1((&url,))?;
    let timeout = kwargs.get_item("timeout")?;
    if timeout.is_none_or(|t| t.is_none()) {
        kwargs.set_item("timeout", sibling(py, "SAFE_REQUEST_TIMEOUT")?)?;
    }
    if kwargs.contains("session")? {
        // What CPython says to `make_request(..., session=..., **{"session": ...})`.
        return Err(PyTypeError::new_err(
            "frappe.integrations.utils.make_request() got multiple values for keyword argument 'session'",
        ));
    }
    kwargs.set_item("session", sibling(py, "get_safe_request_session")?.call0()?)?;
    mattr(py, "frappe.integrations.utils", "make_request")?.call((method, url), Some(&kwargs))
}

/// The request of `make_request` (frappe:frappe/integrations/utils.py:65-86) and what it makes of the
/// answer: a dict of a query string for one exact type of plain text, the value of JSON, the text of
/// anything else, or None.
#[pyfunction]
#[allow(clippy::too_many_arguments)]
fn integrations_send<'py>(
    py: Python<'py>,
    session: Bound<'py, PyAny>,
    method: Bound<'py, PyAny>,
    url: Bound<'py, PyAny>,
    auth: Bound<'py, PyAny>,
    headers: Bound<'py, PyAny>,
    data: Bound<'py, PyAny>,
    json: Bound<'py, PyAny>,
    params: Bound<'py, PyAny>,
    timeout: Bound<'py, PyAny>,
) -> R<'py> {
    let or = |value: Bound<'py, PyAny>, default: Bound<'py, PyAny>| -> R<'py> {
        Ok(if value.is_truthy()? { value } else { default })
    };
    let response = session.getattr("request")?.call(
        (method, url),
        Some(&kw(
            py,
            &[
                ("data", or(data, PyDict::new(py).into_any())?),
                ("auth", or(auth, s(py, ""))?),
                ("headers", or(headers, PyDict::new(py).into_any())?),
                ("json", json),
                ("params", params),
                ("timeout", timeout),
            ],
        )?),
    )?;
    frappe(py)?
        .getattr("flags")?
        .setattr("integration_request", &response)?;
    response.call_method0("raise_for_status")?;
    let kind = response
        .getattr("headers")?
        .call_method1("get", ("content-type",))?;
    if !kind.is_truthy()? {
        return Ok(none(py));
    }
    if kind.eq("text/plain; charset=utf-8")? {
        return mattr(py, "urllib.parse", "parse_qs")?.call1((response.getattr("text")?,));
    }
    let kind = pystr(&kind)?;
    let is_json = kind.starts_with("application/")
        && kind.split(';').next().is_some_and(|k| k.ends_with("json"));
    if is_json {
        return response.call_method0("json");
    }
    let text = response.getattr("text")?;
    Ok(if text.is_truthy()? { text } else { none(py) })
}

// ---- names that are not built yet (decision 0008) ------------------------------------------------

/// The placeholders, and the unbuilt attributes, that a script or template reached in this process. The
/// names are the namespaces' and those of `stock_attributes.txt`, so the set is bounded.
static REACHED: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());

/// A name stock's namespace has and RFrappe has not built. It is in the namespace only, never in the
/// module it stands for. Using it records the name first, here and in the log, because a script can
/// swallow the error and `render_template` rewrites its text.
#[pyclass(name = "NotBuilt", module = "frappe._core", frozen)]
struct NotBuilt {
    name: &'static str,
    line: &'static str,
}

/// Record that a script or template reached `name`, and the error to raise for it.
pub(crate) fn reached(py: Python<'_>, name: &str, line: &str) -> PyErr {
    let first = REACHED
        .lock()
        .map(|mut names| names.insert(name.to_string()))
        .unwrap_or(true);
    let msg = format!("{name} ({line}) is not built in RFrappe yet");
    if first {
        // A failure to log must not hide the error itself.
        let _ = mattr(py, "frappe.utils.logger", "get_logger")
            .and_then(|get| get.call1(("safe-exec",)))
            .and_then(|log| log.call_method1("error", (&msg,)));
    }
    PyNotImplementedError::new_err(msg)
}

impl NotBuilt {
    fn reached(&self, py: Python<'_>) -> PyErr {
        reached(py, self.name, self.line)
    }
}

#[pymethods]
impl NotBuilt {
    #[pyo3(signature = (*_args, **_kwargs))]
    fn __call__(
        &self,
        py: Python<'_>,
        _args: &Bound<'_, PyTuple>,
        _kwargs: Option<&Bound<'_, PyDict>>,
    ) -> PyResult<()> {
        Err(self.reached(py))
    }

    /// Python and Jinja probe any object for a few names; those are answered as for a function.
    fn __getattr__(&self, py: Python<'_>, name: &str) -> PyResult<()> {
        let probe = name.starts_with("__")
            || ["unsafe_callable", "alters_data", "jinja_pass_arg"].contains(&name);
        if probe {
            return Err(PyAttributeError::new_err(name.to_string()));
        }
        Err(self.reached(py))
    }

    fn __repr__(&self, py: Python<'_>) -> String {
        let _ = self.reached(py);
        format!("<{} is not built in RFrappe>", self.name)
    }
}

/// The names of stock's namespaces that RFrappe has not built, with stock's line for each.
const NOT_BUILT: [(&str, &str); 9] = [
    ("frappe.sendmail", "frappe:frappe/email/__init__.py"),
    ("frappe.get_print", "frappe:frappe/utils/print_utils.py"),
    ("frappe.attach_print", "frappe:frappe/utils/print_utils.py"),
    (
        "frappe.get_identicon",
        "frappe:frappe/utils/__init__.py:386-390",
    ),
    (
        "frappe.website.get_boot_data",
        "frappe:frappe/website/utils.py:199-230",
    ),
    (
        "frappe.website.get_home_page",
        "frappe:frappe/website/utils.py:116-157",
    ),
    ("get_toc", "frappe:frappe/website/utils.py:266-273"),
    ("get_next_link", "frappe:frappe/website/utils.py:276-297"),
    ("FrappeClient", "frappe:frappe/frappeclient.py:28-407"),
];

#[pyfunction]
fn safe_not_built(name: &str) -> PyResult<NotBuilt> {
    NOT_BUILT
        .iter()
        .find(|(known, _)| *known == name)
        .map(|(name, line)| NotBuilt { name, line })
        .ok_or_else(|| PyValueError::new_err(format!("{name} is not a listed placeholder")))
}

/// The placeholders reached so far, and with `clear` an empty list from here on: for the comparison
/// harness, which fails on any.
#[pyfunction]
#[pyo3(signature = (clear = false))]
fn safe_not_built_reached(clear: bool) -> Vec<String> {
    let Ok(mut names) = REACHED.lock() else {
        return Vec::new();
    };
    let out = names.iter().cloned().collect();
    if clear {
        names.clear();
    }
    out
}

pub(crate) fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    macro_rules! add {
        ($($f:ident),* $(,)?) => { $( m.add_function(wrap_pyfunction!($f, m)?)?; )* };
    }
    m.add_class::<NotBuilt>()?;
    add!(
        safe_is_safe_exec_enabled,
        safe_is_render_exec_enabled,
        safe_exec_prepare,
        safe_eval_prepare,
        safe_validate_syntax,
        safe_remove_excluded_utils,
        safe_refused_attributes,
        safe_expression_document_methods,
        safe_validate_document_attribute,
        safe_copy_if_container,
        safe_getattr_script,
        safe_getattr_eval,
        safe_get_document_field,
        safe_getitem,
        safe_write,
        safe_inplacevar,
        safe_remove_excluded_fields,
        safe_get_list,
        safe_db_read,
        safer_get_meta,
        safe_is_dict_only,
        safer_log_error,
        safer_get_visible_columns,
        safe_get_hooks,
        safe_read_sql,
        safe_check_sql_query,
        safe_is_job_queued,
        safe_call_with_form_dict,
        safe_validate_request_address,
        safe_validate_request_url,
        safe_make_request,
        integrations_send,
        safe_not_built,
        safe_not_built_reached,
    );
    Ok(())
}
