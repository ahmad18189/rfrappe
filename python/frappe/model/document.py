"""`frappe.model.document` over the Rust lifecycle (decision 0002, M5).

`Document` stays a plain Python class: fields live in `__dict__`, `BaseDocument` is `Document`,
and a controller overrides any method by name. The data accessors below (`get`, `set`, `append`,
`update`, ...) are stock's (frappe:frappe/model/document.py, cited per method). Every lifecycle
step stock calls through `self` keeps its name here, with a body that hands the work to the Rust
kernel; Rust owns the order of the steps (`_core.run_action`).
"""

import functools
import inspect
import weakref
from functools import cached_property
from types import MappingProxyType

import frappe
from frappe import _core
from frappe.database.utils import commit_after_response  # noqa: F401 (called by name from Rust)
from frappe.model.docstatus import DocStatus
from frappe.utils.data import get_absolute_url

TABLE_DOCTYPES_FOR_CHILD_TABLES = MappingProxyType({})
DOCUMENT_LOCK_EXPIRY = 3 * 60 * 60  # document.py:263-264
DOCUMENT_LOCK_SOFT_EXPIRY = 30 * 60
DOCTYPES_FOR_DOCTYPE = {"DocType", "DocField", "DocPerm", "DocType Action", "DocType Link", "DocType State"}
_POSITIONAL_PARAM_KINDS = frozenset((inspect.Parameter.POSITIONAL_ONLY, inspect.Parameter.POSITIONAL_OR_KEYWORD))


@functools.cache
def _accepts_method_argument(f) -> bool:
	"""Whether a doc event handler expects the `method` argument (document.py:271-282)."""
	signature = inspect.signature(f)
	kinds = [p.kind for p in signature.parameters.values()]
	if any(kind == inspect.Parameter.VAR_POSITIONAL for kind in kinds):
		return True
	return sum(1 for kind in kinds if kind in _POSITIONAL_PARAM_KINDS) > 1


def execute_action(__doctype, __name, __action, **kwargs):
	"""document.py:3753-3769, called by the background worker."""
	return _core.doc_execute_action(__doctype, __name, __action, kwargs)


@frappe.whitelist(methods=["POST"])
def unlock_document(doctype: str, name: str):
	"""document.py:3836-3841."""
	return _core.doc_unlock_document(doctype, name)


def _reduce_extended_instance(doc):
	"""document.py:97-103: such a class has no importable name, so a pickle holds its bases."""
	return (_reconstruct_extended_instance, (type(doc).__bases__,), doc.__getstate__())


def _reconstruct_extended_instance(bases):
	"""document.py:106-109."""
	extended_class = _create_extended_class(bases)
	return extended_class.__new__(extended_class)


def _get_extended_class(base_class, extensions):
	"""document.py:208-238: the classes of the `extend_doctype_class` hook before the controller, the last
	app's first."""
	if not extensions:
		return base_class
	classes = []
	for path in reversed(extensions):
		try:
			classes.append(frappe.get_attr(path))
		except Exception as e:
			raise ImportError(f"Error retrieving extension class from path:\n{path}") from e
	return _create_extended_class((*classes, base_class))


@functools.cache
def _create_extended_class(bases):
	"""document.py:241-259: one class for one list of bases, in every unpickling too."""
	base_class = bases[-1]
	return type(
		f"Extended{base_class.__name__}",
		bases,
		{"__reduce__": _reduce_extended_instance, "__module__": base_class.__module__},
	)


def _update_computed_ct_props(class_, doctype):
	"""document.py:172-182: the child tables that a class computes (`is_virtual`), once for a class."""
	if doctype in DOCTYPES_FOR_DOCTYPE or getattr(class_, "_computed_ct_props_updated", False):
		return class_
	for df in frappe.get_meta(doctype).get_table_fields(include_computed=True):
		if df.is_virtual:
			_update_computed_ct_prop(class_, df)
	class_._computed_ct_props_updated = True
	return class_


def _update_computed_ct_prop(class_, df):
	"""document.py:185-205: a computed table gives documents, whatever the class's property gives."""
	fieldname = df.fieldname
	original_prop = getattr(class_, fieldname, None)

	def computed_ct_prop(self):
		if original_prop and isinstance(original_prop, property | cached_property):
			value = original_prop.__get__(self, type(self))
		elif options := getattr(df, "options", None):
			value = self._evaluate_virtual_field_options(options)
		else:
			value = []
		self.set(fieldname, value)
		return self.__dict__[fieldname]

	setattr(class_, fieldname, property(computed_ct_prop))


