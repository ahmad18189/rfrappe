import json
import os
import uuid
from types import SimpleNamespace

import pymysql
import pytest

import frappe

ROOT = {
	"host": os.environ.get("DB_HOST", "127.0.0.1"),
	"user": "root",
	"password": os.environ.get("DB_ROOT_PASSWORD", ""),
}
TABLES = ("tabProbe Parent", "tabProbe Child")


DRIVERS = {"mysqlclient": 1, "pymysql": 0}


@pytest.fixture(scope="session", params=list(DRIVERS))
def site(request, tmp_path_factory):
	"""A throwaway site: its own database and a sites directory with its config.

	Every probe runs once per driver: mysqlclient (Frappe 16's default) and PyMySQL
	(`use_mysqlclient: 0`). The harness itself (setup and the observer) always uses PyMySQL.
	"""
	name = "proto.localhost"
	db_name = "rbench_proto_" + uuid.uuid4().hex[:8]
	sites_path = tmp_path_factory.mktemp("sites")
	(sites_path / name).mkdir()
	(sites_path / "apps.txt").write_text("frappe\n")
	(sites_path / name / "site_config.json").write_text(
		json.dumps(
			{
				"db_name": db_name,
				"db_user": ROOT["user"],
				"db_password": ROOT["password"],
				"db_host": ROOT["host"],
				"use_mysqlclient": DRIVERS[request.param],
			}
		)
	)
	admin = pymysql.connect(**ROOT, autocommit=True)
	with admin.cursor() as cursor:
		cursor.execute(f"create database `{db_name}` character set utf8mb4 collate utf8mb4_unicode_ci")
		cursor.execute(f"use `{db_name}`")
		create_site_schema(cursor)
	yield SimpleNamespace(name=name, sites_path=str(sites_path), db_name=db_name, driver=request.param)
	with admin.cursor() as cursor:
		cursor.execute(f"drop database `{db_name}`")
	admin.close()


SCHEMA = os.path.join(os.path.dirname(__file__), "fixtures", "site_schema.sql")
STANDARD = (
	"`name` varchar(140) primary key, `creation` datetime(6), `modified` datetime(6),"
	" `modified_by` varchar(140), `owner` varchar(140), `docstatus` tinyint(4) not null default 0,"
	" `idx` int(11) not null default 0"
)
CHILD = " `parent` varchar(140), `parentfield` varchar(140), `parenttype` varchar(140),"


