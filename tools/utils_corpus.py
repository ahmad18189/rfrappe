"""The utils-diff corpus (BOT-03 batch 1a): every call run under stock Frappe and under RFrappe.

Three sources, merged per function:
  (a) argument shapes of the call sites in ERPNext, CRM and HRMS (`utils_corpus_apps.SHAPES`);
  (b) edge cases from stock's own code paths (`EDGES` below): None, "", 0, str against numbers,
      dates, datetimes and strings, negatives, rounding halves, number formats, time zones;
  (c) inputs of stock's tests (frappe/tests/test_utils.py and siblings), folded into (a).

Each source is the text between the parentheses of a call, evaluated with `datetime`, `Decimal`
and `frappe` in scope. `PROPS` names functions whose result is random or holds an address: they are
compared by the property expression given (on `r`, the result). `AFTER` names functions compared
by a state they leave (an expression evaluated after the call). Every call runs with the clock
frozen (see utils_diff_worker.py).
"""

# Listed in batch 1a but left for a later batch; the import check reports them apart.
DEFERRED = {
	"frappe.utils.get_html_for_route": "renders a website route through frappe.website.serve (frappe:frappe/utils/__init__.py:1060)",
}

# Names outside batch 1a that the batch's names stand on, run as part of the corpus.
EXTRA_NAMES = ["frappe.cstr", "frappe.bold", "frappe.as_unicode", "frappe._", "frappe.utils.data.cast_fieldtype"]

# Batch 1b's functions without a database, compared here with edge cases (db-diff has the rest).
EXTRA_NAMES += [
	"frappe.utils.markdown", "frappe.utils.is_html", "frappe.utils.has_html_tags", "frappe.utils.encode", "frappe.utils.format_timedelta",
	"frappe.utils.get_currency_precision", "frappe.utils.html_utils.unescape_html", "frappe.utils.xlsxutils.handle_html",
	"frappe.utils.xlsxutils.get_sanitized_sheet_name", "frappe.core.utils.html2text",
]

# Calls not repeated for the warm query count.
NO_REPEAT = set()

MODULE = {
	"cstr": "frappe",
	"bold": "frappe",
	"as_unicode": "frappe",
	"_": "frappe",
	"cast_fieldtype": "frappe.utils.data",
	"NUMBER_FORMAT_MAP": "frappe.utils.number_format",
	"clean_html": "frappe.utils.html_utils",
	"get_icon_html": "frappe.utils.html_utils",
	"get_period": "frappe.utils.dateutils",
	"get_period_ending": "frappe.utils.dateutils",
	"parse_date": "frappe.utils.dateutils",
	"get_from_date_from_timespan": "frappe.utils.dateutils",
	"read_csv_content": "frappe.utils.csvutils",
	"build_csv_response": "frappe.utils.csvutils",
	"UnicodeWriter": "frappe.utils.csvutils",
	"NumberFormat.from_string": "frappe.utils.number_format",
	"site_cache": "frappe.utils.caching",
	"deprecated": "frappe.utils.deprecations",
	"redis_cache": "frappe.utils.caching",
	"format_value": "frappe.utils.formatters",
	"unescape_html": "frappe.utils.html_utils",
	"handle_html": "frappe.utils.xlsxutils",
	"get_sanitized_sheet_name": "frappe.utils.xlsxutils",
	"html2text": "frappe.core.utils",
}

D = "datetime.date"
DT = "datetime.datetime"

