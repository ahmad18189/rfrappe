//! The ARC-01 ownership trace: an ordered record, per OS thread, of the Rust steps and the
//! Python callbacks they make. It is not tied to a `Database`, so it can start before the site
//! is bound and the connection exists (before `init_request` and before `execute_job` binds the
//! site and user).
//!
//! Off unless the process environment has `RFRAPPE_TRACE` set; then each request
//! (`serve::handle_request`) and each top-level job (`jobs::execute_job`) starts a fresh
//! record, so a long-lived worker holds at most one unit of work's lines. Per thread, so two
//! threads of one process never mix their records (ARC-03).

use frappe_core::trace::{clear, set, snapshot};
use pyo3::prelude::*;

/// Whether the environment asks for a trace of every request and job.
fn wanted() -> bool {
    std::env::var_os("RFRAPPE_TRACE").is_some_and(|v| !v.is_empty())
}

/// Start a fresh record for this request or job: on exactly when `RFRAPPE_TRACE` is set.
pub(crate) fn begin_unit() {
    frappe_core::trace::begin_unit(wanted())
}

pub(crate) use frappe_core::trace::note;

/// `_core.trace()`: this thread's record so far (empty when not recording).
#[pyfunction(name = "trace")]
fn py_trace() -> Vec<String> {
    snapshot()
}

/// `_core.set_trace(on)`: start or stop recording on this thread.
#[pyfunction(name = "set_trace")]
fn py_set_trace(on: bool) {
    set(on)
}

/// `_core.clear_trace()`.
#[pyfunction(name = "clear_trace")]
fn py_clear_trace() {
    clear()
}

pub(crate) fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_function(wrap_pyfunction!(py_trace, module)?)?;
    module.add_function(wrap_pyfunction!(py_set_trace, module)?)?;
    module.add_function(wrap_pyfunction!(py_clear_trace, module)?)?;
    Ok(())
}
