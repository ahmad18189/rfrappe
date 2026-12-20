//! The document lifecycle's order of steps and its docstatus state machine (ARC-01 operation
//! sequencing, decision 0002, M5).
//!
//! Rust owns the order (decision 0002). Each `Step::Method` is a call through the Python
//! instance, so an app's override runs; the PyO3 driver walks these lists and supplies the
//! arguments. The lists are stock's, read from `frappe:frappe/model/document.py`.

use std::fmt;

/// One step of an operation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// `self.<name>(...)`, looked up on the instance.
    Method(&'static str),
    /// `self.run_method(<event>)`.
    Event(&'static str),
    /// `self.flags.<name> = <value>`.
    Flag(&'static str, bool),
    /// Work stock does inline in the operation itself, done by the driver.
    Inline(&'static str),
}

use Step::*;

/// `Document.insert` (`frappe:frappe/model/document.py:711-766`).
pub const INSERT: &[Step] = &[
    Inline("set __islocal"),
    Method("_set_defaults"),
    Method("set_user_and_timestamp"),
    Method("set_docstatus"),
    Method("check_permission"),
    Method("check_if_latest"),
    Method("_validate_links"),
    Event("before_insert"),
    Method("set_new_name"),
    Method("set_parent_in_children"),
    Method("validate_higher_perm_levels"),
    Flag("in_insert", true),
    Method("run_before_save_methods"),
    Method("_validate"),
    Method("set_docstatus"),
    Flag("in_insert", false),
    Method("db_insert"),
    Inline("children db_insert"),
    Method("reset_computed_child_tables"),
    Event("after_insert"),
    Flag("in_insert", true),
    Inline("amended_from"),
    Inline("relink_mismatched_files"),
    Method("run_post_save_methods"),
    Flag("in_insert", false),
    Inline("clear __islocal and __unsaved"),
    Inline("follow_created_documents"),
];

/// `Document._save` after the `insert()` branch (`frappe:frappe/model/document.py:811-857`).
pub const SAVE: &[Step] = &[
    Method("check_if_locked"),
    Method("_set_defaults"),
    Method("_restore_masked_fields_from_db"),
    Method("check_permission"),
    Method("set_user_and_timestamp"),
    Method("set_docstatus"),
    Method("check_if_latest"),
    Method("set_parent_in_children"),
    Method("set_name_in_children"),
    Method("validate_higher_perm_levels"),
    Method("_validate_links"),
    Method("run_before_save_methods"),
    Inline("validate unless cancel"),
    Inline("validate_update_after_submit"),
    Method("set_docstatus"),
    Method("db_update"),
    Method("update_children"),
    Method("reset_computed_child_tables"),
    Method("run_post_save_methods"),
    Inline("clear __unsaved"),
];

/// `_validate` on the parent (`frappe:frappe/model/document.py:1074-1086`).
pub const VALIDATE_PARENT: &[&str] = &[
    "_validate_mandatory",
    "_validate_data_fields",
    "_validate_selects",
    "_validate_non_negative",
    "_fix_rating_value",
    "_validate_code_fields",
    "_sync_autoname_field",
    "_extract_images_from_text_editor",
    "_sanitize_content",
    "_save_passwords",
    "validate_workflow",
    "_validate_length",
];

/// `_validate` on each child (`frappe:frappe/model/document.py:1088-1098`); `_sanitize_content`
/// gets the parent's action.
pub const VALIDATE_CHILD: &[&str] = &[
    "_validate_data_fields",
    "_validate_selects",
    "_validate_non_negative",
    "_fix_rating_value",
    "_validate_code_fields",
    "_sync_autoname_field",
    "_extract_images_from_text_editor",
    "_sanitize_content",
    "_save_passwords",
    "_validate_length",
];

/// What a save does (`self._action`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Save,
    Submit,
    Cancel,
    UpdateAfterSubmit,
    Discard,
}

impl Action {
    pub fn as_str(self) -> &'static str {
        match self {
            Action::Save => "save",
            Action::Submit => "submit",
            Action::Cancel => "cancel",
            Action::UpdateAfterSubmit => "update_after_submit",
            Action::Discard => "discard",
        }
    }

    pub fn parse(s: &str) -> Option<Action> {
        Some(match s {
            "save" => Action::Save,
            "submit" => Action::Submit,
            "cancel" => Action::Cancel,
            "update_after_submit" => Action::UpdateAfterSubmit,
            "discard" => Action::Discard,
            _ => return None,
        })
    }
}

/// A refused docstatus change, as stock raises it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TransitionError {
    /// `DocstatusTransitionError(message)`.
    Transition(&'static str),
    /// `ValidationError(message)`, or `ValidationError("Invalid docstatus", docstatus)`.
    Validation(&'static str),
}

impl TransitionError {
    /// The stock exception class it is raised as (frappe:frappe/model/document.py:1402-1440):
    /// a wrong transition is `DocstatusTransitionError`, a bad docstatus `ValidationError`.
    pub fn exception_class(&self) -> &'static str {
        match self {
            TransitionError::Transition(_) => "DocstatusTransitionError",
            TransitionError::Validation(_) => "ValidationError",
        }
    }

    pub fn message(&self) -> &'static str {
        match self {
            TransitionError::Transition(m) | TransitionError::Validation(m) => m,
        }
    }
}

