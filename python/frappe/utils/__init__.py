"""The parts of `frappe.utils` that site context needs (BOT-05). The rest of stock's module is
not here yet; an import of a missing name fails visibly."""

import functools

import frappe
from frappe import _core


def get_sites(sites_path=None):
	"""Folders of the sites path that hold `site_config.json`, symlinks left out, sorted
	(frappe:frappe/utils/__init__.py:815-831). Rust decides; a listing error is stock's own."""
	if not sites_path:
		sites_path = getattr(frappe.local, "sites_path", None) or "."
	try:
		return _core.get_sites(str(sites_path))
	except _core.FileReadError:
		import os

		os.listdir(sites_path)
		raise


@functools.lru_cache
def get_site_name(hostname):
	"""The host up to its first colon (frappe:frappe/utils/__init__.py:700-702)."""
	return _core.request_site(None, None, hostname)


# -- data helpers M5 needs (frappe:frappe/utils/data.py) ----------------------------------------

import datetime  # noqa: E402
from urllib.parse import quote, urljoin  # noqa: E402

DATE_FORMAT = "%Y-%m-%d"
TIME_FORMAT = "%H:%M:%S.%f"
DATETIME_FORMAT = f"{DATE_FORMAT} {TIME_FORMAT}"


def get_system_timezone():
	"""frappe:frappe/utils/data.py:389-391, read from `tabSingles` and kept in
	`frappe.local.system_settings` as stock keeps System Settings."""
	settings = getattr(frappe.local, "system_settings", None)
	if settings is None:
		rows = frappe.db.sql(
			"select `field`, `value` from `tabSingles` where `doctype`=%s", ("System Settings",)
		)
		settings = frappe.local.system_settings = frappe._dict(rows)
	return settings.get("time_zone") or "Asia/Kolkata"


def now_datetime():
	"""frappe:frappe/utils/data.py:372-374."""
	from zoneinfo import ZoneInfo

	return datetime.datetime.now(ZoneInfo(get_system_timezone())).replace(tzinfo=None)


def now():
	"""frappe:frappe/utils/data.py:416-425."""
	if frappe.flags.current_date:
		return getdate(frappe.flags.current_date).strftime(DATE_FORMAT) + " " + now_datetime().strftime(TIME_FORMAT)
	return now_datetime().strftime(DATETIME_FORMAT)


def nowdate():
	return now_datetime().strftime(DATE_FORMAT)


today = nowdate


def nowtime():
	return now_datetime().strftime(TIME_FORMAT)


def is_invalid_date_string(date_string):
	return not isinstance(date_string, str) or (
		(not date_string) or (date_string or "").startswith(("0001-01-01", "0000-00-00"))
	)


def getdate(string_date=None, parse_day_first=False):
	"""frappe:frappe/utils/data.py:119-148 for ISO strings; other formats fail visibly."""
	if not string_date:
		return now_datetime().date()
	if isinstance(string_date, datetime.datetime):
		return string_date.date()
	if isinstance(string_date, datetime.date):
		return string_date
	if is_invalid_date_string(string_date):
		return None
	try:
		return datetime.date.fromisoformat(string_date[:10])
	except ValueError:
		raise NotImplementedError(f"parsing the date {string_date!r} is not built in RFrappe yet") from None


def get_datetime(datetime_str=None):
	"""frappe:frappe/utils/data.py:151-186 for ISO strings; other formats fail visibly."""
	if datetime_str is None:
		return now_datetime()
	if isinstance(datetime_str, datetime.datetime | datetime.timedelta):
		return datetime_str
	if isinstance(datetime_str, list | tuple):
		return datetime.datetime(datetime_str)
	if isinstance(datetime_str, datetime.date):
		return datetime.datetime.combine(datetime_str, datetime.time())
	if is_invalid_date_string(datetime_str):
		return None
	try:
		return datetime.datetime.fromisoformat(datetime_str)
	except ValueError:
		raise NotImplementedError(f"parsing the datetime {datetime_str!r} is not built in RFrappe yet") from None


