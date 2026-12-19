# BOT-06 verification case, run in the dev container with RFrappe at /rfrappe.
# Interrupt seed synchronization, verify the site is unavailable, recover it and compare the
# other site's fingerprint. Then the same with a scoped cleanup instead of a retry.
set -u
R=/rfrappe; P=/target/venv/bin/python; B=/benches/baseline/b; W=/benches/m4/bot06; S=$W/sites
export CARGO_TARGET_DIR=/target/rfrappe
(cd $R && cargo build -q -p frappe-core --features db --bins) || exit 1
NS=/target/rfrappe/debug/frappe-new-site
sql() { $P -I -c "import os,pymysql,sys; c=pymysql.connect(host='mariadb',user='root',password=os.environ['DB_ROOT_PASSWORD'],autocommit=True); cur=c.cursor(); [cur.execute(q) for q in sys.argv[1:]]; print(*[r[0] for r in cur.fetchall()]) if cur.description else None" "$@"; }
tables() { sql "select count(*) from information_schema.tables where table_schema='$1'"; }
users() { sql "select concat(user,'@',host) from mysql.user where user like '_rbench_bot06%' order by 1"; }
for x in a b c; do sql "drop database if exists _rbench_bot06_$x"; for h in $(sql "select host from mysql.user where user='_rbench_bot06_$x'"); do sql "drop user '_rbench_bot06_$x'@'$h'"; done; done
rm -rf $W; mkdir -p $S $W/logs
# A sites folder stock Frappe can start in: the bench's apps.txt and common config.
cp $B/sites/apps.txt $B/sites/common_site_config.json $S/
install() { $NS $S $1 --db-name _rbench_bot06_$2 --db-host mariadb --install $B/apps/frappe/frappe --python $B/env/bin/python --admin-password-file /benches/.admin-pw; }
avail() { (cd $S && $B/env/bin/python -I $R/evidence/m4/bot06_available.py "$@" 2>/dev/null); }
# Starts a provisioning in its own process group and kills the group once the seed has built
# some tables: an interruption the program cannot handle (SIGKILL).
interrupt() {
  setsid bash -c "$(declare -f install); NS=$NS S=$S B=$B; install $1 $2" > $W/$1.log 2>&1 &
  pid=$!
  for i in $(seq 1 600); do
    n=$(tables _rbench_bot06_$2)
    if grep -q '"stage": "seed"' $S/.provisioning/$1.journal.json 2>/dev/null && [ "${n:-0}" -ge 60 ]; then break; fi
    sleep 0.2
  done
  kill -9 -- -$pid 2>/dev/null; wait $pid 2>/dev/null
  echo "  killed (SIGKILL) during the seed, with $(tables _rbench_bot06_$2) of 295 tables built"
}

echo "=== 1. site A, provisioned whole"
install a.localhost a | sed 's/^/  /'
# Opened once by stock Frappe first, so the empty logs/database.log it makes is in the baseline.
echo "  available to stock Frappe:"; avail a.localhost
$P -I $R/evidence/m4/bot06_fp.py $S/a.localhost _rbench_bot06_a $W/fp-a-before.json | sed 's/^/  A fingerprint: /'

echo; echo "=== 2. site B, interrupted during seed synchronization"
interrupt b.localhost b
echo "  B in the sites folder: $([ -e $S/b.localhost ] && echo yes || echo no); staged: $([ -d $S/.provisioning/b.localhost ] && echo yes || echo no); journal: $([ -f $S/.provisioning/b.localhost.journal.json ] && echo yes || echo no)"
echo "  available to stock Frappe 16.66.0:"; avail a.localhost b.localhost
echo "  a new creation of B:"; $NS $S b.localhost --db-name _rbench_bot06_b --db-host mariadb 2>&1 | sed 's/^/    /' | cut -c1-200
echo "  recovery plan:"; $NS $S b.localhost --recover 2>&1 | sed 's/^/    /'

echo; echo "=== 3. recover B (retry)"
$NS $S b.localhost --recover --retry 2>&1 | grep -E "retrying|stage|provisioned|FAIL|error" | sed 's/^/  /'
echo "  available to stock Frappe:"; avail a.localhost b.localhost
echo "  B against A, both built by Rust (rows and schema):"
$P $R/tools/rows-dump _rbench_bot06_a $W/rows-a.json > /dev/null; $P $R/tools/rows-dump _rbench_bot06_b $W/rows-b.json > /dev/null
python3 $R/tools/rows-dump --compare $W/rows-a.json $W/rows-b.json | tail -1 | sed 's/^/    /'
$P $R/tools/schema-dump _rbench_bot06_a $W/schema-a.json > /dev/null; $P $R/tools/schema-dump _rbench_bot06_b $W/schema-b.json > /dev/null
python3 $R/tools/schema-dump --compare $W/schema-a.json $W/schema-b.json 2>&1 | tail -1 | sed 's/^/    /'
echo "  B's config keys: $(python3 -c "import json;print(sorted(json.load(open('$S/b.localhost/site_config.json'))))")"
$P -I $R/evidence/m4/bot06_fp.py $S/a.localhost _rbench_bot06_a $W/fp-a-after-retry.json > /dev/null
echo "  A's fingerprint unchanged: $(cmp -s $W/fp-a-before.json $W/fp-a-after-retry.json && echo yes || echo NO)"
$P -I $R/evidence/m4/bot06_fp.py $S/b.localhost _rbench_bot06_b $W/fp-b-after-retry.json > /dev/null

echo; echo "=== 4. site C, interrupted, then cleaned up"
interrupt c.localhost c
echo "  cleanup:"; $NS $S c.localhost --recover --cleanup 2>&1 | grep -E "dropped|removed|cleaned|error" | sed 's/^/    /'
echo "  C after cleanup: database $( [ "$(sql "select count(*) from information_schema.schemata where schema_name='_rbench_bot06_c'")" = 0 ] && echo absent || echo PRESENT); staged folder $([ -e $S/.provisioning/c.localhost ] && echo PRESENT || echo absent); journal $([ -e $S/.provisioning/c.localhost.journal.json ] && echo PRESENT || echo absent); in the sites folder $([ -e $S/c.localhost ] && echo YES || echo no)"
echo "  database users left: $(users)"
$P -I $R/evidence/m4/bot06_fp.py $S/a.localhost _rbench_bot06_a $W/fp-a-after-cleanup.json > /dev/null
$P -I $R/evidence/m4/bot06_fp.py $S/b.localhost _rbench_bot06_b $W/fp-b-after-cleanup.json > /dev/null
echo "  A's fingerprint unchanged: $(cmp -s $W/fp-a-before.json $W/fp-a-after-cleanup.json && echo yes || echo NO); B's: $(cmp -s $W/fp-b-after-retry.json $W/fp-b-after-cleanup.json && echo yes || echo NO)"
echo "  sites folder: $(ls -A $S | tr '\n' ' ')"
