//! Conversions between Python values and the plain data the `frappe_core` kernels take.

use crate::imports::Modules;
use frappe_core::hooks::HookValue;
use frappe_core::value::Val;
use pyo3::exceptions::PyNotImplementedError;
use pyo3::prelude::*;
use pyo3::types::{PyBool, PyDict, PyFloat, PyInt, PyList, PyString, PyTuple};
use serde_json::{Map, Number, Value};

/// A field value for the kernels.
pub fn to_val(obj: &Bound<'_, PyAny>) -> Val {
    if obj.is_none() {
        Val::Null
    } else if obj.is_instance_of::<PyBool>() || obj.is_instance_of::<PyInt>() {
        obj.extract::<i64>()
            .map(Val::Int)
            .unwrap_or_else(|_| Val::Other(obj.str().map(|s| s.to_string()).unwrap_or_default()))
    } else if obj.is_instance_of::<PyFloat>() {
        obj.extract::<f64>()
            .map(Val::Float)
            .unwrap_or(Val::Float(0.0))
    } else if obj.is_instance_of::<PyString>() {
        Val::Str(obj.extract::<String>().unwrap_or_default())
    } else if obj.is_instance_of::<PyList>() || obj.is_instance_of::<PyTuple>() {
        Val::List(obj.len().unwrap_or(0))
    } else if obj.get_type().name().is_ok_and(|n| n == "Decimal") {
        obj.extract::<f64>()
            .map(Val::Float)
            .unwrap_or(Val::Float(0.0))
    } else {
        Val::Other(obj.str().map(|s| s.to_string()).unwrap_or_default())
    }
}

/// A row value as JSON: numbers, text and None as they are, anything else as `str()`
/// (`json_handler`, `frappe:frappe/utils/response.py:222-226`, for dates and times).
pub fn to_json(obj: &Bound<'_, PyAny>) -> PyResult<Value> {
    let _level = crate::recursion::enter(obj.py())?;
    Ok(if obj.is_none() {
        Value::Null
    } else if obj.is_instance_of::<PyBool>() {
        Value::Bool(obj.extract::<bool>().unwrap_or(false))
    } else if obj.is_instance_of::<PyInt>() {
        match obj.extract::<i64>() {
            Ok(i) => Value::Number(i.into()),
            Err(_) => Value::String(obj.str().map(|s| s.to_string()).unwrap_or_default()),
        }
    } else if obj.is_instance_of::<PyFloat>() || obj.get_type().name().is_ok_and(|n| n == "Decimal")
    {
        obj.extract::<f64>()
            .ok()
            .and_then(Number::from_f64)
            .map(Value::Number)
            .unwrap_or(Value::Null)
    } else if obj.is_instance_of::<PyString>() {
        Value::String(obj.extract::<String>().unwrap_or_default())
    } else if let Ok(dict) = obj.cast::<PyDict>() {
        Value::Object(dict_to_json(dict)?)
    } else if obj.is_instance_of::<PyList>() || obj.is_instance_of::<PyTuple>() {
        Value::Array(
            obj.try_iter()?
                .map(|v| to_json(&v?))
                .collect::<PyResult<_>>()?,
        )
    } else {
        Value::String(obj.str().map(|s| s.to_string()).unwrap_or_default())
    })
}

pub fn dict_to_json(dict: &Bound<'_, PyDict>) -> PyResult<Map<String, Value>> {
    let mut out = Map::new();
    for (k, v) in dict.iter() {
        if let Ok(k) = k.extract::<String>() {
            out.insert(k, to_json(&v)?);
        }
    }
    Ok(out)
}

