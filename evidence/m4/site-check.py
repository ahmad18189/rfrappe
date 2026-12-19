"""BOT-01 checks (SRS: "Create two sites with different keys. Repeat creation of the first and
compare its database and file fingerprints."), plus the comparison with a stock site.
Secrets are never printed: passwords and keys appear only as shapes or as equal/different."""
import hashlib, json, os, re, subprocess, sys
import pymysql

SITES, STOCK_SITE, BIN = sys.argv[1], sys.argv[2], sys.argv[3]
ROOT = dict(host="mariadb", user="root", password=os.environ["DB_ROOT_PASSWORD"])


def conf(site):
    return json.load(open(os.path.join(site, "site_config.json")))


def shape(v):
    return re.sub(r"[A-Za-z0-9]", "x", v)


def file_fingerprint(site):
    out = []
    for root, dirs, files in os.walk(site):
        dirs.sort()
        rel = os.path.relpath(root, site)
        out.append(("d", rel, oct(os.stat(root).st_mode & 0o777)))
        for f in sorted(files):
            p = os.path.join(root, f)
            out.append(("f", os.path.join(rel, f), oct(os.stat(p).st_mode & 0o777), hashlib.sha256(open(p, "rb").read()).hexdigest()))
    return hashlib.sha256(json.dumps(out).encode()).hexdigest(), out


def db_fingerprint(db, user):
    c = pymysql.connect(**ROOT, database=db); cur = c.cursor()
    cur.execute("show tables"); tables = sorted(t for (t,) in cur.fetchall())
    sums = []
    for t in tables:
        cur.execute(f"checksum table `{t}`"); sums.append(cur.fetchone())
    cur.execute("select host from mysql.user where user=%s", (user,)); hosts = [h for (h,) in cur.fetchall()]
    grants = []
    for h in hosts:
        cur.execute(f"show grants for '{user}'@'{h}'"); grants += [g.split(" IDENTIFIED")[0] for (g,) in cur.fetchall()]
    cur.execute("select default_character_set_name, default_collation_name from information_schema.schemata where schema_name=%s", (db,))
    charset = cur.fetchone()
    return hashlib.sha256(json.dumps([sums, grants]).encode()).hexdigest(), len(tables), hosts, grants, charset


def new_site(*args):
    r = subprocess.run([BIN, SITES, *args], capture_output=True, text=True)
    return r.returncode, (r.stdout + r.stderr).strip()


a, b = os.path.join(SITES, "bot01-a.localhost"), os.path.join(SITES, "bot01-b.localhost")
ca, cb = conf(a), conf(b)
print("1. two sites, different keys:", "encryption keys differ" if ca["encryption_key"] != cb["encryption_key"] else "SAME KEY",
	"| db passwords differ" if ca["db_password"] != cb["db_password"] else "| SAME PASSWORD")
for site, c in (("a", ca), ("b", cb)):
	try:
		pymysql.connect(host="mariadb", user=c["db_user"], password=c["db_password"], database=c["db_name"]).close(); own = "connects"
	except Exception as e:
		own = f"FAILS {e}"
	other = cb if site == "a" else ca
	try:
		pymysql.connect(host="mariadb", user=c["db_user"], password=c["db_password"], database=other["db_name"]).close(); iso = "CAN OPEN the other site's database"
	except pymysql.err.OperationalError:
		iso = "is refused the other site's database"
	print(f"   site {site}: its user {own} to its database and {iso}")

fa, _ = file_fingerprint(a); da = db_fingerprint(ca["db_name"], ca["db_user"])
code, msg = new_site("bot01-a.localhost", "--db-name", ca["db_name"])
fa2, _ = file_fingerprint(a); da2 = db_fingerprint(ca["db_name"], ca["db_user"])
print(f"2. repeat creation of site a: exit {code}: {msg}")
print(f"   files: {'unchanged' if fa == fa2 else 'CHANGED'}; database ({da[1]} tables): {'unchanged' if da[0] == da2[0] else 'CHANGED'}")
code, msg = new_site("bot01-c.localhost", "--db-name", ca["db_name"])
print(f"   a new site naming site a's database: exit {code}: {msg}; folder left behind: {os.path.exists(os.path.join(SITES, 'bot01-c.localhost'))}")
fa3, _ = file_fingerprint(a); da3 = db_fingerprint(ca["db_name"], ca["db_user"])
print(f"   site a after that: files {'unchanged' if fa == fa3 else 'CHANGED'}, database {'unchanged' if da[0] == da3[0] else 'CHANGED'}")

print("3. compared with stock", os.path.basename(STOCK_SITE))
cs = conf(STOCK_SITE)
install_time = {"installed_apps", "flow_server_secret"}
stock_keys = sorted(set(cs) - install_time); rust_keys = sorted(set(cb))
print(f"   config keys at creation: stock {stock_keys}; Rust {rust_keys}; extra in Rust {sorted(set(rust_keys) - set(stock_keys))}")
for k in ("db_name", "db_password", "db_user"):
	print(f"   {k}: stock shape {shape(cs[k])}, Rust shape {shape(cb[k]) if k != 'db_name' else '(given)'}")
print(f"   db_user equals db_name: stock {cs['db_user'] == cs['db_name']}, Rust {cb['db_user'] == cb['db_name']}")
print(f"   encryption_key: Rust {len(cb['encryption_key'])} characters of URL-safe base64, Fernet's form")
ts, tr = open(os.path.join(STOCK_SITE, "site_config.json")).read(), open(os.path.join(b, "site_config.json")).read()
fmt = lambda t: (t[:2], t[-2:], len(t.split("\n")[1]) - len(t.split("\n")[1].lstrip()), t.endswith("\n"))
print(f"   config file format (start, end, indent, trailing newline): stock {fmt(ts)}, Rust {fmt(tr)}")
_, fs = file_fingerprint(STOCK_SITE); _, fr = file_fingerprint(b)
dirs = lambda fp: sorted((e[1], e[2]) for e in fp if e[0] == "d")
print(f"   folders and modes equal: {dirs(fs) == dirs(fr)} {dirs(fr)}")
files = lambda fp: sorted((e[1], e[2]) for e in fp if e[0] == "f")
print(f"   files: stock {files(fs)}")
print(f"          Rust  {files(fr)}")
ds = db_fingerprint(cs["db_name"], cs["db_user"]); dr = db_fingerprint(cb["db_name"], cb["db_user"])
norm = lambda g, c: [x.replace(f"`{c['db_user']}`", "`USER`").replace(f"`{c['db_name']}`", "`DB`") for x in g]
print(f"   user host scope: stock {ds[2]}, Rust {dr[2]}")
print(f"   grants equal in form: {norm(ds[3], cs) == norm(dr[3], cb)} {norm(dr[3], cb)}")
print(f"   charset and collation: stock {ds[4]}, Rust {dr[4]}")
