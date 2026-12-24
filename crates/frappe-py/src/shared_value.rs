//! What RFrappe writes to and reads from the Redis cache it shares with stock (decision 0005): a
//! value is pickled with stock's protocol only if every object in it is of a type both
//! implementations define alike, by exact type, and a pickle is loaded only if it names nothing
//! else. Anything else fails visibly with the key and the type: it is not written, and a value a
//! stock worker wrote is neither guessed at nor taken for a miss.
//!
//! The types: `str`, `int`, `float`, `bool`, `None`, `bytes`, `list`, `tuple`, `dict`, `set`,
//! `frozenset`, `frappe._dict` (`frappe.types.frappedict._dict` in both), `datetime.date`,
//! `datetime`, `time`, `timedelta`, `Decimal` and `UUID`; a `datetime` or `time` with a tzinfo only
//! if that is a `datetime.timezone` or a `zoneinfo.ZoneInfo`.

use crate::desk_assign::mattr;
use crate::utils::R;
use pyo3::prelude::*;
use pyo3::sync::PyOnceLock;
use pyo3::types::PyType;
use std::collections::HashSet;

/// `DEFAULT_PICKLE_PROTOCOL` (frappe:frappe/utils/redis_wrapper.py:22).
const PICKLE_PROTOCOL: i32 = 5;

struct Types {
    /// Types with no parts to look into.
    leaf: Vec<Py<PyType>>,
    sequence: Vec<Py<PyType>>,
    mapping: Vec<Py<PyType>>,
    /// `datetime`, `time`: their tzinfo is checked against `zone`.
    zoned: Vec<Py<PyType>>,
    zone: Vec<Py<PyType>>,
}

fn types(py: Python<'_>) -> PyResult<&'static Types> {
    static TYPES: PyOnceLock<Types> = PyOnceLock::new();
    TYPES.get_or_try_init(py, || {
        let load = |names: &[(&str, &str)]| -> PyResult<Vec<Py<PyType>>> {
            names
                .iter()
                .map(|(m, n)| Ok(mattr(py, m, n)?.cast_into::<PyType>()?.unbind()))
                .collect()
        };
        Ok(Types {
            leaf: load(&[
                ("builtins", "str"),
                ("builtins", "int"),
                ("builtins", "float"),
                ("builtins", "bool"),
                ("types", "NoneType"),
                ("builtins", "bytes"),
                ("datetime", "date"),
                ("datetime", "timedelta"),
                ("decimal", "Decimal"),
                ("uuid", "UUID"),
            ])?,
            sequence: load(&[
                ("builtins", "list"),
                ("builtins", "tuple"),
                ("builtins", "set"),
                ("builtins", "frozenset"),
            ])?,
            mapping: load(&[("builtins", "dict"), ("frappe.types.frappedict", "_dict")])?,
            zoned: load(&[("datetime", "datetime"), ("datetime", "time")])?,
            zone: load(&[("datetime", "timezone"), ("zoneinfo", "ZoneInfo")])?,
        })
    })
}

fn one_of(py: Python<'_>, ty: &Bound<'_, PyType>, types: &[Py<PyType>]) -> bool {
    types.iter().any(|t| ty.is(t.bind(py)))
}

/// The first type in `value` that is not shared, or None. A loop and not a recursion: how deep a value
/// may be is for `pickle` to say, in its own words. `seen` holds the containers already entered, so a
/// value that contains itself ends.
fn refused(value: &Bound<'_, PyAny>) -> PyResult<Option<String>> {
    let py = value.py();
    let t = types(py)?;
    let mut seen = HashSet::new();
    // What is still to look at, the next one last.
    let mut waiting = vec![value.clone()];
    while let Some(value) = waiting.pop() {
        let ty = value.get_type();
        if one_of(py, &ty, &t.leaf) {
            continue;
        }
        if one_of(py, &ty, &t.zoned) {
            let zone = value.getattr("tzinfo")?;
            if zone.is_none() || one_of(py, &zone.get_type(), &t.zone) {
                continue;
            }
            return type_name(&zone.get_type()).map(Some);
        }
        let mapping = one_of(py, &ty, &t.mapping);
        if !mapping && !one_of(py, &ty, &t.sequence) {
            return type_name(&ty).map(Some);
        }
        if !seen.insert(value.as_ptr() as usize) {
            continue;
        }
        let first = waiting.len();
        if mapping {
            for part in value.call_method0("items")?.try_iter()? {
                let part = part?;
                waiting.push(part.get_item(0)?);
                waiting.push(part.get_item(1)?);
            }
        } else {
            for part in value.try_iter()? {
                waiting.push(part?);
            }
        }
        waiting[first..].reverse();
    }
    Ok(None)
}

fn type_name(ty: &Bound<'_, PyType>) -> PyResult<String> {
    Ok(format!(
        "{}.{}",
        ty.getattr("__module__")?.str()?,
        ty.getattr("__qualname__")?.str()?
    ))
}

/// The first type in `value` that is not shared, or None: for a caller that can do without storing
/// the value (`form_meta`).
#[pyfunction]
#[pyo3(name = "cache_refused_type")]
pub(crate) fn refused_type(value: &Bound<'_, PyAny>) -> PyResult<Option<String>> {
    refused(value)
}

/// NotImplementedError unless `value` is made of the shared types only.
fn check(key: &str, value: &Bound<'_, PyAny>) -> PyResult<()> {
    match refused_type(value)? {
        None => Ok(()),
        Some(found) => Err(pyo3::exceptions::PyNotImplementedError::new_err(format!(
            "frappe.cache: the value for {key} holds a {found}, which RFrappe does not write to \
             the cache it shares with stock Frappe (only plain data is shared)"
        ))),
    }
}

/// `pickle.dumps(value, protocol=5)`, of a checked value.
pub(crate) fn dumps<'py>(key: &str, value: &Bound<'py, PyAny>) -> R<'py> {
    check(key, value)?;
    let py = value.py();
    let protocol = PICKLE_PROTOCOL.into_pyobject(py)?.into_any();
    crate::imports::in_frame(&mattr(py, "pickle", "dumps")?, &[value.clone(), protocol])
}

/// `pickle.loads(raw)`, of a pickle that names the shared types only
/// (`frappe.utils.redis_wrapper._SharedUnpickler`).
pub(crate) fn loads<'py>(key: &str, raw: &Bound<'py, PyAny>) -> R<'py> {
    mattr(raw.py(), "frappe.utils.redis_wrapper", "_loads")?.call1((key, raw))
}

pub(crate) fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_function(wrap_pyfunction!(refused_type, module)?)
}
