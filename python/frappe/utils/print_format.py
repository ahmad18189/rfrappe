"""`frappe.utils.print_format` (frappe:frappe/utils/print_format.py): the first half of `download_pdf`
(BOT-03 batch 1c). Making the page needs `frappe.get_print`, which is not built, and so does the rest."""

from typing import Literal

import frappe
from frappe.model.document import Document
from frappe.www.printview import validate_print_permission


@frappe.whitelist(allow_guest=True)
def download_pdf(
	doctype: str,
	name: str,
	format: str | None = None,
	doc: Document | None = None,
	no_letterhead: bool | int = 0,
	language: str | None = None,
	letterhead: str | None = None,
	pdf_generator: Literal["wkhtmltopdf", "chrome", "PlutoPrint", "Typst", "WeasyPrint"] | None = None,
	style: str | None = None,
	settings: str | None = None,
):
	"""frappe:frappe/utils/print_format.py:402-435: the document and the right to print it."""
	doc = doc or frappe.get_doc(doctype, name)
	validate_print_permission(doc)
	raise NotImplementedError(
		"frappe.utils.print_format.download_pdf: rendering the document needs frappe.get_print, the print view "
		"(frappe:frappe/www/printview.py) and the website router, which are not implemented in RFrappe yet"
	)


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise NotImplementedError(f"frappe.utils.print_format.{name} is not implemented in RFrappe yet")
