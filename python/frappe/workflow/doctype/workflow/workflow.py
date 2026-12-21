"""The Workflow controller (frappe:frappe/workflow/doctype/workflow/workflow.py:11-141). RFrappe
loads Workflows (`get_cached_doc("Workflow", name)`) but does not save or delete them yet: its
`validate`, `on_update` and `on_trash` (custom field, default states, `clear_cache(doctype=)`) are
not built and fail visibly."""

from frappe.model.document import Document


def _not_built(step):
	raise NotImplementedError(
		f"RFrappe: Workflow.{step} (frappe:frappe/workflow/doctype/workflow/workflow.py:36-45) is not built yet"
	)


class Workflow(Document):
	def validate(self):
		_not_built("validate")

	def on_update(self):
		_not_built("on_update")

	def on_trash(self):
		_not_built("on_trash")
