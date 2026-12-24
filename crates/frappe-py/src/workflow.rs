//! BOT-03 batch 4b: `frappe.model.workflow` (frappe:frappe/model/workflow.py), the workflow
//! checks a save runs (`Document.validate_workflow`, `set_workflow_state_on_cancel`,
//! frappe:frappe/model/document.py:1137-1153) and the `doc_events["*"]` handler
//! `process_workflow_actions` (frappe:frappe/workflow/doctype/workflow_action/workflow_action.py:92-127).
//! Rust owns them (ARC-01); statements go through `frappe.db`, `frappe.get_all` and `frappe.qb`
//! with stock's composition.
//!
//! The workflow name of a DocType lives in stock's shared hash `workflow` (`{db_name}|workflow`,
//! field the DocType, value the name or ""), which RFrappe reads and writes as stock does
//! (decision 0005, amendment of 2026-12-21, batch 4b).
//!
//! Not built, each failing visibly: transition conditions and `evaluate_as_expression` update
//! values (`frappe.safe_eval`), transition tasks, background submission (`queue_in_background`)
//! and workflow action emails (`send_email_alert`).

use crate::imports::Modules;
use crate::links::{and, db, eq, py_eq, qb, qdts, run_dict, t, R};
use crate::qb::RunQuery;
use crate::utils::{frappe, kw, local, s};
use pyo3::prelude::*;
use pyo3::types::{PyDict, PyList, PySet};

fn exc<'py>(py: Python<'py>, name: &str) -> R<'py> {
    py.module("frappe.model.workflow")?.getattr(name)
}

/// `get_workflow_name(doctype)` (workflow.py:35-41).
#[pyfunction]
pub(crate) fn get_workflow_name<'py>(py: Python<'py>, doctype: Bound<'py, PyAny>) -> R<'py> {
    let key = doctype.str()?.to_string();
    let cached = if doctype.is_truthy()? {
        crate::cache::hget(py, frappe_core::model::WORKFLOW_HASH, &key)?
    } else {
        None
    };
    if let Some(name) = cached.filter(|v| !v.is_none()) {
        return Ok(name);
    }
    let filters = PyDict::new(py);
    filters.set_item("document_type", &doctype)?;
    filters.set_item("is_active", 1)?;
    let name = db(py)?.call_method1("get_value", ("Workflow", filters, "name"))?;
    let stored = if name.is_truthy()? {
        name.clone()
    } else {
        s(py, "")
    };
    if doctype.is_truthy()? {
        crate::cache::hset(py, frappe_core::model::WORKFLOW_HASH, &key, &stored)?;
    }
    Ok(name)
}

/// `get_workflow(doctype)` (workflow.py:303-304).
fn get_workflow<'py>(py: Python<'py>, doctype: &Bound<'py, PyAny>) -> R<'py> {
    let name = get_workflow_name(py, doctype.clone())?;
    frappe(py)?
        .getattr("get_cached_doc")?
        .call1(("Workflow", name))
}

/// `is_transition_condition_satisfied(transition, doc)` (workflow.py:97-101).
fn condition_satisfied(transition: &Bound<'_, PyAny>) -> PyResult<bool> {
    if !transition.getattr("condition")?.is_truthy()? {
        return Ok(true);
    }
    Err(crate::utils::not_built(
        "Workflow transition conditions (frappe.safe_eval)",
        "frappe:frappe/model/workflow.py:97-101",
    ))
}

fn is_document(py: Python<'_>, doc: &Bound<'_, PyAny>) -> PyResult<bool> {
    doc.is_instance(&py.module("frappe.model.document")?.getattr("Document")?)
}

