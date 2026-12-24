"""frappe:frappe/desk/form/meta.py: a DocType's form bundle. The logic is Rust's
(`rust:form_meta`, BOT-03 batch 5c); this module keeps stock's names, and Rust calls back into
them. What is kept between requests is decision 0007, B2."""

import frappe
from frappe import _core
from frappe.model.meta import Meta
from frappe.model.utils import render_include  # noqa: F401
from frappe.modules import get_module_path, load_doctype_module, scrub  # noqa: F401
from frappe.utils import get_bench_path, get_html_format  # noqa: F401
from frappe.utils.data import get_link_to_form  # noqa: F401

ASSET_KEYS = (
	"__js",
	"__css",
	"__list_js",
	"__kanban_js",
	"__calendar_js",
	"__print_formats",
	"__workflow_docs",
	"__form_grid_templates",
	"__listview_template",
	"__tree_js",
	"__dashboard",
	"__kanban_column_fields",
	"__templates",
	"__custom_js",
	"__custom_list_js",
)


def get_meta(doctype, cached=True) -> "FormMeta":
	"""meta.py:32-47."""
	return _core.form_meta_get_meta(doctype, cached)


class FormMeta(Meta):
	def __init__(self, doctype, *, cached=True):
		"""meta.py:51-53."""
		self.__dict__.update(frappe.get_meta(doctype, cached=cached).__dict__)
		self.load_assets()

	def load_assets(self):
		"""meta.py:55-68."""
		_core.form_meta_load_assets(self)

	def as_dict(self, no_nulls=False, parenttype=None):
		"""meta.py:70-80."""
		return _core.form_meta_as_dict(self, no_nulls, parenttype)

	def add_code(self):
		"""meta.py:82-115."""
		_core.form_meta_add_code(self)

	def _add_code(self, path, fieldname):
		"""meta.py:117-124."""
		_core.form_meta_add_code_file(self, path, fieldname)

	def add_html_templates(self, path):
		"""meta.py:126-138."""
		_core.form_meta_add_html_templates(self, path)

	def add_code_via_hook(self, hook, fieldname):
		"""meta.py:140-142."""
		for path in get_code_files_via_hooks(hook, self.name):
			self._add_code(path, fieldname)

	def add_custom_script(self):
		"""meta.py:144-182."""
		_core.form_meta_add_custom_script(self)

	def _show_missing_doctype_msg(self, df):
		"""meta.py:184-200."""
		_core.form_meta_show_missing_doctype_msg(df)

	def load_print_formats(self):
		"""meta.py:202-218."""
		_core.form_meta_load_print_formats(self)

	def load_workflows(self):
		"""meta.py:220-230."""
		_core.form_meta_load_workflows(self)

	def load_templates(self):
		"""meta.py:232-241."""
		_core.form_meta_load_templates(self)

	def load_dashboard(self):
		"""meta.py:243-244."""
		self.set("__dashboard", self.get_dashboard_data())

	def load_kanban_meta(self):
		"""meta.py:246-247."""
		self.load_kanban_column_fields()

	def load_kanban_column_fields(self):
		"""meta.py:249-260."""
		_core.form_meta_load_kanban_column_fields(self)


def get_code_files_via_hooks(hook, name):
	"""meta.py:263-278."""
	return _core.form_meta_get_code_files_via_hooks(hook, name)


def get_js(path):
	"""meta.py:281-284."""
	return _core.form_meta_get_js(path)


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise NotImplementedError(f"frappe.desk.form.meta.{name} is not implemented in RFrappe yet")
