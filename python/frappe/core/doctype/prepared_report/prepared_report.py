"""frappe:frappe/core/doctype/prepared_report/prepared_report.py: results made in the background, in Rust
(`rust:prepared_report`, BOT-03 batch 5d, decision 0009, E). The rows, the job and the stored file are
stock's, so stock can read a result RFrappe made, and the other way round.

The names below are stock's, and Rust looks them up here when it calls them, so a test or an app that
replaces one is heard."""

import gzip  # noqa: F401
import json  # noqa: F401
import resource  # noqa: F401
from typing import Any

from rq import get_current_job  # noqa: F401
from rq.command import send_stop_job_command  # noqa: F401
from rq.exceptions import InvalidJobOperation  # noqa: F401

import frappe
from frappe import _, _core  # noqa: F401
from frappe.desk.form.load import get_attachments  # noqa: F401
from frappe.desk.query_report import generate_report_result, get_user_facing_error  # noqa: F401
from frappe.model.document import Document
from frappe.monitor import add_data_to_monitor  # noqa: F401
from frappe.utils import add_to_date, now  # noqa: F401
from frappe.utils.background_jobs import enqueue, get_redis_conn  # noqa: F401

# If prepared report runs for longer than this time it's automatically considered as failed
FAILURE_THRESHOLD = 6 * 60 * 60
REPORT_TIMEOUT = 25 * 60


class PreparedReport(Document):
	@property
	def queued_by(self):
		return self.owner

	@property
	def queued_at(self):
		return self.creation

	@staticmethod
	def clear_old_logs(days=30):
		"""prepared_report.py:57-64."""
		_core.prepared_report_clear_old_logs(days)

	def before_insert(self):
		self.status = "Queued"

	def on_trash(self):
		"""prepared_report.py:69-76: remove the job from the queue; if it is running, stop it."""
		_core.prepared_report_on_trash(self)

	def after_insert(self):
		"""prepared_report.py:78-87."""
		_core.prepared_report_after_insert(self)

	def get_prepared_data(self, with_file_name=False):
		"""prepared_report.py:89-104."""
		return _core.prepared_report_get_prepared_data(self, with_file_name)


def generate_report(prepared_report):
	"""prepared_report.py:107-145, the job."""
	_core.prepared_report_generate_report(prepared_report)


def notify_report_status(instance: PreparedReport):
	"""prepared_report.py:148-180."""
	_core.prepared_report_notify_report_status(instance)


def _save_error(instance, error):
	"""prepared_report.py:184-189."""
	_core.prepared_report_save_error(instance, error)


def update_job_id(prepared_report):
	"""prepared_report.py:192-204. Commits."""
	_core.prepared_report_update_job_id(prepared_report)


@frappe.whitelist()
def make_prepared_report(report_name: str, filters: dict[str, Any] | str | list | None = None):
	"""prepared_report.py:208-221."""
	return _core.prepared_report_make_prepared_report(report_name, filters)


@frappe.whitelist()
def stop_prepared_report(report_name: str):
	"""prepared_report.py:225-243."""
	_core.prepared_report_stop_prepared_report(report_name)


def process_filters_for_prepared_report(filters: dict[str, Any] | str) -> str:
	"""prepared_report.py:246-254."""
	return _core.prepared_report_process_filters(filters)


@frappe.whitelist()
def get_reports_in_queued_state(report_name: str, filters: dict[str, Any] | str | list):
	"""prepared_report.py:258-267."""
	return _core.prepared_report_get_reports_in_queued_state(report_name, filters)


def get_last_processed_prepared_report(filters, user, report_name):
	"""prepared_report.py:270-280."""
	return _core.prepared_report_get_last_processed(filters, user, report_name)


def expire_stalled_report():
	"""prepared_report.py:283-313."""
	_core.prepared_report_expire_stalled_report()


@frappe.whitelist()
def delete_prepared_reports(reports: str | list[dict[str, Any]]):
	"""prepared_report.py:317-322."""
	_core.prepared_report_delete_prepared_reports(reports)


def create_json_gz_file(data, dt, dn, report_name):
	"""prepared_report.py:325-346."""
	_core.prepared_report_create_json_gz_file(data, dt, dn, report_name)


@frappe.whitelist()
@frappe.read_only()
def download_attachment(dn: str):
	"""prepared_report.py:351-359."""
	_core.prepared_report_download_attachment(dn)


def get_permission_query_condition(user):
	"""prepared_report.py:362-380."""
	return _core.prepared_report_query_condition(user)


def has_permission(doc, user):
	"""prepared_report.py:383-396."""
	return _core.prepared_report_has_permission(doc, user)


@frappe.whitelist()
def enqueue_json_to_csv_conversion(prepared_report_name: str):
	"""prepared_report.py:400-403."""
	_core.prepared_report_enqueue_json_to_csv_conversion(prepared_report_name)


def _enqueue_json_to_csv_conversion(prepared_report_name: str):
	_core.prepared_report_enqueue_conversion(prepared_report_name)


def convert_json_to_csv(prepared_report_name):
	"""prepared_report.py:410-473, the job."""
	_core.prepared_report_convert_json_to_csv(prepared_report_name)
