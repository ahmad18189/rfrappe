"""`frappe.integrations`: only `frappe.integrations.utils.make_request` is built (BOT-03 batch 1c)."""


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise NotImplementedError(f"frappe.integrations.{name} is not implemented in RFrappe yet")
