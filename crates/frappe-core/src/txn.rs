//! Transaction state of one database connection (ARC-01, DBQ-01, TXN-01).
//!
//! Mirrors the bookkeeping in `frappe:frappe/database/database.py:481-510` and the
//! statement classes in `frappe:frappe/database/database.py:72-75`. The state is
//! plain data: it never performs I/O, so no lock around it is ever held across a
//! Python callback (ARC-04).

use std::fmt;

/// Reference default (`MAX_WRITES_PER_TRANSACTION`, database.py:101).
pub const MAX_WRITES_PER_TRANSACTION: u64 = 200_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QueryKind {
    /// `insert`, `update`, `delete`
    Write,
    Commit,
    /// Includes `rollback to savepoint`: the reference classifies by first word only.
    Rollback,
    /// `start`, `alter`, `drop`, `create`, `begin`, `truncate`
    ImplicitCommit,
    Other,
}

/// Python's `str.isspace()`, which `re`'s `\s` follows for `str` patterns: Unicode White_Space
/// plus the four separators U+001C..U+001F.
pub fn python_isspace(c: char) -> bool {
    c.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&c)
}

/// `get_query_type(query)` (frappe:frappe/database/utils.py:29, 88-89): the leading run of ASCII
/// letters after any whitespace, lowercased.
pub fn query_type(query: &str) -> String {
    query
        .trim_start_matches(python_isspace)
        .chars()
        .take_while(char::is_ascii_alphabetic)
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

/// The class of a `get_query_type` result (database.py:72-75).
pub fn kind_of_type(query_type: &str) -> QueryKind {
    match query_type {
        "insert" | "update" | "delete" => QueryKind::Write,
        "commit" => QueryKind::Commit,
        "rollback" => QueryKind::Rollback,
        "start" | "alter" | "drop" | "create" | "begin" | "truncate" => QueryKind::ImplicitCommit,
        _ => QueryKind::Other,
    }
}

/// Classify by the leading run of ASCII letters, as `get_query_type` does.
pub fn classify(query: &str) -> QueryKind {
    kind_of_type(&query_type(query))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TxnError {
    /// The statement would commit implicitly while writes are pending.
    ImplicitCommit,
    TooManyWrites,
    Closed,
}

impl fmt::Display for TxnError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            TxnError::ImplicitCommit => "This statement can cause implicit commit",
            TxnError::TooManyWrites => "Too many changes to database in single action.",
            TxnError::Closed => "The database connection is closed",
        })
    }
}

impl std::error::Error for TxnError {}

