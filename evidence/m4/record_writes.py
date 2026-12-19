"""Run a stock `bench new-site` and record every insert, update and delete, tagged by the
install step (outermost-first list below, innermost wins) and the controller that ran it.

Usage (from the sites folder): ../env/bin/python record_writes.py OUT.json -- <new-site args>
Nothing in Frappe is changed on disk; Database.sql is wrapped in this process only. Values are
not recorded: only the statement kind, the full table name and where it came from."""
import collections, json, re, sys, traceback

out = sys.argv[1]
args = sys.argv[sys.argv.index("--") + 1 :]

import frappe.database.database as dbmod

STEPS = [
    ("frappe/installer.py", "install_db"),
    ("frappe/utils/install.py", "before_install"),
    ("frappe/model/sync.py", "sync_for"),
    ("frappe/installer.py", "add_module_defs"),
    ("frappe/installer.py", "init_singles"),
    ("frappe/installer.py", "add_to_installed_apps"),
    ("portal/doctype/portal_settings/portal_settings.py", "sync_menu"),
    ("frappe/utils/install.py", "after_install"),
    ("frappe/flow/permissions.py", "ensure_flow_role"),
    ("frappe/flow/assistant.py", "sync_builtin_assistant"),
    ("frappe/flow/daemon/lifecycle.py", "after_install"),
    ("frappe/installer.py", "set_all_patches_as_completed"),
    ("frappe/utils/install.py", "create_desktop_icons_for_app"),
    ("frappe/studio/sync.py", "after_app_install"),
    ("frappe/flow/assistant.py", "sync_assistant_skills"),
    ("frappe/flow/lib/agent.py", "sync_agents"),
    ("frappe/flow/lib/agent.py", "sync_tools"),
    ("scheduled_job_type/scheduled_job_type.py", "sync_jobs"),
    ("frappe/utils/fixtures.py", "sync_fixtures"),
    ("frappe/modules/utils.py", "sync_customizations"),
    ("frappe/utils/dashboard.py", "sync_dashboards"),
    ("frappe/installer.py", "install_app"),
    ("frappe/installer.py", "_new_site"),
]
WRITE = re.compile(r"^\s*(insert|replace|update|delete)\b(?:\s+ignore)?(?:\s+into|\s+from)?\s+(`[^`]+`|\S+)", re.I)
counts = collections.Counter()
order = []
orig = dbmod.Database.sql


def where(stack):
    names = [(f.filename, f.name) for f in stack]
    step = "other"
    for path, fn in reversed(names):
        if any(fn == sf and path.endswith(sp) for sp, sf in STEPS):
            step = f"{fn} ({next(sp for sp, sf in STEPS if fn == sf and path.endswith(sp))})"
            break
    ctrl = next((f"{p.split('/apps/frappe/')[-1]}:{n}" for p, n in reversed(names) if "/doctype/" in p or "/flow/" in p), "")
    return step, ctrl


def sql(self, query, *a, **k):
    if isinstance(query, str):
        m = WRITE.match(query)
        if m:
            step, ctrl = where(traceback.extract_stack()[:-1])
            key = (step, m.group(1).lower(), m.group(2).strip("`"), ctrl)
            if key not in counts:
                order.append(key)
            counts[key] += 1
    return orig(self, query, *a, **k)


dbmod.Database.sql = sql
sys.argv = ["frappe", "frappe", *args]
from frappe.utils.bench_helper import main

try:
    main()
except SystemExit:
    pass
finally:
    json.dump([[*k, counts[k]] for k in order], open(out, "w"), indent=1)
    print(f"recorded {sum(counts.values())} writes in {len(counts)} kinds")
