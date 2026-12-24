"""BOT-03 batch 6b2: what is not built raises, and what the comparison with stock (tools/client6b2_corpus.py,
tools/p3_scenario.py CALLS_6B2) cannot show. None of it is a comparison against the reference (SRS QA-04)."""

import importlib
from pathlib import Path

import pytest

import frappe

STOCK = Path(__file__).resolve().parents[2] / "crates" / "frappe-py" / "src" / "stock_attributes.txt"


@pytest.mark.parametrize(
	("module", "name"),
	[
		("frappe.apps", "get_default_path"),
		("frappe.auth", "LoginManager"),
		("frappe.auth", "validate_auth"),
		("frappe.realtime", "emit_via_redis"),
		("frappe.utils.translations", "_lt"),
		("frappe.geo.country_info", "get_country_timezone_info"),
		("frappe.automation.doctype.auto_repeat.auto_repeat", "make_auto_repeat"),
		("frappe.core.doctype.installed_applications.installed_applications", "update_installed_apps_order"),
		("frappe.website.doctype.website_settings.website_settings", "get_website_settings"),
		("frappe.handler", "upload_file"),
		("frappe.handler", "logout"),
	],
)
def test_bot03_6b2_an_unbuilt_name_of_a_module_raises(module, name):
	with pytest.raises(NotImplementedError, match=name):
		getattr(importlib.import_module(module), name)


@pytest.mark.parametrize("name", ["core.installed_applications", "core.installed_application", "website.website_settings"])
def test_bot03_6b2_every_method_of_stocks_controllers_is_there_or_raises(name):
	package, _, doctype = name.partition(".")
	module = importlib.import_module(f"frappe.{package}.doctype.{doctype}.{doctype}")
	stock = dict(line.split("\t", 1) for line in STOCK.read_text().splitlines() if "\t" in line)
	(dotted,) = [k for k in stock if k.startswith(module.__name__ + ".")]
	controller = getattr(module, dotted.rpartition(".")[2])
	assert not [m for m in stock[dotted].split("\t")[1].split() if not hasattr(controller, m)]


def test_bot03_6b2_the_shorthand_names_that_are_missing_are_listed():
	"""A command without a dot is a name of `frappe.handler`. One that is in `_NOT_BUILT` is refused as not built."""
	from frappe import handler

	for name in handler._NOT_BUILT:
		with pytest.raises(NotImplementedError, match=name):
			getattr(handler, name)


@pytest.mark.parametrize(
	("args", "message"),
	[
		(({"doctype": "ToDo"}, "x"), "get_doc_from_dict() takes 1 positional argument but 2 were given"),
		(("ToDo", "x", "y"), "get_doc_str() takes from 1 to 2 positional arguments but 3 were given"),
	],
)
def test_bot03_6b2_get_doc_takes_no_argument_too_many(args, message):
	with pytest.raises(TypeError) as e:
		frappe.get_doc(*args)
	assert str(e.value) == message
