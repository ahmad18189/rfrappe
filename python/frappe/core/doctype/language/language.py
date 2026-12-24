"""frappe:frappe/core/doctype/language/language.py: a User's Version names his language by its title, which
reads the Language (BOT-03 batch 5e). Reading one needs no code of the controller. What a save or a rename of
a Language does (:48-73) and the module's functions are not built, and fail visibly."""

from frappe.model.document import Document


def _not_built(name):
	return NotImplementedError(
		f"frappe.core.doctype.language.language.{name} is not implemented in RFrappe yet"
	)


class Language(Document):
	def validate(self):
		raise _not_built("Language.validate")

	def before_rename(self, old, new, merge=False):
		raise _not_built("Language.before_rename")

	def on_update(self):
		raise _not_built("Language.on_update")


def _unbuilt_method(name):
	def method(self, *args, **kwargs):
		raise _not_built(name)

	return method


for _name in (
	"update_user_defaults",
):
	setattr(Language, _name, _unbuilt_method(f"Language.{_name}"))


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise _not_built(name)