def get_controller(doctype):
	"""The class of a DocType's documents (document.py:112-170), cached per site. Rust resolves the module
	path from the DocType's module (modules.txt) and the classes of the apps' hooks."""
	site_controllers = frappe.controllers.setdefault(frappe.local.site, {})
	if doctype not in site_controllers:
		spec = _core.controller_spec(doctype, frappe.local.module_app or {})
		if spec is None:
			class_ = Document
		else:
			module_path, classname, exists, override, extensions = spec
			custom_path = None
			try:
				module = frappe.get_module(module_path)
			except ImportError as e:
				# A Frappe DocType whose controller RFrappe has not rebuilt yet: fail as "not
				# built", not as a missing module. An app's missing module, and a DocType that
				# does not exist, are stock's ImportError (modules/utils.py:306-325).
				if exists and module_path.startswith("frappe.") and (e.name or "").startswith("frappe."):
					raise NotImplementedError(
						f"RFrappe: the controller of {doctype} ({module_path}) is not built yet"
					) from e
				raise ImportError(
					f"Module import failed for {doctype}, the DocType you're trying to open might be deleted."
					f"\nError: {e}"
				) from e
			class_ = getattr(module, classname, None)
			if override:
				custom_path, custom_name = override.rsplit(".", 1)
				custom_class = getattr(frappe.get_module(custom_path), custom_name, None)
				if not issubclass(custom_class, class_):
					original = frappe.bold(f"{class_.__module__}.{class_.__name__}")
					frappe.throw(
						f"{doctype}: {frappe.bold(override)} must be a subclass of {original}",
						title=frappe._("Invalid Override"),
					)
				class_ = custom_class
			if class_ is None:
				raise ImportError(
					doctype
					if custom_path is None
					else f"{doctype}: {classname} does not exist in module {custom_path}"
				)
			if not issubclass(class_, Document):
				raise ImportError(f"{doctype}: {classname} is not a subclass of Document")
			class_ = _update_computed_ct_props(_get_extended_class(class_, extensions), doctype)
		site_controllers[doctype] = class_
	return site_controllers[doctype]


def get_lazy_controller(doctype, *, site=None, meta=None, controller=None):
	"""The lazy-loading class of a DocType (document.py:3845-3868): `Lazy<Controller>`, with a
	`LazyChildTable` descriptor per table field, cached per site."""
	import warnings

	lazy_controllers = frappe.lazy_controllers.setdefault(site or frappe.local.site, {})
	if doctype not in lazy_controllers:
		if meta is None:
			meta = frappe.get_meta(doctype)
		original_controller = controller or get_controller(doctype)
		if meta.is_virtual:
			lazy_controllers[doctype] = original_controller
			warnings.warn(f"Virtual doctypes don't support lazy loading: {doctype}", stacklevel=3)
			return original_controller
		lazy_controller = type(f"Lazy{original_controller.__name__}", (LazyDocument, original_controller), {})
		for df in meta.get_table_fields():
			setattr(lazy_controller, df.fieldname, LazyChildTable(df.fieldname, df.options))
		lazy_controllers[doctype] = lazy_controller
	return lazy_controllers[doctype]


def _reconstruct_lazy_doc(site, doctype, meta, original_controller):
	"""document.py:3871-3878."""
	controller = get_lazy_controller(doctype, site=site, meta=meta, controller=original_controller)
	return controller.__new__(controller)


def get_lazy_doc(doctype, name, *, for_update=None, check_permission=None):
	"""`frappe.get_lazy_doc` (document.py:380-390): child tables are read when first used."""
	if doctype == "DocType":
		import warnings

		warnings.warn("DocType doesn't support lazy loading", stacklevel=1)
		return get_doc(doctype, name, check_permission=check_permission)
	if controller := get_lazy_controller(doctype):
		doc = controller(doctype, name, for_update=for_update)
		return _permission_check(doc, check_permission)
	raise _core.model_lazy_controller_missing(doctype)


