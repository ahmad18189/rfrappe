"""BOT-03 batch 1c: what must not drift in the scripts, templates and files half of `frappe.utils`. The
comparison with stock is tools/db-diff --corpus utils1c_corpus and utils1c_writes_corpus, tools/p3-serve
and tools/recursion-check; these keep the security points under the ordinary test run."""

import ast
import importlib
import os
import re
import subprocess
import sys
import threading
from importlib.machinery import SourceFileLoader
from pathlib import Path

import pytest

import frappe
from frappe.model.meta import MetaRow
from frappe.utils import safe_exec
from frappe.utils.jinja_globals import resolve_class
from frappe.utils.pdf import get_pdf

ROOT = Path(__file__).resolve().parents[2]
RUST = ROOT / "crates" / "frappe-py" / "src"
STOCK = Path(os.environ.get("STOCK_FRAPPE", "/benches/upd/b/apps/frappe/frappe"))
WHITELISTED = Path(__file__).parent / "fixtures" / "stock_whitelisted.txt"
needs_stock = pytest.mark.skipif(not STOCK.is_dir(), reason="needs stock's source (STOCK_FRAPPE)")


@pytest.fixture
def ctx(ctx, observer):
	"""The test site has no Language table; the namespace of every script and template reads its formats."""
	observer.query("create table `tabLanguage` (`name` varchar(140) primary key, `date_format` varchar(140))")
	observer.query("insert into `tabLanguage` (`name`) values ('en'), ('de')")
	frappe.db.rollback()  # the snapshot from before the table
	yield ctx
	frappe.db.rollback()
	observer.query("drop table `tabLanguage`")


# ---- what a client may call ------------------------------------------------------------------------


def functions(package):
	"""Every function and method of the package by its dotted name, with the arguments of its
	`whitelist` decorator as text, or None when it has none."""
	out = {}

	def look(body, at):
		for node in body:
			if isinstance(node, ast.ClassDef):
				look(node.body, f"{at}.{node.name}")
			elif isinstance(node, (ast.FunctionDef, ast.AsyncFunctionDef)):
				marks = [ast.unparse(d) for d in node.decorator_list]
				marks = [m for m in marks if m.partition("(")[0].split(".")[-1] == "whitelist"]
				out[f"{at}.{node.name}"] = marks[0].partition("(")[2].removesuffix(")") if marks else None

	for path in sorted(package.rglob("*.py")):
		parts = path.relative_to(package).with_suffix("").parts
		if "node_modules" not in parts:
			look(ast.parse(path.read_text()).body, ".".join(("frappe", *parts)).removesuffix(".__init__"))
	return out


def stock_whitelisted():
	return dict(line.split("\t") for line in WHITELISTED.read_text().splitlines())


def test_bot03_1c_whitelisted_as_in_stock():
	"""A script's `frappe.call`, and a client's, is refused with stock's own answer when RFrappe has the
	function and does not mark it (`stock_refuses` in serve.rs). So a function stock marks has to be marked
	here, with the same arguments: who may call it, and by which HTTP methods."""
	stock = stock_whitelisted()
	ours = functions(ROOT / "python" / "frappe")
	wrong = {name: (stock.get(name), marked) for name, marked in ours.items() if stock.get(name) != marked}
	assert not wrong, f"whitelist (stock's, RFrappe's): {wrong}"


@needs_stock
def test_bot03_1c_the_whitelist_is_the_one_in_stocks_source():
	found = {name: marked for name, marked in functions(STOCK).items() if marked is not None}
	assert found == stock_whitelisted()


# ---- writes while a template or a script runs (decision 0008) --------------------------------------

