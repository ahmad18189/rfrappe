"""frappe:frappe/desk/form/linked_with.py: the documents linked to a document, cancelling and
deleting them with it, and the "Linked With" listing. The logic is Rust's (`rust:desk_linked`,
BOT-03 batch 5c; `get_parent_doctypes` is `rust:desk_search`, batch 5a); this module keeps stock's
names, annotations and the state of `SubmittableDocumentTree`, and Rust calls back into them by
name."""

from collections import defaultdict

import frappe
import frappe.desk.form.load
import frappe.desk.form.meta
from frappe import _core
from frappe.model.delete_doc import LinkedDocumentsOverflow, get_dynamic_linked_docs  # noqa: F401
from frappe.model.delete_doc import get_linked_docs as get_statically_linked_docs  # noqa: F401
from frappe.model.dynamic_links import get_dynamic_link_map  # noqa: F401
from frappe.modules import load_doctype_module  # noqa: F401
from frappe.utils.scheduler import is_scheduler_inactive  # noqa: F401


@frappe.whitelist()
def get_submitted_linked_docs(
	doctype: str, name: str, ignore_doctypes_on_cancel_all: str | list[str] | None = None
) -> list[tuple]:
	"""linked_with.py:20-54."""
	return _core.linked_with_get_submitted_linked_docs(doctype, name, ignore_doctypes_on_cancel_all)


def collect_cancellation_blockers(
	doctype: str, name: str, ignore_doctypes_on_cancel_all=None, limit: int | None = None
) -> tuple[list, bool]:
	"""linked_with.py:57-75."""
	return _core.linked_with_collect_cancellation_blockers(doctype, name, ignore_doctypes_on_cancel_all, limit)


class SubmittableDocumentTree:
	"""linked_with.py:78-201: the state is here, the walk is Rust's."""

	def __init__(self, doctype: str, name: str):
		self.root_doctype = doctype
		self.root_docname = name

		# Documents those are yet to be visited for linked documents.
		self.to_be_visited_documents = {doctype: [name]}
		self.visited_documents = defaultdict(list)
		self.depth_by_document = {(doctype, name): 0}
		self.truncated = False
		self.fetch_limit = None

		self._submittable_doctypes = None  # All submittable doctypes in the system
		self._references_across_doctypes = None  # doctype wise links/references

	def get_all_children(self, ignore_doctypes_on_cancel_all, limit=None):
		"""linked_with.py:101-136."""
		return _core.linked_tree_get_all_children(self, ignore_doctypes_on_cancel_all, limit)

	def visit_current_level(self, ignore_doctypes_on_cancel_all):
		"""linked_with.py:138-149."""
		return _core.linked_tree_visit_current_level(self, ignore_doctypes_on_cancel_all)

	def get_next_level_children(self, parent_dt, parent_names):
		"""linked_with.py:151-175."""
		return _core.linked_tree_get_next_level_children(self, parent_dt, parent_names)

	def get_doctype_references(self, doctype):
		"""linked_with.py:177-185."""
		return _core.linked_tree_get_doctype_references(self, doctype)

	def get_document_sources(self):
		"""linked_with.py:187-189."""
		return _core.linked_tree_get_document_sources(self)

	def get_link_sources(self):
		"""linked_with.py:191-193."""
		return _core.linked_tree_get_link_sources(self)

	def get_submittable_doctypes(self) -> list[str]:
		"""linked_with.py:195-201."""
		return _core.linked_tree_get_submittable_doctypes(self)


def get_child_tables_of_doctypes(doctypes: list[str] | None = None):
	"""linked_with.py:204-235."""
	return _core.linked_with_get_child_tables_of_doctypes(doctypes)


def get_references_across_doctypes(
	to_doctypes: list[str] | None = None, limit_link_doctypes: list[str] | None = None
) -> list:
	"""linked_with.py:238-272."""
	return _core.linked_with_get_references_across_doctypes(to_doctypes, limit_link_doctypes)


def get_references_across_doctypes_by_link_field(
	to_doctypes: list[str] | None = None, limit_link_doctypes: list[str] | None = None
):
	"""linked_with.py:275-312."""
	return _core.linked_with_get_references_by_link_field(to_doctypes, limit_link_doctypes)


def get_references_across_doctypes_by_dynamic_link_field(
	to_doctypes: list[str] | None = None, limit_link_doctypes: list[str] | None = None
):
	"""linked_with.py:315-367."""
	return _core.linked_with_get_references_by_dynamic_link_field(to_doctypes, limit_link_doctypes)


def get_referencing_documents(
	reference_doctype: str,
	reference_names: list[str],
	link_info: dict,
	get_parent_if_child_table_doc: bool = True,
	parent_filters: list[list] | None = None,
	child_filters=None,
	allowed_parents=None,
	limit: int | None = None,
):
	"""linked_with.py:370-418."""
	return _core.linked_with_get_referencing_documents(
		reference_doctype,
		reference_names,
		link_info,
		parent_filters,
		child_filters,
		allowed_parents,
		limit,
	)


MAX_SYNCHRONOUS_LINKED_DOCS = 50


@frappe.whitelist()
def cancel_all_linked_docs(
	docs: str | list | None = None,
	ignore_doctypes_on_cancel_all: str | list[str] | None = None,
	root_doctype: str | None = None,
	root_name: str | None = None,
):
	"""linked_with.py:424-459."""
	return _core.linked_with_cancel_all_linked_docs(docs, ignore_doctypes_on_cancel_all, root_doctype, root_name)


def cancel_linked_doc(docinfo):
	"""linked_with.py:462-466."""
	return _core.linked_with_cancel_linked_doc(docinfo)


def is_cancelled_in_background(doctype):
	"""linked_with.py:469-471."""
	return _core.linked_with_is_cancelled_in_background(doctype)


