"""The request entry point's site context (BOT-05). Routing and responses are not here yet:
`application` fails visibly."""

import frappe
from frappe import _core

_site = None
_sites_path = "."


def get_request_host(request):
	"""frappe:frappe/utils/data.py:2030-2031."""
	return request.host or request.headers.get("Host", "")


def request_site(request):
	"""The server's fixed site, else `X-Frappe-Site-Name`, else the host without its port
	(frappe:frappe/app.py:191). Rust decides."""
	return _core.request_site(_site, request.headers.get("X-Frappe-Site-Name"), get_request_host(request))


def init_request(request):
	"""The context steps of frappe:frappe/app.py:190-202. Maintenance mode, uploads and the rest
	of stock's request setup are not here yet."""
	site = request_site(request)
	try:
		frappe.init(site, sites_path=_sites_path, force=True, is_request=True)
	finally:
		frappe.local.request = request

	assert frappe.local.conf and frappe.local.conf.db_name, "config should be loaded"

	frappe.local.is_ajax = request.headers.get("X-Requested-With") == "XMLHttpRequest"

	frappe.connect(set_admin_as_user=False)
	if frappe.local.conf.maintenance_mode:
		raise NotImplementedError("maintenance mode is not implemented in RFrappe yet")


def application(environ, start_response):
	raise NotImplementedError("RFrappe does not serve requests yet (ARC-03, API)")
