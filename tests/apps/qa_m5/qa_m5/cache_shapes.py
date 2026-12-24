"""The values the apps keep in the shared cache, under the apps' own keys and calls, so the bench can
compare them without the apps (BOT-03 batch 1b, decision 0005): each function repeats the caching of
the call site it names, with fixed values where the app reads its tables."""

from datetime import date

import frappe
from frappe.utils.caching import redis_cache

CALLS = []


def fiscal_years(company):
	"""erpnext:erpnext/accounts/utils.py:147-168: the rows of a query run as_dict."""
	years = frappe.cache().hget("fiscal_years", company) or []
	if not years:
		CALLS.append("fiscal_years")
		years = [
			frappe._dict(name="2026", year_start_date=date(2026, 1, 1), year_end_date=date(2026, 12, 31)),
			frappe._dict(name="2025 é", year_start_date=date(2025, 1, 1), year_end_date=date(2025, 12, 31)),
		]
		frappe.cache().hset("fiscal_years", company, years)
	return years


@redis_cache()
def get_payroll_period(from_date, to_date, company):
	"""hrms:hrms/payroll/doctype/payroll_period/payroll_period.py:82-98: one row, or None."""
	CALLS.append("payroll_period")
	if company == "none":
		return None
	return frappe._dict(name="qa1b period", start_date=date(2026, 1, 1), end_date=date(2026, 12, 31))


def holiday_dates(holiday_list, from_date, to_date):
	"""hrms:hrms/payroll/doctype/salary_slip/salary_slip.py:719-749: lists of dates, an empty one too."""
	both = []
	for key, dates in (
		(f"{holiday_list}:{from_date}:{to_date}", [date(2026, 1, 26), date(2026, 12, 25)]),
		(f"half_day:{holiday_list}:{from_date}:{to_date}", []),
	):
		found = frappe.cache().hget("holidays_between_dates", key)
		if found is None:
			CALLS.append(key.split(":")[0])
			found = dates
			frappe.cache().hset("holidays_between_dates", key, found)
		both.append(found)
	return both


def sla_doctypes():
	"""erpnext:erpnext/support/doctype/service_level_agreement/service_level_agreement.py:500-514."""
	active = frappe.cache.get_value("doctypes_with_active_sla")
	if active is None:
		CALLS.append("sla")
		active = frozenset(("Issue", "M5 Order"))
		frappe.cache.set_value("doctypes_with_active_sla", active)
	return active


def exchange_rate(day):
	"""erpnext:erpnext/setup/utils.py's `currency_exchange_rate_*` keys, which
	erpnext:erpnext/accounts/doctype/currency_exchange_settings/currency_exchange_settings.py:47 drops by prefix."""
	key = f"currency_exchange_rate_{day}:USD:EUR"
	rate = frappe.cache().get_value(key)
	if not rate:
		CALLS.append("rate")
		rate = 0.92
		frappe.cache().set_value(key, rate, expires_in_sec=21600)
	return rate


def session_user():
	"""A job that says who it ran as (tools/cross1b, job_run_app)."""
	return frappe.session.user


def use():
	return [
		fiscal_years("qa1b Company"),
		fiscal_years(None),
		get_payroll_period("2026-01-01", "2026-01-31", "qa1b Company"),
		get_payroll_period(date(2026, 1, 1), date(2026, 1, 31), "none"),
		holiday_dates("qa1b List", date(2026, 1, 1), date(2026, 12, 31)),
		sla_doctypes(),
		exchange_rate("2026-01-02"),
	]


def clear():
	"""As the apps clear them: fiscal_year.py:43, payroll_period.py:20, hrms/utils/holiday_list.py:415."""
	frappe.cache().delete_value(["fiscal_years", "bootinfo"])
	get_payroll_period.clear_cache()
	frappe.cache().delete_value("holidays_between_dates")
	frappe.cache.delete_value("doctypes_with_active_sla")
	frappe.cache().delete_keys("currency_exchange_rate_")
