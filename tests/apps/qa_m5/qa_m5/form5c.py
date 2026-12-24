"""BOT-03 batch 5c (tools/desk5c_corpus.py): the hooks of the desk form cases. They act only on the
M5 Form DocTypes or while a case has set a flag, so the other tools' runs are unchanged."""

import time

import frappe

CLERK = "m5-clerk@example.com"


def any_timeline(doctype, docname):
	"""additional_timeline_content for "*": records its call, adds nothing."""
	seen = frappe.flags.get("qa5c_timeline")
	if isinstance(seen, list):
		seen.append([doctype, docname, type(docname).__name__])


def form_timeline(doctype, docname):
	"""additional_timeline_content for M5 Form Doc: one fixed entry; q5c-fail makes docinfo fail."""
	if docname == "q5c-fail":
		frappe.throw("q5c timeline")
	return [{"creation": "2026-01-02 00:00:00", "template": "q5c", "template_data": {"name": docname}}]


def dashboard(data):
	"""override_doctype_dashboards for M5 Form Doc."""
	data["heatmap"] = True
	if frappe.flags.get("qa5c_set"):
		data["q5c"] = {1, 2}
	return data


def form_doc_has_permission(doc, ptype=None, user=None, debug=False):
	"""has_permission for M5 Form Doc: the clerk is refused q5c-denied."""
	return not (user == CLERK and doc.get("name") == "q5c-denied")


def comment_has_permission(doc, ptype=None, user=None, debug=False):
	"""has_permission for Comment: one comment type is refused while a case says so."""
	denied = frappe.flags.get("qa5c_deny_comment")
	return not (denied and doc.get("comment_type") == denied)


def view_log(doc, method=None):
	"""doc_events of View Log: the view of q5c-hookfail cannot be written. In a request of p3-serve the
	refusal takes a second, which shows that the answer did not wait for it."""
	if doc.reference_name == "q5c-hookfail":
		if frappe.request and frappe.get_request_header("X-QA-Step"):
			time.sleep(1)
		frappe.throw("q5c view hook")
