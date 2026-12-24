"""`frappe.utils.pdf` (frappe:frappe/utils/pdf.py), in Rust (`rust:pdf`, BOT-03 batch 1c).

`get_pdf` asks the wkhtmltopdf program on PATH, through stock's pdfkit, and fails as stock does when
there is none. The Chrome and PlutoPrint generators are not built; nothing here downloads one.
"""

import contextlib

import pdfkit
import pdfkit.api
from pdfkit.pdfkit import PDFKit as OriginalPDFKit

pdfkit.source.unicode = str  # a name of Python 2 that pdfkit asks for (frappe:frappe/utils/pdf.py:17)

import frappe
from frappe import _, _core
from frappe.core.doctype.file.utils import find_file_by_url  # noqa: F401
from frappe.utils import cstr, scrub_urls  # noqa: F401
from frappe.utils.caching import redis_cache
from frappe.utils.data import get_url  # noqa: F401
from frappe.utils.jinja_globals import bundled_asset, is_rtl  # noqa: F401

PDF_CONTENT_ERRORS = [
	"ContentNotFoundError",
	"ContentOperationNotPermittedError",
	"UnknownContentError",
	"RemoteHostClosedError",
]


class FrappePDFKit(OriginalPDFKit):
	def _find_options_in_meta(self, content):
		"""The document may not choose the program's options in its meta tags
		(frappe:frappe/utils/pdf.py:41-48)."""
		return {}


pdfkit.PDFKit = FrappePDFKit
pdfkit.pdfkit.PDFKit = FrappePDFKit
pdfkit.api.PDFKit = FrappePDFKit


def pdf_header_html(soup, head, content, styles, html_id, css, path=None):
	"""frappe:frappe/utils/pdf.py:57-71."""
	return frappe.render_template(
		path or "templates/print_formats/pdf_header_footer.html",
		{
			"head": head,
			"content": content,
			"styles": styles,
			"html_id": html_id,
			"css": css,
			"lang": frappe.local.lang,
			"layout_direction": "rtl" if is_rtl() else "ltr",
		},
	)


def pdf_body_html(template, args, **kwargs):
	"""frappe:frappe/utils/pdf.py:74-88. The error is caught here, because its line is read from the
	traceback."""
	from frappe.utils.jinja import safe_render_flags

	try:
		with safe_render_flags():
			return template.render(args, filters={"len": len})
	except Exception as e:
		frappe.throw(
			_("Error in print format on line {0}: {1}").format(
				_guess_template_error_line_number(template), str(e)
			),
			exc=frappe.PrintFormatError,
			title=_("Print Format Error"),
		)


def _guess_template_error_line_number(template) -> int | None:
	"""The template's line in the traceback of the current exception (frappe:frappe/utils/pdf.py:91-101)."""
	with contextlib.suppress(Exception):
		import sys
		import traceback

		_, _, tb = sys.exc_info()

		for frame in reversed(traceback.extract_tb(tb)):
			if template.filename in frame.filename:
				return frame.lineno


def pdf_footer_html(soup, head, content, styles, html_id, css, path=None):
	"""frappe:frappe/utils/pdf.py:104-107."""
	return pdf_header_html(
		soup=soup, head=head, content=content, styles=styles, html_id=html_id, css=css, path=path
	)


def get_pdf(html, options=None, output=None, smart_shrinking: bool = False):
	"""Render `html` to PDF (frappe:frappe/utils/pdf.py:110-169).

	:param smart_shrinking: scale content that is wider than the page down to fit it, instead of
	        clipping the overflow.
	"""
	return _core.pdf_get_pdf(html, options, output, smart_shrinking)


def get_chrome_pdf(print_format, html, options, output, pdf_generator=None):
	"""frappe:frappe/utils/pdf.py:195-214: the generator named "chrome" is not built."""
	if pdf_generator != "chrome":
		return
	raise NotImplementedError(
		'the PDF generator "chrome" (frappe:frappe/utils/pdf_generator) is not implemented in RFrappe yet'
	)


def get_plutoprint_pdf(print_format, html, options, output, pdf_generator=None):
	"""frappe:frappe/utils/pdf.py:217-226: the generator named "PlutoPrint" is not built."""
	if pdf_generator != "PlutoPrint":
		return
	raise NotImplementedError(
		'the PDF generator "PlutoPrint" (frappe:frappe/utils/pdf_generator/pluto.py) is not implemented in RFrappe yet'
	)


def get_file_data_from_writer(writer_obj):
	"""frappe:frappe/utils/pdf.py:229-238."""
	return _core.pdf_get_file_data_from_writer(writer_obj)


def _pdf_bypass_proxy_hosts() -> list[str]:
	"""The hosts the program may fetch from: the site's own, and the site config's `domains`
	(frappe:frappe/utils/pdf.py:241-259)."""
	return _core.pdf_bypass_proxy_hosts()


def _hostname(value: str) -> str | None:
	"""frappe:frappe/utils/pdf.py:262-272."""
	return _core.pdf_hostname(value)


def prepare_options(html, options):
	"""frappe:frappe/utils/pdf.py:275-320."""
	return _core.pdf_prepare_options(html, options)


def get_cookie_options():
	"""frappe:frappe/utils/pdf.py:323-337."""
	return _core.pdf_get_cookie_options()


def read_options_from_html(html):
	"""frappe:frappe/utils/pdf.py:340-364."""
	return _core.pdf_read_options_from_html(html)


def get_print_format_styles(soup):
	"""frappe:frappe/utils/pdf.py:367-406."""
	return _core.pdf_get_print_format_styles(soup)


def inline_private_images(html) -> str:
	"""frappe:frappe/utils/pdf.py:409-416."""
	return _core.pdf_inline_private_images(html)


def _get_base64_image(src):
	"""frappe:frappe/utils/pdf.py:419-436. The error is logged here, because the logger reads it from the
	frame. What RFrappe lacks is not hidden in the log."""
	try:
		return _core.pdf_base64_image(src)
	except NotImplementedError:
		raise
	except Exception:
		frappe.logger("pdf").error("Failed to convert inline images to base64", exc_info=True)


def prepare_header_footer(soup):
	"""frappe:frappe/utils/pdf.py:439-484."""
	return _core.pdf_prepare_header_footer(soup)


def cleanup(options):
	"""frappe:frappe/utils/pdf.py:487-490."""
	_core.pdf_cleanup(options)


def toggle_visible_pdf(soup):
	"""frappe:frappe/utils/pdf.py:493-500."""
	_core.pdf_toggle_visible_pdf(soup)


@frappe.whitelist()
@redis_cache(ttl=60 * 60)
def is_wkhtmltopdf_valid():
	"""frappe:frappe/utils/pdf.py:505-510."""
	return _core.pdf_is_wkhtmltopdf_valid()


def get_wkhtmltopdf_version():
	"""frappe:frappe/utils/pdf.py:513-524: "0" when there is no program."""
	return _core.pdf_get_wkhtmltopdf_version()


def pdf_contains_js(file_content: bytes):
	"""frappe:frappe/utils/pdf.py:527-582: whether a PDF holds a script; False for one that cannot be
	decrypted."""
	return _core.pdf_contains_js(file_content)


def get_host_url():
	"""frappe:frappe/utils/pdf.py:585-589."""
	return _core.pdf_get_host_url()


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise NotImplementedError(f"frappe.utils.pdf.{name} is not implemented in RFrappe yet")
