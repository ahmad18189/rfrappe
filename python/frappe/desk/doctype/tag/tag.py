"""frappe:frappe/desk/doctype/tag/tag.py (BOT-03 batch 5b): the Tag controller (an empty class),
DocTags and the tag helpers, each one call into Rust (`rust:desk_form`). get_tags,
get_documents_for_tag and get_tags_list_for_awesomebar are not built."""

import frappe
from frappe import _core
from frappe.model.document import Document


class Tag(Document):
	pass


def check_user_tags(dt):
	"""tag.py:25-32."""
	return _core.tag_check_user_tags(dt)


@frappe.whitelist()
def add_tag(tag: str, dt: str, dn: str, color: str | None = None):
	"""tag.py:35-40."""
	return _core.tag_add_tag(tag, dt, dn, color)


@frappe.whitelist()
def add_tags(tags: str | list[str], dt: str, docs: str | list[str], color: str | None = None):
	"""tag.py:43-50."""
	return _core.tag_add_tags(tags, dt, docs, color)


@frappe.whitelist()
def remove_tag(tag: str, dt: str, dn: str):
	"""tag.py:53-56."""
	return _core.tag_remove_tag(tag, dt, dn)


@frappe.whitelist()
def get_tagged_docs(doctype: str, tag: str):
	"""tag.py:59-63."""
	return _core.tag_get_tagged_docs(doctype, tag)


class DocTags:
	"""tag.py:74-133."""

	def __init__(self, dt):
		self.dt = dt

	def get_tag_fields(self):
		return _core.tag_doctags(self, "get_tag_fields")

	def get_tags(self, dn):
		return _core.tag_doctags(self, "get_tags", dn)

	def add(self, dn, tag):
		return _core.tag_doctags(self, "add", dn, tag)

	def remove(self, dn, tag):
		return _core.tag_doctags(self, "remove", dn, tag)

	def remove_all(self, dn):
		return _core.tag_doctags(self, "remove_all", dn)

	def update(self, dn, tl):
		return _core.tag_doctags(self, "update", dn, tl)

	def setup(self):
		return _core.tag_doctags(self, "setup")


def delete_tags_for_document(doc):
	"""tag.py:136-144."""
	return _core.tag_delete_tags_for_document(doc)


def update_tags(doc, tags):
	"""tag.py:147-175."""
	return _core.tag_update_tags(doc, tags)


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise NotImplementedError(f"frappe.desk.doctype.tag.tag.{name} is not implemented in RFrappe yet")
