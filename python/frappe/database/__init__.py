"""frappe:frappe/database/__init__.py: the database module. Only MariaDB is built; the setup,
bootstrap and DuckDB functions of stock's module are not here yet (DuckDB is BOT-03 batch 2c)."""

from frappe.database.database import savepoint  # noqa: F401


def get_db(socket=None, host=None, user=None, password=None, port=None, cur_db_name=None):
	"""frappe:frappe/database/__init__.py:63-97: mysqlclient unless the site sets
	`use_mysqlclient: 0`, then PyMySQL. The `Database` opens no socket until its first query."""
	import frappe

	conf = frappe.local.conf

	if conf.db_type != "mariadb":
		raise NotImplementedError(f"db_type {conf.db_type!r} is not implemented in RFrappe yet")
	elif conf.get("use_mysqlclient", 1):
		import frappe.database.mariadb.mysqlclient

		return frappe.database.mariadb.mysqlclient.MariaDBDatabase(
			socket, host, user, password, port, cur_db_name
		)
	else:
		import frappe.database.mariadb.database
		from frappe.deprecation_dumpster import deprecation_warning

		deprecation_warning(
			"2026-11-19",
			"v17",
			"The PyMySQL connector (`use_mysqlclient: 0` in site config) is deprecated. "
			"Remove `use_mysqlclient` from site config to use mysqlclient.",
		)

		return frappe.database.mariadb.database.MariaDBDatabase(
			socket, host, user, password, port, cur_db_name
		)
