"""qa_m5's notification_config hook (BOT-03 batch 4b, tools/docs4b_qa_cases.py): an app config
as ERPNext's (erpnext/hooks.py:116), so every save goes through clear_doctype_notifications with
an app's config merged in. Batch 5a (tools/desk5a_corpus.py) adds flag-driven modes; with no flag
set the output is 4b's."""

import frappe


class QaDDLError(Exception):
	"""An exception whose first argument is MariaDB's 1412 (notifications.py:76-80): a class of
	this test app, so the harness does not count it as a fault in test code."""


def get_notification_config():
	config = {
		"for_doctype": {"M5 Order": {"docstatus": 0}, "M5 Note": "qa_m5.notifications.count_notes",
			"M5 Form Link": {"status": "Open"}},  # batch 5c: get_open_count's open filter
		"for_module": {"QA M5": "qa_m5.notifications.count_notes"},
	}
	if frappe.flags.qa5a_targets:
		config["targets"] = {
			"M5 Series Doc": {"filters": {"rate": (">=", 0)}, "target_field": "rate", "value_field": "ratio"}
		}
	return config


def count_notes(as_list=False):
	mode = frappe.flags.qa5a_notes
	if mode == "perm":
		raise frappe.PermissionError("qa")
	if mode == "noargs":
		raise frappe.ValidationError()
	if mode == "ddl":
		raise QaDDLError(1412, "qa")
	if mode == "other":
		raise frappe.ValidationError("qa")
	return 0
