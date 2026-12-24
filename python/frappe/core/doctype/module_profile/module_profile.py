"""frappe:frappe/core/doctype/module_profile/module_profile.py: a User's save reads the blocked modules of
his Module Profile (user.py:285-296; BOT-03 batch 5e). Reading one needs no code of the controller. Its form
(:24-33) and what a save of one does to its users (:35-70) are not built, and fail visibly."""

from frappe.model.document import Document


def _not_built(name):
	return NotImplementedError(
		f"frappe.core.doctype.module_profile.module_profile.{name} is not implemented in RFrappe yet"
	)


class ModuleProfile(Document):
	def onload(self):
		raise _not_built("ModuleProfile.onload")

	def on_update(self):
		raise _not_built("ModuleProfile.on_update")


def _unbuilt_method(name):
	def method(self, *args, **kwargs):
		raise _not_built(name)

	return method


for _name in (
	"get_permission_log_options",
	"update_all_users",
):
	setattr(ModuleProfile, _name, _unbuilt_method(f"ModuleProfile.{_name}"))


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise _not_built(name)