def get_doc(*args, **kwargs):
	"""`frappe.get_doc` (document.py:322-377)."""
	if args and isinstance(args[0], Document):
		return args[0]
	if args and isinstance(args[0], str):
		if len(args) > 2:
			raise TypeError(f"get_doc_str() takes from 1 to 2 positional arguments but {len(args)} were given")
		doctype = args[0]
		name = args[1] if len(args) > 1 else None
		controller = get_controller(doctype)
		doc = controller(doctype, name, **{k: v for k, v in kwargs.items() if k == "for_update"})
		return _permission_check(doc, kwargs.get("check_permission"))
	if args and isinstance(args[0], MappingProxyType):
		args = (dict(args[0]), *args[1:])
	if args and isinstance(args[0], dict):
		if len(args) > 1:
			raise TypeError(f"get_doc_from_dict() takes 1 positional argument but {len(args)} were given")
		data = args[0]
	elif not args and kwargs:
		data = kwargs
		kwargs = {}
	else:
		raise ValueError("First non keyword argument must be a string or dict")
	if "doctype" not in data:
		raise ValueError('"doctype" is a required key')
	doc = get_controller(data["doctype"])(**data)
	return _permission_check(doc, kwargs.get("check_permission"))


def _permission_check(doc, check_permission=None):
	if check_permission:
		doc.check_permission(check_permission if isinstance(check_permission, str) else "read")
	return doc


def new_doc(doctype, *, parent_doc=None, parentfield=None, as_dict=False, **kwargs):
	"""`frappe.new_doc` (document.py:3996-4017); the defaults are Rust's (create_new.py)."""
	new = _core.new_doc_template(doctype, parent_doc, parentfield)
	if not as_dict:
		new = frappe.get_doc(new)
	return new.update(kwargs)


def _kernel(name):
	def method(self, *args, **kwargs):
		return _core.kernel(name, self, *args, **kwargs)

	method.__name__ = name
	method.__qualname__ = f"Document.{name}"
	return method


class _DocumentBase:
	"""document.py:410-419: what `super(Document, self).__init__(d)` of an older controller calls."""

	def __init__(self, d):
		from frappe.deprecation_dumpster import deprecation_warning

		deprecation_warning(
			"2026-10-19",
			"v17",
			"`super(Document, self).__init__(d)` is deprecated, use `self.init_from_dict(d)` instead.",
		)
		self.init_from_dict(d)


