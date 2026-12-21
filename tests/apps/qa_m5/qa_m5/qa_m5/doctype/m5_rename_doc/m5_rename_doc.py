import frappe
from frappe.model.document import Document

from qa_m5.trace import qa4b_record


class M5RenameDoc(Document):
	# The delete feed is a Comment insert, outside these comparisons (as the other qa_m5 DocTypes).
	no_feed_on_delete = True

	# BOT-03 batch 4b (QA R-T6): before_rename returns a str for "tx-" names, a dict for "dx-"
	# and "bx-" names (for "bx-" the doc_events hook returns a dict too), None otherwise;
	# after_rename records its arguments.
	def before_rename(self, old, new, merge=False):
		qa4b_record(["controller before_rename", old, new, merge])
		if new.startswith("tx-"):
			return new + "-t"
		if new.startswith(("dx-", "bx-")):
			return {"new": new + "-d"}

	def after_rename(self, old, new, merge=False):
		qa4b_record(["controller after_rename", old, new, merge, bool(getattr(self, "_local", None))])