BUILDER = "query builder"
# The statements stock sends as text, with their source lines; those marked BUILDER it builds, and RFrappe
# sends them by `builder_sql`.
WRITES = {
	("db.rs", "ALTER TABLE `{table}` DROP INDEX"): "frappe/database/utils.py:255",
	("delete.rs", "DELETE FROM `__Auth`"): BUILDER,
	("delete.rs", "DELETE FROM `__global_search`"): BUILDER,
	("delete.rs", "DELETE FROM `tabTag Link`"): BUILDER,
	("delete.rs", "DELETE FROM `tab{doctype}`"): BUILDER,
	("delete.rs", "DELETE FROM `tab{child}`"): BUILDER,
	("delete.rs", "DELETE FROM `tab{table}`"): BUILDER,
	("delete.rs", "update `tab{table}` set {dt_field}=NULL"): "frappe/model/delete_doc.py:581",
	("desk_form.rs", "alter table `tab{}` add column if"): "frappe/database/schema.py:487",
	("doc.rs", "insert into `tabSingles`"): "frappe/model/document.py:1031",
	("doc.rs", "INSERT INTO `tab{}`"): "frappe/model/document.py:2879",
	("doc.rs", "UPDATE `tab{}` SET"): "frappe/model/document.py:2947",
	("doc.rs", "DELETE FROM `tab{options}`"): BUILDER,
	("lib.rs", "ALTER TABLE `{t}` ADD INDEX"): "frappe/database/mariadb/mysqlclient.py:461",
	("lib.rs", "alter table `tab{dt}` add unique"): "frappe/database/mariadb/mysqlclient.py:489",
	("lib.rs", "ALTER TABLE `{}` MODIFY"): "frappe/database/mariadb/mysqlclient.py:312",
	("lib.rs", "truncate `{}`"): "frappe/database/database.py:1522",
	("model.rs", "DROP COLUMN `{}`"): "frappe/model/__init__.py:210",
	("model.rs", "ALTER TABLE `tab{}` {}"): "frappe/model/__init__.py:209",
	("model_utils.rs", "update `tab{}` set `is_default`=0"): "frappe/model/utils/__init__.py:32",
	("model_utils.rs", "INSERT INTO `__UserSettings`(`user`,"): "frappe/model/utils/user_settings.py:65",
	("model_utils.rs", "INSERT INTO `__UserSettings` (`user`,"): "frappe/model/utils/user_settings.py:68",
	("model_utils.rs", "update __UserSettings set data=%s"): "frappe/model/utils/user_settings.py:111",
	("naming.rs", "UPDATE `tabSeries` SET `current` = `current` + 1"): "frappe/model/naming.py:426",
	("naming.rs", "INSERT INTO `tabSeries`"): "frappe/model/naming.py:430",
	("naming.rs", "UPDATE `tabSeries` SET `current` = `current` - 1"): "frappe/model/naming.py:487",
	("rename.rs", "update `tab{}` set parentfield={}"): "frappe/model/utils/rename_field.py:30",
	("rename.rs", "update `tabSingles` set field=%s"): "frappe/model/utils/rename_field.py:38",
	("rename.rs", "update `tab{}` set `{}`=`{}`"): "frappe/model/utils/rename_field.py:44",
	("rename.rs", "update `tabProperty Setter` set field_name"): "frappe/model/utils/rename_field.py:152",
	("rename.rs", "update `tabCustom Field` set insert_after"): "frappe/model/utils/rename_field.py:158",
	("rename.rs", "update `tabDefaultValue` set defvalue=%s"): "frappe/model/utils/rename_field.py:144",
	("serve.rs", "update `tabSessions` set"): BUILDER,
}  # fmt: skip
LITERAL = re.compile(r'"((?:[^"\\]|\\.)*)"', re.S)
WRITE = re.compile(
	r"(insert into|update|delete from|replace into|truncate|(alter|create|drop|rename) (table|index|column))\s+[`_{\w]", re.I
)


