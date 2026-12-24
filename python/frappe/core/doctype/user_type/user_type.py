"""frappe:frappe/core/doctype/user_type/user_type.py: a User's save reads its User Type (user.py:445-459;
BOT-03 batch 5e). Reading one needs no code of the controller. What a save or a deletion of a User Type does
(:36-190) and the module's functions are not built, and fail visibly."""

from frappe.model.document import Document


def _not_built(name):
	return NotImplementedError(
		f"frappe.core.doctype.user_type.user_type.{name} is not implemented in RFrappe yet"
	)


class UserType(Document):
	def validate(self):
		raise _not_built("UserType.validate")

	def on_update(self):
		raise _not_built("UserType.on_update")

	def on_trash(self):
		raise _not_built("UserType.on_trash")


def _unbuilt_method(name):
	def method(self, *args, **kwargs):
		raise _not_built(name)

	return method


for _name in (
	"add_role_permissions_for_file",
	"add_role_permissions_for_select_doctypes",
	"add_role_permissions_for_user_doctypes",
	"add_select_perm_doctypes",
	"clear_cache",
	"prepare_select_perm_doctypes",
	"remove_permission_for_deleted_doctypes",
	"set_modules",
	"update_modules_in_user",
	"update_roles_in_user",
	"update_users",
):
	setattr(UserType, _name, _unbuilt_method(f"UserType.{_name}"))


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise _not_built(name)
