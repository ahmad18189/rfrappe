"""frappe:frappe/desk/utils.py: the CSV text and the file response of an export, and the mail with the
link to a file built in the background, in Rust (`rust:report_export`, BOT-03 batch 5d). The mail needs
`frappe.sendmail`, which is not built. The other helpers are not built."""

from frappe import _core

EXPORTED_REPORT_FOLDER_PATH = "Home/Exported Reports"


def slug(name):
	"""desk/utils.py:32-33."""
	return name.lower().replace(" ", "-")


def pop_csv_params(form_dict):
	"""Pop csv params from form_dict and return them as a dict (desk/utils.py:83-93)."""
	return _core.desk_utils_pop_csv_params(form_dict)


def get_csv_bytes(data: list[list], csv_params: dict) -> bytes:
	"""desk/utils.py:96-113."""
	return _core.desk_utils_get_csv_bytes(data, csv_params)


def apply_csv_decimal_sep(data: list[list], decimal_sep: str) -> list[list]:
	"""desk/utils.py:116-124."""
	return _core.desk_utils_apply_csv_decimal_sep(data, decimal_sep)


def provide_binary_file(filename: str, extension: str, content: bytes) -> None:
	"""desk/utils.py:127-133."""
	_core.desk_utils_provide_binary_file(filename, extension, content)


def send_report_email(
	user_email: str, report_name: str, file_extension: str, content: bytes, attached_to_name: str
):
	"""desk/utils.py:136-167."""
	_core.desk_utils_send_report_email(user_email, report_name, file_extension, content, attached_to_name)


def create_exported_report_folder_if_not_exists():
	"""desk/utils.py:191-202."""
	_core.desk_utils_create_exported_report_folder()


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise NotImplementedError(f"frappe.desk.utils.{name} is not implemented in RFrappe yet")
