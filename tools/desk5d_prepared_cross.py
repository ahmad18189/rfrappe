#!/usr/bin/env python3
"""tools/desk5d_prepared_cross.py: prepared results and Files written by one side and used by the other, committed
(BOT-03 batch 5d, second part).

    tools/desk5d_prepared_cross.py --stock-python P --rfrappe-python P --bench DIR [--site m5b.localhost]
        [--other-site m5a.localhost] [--only TEXT ...] [--out FILE]

Every case has two roles: `A` writes, `B` uses what A wrote. It runs four times on one site: stock/stock first, whose
values are the expected ones, then RFrappe/stock, stock/RFrappe and RFrappe/RFrappe. A step is a fresh process and one
request (tools/form-cross's worker); `WA` and `WB` are one burst of that side's own rq worker on `long`; `O` is B on
the other site. `disk()` lists what the case left in the site's file folders, with length and SHA-256.

It commits, and puts back what it changed: after each run stock removes the rows and files that were not there before,
form-cross's TRAIL and JOBS remove the trail and the jobs. No worker listens on `default`, whose jobs are the fixture's.
At the end the site is compared with the start: rows, the checksum of every table, files, queues. Run it alone on the bench.
"""

import argparse
import json
import os
import re
import subprocess
import sys
from importlib.machinery import SourceFileLoader

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
sys.dont_write_bytecode = True
form_cross = SourceFileLoader("form_cross", os.path.join(HERE, "form-cross")).load_module()

