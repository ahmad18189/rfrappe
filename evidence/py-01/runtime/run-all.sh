# The runtime ledger's scenarios on the second stock baseline bench. Site trace.localhost is made here.
cd /benches/baseline/b/sites
T="/benches/baseline/b/env/bin/python /workspace/tools/trace-run"
S=/workspace/tools/trace-scenarios
O=/benches/trace/run
STOCK=/benches/.bench-cli/bin/bench
pw_file=/benches/.admin-pw
rm -rf $O; mkdir -p $O
step() { echo "== $1 $(date +%T)"; }
step drop-old
(cd .. && $STOCK drop-site trace.localhost --mariadb-root-password "$DB_ROOT_PASSWORD" --no-backup --force >/dev/null 2>&1)
step install
$T $O/install.json install frappe new-site trace.localhost --mariadb-root-password "$DB_ROOT_PASSWORD" --admin-password "$(cat $pw_file)" --install-app erpnext --install-app hrms --install-app crm > $O/install.log 2>&1; echo "exit $?"
step migrate-1; $T $O/migrate-1.json migrate frappe --site trace.localhost migrate > $O/migrate-1.log 2>&1; echo "exit $?"
step migrate-2; $T $O/migrate-2.json migrate frappe --site trace.localhost migrate > $O/migrate-2.log 2>&1; echo "exit $?"
step http; $T $O/http.json http script $S/http.py trace.localhost $pw_file $O/http-steps.json 2>$O/http.log; echo "exit $?"
step jobs; $T $O/jobs.json jobs script $S/jobs.py trace.localhost $O/jobs-steps.json 2>$O/jobs.log; echo "exit $?"
step worker; timeout 900 $T $O/worker.json worker frappe --site trace.localhost worker --burst > $O/worker.log 2>&1; echo "exit $?"
(cd .. && $STOCK --site trace.localhost set-config allow_tests true >/dev/null)
for m in erpnext.selling.doctype.customer.test_customer erpnext.stock.doctype.item.test_item hrms.hr.doctype.leave_application.test_leave_application crm.permissions.test_view_settings; do
  step "test $m"; timeout 1800 $T $O/test-$m.json tests frappe --site trace.localhost run-tests --module $m > $O/test-$m.log 2>&1; echo "exit $?"; tail -3 $O/test-$m.log
done
step done