EDGES = {
	"getdate": [
		"",
		"None",
		"''",
		"0",
		"5",
		"'0000-00-00'",
		"'0001-01-01'",
		"'2024-02-30'",
		"'not a date'",
		"'31-12-2024'",
		"'12-31-2024'",
		"'01-02-2024', parse_day_first=True",
		"'01-02-2024'",
		"'2024-03-01 10:00:00'",
		"'2024-03-01T10:00:00+05:30'",
		"'20240301'",
		"'March 5, 2024'",
		f"{D}(2024, 1, 1)",
		f"{DT}(2024, 1, 1, 23, 59)",
		"[2024, 1, 1]",
	],
	"get_datetime": [
		"",
		"None",
		"''",
		"'2024-03-01'",
		"'2024-03-01 10:00:00.123456'",
		"'2024-03-01 25:00:00'",
		"'01/02/2024 10:00'",
		"'garbage'",
		"datetime.timedelta(hours=5)",
		f"{D}(2024, 2, 29)",
		"(2024, 1, 1)",
		"0",
	],
	"add_to_date": [
		"None, days=1",
		"'2024-01-31', months=1",
		"'2024-01-31 10:00:00', hours=5",
		f"{D}(2024, 1, 31), months=1, as_string=True",
		f"{D}(2024, 1, 31), hours=1",
		f"{DT}(2024, 1, 31, 10), minutes=-90, as_string=True",
		"'2024-02-29', years=1",
		"'2024-02-29', years=-1, as_datetime=True",
		"'', days=1",
		"'bad', days=1",
		f"{D}(9999, 12, 31), days=1",
		f"{D}(2024, 1, 1), weeks=2, seconds=30",
		f"{D}(2024, 1, 1), months=1.5",
		f"{D}(2024, 1, 1), days=1.5",
	],
	"add_days": ["'2024-12-31', 1", "None, 1", f"{D}(1, 1, 1), -1", "'2024-03-01', '1'"],
	"add_months": ["'2024-08-31', 6", f"{DT}(2024, 1, 31, 8), 1", "'2024-01-31', -13"],
	"add_years": ["'2024-02-29', 4", "'2024-02-29', 1", f"{D}(9999, 1, 1), 1"],
	"date_diff": ["'2024-03-01', '2024-02-01'", "'2024-01-01', '2024-03-01'", "None, '2024-01-01'", "'', '2024-01-01'"],
	"days_diff": [f"{DT}(2024, 3, 1, 23), {D}(2024, 3, 1)", "'2024-03-01 10:00', '2024-02-28 23:00'"],
	"month_diff": ["'2024-03-31', '2024-01-01'", "'2024-01-01', '2024-03-31'", "None, None", "'', '2024-01-01'"],
	"time_diff": ["'2024-03-01 10:00', '2024-03-01 08:30'", f"{D}(2024, 3, 2), {D}(2024, 3, 1)", "'2024-03-01', None"],
	"time_diff_in_seconds": ["'2024-03-01 10:00:00.5', '2024-03-01 08:30'", "'2024-03-01', '2024-03-02'"],
	"time_diff_in_hours": ["'2024-03-01 10:00:01', '2024-03-01 08:30'", "'2024-03-01 10:20', '2024-03-01 10:00'", "'2024-03-01', '2024-03-04 07:13:13'"],
	"now": [""],
	"nowdate": [""],
	"today": [""],
	"nowtime": [""],
	"now_datetime": [""],
	"get_timestamp": ["", "'2024-03-01'", f"{D}(1970, 1, 2)"],
	"get_system_timezone": [""],
	"convert_utc_to_system_timezone": [f"{DT}(2024, 3, 1, 10)", f"{DT}(2024, 3, 1, 10, tzinfo=datetime.timezone.utc)", f"{DT}(2024, 7, 1, 23, 59, 59)"],
	"get_first_day": ["'0001-01-01'", "'0001-01-01', 2**70", "'2024-02-15'", "'2024-12-15', 0, 1", "'2024-01-15', 0, -1", "'2024-01-15', 1, 13", "'2024-03-15', d_months=1.0", "'2024-03-15', as_str=True", "None", f"{D}(9999, 12, 1), 0, 1", "'2024-02-15', 2**63 - 1", "'2024-02-15', 0, 2**63 - 1", "'2024-02-15', 0, -2**63", "'2024-02-15', 2**31", "'2024-02-15', 0, 10**30"],
	"get_last_day": ["'0001-01-01'", "'2024-02-15'", "'2023-02-15'", f"{DT}(2024, 12, 31, 23)", "'2024-12-01'"],
	"is_last_day_of_the_month": ["'2024-02-29'", "'2024-02-28'", "'2023-02-28'"],
	"get_quarter_start": ["'0001-01-01'", "", "'2024-08-09'", "'2024-12-31', True", "'2024-01-01'"],
	"get_quarter_ending": ["'0001-01-01'", "", "'2024-08-09'", "'2024-12-31', as_str=True", "'2024-03-31'"],
	"get_year_start": ["'0001-01-01'", "'2024-08-09'", "'2024-08-09', True"],
	"get_year_ending": ["'0001-01-01'", "", "'2024-08-09'", "'2024-08-09', as_str=True", f"{D}(9999, 6, 1)"],
	"get_first_day_of_week": ["'0001-01-01'", "'2024-03-01'", "'2024-03-03'", "'2024-03-02', as_str=True", f"{D}(1, 1, 1)"],
	"get_time": ["'10:30'", "'10:30:15.25'", "'25:00:00'", "'1 day, 10:00:00'", "'2 days, 1:02:03'", "datetime.timedelta(hours=26, seconds=5)", f"{DT}(2024, 1, 1, 9, 5)", "datetime.time(1, 2)", "'10 am'", "'not a time'", "''", "5"],
	"get_datetime_str": ["'2024-03-01'", f"{D}(2024, 3, 1)", f"{DT}(2024, 3, 1, 10, 5, 7, 12)", "None"],
	"get_date_str": ["'2024-03-01 10:00'", f"{DT}(2024, 3, 1, 10)", "''"],
	"to_timedelta": ["'10:30:15'", "'10:30:15.5'", "datetime.time(1, 2, 3, 4)", "datetime.timedelta(1)", "5", "None", "'bad'"],
	"format_date": ["", "None", "'2024-03-01'", "'2024-03-01', 'dd-mm-yyyy'", "'2024-03-01', 'mm/dd/yyyy'", "'2024-03-01', 'dd.MM.Y'", "'2024-03-01', 'd MMMM yyyy'", "'2024-03-01', 'q'", f"{DT}(2024, 3, 1, 10)", "'01-02-2024', None, True", "'garbage'"],
	"formatdate": ["'2024-03-01'", "'2024-12-25', 'dd-mm-yyyy'"],
	"format_time": ["", "'10:30:15'", "'10:30:15', 'HH:mm'", "'22:05', 'hh:mm a'", f"{DT}(2024, 3, 1, 10, 5)", "datetime.timedelta(hours=10)", "'10:30', 'bad{'"],
	"format_datetime": ["", "None", "'2024-03-01 10:30:15'", "'2024-03-01 10:30:15', 'dd-MM-yyyy HH:mm'", f"{D}(2024, 3, 1)", "'2024-03-01', 'yyyy'"],
	"format_duration": ["0", "59", "3600", "86400", "90061", "-12885", "12885, True", "'12885'", "1.9", "None", "'abc'", "10**12"],
	"get_weekdays": [""],
	"get_weekday": ["", "None", "'2024-03-01'", f"{D}(2024, 3, 3)", f"{DT}(2024, 3, 4, 1)"],
	"get_timespan_date_range": [repr(t) for t in [
		"last 7 days", "last 14 days", "last 30 days", "last 90 days", "last week", "last month",
		"last quarter", "last 6 months", "last year", "yesterday", "today", "tomorrow", "this week",
		"this month", "this quarter", "this year", "next 7 days", "next 14 days", "next 30 days",
		"next week", "next month", "next quarter", "next 6 months", "next year", "Last Week", "",
	]] + ["None"],
	"global_date_format": ["'2024-03-01'", "'2024-03-01', 'short'", "'2024-03-01', 'medium'", "'2024-03-01', 'full'"],
	"pretty_date": ["''", "None", "'2026-12-20 10:29:00'", "'2026-12-18 10:30:00'", "'2026-12-20 12:30:00'", "'2026-12-20 10:30:00', True", f"{DT}(2025, 1, 1)", "'2026-12-20'"],
	"guess_date_format": ["'2024-03-01'", "'01/03/2024'", "'03/31/2024'", "'31.03.24'", "'01-Mar-2024'", "'1 March 2024'", "'10:30'", "'10:30:15.123'", "'10:30 PM'", "'2024-03-01 10:30'", "'2024-03-01 10:30:15.1'", "'  2024-03-01  '", "'garbage'", "''", "'2024-13-01'"],
	"parse_date": ["'2024-03-01'", "'01-03-2024'", "'03/31/2024'", "'01-Mar-2024'", "'31.03.24'", "'2024-03-01 10:00'", "'garbage'", "''"],
	"get_from_date_from_timespan": ["'2024-03-31', 'Last Week'", "'2024-03-31', 'Last Month'", "'2024-03-31', 'Last Quarter'", "'2024-03-31', 'Last Year'", "'2024-03-31', 'All Time'", f"{D}(2024, 3, 31), 'Last Month'", "'2024-03-31', 'Other'"],
	"get_period": ["'2024-03-01'", "'2024-03-01', 'Daily'", "'2024-03-01', 'Weekly'", "'2024-08-01', 'Quarterly'", "'2024-03-01', 'Yearly'", "'2024-03-01', 'Hourly'"],
	"get_period_ending": ["'2024-03-01', 'Daily'", "'2024-03-01', 'Weekly'", "'2024-03-01', 'Monthly'", "'2024-03-01', 'Quarterly'", "'2024-03-01', 'Yearly'", "'2024-03-01', 'Other'", "'9999-12-01', 'Daily'"],
	"cast": ["'Float', '1,234.5'", "'Int', 'true'", "'Check', 'false'", "'Int', '3.9'", "'Data', None", "'Data', b'abc'", "'Date', None", "'Date', '2024-03-01'", "'Datetime', ''", "'Datetime', '2024-03-01 10:00'", "'Time', '10:30'", "'Time', None", "'Time', '1 day, 10:00:00'", "'Time', 'bad'", "'Link', 5", "'Unknown', 5", "None, 5"],
	# numbers
	"flt": ["None", "''", "'abc'", "'1,234.567'", "'1e3'", "' 12 '", "True", "0.1 + 0.2, 2", "2.675, 2", "1.005, 2", "-2.5, 0", "2.5, 0", "3.5, 0", "'43.5', 0", "'42.5', 0", "0.125, 2", "0.375, 2", "1234.5, -2", "1e308, 2", "float('inf'), 2", "float('nan')", "2.5, 0, rounding_method='Banker\\'s Rounding'", "3.5, 0, rounding_method='Banker\\'s Rounding'", "-0.5, 0, rounding_method='Banker\\'s Rounding'", "2.5, 0, rounding_method='Commercial Rounding'", "-2.5, 0, rounding_method='Commercial Rounding'", "1.005, 2, 'Commercial Rounding'", "1e17 + 0.5, 0, 'Commercial Rounding'", "2.5, 0, 'Wrong Method'", "Decimal('2.675'), 2", "[1]", "'5', '2'", "10.5555, 3", "12345678.125, 2", "0.0001234, 6", "-0.0001, 2", "5.5, 65536", "5, 65536", "5.5, 65536, 'Banker\\'s Rounding'", "5.5, -400, 'Banker\\'s Rounding'", "-5.5, 400, 'Banker\\'s Rounding'", "5.5, 65536, 'Banker\\'s Rounding (legacy)'", "5.5, -400, 'Banker\\'s Rounding (legacy)'", "-5.5, 400, 'Banker\\'s Rounding (legacy)'", "5.5, 65536, 'Commercial Rounding'", "5.5, -400, 'Commercial Rounding'", "-5.5, 400, 'Commercial Rounding'"],
	"cint": ["None", "''", "'abc'", "'12'", "'12.9'", "'-12.9'", "12.9", "-0.5", "True", "'1e3'", "' 7 '", "None, 5", "'x', 5", "'99999999999999999999'", "Decimal('3.7')", "[1]", "float('inf')", "float('nan')"],
	"floor": ["29.45", "-29.45", "'29.45'", "None", "'abc'", "Decimal('29.45')", "float('inf')", "10**20"],
	"ceil": ["29.45", "-29.45", "'29.45'", "None", "Decimal('29.45')", "float('nan')", "1e20"],
	"rounded": ["2.5", "3.5", "2.5, 0", "1.255, 2", "-1.255, 2", "5", "5, 2", "0", "0.0, 2", "123.456, -1", "2.5, 0, 'Banker\\'s Rounding'", "1.0049999, 2, 'Banker\\'s Rounding'", "1.005, 2, 'Commercial Rounding'", "0.5, '0'", "2.5, 0, 'x'", "None", "'2.5'", "float('inf')", "1e16 + 1, 0, 'Commercial Rounding'", "5.5, 65536", "5, 65536", "5.5, 65536, 'Banker\\'s Rounding'", "5.5, -400, 'Banker\\'s Rounding'", "-5.5, 400, 'Banker\\'s Rounding'", "5.5, 65536, 'Banker\\'s Rounding (legacy)'", "5.5, -400, 'Banker\\'s Rounding (legacy)'", "-5.5, 400, 'Banker\\'s Rounding (legacy)'", "5.5, 65536, 'Commercial Rounding'", "5.5, -400, 'Commercial Rounding'", "-5.5, 400, 'Commercial Rounding'"],
	"safe_div": ["10, 3", "10, 0", "10, 0.0", "1, 3, 4", "'10', 4", "10, 3, None", "Decimal('10'), 4", "-7, 2, 0"],
	"sbool": ["'true'", "'True'", "'1'", "'false'", "'0'", "'yes'", "None", "1", "'{}'", "b'true'"],
	"fmt_money": ["None", "0", "0.0", "''", "'abc'", "1234.5", "-1234.5", "1234567.891", "-0.001", "0.005, 2", "1234.5, 0", "1234.5, 3", "1234.5678, 3", "1234.5, 4", "1234.5, 3, 'KWD'", "1234.5, 3, 'INR'", "1234.5, 3, 'NOPE'", "1234.5, None, 'USD'", "1234.5, 2, 'INR'", "100, 2, 'EUR'", "100, 0, 'JPY'", "'1,000.50', 2, 'USD'", "1234.5, format='#.###,##'", "1234567.5, format='#,##,###.##'", "1234567.5, format='# ###.##'", "1234567.5, format=\"#'###.##\"", "1234567.5, format='#, ###.##'", "1234567.5, format='#.###'", "1234567.5, format='#,###'", "1234567.5, format='#.########'", "1234567.5, format='#,###.###'", "1234567.5, 2, format='#,##,###.##'", "1234.5, format='bad'", "1e16", "1e22", "float('inf')", "True", "Decimal('1.5')", "12.0, 2", "0.1, 5", "1/3, 6", "1234.5, 65536", "1234.5, 65536, format='#,###'", "-1234.5, 100000, 'USD', '#.###'", "float('inf'), 65536, format='#,###'"],
	"in_words": ["0", "1", "21", "105", "1234567", "1234567, False", "'15'", "15.9", "-5", "10**30"],
	"money_in_words": ["0", "0.5", "1", "1234.56", "1234.56, 'USD'", "1234.56, 'USD', 'Cents'", "1234.5, 'KWD'", "1234, 'JPY'", "1234.5, 'DZD'", "1234.5, 'INR'", "-1", "'Fail'", "None", "'12.34'", "1e15, 'USD'", "0.001, 'USD'", "12.345, 'NOPE'"],
	"round_based_on_smallest_currency_fraction": ["12.34, 'USD'", "12.345, 'USD'", "12.3, 'INR'", "12.5, 'INR'", "12.04, 'EUR', 2", "12.34, 'NOPE'", "12.341, 'USD', 3"],
	"format_duration_hide": [],
	# text
	"escape_html": ["''", "None", "5", "'<a href=\"x\">Tom & Jerry\\'s</a>'"],
	"strip_html": ["''", "'<p>a</p><!-- c -->b'", "'<!--\\nx-->y'", "'a < b > c'", "'<<b>>'", "'no tags'", "None"],
	"strip_html_tags": ["''", "'<p>a</p><br/>b'", "'a < b'", "None"],
	"strip": ["None", "''", "'  x  '", "',a,'", "',a,', ','", "'\\ufeff x \\u200b'", "'\\x1cx\\x1f'", "'abc', ''"],
	"get_string_between": ["'[', 'a[b]c', ']'", "'x', '', 'y'", "'(', 'a(b)c', ')'", "'<', 'abc', '>'", "'a', None, 'b'"],
	"comma_or": ["[]", "['a']", "['a', 'b']", "['a', 'b', 'c']", "('a', 1, None)", "['a', 'b'], False", "'abc'", "None"],
	"comma_and": ["[]", "['a']", "['a', 'b']", "['a', 'b', 'c']", "['a', 'b', 'c'], add_quotes=False", "{'a'}"],
	"comma_sep": ["['a', 'b', 'c'], '{0} / {1}'", "['a', 'b'], '{0} - {1}', False", "['a'], '{0}{1}'", "'s', '{0}'"],
	"new_line_sep": ["[]", "['', 'Paid', 'Unpaid']", "['a']", "('a', 2)", "'x'"],
	"filter_strip_join": ["['a ', None, ' b', '', 0, 'c'], ', '", "[], '-'", "[1, 2], None"],
	"has_common": ["[1, 2], [2, 3]", "[1], [2]", "'ab', 'bc'", "[], []", "(1,), {1: 2}"],
	"unique": ["[3, 1, 3, 2, 1]", "'abca'", "[]", "[1, True, 1.0]"],
	"sha256_hash": ["''", "'abc'", "b'abc'", "'é'"],
	"make_filter_tuple": ["'Item', 'name', 'x'", "'Item', 'qty', ['>', 5]", "'Item', 'qty', ('in', ['a'])", "'Item', 'x', None"],
	"get_table_name": ["'Item'", "'__Auth'", "'Item', True", "'__Auth', wrap_in_backticks=True"],
	"parse_json": ["'{\"a\": 1}'", "'[1, 2]'", "'1'", "'null'", "{'a': 1}", "[1]", "None", "'bad'", "'NaN'", "'18446744073709551616'"],
	"safe_json_loads": ["", "'1'", "'{\"a\": 1}'", "'bad'", "'1', '2'", "None", "'[1]', 'x', 3"],
	"md_to_html": ["''", "None", "'# Title'", "'**bold** and _em_'", "'| a | b |\\n|---|---|\\n| 1 | 2 |'", "'```py\\nx = 1\\n```'", "'![img](x.png)'"],
	"sanitize_html": ["None", "''", "'plain'", "'{\"a\": \"<b>x</b>\"}'", "'<b>x</b><script>alert(1)</script>'", "'<a href=\"javascript:x\" onclick=\"y\">l</a>'", "'<div style=\"color: red; position: fixed; gap: 2px\">s</div>'", "'<p>x</p>', always_sanitize=True", "'<b>x</b><i>y</i>', disallowed_tags=['b']", "'<b>x</b>', disallowed_tags='*'", "'<svg viewBox=\"0 0 1 1\"><path d=\"M0\"/></svg>'", "'<img src=\"cid:x\" data-x=\"1\">'", "'<!-- c --><b>x</b>'"],
	"clean_html": ["None", "'<b>x</b><img src=x>'", "'<script>x</script><p>y</p>'", "'<!-- c --><table><tr><td>1</td></tr></table>'"],
	"get_icon_html": ["None", "''", "'fa fa-user'", "'/files/x.png'", "'/files/x.png?v=1', True", "'https://e.com/a.svg'", "'x\\'y'"],
	"split_emails": ["None", "''", "'a@x.com, b@y.com'", "'a@x.com\\nb@y.com'", "'\"Doe, J\" <j@x.com>, k@y.com'", "' a@x.com ,, '", "5"],
	"validate_email_address": ["None", "''", "'a@x.com'", "'A@X.COM'", "'a@x'", "'a@x.com, b@y.com'", "'Doe, J <j@x.com>'", "'a@x.com\\nbad'", "'bad', True", "'', True", "'undisclosed-recipients:;'", "'a..b@x.com'", "'a@x.com trailing'", "'a@-x.com', True"],
	"validate_phone_number": ["None", "''", "'+91 98765 43210'", "'(022) 1234-5678'", "'12a'", "'1' * 21", "9876543210", "'12a', True", "' 123 '"],
	"parse_addr": ["'a@x.com'", "'John <j@x.com>'", "'\"Doe, J\" <j@x.com>'", "'bad'", "'see a.b@c-d.org now'", "'a@b.c'", "''"],
	"get_url": ["", "'/app'", "'app/x'", "'https://e.com/x'", "None, True", "'/files/a b.png'"],
	"get_url_to_list": ["'Sales Invoice'", "'ToDo'", "'Item Price'"],
	"get_link_to_form": ["'Sales Invoice', 'SINV-0001'", "'Sales Invoice', 'SINV/0001', 'Label'", "'User'", "'Sales Invoice', None, 'L'", "'Item', 'a b&c'"],
	"get_link_to_report": ["'Sales Register'", "'Sales Register', 'L'", "'Revenue', 'R', 'Report Builder', 'Sales Invoice'", "'Stock Ledger', filters={'company': 'A B', 'from_date': '2024-01-01'}", "'Stock Ledger', filters={'posting_date': [['between', ['2024-01-01', '2024-01-31']]]}", "'Stock Ledger', filters={'qty': [['>', 5]]}", "'X', filters={'a': 'b'}, report_type='Report Builder', doctype='Item'"],
	"get_filtered_list_link": ["'Sales Invoice'", "'Sales Invoice', ['A', 'B']", "'Item', ['x y'], 'Items'", "'Item', []"],
	"get_files_path": ["", "'a.txt'", "'a', 'b.txt'", "'a.txt', is_private=True", "is_private=0"],
	"get_fullname": ["", "None", "'Administrator'", "'Guest'", "'nobody@example.com'"],
	"get_formatted_email": ["'Administrator'", "'Guest'", "'nobody@example.com'", "'Administrator', 'x@y.com'", "''"],
	"get_host_name_from_request": [""],
	"get_number_format_info": ["'#,###.##'", "'#.###'", "'bad'", "None"],
	"read_csv_content": ["'a,b\\n1,2\\n'", "b'a,b\\r\\n1,\\r\\n'", "b'\\xef\\xbb\\xbfa,b\\n'", "b'\\xe9,x\\n'", "'a;b\\n1;2', delimiter=';'", "'\\'=1,\\'+2,x\\n'", "'a,\"b\\nc\"\\n'", "'a\\u2028b,c\\n'", "'  a  , b \\n'", "5"],
	"create_batch": ["[1, 2, 3, 4, 5], 2", "[], 3", "'abcdef', 4", "(1, 2, 3), 3", "[1], 0", "[1, 2], -1"],
	"random_string": ["0", "8", "40", "-1", "'5'", "-10**30"],
	"cstr": ["None", "''", "'x'", "b'abc'", "b'\\xe9'", "b'\\xe9', 'latin-1'", "5", "1.5", "[1]", "datetime.date(2024, 1, 1)", "Decimal('1.10')", "b'x', 'nope'"],
	"as_unicode": ["None", "b'abc'", "3", "'t'"],
	"bold": ["'x'", "None", "5", "'<b>'", "1.25"],
	"_": ["'Monday'", "'Cancel'", "'Language'", "'Czech Republic'", "'Ivory Coast'", "5", "None", "'  Cancel  '", "'Cancel', context='x'", "'Cancel', 'de'", "'{0} and {1}'", "''"],
	"cast_fieldtype": ["'Float', '1,234.5'", "'Int', '3.9'", "'Data', None", "'Date', '2024-03-01'", "'Datetime', '2024-03-01 10:00'", "'Time', '10:30'", "'Other', 5", "'Int', 'x', False"],
}