def raw_writes():
	"""(file, statement, whether the nearest call around it is `builder_sql`) for each string literal that
	starts a writing statement. A statement kept in a variable is sent by the next call after it."""
	for path in sorted(RUST.glob("*.rs")):
		text = path.read_text().partition("\n#[cfg(test)]\nmod tests")[0]
		text = re.sub(r"^\s*//.*$", lambda m: " " * len(m.group(0)), text, flags=re.M)
		for m in LITERAL.finditer(text):
			sql = re.sub(r"\\\s*\n\s*", "", m.group(1)).replace("\\n", " ").replace("\\t", " ")
			sql = " ".join(sql.split())
			if not WRITE.match(sql):
				continue
			calls = r"builder_sql\(|\bsql\(|\"sql(?:_ddl)?\""
			before = re.findall(calls, text[max(0, m.start() - 260) : m.start()])
			after = re.search(calls, text[m.end() : m.end() + 900])
			call = before[-1] if before else after.group(0) if after else ""
			yield path.name, sql, call == "builder_sql("


def test_bot03_1c_every_write_sent_as_text_goes_as_stock_sends_it():
	"""A new raw write that stock sends through its query builder has to be sent by `builder_sql`
	(frappe:frappe/query_builder/utils.py:229-256)."""
	seen = set()
	for file, sql, by_builder in raw_writes():
		known = [key for key in WRITES if key[0] == file and sql.startswith(key[1])]
		assert len(known) == 1, f"{file}: {sql!r} is not in WRITES: say how stock sends it"
		assert (WRITES[known[0]] == BUILDER) == by_builder, f"{file}: {sql!r}: stock sends it by {WRITES[known[0]]}"
		seen.add(known[0])
	assert seen == set(WRITES), f"no longer in the sources: {set(WRITES) - seen}"


@needs_stock
def test_bot03_1c_the_writes_stock_sends_as_text_are_where_the_list_says():
	verbs = re.compile(r"insert into|update|alter|truncate|modify|add index|add unique|drop index|drop column", re.I)
	for (file, sql), where in WRITES.items():
		if where != BUILDER:
			path, _, line = where.partition(":")
			text = (STOCK.parent / path).read_text().splitlines()[int(line) - 1]
			assert verbs.search(text), f"{file}: {sql!r}: {where} is {text!r}"


# ---- Rust called from a script's or an expression's own frame (imports.rs) -------------------------


@pytest.mark.parametrize("builtins", [{}, {"len": len}])
def test_bot03_1c_rust_does_not_need_the_callers_import(ctx, builtins):
	"""A script's builtins have no `__import__`, an expression's frame has no builtins at all."""
	names = {
		"__builtins__": builtins,
		"translate": frappe._core.translate, "get_value": frappe.db.get_value, "scrub": frappe.scrub, "db": frappe.db,
		"defaults": frappe._core.locale_formats,
	}  # fmt: skip
	exec("a = translate('Yes', None, None)\nb = get_value('Probe Parent', 'x', 'title')\nc = db.exists('Probe Parent', 'x')", names)
	assert (names["a"], names["b"], names["c"]) == ("Yes", None, None)
	assert eval("defaults()[0]", names) == "yyyy-mm-dd"


def test_bot03_1c_no_new_use_of_pythons_import():
	"""clippy.toml refuses them too; this one also runs where clippy does not."""
	uses = {}
	for path in sorted(RUST.glob("*.rs")):
		text = re.sub(r"^\s*//.*$", "", path.read_text(), flags=re.M)
		if found := re.findall(r"\.import\(|PyModule::import\(", text):
			uses[path.name] = len(found)
	assert uses == {"imports.rs": 3}


def test_bot03_1c_functions_that_import_are_called_from_a_python_frame():
	"""`strftime`, `strptime`, `date.today` and `pickle` import something themselves (imports.rs, `in_frame`)."""
	direct = re.compile(r'call_method[01]?\("(strftime|strptime|today)"|"dumps"\)\?\.call1\(\(value, PICKLE')
	assert [p.name for p in sorted(RUST.glob("*.rs")) if direct.search(re.sub(r"\s+", "", p.read_text()))] == []