def create_site_schema(cursor):
	"""The tables the document lifecycle reads and writes, as a stock site has them
	(fixtures/site_schema.sql), and two custom DocTypes named by the user (autoname Prompt):
	Probe Parent (title) and its table Probe Child (note), with no permission rules."""
	with open(SCHEMA) as f:
		for statement in f.read().split(";\n"):
			body = "\n".join(line for line in statement.splitlines() if not line.startswith("--")).strip()
			if body:
				cursor.execute(body)
	cursor.execute(f"create table `tabProbe Parent` ({STANDARD}, `title` varchar(140)) engine=InnoDB")
	cursor.execute(f"create table `tabProbe Child` ({STANDARD},{CHILD} `note` varchar(140)) engine=InnoDB")
	doctype = (
		"insert into `tabDocType` (`name`, `module`, `custom`, `istable`, `autoname`, `naming_rule`, `engine`)"
		" values (%s, 'Core', 1, %s, 'Prompt', 'Set by user', 'InnoDB')"
	)
	cursor.execute(doctype, ("Probe Parent", 0))
	cursor.execute(doctype, ("Probe Child", 1))
	field = (
		"insert into `tabDocField` (`name`, `parent`, `parenttype`, `parentfield`, `idx`, `fieldname`,"
		" `label`, `fieldtype`, `options`) values (%s, %s, 'DocType', 'fields', 1, %s, %s, 'Data', NULL)"
	)
	cursor.execute(field, ("probe-parent-title", "Probe Parent", "title", "Title"))
	cursor.execute(field, ("probe-child-note", "Probe Child", "note", "Note"))
	# Custom DocPerm's DocType row as frappe:frappe/core/doctype/custom_docperm/custom_docperm.json
	# has it (its table is in the schema): the meta loader's set_custom_permissions reads it with
	# frappe.get_all (frappe:frappe/model/meta.py:638-651), which needs its meta.
	cursor.execute(
		"insert into `tabDocType` (`name`, `module`, `autoname`, `naming_rule`, `sort_field`, `sort_order`, `engine`)"
		" values ('Custom DocPerm', 'Core', 'hash', 'Random', 'creation', 'ASC', 'InnoDB')"
	)
	# Deleted Document as frappe:frappe/core/doctype/deleted_document/deleted_document.json has it
	cursor.execute("insert into `tabDocType` (`name`, `module`, `engine`) values ('Deleted Document', 'Core', 'InnoDB')")
	deleted_field = (
		"insert into `tabDocField` (`name`, `parent`, `parenttype`, `parentfield`, `idx`, `fieldname`,"
		" `label`, `fieldtype`, `default`) values (%s, 'Deleted Document', 'DocType', 'fields', %s, %s, %s, %s, %s)"
	)
	for idx, (fieldname, fieldtype, label, default) in enumerate(
		(
			("deleted_name", "Data", "Deleted Name", None),
			("deleted_doctype", "Data", "Deleted DocType", None),
			("column_break_3", "Column Break", None, None),
			("restored", "Check", "Restored", "0"),
			("new_name", "Read Only", "New Name", None),
			("section_break_6", "Section Break", None, None),
			("data", "Code", "Data", None),
		),
		1,
	):
		cursor.execute(deleted_field, (f"deleted-document-{fieldname}", idx, fieldname, label, fieldtype, default))
	# Notification as frappe:frappe/email/doctype/notification/notification.json has it, with the
	# fields run_notifications reads through frappe.get_all (frappe:frappe/model/document.py:1611-1622).
	cursor.execute(
		"insert into `tabDocType` (`name`, `module`, `autoname`, `naming_rule`, `sort_field`, `sort_order`, `engine`)"
		" values ('Notification', 'Email', 'Prompt', 'Set by user', 'creation', 'DESC', 'InnoDB')"
	)
	notification_field = (
		"insert into `tabDocField` (`name`, `parent`, `parenttype`, `parentfield`, `idx`, `fieldname`,"
		" `label`, `fieldtype`, `options`, `default`) values (%s, 'Notification', 'DocType', 'fields', %s, %s, %s, %s, %s, %s)"
	)
	for idx, (fieldname, fieldtype, label, options, default) in enumerate(
		(
			("enabled", "Check", "Enabled", None, "1"),
			("document_type", "Link", "Document Type", "DocType", None),
			("event", "Select", "Send Alert On", None, None),
			("method", "Data", "Trigger Method", None, None),
		),
		1,
	):
		cursor.execute(notification_field, (f"notification-{fieldname}", idx, fieldname, label, fieldtype, options, default))
	cursor.execute(
		"insert into `tabDefaultValue` (`name`, `parent`, `parenttype`, `parentfield`, `defkey`, `defvalue`)"
		" values ('installed-apps', '__global', NULL, NULL, 'installed_apps', '[\"frappe\"]')"
	)


@pytest.fixture
def observer(site):
	"""A second, independent session: what it sees is what is committed."""
	connection = pymysql.connect(**ROOT, database=site.db_name, autocommit=True)

	def query(sql, args=None):
		with connection.cursor() as cursor:
			cursor.execute(sql, args)
			return cursor.fetchall()

	def count(table):
		return query(f"select count(*) from `{table}`")[0][0]

	yield SimpleNamespace(query=query, count=count)
	for table in TABLES:
		query(f"delete from `{table}`")
	connection.close()


@pytest.fixture
def ctx(site, observer):
	"""An initialised, connected context, as a request or job would have."""
	frappe.init(site.name, sites_path=site.sites_path)
	frappe.connect()
	frappe.clear_cache()
	frappe.controllers.clear()
	yield site
	frappe.destroy()