# Compared by a property of the result `r`, not by value.
PROPS = {
	"random_string": "(type(r).__name__, len(r), r.isascii() and (r.isalnum() or r == ''))",
	"get_request_session": "(type(r).__module__, type(r).__name__, r.max_redirects, sorted(r.adapters), r.adapters['https://'].max_retries.total, list(r.adapters['https://'].max_retries.status_forcelist))",
	"create_batch": "(type(r).__name__, [list(b) if not isinstance(b, str) else b for b in r])",
	"md_to_html": "(type(r).__name__, str(r), getattr(r, 'toc_html', None), getattr(r, 'metadata', None))",
	"UnicodeWriter": "(r.getvalue(),)",
}

# Compared by the state they leave.
AFTER = {
	"set_request": "(frappe.local.request.method, frappe.local.request.path, frappe.local.request.host, dict(frappe.local.request.args), sorted(frappe.local.request.headers.items()), sorted((k, v) for k, v in frappe.local.request.environ.items() if isinstance(v, str | int | bool | tuple)))",
	"build_csv_response": "dict(frappe.response)",
}

EXTRA = {
	"get_build_version": [""],
	"get_request_session": ["", "3", "max_retries=2, max_redirects=7"],
	"set_request": ["method='GET', path='/app/x'", "method='POST', path='/api/method/ping', query_string='a=1'", "headers={'Host': 'x.test', 'X-Forwarded-Proto': 'https'}", "path='/x', base_url='https://y.test:8443/'"],
	"get_url": ["'/app', full_address=True"],
	"build_csv_response": ["[['a', 1], ['=x', None]], 'out'", "[], 'empty'"],
	# batch 1b
	"format_value": [
		f"{v}, {df}"
		for df in ("{'fieldtype': 'Currency'}", "{'fieldtype': 'Float'}", "{'fieldtype': 'Float', 'precision': '1'}", "{'fieldtype': 'Percent'}", "{'fieldtype': 'Int'}")
		for v in ("1234567.891", "'1234.5'", "0", "None", "-0.005", "''")
	] + [
		"'2024-03-01', {'fieldtype': 'Date'}", "'2024-03-01 13:04:05', {'fieldtype': 'Datetime'}", "'2024-03-01 13:04:05', 'Datetime'", "datetime.timedelta(hours=26), 'Time'",
		"'13:04:05', 'Time'", "3725.5, {'fieldtype': 'Duration'}", "3725, {'fieldtype': 'Duration', 'hide_days': 1}", "'<b>x</b>\\ny', 'Text Editor'", "'a\\nb', 'Small Text'",
		"'x', None", "None, None", "5, {'fieldtype': 'Check'}", "1.23456, {'fieldtype': 'Currency'}, None, 'USD'", "1.5, {'fieldtype': 'Currency'}, currency='EUR'",
		"'# t\\n<script>x</script>', 'Markdown Editor'", "['a'], 'Data'",
	],
	"markdown": [
		"'# x'", "'**a** <script>x</script>'", "'<p>a</p>'", "'<p onclick=x>a</p>'", "'a < b'", "'a <!-- markdown --> **b**'", "'<b>a</b><!-- markdown -->'", "''", "None",
		"'# x', False", "'<p onclick=x>a</p>', sanitize=False", "'|a|b|\\n|-|-|\\n|1|2|'", "'![i](javascript:x)'", "5",
	],
	"is_html": ["'<p>a</p>'", "'a < b'", "'<>'", "'< x >'", "''", "None", "5", "'<\\n>'"],
	"has_html_tags": ["'<p>a</p>'", "'a < b > c'", "'<1>'", "'<!-- x -->'", "''", "None", "'<a\\nb>'"],
	"encode": ["('é', b'x', 1, None)", "['a']", "('ü',), 'latin-1'", "()", "('é',), 'ascii'", "'ab'"],
	"format_timedelta": [
		"datetime.timedelta(hours=1, minutes=2, seconds=3)", "datetime.timedelta(days=2, seconds=5, microseconds=70)", "-datetime.timedelta(hours=1)", "'10:20:30'", "'100:20:30.5'",
		"''", "datetime.timedelta(0)", "None", "5",
	],
	"get_currency_precision": [""],
	"unescape_html": ["'&lt;b&gt; &amp;amp; &#39;'", "''", "None"],
	"handle_html": [
		"'plain'", "'a < b'", "'<p>a</p><p>b</p>'", "'<ul><li>a</li><li>b</li></ul>'", "'<a href=\"/x\">l</a>'", "'&lt;b&gt;x&lt;/b&gt;'", "'<h1>t</h1>x<br>y'", "''", "'<>'", "None",
		"'<table><tr><td>1</td></tr></table>'",
	],
	"get_sanitized_sheet_name": ["'a[b]:c*d?e/f\\\\g'", "'x' * 40", "''", "None"],
	"html2text": ["'<p>a</p><p>b</p>'", "'<a href=\"/x\">l</a>', True", "'<b>x</b>', strip_links=False, wrap=True", "'<p>' + 'word ' * 40 + '</p>'", "''"],
}

