"""`frappe.utils.jinja_globals` (frappe:frappe/utils/jinja_globals.py): the functions Frappe's `jinja`
hook gives to every template (BOT-03 batch 1c). The hook collects this module's own Python functions,
so each is a `def`; the bodies are Rust's (`crates/frappe-py/src/templates.rs`).
"""

from frappe import _core


def resolve_class(*classes):
	"""frappe:frappe/utils/jinja_globals.py:5-20."""
	return _core.jinja_resolve_class(classes)


def inspect(var, render=True):
	"""frappe:frappe/utils/jinja_globals.py:23-31."""
	return _core.jinja_inspect(var, render)


def web_block(template, values=None, **kwargs):
	"""frappe:frappe/utils/jinja_globals.py:34-37."""
	return web_blocks([{"template": template, "values": values, **kwargs}])


def web_blocks(blocks):
	"""frappe:frappe/utils/jinja_globals.py:40-89: not built, it renders Web Templates."""
	return _core.jinja_web_blocks()


def get_dom_id(seed=None):
	"""frappe:frappe/utils/jinja_globals.py:92-95."""
	from frappe import generate_hash

	return "id-" + generate_hash(12)


def include_script(path, preload=True):
	"""frappe:frappe/utils/jinja_globals.py:98-110."""
	return _core.jinja_include("script", path, preload)


def include_icons(path, preload=True):
	"""frappe:frappe/utils/jinja_globals.py:113-129."""
	return _core.jinja_include("icons", path, preload)


def include_style(path, rtl=None, preload=True):
	"""frappe:frappe/utils/jinja_globals.py:132-144: `rtl` is not used, as in stock."""
	return _core.jinja_include("style", path, preload)


def bundled_asset(path, rtl=None):
	"""frappe:frappe/utils/jinja_globals.py:147-157."""
	return _core.jinja_bundled_asset(path, rtl)


def is_rtl(rtl=None):
	"""frappe:frappe/utils/jinja_globals.py:160-165."""
	return _core.jinja_is_rtl(rtl)
