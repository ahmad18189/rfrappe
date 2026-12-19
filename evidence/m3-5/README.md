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

## Split by owner

Following decisions 0001 and 0002, each file that ran is assigned to Rust (database, query builder,
meta, naming, permissions, cache, sessions and auth, jobs and scheduler, install and migrate,
request handling) or to fresh Python (everything else). `Document` stays a Python class with half
its lines counted as Rust kernels.

| Scope | Lines | Rust kernels | Fresh Python |
| --- | --- | --- | --- |
| Traced surface (a lower bound) | 87,398 | 17,706 | 69,692 |
| All Frappe Python outside tests and patches (the upper scope) | 195,777 | 28,040 | 167,737 |

**The Rust part is small; the Python part is large.** About 80% of the work is writing Frappe's own
Python again, in Python, because a copy of the original server fails acceptance (SRS p.4). Frappe's
own controllers (User, DocType, File, Email Account and the rest), the desk APIs, email, printing
and the website are all Python that runs and must exist.

## Effort

Assumed rates, in stock lines reproduced, compared with stock and passing, per engineer-day: Rust
15 to 30, fresh Python 30 to 60, adapted stock Python 100 to 200. Plus 35% to 60% for work that
grows with the whole: the comparison harness, probes, gate evidence, upgrade and rollback drills,
security review and performance. 21 working days a month.

| Scenario | Engineer-months | With 6 engineers |
| --- | --- | --- |
| Rewrite, traced surface | 113 to 267 | 1.6 to 3.7 years |
| Rewrite, all of Frappe | 240 to 568 | 3.3 to 7.9 years |
| **Declared reuse**, traced surface: Rust kernels and the core model new, the other 64,500 lines of stock Python reused openly and adapted | 64 to 152 | 0.9 to 2.1 years |

The real surface lies between the traced run and all of Frappe, so the rewrite is likely to land
in the upper half of the first row or the lower half of the second.

## What this means

- The Rust core is a modest piece of work (18,000 to 28,000 stock lines). What decides the cost is
  how much of Frappe's other Python has to be written again.
- **Declared reuse roughly halves it.** The SRS allows reused "small support modules" if the
  inventory names them with origin and licence (p.4); it fails only a hidden copy. Whether email,
  printing, website, desk and Frappe's own doctype controllers may be reused that way, openly and
  adapted to the new core, is the largest single decision left. It is the owner's (D8).
- If neither is acceptable, the project should consider a smaller first target: the Rust core and
  rbench under stock Frappe's Python, with the parts that dominate cost replaced later.

## Limits

- The rates are assumptions, not measured on this project; the prototype is too small to measure
  them. The first real milestone (M4) should be timed and the rates corrected.
- The traced run covers install, migrate, a short web flow, jobs and 165 tests. Most business flows,
  email, files, realtime, reports and the full test suites are not in it.
- The owner of each file is a first assignment by path, not a design.
- The JavaScript client, templates and data are reused as they are (M3.4) and are not in the
  estimate, nor is rbench, which is done.
