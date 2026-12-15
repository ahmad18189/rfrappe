"""Exception classes raised by the Rust core. Names and bases follow the reference."""


class ValidationError(Exception):
	http_status_code = 417


class DuplicateEntryError(NameError):
	http_status_code = 409


class ImplicitCommitError(ValidationError):
	pass


class TooManyWritesError(Exception):
	pass
