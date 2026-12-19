set -e
cd /workspace
cargo build -q -p frappe-core --features db --bin frappe-schema
P=/target/venv/bin/python
$P -I -c "import os,pymysql; c=pymysql.connect(host=\"mariadb\",user=\"root\",password=os.environ[\"DB_ROOT_PASSWORD\"]); c.cursor().execute(\"drop database if exists _rbench_m4\")"
/target/debug/frappe-schema /benches/baseline/b/apps/frappe/frappe _rbench_m4 > /benches/m4/run8.log 2>&1 || { tail -5 /benches/m4/run8.log; exit 1; }
grep -E "    single |^\[6\]" /benches/m4/run8.log
$P tools/singles-compare dump _rbench_m4 /benches/m4/singles-rust.json
for s in 6 7; do
  [ -f /benches/m4/singles-$s.json ] || continue
  echo "=== stock snapshot core-ref$s vs Rust"
  python3 tools/singles-compare compare /benches/m4/singles-$s.json /benches/m4/singles-rust.json || true
done
$P tools/rows-dump _rbench_m4 /benches/m4/r-rust.json > /dev/null
for s in core-ref core-ref4; do
  echo "=== earlier pieces, stock $s vs Rust"
  python3 tools/rows-dump --compare /benches/m4/r-$s.json /benches/m4/r-rust.json | tail -1 || true
done
