"""frappe:frappe/website/doctype/website_settings/website_settings.py: the controller as far as loading the Single,
which a permission check on it does (BOT-03 batch 6b2). Saving it and the rest of the module are not built."""

from frappe.model.document import Document


def _not_built(name):
	def method(self, *args, **kwargs):
		raise NotImplementedError(
			f"WebsiteSettings.{name} (frappe:frappe/website/doctype/website_settings/website_settings.py)"
			" is not implemented in RFrappe yet"
		)

	method.__name__ = name
	return method


class WebsiteSettings(Document):
	pass


for _name in (
	"validate",
	"validate_home_page",
	"validate_top_bar_items",
	"validate_footer_items",
	"validate_google_settings",
	"validate_redirects",
	"on_update",
	"clear_cache",
	"get_access_token",
):
	setattr(WebsiteSettings, _name, _not_built(_name))
del _name


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise NotImplementedError(
		f"frappe.website.doctype.website_settings.website_settings.{name} is not implemented in RFrappe yet"
	)
