"""The Version controller and get_diff (frappe:frappe/core/doctype/version/version.py:13-209): each
is one call into Rust (`rust:version`). `onload` (the HTML diffs of the form view) is not built."""

import json

from frappe import _core
from frappe.model.document import Document


class Version(Document):
	def update_version_info(self, old, new) -> bool:
		return _core.version_update_version_info(self, old, new)

	@staticmethod
	def set_impersonator(data):
		_core.version_set_impersonator(data)

	def set_diff(self, old, new) -> bool:
		return _core.version_update_version_info(self, old, new) if old else False

	def for_insert(self, doc) -> bool:
		return _core.version_update_version_info(self, None, doc)

	def get_data(self):
		return json.loads(self.data)

	def onload(self):
		raise NotImplementedError(
			"Version.onload (HTML diffs) is not built in RFrappe (frappe:frappe/core/doctype/version/version.py:72-91)"
		)


def get_diff(old, new, for_child=False, compare_cancelled=False):
	return _core.version_get_diff(old, new, for_child, compare_cancelled)