impl fmt::Display for TransitionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TransitionError::Transition(m) | TransitionError::Validation(m) => f.write_str(m),
        }
    }
}

/// The result of `check_docstatus_transition`: the action and the permission it needs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Transition {
    pub action: Action,
    pub permission: Option<&'static str>,
}

/// `check_docstatus_transition(to_docstatus)` (`frappe:frappe/model/document.py:1402-1440`):
/// `stored` is the docstatus in the database (0 for a new document), `current` the document's.
pub fn check_docstatus_transition(
    stored: i64,
    current: i64,
) -> Result<Transition, TransitionError> {
    let ok = |action, permission| Ok(Transition { action, permission });
    match stored {
        0 => match current {
            0 => ok(Action::Save, None),
            1 => ok(Action::Submit, Some("submit")),
            2 => Err(TransitionError::Transition(
                "Cannot change docstatus from 0 (Draft) to 2 (Cancelled)",
            )),
            _ => Err(TransitionError::Validation("Invalid docstatus")),
        },
        1 => match current {
            1 => ok(Action::UpdateAfterSubmit, Some("submit")),
            2 => ok(Action::Cancel, Some("cancel")),
            0 => Err(TransitionError::Transition(
                "Cannot change docstatus from 1 (Submitted) to 0 (Draft)",
            )),
            _ => Err(TransitionError::Validation("Invalid docstatus")),
        },
        2 => Err(TransitionError::Validation(
            "Cannot edit cancelled document",
        )),
        // A stored value outside 0..2 cannot become a DocStatus in stock; refuse it.
        _ => Err(TransitionError::Validation("Invalid docstatus")),
    }
}

/// `run_before_save_methods` (`frappe:frappe/model/document.py:1730-1750`): whether
/// `before_validate` runs (before the `ignore_validate` flag is read), then the events after it.
pub fn before_save_methods(action: Action) -> (bool, &'static [&'static str]) {
    match action {
        Action::Save => (true, &["validate", "before_save"]),
        Action::Submit => (true, &["validate", "before_submit"]),
        Action::Cancel => (false, &["before_cancel"]),
        Action::UpdateAfterSubmit => (false, &["before_update_after_submit"]),
        Action::Discard => (false, &[]),
    }
}

/// `run_post_save_methods` (`frappe:frappe/model/document.py:1783-1808`): the events, and
/// whether `check_no_back_links_exist` follows them.
pub fn post_save_methods(action: Action) -> (&'static [&'static str], bool) {
    match action {
        Action::Save => (&["on_update"], false),
        Action::Submit => (&["on_update", "on_submit"], false),
        Action::Cancel => (&["on_cancel"], true),
        Action::UpdateAfterSubmit => (&["on_update_after_submit"], false),
        Action::Discard => (&[], false),
    }
}

