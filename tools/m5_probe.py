"""M5 lifecycle scenario, run unchanged under stock Frappe and under RFrappe (tools/m5-lifecycle).

Usage: python m5_probe.py SITE OUT.json   (cwd: the bench's sites folder)

Each step runs the public API on "M5 Order" (qa_m5) and records: the hooks and step overrides
called, in order (qa_m5.trace.EVENTS); the exception, by class, base classes and message; the
message log as JSON; the warnings raised; and the rows of the qa_m5 tables afterwards. The run
also records which `frappe` it imported (QA-04). Before each step the probe runs `select 'qa-m5-step:<n>'` so the runner can cut the
database's general log into steps. Timestamps and hash names are replaced by ordinals in order
of first appearance, so both runs compare without freezing time; the site's own name (m5a or
m5b) becomes `<site>` and `msgprint`'s random exception ids become ordinals.
"""

import json
import os
import re
import sys
import traceback
import warnings

import frappe
import queued_jobs

SITE, OUT = sys.argv[1], sys.argv[2]
TABLES = ("tabM5 Order", "tabM5 Order Item", "tabM5 Note")
ORDER = {"tabM5 Order": "name", "tabM5 Order Item": "parent, parentfield, idx", "tabM5 Note": "note, creation"}
HASH = re.compile(r"^[0-9a-z]{10}$")
EXC_ID = re.compile(r"^[0-9a-f]{56}$")
TIMESTAMP = re.compile(r"\d{4}-\d\d-\d\d[ T]\d\d:\d\d:\d\d(?:\.\d+)?")
CLERK = "m5-clerk@example.com"
STEPS = []
_ordinals = {}
# hash names of rows: replaced where they appear inside text
_names = set()


def ordinal(kind, value):
	key = (kind, value)
	if key not in _ordinals:
		_ordinals[key] = f"<{kind}{sum(1 for k in _ordinals if k[0] == kind) + 1}>"
	return _ordinals[key]


def plain(value):
	if hasattr(value, "isoformat"):
		return ordinal("T", value.isoformat())
	if isinstance(value, (bytes, bytearray)):
		return value.decode("utf-8", "replace")
	return value


def normal(value):
	"""Timestamps, hash names, exception ids and the site name replaced, recursively."""
	if isinstance(value, dict):
		return {k: normal(v) for k, v in value.items()}
	if isinstance(value, list | tuple):
		return [normal(v) for v in value]
	if isinstance(value, str):
		if HASH.match(value):
			return ordinal("H", value)
		if EXC_ID.match(value):
			return ordinal("X", value)
		value = value.replace(SITE, "<site>")
		# hash names already seen (rows, events) where they appear inside text, e.g. messages
		for seen in _names:
			if seen in value:
				value = value.replace(seen, ordinal("H", seen))
		return TIMESTAMP.sub(lambda m: ordinal("T", m.group(0).replace("T", " ")), value)
	return plain(value)


def provider():
	core = getattr(frappe, "_core", None)
	info = getattr(frappe, "build_info", None)
	return {
		"frappe_file": os.path.realpath(frappe.__file__),
		"core_file": os.path.realpath(core.__file__) if core else None,
		"build_info": info() if callable(info) else info,
	}


def snapshot():
	rows = {}
	for table in TABLES:
		data = frappe.db.sql(f"select * from `{table}` order by {ORDER[table]}", as_dict=True)
		out = []
		for row in data:
			row = {k: plain(v) for k, v in row.items()}
			if table != "tabM5 Order":
				_names.add(row["name"])
				row["name"] = ordinal("H", row["name"])
			out.append(row)
		rows[table] = out
	return rows


def error_of(exc):
	return {
		"type": type(exc).__name__,
		"bases": [c.__name__ for c in type(exc).__mro__[1:] if c.__module__ != "builtins"][:4],
		"message": normal(str(exc)),
	}


def marker(n):
	frappe.db.sql("select %s", (f"qa-m5-step:{n}",))


