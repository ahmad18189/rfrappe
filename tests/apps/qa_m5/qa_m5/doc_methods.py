"""BOT-03 batch 6b2 (tools/client6b2_corpus.py, tools/p3-serve): document methods a client may call, in the
shapes the three apps have them: none, named, typed and free arguments, one called `args`, one HTTP method only,
open to Guest, one that saves, and one that is not whitelisted."""

import frappe


class DocMethods:
	@frappe.whitelist()
	def qa_plain(self):
		return {"name": self.name, "docstatus": self.docstatus, "user": frappe.session.user}

	@frappe.whitelist()
	def qa_named(self, a, b=None):
		return {"a": a, "b": b, "types": [type(a).__name__, type(b).__name__]}

	@frappe.whitelist()
	def qa_free(self, **kwargs):
		return sorted(kwargs)

	@frappe.whitelist()
	def qa_typed(self, amount: int, note: str | None = None):
		return [amount, type(amount).__name__, note]

	@frappe.whitelist()
	def qa_args(self, args):
		return {"args": args, "type": type(args).__name__}

	@frappe.whitelist(methods=["POST"])
	def qa_post(self):
		return "posted"

	@frappe.whitelist(methods=["GET"])
	def qa_get(self):
		return "got"

	@frappe.whitelist(allow_guest=True)
	def qa_guest(self):
		return f"for {frappe.session.user}"

	def qa_private(self):
		frappe.throw("qa_private ran")

	@frappe.whitelist()
	def qa_save(self, value):
		self.amount = value
		self.save()

	@frappe.whitelist()
	def qa_change(self, field, value):
		self.set(field, value)
		return [field, self.get(field)]

	@frappe.whitelist()
	def qa_rows(self):
		return [["name", "text"], [self.name, 'a "quoted", text'], [1, None]]

	@frappe.whitelist()
	def qa_nothing(self):
		frappe.msgprint("nothing to say")

	@frappe.whitelist()
	def qa_empty(self):
		return []

	@frappe.whitelist()
	def qa_refuse(self):
		frappe.throw("not this one", frappe.PermissionError)

	@staticmethod
	@frappe.whitelist()
	def qa_static():
		return "static"

	@classmethod
	@frappe.whitelist()
	def qa_class(cls):
		return cls.__name__

	@property
	def qa_property(self):
		return "a value, not a method"