MAX_LINKED_DOCUMENTS_LISTED = 500


@frappe.whitelist()
def get_linked_docs_to_delete(doctype: str, name: str) -> dict:
	"""linked_with.py:477-484."""
	return _core.linked_with_get_linked_docs_to_delete(doctype, name)


def collect_deletion_blockers(doctype: str, name: str, limit: int | None = None) -> tuple[list, bool]:
	"""linked_with.py:487-518."""
	return _core.linked_with_collect_deletion_blockers(doctype, name, limit)


@frappe.whitelist()
def delete_all_linked_docs(
	docs: str | list | None = None, root_doctype: str | None = None, root_name: str | None = None
) -> dict | None:
	"""linked_with.py:521-546."""
	return _core.linked_with_delete_all_linked_docs(docs, root_doctype, root_name)


def keep_currently_linked(
	docs, action, root_doctype, root_name, ignore_doctypes_on_cancel_all=None, limit=None
):
	"""linked_with.py:549-564."""
	return _core.linked_with_keep_currently_linked(
		docs, action, root_doctype, root_name, ignore_doctypes_on_cancel_all, limit
	)


def delete_linked_doc(docinfo):
	"""linked_with.py:567-569."""
	return _core.linked_with_delete_linked_doc(docinfo)


def enqueue_discovery(action, root_doctype, root_name, ignore_doctypes_on_cancel_all=None):
	"""linked_with.py:572-579."""
	return _core.linked_with_enqueue_discovery(action, root_doctype, root_name, ignore_doctypes_on_cancel_all)


def enqueue_linked_docs_processing(
	docs, action, root_doctype, root_name, ignore_doctypes_on_cancel_all=None, discover=False
):
	"""linked_with.py:582-604."""
	return _core.linked_with_enqueue_linked_docs_processing(
		docs, action, root_doctype, root_name, ignore_doctypes_on_cancel_all, discover
	)


def process_linked_docs_in_background(
	docs, action, root=None, discover=False, ignore_doctypes_on_cancel_all=None
):
	"""linked_with.py:607-639."""
	return _core.linked_with_process_linked_docs_in_background(
		docs, action, root, discover, ignore_doctypes_on_cancel_all
	)


def linked_docs_job_message(action, count, error=None):
	"""linked_with.py:642-649."""
	return _core.linked_with_job_message(action, count, error)


def notify_linked_docs_processed(message):
	"""linked_with.py:652-659."""
	return _core.linked_with_notify_processed(message)


def deduplicated(docs):
	"""linked_with.py:662-671."""
	return _core.linked_with_deduplicated(docs)


DEFERRABLE_ERRORS = (frappe.ValidationError, frappe.PermissionError, frappe.QueryTimeoutError)


def process_linked_docs_in_dependency_order(docs, process, progress_title=None):
	"""linked_with.py:679-713."""
	return _core.linked_with_process_in_dependency_order(docs, process, progress_title)


def capture_pending_side_effects() -> dict:
	"""linked_with.py:716-727."""
	return _core.linked_with_capture_side_effects()


def discard_side_effects_since(counts: dict):
	"""linked_with.py:730-752."""
	return _core.linked_with_discard_side_effects(counts)


def validate_linked_doc(docinfo, ignore_doctypes_on_cancel_all=None):
	"""linked_with.py:755-783."""
	return _core.linked_with_validate_linked_doc(docinfo, ignore_doctypes_on_cancel_all)


def get_exempted_doctypes():
	"""linked_with.py:786-788."""
	return _core.linked_with_get_exempted_doctypes()


def get_linked_docs(doctype: str, name: str, linkinfo: dict | None = None) -> dict[str, list]:
	"""linked_with.py:791-907."""
	return _core.linked_with_get_linked_docs(doctype, name, linkinfo)


@frappe.whitelist()
def get(doctype: str, docname: str):
	"""linked_with.py:910-914."""
	return _core.linked_with_get(doctype, docname)


@frappe.whitelist()
def get_linked_doctypes(doctype: str, without_ignore_user_permissions_enabled: int | bool = False):
	"""linked_with.py:917-936."""
	return _core.linked_with_get_linked_doctypes(doctype, without_ignore_user_permissions_enabled)


def _get_linked_doctypes(doctype, without_ignore_user_permissions_enabled=False):
	"""linked_with.py:939-950."""
	return _core.linked_with_compute_linked_doctypes(doctype, without_ignore_user_permissions_enabled)


def get_parent_doctypes(
	child_doctypes, without_ignore_user_permissions_enabled=False
) -> dict[str, list[str]]:
	"""linked_with.py:953-969."""
	return _core.linked_with_get_parent_doctypes(child_doctypes, without_ignore_user_permissions_enabled)


def remove_excluded_doctypes(linked_doctypes: dict) -> dict:
	"""linked_with.py:972-993."""
	return _core.linked_with_remove_excluded_doctypes(linked_doctypes)


def get_linked_fields(doctype, without_ignore_user_permissions_enabled=False):
	"""linked_with.py:996-1048."""
	return _core.linked_with_get_linked_fields(doctype, without_ignore_user_permissions_enabled)


def get_custom_fields_of_existing_doctypes(filters, fields) -> list[dict]:
	"""linked_with.py:1051-1060."""
	return _core.linked_with_get_custom_fields_of_existing_doctypes(filters, fields)


def get_dynamic_linked_fields(doctype, without_ignore_user_permissions_enabled=False):
	"""linked_with.py:1063-1085."""
	return _core.linked_with_get_dynamic_linked_fields(doctype, without_ignore_user_permissions_enabled)


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise NotImplementedError(f"frappe.desk.form.linked_with.{name} is not implemented in RFrappe yet")
