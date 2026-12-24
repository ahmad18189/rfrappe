"""`frappe.utils.nestedset` (frappe:frappe/utils/nestedset.py): trees kept as nested sets
(BOT-03 batch 1b).

To use one, a DocType names its parent field `parent_<doctype>` or sets `nsm_parent_field`, has an
`old_parent` field, and its controller subclasses NestedSet or calls `update_nsm(doc)` in
`on_update`. NestedSet stays a Python class that apps subclass and override (decision 0002); each
method and function is one call into the Rust kernel, which calls the overridable ones back by name."""

from collections.abc import Iterator

import frappe
from frappe import _core
from frappe.model.document import Document


class NestedSetRecursionError(frappe.ValidationError):
	pass


class NestedSetMultipleRootsError(frappe.ValidationError):
	pass


class NestedSetChildExistsError(frappe.ValidationError):
	pass


class NestedSetInvalidMergeError(frappe.ValidationError):
	pass


def update_nsm(doc):
	"""nestedset.py:41-65, called in `on_update`."""
	_core.nestedset_update_nsm(doc)


def restore_nsm_fields(doc, old_parent_field):
	"""nestedset.py:68-77."""
	_core.nestedset_restore_nsm_fields(doc, old_parent_field)


def update_add_node(doc, parent, parent_field):
	"""nestedset.py:80-111."""
	return _core.nestedset_update_add_node(doc, parent, parent_field)


def update_move_node(doc: Document, parent_field: str):
	"""nestedset.py:114-177."""
	_core.nestedset_update_move_node(doc, parent_field)


@frappe.whitelist()
def rebuild_tree_for_doctype(doctype: str) -> None:
	"""nestedset.py:180-184."""
	frappe.only_for("System Manager")
	rebuild_tree(doctype)


def rebuild_tree(doctype: str) -> None:
	"""nestedset.py:187-214."""
	_core.nestedset_rebuild_tree(doctype)


def rebuild_node(doctype, parent, left, parent_field):
	"""nestedset.py:217-242."""
	return _core.nestedset_rebuild_node(doctype, parent, left, parent_field)


def validate_loop(doctype, name, lft, rgt):
	"""nestedset.py:245-248."""
	_core.nestedset_validate_loop(doctype, name, lft, rgt)


def remove_subtree(doctype: str, name: str, throw=True):
	"""nestedset.py:251-275. Runs no controller hook of the documents it deletes."""
	_core.nestedset_remove_subtree(doctype, name, throw)


class NestedSet(Document):
	"""nestedset.py:278-388."""

	def __setup__(self):
		if self.meta.get("nsm_parent_field"):
			self.nsm_parent_field = self.meta.nsm_parent_field

	def after_insert(self):
		_core.nestedset_after_insert(self)

	def on_update(self):
		update_nsm(self)
		self.validate_ledger()

	def on_trash(self, allow_root_deletion=False):
		_core.nestedset_on_trash(self)

	def validate_if_child_exists(self):
		_core.nestedset_validate_if_child_exists(self)

	def before_rename(self, olddn, newdn, merge=False, group_fname="is_group"):
		_core.nestedset_before_rename(self, newdn, merge, group_fname)

	def after_rename(self, olddn, newdn, merge=False):
		_core.nestedset_after_rename(self, newdn, merge)

	def validate_one_root(self):
		_core.nestedset_validate_one_root(self)

	def get_root_node_count(self):
		return _core.nestedset_get_root_node_count(self)

	def validate_ledger(self, group_identifier="is_group"):
		_core.nestedset_validate_ledger(self, group_identifier)

	def get_ancestors(self):
		return get_ancestors_of(self.doctype, self.name)

	def get_parent(self) -> "NestedSet":
		"""Return the parent Document."""
		parent_name = self.get(self.nsm_parent_field)
		if parent_name:
			return frappe.get_doc(self.doctype, parent_name)

	def get_children(self) -> Iterator["NestedSet"]:
		"""Return a generator that yields child Documents."""
		child_names = frappe.get_list(self.doctype, filters={self.nsm_parent_field: self.name}, pluck="name")
		for name in child_names:
			yield frappe.get_doc(self.doctype, name)


def get_root_of(doctype):
	"""nestedset.py:391-402."""
	return _core.nestedset_get_root_of(doctype)


def get_ancestors_of(doctype, name, order_by="lft desc", limit=None):
	"""nestedset.py:405-416."""
	return _core.nestedset_get_ancestors_of(doctype, name, order_by, limit)


def get_descendants_of(doctype, name, order_by="lft desc", limit=None, ignore_permissions=False):
	"""nestedset.py:419-434."""
	return _core.nestedset_get_descendants_of(doctype, name, order_by, limit, ignore_permissions)


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise NotImplementedError(f"frappe.utils.nestedset.{name} is not implemented in RFrappe yet")
