"""One side of tools/utils-diff: run the corpus under one `frappe` and write the results.

Usage: python utils_diff_worker.py SITE NAMES OUT.json   (cwd: the bench's sites folder)

The same file runs under stock Frappe and under RFrappe. Each call is recorded as the result's
type and repr (or a property of it, see utils_corpus.PROPS), or the exception's class and message,
plus the message log the call left. The site's own name becomes `<site>`.

The clock is frozen at 2026-12-20 05:00:00 UTC (10:30 in Asia/Kolkata). Both frappes read it as
`datetime.datetime.now(ZoneInfo(tz))` (frappe:frappe/utils/data.py:374), and `now(tz)` asks the
zone's `fromutc` for the local time. `ZoneInfo` is replaced, in `zoneinfo` and in
`frappe.utils.data` where stock imported it, by a zone that answers `fromutc` with the frozen
instant when it is given the real current time (within two minutes) and like the real zone
otherwise. No corpus value lies within two minutes of the real time, so conversions of corpus
values are the real zone's.

Contexts: every call runs in the site's own settings; date, time and zone calls run again with
the user formats and time zone overridden on `frappe.local`, as stock caches them
(frappe:frappe/utils/data.py:692-708, frappe:frappe/core/doctype/system_settings/system_settings.py:280-290).
Then the settings contexts of utils_corpus.SETTINGS: System Settings fields and their defaults,
a Language record, `frappe.local.lang`, the session user or a request. Settings are written to
the site's own tables (Singles and DefaultValue, as System Settings' on_update syncs them), then
`frappe.clear_cache()` runs, as after a settings save; every change is restored afterwards and
the cache cleared again, so both sites end as they began.

Each call runs once for its result, then again with the cache warm, counting the statements the
connection sends (MariaDB's session `Questions`, less the one the counter itself costs). After
the corpus, a few calls run first in a fresh request (`frappe.destroy`, `init`, `connect`) and
their statements are counted the same way.
"""

import contextlib
import csv  # noqa: F401  (in scope of the corpus scripts)
import datetime
import io
import importlib
import json
import os
import sys
import zoneinfo
from decimal import Decimal  # noqa: F401  (in scope of the corpus sources)

import frappe

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import utils_corpus as C  # noqa: E402
import utils_corpus_apps as A  # noqa: E402

SITE, NAMES, OUT = sys.argv[1], sys.argv[2], sys.argv[3]

_RealZone = zoneinfo.ZoneInfo
FROZEN_UTC = datetime.datetime(2026, 12, 20, 5, 0, 0)


class FrozenZone(datetime.tzinfo):
	def __init__(self, key):
		self._real = _RealZone(key)
		self.key = key

	def utcoffset(self, dt):
		return self._real.utcoffset(None if dt is None else dt.replace(tzinfo=self._real))

	def dst(self, dt):
		return self._real.dst(None if dt is None else dt.replace(tzinfo=self._real))

	def tzname(self, dt):
		return self._real.tzname(None if dt is None else dt.replace(tzinfo=self._real))

	def fromutc(self, dt):
		utc = dt.replace(tzinfo=None)
		real_now = datetime.datetime.now(datetime.UTC).replace(tzinfo=None)
		if abs((utc - real_now).total_seconds()) < 120:
			utc = FROZEN_UTC
		return self._real.fromutc(utc.replace(tzinfo=self._real)).replace(tzinfo=self)

	def __repr__(self):
		return repr(self._real)

	def __str__(self):
		return str(self._real)


zoneinfo.ZoneInfo = FrozenZone


class Overrides:
	"""System settings with some keys replaced: `.get` as the Document or `_dict` has it."""

	def __init__(self, base, values):
		self.base, self.values = base, values

	def get(self, key, default=None):
		if key in self.values:
			return self.values[key]
		return self.base.get(key, default)

	def __bool__(self):
		return True


