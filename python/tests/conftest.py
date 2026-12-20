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
		cursor.execute(
			f"create table `{db_name}`.`tabProbe Parent`"
			" (name varchar(140) primary key, title varchar(140)) engine=InnoDB"
		)
		cursor.execute(
			f"create table `{db_name}`.`tabProbe Child`"
			" (name varchar(140) primary key, parent varchar(140), note varchar(140)) engine=InnoDB"
		)
	yield SimpleNamespace(name=name, sites_path=str(sites_path), db_name=db_name, driver=request.param)
	with admin.cursor() as cursor:
		cursor.execute(f"drop database `{db_name}`")
	admin.close()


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
	frappe.controllers.clear()
	yield site
	frappe.destroy()
