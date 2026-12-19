# 0002: Who owns the document lifecycle

Status: accepted by both personas, 19 Dec 2026. **One point needs the owner's approval**: the
reading of ARC-01's "document operation sequencing" (below).

## Question

In the replacement, who owns `frappe.model.document.Document`, the order of the insert, save,
submit, cancel and delete steps, and the calls into controller hooks and `doc_events`?

Requirements: ARC-01, ARC-04, ARC-05, DOC-01 to DOC-06, HOK-02, HOK-03, PY-04.

Options debated:

- **A.** Rust drives the lifecycle and calls back into the Python controller; `Document` is a thin
  class over a Rust core (the prototype's `run_hook` pattern).
- **B.** A new Python `Document` (written fresh, not a copy) owns the order of steps; Rust provides
  primitives underneath.
- **C.** A Rust `#[pyclass(subclass)]` base class that controllers subclass.

## Decision

**B with Rust decision kernels.**

Python owns:

- the `Document` class (with `BaseDocument = Document`), field storage in the instance `__dict__`,
  class building for `override_doctype_class` and `extend_doctype_class`, pickling;
- every step method under its stock name, and their stock order: `insert`, `save`/`_save`,
  `submit`, `cancel`, `delete`, `check_if_latest`, `check_docstatus_transition`,
  `run_before_save_methods`, `run_post_save_methods`, `run_method` (controller method, then
  `doc_events[doctype]`, then `doc_events["*"]`), each called through `self` so overrides apply;
- `self._action` as stored state.

Rust owns, as named `frappe._core` functions the Python steps call (each returns a value or raises
the stock exception class):

1. **Database transaction state**: the connection, write counting, savepoints when asked for, and
   the transaction-control depth that refuses a commit from inside a hook. A Python property keeps
   the name `frappe.db._disable_transaction_control`. The lifecycle itself opens no savepoint and
   no commit, as stock does not.
2. **The docstatus transition table**: `transition(previous, new)` returns the action or raises.
   Python's `check_docstatus_transition` stores the result, so an override can still run first.
3. **Naming**: autoname and series allocation, with the row lock on the series.
4. **Permission evaluation**, calling the registered Python `has_permission` policies.
5. **Meta lookup and type coercion**, and the SQL for `db_insert` and `db_update`.
6. **Validation kernels**: mandatory, link existence, length, selects, data fields, non-negative,
   and the update-after-submit diff, returning stock-shaped errors that Python raises.
7. **Hook resolution**: which `doc_events` handlers apply, in effective app order.
8. **An operation frame**: `op.begin(doc, action)` and `op.end()`, called from the Python step
   bodies. It records nesting, the document and the action, and gives ARC-01's trace its owner. It
   observes and guards; it does not drive. No Rust lock is held across any Python call (ARC-04),
   as in the prototype.

C is rejected; A is rejected. The prototype's `insert_document` (`crates/frappe-py/src/lib.rs`), where
Rust calls the hooks itself, follows A; it is reworked to this split when DOC work starts.

## Evidence

All read at the pinned commits; citations checked.

- The state every later step branches on is set inside a method apps override: `check_if_latest`
  defaults `_action` and `check_docstatus_transition` sets it
  (`frappe:frappe/model/document.py:1378-1432`). ERPNext's Appointment overrides `check_if_latest`
  to take a capacity lock first, then calls `super()`
  (`erpnext:erpnext/crm/doctype/appointment/appointment.py:49-53`).
- Apps override steps that are not hooks: `StockController.run_before_save_methods` locks bins on
  submit and cancel, then calls `super()` (`erpnext:erpnext/controllers/stock_controller.py:2389-2395`);
  JournalEntry replaces `submit` and `cancel` to queue large entries
  (`erpnext:erpnext/accounts/doctype/journal_entry/journal_entry.py:197,206`); virtual doctypes
  replace `db_insert`, `db_update`, `load_from_db` and `delete`; selling and buying controllers
  override `__setup__`; 29 controllers override `__init__`. In the traced run the apps called 38
  `Document` methods directly ([evidence/py-01/runtime](../../evidence/py-01/runtime/README.md)).
- Hooks run with the transaction-control depth raised
  (`frappe:frappe/model/document.py:1969-1977`), and the database refuses to start a read-only
  transaction while it is raised (`frappe:frappe/database/database.py:1205`). The lifecycle opens
  no transaction of its own.
- `BaseDocument` is `Document` (`frappe:frappe/model/document.py:4134`); apps check `isinstance`
  against both names.
- Extended classes are built at run time with `type()` and pickled through `__reduce__` and
  `__getstate__` over `__dict__` (`frappe:frappe/model/document.py:97-109,208-262,2361-2377`).
- The Recorder walks Python frames for each query and keeps those under `/apps/`
  (`frappe:frappe/recorder.py:85-103`); a lifecycle driven from Rust would remove the `insert` and
  `_save` frames it shows today.
- Nothing in the three apps inspects frames or recursion depth outside tests (searched for
  `sys._getframe`, `inspect.stack`, `f_back`, `setrecursionlimit`).

## Rejected

- **A**: to honour the overrides above it must look up every step on the instance and read
  `_action` back after Python sets it. Rust would own a list of names and follow Python, not own
  the sequence, and it would remove frames the Recorder shows. The rust-developer moved from A to
  B on the `_action` evidence.
- **C**: PyO3's borrow flag on a native base conflicts with hooks that re-enter the same document
  (ARC-04); state held in Rust is invisible to `__getstate__` and the run-time `type()` classes;
  every field read would cross the boundary; native methods have no source for `inspect`
  (PY-04). Both personas rejected it.

## ARC-01: needs the owner's approval

ARC-01: "Rust shall own site binding, metadata lookup, document operation sequencing, database
transaction state and permission decisions", verified by tracing a save and naming the owning Rust
function for each. Under this decision Rust owns four of the five outright. For **sequencing** it
owns the transition table (which action a step is) and the operation frame, but **not the order in
which steps are called**: that stays in Python because the apps override the steps and depend on
reordering them (the evidence above). Reading ARC-01's "sequencing" as "the action state machine
and the operation frame" is a deviation from the literal text and needs the owner's approval, or a
change request to the SRS. Without it, no design meets ARC-01 and keeps ERPNext unmodified.

## Probes before G1

From both personas; none run yet. Each compares with stock.

1. An Appointment subclass logs its call order on save: `check_if_latest` before `_validate_links`
   and `before_validate`.
2. `pickle` round trip of an extended Address inside `before_insert`: class name `ExtendedAddress`,
   `ERPNextAddress` in the MRO.
3. `doc.__dict__["validate"]` set on an instance is called by `run_method("validate")`.
4. A `doc_events` handler that calls `frappe.db.commit()` is refused.
5. A hook that reads its parent and inserts another document completes with no extra commit.
6. Nested saves from `on_update`, 200 and 900 deep: a clean `RecursionError` where stock raises
   one, never a crash.
7. The Recorder's frame list for `Sales Invoice.insert()`.
8. Row counts after a `validate` hook raises halfway.
9. The Appointment lock order under two concurrent saves.

## Reopen if

The owner rejects the ARC-01 reading; a probe shows a Rust kernel changes what an app or operator
observes; or a measured Sales Invoice save shows the kernels cost more than 5% over stock.
