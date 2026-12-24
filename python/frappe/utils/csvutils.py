"""`frappe.utils.csvutils` (frappe:frappe/utils/csvutils.py): reading and writing CSV as stock
does, with Python's `csv`; the formula-injection escapes are Rust's."""

import csv
from io import StringIO

from frappe import _core

_u = _core.utils

FORMULA_TRIGGER_CHARS = ("=", "+", "-", "@", "\t", "\r")  # csvutils.py:15


def escape_formula_injection(value):
	"""frappe:frappe/utils/csvutils.py:18-22."""
	return _u.escape_formula_row([value])[0]


def read_csv_content(fcontent, use_sniffer=False, delimiter=None):
	"""frappe:frappe/utils/csvutils.py:71-136."""
	return _u.read_csv_content(fcontent, use_sniffer, delimiter)


def build_csv_response(data, filename):
	"""frappe:frappe/utils/csvutils.py:174-177."""
	return _u.build_csv_response(data, filename)


class UnicodeWriter:
	"""frappe:frappe/utils/csvutils.py:180-190."""

	def __init__(self, encoding="utf-8", quoting=csv.QUOTE_NONNUMERIC):
		self.encoding = encoding
		self.queue = StringIO()
		self.writer = csv.writer(self.queue, quoting=quoting)

	def writerow(self, row):
		self.writer.writerow(_u.escape_formula_row(row))

	def getvalue(self):
		return self.queue.getvalue()
