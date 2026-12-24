"""frappe:frappe/bundler.py: the two template helpers form scripts use, in Rust
(`rust:form_meta`, BOT-03 batch 5c). Building assets is not here."""

from frappe import _core


def scrub_html_template(content):
	"""bundler.py:566-574."""
	return _core.bundler_scrub_html_template(content)


def html_to_js_template(path, content):
	"""bundler.py:577-581."""
	return _core.bundler_html_to_js_template(path, content)


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise NotImplementedError(f"frappe.bundler.{name} is not implemented in RFrappe yet")
