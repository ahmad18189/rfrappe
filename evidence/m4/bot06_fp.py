"""BOT-06: a site's fingerprint, its files and its database, to show recovery left it alone.

    python -I bot06_fp.py <site folder> <database> <out.json>

Files: path, mode and SHA-256 of every file. Database: each table's CHECKSUM TABLE, the account
and its grants.
"""
import hashlib, json, os, sys
import pymysql

folder, database, out = sys.argv[1:4]
files = {}
for base, dirs, names in os.walk(folder):
	for n in names:
		p = os.path.join(base, n)
		files[os.path.relpath(p, folder)] = [oct(os.stat(p).st_mode & 0o777), hashlib.sha256(open(p, "rb").read()).hexdigest()]
c = pymysql.connect(host="mariadb", user="root", password=os.environ["DB_ROOT_PASSWORD"], database=database)
cur = c.cursor()
cur.execute("show tables")
tables = sorted(r[0] for r in cur.fetchall())
checksums = {}
for t in tables:
	cur.execute(f"checksum table `{t}` extended")
	checksums[t] = cur.fetchone()[1]
config = json.load(open(os.path.join(folder, "site_config.json")))
cur.execute("select host from mysql.user where user=%s", (config["db_user"],))
hosts = sorted(r[0] for r in cur.fetchall())
grants = []
for h in hosts:
	cur.execute(f"show grants for '{config['db_user']}'@'{h}'")
	grants += [r[0].replace(config["db_user"], "USER") for r in cur.fetchall()]
json.dump({"files": files, "tables": checksums, "grants": grants}, open(out, "w"), indent=1, sort_keys=True)
print(f"{len(files)} files, {len(tables)} tables, {len(grants)} grants")