def flt(s, precision=None, rounding_method=None):
	"""frappe:frappe/utils/data.py:1123-1163; rounding to a precision is not built yet."""
	if s is None:
		return 0.0
	if isinstance(s, str):
		s = s.replace(",", "")
	if precision is not None:
		raise NotImplementedError("flt(precision=...) is not built in RFrappe yet")
	try:
		return float(s)
	except Exception:
		return 0.0


def cint(s, default=0):
	"""frappe:frappe/utils/data.py:1166-1190."""
	if s is None:
		return default
	try:
		return int(s)
	except Exception:
		try:
			return int(float(s))
		except Exception:
			return default


def cstr(s, encoding="utf-8"):
	"""frappe:frappe/utils/data.py:1213-1215 via `as_unicode`."""
	if isinstance(s, str):
		return s
	if s is None:
		return ""
	if isinstance(s, bytes):
		return str(s, encoding, "ignore")
	return str(s)


def cast_fieldtype(fieldtype, value, show_warning=True):
	"""frappe:frappe/utils/data.py:1022-1059 (the warning is not printed)."""
	if fieldtype in ("Currency", "Float", "Percent"):
		return flt(value)
	if fieldtype in ("Int", "Check"):
		return cint(value)
	if fieldtype in ("Data", "Text", "Small Text", "Long Text", "Text Editor", "Select", "Link", "Dynamic Link"):
		return cstr(value)
	if fieldtype == "Date":
		return getdate(value)
	if fieldtype == "Datetime":
		return get_datetime(value)
	if fieldtype == "Time":
		raise NotImplementedError("cast_fieldtype for Time is not built in RFrappe yet")
	return value


def get_url(uri=None, full_address=False, allow_header_override=True):
	"""frappe:frappe/utils/data.py:1967-2030 outside a request."""
	host_name = frappe.local.conf.host_name or frappe.local.conf.hostname
	if uri and (uri.startswith("http://") or uri.startswith("https://")):
		return uri
	if not host_name:
		if getattr(frappe.local, "request", None):
			raise NotImplementedError("get_url inside a request is not built in RFrappe yet")
		if frappe.local.site:
			protocol = "http://"
			if frappe.local.conf.ssl_certificate:
				protocol = "https://"
			elif frappe.local.conf.wildcard:
				domain = frappe.local.conf.wildcard.get("domain")
				if domain and frappe.local.site.endswith(domain) and frappe.local.conf.wildcard.get("ssl_certificate"):
					protocol = "https://"
			host_name = protocol + frappe.local.site
		else:
			raise NotImplementedError("get_url without a site is not built in RFrappe yet")
	if host_name and not host_name.startswith("http://") and not host_name.startswith("https://"):
		host_name = "http://" + host_name
	if not uri and full_address:
		raise NotImplementedError("get_url(full_address=True) is not built in RFrappe yet")
	port = frappe.conf.http_port
	if not port and frappe.conf.developer_mode:
		port = frappe.conf.webserver_port
	if (
		not frappe.conf.restart_supervisor_on_update
		and not frappe.conf.restart_systemd_on_update
		and host_name
		and not _url_contains_port(host_name)
		and port
	):
		host_name = host_name + ":" + str(port)
	return urljoin(host_name, uri) if uri else host_name


def _url_contains_port(url):
	parts = url.split(":")
	return len(parts) > 2


def _quoted(url):
	return cstr(quote(cstr(url).encode("utf-8"), safe=b"~@#$&()*!+=:;,.?/'"))


def get_url_to_form(doctype, name=None):
	"""frappe:frappe/utils/data.py:2141-2152."""
	slug = doctype.lower().replace(" ", "-")
	if not name:
		uri = f"/desk/{_quoted(slug)}"
	else:
		uri = f"/desk/{_quoted(slug)}/{quote(cstr(name), safe='')}"
	return get_url(uri=uri)


def get_link_to_form(doctype, name=None, label=None):
	"""frappe:frappe/utils/data.py:2062-2073."""
	if not label:
		label = name or frappe._(doctype)
	return f"""<a href="{get_url_to_form(doctype, name)}">{label}</a>"""


def bold(text):
	return f"<strong>{text}</strong>"
