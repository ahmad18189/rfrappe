"""`frappe.geo.country_info` (frappe:frappe/geo/country_info.py): the country data file, copied
from the pinned reference, and the reader `frappe._` needs for country names. The rest of
stock's module is not here yet."""

import json
import os


def get_all():
	"""frappe:frappe/geo/country_info.py:25-28."""
	with open(os.path.join(os.path.dirname(__file__), "country_info.json")) as local_info:
		all_data = json.loads(local_info.read())
	return all_data