class Document(_DocumentBase):
	"""All controllers inherit from `Document`."""

	def __init__(self, *args, **kwargs):
		"""document.py:434-467."""
		self.doctype = None
		self.name = None
		self.flags = frappe._dict()
		if args:
			first_arg = args[0]
			if isinstance(first_arg, str):
				self.doctype = first_arg
				self.name = first_arg if len(args) == 1 else args[1]
				self.flags.for_update = kwargs.get("for_update", False)
				self.load_from_db()
				return
			if isinstance(first_arg, dict):
				kwargs = first_arg
		if kwargs:
			self.init_from_dict(kwargs)
			self.init_child_tables()
			self.init_valid_columns()
			return
		raise ValueError("Illegal arguments")

	def init_from_dict(self, d):
		"""document.py:469-479."""
		if d.get("doctype"):
			self.doctype = d["doctype"]
		self.update(d)
		self.dont_update_if_missing = []
		if hasattr(self, "__setup__"):
			self.__setup__()

	# -- lifecycle: Rust owns the order (decision 0002) --------------------------------------

	def insert(
		self,
		ignore_permissions=None,
		ignore_links=None,
		ignore_if_duplicate=False,
		ignore_mandatory=None,
		set_name=None,
		set_child_names=True,
	):
		return _core.run_action(
			"insert",
			self,
			{
				"ignore_permissions": ignore_permissions,
				"ignore_links": ignore_links,
				"ignore_if_duplicate": ignore_if_duplicate,
				"ignore_mandatory": ignore_mandatory,
				"set_name": set_name,
				"set_child_names": set_child_names,
			},
		)

	def save(self, *args, **kwargs):
		return self._save(*args, **kwargs)

	def _save(self, ignore_permissions=None, ignore_version=None):
		return _core.run_action(
			"save", self, {"ignore_permissions": ignore_permissions, "ignore_version": ignore_version}
		)

	@frappe.whitelist()
	def submit(self):
		return self._submit()

	@frappe.whitelist()
	def cancel(self):
		return self._cancel()

	@frappe.whitelist()
	def discard(self):
		"""document.py:1682-1700."""
		_core.doc_discard(self)

	def is_whitelisted(self, method_name):
		"""document.py:1996-2001."""
		_core.doc_is_whitelisted(self, method_name)

	def delete(self, ignore_permissions=False, force=False, *, delete_permanently=False):
		return frappe.delete_doc(
			self.doctype,
			self.name,
			ignore_permissions=ignore_permissions,
			flags=self.flags,
			force=force,
			delete_permanently=delete_permanently,
		)

	def run_method(self, method, *args, **kwargs):
		return _core.run_method(self, method, args, kwargs)

	def run_trigger(self, method, *args, **kwargs):
		return self.run_method(method, *args, **kwargs)

	def reload(self):
		return self.load_from_db()

	def get_url(self):
		"""Return Desk URL for this document (document.py:2069-2071)."""
		return get_absolute_url(self.doctype, self.name)

	@frappe.whitelist()
	def add_comment(
		self,
		comment_type: str = "Comment",
		text: str | None = None,
		comment_email: str | None = None,
		comment_by: str | None = None,
	):
		"""document.py:2074-2095."""
		return _core.doc_add_comment(self, comment_type, text, comment_email, comment_by)

	def _rename(self, name, merge=False, force=False, validate_rename=True):
		"""document.py:1663-1670."""
		return _core.rename_doc_rename_inner(self, name, merge, force, validate_rename)

	@frappe.whitelist()
	def rename(self, name: str | int, merge: bool = False, force: bool = False, validate_rename: bool = True):
		"""document.py:1703-1707."""
		return _core.rename_doc_rename(self, name, merge, force, validate_rename)

	def _onload_dict(self):
		"""The `__onload` property (document.py:2187-2194)."""
		onload = self.get("__onload")
		if onload is None:
			onload = frappe._dict()
			self.set("__onload", onload)
		return onload

	def set_onload(self, key, value):
		"""document.py:2196-2197."""
		self._onload_dict()[key] = value

	def get_onload(self, key=None):
		"""document.py:2199-2200."""
		return self._onload_dict()[key] if key else self._onload_dict()

	def get_parentfield_of_doctype(self, doctype):
		"""document.py:2820-2828."""
		return next(
			(fieldname for fieldname, child_doctype in self._table_fieldnames.items() if child_doctype == doctype),
			None,
		)

	def get_db_value(self, key):
		"""document.py:2425-2426."""
		return frappe.db.get_value(self.doctype, self.name, key)

	def db_set(self, fieldname, value=None, update_modified=True, notify=False, commit=False):
		"""document.py:1846-1905 (`rust:doc_db_set`)."""
		_core.document_db_set(self, fieldname, value, update_modified, notify, commit)

	def get_doc_before_save(self):
		return getattr(self, "_doc_before_save", None)

	def has_value_changed(self, fieldname):
		"""document.py:941-960."""
		return _core.doc_has_value_changed(self, fieldname)

	def get_value_before_save(self, fieldname):
		"""document.py:962-972."""
		return _core.doc_get_value_before_save(self, fieldname)

	def get_label_from_fieldname(self, fieldname):
		"""document.py:3027-3039."""
		return _core.doc_get_label(self, fieldname)

	def get_password(self, fieldname="password", raise_exception=True):
		"""document.py:3508-3514."""
		return _core.doc_get_password(self, fieldname, raise_exception)

	def is_dummy_password(self, pwd):
		"""document.py:3516-3517."""
		return _core.doc_is_dummy_password(pwd)

	def get_formatted(
		self, fieldname, doc=None, currency=None, absolute_value=False, translated=False, format=None
	):
		"""document.py:3548-3579."""
		return _core.doc_get_formatted(self, fieldname, doc, currency, absolute_value, translated, format)

	def is_print_hide(self, fieldname, df=None, for_print=True):
		"""document.py:3581-3608."""
		return _core.doc_is_print_hide(self, fieldname, df)

	def in_format_data(self, fieldname):
		"""document.py:3610-3619."""
		return _core.doc_in_format_data(self, fieldname)

	def get_latest(self):
		if not getattr(self, "_doc_before_save", None):
			self.load_doc_before_save()
		return self._doc_before_save

	def get_title(self):
		return self.get(self.meta.get_title_field()) or ""

	def add_seen(self, user=None):
		"""document.py:2097-2112."""
		_core.doc_add_seen(self, user)

	def add_viewed(self, user=None, force=False, unique_views=False):
		"""document.py:2114-2140."""
		return _core.doc_add_viewed(self, user, force, unique_views)

	def log_error(self, title=None, message=None, *, defer_insert=False):
		"""document.py:2142-2150."""
		return frappe.log_error(
			message=message,
			title=title,
			reference_doctype=self.doctype,
			reference_name=self.name,
			defer_insert=defer_insert,
		)

	def deferred_insert(self) -> None:
		"""document.py:2318-2333."""
		_core.doc_deferred_insert(self)

	def get_signature(self):
		import hashlib

		return hashlib.sha224(f"{self.doctype}:{self.name}".encode()).hexdigest()

	def queue_action(self, action, **kwargs):
		"""document.py:2202-2229."""
		return _core.doc_queue_action(self, action, kwargs)

	def lock(self, timeout=None):
		"""document.py:2231-2251."""
		_core.doc_lock(self, timeout)

	def unlock(self):
		"""document.py:2253-2257."""
		_core.doc_unlock(self)

	@property
	def is_locked(self):
		"""document.py:480-489."""
		return _core.doc_is_locked(self)

	def get_value(self, fieldname):
		df = self.meta.get_field(fieldname)
		val = self.get(fieldname)
		return self.cast(val, df)

	def cast(self, value, df):
		from frappe.utils import cast_fieldtype

		return cast_fieldtype(df.fieldtype, value, show_warning=False)

	def as_json(self):
		return frappe.as_json(self.as_dict())

	# -- data accessors (stock's) --------------------------------------------------------------

	@cached_property
	def meta(self):
		return frappe.get_meta(self.doctype)

	@cached_property
	def permitted_fieldnames(self):
		"""document.py:2353-2355: the session user's, at the first use."""
		from frappe.model import get_permitted_fields

		return set(get_permitted_fields(doctype=self.doctype, parenttype=getattr(self, "parenttype", None)))

	@cached_property
	def _weakref(self):
		return weakref.ref(self)

	def _evaluate_virtual_field_options(self, options):
		"""document.py:2602-2609."""
		from frappe.utils.safe_exec import expression_safe_globals

		return frappe.safe_eval(code=options, eval_globals=expression_safe_globals(), eval_locals={"doc": self})

	@cached_property
	def _table_fieldnames(self):
		return self.meta._table_doctypes

	@cached_property
	def _non_computed_table_fieldnames(self):
		return self.meta._non_computed_table_doctypes

	def __getstate__(self):
		"""document.py:2361-2372: a document given to a job, or cached, travels without its `meta`."""
		state = self.__dict__.copy()
		self.remove_unpicklable_values(state)
		return state

	def remove_unpicklable_values(self, state):
		"""document.py:2374-2379."""
		for key in UNPICKLABLE_KEYS:
			if key in state:
				del state[key]

	def update(self, d):
		"""document.py:2381-2408."""
		self.__dict__.update(key_val for key_val in d.items() if key_val[0] not in RESERVED_KEYWORDS)
		if not self._table_fieldnames or self.flags.get("ignore_children", False):
			return self
		__dict = self.__dict__
		for key in self._table_fieldnames:
			if key not in __dict:
				continue
			value = __dict[key]
			__dict[key] = []
			if value:
				self.extend(key, value)
		return self

	def update_if_missing(self, d):
		"""document.py:2410-2423."""
		if isinstance(d, Document):
			d = d.get_valid_dict()
		for key, value in d.items():
			if value is not None and self.get(key) is None and key not in self.dont_update_if_missing:
				self.set(key, value)

	def get(self, key, filters=None, limit=None, default=None):
		"""document.py:2428-2444."""
		if isinstance(key, dict):
			return _filter(self.get_all_children(), key, limit=limit)
		if filters:
			if isinstance(filters, dict):
				return _filter(self.__dict__.get(key, []), filters, limit=limit)
			default = filters
		value = self.__dict__.get(key, default)
		if limit and isinstance(value, list | tuple) and len(value) > limit:
			value = value[:limit]
		return value

	def getone(self, key, filters=None):
		return self.get(key, filters=filters, limit=1)[0]

	def set(self, key, value, as_value=False):
		"""document.py:2449-2462."""
		if key in RESERVED_KEYWORDS:
			return
		if not as_value and key in self._table_fieldnames:
			self.__dict__[key] = []
			if value:
				self.extend(key, value)
			return
		self.__dict__[key] = value

	def delete_key(self, key):
		if key in self.__dict__:
			del self.__dict__[key]

	def append(self, key, value=None, position=-1):
		"""document.py:2468-2503."""
		if value is None:
			value = {}
		if (table := self.__dict__.get(key)) is None:
			self.__dict__[key] = table = []
		d = self._init_child(value, key)
		if position == -1:
			table.append(d)
			if not getattr(d, "idx", False):
				d.idx = len(table)
		else:
			table.insert(position, d)
			for i, _d in enumerate(table, 1):
				_d.idx = i
		d._parent_doc = self._weakref
		return d

	@property
	def parent_doc(self):
		parent_doc_ref = getattr(self, "_parent_doc", None)
		if isinstance(parent_doc_ref, weakref.ReferenceType):
			return parent_doc_ref()
		elif isinstance(parent_doc_ref, Document):
			return parent_doc_ref

	@parent_doc.setter
	def parent_doc(self, value):
		self._parent_doc = value

	def extend(self, key, value):
		try:
			value = iter(value)
		except TypeError:
			raise ValueError
		for v in value:
			self.append(key, v)

	def remove(self, doc):
		if doc.get("parentfield"):
			self.get(doc.parentfield).remove(doc)
			for i, _d in enumerate(self.get(doc.parentfield)):
				_d.idx = i + 1

	def _init_child(self, value, key):
		"""document.py:2541-2569."""
		if isinstance(value, Document):
			child = value
		else:
			doctype = self._table_fieldnames.get(key)
			if not doctype:
				raise AttributeError(key)
			value["doctype"] = doctype
			controller = get_controller(doctype)
			child = controller.__new__(controller)
			child._table_fieldnames = TABLE_DOCTYPES_FOR_CHILD_TABLES
			child._non_computed_table_fieldnames = TABLE_DOCTYPES_FOR_CHILD_TABLES
			child.__init__(value)
		__dict = child.__dict__
		__dict["parent"] = self.name
		__dict["parenttype"] = self.doctype
		__dict["parentfield"] = key
		if __dict.get("docstatus") is None:
			__dict["docstatus"] = DocStatus.DRAFT
		if not __dict.get("name"):
			__dict["__islocal"] = 1
			__dict["__temporary_name"] = frappe.generate_hash(length=10)
		return child

	def get_all_children(self, parenttype=None, *, include_computed=False):
		"""document.py:1552-1568."""
		children = []
		table_fieldnames = self._table_fieldnames if include_computed else self._non_computed_table_fieldnames
		for fieldname, child_doctype in table_fieldnames.items():
			if parenttype and child_doctype != parenttype:
				continue
			if value := self.get(fieldname):
				children.extend(value)
		return children

	def init_child_tables(self):
		if not self._non_computed_table_fieldnames:
			return
		__dict = self.__dict__
		for fieldname in self._non_computed_table_fieldnames:
			if __dict.get(fieldname) is None:
				__dict[fieldname] = []

	def get_table_field_doctype(self, fieldname):
		return self._table_fieldnames.get(fieldname)

	def is_new(self):
		return bool(self.get("__islocal"))

	@property
	def docstatus(self):
		value = self.__dict__.get("docstatus")
		if not isinstance(value, DocStatus):
			value = DocStatus(value or 0)
			self.__dict__["docstatus"] = value
		return value

	@docstatus.setter
	def docstatus(self, value):
		if not isinstance(value, DocStatus):
			value = DocStatus(value or 0)
		self.__dict__["docstatus"] = value

	def __str__(self):
		return f"{self.doctype} ({self.name or 'unsaved'})"

	def __repr__(self):
		doctype = f"doctype={self.doctype}"
		name = self.name or "unsaved"
		docstatus = f" docstatus={self.docstatus}" if self.docstatus else ""
		parent = f" parent={self.parent}" if getattr(self, "parent", None) else ""
		return f"<{self.__class__.__name__}: {doctype} {name}{docstatus}{parent}>"

	def apply_fieldlevel_read_permissions(self):
		"""document.py:1214-1244 (BOT-03 batch 5c)."""
		_core.doc_apply_fieldlevel_read_permissions(self)

	def copy_with_fieldlevel_read_permissions(self):
		"""document.py:1246-1254."""
		return _core.doc_copy_with_fieldlevel_read_permissions(self)

	def _has_fieldlevel_read_restrictions(self) -> bool:
		"""document.py:1256-1268."""
		return _core.doc_has_fieldlevel_read_restrictions(self)

	def mask_fields(self):
		"""document.py:550-575."""
		_core.doc_mask_fields(self)

	def get_permlevel_access(self, permission_type="write"):
		"""document.py:1327-1335."""
		return _core.doc_get_permlevel_access(self, permission_type)

	def has_permlevel_access_to(self, fieldname, df=None, permission_type="read"):
		"""document.py:1337-1341."""
		return _core.doc_has_permlevel_access_to(self, fieldname, df, permission_type)

	def get_permissions(self):
		"""document.py:1343-1350."""
		return _core.doc_get_permissions(self)

	def reset_values_if_no_permlevel_access(self, has_access_to, high_permlevel_fields, mask_fields=None):
		"""document.py:3621-3665."""
		_core.doc_reset_values_if_no_permlevel_access(self, has_access_to, high_permlevel_fields, mask_fields)

	def __json__(self):
		return self.as_dict(no_nulls=True)