/// `get_transitions(doc, workflow=None, raise_exception=False)` (workflow.py:44-78).
#[pyfunction]
#[pyo3(signature = (doc, workflow=None, raise_exception=false))]
fn get_transitions<'py>(
    py: Python<'py>,
    doc: Bound<'py, PyAny>,
    workflow: Option<Bound<'py, PyAny>>,
    raise_exception: bool,
) -> R<'py> {
    let fr = frappe(py)?;
    let doc = if is_document(py, &doc)? {
        doc
    } else {
        let d = fr
            .getattr("get_doc")?
            .call1((fr.getattr("parse_json")?.call1((doc,))?,))?;
        d.call_method0("load_from_db")?;
        d
    };
    if doc.call_method0("is_new")?.is_truthy()? {
        return Ok(PyList::empty(py).into_any());
    }
    doc.call_method1("check_permission", ("read",))?;
    let workflow = match workflow.filter(|w| w.is_truthy().unwrap_or(false)) {
        Some(w) => w,
        None => get_workflow(py, &doc.getattr("doctype")?)?,
    };
    let current_state = doc.call_method1("get", (workflow.getattr("workflow_state_field")?,))?;
    if !current_state.is_truthy()? {
        let cls = exc(py, "WorkflowStateError")?;
        if raise_exception {
            return Err(PyErr::from_value(cls.call0()?));
        }
        let msg = crate::utils::tr_s(py, "Workflow State not set")?;
        fr.getattr("throw")?.call1((msg, cls))?;
        return Err(pyo3::exceptions::PyRuntimeError::new_err(
            "frappe.throw returned",
        ));
    }
    let transitions = PyList::empty(py);
    let roles = fr.getattr("get_roles")?.call0()?;
    for transition in workflow.getattr("transitions")?.try_iter()? {
        let transition = transition?;
        if py_eq(&transition.getattr("state")?, &current_state)?
            && roles.contains(transition.getattr("allowed")?)?
        {
            if !condition_satisfied(&transition)? {
                continue;
            }
            transitions.append(transition.call_method0("as_dict")?)?;
        }
    }
    Ok(transitions.into_any())
}

/// `has_approval_access(user, doc, transition)` (workflow.py:307-308).
fn has_approval_access(
    user: &Bound<'_, PyAny>,
    doc: &Bound<'_, PyAny>,
    transition: &Bound<'_, PyAny>,
) -> PyResult<bool> {
    Ok(user.eq("Administrator")?
        || transition
            .call_method1("get", ("allow_self_approval",))?
            .is_truthy()?
        || !py_eq(user, &doc.call_method1("get", ("owner",))?)?)
}

/// `apply_workflow(doc, action)` (workflow.py:119-122).
#[pyfunction]
fn apply_workflow<'py>(
    py: Python<'py>,
    doc: Bound<'py, PyAny>,
    action: Bound<'py, PyAny>,
) -> R<'py> {
    run_workflow_transition(py, doc, action)?.call_method0("copy_with_fieldlevel_read_permissions")
}

