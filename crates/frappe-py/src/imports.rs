//! `Modules::module`: how this crate reaches a Python module.
//!
//! `Python::import` is CPython's `PyImport_Import`, which takes `__import__` from the builtins of the
//! Python frame that is running. RestrictedPython gives a server script's frame builtins without it, and
//! an expression's frame has none at all, so a Rust function called straight from one of them
//! (`frappe.db.get_value(...)` in a script) would fail with `KeyError: '__import__'`. A Python method, as
//! stock has there, runs in a frame of its own. So the lookup here does not ask the frame: it reads
//! `sys.modules`, and what is not there yet is imported by `importlib.import_module`, a Python function.
//!
//! A few C functions of the standard library import something themselves and fail in the same way:
//! `strftime`, `strptime`, `date.today`, and `pickle` with any class in the value. `in_frame` calls them
//! from an ordinary Python frame.

use pyo3::prelude::*;
use pyo3::sync::PyOnceLock;
use pyo3::types::{PyDict, PyModule, PyTime, PyTuple};

struct Importer {
    modules: Py<PyDict>,
    import_module: Py<PyAny>,
    /// `def call(function, *args): return function(*args)`
    call: Py<PyAny>,
}

static IMPORTER: PyOnceLock<Importer> = PyOnceLock::new();

/// Called while `_core` itself is imported, when the frame is the import system's.
#[allow(clippy::disallowed_methods)] // The one place that may: `module` is not ready before this.
pub(crate) fn init(py: Python<'_>) -> PyResult<()> {
    IMPORTER.get_or_try_init(py, || {
        Ok::<_, PyErr>(Importer {
            modules: py
                .import("sys")?
                .getattr("modules")?
                .cast_into::<PyDict>()?
                .unbind(),
            import_module: py.import("importlib")?.getattr("import_module")?.unbind(),
            call: PyModule::from_code(
                py,
                c"def call(function, *args):\n\treturn function(*args)\n",
                c"frappe/_core_frame.py",
                c"frappe._core_frame",
            )?
            .getattr("call")?
            .unbind(),
        })
    })?;
    // PyO3 imports `datetime` the first time it is asked for one of its types.
    PyTime::new(py, 0, 0, 0, 0, None)?;
    Ok(())
}

/// `function(*args)`, from a frame that has Python's builtins.
pub(crate) fn in_frame<'py>(
    function: &Bound<'py, PyAny>,
    args: &[Bound<'py, PyAny>],
) -> PyResult<Bound<'py, PyAny>> {
    let py = function.py();
    let Some(importer) = IMPORTER.get(py) else {
        return function.call1(PyTuple::new(py, args)?);
    };
    let all = std::iter::once(function).chain(args);
    importer
        .call
        .bind(py)
        .call1(PyTuple::new(py, all.collect::<Vec<_>>())?)
}

pub(crate) trait Modules<'py> {
    /// The module of that name, imported if it is not yet. RecursionError when the stack is short: most
    /// functions here come through this one, so it is where a recursion through Python is stopped too.
    fn module(self, name: &str) -> PyResult<Bound<'py, PyModule>>;
}

impl<'py> Modules<'py> for Python<'py> {
    #[allow(clippy::disallowed_methods)] // Only while `init` has not run.
    fn module(self, name: &str) -> PyResult<Bound<'py, PyModule>> {
        crate::recursion::room()?;
        let Some(importer) = IMPORTER.get(self) else {
            return self.import(name);
        };
        if let Some(found) = importer.modules.bind(self).get_item(name)? {
            // Another thread may be running the module's code still; `import_module` waits for it.
            let ready = match found.getattr_opt("__spec__")? {
                Some(spec) if !spec.is_none() => !spec
                    .getattr_opt("_initializing")?
                    .is_some_and(|busy| busy.is_truthy().unwrap_or(false)),
                _ => true,
            };
            if ready {
                if let Ok(module) = found.cast_into::<PyModule>() {
                    return Ok(module);
                }
            }
        }
        Ok(importer
            .import_module
            .bind(self)
            .call1((name,))?
            .cast_into::<PyModule>()?)
    }
}
