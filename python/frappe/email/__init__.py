"""frappe:frappe/email: only the Document Follow controller module (BOT-03 batch 5b) is built. The
package's own helpers (frappe:frappe/email/__init__.py) are not built and fail visibly."""


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise NotImplementedError(f"frappe.email.{name} is not implemented in RFrappe yet")