/// `run_workflow_transition(doc, action)` (workflow.py:125-236).
#[pyfunction]
fn run_workflow_transition<'py>(
    py: Python<'py>,
    doc: Bound<'py, PyAny>,
    action: Bound<'py, PyAny>,
) -> R<'py> {
    let fr = frappe(py)?;
    let doc = fr
        .getattr("get_doc")?
        .call1((fr.getattr("parse_json")?.call1((doc,))?,))?;
    doc.call_method0("load_from_db")?;
    let workflow = get_workflow(py, &doc.getattr("doctype")?)?;
    let transitions = get_transitions(py, doc.clone(), Some(workflow.clone()), false)?;
    let user = local(py)?.getattr("session")?.getattr("user")?;

    // find the transition
    let mut transition: Option<Bound<'py, PyAny>> = None;
    for tr in transitions.try_iter()? {
        let tr = tr?;
        if py_eq(&tr.getattr("action")?, &action)? {
            transition = Some(tr);
        }
    }
    let Some(transition) = transition else {
        let msg = crate::utils::tr_s(py, "Not a valid Workflow Action")?;
        fr.getattr("throw")?
            .call1((msg, exc(py, "WorkflowTransitionError")?))?;
        return Err(pyo3::exceptions::PyRuntimeError::new_err(
            "frappe.throw returned",
        ));
    };
    if !has_approval_access(&user, &doc, &transition)? {
        let msg = crate::utils::tr_s(py, "Self approval is not allowed")?;
        return Err(crate::utils::throw(py, &msg, None, None));
    }

    // update workflow state field
    let next = transition.getattr("next_state")?;
    doc.call_method1("set", (workflow.getattr("workflow_state_field")?, &next))?;

    // find settings for the next state
    let mut next_state: Option<Bound<'py, PyAny>> = None;
    for d in workflow.getattr("states")?.try_iter()? {
        let d = d?;
        if py_eq(&d.getattr("state")?, &next)? {
            next_state = Some(d);
            break;
        }
    }
    let Some(next_state) = next_state else {
        return Err(pyo3::exceptions::PyStopIteration::new_err(()));
    };

    // update any additional field
    let update_field = next_state.getattr("update_field")?;
    if update_field.is_truthy()? {
        let value = next_state.getattr("update_value")?;
        let update_value = if !value.is_truthy()? {
            py.None().into_bound(py)
        } else if next_state.getattr("evaluate_as_expression")?.is_truthy()? {
            return Err(crate::utils::not_built(
                "Workflow update values evaluated as expressions (frappe.safe_eval)",
                "frappe:frappe/model/workflow.py:104-116",
            ));
        } else {
            value
        };
        doc.call_method1("set", (update_field, update_value))?;
    }

    if transition.getattr("transition_tasks")?.is_truthy()? {
        return Err(crate::utils::not_built(
            "Workflow transition tasks",
            "frappe:frappe/model/workflow.py:158-209",
        ));
    }

    let ds = py.module("frappe.model.docstatus")?.getattr("DocStatus")?;
    let raw = next_state.getattr("doc_status")?;
    let new_status = ds.call1((if raw.is_truthy()? {
        raw
    } else {
        0i64.into_pyobject(py)?.into_any()
    },))?;
    let current = doc.getattr("docstatus")?;
    let is = |v: &Bound<'py, PyAny>, m: &str| -> PyResult<bool> { v.call_method0(m)?.is_truthy() };
    let queued = || -> PyResult<bool> {
        doc.getattr("meta")?
            .call_method1("get", ("queue_in_background",))?
            .is_truthy()
    };
    let not_built_queue = || {
        crate::utils::not_built(
            "Workflow submission in the background (queue_in_background)",
            "frappe:frappe/model/workflow.py:218-228",
        )
    };
    if is(&current, "is_draft")? && is(&new_status, "is_draft")? {
        doc.call_method0("save")?;
    } else if is(&current, "is_draft")? && is(&new_status, "is_submitted")? {
        if queued()? {
            return Err(not_built_queue());
        }
        doc.call_method0("submit")?;
    } else if is(&current, "is_submitted")? && is(&new_status, "is_submitted")? {
        doc.call_method0("save")?;
    } else if is(&current, "is_submitted")? && is(&new_status, "is_cancelled")? {
        if queued()? {
            return Err(not_built_queue());
        }
        doc.call_method0("cancel")?;
    } else {
        let msg = crate::utils::tr(py, &s(py, "Illegal Document Status for {0}"))?
            .call_method1("format", (next_state.getattr("state")?,))?;
        return Err(crate::utils::throw(py, &msg.str()?.to_string(), None, None));
    }

    let state_label = crate::utils::tr(py, &next_state.getattr("state")?)?;
    doc.call_method1("add_comment", ("Workflow", state_label))?;
    Ok(doc)
}