/// Whether `commit`/`rollback` are ignored with stock's warning: `_disable_transaction_control`
/// is truthy (frappe:frappe/database/database.py:1229-1231), which `Document.hook` raises by one
/// around each `doc_events` handler and lowers again (frappe:frappe/model/document.py:1970-1977).
/// Any non-zero depth disables, as Python's truthiness does, so nested handlers stay disabled
/// until the outermost one returns.
pub fn transaction_control_disabled(depth: i64) -> bool {
    depth != 0
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TxnState {
    writes: u64,
    commits: u64,
    rollbacks: u64,
    max_writes: u64,
    closed: bool,
}

impl Default for TxnState {
    fn default() -> Self {
        Self::new(MAX_WRITES_PER_TRANSACTION)
    }
}

impl TxnState {
    pub fn new(max_writes: u64) -> Self {
        Self {
            writes: 0,
            commits: 0,
            rollbacks: 0,
            max_writes,
            closed: false,
        }
    }

    /// Account for a statement before it is sent. An error means it must not be sent.
    pub fn before_query(&mut self, kind: QueryKind) -> Result<(), TxnError> {
        if self.closed {
            return Err(TxnError::Closed);
        }
        match kind {
            QueryKind::ImplicitCommit if self.writes > 0 => Err(TxnError::ImplicitCommit),
            QueryKind::Commit => {
                self.writes = 0;
                self.commits += 1;
                Ok(())
            }
            QueryKind::Rollback => {
                self.writes = 0;
                self.rollbacks += 1;
                Ok(())
            }
            QueryKind::Write => {
                self.writes += 1;
                if self.writes > self.max_writes {
                    Err(TxnError::TooManyWrites)
                } else {
                    Ok(())
                }
            }
            QueryKind::ImplicitCommit | QueryKind::Other => Ok(()),
        }
    }

    pub fn close(&mut self) {
        self.closed = true;
    }

    pub fn is_closed(&self) -> bool {
        self.closed
    }

    /// Writes since the last commit or rollback (`transaction_writes`).
    pub fn writes(&self) -> u64 {
        self.writes
    }

    /// `transaction_writes = n`, as stock code may assign it.
    pub fn set_writes(&mut self, writes: u64) {
        self.writes = writes;
    }

    /// `MAX_WRITES_PER_TRANSACTION` (database.py:101, :498-499).
    pub fn max_writes(&self) -> u64 {
        self.max_writes
    }

    pub fn set_max_writes(&mut self, max_writes: u64) {
        self.max_writes = max_writes;
    }

    pub fn commits(&self) -> u64 {
        self.commits
    }

    pub fn rollbacks(&self) -> u64 {
        self.rollbacks
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn arc04_commit_is_ignored_while_any_doc_events_handler_runs() {
        assert!(!transaction_control_disabled(0));
        // a handler, and a handler called from inside another handler
        assert!(transaction_control_disabled(1));
        assert!(transaction_control_disabled(2));
        // stock tests truthiness, so a depth an app drove below zero also disables
        assert!(transaction_control_disabled(-1));
    }

    use super::*;

    #[test]
    fn classifies_by_first_word_ignoring_case_and_leading_space() {
        assert_eq!(
            classify("  INSERT INTO `tabX` VALUES (1)"),
            QueryKind::Write
        );
        assert_eq!(classify("update `tabX` set a=1"), QueryKind::Write);
        assert_eq!(classify("\n\tDelete from `tabX`"), QueryKind::Write);
        assert_eq!(classify("commit and chain"), QueryKind::Commit);
        assert_eq!(classify("rollback to savepoint sp1"), QueryKind::Rollback);
        assert_eq!(classify("START TRANSACTION"), QueryKind::ImplicitCommit);
        assert_eq!(
            classify("alter table `tabX` add column b int"),
            QueryKind::ImplicitCommit
        );
        assert_eq!(classify("select 1"), QueryKind::Other);
        assert_eq!(classify("(select 1)"), QueryKind::Other);
        assert_eq!(classify(""), QueryKind::Other);
    }

    #[test]
    fn writes_are_counted_and_reset_by_commit_or_rollback() {
        let mut txn = TxnState::default();
        txn.before_query(QueryKind::Write).unwrap();
        txn.before_query(QueryKind::Write).unwrap();
        txn.before_query(QueryKind::Other).unwrap();
        assert_eq!(txn.writes(), 2);
        txn.before_query(QueryKind::Commit).unwrap();
        assert_eq!((txn.writes(), txn.commits(), txn.rollbacks()), (0, 1, 0));
        txn.before_query(QueryKind::Write).unwrap();
        txn.before_query(QueryKind::Rollback).unwrap();
        assert_eq!((txn.writes(), txn.commits(), txn.rollbacks()), (0, 1, 1));
    }

    #[test]
    fn implicit_commit_is_refused_only_with_pending_writes() {
        let mut txn = TxnState::default();
        txn.before_query(QueryKind::ImplicitCommit).unwrap();
        txn.before_query(QueryKind::Write).unwrap();
        assert_eq!(
            txn.before_query(QueryKind::ImplicitCommit),
            Err(TxnError::ImplicitCommit)
        );
        assert_eq!(txn.writes(), 1, "a refused statement changes nothing");
        txn.before_query(QueryKind::Commit).unwrap();
        txn.before_query(QueryKind::ImplicitCommit).unwrap();
    }

    #[test]
    fn write_limit_and_close() {
        let mut txn = TxnState::new(2);
        txn.before_query(QueryKind::Write).unwrap();
        txn.before_query(QueryKind::Write).unwrap();
        assert_eq!(
            txn.before_query(QueryKind::Write),
            Err(TxnError::TooManyWrites)
        );
        txn.close();
        assert_eq!(txn.before_query(QueryKind::Other), Err(TxnError::Closed));
    }

    #[test]
    fn bot03_query_type_follows_python_whitespace_and_ascii_letters() {
        assert_eq!(query_type("\u{1c}\u{a0} SELECT`x`"), "select");
        assert_eq!(query_type("update`tabX` set a=1"), "update");
        assert_eq!(query_type("(select 1)"), "");
        assert_eq!(query_type("Ünsert"), "");
        assert_eq!(kind_of_type("start"), QueryKind::ImplicitCommit);
        assert_eq!(kind_of_type("savepoint"), QueryKind::Other);
    }

    #[test]
    fn bot03_writes_and_max_writes_can_be_set_as_stock_assigns_them() {
        let mut txn = TxnState::default();
        assert_eq!(txn.max_writes(), MAX_WRITES_PER_TRANSACTION);
        txn.set_max_writes(1);
        txn.before_query(QueryKind::Write).unwrap();
        assert_eq!(
            txn.before_query(QueryKind::Write),
            Err(TxnError::TooManyWrites)
        );
        txn.set_writes(0);
        assert_eq!(txn.writes(), 0);
        txn.before_query(QueryKind::Write).unwrap();
    }
}