# The steps stock takes through `self`, each handed to the Rust kernel of the same name.
for _name in (
	"load_from_db",
	"load_children_from_db",
	"_load_child_table_from_db",
	"update_single",
	"init_valid_columns",
	"get_valid_dict",
	"as_dict",
	"_fix_numeric_types",
	"check_permission",
	"has_permission",
	"_handle_permission_failure",
	"raise_no_permission_to",
	"_set_defaults",
	"set_user_and_timestamp",
	"set_docstatus",
	"load_doc_before_save",
	"check_if_latest",
	"check_docstatus_transition",
	"_check_transition_permission",
	"set_parent_in_children",
	"set_name_in_children",
	"set_new_name",
	"validate_higher_perm_levels",
	"_validate_links",
	"get_invalid_links",
	"run_before_save_methods",
	"set_title_field",
	"reset_seen",
	"_validate",
	"_validate_mandatory",
	"_get_missing_mandatory_fields",
	"_validate_data_fields",
	"_validate_selects",
	"_validate_non_negative",
	"_fix_rating_value",
	"_validate_code_fields",
	"_sync_autoname_field",
	"_extract_images_from_text_editor",
	"_sanitize_content",
	"_save_passwords",
	"validate_workflow",
	"set_workflow_state_on_cancel",
	"_validate_length",
	"validate_set_only_once",
	"validate_update_after_submit",
	"_validate_update_after_submit",
	"db_insert",
	"db_update",
	"update_children",
	"update_child_table",
	"reset_computed_child_tables",
	"run_post_save_methods",
	"clear_cache",
	"notify_update",
	"save_version",
	"run_notifications",
	"check_no_back_links_exist",
	"check_if_locked",
	"_restore_masked_fields_from_db",
	"_submit",
	"_cancel",
):
	setattr(Document, _name, _kernel(_name))