# Statements run in the worker; `r` is the value of the last expression, compared as PROPS do.
SCRIPTS = {
	"UnicodeWriter": [
		"w = __f(); w.writerow(['a', 1, '=1+1', None, '+x', 2.5]); w.writerow(['-1', '@x', '\\tz']); r = w",
		"w = __f(quoting=csv.QUOTE_MINIMAL); w.writerow(['a b', '=c']); r = w",
	],
	"NUMBER_FORMAT_MAP": ["r = __f"],
	"DateTimeLikeObject": ["r = __f"],
	"NumberFormat.from_string": [
		"r = __f('#,###.##')",
		"r = __f('#,##,###.##'); r = (r, str(r), r.precision)",
		"r = __f('nope')",
	],
	"site_cache": [
		"calls = []\n@__f\ndef g(x):\n\tcalls.append(x); return x * 2\nr = (g(1), g(1), g(2), calls, hasattr(g, 'clear_cache'))",
		"calls = []\n@__f(maxsize=1)\ndef g(x):\n\tcalls.append(x); return x\nr = (g(1), g(2), g(1), calls)",
		"calls = []\n@__f(ttl=1000)\ndef g(x=0):\n\tcalls.append(x); return x\ng(); g.clear_cache(); g(); r = (calls, g.ttl)",
	],
	"deprecated": [
		"import warnings\n@__f\ndef old(x):\n\treturn x + 1\nwith warnings.catch_warnings(record=True) as w:\n\twarnings.simplefilter('always')\n\tv = old(1)\nr = (v, old.__name__, [(c.category.__name__, str(c.message)) for c in w])",
	],
}

