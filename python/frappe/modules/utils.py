"""frappe:frappe/modules/utils.py: where a DocType's module and its files are, in Rust
(`rust:desk_linked`, BOT-03 batch 5c). The exports to an app's folder, `sync_customizations`,
`reload_doc` and the boilerplate are not built and fail visibly."""

import frappe
from frappe import _, _core, get_module_path, scrub  # noqa: F401
from frappe.utils import cint, cstr, now_datetime  # noqa: F401
from frappe.utils.caching import site_cache

doctype_python_modules = {}


def get_doc_module(module: str, doctype: str, name: str):
	"""utils.py:46-54."""
	return _core.modules_get_doc_module(module, doctype, name)


def scrub_dt_dn(dt: str, dn: str) -> tuple[str, str]:
	"""utils.py:257-259."""
	return scrub(dt), scrub(dn)


def get_doc_path(module: str, doctype: str, name: str) -> str:
	"""utils.py:262-268."""
	return _core.modules_get_doc_path(module, doctype, name)


def get_doctype_module(doctype: str) -> str:
	"""utils.py:293-303."""
	return _core.modules_get_doctype_module(doctype)


def load_doctype_module(doctype, module=None, prefix="", suffix=""):
	"""utils.py:306-325."""
	return _core.modules_load_doctype_module(doctype, module, prefix, suffix)


def get_module_name(doctype: str, module: str, prefix: str = "", suffix: str = "", app: str | None = None):
	"""utils.py:328-332."""
	app = scrub(app or get_module_app(module))
	module = scrub(module)
	doctype = scrub(doctype)
	return f"{app}.{module}.doctype.{doctype}.{prefix}{doctype}{suffix}"


def get_module_app(module: str) -> str:
	"""utils.py:335-339."""
	return _core.modules_get_module_app(module)


@site_cache
def get_doctype_app_map():
	"""utils.py:342-352."""
	return _core.modules_get_doctype_app_map()


def get_app_publisher(module: str) -> str:
	"""utils.py:355-359."""
	return _core.modules_get_app_publisher(module)


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise NotImplementedError(f"frappe.modules.utils.{name} is not implemented in RFrappe yet")
