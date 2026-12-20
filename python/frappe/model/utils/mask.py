"""frappe:frappe/model/utils/mask.py: masking is Rust's (BOT-03 batch 3)."""

from frappe import _core


def mask_field_value(field, val):
	"""frappe:frappe/model/utils/mask.py:6-42."""
	return _core.mask_field_value(field, val)


def mask_pluck_results(result, masked_fields, fields):
	"""frappe:frappe/model/utils/mask.py:45-87."""
	return _core.mask_pluck_results(result, masked_fields, fields)


def mask_dict_results(result, masked_fields):
	"""frappe:frappe/model/utils/mask.py:90-104."""
	return _core.mask_dict_results(result, masked_fields)


def mask_list_results(result, masked_fields, field_index_map):
	"""frappe:frappe/model/utils/mask.py:107-126."""
	return _core.mask_list_results(result, masked_fields, field_index_map)