def test_bot03_1c_a_script_reads_the_database_while_the_shared_cache_is_empty(ctx):
	"""The first reader fills the cache, and pickles `frappe._dict` for it: from the script's own frame."""
	names = {"__builtins__": {}, "db": frappe.db}
	for call in ("db.get_value('Probe Parent', 'x', 'title')", "db.format_datetime('2026-01-02')", "db.get_default('x')"):
		frappe.clear_cache()
		assert eval(call, names) == {"f": "2026-01-02 00:00:00.000000"}.get(call[3])


def test_bot03_1c_rust_does_not_read_a_module_that_nobody_imported():
	"""`frappe.share` is an attribute only once something has imported it: the check of a private file
	failed on that. After a bare `import frappe`, every module that Rust reads as an attribute is there."""
	reads = set()
	for path in RUST.glob("*.rs"):
		reads |= set(re.findall(r'\b(?:f|frappe|frappe\(py\)\?|ctx\.frappe)\s*\.getattr\("(\w+)"\)', path.read_text()))
	package = ROOT / "python" / "frappe"
	modules = sorted(n for n in reads if (package / f"{n}.py").exists() or (package / n / "__init__.py").exists())
	assert "utils" in modules
	code = f"import sys, frappe; print([n for n in {modules!r} if n not in vars(frappe)])"
	out = subprocess.run([sys.executable, "-c", code], capture_output=True, text=True, check=True).stdout
	assert out.strip() == "[]"


# ---- recursion ------------------------------------------------------------------------------------


@pytest.mark.parametrize("levels", [1300, 3000, 20000])
@pytest.mark.parametrize("function", ["IFNULL", "ADD"])
@pytest.mark.parametrize("on_a_thread", [False, True])
def test_bot03_1c_functions_nested_in_fields_do_not_end_the_process(ctx, function, levels, on_a_thread):
	"""Without the guard (crates/frappe-py/src/recursion.rs) this test ends pytest."""
	field = "name"
	for _ in range(levels):
		field = {function: [field, 1]}
	raised = []

	def ask():
		if on_a_thread:
			frappe.init(ctx.name, sites_path=ctx.sites_path)
			frappe.connect()
		try:
			frappe.get_all("Probe Parent", fields=[field])
		except RecursionError as e:
			raised.append(e)
		finally:
			if on_a_thread:
				frappe.destroy()

	if on_a_thread:
		thread = threading.Thread(target=ask)
		thread.start()
		thread.join()
	else:
		ask()
	assert raised


def test_bot03_1c_a_deep_argument_of_a_template_is_an_error_not_a_crash(ctx):
	value = "x"
	for _ in range(100_000):
		value = [value]
	with pytest.raises(RecursionError):
		resolve_class(value)


# ---- the sandbox ----------------------------------------------------------------------------------


@pytest.mark.parametrize(
	"script",
	["import os", "x = ().__class__", "x = getattr({}, '__class__')", "open('x')", "x = '{0.__class__}'.format(1)", "exec('1')"],
)
def test_bot03_1c_a_script_does_not_get_out(ctx, monkeypatch, script):
	monkeypatch.setattr(safe_exec, "is_safe_exec_enabled", lambda: True)
	with pytest.raises((ImportError, SyntaxError, NotImplementedError, NameError, AttributeError)):
		safe_exec.safe_exec(script)


def test_bot03_1c_scripts_are_off_until_the_bench_turns_them_on(ctx):
	with pytest.raises(safe_exec.ServerScriptNotEnabled):
		safe_exec.safe_exec("x = 1")


def test_bot03_1c_a_name_that_is_not_built_is_recorded_when_a_script_reaches_it(ctx):
	frappe._core.safe_not_built_reached(True)
	for name in ("sendmail", "get_print", "attach_print"):
		with pytest.raises(NotImplementedError, match=name):
			safe_exec.get_safe_globals()["frappe"][name]("x")
	with pytest.raises(NotImplementedError, match="FrappeClient"):
		safe_exec.get_safe_globals()["FrappeClient"]("http://127.0.0.1:1")
	assert len(frappe._core.safe_not_built_reached(True)) == 4