PRE = r'''
frappe.conf.developer_mode = 0
import gzip, hashlib, os, redis
from frappe.core.doctype.prepared_report import prepared_report as cp
CLERK, CLERK2, OTHER = "m5-clerk@example.com", "m5-clerk2@example.com", "m5-other@example.com"
raw = redis.Redis.from_url(frappe.conf.redis_cache)
def stored(c):
    """A stored result: [its bytes are gzip's own for the text, the header, the text without the measured run time]"""
    text = gzip.decompress(c)
    return [gzip.compress(text, compresslevel=5) == c, c[:10].hex(), untimed(text)]
def untimed(text):
    import re
    return re.sub(r'"execution_time":[0-9.e-]+', '"execution_time":<time>', text.decode())
def as_(user, fn):
    frappe.set_user(user)
    frappe.local.response, frappe.local.message_log = frappe._dict(docs=[]), []
    try:
        return fn()
    except Exception as e:
        return [type(e).__name__, str(e)]
    finally:
        frappe.set_user("Administrator")
def disk():
    """What the case left on the disk: {folder/name: [length, sha]}, a stored result as `stored` gives it"""
    r = {}
    for folder in ("public/files", "private/files"):
        for n in sorted(os.listdir(frappe.get_site_path(*folder.split("/")))):
            path = frappe.get_site_path(*folder.split("/"), n)
            if f"{folder}/{n}" not in BASE and os.path.isfile(path):
                with open(path, "rb") as f:
                    c = f.read()
                r[f"{folder}/{n}"] = stored(c) if n.endswith(".json.gz") else [len(c), hashlib.sha256(c).hexdigest()]
    return r
def rows():
    """The File rows of the case, oldest first, without their random names. Size and hash of a stored result: are they the file's?"""
    r = [list(x) for x in frappe.db.sql("select file_name, file_url, is_private, file_size, content_hash, attached_to_doctype, if(attached_to_doctype='Prepared Report', '<pr>', attached_to_name), owner, folder from tabFile where name not in %s order by creation, file_name", (FILES,))]
    for x in r:
        if x[1].endswith(".json.gz"):
            with open(frappe.get_site_path(*x[1].strip("/").split("/")), "rb") as f:
                c = f.read()
            x[3:5] = [x[3] == len(c), x[4] == hashlib.md5(c).hexdigest()]
    return r
def newest(offset=0):
    return frappe.db.sql("select name from `tabPrepared Report` where report_name like 'Q5D%%' order by creation desc limit 1 offset %s", offset)[0][0]
def result(name):
    """The stored result: the row, and the exact bytes of its file"""
    d = frappe.db.get_value("Prepared Report", name, ["status", "owner", "filters", "report_name", "error_message", "job_id", "report_end_time", "peak_memory_usage"], as_dict=True)
    for f in frappe.db.sql("select file_url from tabFile where attached_to_doctype='Prepared Report' and attached_to_name=%s", name):
        with open(frappe.get_site_path(*f[0].strip("/").split("/")), "rb") as g:
            file = stored(g.read())
        break
    else:
        file = None
    return [d.status, d.owner, d.filters, d.report_name, (d.error_message or "").strip().splitlines()[-1:], bool(d.job_id), bool(d.report_end_time), (d.peak_memory_usage or 0) > 1000, file]
def content(where):
    d = frappe.get_doc("File", where)
    c = d.get_content()
    return [d.file_name, d.file_url, d.is_private, d.file_size, d.content_hash, c if isinstance(c, str) else c.hex(), d.exists_on_disk()]
def F(file_name, content, **k):
    return frappe.get_doc({"doctype": "File", "file_name": file_name, "content": content, **k})
def commit(v=None):
    frappe.db.commit(); out(v)
def seed():
    unseed()
    for dt, name, values in report_rows5d():
        ins(dt, name, **values)
def unseed():
    frappe.db.sql("delete from `tabHas Role` where parent like 'Q5D%%' or parent like 'q5d-cr%%'")
    for t in ("Report Filter", "Report Column"):
        frappe.db.sql(f"delete from `tab{t}` where parent like 'Q5D%%'")
    frappe.db.sql("delete from `tabCustom Role` where name like 'q5d-cr%%'")
    frappe.db.sql("delete from tabReport where name like 'Q5D%%'")
    for k in raw.scan_iter(f"{frappe.conf.db_name}|document_cache::Report::Q5D*"):
        raw.unlink(k)
    for f in raw.hkeys(f"{frappe.conf.db_name}|report_execution_time"):
        if f.startswith(b"Q5D"):
            raw.hdel(f"{frappe.conf.db_name}|report_execution_time", f)
    raw.unlink(f"{frappe.conf.db_name}|has_role:Report")
'''
# by stock after every run: only what was not there before
CLEAN = r'''
for path in disk():
    os.remove(frappe.get_site_path(*path.split("/")))
frappe.db.sql("delete from tabFile where name not in %s", (FILES,))
frappe.db.sql("delete from `tabPrepared Report` where name not in %s", (PREPARED,))
frappe.db.sql(f"delete from `tab{OD}` where name like 'b5x%%'")
for user, seen in NOTICES.items():   # a new Notification Log sets it to 0
    frappe.db.sql("update `tabNotification Settings` set seen=%s where name=%s", (seen, user))
frappe.db.commit(); frappe.clear_cache(); out(1)
'''
STATE = r'''
from collections import Counter
tables = frappe.db.get_tables(cached=False)
rq = redis.Redis.from_url(frappe.conf.redis_queue)
folders = {f: sorted(os.listdir(frappe.get_site_path(*f.split("/")))) for f in ("private/files", "public/files")}
counts = {t: frappe.db.sql(f"select count(*) from `{t}`")[0][0] for t in tables}
names = {t: sorted(frappe.db.sql(f"select name from `tab{t}`", pluck=True)) for t in ("File", "Prepared Report", "Report", "Has Role", "Custom Role", "Comment", "Error Log", "Notification Log", "Deleted Document", OD)}
notices = dict(frappe.db.sql("select name, seen from `tabNotification Settings`"))
sums = {t: frappe.db.sql(f"checksum table `{t}`")[0][1] for t in tables}
queues = {q: [j.decode() for j in rq.lrange(f"rq:queue:{frappe.conf.bench_id}:{q}", 0, -1)] for q in ("default", "short", "long")}
out({"counts": counts, "names": names, "files": folders, "queues": queues, "notices": notices, "sums": sums})
'''

