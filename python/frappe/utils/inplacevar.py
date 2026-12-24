"""`frappe.utils.inplacevar` (frappe:frappe/utils/inplacevar.py): `x += y` and its kin in a script or
an expression. The decision is Rust's (`safe_inplacevar` in crates/frappe-py/src/safe_exec.rs)."""

from frappe import _core


def protected_inplacevar(op, var, expr):
	"""frappe:frappe/utils/inplacevar.py:112-124."""
	return _core.safe_inplacevar(op, var, expr)