@needs_stock
@pytest.mark.parametrize("name", ["jinja", "jinja_globals"])
def test_bot03_1c_these_modules_have_every_name_of_stocks(name):
	"""So they need no `__getattr__` that says what is missing."""
	defined = ast.parse((STOCK / "utils" / f"{name}.py").read_text()).body
	module = importlib.import_module(f"frappe.utils.{name}")
	assert [n.name for n in defined if hasattr(n, "name") and not hasattr(module, n.name)] == []


@pytest.mark.parametrize("name", ["safe_exec", "pdf", "print_format", "oauth"])
def test_bot03_1c_a_name_that_is_not_built_raises_naming_itself(name):
	module = importlib.import_module(f"frappe.utils.{name}")
	with pytest.raises(NotImplementedError, match="no_such_name"):
		module.no_such_name  # noqa: B018
	assert not hasattr(module, "__no_such_name__")


# ---- what a script, an expression and a template read of stock's classes (stock_attributes.rs) ------

ATTRIBUTES = RUST / "stock_attributes.txt"
LISTED = {path: rest for path, *rest in (line.split("\t") for line in ATTRIBUTES.read_text().splitlines())}
# Classes of `_core` that stand for nothing of stock's.
OWN_CLASSES = {
	"NotBuilt": "the placeholder itself",
	"SqlIterator": "a generator in stock",
	"UnbufferedCursor": "a context manager made by a generator in stock",
}
# What a dict has and stock's rows of Meta have not.
DICT_ONLY = ["clear", "copy", "fromkeys", "items", "keys", "pop", "popitem", "setdefault", "values"]
ANSWERS = {
	"{{ x.NAME }}": "{{ NAME }}", "{{ x.NAME is defined }}": "False", "{{ x.NAME is undefined }}": "True",
	"{{ x.NAME | default('-') }}": "-", "{{ x | attr('NAME') is defined }}": "False", "{{ x['NAME'] is defined }}": "False",
	"{{ [x] | map(attribute='NAME') | map('default', '-') | first }}": "-", "{% if x.NAME %}yes{% else %}no{% endif %}": "no",
	"{{ [x] | selectattr('NAME', 'defined') | list | length }}": "0",
}  # fmt: skip


def listed(path):
	"""{name: whether it is a method} of a class in the list, its base classes included."""
	bases, methods, values = (part.split() for part in LISTED[path])
	out = {}
	for base in reversed(bases):
		out |= listed(base)
	return out | dict.fromkeys(values, False) | dict.fromkeys(methods, True)


def stand_ins():
	meta = frappe.get_meta("Probe Parent")
	return {
		"frappe.model.meta.Meta": meta,
		"frappe.model.meta.MetaRow:DocField": meta.fields[0],
		"frappe.model.document.Document": frappe.new_doc("Probe Parent"),
		"frappe._core.CallbackManager": frappe.db.after_commit,
		"frappe._core.Database": frappe.db,
		"frappe.get_doc": frappe.get_doc,
		"frappe.frappeclient.FrappeClient": safe_exec.FrappeClient,
	}


def has(obj, name):
	if isinstance(obj, MetaRow):
		return name in obj or (hasattr(dict, name) and name not in DICT_ONLY)
	if hasattr(type(obj), name):
		return True  # without asking a cached property, which may read a DocType the probe site has not
	try:
		return hasattr(obj, name)
	except NotImplementedError:
		return True


@needs_stock
def test_bot03_1c_the_attributes_are_the_ones_in_stocks_source():
	tool = SourceFileLoader("stock_attributes", str(ROOT / "tools" / "stock-attributes")).load_module()
	new = tool.listing(STOCK, ROOT / "python" / "frappe")
	assert new == ATTRIBUTES.read_text(), "run tools/stock-attributes --write"


