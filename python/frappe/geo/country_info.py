"""`frappe.geo.country_info` (frappe:frappe/geo/country_info.py): the country data file, copied
from the pinned reference, the reader `frappe._` needs for country names, and `get_country_info`. The rest of
stock's module is not here yet."""

import json
import os

import frappe


def get_country_info(country=None):
	"""frappe:frappe/geo/country_info.py:14-22."""
	data = frappe._dict(get_all().get(country, {}))
	data.setdefault("date_format", "dd-mm-yyyy")
	data.setdefault("time_format", "HH:mm:ss")
	return data


def get_all():
	"""frappe:frappe/geo/country_info.py:25-28."""
	with open(os.path.join(os.path.dirname(__file__), "country_info.json")) as local_info:
		all_data = json.loads(local_info.read())
	return all_data


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise NotImplementedError(f"frappe.geo.country_info.{name} is not implemented in RFrappe yet")
