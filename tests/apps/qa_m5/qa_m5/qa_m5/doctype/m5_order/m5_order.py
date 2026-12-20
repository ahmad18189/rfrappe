from frappe.model.document import Document

from qa_m5.trace import record


def _hook(method):
	def run(self, *args, **kwargs):
		record("controller", self, method)

	run.__name__ = method
	return run


class M5Order(Document):
	# The delete feed is a Comment insert, a second DocType's lifecycle: out of M5's scope.
	no_feed_on_delete = True

	# Step overrides (decision 0002): stock calls each of these through `self`
	# (frappe:frappe/model/document.py:717,725,736 insert; :827,833 _save; :1673-1682 submit, cancel),
	# so a controller may override them. Each records itself, then defers to the framework.

	def check_if_latest(self):
		record("override", self, "check_if_latest")
		return super().check_if_latest()

	def run_before_save_methods(self):
		record("override", self, "run_before_save_methods")
		return super().run_before_save_methods()

	def db_insert(self, *args, **kwargs):
		record("override", self, "db_insert")
		return super().db_insert(*args, **kwargs)

	def submit(self):
		record("override", self, "submit")
		return super().submit()

	def cancel(self):
		record("override", self, "cancel")
		return super().cancel()


for _m in (
	"before_validate", "validate", "before_insert", "after_insert", "before_save", "on_update",
	"before_submit", "on_submit", "before_cancel", "on_cancel", "on_trash", "after_delete",
	"on_change", "before_naming",
):
	setattr(M5Order, _m, _hook(_m))
