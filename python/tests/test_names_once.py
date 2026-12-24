"""A name is defined once. Of two functions registered in `_core` under one name, two `#[pymethods]` of a
class or two `def`s of a class, the last one wins without a word: after a merge, that can be the wrong
one of two versions."""

import ast
import collections
import pathlib
import re
import types

from frappe import _core

ROOT = pathlib.Path(__file__).resolve().parents[2]


def twice(names):
	return sorted(n for n, count in collections.Counter(names).items() if count > 1)


def registered(module):
	"""{module: the names registered twice}: PyO3 writes every name it adds into the module's `__all__`."""
	found = {module.__name__: twice(module.__all__)}
	for value in vars(module).values():
		if isinstance(value, types.ModuleType) and hasattr(value, "__all__"):
			found |= registered(value)
	return found


def pymethods(text):
	"""(class, kind, name in Python) for every method of the `#[pymethods]` blocks of a Rust file, as
	rustfmt writes them."""
	for block in re.finditer(r"^#\[pymethods\]\nimpl(?:<[^>]*>)? (\w+).*?^\}", text, re.M | re.S):
		attrs = ""  # all lines since the method before: its attributes, and the comments
		for line in block[0].splitlines()[2:]:
			fn = re.match(r"    (?:pub(?:\([a-z]+\))? )?fn (\w+)", line)
			if not fn:
				attrs = "" if line == "    }" else attrs if line.lstrip().startswith("//") else attrs + line
				continue
			kind = next((k for k in ("getter", "setter", "deleter") if f"#[{k}" in attrs), "")
			name = re.search(r'\bname = "(\w+)"|#\[[gs]etter\((\w+)\)', attrs)
			plain = re.sub("^(get|set|delete)_", "", fn[1]) if kind else fn[1]
			yield block[1], kind, (name[1] or name[2]) if name else plain
			attrs = ""


def definitions(tree):
	"""(class or None, name) for the plain `def`s in the body of a module or class: not the ones of an `if`
	or `try`, nor what a decorator adds to an earlier one (`x.setter`, `overload`)."""
	for owner in (tree, *(n for n in ast.walk(tree) if isinstance(n, ast.ClassDef))):
		for node in owner.body:
			if isinstance(node, (ast.FunctionDef, ast.AsyncFunctionDef, ast.ClassDef)):
				marks = [ast.unparse(d) for d in node.decorator_list]
				if not any(m.endswith(("overload", ".setter", ".deleter", ".getter", ".register")) for m in marks):
					yield getattr(owner, "name", None), node.name


def test_nothing_is_registered_twice():
	found = registered(_core)
	assert len(_core.__all__) > 500 and "utils" in found, sorted(found)
	assert not {m: names for m, names in found.items() if names}


def test_no_pymethod_twice():
	found = {p.name: list(pymethods(p.read_text())) for p in (ROOT / "crates/frappe-py/src").glob("*.rs")}
	assert len(found["lib.rs"]) > 30
	assert not {f: twice(names) for f, names in found.items() if twice(names)}


def test_no_python_function_twice():
	found = {str(p.relative_to(ROOT)): twice(definitions(ast.parse(p.read_text()))) for p in (ROOT / "python/frappe").rglob("*.py")}
	assert len(found) > 100
	assert not {f: names for f, names in found.items() if names}
