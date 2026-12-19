"""Piece 5 checks outside rows-dump: every DefaultValue row, the Singles of the doctypes these
steps write, and the row count of every table. Values are compared; times are checked by shape."""
import os, re, sys
import pymysql

TIME = re.compile(r"^\d{4}-\d\d-\d\d \d\d:\d\d:\d\d(\.\d+)?$")
SINGLES = ("System Settings", "Installed Applications", "Portal Settings", "Desktop Settings")


def load(db):
    c = pymysql.connect(host=os.environ.get("DB_HOST", "mariadb"), user="root", password=os.environ["DB_ROOT_PASSWORD"], database=db)
    with c.cursor(pymysql.cursors.DictCursor) as cur:
        cur.execute("select parent, parenttype, parentfield, defkey, defvalue, owner, modified_by, docstatus, idx from tabDefaultValue")
        defaults = {(r["parent"], r["defkey"]): r for r in cur.fetchall()}
        cur.execute("select doctype, field, value from tabSingles where doctype in %s", (SINGLES,))
        singles = {(r["doctype"], r["field"]): r["value"] for r in cur.fetchall()}
        cur.execute("show tables")
        counts = {}
        for (t,) in [tuple(r.values()) for r in cur.fetchall()]:
            cur.execute(f"select count(*) n from `{t}`")
            counts[t] = cur.fetchone()["n"]
    return defaults, singles, counts


(sd, ss, sc), (rd, rs, rc) = load(sys.argv[1]), load(sys.argv[2])
only_s, only_r = sorted(set(sd) - set(rd)), sorted(set(rd) - set(sd))
differ = sorted(k for k in set(sd) & set(rd) if sd[k] != rd[k])
print(f"DefaultValue: stock {len(sd)}, Rust {len(rd)}; only in stock {only_s}; only in Rust {only_r}; differ {differ}")
sdiff = [(k, ss.get(k), rs.get(k)) for k in sorted(set(ss) | set(rs))
	if ss.get(k) != rs.get(k) and not (k[1] == "modified" and TIME.match(ss.get(k) or "") and TIME.match(rs.get(k) or ""))]
print(f"Singles of {', '.join(SINGLES)}: stock {len(ss)}, Rust {len(rs)}; differ {sdiff}")
cdiff = [(t, sc.get(t), rc.get(t)) for t in sorted(set(sc) | set(rc)) if sc.get(t) != rc.get(t)]
print(f"tables: stock {len(sc)}, Rust {len(rc)}; row counts differ in {cdiff}")
