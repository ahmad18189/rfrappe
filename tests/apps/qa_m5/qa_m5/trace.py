"""Records what the framework calls, in order, for the comparison."""

import frappe

EVENTS = []
# Set by the scenario: what a hook does besides recording (the ARC-04 and commit cases).
ACTIONS = {}


def record(kind, doc, method):
	EVENTS.append((kind, doc.doctype, getattr(doc, "name", None), method, getattr(doc, "docstatus", None)))
	action = ACTIONS.get((kind, method))
	if action:
		action(doc)


def doc_event(doc, method):
	record("doc_events", doc, method)


def any_event(doc, method):
	if doc.doctype in ("M5 Order", "M5 Order Item", "M5 Note"):
		record("doc_events *", doc, method)


def has_permission(doc, ptype=None, user=None, debug=False):
	EVENTS.append(("has_permission", doc.doctype, getattr(doc, "name", None), ptype, user))
	# Piece 3 (tools/p3-serve): orders titled p3-private are refused to the clerk, for the 403 call.
	if (getattr(doc, "title", None) or "").startswith("p3-private") and user == "m5-clerk@example.com":
		return False
	deny = ACTIONS.get(("has_permission", ptype))
	# None counts as a refusal in stock (frappe:frappe/permissions.py:497-499).
	return not (deny and deny(doc, user))