/// A JSON value as Python builds it from `json.loads`.
pub fn json_to_py<'py>(py: Python<'py>, value: &Value) -> PyResult<Bound<'py, PyAny>> {
    let _level = crate::recursion::enter(py)?;
    Ok(match value {
        Value::Null => py.None().into_bound(py),
        Value::Bool(b) => PyBool::new(py, *b).to_owned().into_any(),
        Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                i.into_pyobject(py)?.into_any()
            } else {
                n.as_f64().unwrap_or(0.0).into_pyobject(py)?.into_any()
            }
        }
        Value::String(s) => PyString::new(py, s).into_any(),
        Value::Array(items) => {
            let list = PyList::empty(py);
            for item in items {
                list.append(json_to_py(py, item)?)?;
            }
            list.into_any()
        }
        Value::Object(map) => frappe_dict(py, map)?,
    })
}

/// A `frappe._dict` from a JSON object.
pub fn frappe_dict<'py>(py: Python<'py>, map: &Map<String, Value>) -> PyResult<Bound<'py, PyAny>> {
    let dict = py.module("frappe")?.getattr("_dict")?.call0()?;
    for (k, v) in map {
        dict.set_item(k, json_to_py(py, v)?)?;
    }
    Ok(dict)
}

/// A hook value from Python (decision 0003: tagged tree; other types fail visibly).
pub fn to_hook(obj: &Bound<'_, PyAny>, app: &str, hook: &str) -> PyResult<HookValue> {
    let _level = crate::recursion::enter(obj.py())?;
    let fail = || {
        PyNotImplementedError::new_err(format!(
            "hook {hook:?} of app {app:?} has a value of type {} that RFrappe does not carry",
            obj.get_type()
                .name()
                .map(|n| n.to_string())
                .unwrap_or_default()
        ))
    };
    Ok(if obj.is_none() {
        HookValue::None
    } else if obj.is_instance_of::<PyBool>() {
        HookValue::Bool(obj.extract()?)
    } else if obj.is_instance_of::<PyInt>() {
        HookValue::Int(obj.extract()?)
    } else if obj.is_instance_of::<PyFloat>() {
        HookValue::Float(obj.extract()?)
    } else if obj.is_instance_of::<PyString>() {
        HookValue::Str(obj.extract()?)
    } else if let Ok(list) = obj.cast::<PyList>() {
        HookValue::List(
            list.iter()
                .map(|v| to_hook(&v, app, hook))
                .collect::<PyResult<_>>()?,
        )
    } else if let Ok(tuple) = obj.cast::<PyTuple>() {
        HookValue::Tuple(
            tuple
                .iter()
                .map(|v| to_hook(&v, app, hook))
                .collect::<PyResult<_>>()?,
        )
    } else if let Ok(dict) = obj.cast::<PyDict>() {
        let mut items = Vec::new();
        for (k, v) in dict.iter() {
            items.push((to_hook(&k, app, hook)?, to_hook(&v, app, hook)?));
        }
        HookValue::Dict(items)
    } else {
        return Err(fail());
    })
}

/// A hook value as the Python app reads it: lists, tuples, `frappe._dict` for dicts.
pub fn hook_to_py<'py>(py: Python<'py>, value: &HookValue) -> PyResult<Bound<'py, PyAny>> {
    let _level = crate::recursion::enter(py)?;
    Ok(match value {
        HookValue::None => py.None().into_bound(py),
        HookValue::Bool(b) => PyBool::new(py, *b).to_owned().into_any(),
        HookValue::Int(i) => i.into_pyobject(py)?.into_any(),
        HookValue::Float(f) => f.into_pyobject(py)?.into_any(),
        HookValue::Str(s) => PyString::new(py, s).into_any(),
        HookValue::List(items) => {
            let list = PyList::empty(py);
            for item in items {
                list.append(hook_to_py(py, item)?)?;
            }
            list.into_any()
        }
        HookValue::Tuple(items) => {
            let items: Vec<_> = items
                .iter()
                .map(|v| hook_to_py(py, v))
                .collect::<PyResult<_>>()?;
            PyTuple::new(py, items)?.into_any()
        }
        HookValue::Dict(items) => {
            let dict = py.module("frappe")?.getattr("_dict")?.call0()?;
            for (k, v) in items {
                dict.set_item(hook_to_py(py, k)?, hook_to_py(py, v)?)?;
            }
            dict
        }
    })
}