def step(name, fn, user="Administrator", finish="commit"):
	from qa_m5 import trace

	n = len(STEPS) + 1
	frappe.set_user(user)
	trace.EVENTS.clear()
	frappe.local.message_log = []
	marker(n)
	record = {"step": name, "user": user}
	with warnings.catch_warnings(record=True) as caught:
		warnings.simplefilter("always")
		try:
			result = fn()
			record["result"] = normal(result)
		except Exception as exc:
			record["error"] = error_of(exc)
			record["trace_tail"] = traceback.format_exc().strip().splitlines()[-1][:300]
			finish = "rollback"
		messages = [json.loads(json.dumps(m, default=str)) for m in frappe.local.message_log]
		if finish == "commit":
			frappe.db.commit()
		else:
			frappe.db.rollback()
	record["messages"] = normal(messages)
	record["warnings"] = [[w.category.__name__, normal(str(w.message))] for w in caught]
	marker(f"{n}:end")
	record["events"] = [[ordinal("H", x) if isinstance(x, str) and HASH.match(x) else x for x in e] for e in trace.EVENTS]
	record["finish"] = finish
	record["rows"] = snapshot()
	trace.ACTIONS.clear()
	STEPS.append(record)


def order(title, items=(("a", 1), ("b", 2)), **extra):
	doc = frappe.get_doc(
		{
			"doctype": "M5 Order",
			"title": title,
			"party": "Administrator",
			"amount": 5,
			"items": [{"item": i, "qty": q} for i, q in items],
			**extra,
		}
	)
	return doc


def insert(title, **extra):
	return order(title, **extra).insert().name


def edit_o1():
	doc = frappe.get_doc("M5 Order", "O-1")
	doc.amount = 7
	doc.items[0].qty = 3
	doc.items = [doc.items[0]]
	doc.append("items", {"item": "c", "qty": 4})
	doc.save()
	return [(d.item, d.qty, d.idx) for d in doc.items]


def stale_save():
	first = frappe.get_doc("M5 Order", "O-1")
	second = frappe.get_doc("M5 Order", "O-1")
	first.amount = 8
	first.save()
	second.amount = 9
	second.save()


def submit(name):
	doc = frappe.get_doc("M5 Order", name)
	doc.submit()
	return doc.docstatus


def cancel(name):
	doc = frappe.get_doc("M5 Order", name)
	doc.cancel()
	return doc.docstatus


def save(name, **changes):
	doc = frappe.get_doc("M5 Order", name)
	for k, v in changes.items():
		setattr(doc, k, v)
	doc.save()


def delete(doctype, name):
	frappe.delete_doc(doctype, name)
	return frappe.db.exists(doctype, name)


def reads_parent_and_inserts(doc):
	"""ARC-04: a hook reads the parent back and inserts another document in the same transaction."""
	again = frappe.get_doc("M5 Order", doc.name)
	frappe.get_doc({"doctype": "M5 Note", "order": doc.name, "note": f"amount {again.amount}"}).insert()


def reentry_as_clerk():
	"""ARC-04 as the clerk: inside the controller's after_insert, the session user, the site and
	the database session are the caller's, and the hook sees its own uncommitted row."""
	from qa_m5 import trace

	outer = (frappe.session.user, frappe.local.site, frappe.db.sql("select connection_id()")[0][0])
	seen = {}

	def inner(doc):
		seen["inner"] = (frappe.session.user, frappe.local.site, frappe.db.sql("select connection_id()")[0][0])
		seen["own_row"] = frappe.db.sql("select amount from `tabM5 Order` where name=%s", (doc.name,))

	trace.ACTIONS[("controller", "after_insert")] = inner
	insert("O-10")
	return {
		"user_in_hook": seen["inner"][0],
		"same_user": seen["inner"][0] == outer[0],
		"same_site": seen["inner"][1] == outer[1],
		"same_connection": seen["inner"][2] == outer[2],
		"own_row": [list(r) for r in seen["own_row"]],
	}


