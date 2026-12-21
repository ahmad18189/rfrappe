"""frappe:frappe/desk/search.py: Link-field and search-box search, in Rust (`rust:desk_search`, BOT-03
batch 5a). `search_link` keeps its `http_cache` here, under this module's name, so its
Cache-Control header is sent for the same request paths as stock's."""

from typing import NotRequired, TypedDict

import frappe
from frappe import _core

# Backward compatibility, as stock (search.py:10-11)
from frappe import _, bold, is_whitelisted, validate_and_sanitize_search_inputs  # noqa: F401
from frappe.database.schema import SPECIAL_CHAR_PATTERN  # noqa: F401
from frappe.model.db_query import get_order_by  # noqa: F401
from frappe.utils.caching import http_cache

PAGE_LENGTH_FOR_LINK_VALIDATION = 25_000


def sanitize_searchfield(searchfield: str):
	"""search.py:23-28."""
	return _core.search_sanitize_searchfield(searchfield)


# this is called by the Link Field
class LinkSearchResults(TypedDict):
	"""frappe:frappe/desk/search.py:31-35."""

	value: str
	description: str
	label: NotRequired[str]
	image: NotRequired[str]


@frappe.whitelist()
@http_cache(max_age=60, stale_while_revalidate=5 * 60)
def search_link(
	doctype: str,
	txt: str,
	query: str | None = None,
	filters: str | dict | list | None = None,
	page_length: int = 10,
	searchfield: str | None = None,
	reference_doctype: str | None = None,
	ignore_user_permissions: bool = False,
	*,
	link_fieldname: str | None = None,
	start: int = 0,
	include_image: bool = False,
	keep_order: bool = False,
) -> list[LinkSearchResults]:
	"""search.py:39-73."""
	return _core.search_link(
		doctype,
		txt,
		query,
		filters,
		page_length,
		searchfield,
		reference_doctype,
		ignore_user_permissions,
		link_fieldname=link_fieldname,
		start=start,
		include_image=include_image,
		keep_order=keep_order,
	)


# this is called by the search box
@frappe.whitelist()
def search_widget(
	doctype: str,
	txt: str,
	query: str | None = None,
	searchfield: str | None = None,
	start: int = 0,
	page_length: int = 10,
	filters: str | None | dict | list = None,
	filter_fields: str | None = None,
	as_dict: bool = False,
	reference_doctype: str | None = None,
	ignore_user_permissions: bool = False,
	*,
	link_fieldname: str | None = None,
	for_link_validation: bool = False,
	query_filters_as_dict: bool = False,
	keep_order: bool = False,
):
	"""search.py:126-348."""
	return _core.search_widget(
		doctype,
		txt,
		query,
		searchfield,
		start,
		page_length,
		filters,
		filter_fields,
		as_dict,
		reference_doctype,
		ignore_user_permissions,
		link_fieldname=link_fieldname,
		for_link_validation=for_link_validation,
		query_filters_as_dict=query_filters_as_dict,
		keep_order=keep_order,
	)


def get_std_fields_list(meta, key):
	"""search.py:482-497."""
	return _core.search_get_std_fields_list(meta, key)


def build_for_autosuggest(res, doctype):
	"""search.py:500-530."""
	return _core.search_build_for_autosuggest(res, doctype)


def relevance_sorter(key, query, as_dict):
	"""search.py:541-544."""
	return _core.search_relevance_sorter(key, query, as_dict)


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise NotImplementedError(f"frappe.desk.search.{name} is not implemented in RFrappe yet")
