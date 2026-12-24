"""BOT-03 batch 5d (tools/report-timer): a standard Script Report that sleeps for `sleep` seconds and then answers with
its site and user, or raises when `fail` is given."""

import time

import frappe


def execute(filters=None):
	time.sleep(float(filters.get("sleep") or 0))
	if filters.get("fail"):
		frappe.throw("b5d timer fails")
	return [{"fieldname": "name", "label": "Name", "fieldtype": "Data"}], [{"name": f"{filters.get('say')} {frappe.session.user}"}]