/// `validate_workflow(doc)` (workflow.py:252-300).
fn validate_workflow<'py>(py: Python<'py>, doc: &Bound<'py, PyAny>) -> PyResult<()> {
    let fr = frappe(py)?;
    let workflow = get_workflow(py, &doc.getattr("doctype")?)?;
    let field = workflow.getattr("workflow_state_field")?;
    let before = doc
        .getattr_opt("_doc_before_save")?
        .filter(|b| !b.is_none());
    let mut current_state = match &before {
        Some(b) if b.is_truthy()? => b.call_method1("get", (&field,))?,
        _ => py.None().into_bound(py),
    };
    let states = workflow.getattr("states")?;
    let mut next_state = doc.call_method1("get", (&field,))?;
    if !next_state.is_truthy()? {
        next_state = states.get_item(0)?.getattr("state")?;
        doc.call_method1("set", (&field, &next_state))?;
    }
    if !current_state.is_truthy()? {
        current_state = states.get_item(0)?.getattr("state")?;
    }
    let mut found = false;
    for d in states.try_iter()? {
        if py_eq(&d?.getattr("state")?, &current_state)? {
            found = true;
            break;
        }
    }
    if !found {
        let msg = crate::utils::tr(
            py,
            &s(
                py,
                "{0} is not a valid Workflow State. Please update your Workflow and try again.",
            ),
        )?
        .call_method1("format", (fr.getattr("bold")?.call1((&current_state,))?,))?;
        return Err(crate::utils::throw(py, &msg.str()?.to_string(), None, None));
    }
    // if transitioning, check if user is allowed to transition
    if !py_eq(&current_state, &next_state)? {
        let bold_current = fr.getattr("bold")?.call1((&current_state,))?;
        let bold_next = fr.getattr("bold")?.call1((&next_state,))?;
        let not_allowed = || -> PyErr {
            let made = (|| -> PyResult<PyErr> {
                let msg = crate::utils::tr(
                    py,
                    &s(py, "Workflow State transition not allowed from {0} to {1}"),
                )?
                .call_method1("format", (&bold_current, &bold_next))?;
                fr.getattr("throw")?
                    .call1((msg, exc(py, "WorkflowPermissionError")?))?;
                Ok(pyo3::exceptions::PyRuntimeError::new_err(
                    "frappe.throw returned",
                ))
            })();
            match made {
                Ok(e) | Err(e) => e,
            }
        };
        let Some(before) = before.filter(|b| b.is_truthy().unwrap_or(false)) else {
            // transitioning directly to a state other than the first, e.g from data import
            return Err(not_allowed());
        };
        let transitions = get_transitions(py, before, None, false)?;
        let mut allowed = false;
        for d in transitions.try_iter()? {
            if py_eq(&d?.getattr("next_state")?, &next_state)? {
                allowed = true;
            }
        }
        if !allowed {
            return Err(not_allowed());
        }
    }
    Ok(())
}

/// `set_workflow_state_on_action(doc, workflow_name, action)` (workflow.py:446-460).
fn set_workflow_state_on_action<'py>(
    py: Python<'py>,
    doc: &Bound<'py, PyAny>,
    workflow_name: &Bound<'py, PyAny>,
    action: &str,
) -> PyResult<()> {
    let workflow = frappe(py)?
        .getattr("get_doc")?
        .call1(("Workflow", workflow_name))?;
    let field = workflow.getattr("workflow_state_field")?;
    let cint = py.module("frappe.utils")?.getattr("cint")?;
    // If workflow state of doc is already correct, don't set workflow state
    for state in workflow.getattr("states")?.try_iter()? {
        let state = state?;
        if py_eq(
            &state.getattr("state")?,
            &doc.call_method1("get", (&field,))?,
        )? && py_eq(
            &doc.getattr("docstatus")?,
            &cint.call1((state.getattr("doc_status")?,))?,
        )? {
            return Ok(());
        }
    }
    let Some(docstatus) = frappe_core::model::workflow_action_docstatus(action) else {
        return Err(pyo3::exceptions::PyKeyError::new_err(action.to_string()));
    };
    for state in workflow.getattr("states")?.try_iter()? {
        let state = state?;
        if state.getattr("doc_status")?.eq(docstatus)? {
            doc.call_method1("set", (&field, state.getattr("state")?))?;
            return Ok(());
        }
    }
    Ok(())
}

/// `Document.validate_workflow` (document.py:1137-1147).
pub(crate) fn document_validate_workflow(py: Python<'_>, doc: &Bound<'_, PyAny>) -> PyResult<()> {
    if local(py)?
        .getattr("flags")?
        .getattr("in_install")?
        .eq("frappe")?
    {
        return Ok(());
    }
    let workflow = get_workflow_name(py, doc.getattr("doctype")?)?;
    if workflow.is_truthy()? {
        validate_workflow(py, doc)?;
        let action = doc.getattr("_action")?;
        if !action.eq("save")? {
            set_workflow_state_on_action(py, doc, &workflow, &action.str()?.to_string())?;
        }
    }
    Ok(())
}

/// `Document.set_workflow_state_on_cancel` (document.py:1149-1153).
pub(crate) fn document_set_workflow_state_on_cancel(
    py: Python<'_>,
    doc: &Bound<'_, PyAny>,
) -> PyResult<()> {
    let workflow = get_workflow_name(py, doc.getattr("doctype")?)?;
    if workflow.is_truthy()? {
        set_workflow_state_on_action(py, doc, &workflow, "cancel")?;
    }
    Ok(())
}

