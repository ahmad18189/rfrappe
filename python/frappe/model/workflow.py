"""`frappe.model.workflow` (frappe:frappe/model/workflow.py): the workflow logic is Rust's
(`rust:workflow`). Transition conditions and expression values (`frappe.safe_eval`), transition
tasks, background submission, bulk approval and emails are not built and fail visibly."""

from __future__ import annotations

from typing import TYPE_CHECKING

import frappe
from frappe import _core

if TYPE_CHECKING:
	from frappe.model.document import Document
	from frappe.workflow.doctype.workflow.workflow import Workflow


class WorkflowStateError(frappe.ValidationError):
	pass


class WorkflowTransitionError(frappe.ValidationError):
	pass


class WorkflowPermissionError(frappe.ValidationError):
	pass


def get_workflow_name(doctype):
	"""workflow.py:35-41."""
	return _core.workflow_get_workflow_name(doctype)


@frappe.whitelist()
def get_transitions(
	doc: Document | str | dict, workflow: Workflow | None = None, raise_exception: bool = False
) -> list[dict]:
	"""workflow.py:44-78."""
	return _core.workflow_get_transitions(doc, workflow, bool(raise_exception))


@frappe.whitelist()
def apply_workflow(doc: Document | str | dict, action: str):
	"""workflow.py:119-122."""
	return _core.workflow_apply_workflow(doc, action)


def run_workflow_transition(doc, action: str):
	"""workflow.py:125-236."""
	return _core.workflow_run_workflow_transition(doc, action)


def validate_workflow(doc):
	"""workflow.py:252-300."""
	return _core.workflow_validate_workflow(doc)


def get_workflow(doctype):
	"""workflow.py:303-304."""
	return _core.workflow_get_workflow(doctype)


def has_approval_access(user, doc, transition):
	"""workflow.py:307-308."""
	return user == "Administrator" or transition.get("allow_self_approval") or user != doc.get("owner")


def get_workflow_state_field(workflow_name):
	"""workflow.py:311-312."""
	return get_workflow_field_value(workflow_name, "workflow_state_field")


def send_email_alert(workflow_name):
	"""workflow.py:315-316."""
	return get_workflow_field_value(workflow_name, "send_email_alert")


def get_workflow_field_value(workflow_name, field):
	"""workflow.py:319-320."""
	return frappe.get_cached_value("Workflow", workflow_name, field)


def set_workflow_state_on_action(doc, workflow_name, action):
	"""workflow.py:446-460."""
	return _core.workflow_set_workflow_state_on_action(doc, workflow_name, action)


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise NotImplementedError(f"frappe.model.workflow.{name} is not implemented in RFrappe yet")