def test_bot03_1c_every_class_of_core_is_in_the_list():
	ours = {n for n, c in vars(frappe._core).items() if isinstance(c, type) and c.__module__ == "frappe._core"}
	named = {path.rpartition(".")[2] for path in LISTED if path.startswith("frappe._core.")}
	assert ours - named == set(OWN_CLASSES)


@pytest.mark.parametrize("path", ["frappe.model.meta.Meta", "frappe.model.meta.MetaRow:DocField", "frappe.model.document.Document", "frappe._core.CallbackManager", "frappe._core.Database", "frappe.get_doc", "frappe.frappeclient.FrappeClient"])
def test_bot03_1c_a_name_that_stock_has_is_never_read_as_nothing(ctx, path):
	"""Decision 0008: a missing part raises NotImplementedError with its name, and never looks empty. Not
	to `is defined`, `default` and the filters that take a name either."""
	obj = stand_ins()[path]
	jenv = frappe.utils.jinja.get_jenv()
	seen = 0
	for name, method in listed(path).items():
		if has(obj, name):
			continue
		seen += 1
		with pytest.raises(NotImplementedError, match=rf"\.{name} "):
			safe_exec._getattr_for_safe_exec(obj, name)
		refused = not isinstance(obj, (frappe.model.document.Document, frappe.model.meta.Meta, MetaRow))
		allowed = refused or name in safe_exec.EXPRESSION_DOCUMENT_METHODS or not (method or name == "flags")
		with pytest.raises(NotImplementedError if allowed else frappe.DocumentAccessNotAllowedError):
			safe_exec._get_attr_for_eval(obj, name)
		for template in ANSWERS:
			with pytest.raises(NotImplementedError, match=rf"\.{name} "):
				jenv.from_string(template.replace("NAME", name)).render(x=obj)
	assert seen or path in ("frappe._core.CallbackManager", "frappe.model.document.Document")   # these have every name (Document since batch 6b2)


@pytest.mark.parametrize("path", ["frappe.model.meta.Meta", "frappe.model.meta.MetaRow:DocField", "frappe.model.document.Document", "frappe._core.CallbackManager", "frappe.frappeclient.FrappeClient"])
def test_bot03_1c_a_name_that_stock_lacks_too_is_nothing(ctx, path):
	obj = stand_ins()[path]
	jenv = frappe.utils.jinja.get_jenv()
	names = ["no_such_name", "is_submittable_doctype", "pop", *(DICT_ONLY if isinstance(obj, MetaRow) else [])]
	for name in names:
		assert name not in listed(path)
		assert safe_exec._getattr_for_safe_exec(obj, name) is None
		with pytest.raises(AttributeError, match=name):
			safe_exec._get_attr_for_eval(obj, name)
		for template, answer in ANSWERS.items():
			text = jenv.from_string(template.replace("NAME", name)).render(x=obj)
			assert text == answer.replace("NAME", name) or "no such element" in text, template


def test_bot03_1c_a_row_of_meta_is_no_dict_for_a_script(ctx):
	"""Stock's rows are documents: no `row["label"]`, and an expression reads fields only."""
	meta = frappe.get_meta("Probe Parent")
	assert {type(row) for table in ("fields", "permissions", "links") for row in meta.get(table) or []} == {MetaRow}
	row = meta.fields[0]
	assert safe_exec._getattr_for_safe_exec(row, "label") == safe_exec._get_attr_for_eval(row, "label") == "Title"
	with pytest.raises(TypeError, match="'DocField' object is not subscriptable"):
		safe_exec._getitem(row, "label")
	with pytest.raises(frappe.DocumentAccessNotAllowedError):
		safe_exec._get_attr_for_eval(row, "update")
	plain = safe_exec.safer_get_meta("Probe Parent").fields[0]
	assert type(plain) is frappe._dict and safe_exec._getitem(plain, "label") == "Title"


