set -e
cd /workspace
cargo build -q -p frappe-core --features db --bin frappe-schema
P=/target/venv/bin/python
$P -I -c "import os,pymysql; c=pymysql.connect(host=\"mariadb\",user=\"root\",password=os.environ[\"DB_ROOT_PASSWORD\"]); c.cursor().execute(\"drop database if exists _rbench_m4\")"
/target/debug/frappe-schema /benches/baseline/b/apps/frappe/frappe _rbench_m4 --python /benches/baseline/b/env/bin/python --admin-password-file /benches/.admin-pw > /benches/m4/run9.log 2>&1 || { tail -5 /benches/m4/run9.log; exit 1; }
grep -E "    after |^\[6\]" /benches/m4/run9.log
$P tools/rows-dump _rbench_m4 /benches/m4/r-rust.json > /dev/null
P4="User Type,User Document Type,User Select Document Type,User Type Module,User,User Email,Block Module,User Social Login,User Role Profile,Notification Settings,Notification Subscribed Document,Notification Type Preference,Workflow State,Workflow Action Master,Email Unsubscribe,File,Navbar Item,Notification Type,Notification,Notification Recipient,Has Role"
for s in core-ref core-ref4; do
  echo "=== stock $s vs Rust, piece 4 tables"
  python3 tools/rows-dump --compare /benches/m4/r-$s.json /benches/m4/r-rust.json --tables "$P4" | tail -60 || true
  echo "=== stock $s vs Rust, all tables"
  python3 tools/rows-dump --compare /benches/m4/r-$s.json /benches/m4/r-rust.json | tail -1 || true
done
