# 0002: Who owns the document lifecycle

Status: **decided by the owner, 19 Dec 2026: A with virtual dispatch.** The personas recommended B
(the step order in Python); the owner kept ARC-01 literal (D9), so Rust owns the step order. The
debate's design and evidence are kept below because they set the rules the chosen design must
follow.

## Owner decision

ARC-01 stands as written: Rust owns document operation sequencing. Together with D8 (Frappe's own
Python is rebuilt in Rust, not reused or rewritten in Python), the lifecycle is:

- A Rust entry, `_core.run_action(doc, action)`, owns the order of steps for insert, save, submit,
  cancel and delete, the action state machine, transactions, naming, permission evaluation, the
  validation kernels, hook resolution and the SQL.
- **Virtual dispatch.** For every step stock calls through the instance, Rust looks the step up on
  the Python object (`check_if_latest`, `run_before_save_methods`, `db_insert`, `run_method`,
  `submit`, `cancel` and the rest) and calls it, so ERPNext's overrides still run. Python `Document`
  keeps a method of each stock name whose default body calls the Rust kernel for that step. Rust
  never calls its own copy of a step past an override.
- Rust reads `doc._action` back from the instance after `check_if_latest`, because an override
  runs before it is decided (Appointment's lock).
- `Document` stays a plain Python class: fields in `__dict__`, `BaseDocument = Document`, the
  extended classes and pickling as stock. Option C stays rejected.
- No Rust lock is held across a Python call (ARC-04); a hook's exception passes through unchanged
  (ARC-05). The lifecycle opens no savepoint or commit that stock does not.

Costs the owner accepts with this, each to be measured, not assumed:

- Each step is a Python to Rust to Python round trip.
- The Recorder (`frappe:frappe/recorder.py:85-103`) shows Python frames only; the `insert` and
  `_save` frames between the caller and a hook are replaced by the Rust entry. Probe 7 measures the
  difference; if an operator-visible difference remains, it is recorded as a known one.
- Recursion through Rust frames: probe 6 must show a clean `RecursionError`, not a crash.

The sections below are the personas' recommendation (B) and its evidence, kept as the record.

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

## The personas' recommendation (not adopted)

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

C is rejected; A was rejected by the personas and then chosen by the owner, in the virtual-dispatch
form above. The prototype's `insert_document` (`crates/frappe-py/src/lib.rs`), where
Rust calls the hooks itself, follows A; it already has the Rust entry; it gains virtual dispatch of each step when DOC work starts.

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

## Rejected by the personas

- **A**: to honour the overrides above it must look up every step on the instance and read
  `_action` back after Python sets it. Rust would own a list of names and follow Python, not own
  the sequence, and it would remove frames the Recorder shows. The rust-developer moved from A to
  B on the `_action` evidence.
- **C**: PyO3's borrow flag on a native base conflicts with hooks that re-enter the same document
  (ARC-04); state held in Rust is invisible to `__getstate__` and the run-time `type()` classes;
  every field read would cross the boundary; native methods have no source for `inspect`
  (PY-04). Both personas rejected it.

## ARC-01 (decided: literal)

ARC-01: "Rust shall own site binding, metadata lookup, document operation sequencing, database
transaction state and permission decisions", verified by tracing a save and naming the owning Rust
function for each. Under this decision Rust owns four of the five outright. For **sequencing** it
owns the transition table (which action a step is) and the operation frame, but **not the order in
which steps are called**: that stays in Python because the apps override the steps and depend on
reordering them (the evidence above). The personas proposed reading "sequencing" as "the action
state machine and the operation frame". The owner declined (D9): Rust owns the order, and virtual
dispatch is how it does so without changing ERPNext.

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

A probe shows virtual dispatch changes what an app observes (call order, `_action`, rows left after
a failure); a probe shows a Rust kernel changes what an app or operator
observes; or a measured Sales Invoice save costs more than 5% over stock.
