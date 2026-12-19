set -e
cd /workspace
cargo build -q -p frappe-core --features db --bins
S=/benches/m4/bot01/sites
P=/target/venv/bin/python
# Start clean: this test folder, and the two test databases and their users.
$P -I -c "
import os,pymysql; c=pymysql.connect(host=\"mariadb\",user=\"root\",password=os.environ[\"DB_ROOT_PASSWORD\"]); cur=c.cursor()
for n in (\"_rbench_bot01_a\",\"_rbench_bot01_b\"):
    cur.execute(f\"drop database if exists \`{n}\`\"); cur.execute(\"select host from mysql.user where user=%s\",(n,))
    for (h,) in cur.fetchall(): cur.execute(f\"drop user \x27{n}\x27@\x27{h}\x27\")"
rm -rf /benches/m4/bot01; mkdir -p $S
echo "{\"db_host\": \"mariadb\"}" > $S/common_site_config.json
/target/debug/frappe-new-site $S bot01-a.localhost --db-name _rbench_bot01_a --db-host mariadb
/target/debug/frappe-new-site $S bot01-b.localhost --db-name _rbench_bot01_b --db-host mariadb
# Frappe built into site a, so its database fingerprint covers a whole install.
/target/debug/frappe-schema /benches/baseline/b/apps/frappe/frappe _rbench_bot01_a --python /benches/baseline/b/env/bin/python --admin-password-file /benches/.admin-pw > /benches/m4/bot01/schema-a.log 2>&1 && tail -1 /benches/m4/bot01/schema-a.log
$P -I /benches/m4/bot01_check.py $S /benches/baseline/b/sites/core-ref9.localhost /target/debug/frappe-new-site
for s in a b; do /benches/baseline/b/env/bin/python -I -c "
import json,sys; from cryptography.fernet import Fernet
f=Fernet(json.load(open(sys.argv[1]))[\"encryption_key\"].encode()); assert f.decrypt(f.encrypt(b\"x\"))==b\"x\"; print(\"   site $s: the encryption key works with Fernet\")" $S/bot01-$s.localhost/site_config.json; done