CONTEXTS = {
	"site": None,
	"dmy-ist": {"date": "dd-mm-yyyy", "time": "HH:mm", "tz": None},
	"mdy-ny": {"date": "mm/dd/yyyy", "time": "hh:mm a", "tz": "America/New_York"},
	"dot-utc": {"date": "dd.mm.yyyy", "time": "HH:mm:ss", "tz": "UTC"},
}
CLOCK_NAMES = {
	"getdate", "get_datetime", "add_to_date", "now", "nowdate", "today", "nowtime", "now_datetime",
	"get_timestamp", "get_system_timezone", "convert_utc_to_system_timezone", "format_date",
	"formatdate", "format_time", "format_datetime", "get_weekday", "get_timespan_date_range",
	"pretty_date", "parse_date", "get_quarter_start", "get_quarter_ending", "get_year_ending",
	"cast", "get_from_date_from_timespan",
}


def normal(text):
	return text.replace(SITE, "<site>")


def qualname(t):
	return f"{t.__module__}.{t.__qualname__}"


def rtype(value, depth=0):
	"""The type of a value and, for containers, of what they hold (first 50 items)."""
	t = qualname(type(value))
	if depth > 6:
		return t
	if isinstance(value, dict):
		return [t, [[rtype(k, depth + 1), rtype(v, depth + 1)] for k, v in list(value.items())[:50]]]
	if isinstance(value, list | tuple | set | frozenset):
		items = sorted(value, key=repr) if isinstance(value, set | frozenset) else value
		return [t, [rtype(v, depth + 1) for v in list(items)[:50]]]
	return t


def describe(value, prop=None):
	if prop:
		value = eval(prop, {"frappe": frappe}, {"r": value})
		return {"prop": normal(repr(value))}
	return {"type": rtype(value), "repr": normal(repr(value))}


def messages():
	log = getattr(frappe.local, "message_log", None) or []
	out = []
	for m in log:
		if isinstance(m, str):
			try:
				m = json.loads(m)
			except ValueError:
				pass
		if isinstance(m, dict):
			m = {k: v for k, v in m.items() if k not in ("raise_exception", "__frappe_exc_id")}
		out.append(normal(json.dumps(m, sort_keys=True, default=str)))
	return out


def resolve(name):
	module = C.MODULE.get(name, "frappe.utils")
	obj = importlib.import_module(module)
	for part in name.split("."):
		obj = getattr(obj, part)
	return obj


def questions():
	return int(frappe.db.sql("show session status like 'Questions'")[0][1])


def reset_call_state(request):
	frappe.local.message_log = []
	frappe.local.response = frappe._dict()
	if hasattr(frappe.local, "request"):
		try:
			del frappe.local.request
		except AttributeError:
			pass
	if request is not None:
		frappe.utils.set_request(**request)


def evaluate(name, source, fn):
	scope = {"datetime": datetime, "Decimal": Decimal, "frappe": frappe, "csv": csv, "__f": fn}
	if name in C.SCRIPTS:
		exec(source, scope)
		return scope["r"], scope
	return eval(f"__f({source})", scope), scope


def run_call(name, source, ctx, request=None):
	reset_call_state(request)
	record = {"name": name, "args": source, "context": ctx}
	try:
		fn = resolve(name)
	except Exception as e:
		record["error"] = {"class": qualname(type(e)), "message": normal(str(e)), "at": "resolve"}
		return record
	out = io.StringIO()
	try:
		with contextlib.redirect_stdout(out):
			value, scope = evaluate(name, source, fn)
		record["result"] = describe(value, C.PROPS.get(name))
		if name in C.AFTER:
			record["after"] = normal(repr(eval(C.AFTER[name], scope)))
	except BaseException as e:  # noqa: BLE001  (SystemExit and the like are results too)
		record["error"] = {"class": qualname(type(e)), "message": normal(str(e))}
	record["messages"] = messages()
	if out.getvalue():
		record["stdout"] = normal(out.getvalue())
	if name not in C.SCRIPTS and name not in C.NO_REPEAT:
		reset_call_state(request)
		before = questions()
		with contextlib.redirect_stdout(io.StringIO()), contextlib.suppress(BaseException):
			evaluate(name, source, fn)
		record["queries"] = questions() - before - 1
	return record


