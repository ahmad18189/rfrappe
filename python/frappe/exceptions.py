"""Exception classes. Names, bases and messages follow frappe:frappe/exceptions.py."""

from werkzeug.exceptions import NotFound


class SiteNotSpecifiedError(Exception):
	def __init__(self, *args, **kwargs):
		self.message = "Please specify --site sitename"
		super(Exception, self).__init__(self.message)


class ValidationError(Exception):
	http_status_code = 417


class DuplicateEntryError(NameError):
	http_status_code = 409


class IncorrectSitePath(NotFound):
	pass


class ImplicitCommitError(ValidationError):
	pass


class TooManyWritesError(Exception):
	pass