_ROUNDING = [
	["flt", "2.5, 0"], ["flt", "-2.5, 0"], ["rounded", "0.125, 2"], ["flt", "1.005, 2"],
	["rounded", "2.5"], ["rounded", "3.5"],
]
_MONEY = [["fmt_money", "1234567.5"], ["fmt_money", "1234.5, None, 'USD'"]]
_NUMBER_NAMES = ["flt", "rounded", "safe_div", "fmt_money", "money_in_words", "round_based_on_smallest_currency_fraction", "cast"]
_MONEY_NAMES = ["fmt_money", "money_in_words", "in_words", "format_value"]
_LANG_NAMES = [
	"_", "comma_and", "comma_or", "comma_sep", "new_line_sep", "format_date", "formatdate", "global_date_format",
	"money_in_words", "in_words", "pretty_date", "format_datetime", "format_time", "get_period", "getdate",
	"fmt_money", "get_first_day_of_week", "get_link_to_form",
]
_LANG_CALLS = [
	["comma_and", "['a', 'b', 'c']"], ["format_date", "'2024-03-01', 'MMM'"], ["global_date_format", "'2024-03-01'"],
	["money_in_words", "1234.56, 'USD'"], ["in_words", "1234567"],
]

# Settings contexts (see utils_diff_worker.settings_phase): what is changed, then the corpus of
# `names` and the extra `calls` run in it.
SETTINGS = {
	"rounding-commercial": {"settings": {"rounding_method": "Commercial Rounding"}, "names": _NUMBER_NAMES, "calls": _ROUNDING},
	"rounding-bankers": {"settings": {"rounding_method": "Banker's Rounding"}, "names": _NUMBER_NAMES, "calls": _ROUNDING},
	"rounding-legacy": {"settings": {"rounding_method": "Banker's Rounding (legacy)"}, "calls": _ROUNDING},
	"nf-dot": {"settings": {"number_format": "#.###,##"}, "names": _MONEY_NAMES, "calls": _MONEY},
	"nf-indian": {"settings": {"number_format": "#,##,###.##"}, "names": _MONEY_NAMES, "calls": _MONEY},
	"currency-precision-3": {"settings": {"currency_precision": "3"}, "names": ["fmt_money", "format_value", "get_currency_precision"], "calls": _MONEY},
	"hide-symbol": {"settings": {"hide_currency_symbol": "Yes"}, "names": ["fmt_money", "format_value"], "calls": _MONEY},
	"lang-de": {"lang": "de", "names": _LANG_NAMES, "calls": _LANG_CALLS},
	"lang-ar": {"lang": "ar", "names": _LANG_NAMES, "calls": _LANG_CALLS},
	"lang-fr": {"lang": "fr", "names": _LANG_NAMES, "calls": _LANG_CALLS},
	"lang-none": {"lang": "xx", "calls": [["format_date", "'2024-03-01'"], ["fmt_money", "1.5"], ["_", "'Cancel'"]]},
	"language-record": {
		"language": {"en": {"date_format": "dd/mm/yyyy"}},
		"names": ["format_date", "formatdate", "format_datetime", "parse_date", "get_first_day_of_week", "format_value"],
		"calls": [["formatdate", "'2024-03-01', 'dd'"], ["format_date", "'2024-03-01'"]],
	},
	"non-admin": {"user": "m5-clerk@example.com", "names": ["fmt_money", "money_in_words"], "calls": _MONEY},
	"request": {
		"request": {"headers": {"Host": "x.test", "X-Forwarded-Proto": "https"}},
		"names": ["get_url", "get_host_name_from_request", "get_link_to_form", "get_url_to_list", "get_link_to_report", "get_filtered_list_link"],
		"calls": [["get_url", "'/app', full_address=True"], ["get_url", ""], ["get_host_name_from_request", ""]],
	},
}

# First calls of a new request, for the statement count (not compared: see the report).
FRESH = [
	["fmt_money", "1234.5, None, 'USD'"],
	["money_in_words", "1234.56, 'USD'"],
	["format_date", "'2024-03-01'"],
	["getdate", ""],
	["flt", "2.5, 0"],
	["get_url", ""],
	["comma_and", "['a', 'b']"],
	["_", "'Cancel'"],
	["get_first_day_of_week", "'2024-03-01'"],
]
