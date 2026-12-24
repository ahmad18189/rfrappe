"""Named by the `jinja` hook as a module: stock takes the plain functions this module defines
(frappe:frappe/utils/jinja.py:252-257), under their attribute names, and drops the rest without a word."""
import functools

from jinja2 import pass_context

import frappe
from frappe.utils import cint, flt  # noqa: F401  imported, not defined here: dropped


def qa1c_plain(x=1):
	return f"plain {x}"


def _qa1c_underscore():
	return "underscore names are taken too"


def guess_mimetype(*args):
	return "hooked"  # the same name as a safe global: the hook wins (jinja.py:37)


@pass_context
def qa1c_ctx(context):
	return f"sees name={context.get('name')}"


@frappe.whitelist()
def qa1c_whitelisted():
	return "whitelisted"


@functools.wraps(cint)
def qa1c_wraps_cint(value):  # __module__ is copied from cint: dropped
	return cint(value)


class Qa1cClass:  # dropped
	pass


qa1c_second_name = qa1c_plain  # taken, under this name as well
qa1c_lambda = lambda: "lambda"  # noqa: E731  taken
qa1c_partial = functools.partial(qa1c_plain, 2)  # dropped
qa1c_builtin = len  # dropped


def qa1c_flag():
	return frappe.flags.in_render_safe_exec
