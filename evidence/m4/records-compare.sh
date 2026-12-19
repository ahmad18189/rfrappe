set -e
cd /workspace
cargo build -q -p frappe-core --features db --bin frappe-schema
P=/target/venv/bin/python
$P -I -c 'import os,pymysql; c=pymysql.connect(host="mariadb",user="root",password=os.environ["DB_ROOT_PASSWORD"]); c.cursor().execute("drop database if exists _rbench_m4")'
/target/debug/frappe-schema /benches/baseline/b/apps/frappe/frappe _rbench_m4 > /benches/m4/run6.log 2>&1 || { tail -5 /benches/m4/run6.log; exit 1; }
grep -E "^\[5b\]|    import |roles  .*Guest|^\[6\]" /benches/m4/run6.log
$P tools/rows-dump _rbench_m4 /benches/m4/r-rust.json > /dev/null
T="Role,Page,Report,Report Column,Report Filter,Web Form,Web Form Field,Web Form List Column,Web Template,Web Template Field,Website Theme,Website Theme Ignore App,Workspace,Workspace Link,Workspace Chart,Workspace Shortcut,Workspace Number Card,Workspace Quick List,Workspace Custom Block,Sidebar,Sidebar Item,Sidebar Item Type,Sidebar Allowed Item Type,Print Style,Dock,Dock Item"
for s in core-ref core-ref4; do
  echo "=== piece 1 tables: stock $s vs Rust"
  python3 tools/rows-dump --compare /benches/m4/r-$s.json /benches/m4/r-rust.json --tables "$T" | tail -40 || true
  echo "=== Has Role from Pages and Reports: stock $s vs Rust"
  python3 - /benches/m4/r-$s.json /benches/m4/r-rust.json <<'PY' || true
import json, sys
a, b = (json.load(open(p))["Has Role"] for p in sys.argv[1:3])
a = {k: v for k, v in a.items() if not k.startswith("User/")}
miss = sorted(set(a) - set(b)); extra = sorted(set(b) - set(a))
diff = [k for k in set(a) & set(b) if a[k]["role"] != b[k]["role"]]
print(f"stock {len(a)}, Rust {len(b)}; missing {miss[:5]}, extra {extra[:5]}, role differs {diff[:5]}")
PY
  echo "=== earlier tables still identical?"
  python3 tools/rows-dump --compare /benches/m4/r-$s.json /benches/m4/r-rust.json --tables "DocType,DocField,DocPerm,DocType Action,DocType Link,DocType State,Module Def,Custom Field,Permission Type" | tail -2 || true
done