ASK = 'out([sorted(as_(CLERK, lambda: cp.make_prepared_report("Q5D Prepared", {FILTERS}))), result(newest())]); frappe.db.commit()'
RUN = '(lambda r: [r.get("result"), r.get("columns"), r["doc"].status if r.get("doc") else None, r["doc"].filters if r.get("doc") else None])(qr.run("Q5D Prepared", {"prepared_report_name": n}))'
ATT = 'attached_to_doctype=OD, attached_to_name="b5x-d1"'
TWO = f'''ins(OD, "b5x-d1", owner=CLERK); ins(OD, "b5x-d2", owner=CLERK)
F("b5x-one.txt", "one", {ATT}).insert(); F("b5x-private.txt", "private", is_private=1, {ATT}).insert()
F("b5x-shared.txt", "shared", {ATT}).insert(); F("b5x-again.txt", "shared", attached_to_doctype=OD, attached_to_name="b5x-d2").insert()
commit([rows(), disk()])'''
SEEN = 'out([rows(), disk(), frappe.db.sql(f"select name from `tab{OD}` where name like \'b5x%%\' order by name", pluck=True)])'
CASES = [
	("prepared: asked for, made, read, deleted", [
		("A", ASK.replace("{FILTERS}", '{"b": 1, "a": "é"}')),
		("WA", ""),
		("A", "out([result(newest()), rows(), disk()])"),
		("B", "out([result(newest()), rows(), disk()])"),
		("B", f"from frappe.desk import query_report as qr\nn = newest()\nout([as_(u, lambda: {RUN}) for u in (CLERK, CLERK2, OTHER, 'Guest', 'Administrator')])"),
		("B", 'n = newest(); out([cp.get_last_processed_prepared_report(f, u, r) == n for f, u, r in (({"a": "é", "b": 1}, CLERK, "Q5D Prepared"), (\'{"b":1,"a":"é"}\', CLERK, "Q5D Prepared"), ({"a": "é"}, CLERK, "Q5D Prepared"), ({"a": "é", "b": 1}, CLERK2, "Q5D Prepared"), ({"a": "é", "b": 1}, CLERK, "Q5D Script"))])'),
		("B", 'n = newest(); out([as_(u, lambda: cp.download_attachment(n)) for u in (CLERK, CLERK2, "Guest")] + [as_("Administrator", lambda: [cp.download_attachment(n), [stored(c) if c[:2] == b"\\x1f\\x8b" else untimed(c) for c in [frappe.local.response.filecontent]], frappe.local.response.type])])'),
		("B", "import json\nn = newest(); out(as_(CLERK2, lambda: cp.delete_prepared_reports(json.dumps([{'name': n}])))); frappe.db.commit()"),
		("A", "out([result(newest())[0], rows(), disk()])"),
		("B", "import json\nn = newest(); out([as_(u, lambda: cp.delete_prepared_reports(json.dumps([{'name': n}]))) for u in (CLERK, 'Administrator')] + [disk()]); frappe.db.rollback()"),
		("A", "out([result(newest())[0], rows(), disk()])"),
		("B", "import json\nn = newest(); out(cp.delete_prepared_reports(json.dumps([{'name': n}]))); frappe.db.commit()"),
		("A", "out([frappe.db.count('Prepared Report', {'report_name': 'Q5D Prepared'}), rows(), disk()])"),
	]),
	("prepared: a failed report", [
		("A", ASK.replace("{FILTERS}", '{"q5d": "fail"}')),
		("WA", ""),
		("B", "out([result(newest()), rows(), disk()])"),
		("B", f"from frappe.desk import query_report as qr\nn = newest()\nout([(lambda r: r if isinstance(r, list) else r)(as_(u, lambda: (lambda r: [r.get('result'), r.get('error'), r['doc'].status])(qr.run('Q5D Prepared', {{'prepared_report_name': n}})))) for u in (CLERK, CLERK2)])"),
	]),
	("prepared: the connection is lost while the report runs", [
		("A", ASK.replace("{FILTERS}", '{"a": 1}')),
		("A", '''def lost(**k):
    try:
        frappe.db.sql("kill connection_id()")
    except Exception:
        pass
    raise ValueError("the report lost its connection")
n = newest(); cp.generate_report_result = lost; cp.generate_report(n); frappe.db.commit(); out(result(n))'''),
		("B", "out([result(newest()), rows(), disk(), frappe.db.sql('select subject from `tabNotification Log` where document_name=%s', 'Q5D Prepared', pluck=True)])"),
	]),
	("prepared: another site has none of it", [
		("A", ASK.replace("{FILTERS}", '{"a": 1}')),
		("WA", ""),
		("A", 'import json\nwith open("/tmp/b5x-name", "w") as f:\n    json.dump([newest(), frappe.db.get_value("File", {"attached_to_name": newest()}, ["name", "file_url"])], f)\nout(result(newest())[0])'),
		("O", '''import json
with open("/tmp/b5x-name") as f:
    n, (file, url) = json.load(f)
os.remove("/tmp/b5x-name")
def of(fn):
    try:
        return fn()
    except Exception as e:
        return type(e).__name__
out([of(lambda: cp.get_last_processed_prepared_report({"a": 1}, CLERK, "Q5D Prepared")), of(lambda: frappe.get_doc("Prepared Report", n).status), of(lambda: frappe.get_doc("File", file).get_content()),
    of(lambda: frappe.get_doc({"doctype": "File", "file_url": url, "file_name": "x"}).get_content())])'''),
	]),
	("File: written by one, read and deleted by the other", [
		("A", 'F("b5x-a.txt", "public é").insert(); F("b5x-b.bin", b"\\x00\\xff\\xfe", is_private=1).insert(); commit([rows(), disk()])'),
		("B", 'out([content({"file_name": n}) for n in ("b5x-a.txt", "b5x-b.bin")])'),
		("B", 'out([as_(CLERK, lambda: frappe.delete_doc("File", frappe.db.get_value("File", {"file_name": n}))) for n in ("b5x-a.txt", "b5x-b.bin")]); frappe.db.commit()'),
		("A", SEEN),
		("B", 'out([frappe.delete_doc("File", frappe.db.get_value("File", {"file_name": n})) for n in ("b5x-a.txt", "b5x-b.bin")] + [disk()]); frappe.db.rollback()'),
		("A", SEEN),
		("B", 'v = [frappe.delete_doc("File", frappe.db.get_value("File", {"file_name": n})) for n in ("b5x-a.txt", "b5x-b.bin")] + [disk()]; commit(v + [disk()])'),
		("A", SEEN),
	]),
	*[(f"File: one content, two rows, {what}", [
		("A", f'[F(f"b5x-{{i}}.txt", "the same", is_private={p}).insert() for i in (1, 2)]; commit([rows(), disk()])'),
		("B", f'F("b5x-3.txt", "the same", is_private={q}).insert(); commit([rows(), disk()])'),
		("B", 'frappe.delete_doc("File", frappe.db.get_value("File", {"file_name": "b5x-1.txt"})); commit([rows(), disk()])'),
		("A", 'out([content({"file_name": n}) for n in ("b5x-2.txt", "b5x-3.txt")]); frappe.delete_doc("File", frappe.db.get_value("File", {"file_name": "b5x-3.txt"})); frappe.db.commit()'),
		("B", SEEN),
		("A", 'frappe.delete_doc("File", frappe.db.get_value("File", {"file_name": "b5x-2.txt"})); commit([rows(), disk()])'),
		("B", SEEN),
	]) for what, p, q in (("public", 0, 0), ("private", 1, 1), ("public and private", 0, 1))],
	("File: one content, both rows deleted at once", [
		("A", '[F(f"b5x-{i}.txt", "the same").insert() for i in (1, 2)]; commit([rows(), disk()])'),
		("B", '[frappe.delete_doc("File", n) for n in frappe.db.sql("select name from tabFile where file_name like \'b5x%%\' order by file_name", pluck=True)]; commit([rows(), disk()])'),
		("A", SEEN),
	]),
	("File: an insert taken back", [
		("A", 'F("b5x-kept.txt", "kept").insert(); commit([rows(), disk()])'),
		("B", 'F("b5x-gone.txt", "gone").insert(); F("b5x-again.txt", "kept").insert(); v = [rows(), disk()]; frappe.db.rollback(); out(v + [rows(), disk()])'),
		("A", SEEN),
	]),
	("File: the document goes, with its files", [
		("A", TWO),
		("B", 'frappe.delete_doc(OD, "b5x-d1"); v = disk(); frappe.db.rollback(); out([v, rows(), disk()])'),
		("A", SEEN),
		("B", 'frappe.delete_doc(OD, "b5x-d1"); v = disk(); commit([v, rows(), disk()])'),
		("A", SEEN),
		("B", 'frappe.delete_doc(OD, "b5x-d2", delete_permanently=True); commit([rows(), disk()])'),
		("A", SEEN),
	]),
	# the clerk owns the document and has no "write" on it for the time of the step
	("File: the document goes, by the clerk", [
		("A", TWO),
		("B", '''def go():
    names = frappe.db.sql("select name from tabFile where attached_to_name='b5x-d1' order by file_name", pluck=True)
    may = [frappe.has_permission("File", "delete", n, user=CLERK) for n in names] + [frappe.has_permission(OD, "delete", "b5x-d1", user=CLERK)]
    return [may, as_(CLERK, lambda: frappe.delete_doc("File", names[0])), as_(CLERK, lambda: frappe.delete_doc(OD, "b5x-d1"))]
v = with_perm({(OD, "M5 Clerk"): {"write": 0}}, go); commit([v, rows(), disk()])'''),
		("A", SEEN),
	]),
]
NAMES = {"s": "stock", "r": "RFrappe"}


