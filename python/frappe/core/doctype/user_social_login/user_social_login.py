"""frappe:frappe/core/doctype/user_social_login/user_social_login.py: a child table of User. Its `validate` (:26-31) is not built."""

from frappe.model.document import Document


class UserSocialLogin(Document):

	def validate(self, *args, **kwargs):
		raise NotImplementedError("UserSocialLogin.validate (frappe:frappe/core/doctype/user_social_login/user_social_login.py) is not implemented in RFrappe yet")
