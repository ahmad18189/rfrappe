"""`frappe.get_meta`: a read view of the metadata Rust loads and keeps (ARC-01).

Stock's `Meta` is a `Document` of DocType (frappe:frappe/model/meta.py); this one exposes the
DocType row as attributes and the parts of stock's API the lifecycle reaches. Rust owns the
lookup and the cache; nothing here reads the database.
"""

from functools import cached_property

import frappe
from frappe import _core
from frappe.model.docstatus import DocStatus
from frappe.modules import load_doctype_module  # noqa: F401

TABLE_FIELDTYPES = ("Table", "Table MultiSelect")
# frappe:frappe/model/document.py:81-89: the tables of a DocType, in stock's order
TABLES = ("fields", "permissions", "actions", "links", "states")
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


class MetaRow(frappe._dict):
	"""A row of one of Meta's tables: a DocField, DocPerm, DocType Link, Action or State. Stock's rows are
	documents, RFrappe's are dicts. The class tells the guards of a script, an expression and a template
	which dicts these are, so that they refuse there what a document does not have
	(`safe_is_dict_only` in crates/frappe-py/src/safe_exec.rs)."""

	__slots__ = ()

	def get(self, key, filters=None, limit=None, default=None):
		"""frappe:frappe/model/document.py:2428-2444; a row has no rows of its own."""
		return _get(super().get, (), key, filters, limit, default)

	def update(self, d):
		"""frappe:frappe/model/document.py:2381-2408."""
		from frappe.model.document import RESERVED_KEYWORDS

		return super().update({key: value for key, value in d.items() if key not in RESERVED_KEYWORDS})


def _get(read, rows, key, filters, limit, default):
	"""`Document.get` of stock (frappe:frappe/model/document.py:2428-2444) for Meta and its rows: `read` looks a key up,
	`rows` are the rows of every table."""
	if isinstance(key, dict):
		filters = key
	elif filters and isinstance(filters, dict):
		rows = read(key, [])
	else:
		value = read(key, filters or default)
		if limit and isinstance(value, list | tuple) and len(value) > limit:
			value = value[:limit]
		return value
	from frappe.model.document import _filter

	return _filter(rows, filters, limit=limit)


