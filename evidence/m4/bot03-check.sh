# BOT-03 verification case, run in the dev container with RFrappe at /rfrappe.
# Walks what ERPNext, CRM and HRMS need from the framework (bot03_walk.py): first against stock
# Frappe (the control: it must pass), then against the replacement, the Rust-built database with
# RFrappe's frappe package. Needs bot02-check.sh's sites: bot02-ref (stock) and _rbench_bot02.
set -u
B=/benches/baseline/b; L=/rfrappe/evidence/py-01/ledger.csv; Wk=/rfrappe/evidence/m4/bot03_walk.py
sdb=$(python3 -c "import json;print(json.load(open('$B/sites/bot02-ref.localhost/site_config.json'))['db_name'])")
echo "=== control: stock Frappe 16.66.0 and a fresh stock site (bot02-ref)"
(cd $B/sites && $B/env/bin/python -I $Wk $B/apps $sdb $L /rfrappe/evidence/m4/bot03-stock.json)
echo; echo "=== replacement: the Rust-built database (_rbench_bot02) and RFrappe's frappe package"
(cd /tmp && /target/venv/bin/python -I $Wk $B/apps _rbench_bot02 $L /rfrappe/evidence/m4/bot03-rust.json)
python3 -I - <<'PY'
import json
from collections import Counter
r = json.load(open("/rfrappe/evidence/m4/bot03-rust.json"))
u = r["imports"]["unresolved"]
print(f"  imports resolved: {r['imports']['required'] - len(u)}; unresolved by area: " + ", ".join(f"{k} {n}" for k, n in Counter('.'.join(x.split('.')[:2]) for x in u).most_common(8)))
print(f"  Link targets to other apps, not framework objects: {r['link targets']['other apps']}")
PY
