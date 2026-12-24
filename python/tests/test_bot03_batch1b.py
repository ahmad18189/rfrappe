"""BOT-03 batch 1b: what must not drift in the data-and-jobs half of `frappe.utils`. The comparison
with stock is tools/db-diff --corpus utils1b_corpus, tools/cross1b, tools/utils-diff and
tools/p3-serve; these keep the refusals and the security points under the ordinary test run."""

import datetime
import decimal
import importlib
import io
import json
import pickle
import socket
import uuid
import zoneinfo

import pytest

import frappe
from frappe.utils.redis_wrapper import RedisWrapper, _loads

STANDARD = (
	"`name` varchar(140) primary key, `creation` datetime(6), `modified` datetime(6), `modified_by` varchar(140),"
	" `owner` varchar(140), `docstatus` tinyint(4) not null default 0, `idx` int(11) not null default 0"
)


def site_with(tmp_path, **conf):
	(tmp_path / "apps.txt").write_text("frappe\n")
	(tmp_path / "a.localhost").mkdir()
	(tmp_path / "a.localhost" / "site_config.json").write_text(json.dumps({"db_name": "a", **conf}))
	frappe.init("a.localhost", sites_path=str(tmp_path))


@pytest.fixture
def site_a(tmp_path):
	site_with(tmp_path)
	yield tmp_path / "a.localhost"
	frappe.destroy()


# ---- the shared cache (decision 0005, option B) ---------------------------------------------------


class Sub(dict):
	pass


@pytest.mark.parametrize("value", [Sub(a=1), [Sub()], {"a": (Sub(),)}, {1, object}, lambda: 1, frappe._dict(rows=[Sub()])])
def test_bot03_1b_cache_refuses_a_value_that_is_not_plain_data(site_a, value):
	"""Nothing listens on that port: a value that reached Redis would raise another error."""
	cache = RedisWrapper.from_url("redis://127.0.0.1:1")
	with pytest.raises(NotImplementedError, match="probe"):
		cache.set_value("probe", value)
	with pytest.raises(NotImplementedError, match="probe"):
		cache.hset("probe", "field", value)


def test_bot03_1b_cache_reads_plain_data_and_refuses_the_rest():
	plain = [
		None, True, 1, 1.5, "é", b"x", (1, [2]), {"a": {1, 2}}, frozenset((1,)), frappe._dict(a=frappe._dict(b=1)),
		datetime.date(2026, 1, 2), datetime.datetime(2026, 1, 2, 3, tzinfo=datetime.UTC), datetime.time(3, 4),
		datetime.timedelta(hours=1), decimal.Decimal("1.50"), uuid.UUID(int=1), datetime.datetime(2026, 1, 2, tzinfo=zoneinfo.ZoneInfo("Asia/Kolkata")),
	]  # fmt: skip
	got = _loads("probe", pickle.dumps(plain, protocol=5))
	assert got == plain and type(got[9]) is type(got[9].a) is frappe._dict
	with pytest.raises(NotImplementedError, match="probe holds a .*Sub"):
		_loads("probe", pickle.dumps([Sub()], protocol=5))


class Runs:
	def __reduce__(self):
		return (eval, ("1/0",))


def test_bot03_1b_cache_never_calls_what_a_stored_value_names():
	with pytest.raises(NotImplementedError, match="builtins.eval"):
		_loads("probe", pickle.dumps(Runs(), protocol=5))


# ---- what is not built fails visibly --------------------------------------------------------------

MODULES = (
	"scheduler", "nestedset", "password", "user", "background_jobs", "redis_wrapper", "global_search", "make_random",
	"modules", "dashboard", "telemetry", "telemetry.pulse.client", "file_manager",
)  # fmt: skip


@pytest.mark.parametrize("name", MODULES)
def test_bot03_1b_a_name_that_is_not_built_raises_naming_itself(name):
	module = importlib.import_module(f"frappe.utils.{name}")
	with pytest.raises(NotImplementedError, match="no_such_name"):
		module.no_such_name  # noqa: B018
	assert not hasattr(module, "__no_such_name__")


