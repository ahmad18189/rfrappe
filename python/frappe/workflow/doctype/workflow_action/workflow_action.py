"""`frappe.workflow.doctype.workflow_action.workflow_action`
(frappe:frappe/workflow/doctype/workflow_action/workflow_action.py): the controller (no methods in
stock) and `process_workflow_actions`, the `doc_events["*"]` handler, in Rust
(`rust:workflow`). Action emails, the confirmation pages and the list helpers are not built."""

from frappe import _core
from frappe.model.document import Document


class WorkflowAction(Document):
	pass


def process_workflow_actions(doc, state):
	"""workflow_action.py:92-127, without the emails (not built: they fail visibly)."""
	return _core.workflow_process_workflow_actions(doc, state)


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise NotImplementedError(
		f"frappe.workflow.doctype.workflow_action.workflow_action.{name} is not implemented in RFrappe yet"
	)
