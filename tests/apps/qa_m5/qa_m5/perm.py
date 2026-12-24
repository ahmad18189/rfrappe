"""BOT-03 batch 3 (tools/query-diff): the permission hooks of the permission fixture
(tools/perm_fixture.py). They decide only for the clerk, so the other tools' runs are unchanged."""

import frappe

CLERK = "m5-clerk@example.com"


def perm_doc_query_conditions(user, doctype=None):
	"""permission_query_conditions for M5 Perm Doc: a raw SQL string, as most apps return."""
	if user == CLERK:
		return "`tabM5 Perm Doc`.`title` != 'pq-hidden'"
	return ""


def owner_doc_query_conditions(user, doctype=None):
	"""permission_query_conditions for M5 Owner Doc: a PyPika criterion (frappe:frappe/database/
	query.py:1782-1784 takes terms as they are)."""
	if user == CLERK:
		table = frappe.qb.DocType("M5 Owner Doc")
		return table.title != "own-hidden"
	return None


def perm_doc_has_permission(doc, ptype=None, user=None, debug=False):
	"""has_permission for M5 Perm Doc: the clerk is refused the document titled hp-denied."""
	return not (user == CLERK and doc.get("title") == "hp-denied")


def assign_has_permission(doc, ptype=None, user=None, debug=False):
	"""BOT-03 batch 5b: has_permission for M5 Assign Doc, the clerk is refused q5b-a2."""
	return not (user == CLERK and doc.get("name") == "q5b-a2")


# BOT-03 batch 6b2 (tools/client6b2_corpus.py): has_permission of an app on the apps screen.
def app_no():
	return False


def app_clerk():
	return frappe.session.user == CLERK


def app_broken():
	raise frappe.ValidationError("no answer")