/// The docstatus `submit()` and `cancel()` set before `save()` (`frappe:frappe/model/document.py:1653-1661`).
pub fn docstatus_for(operation: &str) -> Option<i64> {
    match operation {
        "submit" => Some(1),
        "cancel" => Some(2),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn arc05_transition_errors_raise_stocks_classes() {
        let cancel_draft = check_docstatus_transition(0, 2).unwrap_err();
        assert_eq!(cancel_draft.exception_class(), "DocstatusTransitionError");
        let edit_cancelled = check_docstatus_transition(2, 2).unwrap_err();
        assert_eq!(edit_cancelled.exception_class(), "ValidationError");
        assert_eq!(edit_cancelled.message(), "Cannot edit cancelled document");
        let invalid = check_docstatus_transition(0, 3).unwrap_err();
        assert_eq!(
            (invalid.exception_class(), invalid.message()),
            ("ValidationError", "Invalid docstatus")
        );
    }

    use super::*;

    fn methods(steps: &[Step]) -> Vec<&'static str> {
        steps
            .iter()
            .filter_map(|s| match s {
                Method(m) | Event(m) => Some(*m),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn arc01_insert_order_is_stocks() {
        assert_eq!(
            methods(INSERT),
            [
                "_set_defaults",
                "set_user_and_timestamp",
                "set_docstatus",
                "check_permission",
                "check_if_latest",
                "_validate_links",
                "before_insert",
                "set_new_name",
                "set_parent_in_children",
                "validate_higher_perm_levels",
                "run_before_save_methods",
                "_validate",
                "set_docstatus",
                "db_insert",
                "reset_computed_child_tables",
                "after_insert",
                "run_post_save_methods",
            ]
        );
        let flags: Vec<_> = INSERT.iter().filter(|s| matches!(s, Flag(..))).collect();
        assert_eq!(
            flags.len(),
            4,
            "in_insert is raised around validation and post-save"
        );
    }

    #[test]
    fn arc01_save_checks_latest_before_links_and_validation() {
        let m = methods(SAVE);
        let at = |name| m.iter().position(|x| *x == name).unwrap();
        assert!(at("check_permission") < at("check_if_latest"));
        assert!(at("check_if_latest") < at("_validate_links"));
        assert!(at("_validate_links") < at("run_before_save_methods"));
        assert!(at("db_update") < at("update_children"));
        assert_eq!(m.last(), Some(&"run_post_save_methods"));
    }

    #[test]
    fn doc_docstatus_transitions() {
        let t = |s, c| check_docstatus_transition(s, c);
        assert_eq!(t(0, 0).unwrap().action, Action::Save);
        assert_eq!(
            t(0, 1).unwrap(),
            Transition {
                action: Action::Submit,
                permission: Some("submit")
            }
        );
        assert_eq!(t(1, 1).unwrap().action, Action::UpdateAfterSubmit);
        assert_eq!(
            t(1, 2).unwrap(),
            Transition {
                action: Action::Cancel,
                permission: Some("cancel")
            }
        );
        assert_eq!(
            t(0, 2),
            Err(TransitionError::Transition(
                "Cannot change docstatus from 0 (Draft) to 2 (Cancelled)"
            ))
        );
        assert!(matches!(t(1, 0), Err(TransitionError::Transition(_))));
        assert_eq!(
            t(2, 2),
            Err(TransitionError::Validation(
                "Cannot edit cancelled document"
            ))
        );
        assert_eq!(
            t(2, 0),
            Err(TransitionError::Validation(
                "Cannot edit cancelled document"
            ))
        );
    }

    #[test]
    fn doc_event_lists_per_action() {
        assert_eq!(
            before_save_methods(Action::Save),
            (true, &["validate", "before_save"][..])
        );
        assert!(!before_save_methods(Action::Cancel).0);
        assert_eq!(
            post_save_methods(Action::Submit).0,
            ["on_update", "on_submit"]
        );
        assert!(post_save_methods(Action::Cancel).1);
        assert_eq!(docstatus_for("submit"), Some(1));
    }
}
