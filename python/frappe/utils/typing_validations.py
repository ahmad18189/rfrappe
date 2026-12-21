"""frappe.utils.typing_validations (frappe:frappe/utils/typing_validations.py): the whitelist's
argument type validation. `transform_parameter_types`, `qualified_name` and `raise_type_error`
are Rust's (crates/frappe-py/src/typing_validations.rs); pydantic's TypeAdapter, which does the
coercion itself, stays here as stock calls it (the pinned pydantic 2.12.5)."""

import sys
from collections.abc import Callable
from functools import lru_cache, wraps
from typing import TYPE_CHECKING, ForwardRef, TypeVar

import frappe
from frappe import _core
from frappe.exceptions import FrappeTypeError  # noqa: F401

if TYPE_CHECKING:
	from pydantic import ConfigDict

SLACK_DICT = {
	bool: (int, bool, float),
}
T = TypeVar("T")
ForwardRefOrStr = ForwardRef | str

# frappe:frappe/utils/typing_validations.py:22-24.
FrappePydanticConfig: "ConfigDict" = {"arbitrary_types_allowed": True}


def is_mock(value) -> bool:
	"""typing_validations.py:27-29."""
	mock = sys.modules.get("unittest.mock")
	return mock is not None and isinstance(value, mock.Mock)


def validate_argument_types(func: Callable, apply_condition: Callable | None = None):
	"""typing_validations.py:31-43."""

	@wraps(func)
	def wrapper(*args, **kwargs):
		"""Validate argument types of whitelisted functions.

		:param args: Function arguments.
		:param kwargs: Function keyword arguments."""

		if apply_condition is None or apply_condition():
			args, kwargs = transform_parameter_types(func, args, kwargs)

		return func(*args, **kwargs)

	return wrapper


def qualified_name(obj) -> str:
	"""typing_validations.py:46-62 (Rust)."""
	return _core.qualified_name(obj)


def raise_type_error(func, arg_name, arg_type, arg_value, current_exception=None):
	"""typing_validations.py:65-81 (Rust)."""
	_core.raise_type_error(func, arg_name, arg_type, arg_value, current_exception)


@lru_cache(maxsize=2048)
def TypeAdapter(type_):
	"""typing_validations.py:84-97: pydantic's adapter with Frappe's config."""
	from pydantic import PydanticUserError
	from pydantic import TypeAdapter as PydanticTypeAdapter

	try:
		return PydanticTypeAdapter(type_, config=FrappePydanticConfig)
	except PydanticUserError as e:
		# Cannot set config for types BaseModel, TypedDict and dataclass
		if e.code == "type-adapter-config-unused":
			return PydanticTypeAdapter(type_)

		raise e


def transform_parameter_types(func: Callable, args: tuple, kwargs: dict):
	"""typing_validations.py:100-182 (Rust)."""
	return _core.transform_parameter_types(func, tuple(args), kwargs)
