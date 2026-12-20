"""Refuse a `frappe` that is not RFrappe's when both are installed (ARC-02, decision 0004).

`rfrappe_provider.pth` runs `install()` when the interpreter starts. It puts one finder at the
front of `sys.meta_path` that looks only at `import frappe`: when the package the normal path
search would load is not the one installed beside this file, the import fails with
`DuplicateProviderError`, a `RuntimeError` rather than an `ImportError`, so code that reads
`ImportError` as "frappe is not installed" fails visibly instead. When it is RFrappe's, the finder steps aside and `frappe/__init__.py` makes the
full check in Rust. Nothing else runs at startup: no file is read, so `pip` and other tools in
the environment are not slowed down or blocked.
"""

import os
import sys
from importlib.machinery import PathFinder

OWN = os.path.join(os.path.dirname(os.path.abspath(__file__)), "frappe")


class DuplicateProviderError(RuntimeError):
	"""Another provider of the frappe package would be imported instead of RFrappe."""


class _OnlyRFrappe:
	@staticmethod
	def find_spec(fullname, path=None, target=None):
		if fullname != "frappe":
			return None
		spec = PathFinder.find_spec(fullname, sys.path)
		if spec is None or not spec.submodule_search_locations:
			return None
		found = os.path.realpath(list(spec.submodule_search_locations)[0])
		if found != os.path.realpath(OWN):
			raise DuplicateProviderError(
				"this environment has more than one provider of the frappe package "
				f"(another frappe package is importable at {found}); RFrappe at "
				f"{os.path.realpath(OWN)} must be the only one"
			)
		return None


def install():
	if not any(isinstance(f, _OnlyRFrappe) for f in sys.meta_path):
		sys.meta_path.insert(0, _OnlyRFrappe())
