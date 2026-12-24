"""frappe:frappe/modules/__init__.py: the names of `frappe.modules.utils`. `import *` does not carry
its `__getattr__`, so the names that are not built fail visibly here as well."""

from .utils import *  # noqa: F403
from .utils import __getattr__  # noqa: F401
