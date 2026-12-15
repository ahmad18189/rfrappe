//! The interface shared by the CLI and the framework core (SRS p.3, "Shared interface").
//!
//! One versioned [`OperationRecord`] describes every operation. Secrets stay
//! outside the record, and a protocol mismatch must stop before any mutation.

use serde::{Deserialize, Serialize};
use std::fmt;
use std::time::{SystemTime, UNIX_EPOCH};

/// Bump on any incompatible change to [`OperationRecord`].
pub const PROTOCOL_VERSION: u32 = 1;

/// The source baseline this build is qualified against (SRS p.2).
pub const BASELINE_JSON: &str = include_str!("../../../baseline.json");

/// Version of a baseline repository (`bench`, `frappe`, `erpnext`, `crm`, `hrms`).
pub fn baseline_version(repository: &str) -> Option<String> {
    let baseline: serde_json::Value = serde_json::from_str(BASELINE_JSON).ok()?;
    baseline
        .get("repositories")?
        .get(repository)?
        .get("version")?
        .as_str()
        .map(str::to_owned)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    Planned,
    Dispatched,
    Finished,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Pending,
    Succeeded,
    Failed,
    Cancelled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RetryDisposition {
    NotApplicable,
    SafeToRetry,
    DoNotRetry,
    Unknown,
}

/// Which `frappe.utils.bench_helper` served a bridged call (SRS p.5, "Bridge boundary").
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Provider {
    Reference,
    Replacement,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OperationRecord {
    pub protocol_version: u32,
    pub operation_id: String,
    pub site: Option<String>,
    /// Argument vector with secret values redacted, see [`redact_args`].
    pub command: Vec<String>,
    pub caller: String,
    pub release_digest: Option<String>,
    pub stage: Stage,
    pub outcome: Outcome,
    pub error_class: Option<String>,
    pub retry: RetryDisposition,
    pub provider: Provider,
}

impl OperationRecord {
    pub fn new(caller: &str, site: Option<String>, argv: &[String]) -> Self {
        Self {
            protocol_version: PROTOCOL_VERSION,
            operation_id: new_operation_id(),
            site,
            command: redact_args(argv),
            caller: caller.to_owned(),
            release_digest: None,
            stage: Stage::Planned,
            outcome: Outcome::Pending,
            error_class: None,
            retry: RetryDisposition::Unknown,
            provider: Provider::Unknown,
        }
    }
}

/// Unique enough for one host: wall-clock nanoseconds plus the process id.
pub fn new_operation_id() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!("op-{:x}-{:x}", nanos, std::process::id())
}

const SECRET_MARKERS: [&str; 4] = ["password", "secret", "token", "key"];

fn is_secret_option(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.starts_with("--") && SECRET_MARKERS.iter().any(|m| lower.contains(m))
}

/// Replace the value of every option whose name looks secret with `***`.
///
/// Covers `--db-root-password x` and `--db-root-password=x`. A secret passed
/// as a bare positional argument cannot be recognised here.
pub fn redact_args(argv: &[String]) -> Vec<String> {
    let mut out = Vec::with_capacity(argv.len());
    let mut redact_next = false;
    for arg in argv {
        if redact_next {
            out.push("***".to_owned());
            redact_next = false;
        } else if let Some((name, _value)) = arg.split_once('=') {
            if is_secret_option(name) {
                out.push(format!("{name}=***"));
            } else {
                out.push(arg.clone());
            }
        } else {
            redact_next = is_secret_option(arg);
            out.push(arg.clone());
        }
    }
    out
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProtocolMismatch {
    pub ours: u32,
    pub theirs: u32,
}

impl fmt::Display for ProtocolMismatch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "operation protocol mismatch: this build speaks v{}, the peer speaks v{}",
            self.ours, self.theirs
        )
    }
}

impl std::error::Error for ProtocolMismatch {}

/// Call before any mutation when talking to the other component.
pub fn check_protocol(theirs: u32) -> Result<(), ProtocolMismatch> {
    if theirs == PROTOCOL_VERSION {
        Ok(())
    } else {
        Err(ProtocolMismatch {
            ours: PROTOCOL_VERSION,
            theirs,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn redacts_secret_option_values() {
        let redacted = redact_args(&args(&[
            "new-site",
            "trial.localhost",
            "--db-root-password",
            "hunter2",
            "--admin-password=hunter3",
            "--db-name=trial",
        ]));
        assert_eq!(
            redacted,
            args(&[
                "new-site",
                "trial.localhost",
                "--db-root-password",
                "***",
                "--admin-password=***",
                "--db-name=trial",
            ])
        );
    }

    #[test]
    fn record_round_trips_and_carries_no_secret() {
        let record = OperationRecord::new(
            "rbench",
            Some("trial.localhost".into()),
            &args(&["set-admin-password", "--password", "hunter2"]),
        );
        let json = serde_json::to_string(&record).unwrap();
        assert!(!json.contains("hunter2"));
        let back: OperationRecord = serde_json::from_str(&json).unwrap();
        assert_eq!(back, record);
    }

    #[test]
    fn mismatched_protocol_is_rejected() {
        assert!(check_protocol(PROTOCOL_VERSION).is_ok());
        assert!(check_protocol(PROTOCOL_VERSION + 1).is_err());
    }

    #[test]
    fn baseline_lists_all_five_repositories() {
        assert_eq!(baseline_version("bench").as_deref(), Some("5.31.1"));
        assert_eq!(baseline_version("frappe").as_deref(), Some("16.66.0"));
        for repo in ["erpnext", "crm", "hrms"] {
            assert!(baseline_version(repo).is_some(), "{repo} missing");
        }
    }
}
