"""`frappe.cache_manager` (frappe:frappe/cache_manager.py): clearing one user's caches, in Rust
(`rust:cache_manager`, BOT-03 batch 1b), and one DocType's (`rust:doctype_cache`, batch 5e).
`frappe.clear_cache()` for the whole site is in `frappe/__init__.py`; the forms for every user or
DocType and the caches' builders are not built and fail visibly."""

from frappe import _core

common_default_keys = ["__default", "__global"]

# cache_manager.py:59-77
user_cache_keys = (
	"bootinfo",
	"user_recent",
	"roles",
	"user_doc",
	"lang",
	"defaults",
	"user_permissions",
	"home_page",
	"linked_with",
	"desktop_icons",
	"portal_menu_items",
	"user_perm_can_read",
	"has_role:Page",
	"has_role:Report",
	"allowed_dashboards",
	"desk_sidebar_items",
	"contacts",
)


def clear_user_cache(user=None):
	"""cache_manager.py:92-106."""
	if not user:
		raise NotImplementedError(
			"frappe.cache_manager.clear_user_cache() for every user needs clear_global_cache, which is not implemented in RFrappe yet (frappe:frappe/cache_manager.py:103-106)"
		)
	_core.cache_clear_user_cache(user)


def clear_defaults_cache(user=None):
	"""cache_manager.py:124-129."""
	if not user:
		raise NotImplementedError(
			"frappe.cache_manager.clear_defaults_cache() for every user is not implemented in RFrappe yet (frappe:frappe/cache_manager.py:128-129)"
		)
	_core.cache_clear_defaults_cache(user)


# cache_manager.py:79-83
doctype_cache_keys = (
	"last_modified",
	"linked_doctypes",
	"workflow",
)


def clear_doctype_cache(doctype=None):
	"""cache_manager.py:132-144."""
	if not doctype:
		raise NotImplementedError(
			"frappe.cache_manager.clear_doctype_cache() for every DocType is not implemented in RFrappe yet (frappe:frappe/cache_manager.py:189-199)"
		)
	_core.cache_clear_doctype_cache(doctype)


def clear_controller_cache(doctype=None, *, site=None):
	"""cache_manager.py:202-212."""
	_core.cache_clear_controller_cache(doctype, site)


def reset_metadata_version():
	"""cache_manager.py:342-346."""
	return _core.cache_reset_metadata_version()


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise NotImplementedError(f"frappe.cache_manager.{name} is not implemented in RFrappe yet")
