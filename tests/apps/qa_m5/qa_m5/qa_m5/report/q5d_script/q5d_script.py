"""BOT-03 batch 5d (tools/desk5d_corpus.py): a standard Script Report whose answer the case chooses.

In a test process the case puts it in frappe.flags.q5d: the value to return, or a function of the filters.
Over HTTP and in a worker there are no flags: the filter `q5d` names what to do, and without it the report
reads M5 Perm Doc."""

import datetime
import time

import frappe

COLUMNS = [
	{"fieldname": "name", "label": "Name", "fieldtype": "Link", "options": "M5 Perm Doc", "width": 120},
	{"fieldname": "ref", "label": "Ref", "fieldtype": "Link", "options": "M5 Perm Ref", "width": 100},
	{"fieldname": "amount", "label": "Amount", "fieldtype": "Int"},
	{"fieldname": "phone", "label": "Phone", "fieldtype": "Data"},
	{"fieldname": "secret", "label": "Secret", "fieldtype": "Data", "hidden": 1},
	{"fieldname": "spent", "label": "Spent", "fieldtype": "Duration"},
	{"fieldname": "due", "label": "Due", "fieldtype": "Date", "width": 90},
]


def rows():
	data = frappe.db.sql(
		"select name, ref, amount, phone, secret, amount * 60 as spent, due from `tabM5 Perm Doc`"
		" where name in ('d-a', 'd-b', 'd-c', 'd-empty', 'hp-denied', 'pq-hidden') order by name",
		as_dict=True,
	)
	return data


def execute(filters=None):
	act = frappe.flags.get("q5d")
	if act is not None:
		return act(filters) if callable(act) else act
	mode = (filters or {}).get("q5d")
	if mode == "fail":
		frappe.throw("q5d fails")
	if mode == "empty":
		return [dict(c) for c in COLUMNS], []
	if mode == "none":
		return None
	if mode == "slow":
		time.sleep(16)
	if mode == "lists":
		return ["Name:Link/M5 Perm Doc:120", "Ref:Link/M5 Perm Ref", "Amount:Int"], [[r.name, r.ref, r.amount] for r in rows()]
	return [dict(c) for c in COLUMNS], rows(), "q5d message"
