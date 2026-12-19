"""BOT-02: the schema operations of a fresh install, in the order they ran.

    python -I bot02_ops.py general-log <out.json>    stock: from MariaDB's general log (table)
    python -I bot02_ops.py sql-log <file> <out.json> Rust: from frappe-schema --sql-log

Keeps the statements that change the schema (CREATE/ALTER/DROP TABLE, CREATE INDEX) and names
the table each one acts on. Writes {"ops": [[kind, table], ...]}.
"""
import json, os, re, sys

DDL = re.compile(r"^\s*(create\s+table(?:\s+if\s+not\s+exists)?|alter\s+table|drop\s+table(?:\s+if\s+exists)?|create\s+(?:unique\s+|fulltext\s+)?index\s+\S+\s+on)\s+(?:`([^`]+)`|([^\s(]+))", re.I | re.S)

def ops(statements):
	out = []
	for s in statements:
		m = DDL.match(s)
		if m:
			kind = " ".join(m.group(1).lower().split()[:2])
			out.append([kind, (m.group(2) or m.group(3)).split(".")[-1]])
	return out

if sys.argv[1] == "general-log":
	import pymysql
	c = pymysql.connect(host="mariadb", user="root", password=os.environ["DB_ROOT_PASSWORD"])
	cur = c.cursor()
	cur.execute("select convert(argument using utf8mb4) from mysql.general_log where command_type in ('Query','Execute') order by event_time, thread_id")
	stmts = [r[0] for r in cur.fetchall()]
	out = sys.argv[2]
else:
	text = open(sys.argv[2], encoding="utf-8").read()
	# Each statement starts on a line of its own; INSERT values may hold ";" and line breaks.
	stmts = text.splitlines()
	out = sys.argv[3]
json.dump({"ops": ops(stmts)}, open(out, "w"))
print(f"{len(ops(stmts))} schema operations")
