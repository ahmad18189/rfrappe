"""BOT-03 batch 5a (tools/desk5a_corpus.py): search queries for search_widget's `query=` path
(frappe:frappe/desk/search.py:183-234) and an http_cache probe (frappe:frappe/utils/caching.py).
Test code."""

import frappe
from frappe.utils.caching import http_cache

ROWS = [["s-alpha", "Alpha"], ["s-beta", "Beta"]]


@frappe.whitelist()
@frappe.validate_and_sanitize_search_inputs
def query_ok(doctype, txt, searchfield, start, page_len, filters):
	return ROWS + [[doctype, txt, searchfield, start, page_len, repr(filters), repr(frappe.flags.ignore_user_permissions_for_doctype)]]


def query_nowl(doctype, txt, searchfield, start, page_len, filters):
	return ROWS


@frappe.whitelist(allow_guest=True)
def query_guest(doctype, txt, searchfield, start, page_len, filters):
	return ROWS


@frappe.whitelist()
def query_perm(doctype, txt, searchfield, start, page_len, filters):
	raise frappe.PermissionError("qa5a")


@frappe.whitelist()
def query_kwargs(doctype, txt, searchfield, start, page_len, filters, **kwargs):
	return [[doctype, txt, searchfield, start, page_len, repr(filters), repr(sorted(kwargs.items()))]]


@frappe.whitelist()
def query_first(doctype, txt, searchfield, start, page_len, filters):
	return [["first"]]


@frappe.whitelist()
@http_cache(public=True, max_age=5)
def probe_cached():
	return 1
