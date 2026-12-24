"""`frappe.handler` (frappe:frappe/handler.py): `execute_cmd`, which scripts call methods through (BOT-03 batch 1c);
`run_doc_method`, `download_file` and the mimetypes a website user may upload (batch 6b2). The routes themselves are
Rust's (`crates/frappe-py/src/serve.rs`).

A command without a dot names something of this module (`get_attr`), so what the module holds under a name is what
stock's holds under it. `_NOT_BUILT` are the names it lacks."""

import os

import frappe
import frappe.sessions
import frappe.utils
from frappe import _, is_whitelisted, ping  # noqa: F401
from frappe.core.doctype.file.utils import find_file_by_url, get_safe_file_name  # noqa: F401
from frappe.monitor import add_data_to_monitor  # noqa: F401
from frappe.permissions import check_doctype_permission  # noqa: F401
from frappe.utils import cint, get_files_path  # noqa: F401
from frappe.utils.csvutils import build_csv_response  # noqa: F401

ALLOWED_MIMETYPES = (
	"image/png",
	"image/jpeg",
	"image/gif",
	"application/pdf",
	"application/msword",
	"application/vnd.openxmlformats-officedocument.wordprocessingml.document",
	"application/vnd.ms-excel",
	"application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
	"application/vnd.oasis.opendocument.text",
	"application/vnd.oasis.opendocument.spreadsheet",
	"text/plain",
	"video/quicktime",
	"video/mp4",
	"text/csv",
	"audio/mp4",
	"audio/webm",
	"audio/ogg",
)

_NOT_BUILT = (
	"File",
	"Path",
	"Response",
	"TYPE_CHECKING",
	"User",
	"build_response",
	"check_write_permission",
	"deprecated",
	"get_server_script_map",
	"guess_type",
	"handle",
	"login",
	"logout",
	"run_server_script",
	"runserverobj",
	"upload_file",
	"web_logout",
)


def execute_cmd(cmd, from_async=False):
	"""frappe:frappe/handler.py:68-89."""
	if from_async:
		raise NotImplementedError("execute_cmd(from_async=True) is not implemented in RFrappe yet")
	return frappe._core.execute_cmd(cmd)


def is_valid_http_method(method):
	"""frappe:frappe/handler.py:102-113."""
	frappe._core.is_valid_http_method(method)


@frappe.whitelist(allow_guest=True)
def download_file(file_url: str):
	"""A File's content, for whoever may read one of the Files with this URL (frappe:frappe/handler.py:261-277)."""
	file = find_file_by_url(file_url)
	if not file:
		raise frappe.PermissionError

	frappe.local.response.filename = os.path.basename(file_url)
	frappe.local.response.filecontent = file.get_content()
	frappe.local.response.type = "download"


def get_attr(cmd):
	"""frappe:frappe/handler.py:280-293."""
	if "." in cmd:
		return frappe.get_attr(cmd)
	from frappe.deprecation_dumpster import deprecation_warning

	deprecation_warning(
		"unknown",
		"v17",
		f"Calling shorthand for {cmd} is deprecated, please specify full path in RPC call.",
	)
	return globals()[cmd]


def run_doc_method(method, docs=None, dt=None, dn=None, arg=None, args=None):
	"""Run a whitelisted method of a document's controller (frappe:frappe/handler.py:296-358)."""
	frappe._core.handler_run_doc_method(method, docs, dt, dn, arg, args)


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise NotImplementedError(f"{__name__}.{name} is not implemented in RFrappe yet")
