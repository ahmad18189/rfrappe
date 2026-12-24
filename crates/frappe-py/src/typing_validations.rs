//! The whitelist's argument type validation (frappe:frappe/utils/typing_validations.py):
//! `transform_parameter_types` (:100-182), `qualified_name` (:46-62) and `raise_type_error`
//! (:65-81). Stock validates each value with pydantic's `TypeAdapter`; that adapter stays in
//! Python (`frappe.utils.typing_validations.TypeAdapter`, the pinned pydantic 2.12.5), as
//! sql_metadata's Parser does in batch 5a: the coercions are pydantic's, not Frappe's. What Rust
//! owns is Frappe's part: which arguments are checked, the slack for `bool`, the default's type
//! added to the accepted types, the error and the casted values put back. BOT-03 batch 5a (QA B1).

use crate::imports::Modules;
use crate::utils::{frappe, s};
use pyo3::exceptions::PyTypeError;
use pyo3::prelude::*;
use pyo3::types::{PyDict, PyList, PyString, PyTuple};

fn module(py: Python<'_>) -> PyResult<Bound<'_, PyModule>> {
    py.module("frappe.utils.typing_validations")
}

/// `qualified_name(obj)` (typing_validations.py:46-62). Returns the object itself for the
/// `typing` and `types` modules, as stock does (the f-string then formats it).
#[pyfunction]
pub(crate) fn qualified_name<'py>(
    py: Python<'py>,
    obj: Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyAny>> {
    let isclass = py
        .module("inspect")?
        .getattr("isclass")?
        .call1((&obj,))?
        .is_truthy()?;
    let discovered = if isclass {
        obj.clone()
    } else {
        obj.get_type().into_any()
    };
    let module: String = discovered.getattr("__module__")?.str()?.extract()?;
    let qualname: String = discovered.getattr("__qualname__")?.str()?.extract()?;
    Ok(match module.as_str() {
        "typing" | "types" => obj,
        "builtins" => s(py, &qualname),
        _ => s(py, &format!("{module}.{qualname}")),
    })
}

/// `raise_type_error(...)` (typing_validations.py:65-81): FrappeTypeError from the pydantic or
/// TypeError exception, if any.
fn type_error(
    py: Python<'_>,
    func: &Bound<'_, PyAny>,
    arg_name: &Bound<'_, PyAny>,
    arg_type: &Bound<'_, PyAny>,
    arg_value: &Bound<'_, PyAny>,
    cause: Option<PyErr>,
) -> PyResult<PyErr> {
    let module = func.getattr("__module__")?.str()?;
    let qualname = func.getattr("__qualname__")?.str()?;
    let expected = qualified_name(py, arg_type.clone())?.str()?;
    let got = qualified_name(py, arg_value.clone())?.str()?;
    let msg = format!(
        "Argument '{}' in '{}.{}' should be of type '{}' but got '{}' instead.",
        arg_name.str()?,
        module,
        qualname,
        expected,
        got
    );
    let err = PyErr::from_value(
        py.module("frappe.exceptions")?
            .getattr("FrappeTypeError")?
            .call1((msg,))?,
    );
    err.set_cause(py, cause);
    Ok(err)
}

#[pyfunction]
#[pyo3(name = "raise_type_error", signature = (func, arg_name, arg_type, arg_value, current_exception=None))]
fn raise_type_error_py(
    py: Python<'_>,
    func: Bound<'_, PyAny>,
    arg_name: Bound<'_, PyAny>,
    arg_type: Bound<'_, PyAny>,
    arg_value: Bound<'_, PyAny>,
    current_exception: Option<Bound<'_, PyAny>>,
) -> PyResult<()> {
    let cause = current_exception
        .filter(|e| !e.is_none())
        .map(PyErr::from_value);
    Err(type_error(
        py, &func, &arg_name, &arg_type, &arg_value, cause,
    )?)
}

/// `transform_parameter_types(func, args, kwargs)` (typing_validations.py:100-182). Returns
/// `(new_args, new_kwargs)`: a list and the same kwargs dict, changed in place, as stock's.
#[pyfunction]
pub(crate) fn transform_parameter_types<'py>(
    py: Python<'py>,
    func: Bound<'py, PyAny>,
    args: Bound<'py, PyTuple>,
    kwargs: Bound<'py, PyDict>,
) -> PyResult<Bound<'py, PyTuple>> {
    let annotations = func.getattr("__annotations__")?;
    let n = annotations.len()?;
    if (args.is_empty() && kwargs.is_empty())
        || !annotations.is_truthy()?
        || (n == 1 && annotations.contains("return")?)
    {
        return PyTuple::new(py, [args.into_any(), kwargs.into_any()]);
    }
    let pydantic_error = py.module("pydantic")?.getattr("ValidationError")?;
    let new_args = PyList::new(py, args.iter())?;
    let new_kwargs = kwargs.clone();

    let mut arg_names: Option<Bound<'py, PyAny>> = None;
    let prepared = if !args.is_empty() {
        let code = func.getattr("__code__")?;
        let argcount: usize = code.getattr("co_argcount")?.extract()?;
        let names = code
            .getattr("co_varnames")?
            .get_item(pyo3::types::PySlice::new(py, 0, argcount as isize, 1))?;
        let prepared = PyDict::new(py);
        for (name, value) in names.try_iter()?.zip(args.iter()) {
            prepared.set_item(name?, value)?;
        }
        if !kwargs.is_empty() {
            prepared.call_method1("update", (&kwargs,))?;
        }
        arg_names = Some(names);
        prepared
    } else {
        kwargs.clone()
    };

    let f = frappe(py)?;
    let func_params = f
        .getattr("_get_cached_signature_params")?
        .call1((&func,))?
        .get_item(0)?;
    let typing = py.module("typing")?;
    let forward_ref_or_str = PyTuple::new(
        py,
        [
            typing.getattr("ForwardRef")?,
            py.get_type::<PyString>().into_any(),
        ],
    )?;
    let union = typing.getattr("Union")?;
    let tv = module(py)?;
    let slack = tv.getattr("SLACK_DICT")?;
    let is_mock = tv.getattr("is_mock")?;
    let type_adapter = tv.getattr("TypeAdapter")?;
    let empty = py.module("inspect")?.getattr("_empty")?;
    let ellipsis = py.Ellipsis();

    for item in annotations.call_method0("items")?.try_iter()? {
        let (current_arg, mut current_type): (Bound<'py, PyAny>, Bound<'py, PyAny>) =
            item?.extract()?;
        if !prepared.contains(&current_arg)? {
            continue;
        }
        let value = prepared.get_item(&current_arg)?.expect("checked above");
        if current_type.is_instance(&forward_ref_or_str)? {
            continue;
        }
        let type_args = match current_type.getattr_opt("__args__")? {
            Some(a) => a,
            None => PyList::empty(py).into_any(),
        };
        let mut skip = false;
        for x in type_args.try_iter()? {
            if x?.is_instance(&forward_ref_or_str)? {
                skip = true;
                break;
            }
        }
        if skip || is_mock.call1((&value,))?.is_truthy()? {
            continue;
        }
        if slack.contains(&current_type)? {
            current_type = slack.get_item(&current_type)?;
        }
        // AttributeError on None, as stock's `param_def.default` (a name with no parameter).
        let default = func_params
            .call_method1("get", (&current_arg,))?
            .getattr("default")?;
        let is_tuple = current_type.is_instance_of::<PyTuple>();
        if !default.is(&empty) {
            let default_type = default.get_type().into_any();
            if is_tuple {
                let t = current_type.cast::<PyTuple>()?.clone();
                let types = if t.contains(&default_type)? {
                    t
                } else {
                    let mut v: Vec<Bound<'py, PyAny>> = t.iter().collect();
                    v.push(default_type);
                    PyTuple::new(py, v)?
                };
                current_type = union.get_item(types)?;
            } else if default.ne(&current_type)? {
                current_type = union.get_item(PyTuple::new(py, [current_type, default_type])?)?;
            }
        } else if is_tuple {
            current_type = union.get_item(&current_type)?;
        }

        let after = match type_adapter
            .call1((&current_type,))
            .and_then(|a| a.call_method1("validate_python", (&value,)))
        {
            Ok(v) => v,
            Err(e) if e.is_instance_of::<PyTypeError>(py) || e.is_instance(py, &pydantic_error) => {
                return Err(type_error(
                    py,
                    &func,
                    &current_arg,
                    &current_type,
                    &value,
                    Some(e),
                )?);
            }
            Err(e) => return Err(e),
        };
        if after.is(&ellipsis) {
            return Err(type_error(
                py,
                &func,
                &current_arg,
                &current_type,
                &value,
                None,
            )?);
        }
        if kwargs.contains(&current_arg)? {
            new_kwargs.set_item(&current_arg, after)?;
        } else {
            let names = arg_names.as_ref().expect("a positional argument has names");
            let index: usize = names.call_method1("index", (&current_arg,))?.extract()?;
            new_args.set_item(index, after)?;
        }
    }
    PyTuple::new(py, [new_args.into_any(), new_kwargs.into_any()])
}

pub(crate) fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_function(wrap_pyfunction!(transform_parameter_types, module)?)?;
    module.add_function(wrap_pyfunction!(qualified_name, module)?)?;
    module.add_function(wrap_pyfunction!(raise_type_error_py, module)?)?;
    Ok(())
}
