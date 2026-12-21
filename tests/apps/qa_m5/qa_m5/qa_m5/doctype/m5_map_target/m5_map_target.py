import frappe
from frappe.model.document import Document

from qa_m5.trace import qa4b_record


class M5MapTarget(Document):
	# The delete feed is a Comment insert, outside these comparisons (as the other qa_m5 DocTypes).
	no_feed_on_delete = True

	# BOT-03 batch 4b (QA M-T9): the mapper calls these on the target, in order.
	def before_mapping(self, source, table_maps):
		qa4b_record(["controller before_mapping", source.name, sorted(table_maps)])

	def after_mapping(self, source):
		qa4b_record(["controller after_mapping", source.name, len(self.items)])
