from frappe import _core


class Document:
	"""Base controller. The save sequence is owned by Rust; subclasses supply hooks."""

	def __init__(self, data):
		self.__dict__.update(data)

	def as_dict(self):
		return {key: value for key, value in self.__dict__.items() if not key.startswith("_")}

	def insert(self):
		_core.insert_document(self)
		return self
