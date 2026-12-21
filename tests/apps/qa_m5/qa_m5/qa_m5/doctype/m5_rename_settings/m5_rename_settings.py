from frappe.model.document import Document


class M5RenameSettings(Document):
	# The delete feed is a Comment insert, outside these comparisons (as the other qa_m5 DocTypes).
	no_feed_on_delete = True
