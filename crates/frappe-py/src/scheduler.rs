//! BOT-03 batch 1b: whether a site's scheduler runs (`frappe.utils.scheduler`,
//! frappe:frappe/utils/scheduler.py:26-32, 153-180). The scheduler process itself is not built.

use crate::desk_assign::mattr;
use crate::utils::{frappe, local, pystr, R};
use pyo3::prelude::*;

const SCHEDULER: &str = "frappe.utils.scheduler";

/// `cprint(f"{frappe.local.site}: {text}")`, when `verbose`.
fn say(py: Python<'_>, verbose: &Bound<'_, PyAny>, text: &str) -> PyResult<()> {
    if verbose.is_truthy()? {
        let line = format!("{}: {text}", pystr(&local(py)?.getattr("site")?)?);
        mattr(py, SCHEDULER, "cprint")?.call1((line,))?;
    }
    Ok(())
}

/// `is_scheduler_inactive` (scheduler.py:153-167).
#[pyfunction]
fn scheduler_is_scheduler_inactive(py: Python<'_>, verbose: Bound<'_, PyAny>) -> PyResult<bool> {
    let conf = local(py)?.getattr("conf")?;
    if conf.getattr("maintenance_mode")?.is_truthy()? {
        say(py, &verbose, "Maintenance mode is ON")?;
        return Ok(true);
    }
    if conf.getattr("pause_scheduler")?.is_truthy()? {
        say(py, &verbose, "frappe.conf.pause_scheduler is SET")?;
        return Ok(true);
    }
    let kwargs = crate::utils::kw(py, &[("verbose", verbose)])?;
    mattr(py, SCHEDULER, "is_scheduler_disabled")?
        .call((), Some(&kwargs))?
        .is_truthy()
}

/// `is_scheduler_disabled` (scheduler.py:170-180).
#[pyfunction]
fn scheduler_is_scheduler_disabled(py: Python<'_>, verbose: Bound<'_, PyAny>) -> PyResult<bool> {
    let f = frappe(py)?;
    if f.getattr("conf")?
        .getattr("disable_scheduler")?
        .is_truthy()?
    {
        say(py, &verbose, "frappe.conf.disable_scheduler is SET")?;
        return Ok(true);
    }
    let enabled: R<'_> = f
        .getattr("get_system_settings")?
        .call1(("enable_scheduler",));
    let disabled = !enabled?.is_truthy()?;
    if disabled {
        say(py, &verbose, "SystemSettings.enable_scheduler is UNSET")?;
    }
    Ok(disabled)
}

pub(crate) fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(scheduler_is_scheduler_inactive, m)?)?;
    m.add_function(wrap_pyfunction!(scheduler_is_scheduler_disabled, m)?)?;
    Ok(())
}