IDENTITY = [
	"frappe.utils.data.cstr", "frappe.utils.data.bold", "frappe.utils.data.as_unicode",
	"frappe.utils.data.sbool", "frappe.utils.data.cast_fieldtype", "frappe.cint", "frappe.cstr",
	"frappe.sbool", "frappe.bold", "frappe.as_unicode", "frappe.parse_json",
]


def import_check(names):
	"""Per name: whether it resolves, its kind, and the first listed name bound to the same object
	(stock's re-exports are one object under several names)."""
	objects, out = {}, {}
	for full in names + IDENTITY:
		module, attr = full.rsplit(".", 1)
		try:
			obj = getattr(importlib.import_module(module), attr)
		except Exception as e:
			out[full] = {"error": f"{type(e).__name__}: {normal(str(e))}"}
			continue
		same = next((n for n, o in objects.items() if o is obj), full)
		objects.setdefault(full, obj)
		out[full] = {"kind": type(obj).__name__, "same_as": same}
	return out


def set_context(ctx):
	"""A format context: user formats and time zone on `frappe.local`, over the loaded settings."""
	frappe.local.user_date_format = None
	frappe.local.user_time_format = None
	if hasattr(frappe.local, "system_settings"):
		del frappe.local.system_settings
	frappe.get_system_settings("time_zone")
	spec = CONTEXTS[ctx]
	if spec:
		frappe.local.user_date_format = spec["date"]
		frappe.local.user_time_format = spec["time"]
		frappe.local.system_settings = Overrides(frappe.local.system_settings, {"time_zone": spec["tz"]})


def clear():
	"""What follows a settings save in stock: `frappe.clear_cache()`, then the formats cached on
	`frappe.local` (frappe:frappe/utils/data.py:692-708) are read again."""
	frappe.db.commit()
	frappe.clear_cache()
	frappe.local.user_date_format = None
	frappe.local.user_time_format = None


def write_setting(key, value, undo):
	"""A System Settings field and its `__default` default, as on_update syncs them."""
	row = frappe.db.sql("select value from tabSingles where doctype='System Settings' and field=%s", (key,))
	if row:
		undo.append(("update tabSingles set value=%s where doctype='System Settings' and field=%s", (row[0][0], key)))
		frappe.db.sql("update tabSingles set value=%s where doctype='System Settings' and field=%s", (value, key))
	else:
		undo.append(("delete from tabSingles where doctype='System Settings' and field=%s", (key,)))
		frappe.db.sql("insert into tabSingles (doctype, field, value) values ('System Settings', %s, %s)", (key, value))
	row = frappe.db.sql("select defvalue from tabDefaultValue where parent='__default' and defkey=%s", (key,))
	if row:
		undo.append(("update tabDefaultValue set defvalue=%s where parent='__default' and defkey=%s", (row[0][0], key)))
		frappe.db.sql("update tabDefaultValue set defvalue=%s where parent='__default' and defkey=%s", (value, key))
	else:
		undo.append(("delete from tabDefaultValue where name=%s", (f"utilsdiff-{key}",)))
		frappe.db.sql(
			"insert into tabDefaultValue (name, creation, modified, parent, parenttype, parentfield, defkey, defvalue)"
			" values (%s, now(6), now(6), '__default', '__default', 'system_defaults', %s, %s)",
			(f"utilsdiff-{key}", key, value),
		)