// ---- process_workflow_actions (workflow_action.py) -------------------------------------------

fn get_doc_workflow_state<'py>(py: Python<'py>, doc: &Bound<'py, PyAny>) -> R<'py> {
    let name = get_workflow_name(py, doc.call_method1("get", ("doctype",))?)?;
    let field = frappe(py)?.getattr("get_cached_value")?.call1((
        "Workflow",
        name,
        "workflow_state_field",
    ))?;
    doc.call_method1("get", (field,))
}

fn filter_list<'py>(py: Python<'py>, rows: &[(&str, &Bound<'py, PyAny>)]) -> R<'py> {
    let out = PyList::empty(py);
    for (field, value) in rows {
        out.append(PyList::new(
            py,
            [s(py, field), s(py, "="), (*value).clone()],
        )?)?;
    }
    Ok(out.into_any())
}

/// `process_workflow_actions(doc, state)` (workflow_action.py:92-127), without the emails.
pub(crate) fn process_workflow_actions<'py>(
    py: Python<'py>,
    doc: &Bound<'py, PyAny>,
    state: &str,
) -> PyResult<()> {
    let fr = frappe(py)?;
    let workflow = get_workflow_name(py, doc.call_method1("get", ("doctype",))?)?;
    if !workflow.is_truthy()? {
        return Ok(());
    }
    if state == "on_trash" {
        // clear_workflow_actions (workflow_action.py:466-475)
        let (dt, dn) = (
            doc.call_method1("get", ("doctype",))?,
            doc.call_method1("get", ("name",))?,
        );
        if !(dt.is_truthy()? && dn.is_truthy()?) {
            return Ok(());
        }
        let filters = PyDict::new(py);
        filters.set_item("reference_name", dn)?;
        filters.set_item("reference_doctype", dt)?;
        db(py)?.call_method(
            "delete",
            ("Workflow Action",),
            Some(&kw(py, &[("filters", filters.into_any())])?),
        )?;
        return Ok(());
    }

    let doc_state = get_doc_workflow_state(py, doc)?;
    // is_workflow_action_already_created (workflow_action.py:452-463)
    let probe = PyDict::new(py);
    probe.set_item("doctype", "Workflow Action")?;
    probe.set_item("reference_name", doc.call_method1("get", ("name",))?)?;
    probe.set_item("reference_doctype", doc.call_method1("get", ("doctype",))?)?;
    probe.set_item("workflow_state", &doc_state)?;
    probe.set_item("status", "Open")?;
    if db(py)?.call_method1("exists", (probe,))?.is_truthy()? {
        return Ok(());
    }

    update_completed_workflow_actions(py, doc, &workflow, &get_doc_workflow_state(py, doc)?)?;
    // clear_doctype_notifications("Workflow Action") (frappe:frappe/desk/notifications.py:165-176)
    crate::notifications::clear_doctype_notifications(py, "Workflow Action")?;

    let next = get_next_possible_transitions(py, &workflow, &get_doc_workflow_state(py, doc)?)?;
    if !next.is_truthy()? {
        return Ok(());
    }
    let roles = PySet::empty(py)?;
    for tr in next.try_iter()? {
        roles.add(tr?.getattr("allowed")?)?;
    }
    create_workflow_actions_for_roles(py, &roles, doc)?;

    let send =
        fr.getattr("get_cached_value")?
            .call1(("Workflow", &workflow, "send_email_alert"))?;
    if send.is_truthy()? {
        let filters = PyDict::new(py);
        filters.set_item("parent", &workflow)?;
        filters.set_item("state", get_doc_workflow_state(py, doc)?)?;
        let send_email = db(py)?.call_method(
            "get_value",
            ("Workflow Document State",),
            Some(&kw(
                py,
                &[
                    ("filters", filters.into_any()),
                    ("fieldname", s(py, "send_email")),
                ],
            )?),
        )?;
        if send_email.is_truthy()? {
            return Err(crate::utils::not_built(
                "Workflow action emails (send_workflow_action_email)",
                "frappe:frappe/workflow/doctype/workflow_action/workflow_action.py:115-127",
            ));
        }
    }
    Ok(())
}

/// `update_completed_workflow_actions(doc, user=None, workflow=None, workflow_state=None)` with
/// `get_allowed_roles`, `get_workflow_action_by_role` and
/// `update_completed_workflow_actions_using_role` (workflow_action.py:256-314).
fn update_completed_workflow_actions<'py>(
    py: Python<'py>,
    doc: &Bound<'py, PyAny>,
    workflow: &Bound<'py, PyAny>,
    workflow_state: &Bound<'py, PyAny>,
) -> PyResult<()> {
    let fr = frappe(py)?;
    let user = local(py)?.getattr("session")?.getattr("user")?;
    let allowed = fr.getattr("get_all")?.call(
        ("Workflow Transition",),
        Some(&kw(
            py,
            &[
                ("fields", s(py, "allowed")),
                (
                    "filters",
                    filter_list(py, &[("parent", workflow), ("next_state", workflow_state)])?,
                ),
                ("pluck", s(py, "allowed")),
            ],
        )?),
    )?;
    let user_roles = PySet::new(
        py,
        fr.getattr("get_roles")?
            .call1((&user,))?
            .try_iter()?
            .collect::<PyResult<Vec<_>>>()?,
    )?;
    let allowed_roles = PySet::new(py, allowed.try_iter()?.collect::<PyResult<Vec<_>>>()?)?
        .call_method1("intersection", (user_roles,))?;
    // There is no transaction leading upto this state so no older actions to complete
    if !allowed_roles.is_truthy()? {
        return Ok(());
    }
    let wa = qdts(py, "Workflow Action")?;
    let wapr = qdts(py, "Workflow Action Permitted Role")?;
    let cond = and(
        &and(
            &and(
                &eq(
                    &wa.getattr("reference_name")?,
                    doc.call_method1("get", ("name",))?,
                )?,
                &eq(
                    &wa.getattr("reference_doctype")?,
                    doc.call_method1("get", ("doctype",))?,
                )?,
            )?,
            &eq(&wa.getattr("status")?, "Open")?,
        )?,
        &wapr.getattr("role")?.call_method1(
            "isin",
            (PyList::new(
                py,
                allowed_roles.try_iter()?.collect::<PyResult<Vec<_>>>()?,
            )?,),
        )?,
    )?;
    let action = run_dict(
        &qb(py)?
            .call_method1("from_", (&wa,))?
            .call_method1("join", (&wapr,))?
            .call_method1("on", (eq(&wa.getattr("name")?, wapr.getattr("parent")?)?,))?
            .call_method1("select", (wa.getattr("name")?, wapr.getattr("role")?))?
            .call_method1("where", (cond,))?
            .call_method1("orderby", (wapr.getattr("role")?,))?
            .call_method1("limit", (1,))?,
    )?;
    if !action.is_truthy()? {
        return Ok(());
    }
    let first = action.get_item(0)?;
    let now = py
        .module("frappe.utils")?
        .getattr("now_datetime")?
        .call0()?;
    qb(py)?
        .call_method1("update", (&wa,))?
        .call_method1("set", (wa.getattr("status")?, "Completed"))?
        .call_method1("set", (wa.getattr("completed_by")?, &user))?
        .call_method1(
            "set",
            (wa.getattr("completed_by_role")?, first.getattr("role")?),
        )?
        .call_method1("set", (wa.getattr("modified")?, now))?
        .call_method1("set", (wa.getattr("modified_by")?, &user))?
        .call_method1(
            "where",
            (eq(&wa.getattr("name")?, first.getattr("name")?)?,),
        )?
        .run_query()?;
    Ok(())
}

