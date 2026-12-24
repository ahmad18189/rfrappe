"""`frappe.integrations.utils` (frappe:frappe/integrations/utils.py): `make_request`, which the requests
of a script go through (BOT-03 batch 1c). The rest of the module is not built.
"""

import frappe
from frappe import _core
from frappe.utils import get_request_session


def make_request(
	method: str,
	url: str,
	auth=None,
	headers=None,
	data=None,
	json=None,
	params=None,
	*,
	session=None,
	timeout=None,
):
	"""frappe:frappe/integrations/utils.py:49-93. The error is caught here, because `log_error` reads
	it from the frame."""
	try:
		return _core.integrations_send(
			session or get_request_session(), method, url, auth, headers, data, json, params, timeout
		)
	except Exception as exc:
		if frappe.flags.integration_request_doc:
			frappe.flags.integration_request_doc.log_error()
		else:
			frappe.log_error()
		raise exc


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise NotImplementedError(f"{__name__}.{name} is not implemented in RFrappe yet")