del _name

BaseDocument = Document

LazyChildTable = _core.LazyChildTable


class LazyDocument:
	"""Mixin for the lazy-loading classes (document.py:3881-3930)."""

	def __reduce__(self):
		original_controller = type(self).__bases__[1]
		return (
			_reconstruct_lazy_doc,
			(frappe.local.site, self.doctype, self.meta, original_controller),
			self.__getstate__(),
		)

	def load_children_from_db(self):
		_core.model_lazy_forget_children(self)

	def get(self, key, filters=None, limit=None, default=None):
		if isinstance(key, str) and key in self._table_fieldnames:
			getattr(self, key, None)
		return super().get(key, filters, limit, default)

	def append(self, key, value=None, position=-1):
		if key not in self.__dict__:
			getattr(self, key, None)
		return super().append(key, value, position)

	def db_update_all(self):
		self.db_update()
		for fieldname in self._table_fieldnames:
			if fieldname not in self.__dict__:
				continue
			for doc in self.get(fieldname):
				doc.db_update()

	def init_child_tables(self):
		return


def copy_doc(doc, ignore_no_copy=True):
	"""document.py:3954-3993."""
	return _core.model_copy_doc(doc, ignore_no_copy)


def get_document_cache_key(doctype, name):
	"""document.py:4058-4059."""
	return f"document_cache::{doctype}::{name}"


