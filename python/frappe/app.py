"""`frappe.app.application`, the WSGI entry point gunicorn serves (decision 0001). The request
cycle (frappe:frappe/app.py:91-221,262-292,341-455) is run by Rust (`_core.handle_request`); this
module only adapts it to Werkzeug: the request wrapper and the closing iterator that runs the
after-response callbacks, then `frappe.destroy`, once the body has been sent."""

from werkzeug.wrappers import Request
from werkzeug.wsgi import ClosingIterator

import frappe
from frappe import _core

_site = None
_sites_path = "."


# frappe:frappe/app.py:190-221, run by Rust; bound here under stock's name (tools/bot05_probe.py
# calls it). Rust picks the site from the Host and binds it (ARC-01): no Python copy is kept.
init_request = _core.init_request

_handle = Request.application(_core.handle_request)


def application(environ, start_response):
	"""frappe:frappe/app.py:91-111. Stock's request cycle always returns a response; RFrappe's
	refuses visibly on a path it has not built (NotImplementedError, gunicorn's own 500). Then
	no body is sent, so the closing iterator never runs: `frappe.destroy` runs here instead, so
	the request's database connection is closed as after any other request (ARC-03)."""
	try:
		body = _handle(environ, start_response)
	except BaseException:
		frappe.destroy()
		raise
	return ClosingIterator(body, _after_response)


def _after_response():
	"""One callback, so that whatever stops the after-response functions still leaves the request's
	connection closed (decision 0007, C; ARC-03)."""
	try:
		_core.after_response()
	finally:
		frappe.destroy()


def serve(*args, **kwargs):
	raise NotImplementedError("bench serve (the development server) is not implemented in RFrappe yet")
