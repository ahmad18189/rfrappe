"""Piece 4 checks outside rows-dump: __Auth, DefaultValue and the Singles after_install saves.
Prints no password or hash, only whether each verifies."""
import json, os, re, sys
import pymysql
from passlib.context import CryptContext

ctx = CryptContext(schemes=["pbkdf2_sha256", "argon2"])  # frappe:frappe/utils/password.py:15-20
password = open("/benches/.admin-pw").read().rstrip("\r\n")
TIME = re.compile(r"^\d{4}-\d\d-\d\d \d\d:\d\d:\d\d(\.\d+)?$")


def load(db):
    c = pymysql.connect(host=os.environ.get("DB_HOST", "mariadb"), user="root", password=os.environ["DB_ROOT_PASSWORD"], database=db)
    with c.cursor(pymysql.cursors.DictCursor) as cur:
        cur.execute("select * from __Auth"); auth = cur.fetchall()
        cur.execute("select parent, parenttype, parentfield, defkey, defvalue, owner, docstatus, idx from tabDefaultValue")
        defaults = {(r["parent"], r["defkey"]): r for r in cur.fetchall()}
        cur.execute("select doctype, field, value from tabSingles where doctype in ('Print Settings', 'Navbar Settings')")
        singles = {(r["doctype"], r["field"]): r["value"] for r in cur.fetchall()}
    return auth, defaults, singles


stock_db, rust_db = sys.argv[1:3]
(sa, sd, ss), (ra, rd, rs) = load(stock_db), load(rust_db)
for label, auth in (("stock", sa), ("Rust", ra)):
    shape = [(r["doctype"], r["name"], r["fieldname"], r["encrypted"], r["password"][:21]) for r in auth]
    ok = [ctx.verify(password, r["password"]) for r in auth]
    print(f"__Auth {label}: {shape}; password verifies: {ok}")
only_stock = sorted(set(sd) - set(rd)); only_rust = sorted(set(rd) - set(sd))
differ = sorted(k for k in set(sd) & set(rd) if sd[k] != rd[k])
print(f"DefaultValue: stock {len(sd)}, Rust {len(rd)}; only in stock {only_stock}; only in Rust {only_rust}; differ {differ}")
sdiff = sorted(k for k in set(ss) | set(rs) if ss.get(k) != rs.get(k) and not (k[1] == "modified" and TIME.match(ss.get(k) or "") and TIME.match(rs.get(k) or "")))
print(f"Singles of Print Settings and Navbar Settings: stock {len(ss)}, Rust {len(rs)}; differ {[(k, ss.get(k), rs.get(k)) for k in sdiff]}")