def can_cache_doc(args):
	"""document.py:4041-4055."""
	if not args:
		return
	doctype = args[0]
	name = doctype if len(args) == 1 or args[1] is None else args[1]
	if isinstance(doctype, str) and isinstance(name, str):
		return get_document_cache_key(doctype, name)


def get_cached_doc(*args, **kwargs):
	"""`frappe.get_cached_doc` (document.py:4020-4035): kept for the request, never shared
	(decision 0005)."""
	return _core.model_get_cached_doc(*args, **kwargs)


def clear_document_cache(doctype, name=None):
	"""document.py:4062-4080."""
	_core.clear_document_cache(doctype, name)


def get_cached_value(doctype, name, fieldname="name", as_dict=False):
	"""document.py:4083-4100."""
	return _core.model_get_cached_value(doctype, name, fieldname, as_dict)


def get_single_value(setting, fieldname, /, *, as_dict=False):
	"""document.py:4103-4109."""
	return _core.model_get_single_value(setting, fieldname, as_dict=as_dict)


def get_last_doc(doctype, filters=None, order_by="creation desc", *, for_update=False):
	"""document.py:4112-4124."""
	return _core.model_get_last_doc(doctype, filters, order_by, for_update=for_update)


def get_single(doctype):
	"""document.py:4127-4129."""
	return _core.model_get_single(doctype)


