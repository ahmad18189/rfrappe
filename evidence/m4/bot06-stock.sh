# BOT-06 reference: what stock `bench new-site` (Frappe 16.66.0) leaves when it is killed during
# seed synchronization, run in the dev container. Its rollback (frappe:frappe/commands/site.py:124,156,
# frappe:frappe/installer.py:81-82,167-168) runs only on a Python exception, not on SIGKILL.
set -u
R=/rfrappe; P=/target/venv/bin/python; B=/benches/baseline/b; SITE=bot06-stock.localhost; DB=_rbench_bot06_stock
sql() { $P -I -c "import os,pymysql,sys; c=pymysql.connect(host='mariadb',user='root',password=os.environ['DB_ROOT_PASSWORD'],autocommit=True); cur=c.cursor(); [cur.execute(q) for q in sys.argv[1:]]; print(*[r[0] for r in cur.fetchall()]) if cur.description else None" "$@"; }
tables() { sql "select count(*) from information_schema.tables where table_schema='$DB'"; }
sql "drop database if exists $DB"; for h in $(sql "select host from mysql.user where user='$DB'"); do sql "drop user '$DB'@'$h'"; done
rm -rf $B/sites/$SITE
cd $B
setsid /benches/.bench-cli/bin/bench new-site $SITE --db-name $DB --db-root-password "$DB_ROOT_PASSWORD" --admin-password "$(cat /benches/.admin-pw)" > /benches/m4/bot06/stock.log 2>&1 &
pid=$!
for i in $(seq 1 900); do n=$(tables); [ "${n:-0}" -ge 60 ] && break; sleep 0.2; done
kill -9 -- -$pid 2>/dev/null; wait $pid 2>/dev/null
echo "stock bench new-site killed (SIGKILL) during the seed, with $(tables) of 295 tables built"
echo "  site folder: $([ -d sites/$SITE ] && echo present || echo absent); site_config.json: $([ -f sites/$SITE/site_config.json ] && echo present || echo absent)"
echo "  database $DB: $( [ "$(sql "select count(*) from information_schema.schemata where schema_name='$DB'")" = 1 ] && echo present || echo absent); user: $(sql "select concat(user,'@',host) from mysql.user where user='$DB'")"
echo "  available to stock Frappe:"; (cd sites && ../env/bin/python -I $R/evidence/m4/bot06_available.py $SITE 2>/dev/null)
echo "  a second bench new-site of the same name:"; /benches/.bench-cli/bin/bench new-site $SITE --db-name $DB --db-root-password "$DB_ROOT_PASSWORD" --admin-password x 2>&1 | grep -iE "exists|error" | head -2 | sed 's/^/    /'
echo "  a record of what the killed run created: none (stock keeps no journal)"
# Clean up the leftover by hand, as stock leaves it.
rm -rf sites/$SITE; sql "drop database if exists $DB"; for h in $(sql "select host from mysql.user where user='$DB'"); do sql "drop user '$DB'@'$h'"; done
echo "  removed by hand: site folder, database and user"
