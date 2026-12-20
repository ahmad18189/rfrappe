"""frappe:frappe/model/qb_query.py: `DatabaseQuery`, the query `frappe.get_list` and
`frappe.get_all` run, is Rust's (decision 0006); it builds its query through the query engine."""

from frappe import _core

DatabaseQuery = _core.DatabaseQuery
