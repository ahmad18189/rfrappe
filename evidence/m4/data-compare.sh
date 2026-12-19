set -e
cd /workspace
cargo build -q -p frappe-core --features db --bin frappe-schema
P=/target/venv/bin/python
$P -I -c "import os,pymysql; c=pymysql.connect(host=\"mariadb\",user=\"root\",password=os.environ[\"DB_ROOT_PASSWORD\"]); c.cursor().execute(\"drop database if exists _rbench_m4\")"
/target/debug/frappe-schema /benches/baseline/b/apps/frappe/frappe _rbench_m4 > /benches/m4/run7.log 2>&1 || { tail -5 /benches/m4/run7.log; exit 1; }
grep -E "^\[5b\]|    data |    patch |^\[6\]" /benches/m4/run7.log
$P tools/rows-dump _rbench_m4 /benches/m4/r-rust.json > /dev/null
P1="Role,Page,Report,Report Column,Report Filter,Web Form,Web Form Field,Web Form List Column,Web Template,Web Template Field,Website Theme,Website Theme Ignore App,Workspace,Workspace Link,Workspace Chart,Workspace Shortcut,Workspace Number Card,Workspace Quick List,Workspace Custom Block,Sidebar,Sidebar Item,Sidebar Item Type,Sidebar Allowed Item Type,Print Style,Dock,Dock Item"
M42="DocType,DocField,DocPerm,DocType Action,DocType Link,DocType State,Module Def,Custom Field,Permission Type"
for s in core-ref core-ref4; do
  echo "=== stock $s vs Rust, piece 2 tables"
  python3 tools/rows-dump --compare /benches/m4/r-$s.json /benches/m4/r-rust.json --tables "Country,Currency,Language,Patch Log" | tail -25 || true
  echo "=== stock $s vs Rust, piece 1 tables"
  python3 tools/rows-dump --compare /benches/m4/r-$s.json /benches/m4/r-rust.json --tables "$P1" | tail -1 || true
  echo "=== stock $s vs Rust, M4.2 tables"
  python3 tools/rows-dump --compare /benches/m4/r-$s.json /benches/m4/r-rust.json --tables "$M42" | tail -1 || true
done
