"""`frappe.get_meta`: a read view of the metadata Rust loads and keeps (ARC-01).

Stock's `Meta` is a `Document` of DocType (frappe:frappe/model/meta.py); this one exposes the
DocType row as attributes and the parts of stock's API the lifecycle reaches. Rust owns the
lookup and the cache; nothing here reads the database.
"""

from functools import cached_property

import frappe
from frappe import _core

TABLE_FIELDTYPES = ("Table", "Table MultiSelect")
DEFAULT_FIELD_LABELS = {
	"name": "ID",
	"creation": "Created On",
	"docstatus": "Document Status",
	"idx": "Index",
	"modified": "Last Updated On",
	"modified_by": "Last Updated By",
	"owner": "Created By",
	"_user_tags": "Tags",
	"_liked_by": "Liked By",
	"_assign": "Assigned To",
}


class Meta:
	def __init__(self, doctype):
		data = _core.get_meta(doctype)
		self.__dict__.update(data["row"])
		self.doctype = "DocType"
		self.name = doctype
		self.fields = [frappe._dict(f) for f in data["fields"]]
		self.permissions = [frappe._dict(p) for p in data["permissions"]]
		self._valid_columns = list(data["valid_columns"])

	def __getattr__(self, name):
		raise AttributeError(f"Meta of {self.__dict__.get('name')!r} has no attribute {name!r}")

	def get(self, key, filters=None, limit=None, default=None):
		if filters is None:
			return self.__dict__.get(key, default)
		from frappe.model.document import _filter

		return _filter(self.__dict__.get(key, []), filters, limit=limit)

	@cached_property
	def _fields(self):
		return {f.fieldname: f for f in self.fields}

	def get_field(self, fieldname):
		return self._fields.get(fieldname)

	def has_field(self, fieldname):
		return fieldname in self._fields

	def get_label(self, fieldname):
		"""frappe:frappe/model/meta.py:301-309."""
		if df := self.get_field(fieldname):
			return df.get("label")
		return DEFAULT_FIELD_LABELS.get(fieldname, "No Label")

	def get_table_fields(self, include_computed=False):
		return [f for f in self.fields if f.fieldtype in TABLE_FIELDTYPES and (include_computed or not f.is_virtual)]

	@cached_property
	def _table_doctypes(self):
		return {f.fieldname: f.options for f in self.get_table_fields(include_computed=True)}

	@cached_property
	def _non_computed_table_doctypes(self):
		return {f.fieldname: f.options for f in self.get_table_fields()}

	def get_valid_columns(self):
		return list(self._valid_columns)

	def get_title_field(self):
		return self.__dict__.get("title_field") or "name"

	def get_link_fields(self):
		"""frappe:frappe/model/meta.py:183-184."""
		return [f for f in self.fields if f.fieldtype == "Link" and f.options != "[Select]"]

	def get_permissions(self, parenttype=None):
		"""frappe:frappe/model/meta.py:755-762."""
		if self.__dict__.get("istable") and parenttype:
			return frappe.get_meta(parenttype).permissions
		return self.permissions

	def get_permlevel_access(self, permission_type="read", parenttype=None, *, user=None):
		"""frappe:frappe/model/meta.py:746-753."""
		return _core.meta_get_permlevel_access(self.name, permission_type, parenttype, user)

	def get_permitted_fieldnames(
		self, parenttype=None, *, user=None, permission_type="read", with_virtual_fields=True
	):
		"""frappe:frappe/model/meta.py:688-730."""
		return _core.meta_get_permitted_fieldnames(
			self.name, parenttype, user, permission_type, with_virtual_fields
		)

	def get_masked_fields(self, parenttype=None):
		"""frappe:frappe/model/meta.py:195-214, computed per call (decision 0005: stock caches
		DocField Documents, which are never shared)."""
		return _core.meta_get_masked_fields(self.name, parenttype)

	def is_submittable_doctype(self):
		return bool(self.__dict__.get("is_submittable"))


def get_meta(doctype, cached=True):
	"""frappe:frappe/model/meta.py:68-89. The metadata is kept by Rust per process (decision 0005:
	stock's pickled `doctype_meta::` entries are not shared); `cached=False` reads it again."""
	if not isinstance(doctype, str):
		raise NotImplementedError("get_meta of a DocType document is not implemented in RFrappe yet")
	if not cached:
		_core.model_meta_forget(doctype)
	return Meta(doctype)


def get_field_precision(df, doc=None, currency=None):
	"""frappe:frappe/model/meta.py:940-954."""
	return _core.model_get_field_precision(df, doc, currency)
