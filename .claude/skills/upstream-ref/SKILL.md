---
name: upstream-ref
description: Read Bench, Frappe, ERPNext, CRM or HRMS source at the exact commits pinned in baseline.json. Use whenever a question depends on what the reference implementation does, before implementing or asserting any compatible behaviour.
---

# Pinned upstream source

```bash
tools/upstream frappe frappe/utils/bench_helper.py
```

Repositories: `bench`, `frappe`, `erpnext`, `crm`, `hrms`. The file is fetched once from GitHub at
the pinned commit and cached in `.cache/upstream/`. Pipe it through `grep -n` to cite line numbers.

- Cite as `repo:path:line`. Never describe reference behaviour from memory or from a moving branch.
- The SRS source map (p.33, `docs/SRS.txt`) lists the key files per topic: dispatch `bench/cli.py`,
  update `bench/utils/bench.py`, installer `frappe/installer.py`, migrate `frappe/migrate.py`,
  documents `frappe/model/document.py`, database `frappe/database/database.py`, HTTP `frappe/app.py`.
- When the pinned source and the public docs differ, the pinned source wins; note the discrepancy.