def write_language(name, values, undo):
	for field, value in values.items():
		row = frappe.db.sql(f"select `{field}` from tabLanguage where name=%s", (name,))
		undo.append((f"update tabLanguage set `{field}`=%s where name=%s", (row[0][0], name)))
		frappe.db.sql(f"update tabLanguage set `{field}`=%s where name=%s", (value, name))
	undo.append(("__clear_language__", (name,)))
	frappe.db.commit()
	frappe.clear_document_cache("Language", name)


def undo_all(undo):
	for sql, params in reversed(undo):
		if sql == "__clear_language__":
			frappe.db.commit()
			frappe.clear_document_cache("Language", params[0])
		else:
			frappe.db.sql(sql, params)
	clear()


def settings_phase(sources_of, records):
	"""utils_corpus.SETTINGS: each context changes the site, runs its calls, and is undone."""
	for ctx, spec in C.SETTINGS.items():
		undo = []
		lang_before = frappe.local.lang
		try:
			for key, value in spec.get("settings", {}).items():
				write_setting(key, value, undo)
			if spec.get("settings"):
				clear()
			for name, values in spec.get("language", {}).items():
				write_language(name, values, undo)
				frappe.local.user_date_format = None
				frappe.local.user_time_format = None
			if "lang" in spec:
				frappe.local.lang = spec["lang"]
				frappe.local.user_date_format = None
				frappe.local.user_time_format = None
			if "user" in spec:
				frappe.set_user(spec["user"])
			calls = [(n, src) for n in spec.get("names", []) for src in sources_of(n)]
			calls += [tuple(c) for c in spec.get("calls", [])]
			for name, source in calls:
				records.append(run_call(name, source, ctx, spec.get("request")))
		finally:
			frappe.local.lang = lang_before
			frappe.set_user("Administrator")
			undo_all(undo)
			frappe.local.user_date_format = None
			frappe.local.user_time_format = None


def fresh_phase():
	"""Statements of a first call in a new request, after the same call warmed the caches that
	outlive a request (Redis, the process) in an earlier one."""
	out = []
	for name, source in C.FRESH:
		for measured in (False, True):
			frappe.destroy()
			frappe.init(SITE, sites_path=".")
			frappe.connect()
			frappe.set_user("Administrator")
			fn = resolve(name)
			reset_call_state(None)
			before = questions()
			with contextlib.redirect_stdout(io.StringIO()), contextlib.suppress(BaseException):
				evaluate(name, source, fn)
			if measured:
				out.append({"name": name, "args": source, "queries": questions() - before - 1})
	return out


def main():
	frappe.init(SITE, sites_path=".")
	frappe.connect()
	frappe.set_user("Administrator")
	data = importlib.import_module("frappe.utils.data")
	if hasattr(data, "ZoneInfo"):
		data.ZoneInfo = FrozenZone
	names = [line.strip() for line in open(NAMES) if line.strip()]
	imports = import_check(names)
	calls = {}
	for full in names + C.EXTRA_NAMES:
		bare = full.rsplit(".", 1)[1]
		key = "NumberFormat.from_string" if bare == "NumberFormat" else bare
		calls.setdefault(key, None)

	def sources_of(key):
		sources = list(A.SHAPES.get(key, [])) + list(C.EDGES.get(key, [])) + list(C.EXTRA.get(key, []))
		sources += list(C.SCRIPTS.get(key, []))
		return list(dict.fromkeys(sources))

	records = []
	for name in calls:
		contexts = CONTEXTS if name in CLOCK_NAMES else ["site"]
		for ctx in contexts:
			set_context(ctx)
			for source in sources_of(name):
				records.append(run_call(name, source, ctx))
	set_context("site")
	settings_phase(sources_of, records)
	fresh = fresh_phase()
	frappe.db.rollback()
	frappe.destroy()
	with open(OUT, "w") as f:
		json.dump(
			{"frappe": os.path.realpath(frappe.__file__), "imports": imports, "records": records, "fresh": fresh},
			f,
			indent=0,
		)


main()
