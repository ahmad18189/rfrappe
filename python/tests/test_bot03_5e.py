"""BOT-03 batch 5e: what is not built raises, and what the comparison with stock
(tools/desk5e_corpus.py) cannot show. None of it is a comparison against the reference (SRS QA-04)."""

import importlib
from pathlib import Path
from types import SimpleNamespace

import pytest

import frappe
from frappe import _core


CONTROLLERS = {
	"contacts": ("address_template", "gender", "salutation"),
	"core": ("language", "module_profile", "user", "user_type"),
	"desk": ("event", "event_participants", "global_search_doctype", "global_search_settings", "kanban_board"),
	"email": ("email_template",),
	"printing": ("print_heading",),
	"website": ("utm_source",),
}


def test_bot03_5e_every_method_of_stocks_controllers_is_there_or_raises():
	"""crates/frappe-py/src/stock_attributes.txt lists the methods of stock's classes (tools/stock-attributes)."""
	path = Path(__file__).resolve().parents[2] / "crates" / "frappe-py" / "src" / "stock_attributes.txt"
	stock = dict(line.split("\t", 1) for line in path.read_text().splitlines() if "\t" in line)
	for package, names in CONTROLLERS.items():
		for name in names:
			module = importlib.import_module(f"frappe.{package}.doctype.{name}.{name}")
			(dotted,) = [k for k in stock if k.startswith(module.__name__ + ".")]
			controller = getattr(module, dotted.rpartition(".")[2])
			missing = [m for m in stock[dotted].split("\t")[1].split() if not hasattr(controller, m)]
			assert not missing, dotted


@pytest.mark.parametrize(
	("module", "name"),
	[
		("frappe.desk.page.setup_wizard.setup_wizard", "process_setup_stages"),
		("frappe.desk.page.setup_wizard.setup_wizard", "load_messages"),
		("frappe.desk.doctype.sidebar.sidebar", "resolve_sidebar"),
		("frappe.desk.doctype.sidebar.convert_fixtures", "convert_app"),
		("frappe.desk.doctype.kanban_board.kanban_board", "get_kanban_boards"),
		("frappe.desk.doctype.event.event", "update_attending_status"),
		("frappe.email.doctype.email_template.email_template", "get_email_template"),
		("frappe.core.doctype.user_type.user_type", "get_user_linked_doctypes"),
		("frappe.core.doctype.language.language", "sync_languages"),
		("frappe.defaults", "get_defaults_for"),
		("frappe.cache_manager", "clear_global_cache"),
	],
)
def test_bot03_5e_an_unbuilt_name_of_a_module_raises(module, name):
	with pytest.raises(NotImplementedError, match=name):
		getattr(importlib.import_module(module), name)


def test_bot03_5e_the_setup_wizard_raises_before_it_writes(ctx):
	from frappe.desk.page.setup_wizard import install_fixtures, setup_wizard

	for call in (lambda: setup_wizard.setup_complete({}), lambda: setup_wizard.setup_complete("{}"), install_fixtures.install):
		with pytest.raises(NotImplementedError):
			call()


def test_bot03_5e_clearing_every_user_or_doctype_raises(ctx):
	from frappe.cache_manager import clear_defaults_cache, clear_doctype_cache, clear_user_cache

	for call in (clear_doctype_cache, clear_user_cache, clear_defaults_cache):
		with pytest.raises(NotImplementedError):
			call()


@pytest.mark.parametrize(
	("module", "name", "methods"),
	[
		("frappe.desk.doctype.event.event", "Event", ("validate", "before_save", "on_update", "on_trash")),
		("frappe.core.doctype.user_type.user_type", "UserType", ("validate", "on_update", "on_trash")),
		("frappe.core.doctype.module_profile.module_profile", "ModuleProfile", ("on_update",)),
	],
)
def test_bot03_5e_a_controller_that_only_loads_raises_when_it_saves(module, name, methods):
	controller = getattr(importlib.import_module(module), name)
	for method in methods:
		with pytest.raises(NotImplementedError, match=f"{name}.{method}"):
			getattr(controller, method)(SimpleNamespace())


def test_bot03_5e_event_rights_compare_a_missing_user_as_it_is():
	"""event.py:298-308 without a user: None is a value like any other, never the session's user."""
	rows = [SimpleNamespace(email="a@example.com"), SimpleNamespace(email=None)]
	event = SimpleNamespace(event_type="Private", owner="b@example.com", event_participants=rows)
	assert _core.event_has_permission(event, "read", None) is True
	assert _core.event_has_permission(event, "write", None) is False
	assert _core.event_has_permission(event, None, "a@example.com") is True
	assert _core.event_has_permission(event, "delete", "a@example.com") is False
	assert _core.event_has_permission(event, "read", "c@example.com") is False


def test_bot03_5e_every_module_of_frappe_has_a_path(ctx):
	"""`export_path` and `get_module_path` import the module's package (frappe:frappe/__init__.py:871-879)."""
	with open(frappe.get_app_path("frappe", "modules.txt"), encoding="utf-8") as f:
		modules = f.read().split("\n")
	assert len(modules) == 17
	for module in modules:
		assert importlib.import_module(f"frappe.{frappe.scrub(module)}")