def test_bot03_1b_a_worker_does_not_run_without_its_scheduler(site_a):
	from frappe.utils.background_jobs import FrappeWorker

	for method in ("work", "run_maintenance_tasks"):
		with pytest.raises(NotImplementedError, match="start_scheduler"):
			getattr(FrappeWorker, method)(FrappeWorker.__new__(FrappeWorker))


# ---- telemetry sends nothing ----------------------------------------------------------------------


def _unbuilt(*_args, **_kwargs):
	raise NotImplementedError("a part that is not built")


def _broken(*_args, **_kwargs):
	raise ValueError("what stock drops")


@pytest.mark.parametrize(
	"target, call, dropped",
	[
		("frappe.utils.nestedset.get_descendants_of", lambda: frappe.local.db.get_descendants("X", "x"), []),
		("frappe.database.database.Database.get_value", lambda: frappe._core.telemetry_site_age(), None),
		("frappe.utils.xlsxutils.html2text", lambda: importlib.import_module("frappe.utils.xlsxutils").handle_html("<b>x</b>"), "<b>x</b>"),
	],
)
def test_bot03_1b_what_stock_drops_is_dropped_but_never_what_is_not_built(ctx, monkeypatch, target, call, dropped):
	"""`except Exception` in stock: an unbuilt part must not come out as an empty answer."""
	monkeypatch.setattr(target, _broken)
	assert call() == dropped
	monkeypatch.setattr(target, _unbuilt)
	with pytest.raises(NotImplementedError, match="a part that is not built"):
		call()


def test_bot03_1b_a_config_hook_that_needs_an_unbuilt_part_is_not_a_failed_hook(monkeypatch, capsys):
	from frappe import config

	monkeypatch.setattr(config, "qa1b_hook", _broken, raising=False)
	assert config._run_extra_config({"extra_config": "frappe.config.qa1b_hook"}) == {"extra_config": "frappe.config.qa1b_hook"}
	assert "Config hook frappe.config.qa1b_hook failed" in capsys.readouterr().out
	monkeypatch.setattr(config, "qa1b_hook", _unbuilt)
	with pytest.raises(NotImplementedError, match="a part that is not built"):
		config._run_extra_config({"extra_config": "frappe.config.qa1b_hook"})


@pytest.mark.parametrize("name", ["get_password", "get_formatted", "db_set", "add_tag"])
def test_bot03_1b_a_document_method_that_is_not_built_names_itself(name):
	from frappe.model.document import Document

	with pytest.raises(NotImplementedError, match=rf"Document.{name} \(frappe:frappe/model/document.py:\d+\)"):
		getattr(Document.__new__(Document), name)("x")


@pytest.fixture
def no_network(monkeypatch):
	def refuse(*args, **kwargs):
		raise AssertionError("telemetry opened a connection")

	monkeypatch.setattr(socket.socket, "connect", refuse)
	monkeypatch.setattr(socket, "create_connection", refuse)


def test_bot03_1b_telemetry_does_nothing_where_it_is_off(site_a, no_network):
	from frappe.utils.telemetry import capture, is_pulse_enabled

	assert is_pulse_enabled() is False
	assert capture("opened", "erpnext", properties={"a": 1}) is None


def test_bot03_1b_telemetry_refuses_where_a_site_turned_it_on(tmp_path, no_network):
	from frappe.utils.telemetry import capture, is_pulse_enabled

	site_with(tmp_path, pulse_api_key="made-up", pulse_force_enabled=1)
	try:
		assert is_pulse_enabled() is True
		with pytest.raises(NotImplementedError, match="telemetry"):
			capture("opened", "erpnext")
	finally:
		frappe.destroy()


# ---- files and spreadsheets -----------------------------------------------------------------------