def main():
	from qa_m5 import trace

	frappe.init(SITE, sites_path=".")
	frappe.connect()
	jobs = queued_jobs.queued(frappe)
	for table in reversed(TABLES):
		# not the fixture's own rows (tools/perm_fixture.py FORM5C_ROWS), which other cases link to
		frappe.db.sql(f"delete from `{table}` where name not like 'm5f-%%'")
	frappe.db.sql("delete from `tabDeleted Document` where deleted_doctype like 'M5 %%'")
	frappe.db.commit()

	step("insert O-1", lambda: insert("O-1"))
	step("save O-1: change a field, edit, drop and add rows", edit_o1)
	step("stale save of O-1", stale_save)
	step("submit O-1", lambda: submit("O-1"))
	step("save a submitted O-1 without changes", lambda: save("O-1"))
	step("cancel O-1", lambda: cancel("O-1"))
	step("save a cancelled O-1", lambda: save("O-1", amount=1))
	step("delete the cancelled O-1", lambda: delete("M5 Order", "O-1"))

	step("insert O-2", lambda: insert("O-2"))
	step("insert O-2 again (duplicate)", lambda: insert("O-2"))
	step("insert with no title", lambda: insert(""))
	step("insert with a party that does not exist", lambda: insert("O-3", party="nobody@example.com"))
	step("insert with a negative amount", lambda: insert("O-3", amount=-1))
	step("insert an item with no item", lambda: order("O-3", items=(("", 1),)).insert().name)
	step("cancel a draft O-2", lambda: cancel("O-2"))

	trace.ACTIONS[("controller", "after_insert")] = reads_parent_and_inserts
	step("insert O-4, whose hook reads it and inserts a note (ARC-04)", lambda: insert("O-4"))
	step("delete O-4 while a note links to it", lambda: delete("M5 Order", "O-4"))
	trace.ACTIONS[("doc_events", "validate")] = lambda doc: frappe.db.commit()
	step("commit inside a doc_events hook, then roll back", lambda: insert("O-5"), finish="rollback")
	trace.ACTIONS[("controller", "validate")] = lambda doc: frappe.db.commit()
	step("commit inside a controller hook, then roll back", lambda: insert("O-6"), finish="rollback")
	step("delete the M5 Note rows and O-2", lambda: [delete("M5 Note", n) for n in frappe.get_all("M5 Note", pluck="name")] + [delete("M5 Order", "O-2"), delete("M5 Order", "O-4")])

	step("clerk inserts O-7", lambda: insert("O-7"), user=CLERK)
	step("clerk saves O-7", lambda: save("O-7", amount=6), user=CLERK)
	trace.ACTIONS[("has_permission", "write")] = lambda doc, user: user == CLERK
	step("clerk's save of O-7 denied by the has_permission hook", lambda: save("O-7", amount=9), user=CLERK)
	step("clerk submits O-7", lambda: submit("O-7"), user=CLERK)
	step("clerk deletes a submitted O-7", lambda: delete("M5 Order", "O-7"), user=CLERK)
	step("clerk cancels O-7", lambda: cancel("O-7"), user=CLERK)
	step("clerk deletes O-7", lambda: delete("M5 Order", "O-7"), user=CLERK)
	step("Guest inserts O-8", lambda: insert("O-8"), user="Guest")
	step("clerk inserts O-10, whose hook checks user, site and connection (ARC-04)", reentry_as_clerk, user=CLERK)

	trace.ACTIONS[("override", "run_before_save_methods")] = lambda doc: setattr(doc, "amount", 11)
	step("insert O-9 through a run_before_save_methods override that sets the amount", lambda: insert("O-9"))
	trace.ACTIONS[("override", "check_if_latest")] = lambda doc: setattr(doc, "amount", 12)
	step("save O-9 through a check_if_latest override that sets the amount", lambda: save("O-9", amount=3))
	step("submit O-9 through the submit override", lambda: submit("O-9"))
	step("cancel O-9 through the cancel override", lambda: cancel("O-9"))

	deleted = frappe.db.sql(
		"select deleted_doctype, deleted_name, data from `tabDeleted Document` where deleted_doctype like 'M5 %%' order by creation",
		as_dict=True,
	)
	for row in deleted:
		row["data"] = json.loads(row["data"])
	deleted = normal(deleted)
	with open(OUT, "w") as f:
		json.dump({"provider": provider(), "steps": STEPS, "deleted_documents": deleted, "connection_id": frappe.db.sql("select connection_id()")[0][0]}, f, indent=1, default=str)
	queued_jobs.drop_new(frappe, jobs)
	frappe.destroy()


if __name__ == "__main__":
	main()
