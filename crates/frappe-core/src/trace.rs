//! The ARC-01 ownership trace: an ordered record, per OS thread, of the Rust steps and the
//! Python callbacks they make. It belongs to no `Database`, so it can start before a request's
//! site is bound and its connection exists. Per thread, so two threads of one process never mix
//! their records (ARC-03).

use std::cell::RefCell;

/// Whether this thread records, and what it recorded.
#[derive(Default)]
struct Record {
    on: bool,
    lines: Vec<String>,
}

thread_local! {
    static TRACE: RefCell<Record> = RefCell::new(Record::default());
}

/// Start a fresh unit of work (a request or a job) on this thread: the last unit's lines are
/// dropped, and recording is on exactly when `on`.
pub fn begin_unit(on: bool) {
    TRACE.with(|t| {
        let mut t = t.borrow_mut();
        t.lines.clear();
        t.on = on;
    });
}

/// Record one step, when this thread is recording. The closure is not run otherwise.
///
/// ARC-04: the closure may call Python (a config read, a callback that itself notes), so no
/// borrow of the record is held while it runs: one short borrow reads `on`, the line is built
/// with nothing borrowed, then a second short borrow appends it. A note made from inside the
/// closure lands first, in the order the steps happened to finish.
pub fn note(event: impl FnOnce() -> String) {
    if !TRACE.with(|t| t.borrow().on) {
        return;
    }
    let line = event();
    TRACE.with(|t| {
        let mut t = t.borrow_mut();
        if t.on {
            t.lines.push(line);
        }
    });
}

/// Start or stop recording; the lines so far are kept either way.
pub fn set(on: bool) {
    TRACE.with(|t| t.borrow_mut().on = on);
}

pub fn snapshot() -> Vec<String> {
    TRACE.with(|t| t.borrow().lines.clone())
}

pub fn clear() {
    TRACE.with(|t| t.borrow_mut().lines.clear());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arc04_a_note_made_while_building_a_note_does_not_panic() {
        begin_unit(true);
        note(|| {
            note(|| "[site] inner".into());
            // What a Python callback could do mid-note: read, stop and restart the trace.
            assert_eq!(snapshot(), vec!["[site] inner"]);
            set(false);
            set(true);
            "[site] outer".into()
        });
        assert_eq!(snapshot(), vec!["[site] inner", "[site] outer"]);
        begin_unit(false);
    }

    #[test]
    fn arc01_trace_records_without_a_database_and_per_thread() {
        set(false);
        note(|| unreachable!("not recording: the closure must not run"));
        clear();
        set(true);
        note(|| "[site] rust:test before any connection".into());
        let other = std::thread::spawn(|| {
            note(|| "[site] other thread".into());
            snapshot()
        })
        .join()
        .unwrap();
        assert!(other.is_empty(), "another thread's record is its own");
        assert_eq!(snapshot(), vec!["[site] rust:test before any connection"]);
        set(false);
        assert_eq!(snapshot().len(), 1, "stopping keeps the lines");
        clear();
        assert!(snapshot().is_empty());
        begin_unit(true);
        note(|| "[site] rust:test next unit".into());
        begin_unit(true);
        assert!(snapshot().is_empty(), "a new unit starts empty");
        begin_unit(false);
        note(|| unreachable!("off for this unit"));
    }
}