def test_bot03_1b_a_path_outside_the_site_is_not_safe(site_a, monkeypatch):
	from frappe.utils.file_manager import is_safe_path

	monkeypatch.chdir(site_a.parent)
	assert is_safe_path(frappe.get_site_path("private", "files", "a.xlsx"))
	assert not is_safe_path(frappe.get_site_path("..", "common_site_config.json"))
	assert not is_safe_path(frappe.get_site_path("private", "files", "..", "..", "..", "b.localhost", "x"))
	assert not is_safe_path("/etc/passwd")


def test_bot03_1b_xlsx_drops_control_characters_and_reads_back(ctx):
	from frappe.utils.xlsxutils import make_xlsx, read_xlsx_file_from_attached_file

	made = make_xlsx([["Name", "Qty"], ["a\x00b\x0b", 2], ["é", None]], "a[b]:c")
	assert isinstance(made, io.BytesIO)
	assert read_xlsx_file_from_attached_file(fcontent=made.getvalue()) == [["Name", "Qty"], ["ab", 2], ["é", None]]


# ---- passwords ------------------------------------------------------------------------------------


@pytest.fixture
def auth(ctx, observer):
	yield observer
	frappe.db.rollback()
	observer.query("delete from `__Auth` where `name` like 'q1b-%%'")


def stored(observer, name):
	return observer.query("select `password`, `encrypted` from `__Auth` where `name` = %s", (name,))


def test_bot03_1b_a_password_is_stored_as_a_salted_hash(auth):
	from frappe.utils.password import check_password, update_password

	for name in ("q1b-one", "q1b-two"):
		update_password(name, "made up for this test")
	frappe.db.commit()
	(one,), (two,) = stored(auth, "q1b-one"), stored(auth, "q1b-two")
	assert one[0].startswith("$pbkdf2-sha256$") and one[1] == 0 and one[0] != two[0]
	assert check_password("q1b-one", "made up for this test") == "q1b-one"
	for user, pwd in (("q1b-one", "wrong"), ("q1b-one", ""), ("q1b-none", "made up for this test")):
		with pytest.raises(frappe.AuthenticationError):
			check_password(user, pwd)


def test_bot03_1b_an_encrypted_password_is_not_readable_in_the_table(auth):
	from cryptography.fernet import Fernet

	from frappe.utils.password import get_decrypted_password, remove_encrypted_password, set_encrypted_password

	frappe.local.conf.encryption_key = Fernet.generate_key().decode()
	set_encrypted_password("Email Account", "q1b-mail", "made up é", "password")
	frappe.db.commit()
	((text, encrypted),) = stored(auth, "q1b-mail")
	assert encrypted == 1 and "made up" not in text
	assert get_decrypted_password("Email Account", "q1b-mail") == "made up é"
	remove_encrypted_password("Email Account", "q1b-mail")
	frappe.db.commit()
	assert stored(auth, "q1b-mail") == ()
	with pytest.raises(frappe.ValidationError, match="Password not found for Email Account q1b-mail password"):
		get_decrypted_password("Email Account", "q1b-mail")


# ---- trees ----------------------------------------------------------------------------------------

TREE = "Probe Tree"


@pytest.fixture
def tree(ctx, observer):
	"""A custom tree DocType: its controller is NestedSet itself (frappe:frappe/model/base_document.py)."""
	observer.query(
		f"create table `tabProbe Tree` ({STANDARD}, `parent_probe_tree` varchar(140), `old_parent` varchar(140),"
		" `is_group` tinyint(4) not null default 0, `lft` int(11) not null default 0, `rgt` int(11) not null default 0) engine=InnoDB"
	)
	observer.query(
		"insert into `tabDocType` (`name`, `module`, `custom`, `istable`, `is_tree`, `autoname`, `naming_rule`, `engine`, `nsm_parent_field`)"
		" values (%s, 'Core', 1, 0, 1, 'Prompt', 'Set by user', 'InnoDB', 'parent_probe_tree')",
		(TREE,),
	)
	fields = (("parent_probe_tree", "Link", TREE), ("old_parent", "Data", None), ("is_group", "Check", None), ("lft", "Int", None), ("rgt", "Int", None))
	for idx, (fieldname, fieldtype, options) in enumerate(fields, 1):
		observer.query(
			"insert into `tabDocField` (`name`, `parent`, `parenttype`, `parentfield`, `idx`, `fieldname`, `label`, `fieldtype`, `options`)"
			" values (%s, %s, 'DocType', 'fields', %s, %s, %s, %s, %s)",
			(f"probe-tree-{fieldname}", TREE, idx, fieldname, fieldname, fieldtype, options),
		)
	frappe.db.rollback()  # the context's transaction began before these rows
	frappe.clear_cache()
	for name, parent, group in (("root", None, 1), ("a", "root", 1), ("b", "root", 1), ("a1", "a", 0), ("a2", "a", 0)):
		node(name, parent, group)
	yield observer
	frappe.db.rollback()
	for table, key in (("tabProbe Tree", None), ("tabDocField", "parent"), ("tabDocType", "name")):
		observer.query(f"delete from `{table}` where `{key}` = %s", (TREE,)) if key else observer.query(f"drop table `{table}`")