def pre(**known):
	"""desk5c's `at5` and `ins`, desk5d's reports up to `report_rows5d`, then PRE."""

	def part(name, start, end):
		with open(os.path.join(HERE, name)) as f:
			text = f.read()
		return text[text.index(start) : text.index(end)]

	return "\n".join((
		"import json",
		part("desk5c_qa_prelude.py", "def at5(", "def seed_rows("),
		'PD, OD, PR, SD = "M5 Perm Doc", "M5 Owner Doc", "M5 Perm Ref", "M5 Search Doc"',
		part("desk5d_qa_prelude.py", "def col5d(", "def seed5d("),
		*(f"{k} = {v!r}" for k, v in known.items()),
		part("desk5d_prepared_corpus.py", "def with_perm(", "def with_role5d("),
		PRE,
	))


def plain(value):
	"""Without the time in the name of a result's file and the random end of a name that was taken."""
	text = json.dumps(value, ensure_ascii=False, sort_keys=True)
	text = re.sub(r"20\d\d-\d\d?-\d\d?-\d\d?-\d\d?(?=[0-9a-f]*\.json\.gz)", "<time>", text)
	return json.loads(re.sub(r"(?<=<time>)[0-9a-f]{6}(?=\.json\.gz)", "", text))


def main():
	ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
	ap.add_argument("--stock-python", required=True)
	ap.add_argument("--rfrappe-python", required=True)
	ap.add_argument("--bench", required=True)
	ap.add_argument("--site", default="m5b.localhost")
	ap.add_argument("--other-site", default="m5a.localhost")
	ap.add_argument("--only", action="append", default=[])
	ap.add_argument("--directions", default="ss,rs,sr,rr", help="writer and user: s stock, r RFrappe")
	ap.add_argument("--out")
	args = ap.parse_args()
	cwd = os.path.join(args.bench, "sites")
	python = {"s": args.stock_python, "r": args.rfrappe_python}

	def step(side, code, site=args.site):
		worker = form_cross.Worker(python[side], site, cwd)
		answer = worker.step(code)
		worker.close()
		return answer

	def once(code):
		answer = step("s", code)
		if "error" in answer:
			sys.exit(f"desk5d_prepared_cross: {answer['error']}\n{answer.get('traceback', '')}")
		return answer["v"]

	def burst(side):
		p = subprocess.run(
			[python[side], "-m", "frappe.utils.bench_helper", "frappe", "worker", "--queue", "long", "--burst"],
			cwd=cwd, env={**os.environ, "PYTHONHASHSEED": "0"}, capture_output=True, text=True, timeout=180,
		)
		return {"v": p.returncode}

	form_cross.C = type("Cases", (), {"CROSS_PRE": pre(BASE=[], FILES=[""], PREPARED=[""], NOTICES={})})
	before = once(STATE)
	if before["queues"]["long"]:
		sys.exit("desk5d_prepared_cross: `long` is not empty")
	form_cross.C.CROSS_PRE = pre(
		BASE=[f"{folder}/{n}" for folder, names in before["files"].items() for n in names],
		FILES=[*before["names"]["File"], ""], PREPARED=[*before["names"]["Prepared Report"], ""],
		NOTICES=before["notices"],
	)
	trail = once(form_cross.TRAIL.replace("BEFORE", "None"))
	queued = once(form_cross.JOBS.replace("BEFORE", "None"))

	def tidy():
		once(CLEAN)
		once(form_cross.JOBS.replace("BEFORE", repr(queued)))
		once(form_cross.TRAIL.replace("BEFORE", repr(trail)))

	records, failed = [], 0
	try:
		once("seed(); commit(1)")
		for label, steps in CASES:
			if args.only and not any(t in label for t in args.only):
				continue
			expected = None
			for direction in args.directions.split(","):
				side = {"A": direction[0], "B": direction[1], "O": direction[1]}
				values, traces = [], []
				try:
					for who, code in steps:
						if who.startswith("W"):
							answer = burst(side[who[1]])
						else:
							answer = step(side[who], code, args.other_site if who == "O" else args.site)
						values.append(plain(answer.get("v", answer.get("error"))))
						traces.append(answer.get("traceback"))
				finally:
					tidy()
				bad = [f"step {i + 1} ({steps[i][0]}) raised {v!r}" for i, (v, t) in enumerate(zip(values, traces, strict=True)) if t]
				if expected is None:
					expected = values
				else:
					bad += [f"step {i + 1} ({steps[i][0]}): {v!r}\n         stock: {e!r}" for i, (v, e) in enumerate(zip(values, expected, strict=True)) if v != e]
				failed += bool(bad)
				records.append({"label": label, "direction": direction, "values": values, "failures": bad, "tracebacks": traces})
				print(f"{'FAIL' if bad else 'ok  '} {label}   (written by {NAMES[direction[0]]}, used by {NAMES[direction[1]]})", flush=True)
				for line in bad:
					print(f"       {line}", flush=True)
	finally:
		once("unseed(); commit(1)")
		tidy()
		after = once(STATE)
	left = [f"{k}: {k2} {before[k].get(k2)!r} -> {after[k].get(k2)!r}"[:400] for k in before for k2 in {**before[k], **after[k]} if before[k].get(k2) != after[k].get(k2)]
	print(f"{len(records) - failed}/{len(records)} runs pass; {len({r['label'] for r in records})} cases")
	print("the site is as it was" if not left else "LEFT ON THE SITE:\n  " + "\n  ".join(left))
	if args.out:
		with open(args.out, "w") as f:
			json.dump({"cases": records, "left": left}, f, indent=1, ensure_ascii=False)
	return bool(failed or left)


if __name__ == "__main__":
	sys.exit(main())