class Meta:
	special_doctypes = frozenset(
		("DocField", "DocPerm", "DocType", "Module Def", "DocType Action", "DocType Link", "DocType State")
	)

	def __init__(self, doctype, cached=False):
		data = _core.get_meta(doctype, cached)
		self.__dict__.update(data["attributes"])
		self._data_columns = data["valid_columns"]
		self._table_order = data["table_order"]

	def __getattr__(self, name):
		raise AttributeError(f"Meta of {self.__dict__.get('name')!r} has no attribute {name!r}")

	@property
	def docstatus(self):
		"""frappe:frappe/model/document.py:2744-2752, which Meta inherits in stock."""
		return DocStatus(self.__dict__.get("docstatus") or 0)

	def __str__(self):
		"""frappe:frappe/model/document.py:2335-2344, which Meta inherits in stock."""
		return f"{self.doctype} ({self.name or 'unsaved'})"

	def __repr__(self):
		return f"<{self.__class__.__name__}: doctype={self.doctype} {self.name or 'unsaved'}>"

	def get(self, key, filters=None, limit=None, default=None):
		"""frappe:frappe/model/document.py:2428-2444, which Meta inherits in stock."""
		rows = ()
		if isinstance(key, dict):
			rows = [row for table in TABLES for row in self.__dict__.get(table) or ()]
		return _get(self.__dict__.get, rows, key, filters, limit, default)

	@cached_property
	def _fields(self):
		return {f.fieldname: f for f in self.fields}

	def get_field(self, fieldname):
		return self._fields.get(fieldname)

	def has_field(self, fieldname):
		return fieldname in self._fields

	def set(self, key, value, as_value=False):
		"""frappe:frappe/model/document.py:2449-2462, for a name that is no table's."""
		self.__dict__[key] = value

	def as_dict(self, no_nulls=False):
		"""frappe:frappe/model/meta.py:180-181 (BOT-03 batch 5c)."""
		return _core.meta_as_dict(self, no_nulls)

	def get_label(self, fieldname):
		"""frappe:frappe/model/meta.py:301-309."""
		if df := self.get_field(fieldname):
			return df.get("label")
		if fieldname in DEFAULT_FIELD_LABELS:
			return frappe._(DEFAULT_FIELD_LABELS[fieldname])  # stock's are lazily translated
		return "No Label"

	def get_table_fields(self, include_computed=False):
		"""frappe:frappe/model/meta.py:244-245, 519-530: in the order before `sort_fields`."""
		found = [f for f in self.fields if f.fieldtype in TABLE_FIELDTYPES and (include_computed or not f.is_virtual)]
		order = {name: i for i, name in enumerate(self._table_order)}
		return sorted(found, key=lambda f: order.get(f.fieldname, len(order)))

	@cached_property
	def _table_doctypes(self):
		return {f.fieldname: f.options for f in self.get_table_fields(include_computed=True)}

	@cached_property
	def _non_computed_table_doctypes(self):
		return {f.fieldname: f.options for f in self.get_table_fields()}

	def get_valid_columns(self):
		"""frappe:frappe/model/meta.py:255-256."""
		return self._valid_columns

	@cached_property
	def _valid_columns(self):
		"""frappe:frappe/model/meta.py:258-273: the table's own columns for the special DocTypes."""
		if self.name in self.special_doctypes and frappe.db.table_exists(self.name):
			# `_comments` is a cache column, never a readable field
			return [c for c in frappe.db.get_table_columns(self.name) if c != "_comments"]
		return self._data_columns

	def get_search_fields(self):
		"""frappe:frappe/model/meta.py:330-336."""
		search_fields = self.__dict__.get("search_fields") or "name"
		search_fields = [d.strip() for d in search_fields.split(",")]
		if "name" not in search_fields:
			search_fields.append("name")

		return search_fields

	def get_high_permlevel_fields(self):
		"""frappe:frappe/model/meta.py:680-686."""
		return self.high_permlevel_fields

	@cached_property
	def high_permlevel_fields(self):
		return [df for df in self.fields if (df.permlevel or 0) > 0]

	def get_title_field(self):
		"""frappe:frappe/model/meta.py:375-384: `title_field`, else a `title` field, else name."""
		title_field = self.__dict__.get("title_field")
		if not title_field and self.has_field("title"):
			title_field = "title"
		return title_field or "name"

	def get_link_fields(self):
		"""frappe:frappe/model/meta.py:183-184."""
		return [f for f in self.fields if f.fieldtype == "Link" and f.options != "[Select]"]

	def get_dynamic_link_fields(self):
		"""frappe:frappe/model/meta.py:192-193."""
		return [f for f in self.fields if f.fieldtype == "Dynamic Link"]

	def get_image_fields(self):
		"""frappe:frappe/model/meta.py:223-224."""
		return [f for f in self.fields if f.fieldtype == "Attach Image"]

	def get_dashboard_data(self):
		"""frappe:frappe/model/meta.py:765-787 (BOT-03 batch 5c)."""
		return _core.meta_get_dashboard_data(self)

	def add_doctype_links(self, data):
		"""frappe:frappe/model/meta.py:789-844 (BOT-03 batch 5c)."""
		_core.meta_add_doctype_links(self, data)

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

	def get_options(self, fieldname):
		"""frappe:frappe/model/meta.py:318-319."""
		return self.get_field(fieldname).options

	def get_fields_to_fetch(self, link_fieldname=None):
		"""frappe:frappe/model/meta.py:338-349."""
		if link_fieldname:
			return list(self._fields_to_fetch_by_link.get(link_fieldname, ()))
		link_fields = {df.fieldname for df in self.get_link_fields()}
		return [df for df in self.fields if _get_fetch_from_link_fieldname(df) in link_fields]

	@cached_property
	def _fields_to_fetch_by_link(self):
		"""frappe:frappe/model/meta.py:351-358."""
		out = {}
		for df in self.fields:
			if link_fieldname := _get_fetch_from_link_fieldname(df):
				out.setdefault(link_fieldname, []).append(df)
		return out

	def get_workflow(self):
		"""frappe:frappe/model/meta.py:396-397."""
		from frappe.model.workflow import get_workflow_name

		return get_workflow_name(self.name)


# frappe:frappe/model/meta.py:1066: what `as_dict` leaves out, with the two lists Rust gives.
CACHE_PROPERTIES = frozenset(
	(*(prop for prop, value in vars(Meta).items() if isinstance(value, cached_property)), "_data_columns", "_table_order")
)


def get_parent_dt(dt):
	"""frappe:frappe/model/meta.py:870-881 (BOT-03 batch 5c)."""
	return _core.meta_get_parent_dt(dt)


def _get_fetch_from_link_fieldname(df):
	"""frappe:frappe/model/meta.py:1069-1074."""
	from frappe.model import no_value_fields

	fetch_from = getattr(df, "fetch_from", None)
	if df.fieldtype in no_value_fields or not fetch_from or "." not in fetch_from:
		return None
	return fetch_from.split(".", 1)[0]


def get_meta(doctype, cached=True):
	"""frappe:frappe/model/meta.py:68-89. The metadata is kept by Rust per process (decision 0005:
	stock's pickled `doctype_meta::` entries are not shared) under a token every worker compares
	(decision 0007); `cached=False` reads the rows again, for all of them."""
	if not isinstance(doctype, str):
		return Meta(_core.meta_doctype_of(doctype), cached=False)
	return Meta(doctype, cached)


def get_default_df(fieldname):
	"""frappe:frappe/model/meta.py:970-981."""
	return _core.model_get_default_df(fieldname)


def get_field_precision(df, doc=None, currency=None):
	"""frappe:frappe/model/meta.py:940-954."""
	return _core.model_get_field_precision(df, doc, currency)