def node(name, parent, group=0, **values):
	doc = frappe.get_doc({"doctype": TREE, "parent_probe_tree": parent, "is_group": group, **values})
	return doc.insert(set_name=name, ignore_permissions=True)


def ranges():
	return {r[0]: (r[1], r[2]) for r in frappe.db.sql("select name, lft, rgt from `tabProbe Tree`")}


SOUND = {"root": (1, 10), "a": (2, 7), "a1": (3, 4), "a2": (5, 6), "b": (8, 9)}


def test_bot03_1b_inserts_keep_the_nested_set(tree):
	assert ranges() == SOUND


def test_bot03_1b_the_ranges_a_client_sends_are_thrown_away(tree):
	"""frappe:frappe/utils/nestedset.py:68-77: lft, rgt and old_parent come from the database only."""
	doc = frappe.get_doc(TREE, "a1")
	doc.update({"lft": 1, "rgt": 100, "old_parent": "b"})
	doc.save(ignore_permissions=True)
	assert ranges() == SOUND and frappe.db.get_value(TREE, "a1", "old_parent") == "a"


def test_bot03_1b_a_move_shifts_the_ranges_and_a_loop_is_refused(tree):
	from frappe.utils.nestedset import NestedSetRecursionError, get_ancestors_of, get_descendants_of

	doc = frappe.get_doc(TREE, "a")
	doc.parent_probe_tree = "b"
	doc.save(ignore_permissions=True)
	assert ranges() == {"root": (1, 10), "b": (2, 9), "a": (3, 8), "a1": (4, 5), "a2": (6, 7)}
	assert get_ancestors_of(TREE, "a1") == ["a", "b", "root"]
	assert sorted(get_descendants_of(TREE, "b", ignore_permissions=True)) == ["a", "a1", "a2"]
	top = frappe.get_doc(TREE, "b")
	top.parent_probe_tree = "a1"
	with pytest.raises(NestedSetRecursionError):
		top.save(ignore_permissions=True)


def test_bot03_1b_a_node_with_children_is_not_deleted(tree):
	from frappe.utils.nestedset import NestedSetChildExistsError

	with pytest.raises(NestedSetChildExistsError):
		frappe.delete_doc(TREE, "a", ignore_permissions=True)


def test_bot03_1b_rebuild_tree_restores_the_ranges(tree):
	from frappe.utils.nestedset import rebuild_tree

	frappe.db.sql("update `tabProbe Tree` set lft=0, rgt=0")
	rebuild_tree(TREE)
	assert ranges() == SOUND


def test_bot03_1b_exceptions_stock_keeps_out_of_the_error_log():
	"""frappe:frappe/exceptions.py:34, 84, 225, 266, read by utils/error.py:206."""
	marked = {
		name
		for name, value in vars(frappe.exceptions).items()
		if isinstance(value, type) and "skip_error_log" in vars(value)
	}
	assert marked == {"AuthenticationError", "CSRFTokenError", "SecurityException", "InReadOnlyMode"}
	assert frappe.InReadOnlyMode.skip_error_log is True
