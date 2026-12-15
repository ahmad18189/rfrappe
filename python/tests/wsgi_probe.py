"""Minimal WSGI app over the prototype, shaped like the reference's request cycle
(frappe:frappe/app.py:97-111, 441-451): init, connect, run, commit on unsafe
methods else roll back, and destroy after the body has been sent."""

import os

from werkzeug.wrappers import Request, Response
from werkzeug.wsgi import ClosingIterator

import frappe

SITE = os.environ["PROBE_SITE"]
SITES_PATH = os.environ["PROBE_SITES_PATH"]


@Request.application
def _app(request):
	frappe.init(SITE, sites_path=SITES_PATH)
	frappe.local.request = request
	if request.path == "/abort":
		os.abort()
	frappe.connect()
	try:
		if request.path == "/insert":
			frappe.get_doc(
				{"doctype": "Probe Parent", "name": request.args["name"], "title": "from http"}
			).insert()
		body = f"{os.getpid()} {frappe.db.connection_id}"
	except Exception:
		frappe.db.rollback()
		raise
	if request.method == "POST":
		frappe.db.commit()
	else:
		frappe.db.rollback()
	return Response(body, mimetype="text/plain")


def application(environ, start_response):
	return ClosingIterator(_app(environ, start_response), frappe.destroy)
