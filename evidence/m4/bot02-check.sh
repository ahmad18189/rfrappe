# BOT-02 verification case, run in the dev container with RFrappe at /rfrappe.
# Records the first schema operations of a fresh stock site (MariaDB general log) and of a fresh
# Rust build (frappe-schema --sql-log) on empty databases, then compares the metadata rows.
set -e
R=/rfrappe; P=/target/venv/bin/python; B=/benches/baseline/b; W=/benches/m4/bot02; mkdir -p $W
export CARGO_TARGET_DIR=/target/rfrappe
cd $R && cargo build -q -p frappe-core --features db --bin frappe-schema
sql() { $P -I -c "import os,pymysql,sys; c=pymysql.connect(host='mariadb',user='root',password=os.environ['DB_ROOT_PASSWORD'],autocommit=True); [c.cursor().execute(q) for q in sys.argv[1:]]" "$@"; }
echo "seed: frappe $(cd $B/apps/frappe && git rev-parse --short HEAD), $(find $B/apps/frappe/frappe -path '*/doctype/*/*.json' | wc -l) DocType files, digest $(find $B/apps/frappe/frappe -path '*/doctype/*/*.json' | sort | xargs cat | sha256sum | cut -c1-16)"
# stock: a fresh site with the general log on, nothing else using the server
if [ -f $B/sites/bot02-ref.localhost/site_config.json ]; then
  old=$(python3 -c "import json;print(json.load(open('$B/sites/bot02-ref.localhost/site_config.json'))['db_name'])")
  sql "drop database if exists \`$old\`" "drop user if exists '$old'@'%'"
  $P -I -c "import os,pymysql; c=pymysql.connect(host='mariadb',user='root',password=os.environ['DB_ROOT_PASSWORD']); cur=c.cursor(); cur.execute(\"select host from mysql.user where user=%s\", ('$old',)); [cur.execute(f\"drop user '$old'@'{h}'\") for (h,) in cur.fetchall()]"
fi
rm -rf $B/sites/bot02-ref.localhost
sql "set global general_log=0" "set global log_output='TABLE'" "truncate table mysql.general_log" "set global general_log=1"
(cd $B && /benches/.bench-cli/bin/bench new-site bot02-ref.localhost --db-root-password "$DB_ROOT_PASSWORD" --admin-password "$(cat /benches/.admin-pw)" > $W/stock-newsite.log 2>&1) || { sql "set global general_log=0"; tail -5 $W/stock-newsite.log; exit 1; }
sql "set global general_log=0"
$P -I $R/evidence/m4/bot02_ops.py general-log $W/ops-stock.json
sql "truncate table mysql.general_log"
# Rust: a fresh build on an empty database
sql "drop database if exists _rbench_bot02" "create database _rbench_bot02 character set utf8mb4 collate utf8mb4_unicode_ci"
/target/rfrappe/debug/frappe-schema $B/apps/frappe/frappe _rbench_bot02 --sql-log $W/rust.sql --python $B/env/bin/python --admin-password-file /benches/.admin-pw > $W/rust-build.log 2>&1 || { tail -5 $W/rust-build.log; exit 1; }
tail -1 $W/rust-build.log
$P -I $R/evidence/m4/bot02_ops.py sql-log $W/rust.sql $W/ops-rust.json
echo; echo "=== the first schema operations"
python3 -I $R/evidence/m4/bot02_compare.py $W/ops-stock.json $W/ops-rust.json
echo; echo "=== metadata rows, fresh stock bot02-ref vs Rust"
sdb=$(python3 -c "import json;print(json.load(open('$B/sites/bot02-ref.localhost/site_config.json'))['db_name'])")
$P $R/tools/rows-dump $sdb $W/rows-stock.json > /dev/null; $P $R/tools/rows-dump _rbench_bot02 $W/rows-rust.json > /dev/null
python3 $R/tools/rows-dump --compare $W/rows-stock.json $W/rows-rust.json --tables "DocType,DocField,DocPerm,DocType Action,DocType Link,DocType State,Module Def" | tail -3
echo "=== tables and columns"
$P $R/tools/schema-dump $sdb $W/schema-stock.json > /dev/null; $P $R/tools/schema-dump _rbench_bot02 $W/schema-rust.json > /dev/null
python3 $R/tools/schema-dump --compare $W/schema-stock.json $W/schema-rust.json 2>&1 | tail -2
