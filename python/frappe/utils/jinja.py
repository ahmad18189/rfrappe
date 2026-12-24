"""`frappe.utils.jinja` (frappe:frappe/utils/jinja.py), BOT-03 batch 1c, decision 0008.

Jinja2 compiles and renders, as in stock. The steps are Rust's (`crates/frappe-py/src/templates.rs`).
Python keeps what has to be Python: the subclass of Jinja's environment, the two caches a site keeps
for ten minutes, the counter that marks a render as read only, and the frames that catch an error of a
template, because `frappe.get_traceback` reads the exception from them.
"""

import time
from contextlib import contextmanager

import frappe
from frappe import _core
from frappe.utils.caching import site_cache


def get_jenv(*, restrict_globals=None):
	"""frappe:frappe/utils/jinja.py:9-42."""
	return _core.jinja_get_jenv(restrict_globals)


@site_cache(ttl=10 * 60, maxsize=4)
def _get_jenv():
	"""frappe:frappe/utils/jinja.py:45-69. Nothing of one request may be put into it."""
	from jinja2 import DebugUndefined, UndefinedError
	from jinja2.runtime import missing
	from jinja2.sandbox import SandboxedEnvironment

	from frappe.utils.safe_exec import UNSAFE_ATTRIBUTES

	unsafe_attributes = UNSAFE_ATTRIBUTES - {"format", "format_map"}

	class FrappeSandboxedEnvironment(SandboxedEnvironment):
		def is_safe_attribute(self, obj, attr, *args, **kwargs):
			if attr in unsafe_attributes:
				return False

			if _core.safe_is_dict_only(obj, attr):
				return False

			return super().is_safe_attribute(obj, attr, *args, **kwargs)

		def unsafe_undefined(self, obj, attribute):
			if _core.safe_is_dict_only(obj, attribute):
				return self.undefined(obj=obj, name=attribute)
			return super().unsafe_undefined(obj, attribute)

		# A row of Meta is a dict here, and answers None for a name it lacks.
		def getattr(self, obj, attribute):
			value = super().getattr(obj, attribute)
			if value is None and _core.safe_refuse_unbuilt(obj, attribute):
				return self.undefined(obj=obj, name=attribute)
			return value

		def getitem(self, obj, argument):
			value = super().getitem(obj, argument)
			if value is None and _core.safe_refuse_unbuilt(obj, argument):
				return self.undefined(obj=obj, name=argument)
			return value

	class FrappeUndefined(DebugUndefined):
		"""Made for every attribute that an object lacks, before `is defined`, `default` and the `attr`
		filter look at it: an attribute that stock has is refused here (decision 0008)."""

		__slots__ = ()

		def __init__(self, hint=None, obj=missing, name=None, exc=UndefinedError):
			if obj is not missing and hint is None:
				_core.safe_refuse_unbuilt(obj, name)
			super().__init__(hint, obj, name, exc)

	jenv = FrappeSandboxedEnvironment(loader=get_jloader(), undefined=FrappeUndefined, cache_size=32)
	set_filters(jenv)

	return jenv


def get_template(path):
	"""frappe:frappe/utils/jinja.py:72-76."""
	return _core.jinja_get_template(path)


def get_email_from_template(name, args):
	"""frappe:frappe/utils/jinja.py:79-93: the HTML, and the text if there is a file for it."""
	from jinja2 import TemplateNotFound

	args = args or {}
	message = get_template(f"templates/emails/{name}.html").render(args)
	try:
		text_content = get_template(f"templates/emails/{name}.txt").render(args)
	except TemplateNotFound:
		text_content = None

	return (message, text_content)


def validate_template(html, restrict_globals=None):
	"""frappe:frappe/utils/jinja.py:96-108."""
	from jinja2 import TemplateSyntaxError

	if not html:
		return
	jenv = get_jenv(restrict_globals=restrict_globals)
	try:
		jenv.from_string(html)
	except TemplateSyntaxError as e:
		frappe.throw(f"Syntax error in template as line {e.lineno}: {e.message}")


def render_template(template, context=None, is_path=None, safe_render=True, *, restrict_globals=None):
	"""Render a text or a file with Jinja (frappe:frappe/utils/jinja.py:111-158).

	:param template: the template, or the path of one
	:param context: the values the template sees
	:param is_path: `template` is a path, whatever it looks like
	:param safe_render: refuse a template that holds `.__`
	:param restrict_globals: give the template the smaller namespace; None asks the bench's setting
	"""
	if not template:
		return ""

	from jinja2 import TemplateError

	if context is None:
		context = {}

	try:
		compiled_template, is_path = _core.jinja_compile(template, is_path, safe_render, restrict_globals)
	except TemplateError:
		_throw_render_error(frappe._("Jinja Template Error"), template=template)

	from frappe.utils.logger import get_logger

	logger = get_logger("render-template")
	start_time = time.monotonic()
	try:
		with safe_render_flags():
			return compiled_template.render(context)
	except Exception as e:
		_throw_render_error(frappe._("Context Error"), exc=e)
	finally:
		suffix = f" ({template})" if is_path else ""
		logger.debug(f"Rendering time: {time.monotonic() - start_time:.6f} seconds{suffix}")


def _throw_render_error(title, template=None, exc=frappe.ValidationError):
	"""frappe:frappe/utils/jinja.py:161-176."""
	msg = _core.jinja_error_message(title, template, frappe.get_traceback())
	frappe.throw(msg, title=title, exc=exc)


def guess_is_path(template):
	"""frappe:frappe/utils/jinja.py:179-187."""
	return _core.jinja_guess_is_path(template)


def get_jloader():
	"""frappe:frappe/utils/jinja.py:190-193."""
	jloader = _get_jloader()
	frappe.local.jloader = jloader  # apps read it there
	return jloader


@site_cache(ttl=10 * 60, maxsize=8)
def _get_jloader():
	"""frappe:frappe/utils/jinja.py:196-216."""
	return _core.jinja_make_loader()


def set_filters(jenv):
	"""frappe:frappe/utils/jinja.py:219-231."""
	_core.jinja_set_filters(jenv)


def get_jinja_hooks():
	"""Two dicts, methods and filters by name (frappe:frappe/utils/jinja.py:234-269)."""
	return _core.jinja_hooks()


@contextmanager
def safe_render_flags():
	"""Count the renders in progress (frappe:frappe/utils/jinja.py:272-283)."""
	flags = frappe.flags
	if flags.in_render_safe_exec is None:
		flags.in_render_safe_exec = 0

	flags.in_render_safe_exec += 1
	try:
		yield
	finally:
		frappe.flags.in_render_safe_exec -= 1