/// `get_next_possible_transitions(workflow_name, state, doc=None)` (workflow_action.py:317-335).
fn get_next_possible_transitions<'py>(
    py: Python<'py>,
    workflow: &Bound<'py, PyAny>,
    state: &Bound<'py, PyAny>,
) -> R<'py> {
    let fr = frappe(py)?;
    let transitions = fr.getattr("get_all")?.call(
        ("Workflow Transition",),
        Some(&kw(
            py,
            &[
                (
                    "fields",
                    PyList::new(
                        py,
                        [
                            "allowed",
                            "action",
                            "state",
                            "allow_self_approval",
                            "next_state",
                            "condition",
                        ],
                    )?
                    .into_any(),
                ),
                (
                    "filters",
                    filter_list(py, &[("parent", workflow), ("state", state)])?,
                ),
            ],
        )?),
    )?;
    let out = PyList::empty(py);
    for tr in transitions.try_iter()? {
        let tr = tr?;
        // get_state_optional_field_value (workflow_action.py:544-547)
        let filters = PyDict::new(py);
        filters.set_item("parent", workflow)?;
        filters.set_item("state", tr.getattr("next_state")?)?;
        let optional = fr.getattr("get_cached_value")?.call1((
            "Workflow Document State",
            filters,
            "is_optional_state",
        ))?;
        // skip transition if next state of the transition is optional
        if optional.is_truthy()? {
            continue;
        }
        if !condition_satisfied(&tr)? {
            continue;
        }
        out.append(tr)?;
    }
    Ok(out.into_any())
}

