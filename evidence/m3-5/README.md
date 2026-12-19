# M3.5: the estimate of the framework work

How much work it is to replace Frappe's Python with a Rust core under a new Python package, so
that unmodified ERPNext, HRMS and CRM run on it. Made on 19 Dec 2026 from the measurements of M3,
with every assumption written down in [tools/m35-estimate](../../tools/m35-estimate). It is an
estimate, not a measurement: the sizes are measured, the rates are assumptions.

## Inputs

| Input | Source |
| --- | --- |
| What the apps name in Frappe: 1,061 names, 32,467 lines of definitions | [py-01](../py-01/README.md) |
| What runs in use: 3,948 functions, 87,398 lines | [py-01/runtime](../py-01/runtime/README.md) |
| What is rewritten, reused or left out, file by file | [m3-4](../m3-4/README.md) |
| The driver and the boundary cost (10 to 20 µs a call) | [m3-2](../m3-2/README.md) |
| Who owns the document lifecycle: Python order, Rust kernels | [decision 0002](../../docs/decisions/0002-document-lifecycle-ownership.md) |

## Size by milestone

The Frappe lines that run as each milestone's scenarios are added ([size-by-step.csv](size-by-step.csv),
from `tools/m35-size`):

| Step | Functions | Lines | Added |
| --- | --- | --- | --- |
| M4 to M7: install the three apps, migrate twice | 2,195 | 67,625 | 67,625 |
| M8: 22 web requests (setup wizard, invoice, report, employee, CRM lead) | 3,183 | 79,849 | 12,224 |
| M8: 116 scheduled jobs and the worker | 3,559 | 83,724 | 3,875 |
| A slice of the app tests | 3,948 | 87,398 | 3,674 |

Installing and migrating is three quarters of what ran: most of the framework must exist before
the first app installs (M6). The later milestones add less code, but each brings its own business
flows, most of which this trace did not exercise.

## The plan the estimate is for

Owner decisions of 19 Dec 2026:

- **D8: no reuse of stock Frappe's Python.** All of Frappe is rebuilt in Rust. A thin Python layer
  remains only where the apps import or subclass it: the `frappe` modules they import (579 import
  paths, [py-01](../py-01/README.md)) and the `Document` class their controllers subclass. The apps'
  own controllers stay Python, as the SRS requires.
- **D9: ARC-01 literal.** Rust owns the order of the document steps and calls each step back
  through the Python object, so ERPNext's overrides still run
  ([decision 0002](../../docs/decisions/0002-document-lifecycle-ownership.md)).

## Effort

Assumed rates, in stock lines reproduced, compared with stock and passing, per engineer-day: Rust
15 to 30, Python 30 to 60. The thin Python layer is taken as 10% to 20% of the 32,467 lines of
definitions the apps name directly. Plus 35% to 60% for work that grows with the whole: the
comparison harness, probes, gate evidence, upgrade and rollback drills, security review and
performance. 21 working days a month. All of it in [estimate.txt](estimate.txt).

| Scope | Lines rebuilt in Rust | Engineer-months | With 6 engineers |
| --- | --- | --- | --- |
| **The chosen plan**, traced surface (a lower bound) | 87,398 | 191 to 460 | 2.7 to 6.4 years |
| **The chosen plan**, all Frappe Python outside tests and patches | 195,777 | 423 to 1,011 | 5.9 to 14 years |

The real surface lies between the traced run and all of Frappe, so the work is likely to land in
the upper half of the first row or the lower half of the second.

For comparison, the plans not chosen: Rust kernels with the rest of Frappe written again in fresh
Python, 113 to 267 engineer-months for the traced surface; openly reusing stock Python outside the
core, 64 to 152. The difference is the rate: Rust is assumed to cost twice as much per stock line
as Python, and under the chosen plan nearly every line is Rust.

## What this means

- Installing and migrating carries most of the code (67,625 of 87,398 traced lines), so the first
  milestones that install ERPNext (M4 to M6) hold most of the work. Nothing useful runs before the
  database, meta, naming, permission, schema sync and migrate code exists in Rust.
- The biggest pieces to rebuild, by lines that ran: the document model (`frappe/model`, 9,021),
  Frappe's own doctype controllers (`frappe/core`, 14,671), the desk APIs (`frappe/desk`, 10,638),
  the utilities the apps import (`frappe/utils`, 9,794), the database layer (6,739) and email
  (5,685).
- The thin Python layer is small but strict: every name the apps import must exist in the module
  they import it from (PY-02), with live objects, not stand-ins.
- The rates are the largest uncertainty. M4 should be timed and the estimate run again with the
  measured rate.

## Limits

- The rates are assumptions, not measured on this project; the prototype is too small to measure
  them. The first real milestone (M4) should be timed and the rates corrected.
- The traced run covers install, migrate, a short web flow, jobs and 165 tests. Most business flows,
  email, files, realtime, reports and the full test suites are not in it.
- The comparison rows assign each file to Rust or Python by path, as a first assignment, not a design.
- The JavaScript client, templates and data are reused as they are (M3.4) and are not in the
  estimate, nor is rbench, which is done.
