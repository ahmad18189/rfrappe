"""BOT-03 batch 6a on the throwaway site: what is not built raises, and defaults and shares as the callers get them.
The comparison with stock is tools/db-diff --corpus perm6a_corpus and tools/perm-cross."""

import importlib

import pytest

import frappe


@pytest.mark.parametrize(
	("module", "name"),
	[
		("frappe.share", "set_permission"),
		("frappe.share", "set_docshare_permission"),
		("frappe.core.doctype.user_permission.user_permission", "get_user_permission_list"),
		("frappe.core.doctype.user_permission.user_permission", "get_applicable_for_doctype_list"),
		("frappe.core.doctype.role.role", "get_info_based_on_role"),
		("frappe.cache_manager", "get_doctype_map"),
	],
)
def test_bot03_6a_an_unbuilt_name_of_a_module_raises(module, name):
	with pytest.raises(NotImplementedError, match=name):
		getattr(importlib.import_module(module), name)


@pytest.mark.parametrize("hook", ["before_rename", "after_insert", "validate", "on_update"])
def test_bot03_6a_a_role_cannot_be_saved(hook):
	from frappe.core.doctype.role.role import Role

	with pytest.raises(NotImplementedError, match="Role"):
		getattr(Role, hook)(Role.__new__(Role))


def test_bot03_6a_defaults_of_a_caller_are_its_own(ctx, monkeypatch):
	"""A caller may change what it is given: the next reader gets the stored values."""
	rows = {"q6a": ["a", "b"], "one": "1"}
	monkeypatch.setattr(frappe.defaults, "get_defaults_for", lambda parent="__default": frappe._dict(rows))
	first = frappe.defaults.get_defaults()
	first.one = "changed"
	assert frappe.defaults.get_defaults().one == "1"
	assert frappe.defaults.get_user_default("q6a") == "a"
	assert frappe.defaults.get_user_default_as_list("q6a") == ["a", "b"]


def test_bot03_6a_the_module_map_reads_the_shared_defaults_first(monkeypatch):
	"""After a clear of the site the next request needs no connection of its own for the installed apps."""

	def no_connection(**kwargs):
		raise AssertionError("a connection was opened")

	monkeypatch.setattr(frappe, "flags", frappe._dict(in_install_db=False))
	monkeypatch.setattr(frappe, "get_all_apps", lambda: ["frappe", "erpnext"])
	monkeypatch.setattr(frappe, "get_db", no_connection)
	monkeypatch.setattr(frappe._core, "cache_get_shared", lambda key: {"installed_apps": '["erpnext", "gone", "frappe"]'})
	assert frappe._installed_apps_for_module_map() == ["erpnext", "frappe"]
	monkeypatch.setattr(frappe, "conf", frappe._dict())
	monkeypatch.setattr(frappe._core, "cache_get_shared", lambda key: None)
	with pytest.raises(AssertionError, match="a connection was opened"):
		frappe._installed_apps_for_module_map()