/// `create_workflow_actions_for_roles(roles, doc)` (workflow_action.py:374-390).
fn create_workflow_actions_for_roles<'py>(
    py: Python<'py>,
    roles: &Bound<'py, PySet>,
    doc: &Bound<'py, PyAny>,
) -> PyResult<()> {
    if roles.is_empty() {
        return Ok(());
    }
    let d = PyDict::new(py);
    d.set_item("doctype", "Workflow Action")?;
    d.set_item("reference_doctype", doc.call_method1("get", ("doctype",))?)?;
    d.set_item("reference_name", doc.call_method1("get", ("name",))?)?;
    d.set_item("workflow_state", get_doc_workflow_state(py, doc)?)?;
    d.set_item("status", "Open")?;
    let action = frappe(py)?.getattr("get_doc")?.call1((d,))?;
    for role in roles.iter() {
        let row = PyDict::new(py);
        row.set_item("role", role)?;
        action.call_method1("append", ("permitted_roles", row))?;
    }
    action.call_method(
        "insert",
        (),
        Some(&kw(py, &[("ignore_permissions", t(py))])?),
    )?;
    Ok(())
}

#[pyfunction]
fn process_workflow_actions_py(py: Python<'_>, doc: Bound<'_, PyAny>, state: &str) -> PyResult<()> {
    process_workflow_actions(py, &doc, state)
}

#[pyfunction]
fn get_workflow_py<'py>(py: Python<'py>, doctype: Bound<'py, PyAny>) -> R<'py> {
    get_workflow(py, &doctype)
}

#[pyfunction]
fn validate_workflow_py(py: Python<'_>, doc: Bound<'_, PyAny>) -> PyResult<()> {
    validate_workflow(py, &doc)
}

#[pyfunction]
fn set_workflow_state_on_action_py(
    py: Python<'_>,
    doc: Bound<'_, PyAny>,
    workflow_name: Bound<'_, PyAny>,
    action: &str,
) -> PyResult<()> {
    set_workflow_state_on_action(py, &doc, &workflow_name, action)
}

pub(crate) fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add(
        "workflow_get_workflow_name",
        wrap_pyfunction!(get_workflow_name, module)?,
    )?;
    module.add(
        "workflow_get_workflow",
        wrap_pyfunction!(get_workflow_py, module)?,
    )?;
    module.add(
        "workflow_get_transitions",
        wrap_pyfunction!(get_transitions, module)?,
    )?;
    module.add(
        "workflow_apply_workflow",
        wrap_pyfunction!(apply_workflow, module)?,
    )?;
    module.add(
        "workflow_run_workflow_transition",
        wrap_pyfunction!(run_workflow_transition, module)?,
    )?;
    module.add(
        "workflow_validate_workflow",
        wrap_pyfunction!(validate_workflow_py, module)?,
    )?;
    module.add(
        "workflow_set_workflow_state_on_action",
        wrap_pyfunction!(set_workflow_state_on_action_py, module)?,
    )?;
    module.add(
        "workflow_process_workflow_actions",
        wrap_pyfunction!(process_workflow_actions_py, module)?,
    )?;
    Ok(())
}
