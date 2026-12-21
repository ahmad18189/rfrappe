//! Rust framework core (SRS p.4, ARC-01..06).
//!
//! This crate will own site binding, metadata lookup, document operation
//! sequencing, database transaction state and permission decisions, and will
//! be loaded into CPython workers through PyO3 as the single provider of the
//! `frappe` package (see `crates/frappe-py`). So far: transaction state, the table schema and
//! the rows a fresh install writes.

pub mod context;
pub mod controllers;
pub mod desk;
pub mod hooks;
pub mod html;
pub mod lifecycle;
pub mod meta;
pub mod model;
pub mod naming;
pub mod password;
pub mod perm;
pub mod predicates;
pub mod query;
pub mod records;
pub mod schema;
pub mod serve;
pub mod site;
pub mod trace;
pub mod txn;
pub mod utils;
pub mod validate;
pub mod value;

/// Version of this replacement build, reported separately from the target (ARC-02).
pub const IMPLEMENTATION_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Frappe release whose behaviour this build is qualified against (ARC-02).
pub fn compatibility_target() -> Option<String> {
    bench_protocol::baseline_version("frappe")
}

#[cfg(test)]
mod tests {
    #[test]
    fn reports_build_and_target_separately() {
        assert_eq!(super::compatibility_target().as_deref(), Some("16.66.0"));
        assert_ne!(
            Some(super::IMPLEMENTATION_VERSION),
            super::compatibility_target().as_deref()
        );
    }
}