def test_bot03_1c_a_script_cannot_take_a_callback_out_of_the_list(ctx):
	ran = []
	callbacks = frappe.db.after_commit
	callbacks.reset()
	for n in range(3):
		callbacks.add(lambda n=n: ran.append(n))
	assert not hasattr(callbacks, "pop")
	callbacks.truncate(2)
	assert len(callbacks) == 2
	callbacks.run()
	assert ran == [0, 1]


# ---- templates ------------------------------------------------------------------------------------


def test_bot03_1c_print_language_is_put_back_after_an_error(ctx):
	from frappe.translate import print_language

	frappe.local.lang = "en"
	before = frappe.utils.jinja.get_jenv()
	with pytest.raises(ZeroDivisionError), print_language("de"):
		assert frappe.local.lang == "de" and frappe.utils.jinja.get_jenv() is not before
		1 / 0  # noqa: B018
	assert frappe.local.lang == "en" and frappe.utils.jinja.get_jenv() is before


def test_bot03_1c_no_renderer_is_looked_for_on_the_network(ctx, monkeypatch):
	"""Without wkhtmltopdf on the machine a PDF fails; nothing is fetched to make one."""
	import shutil
	import socket

	monkeypatch.setenv("PATH", "/nonexistent")
	monkeypatch.setattr(shutil, "which", lambda *a, **k: None)
	connect = socket.socket.connect

	def only_redis(self, address):
		assert address[1] == int(frappe.conf.redis_cache.rsplit(":", 1)[1]), f"a connection to {address}"
		return connect(self, address)

	monkeypatch.setattr(socket.socket, "connect", only_redis)
	monkeypatch.setattr(frappe.utils, "get_assets_json", lambda: {"print.bundle.css": "/assets/print.css"})
	with pytest.raises((OSError, NotImplementedError, frappe.ValidationError)):
		get_pdf("<p>x</p>")


@pytest.mark.parametrize("fails", ("the images", "the hosts", "the styles"))
def test_bot03_1c_a_pdf_that_fails_leaves_no_temporary_file(ctx, monkeypatch, tmp_path, fails):
	"""`get_pdf` makes the files the program reads (frappe:frappe/utils/pdf.py:116-157): any error removes them."""
	from types import SimpleNamespace

	from frappe.utils import pdf

	header, own = tmp_path / "header.html", tmp_path / "own.jar"
	header.write_text("made for this page")
	own.write_text("the caller's")
	files = lambda: {n for n in os.listdir("/tmp") if n.endswith(".jar")}  # noqa: E731
	seen = []

	def fail(*args):
		seen.append(files())
		raise ZeroDivisionError

	monkeypatch.setattr(pdf, "prepare_header_footer", lambda soup: {"header-html": str(header)})
	monkeypatch.setattr(pdf, "get_print_format_styles", lambda soup: [])
	if fails == "the hosts":
		monkeypatch.setattr(pdf, "_pdf_bypass_proxy_hosts", fail)
	elif fails == "the styles":
		monkeypatch.setattr(pdf, "get_print_format_styles", fail)
	else:
		monkeypatch.setattr(pdf, "inline_private_images", fail)
	frappe.local.request = SimpleNamespace(host="b1c.example", headers={})
	monkeypatch.setattr(frappe.utils, "get_host_name", lambda: "b1c.example:8000")
	frappe.session.sid = "b1c-not-a-real-sid"
	before = files()
	try:
		with pytest.raises(ZeroDivisionError):
			pdf.get_pdf("<p>x</p>", {"footer-html": str(own), "page-size": "A4"})
	finally:
		del frappe.local.request
	assert files() == before
	assert len(seen[0] - before) == (fails != "the styles")  # it was there when the error came
	assert not header.exists() and own.exists()
