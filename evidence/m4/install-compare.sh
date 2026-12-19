set -e
cd /workspace
cargo build -q -p frappe-core --features db --bin frappe-schema
P=/target/venv/bin/python
$P -I -c "import os,pymysql; c=pymysql.connect(host=\"mariadb\",user=\"root\",password=os.environ[\"DB_ROOT_PASSWORD\"]); c.cursor().execute(\"drop database if exists _rbench_m4\")"
/target/debug/frappe-schema /benches/baseline/b/apps/frappe/frappe _rbench_m4 --python /benches/baseline/b/env/bin/python --admin-password-file /benches/.admin-pw > /benches/m4/run10.log 2>&1 || { tail -5 /benches/m4/run10.log; exit 1; }
grep -E "^    (apps|flow|tail|after|skip) |^\[6\]" /benches/m4/run10.log
$P tools/rows-dump _rbench_m4 /benches/m4/r-rust.json > /dev/null
P5="Installed Application,Scheduled Job Type,Flow Tool,Flow Skill,Dashboard Chart,Dashboard Chart Field,Dashboard Chart Link,Number Card"
for s in core-ref core-ref4; do
  db=$(python3 -c "import json;print(json.load(open(\"/benches/baseline/b/sites/$s.localhost/site_config.json\"))[\"db_name\"])")
  echo "=== stock $s vs Rust, piece 5 tables"
  python3 tools/rows-dump --compare /benches/m4/r-$s.json /benches/m4/r-rust.json --tables "$P5" | tail -40 || true
  echo "=== stock $s vs Rust, all rows-dump tables"
  python3 tools/rows-dump --compare /benches/m4/r-$s.json /benches/m4/r-rust.json | tail -1 || true
  echo "=== stock $s vs Rust, DefaultValue, Singles, row counts"
  $P -I /benches/m4/check_p5.py $db _rbench_m4
done
