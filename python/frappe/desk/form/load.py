"""frappe:frappe/desk/form/load.py: not built (BOT-03 batch 5c). The module exists because
frappe.desk.form.utils imports it at module level (frappe:frappe/desk/form/utils.py:9-10); every
name fails visibly."""


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise NotImplementedError(f"frappe.desk.form.load.{name} is not implemented in RFrappe yet")
