from frappe.model.document import Document

from qa_m5.doc_methods import DocMethods


class M5Settings(DocMethods, Document):
	no_feed_on_delete = True