def bulk_insert(doctype, documents, ignore_duplicates=False, chunk_size=1000, commit_chunks=False):
	"""document.py:3772-3818: no hooks, values as db_insert writes them."""
	return _core.model_bulk_insert(doctype, documents, ignore_duplicates, chunk_size, commit_chunks)

CACHED_PROPERTIES = tuple(prop for prop, value in vars(Document).items() if isinstance(value, cached_property))
UNPICKLABLE_KEYS = frozenset(("_parent_doc", *CACHED_PROPERTIES))

RESERVED_KEYWORDS = frozenset(
	("doctype", "flags", "_parent_doc", "_doc_before_save", "_action", "dont_update_if_missing", *CACHED_PROPERTIES)
)


def _filter(data, filters, limit=None):
	"""document.py:3684-3721, for `=`, `!=`, `in`, `not in` and presence."""
	out, _filters = [], {}
	if not data:
		return out
	for f in filters or {}:
		fval = filters[f]
		if not isinstance(fval, tuple | list):
			if fval is True:
				fval = ("not None", fval)
			elif fval is False:
				fval = ("None", fval)
			elif isinstance(fval, str) and fval.startswith("^"):
				fval = ("^", fval[1:])
			else:
				fval = ("=", fval)
		_filters[f] = fval
	for d in data:
		for f, (op, value) in _filters.items():
			got = getattr(d, f, None)
			ok = {
				"=": lambda: got == value,
				"!=": lambda: got != value,
				"in": lambda: got in value,
				"not in": lambda: got not in value,
				"not None": lambda: got is not None,
				"None": lambda: got is None,
				"^": lambda: str(got or "").startswith(value),
			}.get(op)
			if ok is None:
				raise NotImplementedError(f"child filter operator {op!r} is not built in RFrappe yet")
			if not ok():
				break
		else:
			out.append(d)
			if limit and len(out) >= limit:
				break
	return out


# Methods of stock's Document that RFrappe has not built, with their line in
# frappe:frappe/model/document.py: a call says so instead of raising AttributeError.
_NOT_BUILT = {
	"add_tag": 2300,
	"copy_attachments_from_amended_from": 868,
	"db_get": 1907,
	"db_update_all": 2973,
	"get_assigned_users": 2286,
	"get_document_share_key": 2156,
	"get_field_name_by_key_name": 2999,
	"get_liked_by": 2180,
	"get_tags": 2312,
	"get_valid_columns": 2726,
	"is_child_table_same": 1185,
	"is_whitelisted": 1996,
	"precision": 3519,
	"remove_tag": 2306,
	"remove_unpicklable_values": 2374,
	"round_floats_in": 2043,
	"set_fetch_from_value": 3209,
	"show_unique_validation_message": 2981,
	"throw_length_exceeded_error": 3389,
	"update_modified": 3040,
	"validate_amended_from": 861,
	"validate_from_to_dates": 2259,
	"validate_table_has_rows": 2035,
	"validate_value": 2003,
}


def _not_built(name, line):
	def method(self, *args, **kwargs):
		raise NotImplementedError(
			f"Document.{name} (frappe:frappe/model/document.py:{line}) is not implemented in RFrappe yet"
		)

	method.__name__ = name
	method.__qualname__ = f"Document.{name}"
	return method


for _name, _line in _NOT_BUILT.items():
	if not hasattr(Document, _name):
		setattr(Document, _name, _not_built(_name, _line))
# read without a call in stock, or called without a document
if not hasattr(Document, "hook"):
	Document.hook = staticmethod(_not_built("hook", 1945))
for _name, _line in {"is_locked": 481, "permitted_fieldnames": 2354}.items():
	if not hasattr(Document, _name):
		setattr(Document, _name, property(_not_built(_name, _line)))
