"""The corpus of tools/db-diff for BOT-03 batch 4a (documents, core): `tools/db-diff --corpus docs_corpus`.

Same format as tools/db_corpus.py. The cases load, save, name, copy, cache and bulk-insert
documents of the qa_m5 DocTypes (tests/apps/qa_m5), with child tables, a Single, naming series,
`format:` and plain-series autonames, and reads as the M5 Clerk user. Every case is rolled back.

Documents get their timestamps from the clock and their child rows random names, so `normalise`
(tools/sql_normal.py, applied by tools/db-diff to both sides' statements and values per case)
replaces timestamps and hash names, and nothing else. The cases set no literal timestamp, and
their own names never look like a hash. Cases that write documents (LIFECYCLE) compare only
writes, locking reads and transaction control (`keep`), as tools/m5-lifecycle; read cases make
their documents in SETUP and compare every statement.

The dynamic link cases drop the shared `dynamic_link_map::` key first (drop_link_map): a case
that rebuilds the map inside its transaction writes the key from rows it then rolls back, as
stock does. QA_CASES are QA's extra cases for this batch (2026-12-21), kept as QA wrote them.

FORGET drops, before a case, the document cache keys it reads (stock's `document_cache::` keys,
decision 0005 item 2): stock would otherwise serve the document from Redis in the warm pass,
which RFrappe never reads (docs/catalog/batch-4a-deviations.txt).
"""

SCRATCH = "DbDiff Scratch"
LOCK_WAIT = ""
DUPLICATE = ""

PRELUDE = '''
import frappe.model
import frappe.client
from frappe.model.naming import (
	InvalidNamingSeriesError, NamingSeries, _generate_random_string, append_number_if_name_exists,
	determine_consecutive_week_number, get_default_naming_series, has_custom_parser, make_autoname,
	parse_naming_series, revert_series_if_last, set_name_by_naming_series, set_name_from_naming_options,
)
from frappe.model.document import bulk_insert
from frappe.model.create_new import get_new_doc
from frappe.model.meta import get_meta, get_field_precision
from frappe.model.dynamic_links import get_dynamic_link_map
import frappe.model.base_document

CLERK = "m5-clerk@example.com"


def series_doc(title="t1", series=None, **kw):
	d = {"doctype": "M5 Series Doc", "title": title, "rate": 1.23456, "ratio": 0.5, "memo": "m",
		"items": [{"item": "a", "qty": 2}, {"item": "b", "qty": 3.5}]}
	if series:
		d["naming_series"] = series
	d.update(kw)
	return frappe.get_doc(d).insert()


def fmt(title):
	return frappe.get_doc({"doctype": "M5 Format Doc", "title": title}).insert()


def drop_link_map(key="dynamic_link_map::M5 Series Doc::ref_type"):
	"""Drop the shared map key (Redis and this process's frappe.local.cache) and the request's map,
	so a case starts from the database: an earlier case may have written the key from rows it
	rolled back."""
	import redis

	full = f"{frappe.conf.db_name}|{key}"
	frappe.local.cache.pop(full.encode(), None)
	redis.Redis.unlink(frappe.cache, full)
	frappe.local.dynamic_link_map = None


def delete_feed(*doctypes):
	"""The delete feed (the "Deleted" Comment each delete leaves, frappe:frappe/model/delete_doc.py:
	595-616) as one row for each DocType given, in the case's own transaction: which DocTypes a
	site's feed names depends on what other tools deleted on that site before."""
	frappe.db.sql("delete from `tabComment` where comment_type='Deleted'")
	for i, dt in enumerate(doctypes):
		frappe.db.sql(
			"insert into `tabComment` (name, creation, modified, comment_type, reference_doctype, reference_name)"
			" values (%s, now(), now(), 'Deleted', %s, 'gone')",
			(f"m5d-feed-{i}", dt),
		)
	drop_link_map("dynamic_link_map::Comment::reference_doctype")


def as_user(user, fn):
	frappe.set_user(user)
	try:
		return fn()
	finally:
		frappe.set_user("Administrator")

import base64, time, datetime
from frappe.utils import get_datetime


def ts_part():
	ts = int(time.time() * 10) % (32**4)
	return base64.b32hexencode(ts.to_bytes(length=5, byteorder="big")).decode()[-3:].lower()


def with_hooks(extra, fn):
	orig = frappe.get_hooks

	def gh(hook=None, default="_KEEP_DEFAULT_LIST", app_name=None):
		if hook in extra:
			return extra[hook]
		return orig(hook, default, app_name)

	frappe.get_hooks = gh
	try:
		return fn()
	finally:
		frappe.get_hooks = orig
'''

# Warmed before the cases, outside the compared windows: the metadata, controllers and settings
# the cases read, which stock keeps in its caches and RFrappe per process (as tools/db_corpus.py
# warms the Currency meta, batch-2b-deviations.txt 6).
WARM = '''
for _dt in ("M5 Series Doc", "M5 Series Item", "M5 Format Doc", "M5 Hash Series Doc", "M5 Settings", "M5 Note",
		"Currency", "Translation", "System Settings", "DocType", "Language"):
	frappe.get_meta(_dt)
try:  # the Language controller (stock's get_controller cache); RFrappe has none to build
	frappe.get_doc({"doctype": "Language"})
except Exception:
	pass
for _dt in ("M5 Series Doc", "M5 Series Item", "M5 Format Doc", "M5 Hash Series Doc", "M5 Note"):
	frappe.get_doc({"doctype": _dt})
frappe.get_system_settings("time_zone")
frappe.utils.now_datetime()
frappe.db.get_default("float_precision")
frappe.get_precision("M5 Series Doc", "amount")  # the Language document (db_corpus.WARM)
frappe.set_user(CLERK)
frappe.has_permission("M5 Series Doc")
frappe.has_permission("M5 Settings")
frappe.set_user("Administrator")
'''

# Run before a case, outside its window and without a rollback: the documents a read case reads,
# so that its window holds only the read (compared by full text).
SETUP = {
	"load with children": 'D = series_doc("lc")',
	"load by filters": 'D = series_doc("filt")',
	"load for_update": 'D = series_doc("fu")',
	"load lazy": 'D = series_doc("lz")',
	"get_cached_value forms": 'D = fmt("cv")',
	"get_cached_value as_dict single field": 'D = fmt("cw")',
	"get_last_doc": 'fmt("l1"); fmt("l2")',
	"copy_doc": 'D = series_doc("cp")',
	"get_lazy_doc": 'D = series_doc("gl")',
	"append_number_if_name_exists": 'D = fmt("ap")',
	"client.get": 'D = series_doc("cg")',
	"client.get filters": 'D = fmt("gf")',
	"client.get as clerk": 'D = series_doc("ck")',
	"get_cached_doc twice": 'D = fmt("c1")',
	# the metadata and each Dynamic Link field's shared `dynamic_link_map::` key, so the window
	# holds the map's own two statements
	"get_dynamic_link_map": 'delete_feed("Print Format", "M5 Note"); drop_link_map(); get_dynamic_link_map(); frappe.local.dynamic_link_map = None',
	# the shared map key warm and this request's map built, before a save checks a Dynamic Link
	# (invalidate_distinct_link_doctypes, frappe:frappe/model/dynamic_links.py:87-100)
	# (and Comment's key, which the case above wrote from rows it rolled back)
	"dynamic link map after insert with a new linked DocType": 'F = fmt("dl"); drop_link_map("dynamic_link_map::Comment::reference_doctype"); drop_link_map(); get_dynamic_link_map(); frappe.local.dynamic_link_map = None',
	"dynamic link shared key after insert with a new linked DocType": 'F = fmt("dk"); drop_link_map(); get_dynamic_link_map(); frappe.local.dynamic_link_map = None',
	"dynamic link shared key after an invalid link": "drop_link_map(); get_dynamic_link_map(); frappe.local.dynamic_link_map = None",
	"qa dynamic link shared key after save": "drop_link_map()",
	"dynamic link known DocType keeps the map": 'F = fmt("dn"); drop_link_map(); get_dynamic_link_map(); frappe.local.dynamic_link_map = None',
	# QA's cases (2026-12-21)
	"qa append_number multi": 'fmt("am"); fmt("am-1"); fmt("am-7")',
	"qa precision colon options": 'D = fmt("USD")',
	"qa precision child parent lookup": 'D = series_doc("pp", currency="USD")',
	"qa get_cached_doc after db.set_value": 'D = fmt("iv")',
	"qa get_cached_doc after db.set_value filters": 'D = fmt("iw")',
	"qa get_cached_doc after delete": 'D = fmt("ix")',
	"qa get_cached_doc mutation": 'D = fmt("iy")',
	"qa Guest client.get": 'D = series_doc("gg")',
	"qa Guest client.set_value": 'D = fmt("gs")',
	"qa Guest client.delete": 'D = fmt("gd")',
	"qa Guest client.delete child": 'D = series_doc("gc")',
	"qa clerk client.delete child": 'D = series_doc("kc")',
	"qa client.get filters empty": 'D = fmt("fe")',
	"qa client.get missing": "None",
}

FORGET = {
	"get_cached_doc twice": ["document_cache::M5 Format Doc::M5F-c1-01"],
	"get_cached_doc twice and after save": ["document_cache::M5 Format Doc::M5F-c3-01"],
	"get_cached_value forms": ["document_cache::M5 Format Doc::M5F-cv-01", "document_cache::M5 Format Doc::M5F-none"],
	"get_cached_value as_dict single field": ["document_cache::M5 Format Doc::M5F-cw-01"],
	"get_single_value": ["document_cache::M5 Settings::M5 Settings"],
	"client_cache.get_doc Single": ["document_cache::M5 Settings::M5 Settings"],
	"get_cached_doc Single after save": ["document_cache::M5 Settings::M5 Settings"],
	"qa precision colon options": ["document_cache::M5 Format Doc::M5F-USD-01"],
	"qa get_cached_doc after db.set_value": ["document_cache::M5 Format Doc::M5F-iv-01"],
	"qa get_cached_doc after db.set_value filters": ["document_cache::M5 Format Doc::M5F-iw-01"],
	"qa get_cached_doc after delete": ["document_cache::M5 Format Doc::M5F-ix-01"],
	"qa get_cached_doc mutation": ["document_cache::M5 Format Doc::M5F-iy-01"],
	"qa get_cached_doc dict arg": ["document_cache::M5 Format Doc::None"],
	"qa set_single_value then cached": ["document_cache::M5 Settings::M5 Settings"],
	"qa get_cached_doc Single forms": ["document_cache::M5 Settings::M5 Settings"],
}

CASES = [
	# ---- frappe.model constants and delete_fields ---------------------------------------------
	(
		"model constants",
		"[frappe.model.default_fields, frappe.model.child_table_fields, frappe.model.datetime_fields,"
		" frappe.model.display_fieldtypes, frappe.model.no_value_fields, frappe.model.numeric_fieldtypes,"
		" frappe.model.optional_fields, frappe.model.table_fields, frappe.model.core_doctypes_list,"
		" frappe.model.data_fieldtypes, frappe.model.float_like_fields, frappe.model.log_types]",
		"run",
	),
	("delete_fields empty", 'frappe.model.delete_fields({"M5 Note": []})', "run"),
	("delete_fields no column", 'frappe.model.delete_fields({"M5 Note": ["no_such_field"]})', "run"),
	("delete_fields delete no column", 'frappe.model.delete_fields({"M5 Note": ["no_such_field"]}, delete=1)', "run"),
	("delete_fields delete Single", 'frappe.model.delete_fields({"M5 Settings": ["no_such_field"]}, delete=1)', "run"),
	# ---- frappe.model.naming --------------------------------------------------------------------
	("make_autoname series", '[make_autoname("M5H-.#####", "M5 Hash Series Doc"), make_autoname("M5H-.#####", "M5 Hash Series Doc")]', "run"),
	("make_autoname hash", 'r = make_autoname("hash"); [len(r), type(r).__name__]', "run"),
	("make_autoname date parts", 'make_autoname("M5D-.YY.-.MM.-.DD.-.YYYY.-.WW.-.###")', "run"),
	("make_autoname doc field part", 'make_autoname("M5X-.title.-.##", doc=frappe._dict(title="abc"))', "run"),
	("make_autoname no dot", 'make_autoname("M5Y####")', "run"),
	("make_autoname invalid", 'make_autoname("M5 bad!-.###")', "run"),
	("make_autoname ignore_validate", 'make_autoname("M5 bad!-.###", ignore_validate=True)', "run"),
	("make_autoname empty", 'make_autoname("")', "run"),
	# sizes from input: a width in Rust's format! ends at 65,535
	("make_autoname long series", '[(len(n), n[:8], n[-3:]) for n in (make_autoname("M5W-." + "#" * d) for d in (65535, 65536, 100000))]', "run"),
	("NamingSeries long preview", '[(len(n), n[:8], n[-3:]) for n in NamingSeries("M5W-." + "#" * 65536).get_preview()]', "run"),
	("getseries digits", 'from frappe.model.naming import getseries\n[getseries("M5W-", d) for d in (0, 3, -4)]', "run"),
	("getseries no memory", 'from frappe.model.naming import getseries\ngetseries("M5W-", 2**62)', "run"),
	("random names of odd lengths", '[_generate_random_string(0), len(_generate_random_string(3)), frappe.generate_hash(length=0), frappe.generate_hash(length=-1)]', "run"),
	("random name of no length", 'r = _generate_random_string(None); [len(r), len(r.rstrip("=")), r.lower() == r]', "run"),
	("random name of a negative length", '_generate_random_string(-1)', "run"),
	("random name no memory", '_generate_random_string(2**62)', "run"),
	("generate_hash negative length", 'frappe.generate_hash(length=-3)', "run"),
	# not 10**12: where memory is overcommitted stock is given it, and fills it until the kernel ends it
	("generate_hash no memory", 'frappe.generate_hash(length=2**62)', "run"),
	("parse_naming_series", '[parse_naming_series("M5P-.###"), parse_naming_series(["M5Q", "##"]), parse_naming_series("M5R-.MM.-.##", doc=frappe._dict())]', "run"),
	(
		"NamingSeries",
		'ns = NamingSeries("M5N-.YYYY.-.####"); r = [ns.series, ns.get_prefix(), ns.get_preview(), ns.get_current_value()];'
		' ns.update_counter(5); r + [ns.get_current_value(), ns.get_preview(doc=None)]',
		"run",
	),
	("NamingSeries invalid", 'NamingSeries("M5 bad!-.###").validate()', "run"),
	(
		"revert_series_if_last",
		'a = make_autoname("M5R-.####"); b = make_autoname("M5R-.####"); revert_series_if_last("M5R-.####", b);'
		' c = make_autoname("M5R-.####"); revert_series_if_last("M5R-.####", a); [a, b, c, NamingSeries("M5R-.####").get_current_value()]',
		"run",
	),
	("revert_series_if_last hash key", 'revert_series_if_last("M5R-.#####", "M5R-00001"); revert_series_if_last("hash", "x")', "run"),
	(
		"append_number_if_name_exists",
		'd = D; [d.name, append_number_if_name_exists("M5 Format Doc", d.name), append_number_if_name_exists("M5 Format Doc", "nope"),'
		' append_number_if_name_exists("M5 Format Doc", "ap", fieldname="title", separator="_")]',
		"run",
	),
	("get_default_naming_series", '[get_default_naming_series("M5 Series Doc"), get_default_naming_series("M5 Note")]', "run"),
	("set_name_by_naming_series", 'd = frappe.new_doc("M5 Series Doc"); set_name_by_naming_series(d); [d.name, d.naming_series]', "run"),
	("set_name_by_naming_series none", 'd = frappe.new_doc("M5 Series Doc"); d.naming_series = None; set_name_by_naming_series(d)', "run"),
	(
		"set_name_from_naming_options",
		'd = frappe.get_doc({"doctype": "M5 Format Doc", "title": "so"}); set_name_from_naming_options("format:M5F-{title}-{##}", d);'
		' e = frappe.get_doc({"doctype": "M5 Format Doc", "title": "fx"}); set_name_from_naming_options("field:title", e);'
		' f = frappe.get_doc({"doctype": "M5 Hash Series Doc"}); set_name_from_naming_options("M5H-.###", f); [d.name, e.name, f.name]',
		"run",
	),
	("set_name_from_naming_options naming_series", 'd = frappe.new_doc("M5 Series Doc"); set_name_from_naming_options("naming_series:", d); d.name', "run"),
	(
		"determine_consecutive_week_number",
		"import datetime\n[determine_consecutive_week_number(datetime.date(2026, m, d)) for m, d in ((1, 1), (1, 5), (6, 15), (12, 21), (12, 31))]",
		"run",
	),
	("has_custom_parser", '[has_custom_parser("YY"), has_custom_parser("no_such_part")]', "run"),
	("_generate_random_string", 'r = _generate_random_string(10); [len(r), r.isalnum(), r.lower() == r]', "run"),
	("InvalidNamingSeriesError", "[c.__name__ for c in InvalidNamingSeriesError.__mro__[:4]]", "run"),
	# ---- insert and load ------------------------------------------------------------------------
	("insert naming series doc", 'd = series_doc(); [d.name, d.naming_series, [(c.idx, c.parent, c.parentfield) for c in d.items]]', "run"),
	("insert naming series other", 'd = series_doc("t2", "M5T-.###"); d.name', "run"),
	("insert format doc twice", '[fmt("x").name, fmt("x").name]', "run"),
	("insert plain series doc", 'frappe.get_doc({"doctype": "M5 Hash Series Doc", "title": "h"}).insert().name', "run"),
	("load with children", 'frappe.get_doc("M5 Series Doc", D.name).as_dict()', "run"),
	("load by filters", 'e = frappe.get_doc("M5 Series Doc", {"title": "filt"}); [e.name, len(e.items)]', "run"),
	("load missing", 'frappe.get_doc("M5 Series Doc", "M5S-none")', "run"),
	("load for_update", 'frappe.get_doc("M5 Series Doc", D.name, for_update=True).name', "run"),
	# ---- Singles --------------------------------------------------------------------------------
	("get_single empty", 'frappe.get_single("M5 Settings").as_dict()', "run"),
	(
		"Single save and load",
		's = frappe.get_single("M5 Settings"); s.title = "cfg"; s.rate = 1.234567; s.append("items", {"item": "si", "qty": 1}); s.save();'
		' frappe.get_doc("M5 Settings").as_dict()',
		"run",
	),
	("get_single_value", '[frappe.get_single_value("M5 Settings", "limit"), frappe.get_single_value("M5 Settings", ["limit", "title"], as_dict=True)]', "run"),
	("client_cache.get_doc Single", 'frappe.client_cache.get_doc("M5 Settings").as_dict()', "run"),
	(
		"get_cached_doc Single after save",
		'a = frappe.get_cached_doc("M5 Settings").title; s = frappe.get_doc("M5 Settings"); s.title = "c2"; s.save(); [a, frappe.get_cached_doc("M5 Settings").title]',
		"run",
	),
	# ---- cached documents and values ------------------------------------------------------------
	(
		"get_cached_doc twice",
		'a = frappe.get_cached_doc("M5 Format Doc", D.name); b = frappe.get_cached_doc("M5 Format Doc", D.name); [a is b, a.title, a.as_dict()]',
		"run",
	),
	(
		"get_cached_doc twice and after save",
		'd = fmt("c3"); a = frappe.get_cached_doc("M5 Format Doc", d.name); b = frappe.get_cached_doc("M5 Format Doc", d.name);'
		' d.title = "c1b"; d.save(); c = frappe.get_cached_doc("M5 Format Doc", d.name); [a is b, a.title, c.title]',
		"run",
	),
	(
		"get_cached_value forms",
		'd = D; [frappe.get_cached_value("M5 Format Doc", d.name, "title"), frappe.get_cached_value("M5 Format Doc", d.name, ["title", "owner"]),'
		' frappe.get_cached_value("M5 Format Doc", d.name, ("title",), as_dict=True), frappe.get_cached_value("M5 Format Doc", "M5F-none", "title")]',
		"run",
	),
	("get_cached_value as_dict single field", 'frappe.get_cached_value("M5 Format Doc", D.name, "title", as_dict=True)', "run"),
	# ---- last, copy, lazy -----------------------------------------------------------------------
	(
		"get_last_doc",
		'[frappe.get_last_doc("M5 Format Doc").name, frappe.get_last_doc("M5 Format Doc", filters={"title": "l1"}).name,'
		' frappe.get_last_doc("M5 Format Doc", order_by="name asc").name]',
		"run",
	),
	("get_last_doc missing", 'frappe.get_last_doc("M5 Format Doc", filters={"title": "none"})', "run"),
	(
		"copy_doc",
		'd = D; c = frappe.copy_doc(d); e = frappe.copy_doc(d, ignore_no_copy=False);'
		' [c.name, c.memo, c.naming_series, c.docstatus, c.get("__islocal"), [(x.name, x.parent, x.item, x.get("__islocal")) for x in c.items],'
		' e.memo, e.naming_series]',
		"run",
	),
	("copy_doc dict", 'frappe.copy_doc({"doctype": "M5 Format Doc", "title": "cd", "name": "x"}).as_dict()', "run"),
	(
		"get_lazy_doc",
		'd = D; l = frappe.get_lazy_doc("M5 Series Doc", d.name); r = [type(l).__name__, "items" in l.__dict__];'
		' r + [len(l.items), "items" in l.__dict__, [c.item for c in l.get("items")]]',
		"run",
	),
	("load lazy", 'l = frappe.get_lazy_doc("M5 Series Doc", D.name); [l.as_dict(), l.get_valid_dict(), [c.name for c in l.get_all_children()]]', "run"),
	("get_lazy_doc save untouched", 'd = series_doc(); l = frappe.get_lazy_doc("M5 Series Doc", d.name); l.title = "lz"; l.save(); len(frappe.get_doc("M5 Series Doc", d.name).items)', "run"),
	("get_lazy_doc append", 'd = series_doc(); l = frappe.get_lazy_doc("M5 Series Doc", d.name); l.append("items", {"item": "c"}); l.save(); [c.item for c in frappe.get_doc("M5 Series Doc", d.name).items]', "run"),
	# ---- bulk_insert ----------------------------------------------------------------------------
	(
		"bulk_insert",
		'docs = [frappe.get_doc({"doctype": "M5 Series Doc", "name": f"B-{i}", "title": f"b{i}", "naming_series": "M5S-.YYYY.-.####",'
		' "items": [{"name": f"B-{i}-c{j}", "item": f"i{j}", "qty": j} for j in range(2)]}) for i in range(3)];'
		' bulk_insert("M5 Series Doc", docs); [frappe.get_doc("M5 Series Doc", "B-1").as_dict()]',
		"run",
	),
	(
		"bulk_insert chunks ignore_duplicates",
		'docs = [frappe.get_doc({"doctype": "M5 Format Doc", "name": n, "title": n}) for n in ("D-1", "D-2", "D-1")];'
		' bulk_insert("M5 Format Doc", iter(docs), ignore_duplicates=True, chunk_size=2); frappe.get_all("M5 Format Doc", filters={"name": ("like", "D-%")}, pluck="name", order_by="name")',
		"run",
	),
	("bulk_insert duplicate", 'docs = [frappe.get_doc({"doctype": "M5 Format Doc", "name": "E-1", "title": "e"}) for _ in range(2)]; bulk_insert("M5 Format Doc", docs)', "run"),
	# ---- precision, meta, new documents ---------------------------------------------------------
	(
		"get_precision",
		'[frappe.get_precision("M5 Series Doc", f) for f in ("rate", "ratio", "amount")] + [frappe.get_precision("M5 Series Doc", "amount", currency="USD"),'
		' frappe.get_precision("M5 Series Item", "amount", doc=frappe._dict(currency="USD"))]',
		"run",
	),
	(
		"get_field_precision",
		'[get_field_precision(frappe._dict(fieldtype="Float", precision="5")), get_field_precision(frappe._dict(fieldtype="Float", precision=None)),'
		' get_field_precision(frappe._dict(fieldtype="Currency", precision=None, options="currency", fieldname="amount"), frappe._dict(doctype="M5 Series Doc", name="x", currency="USD"))]',
		"run",
	),
	("get_meta cached", '[get_meta("M5 Series Doc").name, frappe.get_meta("M5 Series Doc", cached=True).istable]', "run"),
	("get_new_doc", '[get_new_doc("M5 Series Doc", as_dict=True), type(get_new_doc("M5 Format Doc")).__name__]', "run"),
	("get_new_doc Single", 'get_new_doc("M5 Settings", as_dict=True)', "run"),
	("BaseDocument", "frappe.model.base_document.BaseDocument is frappe.model.document.Document", "run"),
	# ---- frappe.client and the top-level helpers ------------------------------------------------
	("client.insert", 'frappe.client.insert({"doctype": "M5 Format Doc", "title": "ci"})', "run"),
	("client.insert json child", 'd = series_doc(); frappe.client.insert(\'{"doctype": "M5 Series Item", "parenttype": "M5 Series Doc", "parentfield": "items", "parent": "\' + d.name + \'", "item": "z"}\')["items"][-1]["item"]', "run"),
	("client.insert child missing parent", 'frappe.client.insert({"doctype": "M5 Series Item", "item": "z"})', "run"),
	("client.get", 'frappe.client.get("M5 Series Doc", D.name)', "run"),
	("client.get filters", 'frappe.client.get("M5 Format Doc", filters={"title": "gf"})["name"]', "run"),
	("client.get Single", 'frappe.client.get("M5 Settings")', "run"),
	("client.get as clerk", 'as_user(CLERK, lambda: frappe.client.get("M5 Series Doc", D.name)["name"])', "run"),
	("client.get Single as clerk", 'as_user(CLERK, lambda: frappe.client.get("M5 Settings"))', "run"),
	(
		"client.set_value",
		'd = series_doc(); r = frappe.client.set_value("M5 Series Doc", d.name, "title", "sv"); s = frappe.client.set_value("M5 Series Doc", d.name, \'{"title": "sv2", "ratio": 2}\');'
		' [r["title"], s["title"], s["ratio"]]',
		"run",
	),
	("client.set_value child", 'd = series_doc(); r = frappe.client.set_value("M5 Series Item", d.items[0].name, "qty", 9); [c["qty"] for c in r["items"]]', "run"),
	("client.set_value standard field", 'frappe.client.set_value("M5 Format Doc", "x", "owner", "y")', "run"),
	("frappe.set_value", 'd = fmt("fs"); frappe.set_value("M5 Format Doc", d.name, "title", "fs2")["title"]', "run"),
	("client.delete", 'd = fmt("del"); frappe.client.delete("M5 Format Doc", d.name); frappe.db.exists("M5 Format Doc", d.name)', "run"),
	("client.delete child", 'd = series_doc(); frappe.client.delete("M5 Series Item", d.items[0].name); [c.item for c in frappe.get_doc("M5 Series Doc", d.name).items]', "run"),
	("client.delete missing", 'frappe.client.delete("M5 Format Doc", "M5F-none")', "run"),
	("delete_doc_if_exists", 'd = fmt("de"); [frappe.delete_doc_if_exists("M5 Format Doc", d.name), frappe.delete_doc_if_exists("M5 Format Doc", "M5F-none")]', "run"),
	# ---- dynamic links --------------------------------------------------------------------------
	(
		"get_dynamic_link_map",
		"m = get_dynamic_link_map(); sorted((str(k), sorted((d.parent, d.fieldname, d.options) for d in v)) for k, v in m.items())",
		"run",
	),
	# ---- dynamic links: the shared map is dropped when a save meets a new linked DocType -------
	# (frappe:frappe/model/document.py:3160-3171, frappe:frappe/model/dynamic_links.py:87-100)
	(
		"dynamic link map after insert with a new linked DocType",
		'm1 = get_dynamic_link_map(); a = "M5 Format Doc" in m1; d = series_doc("dl", ref_type="M5 Format Doc", ref_name=F.name);'
		' m2 = get_dynamic_link_map(); [a, "M5 Format Doc" in m2, m1 is m2, frappe.local.dynamic_link_map is None]',
		"run",
	),
	(
		"dynamic link shared key after insert with a new linked DocType",
		'import redis; k = frappe.conf.db_name + "|dynamic_link_map::M5 Series Doc::ref_type"; a = bool(redis.Redis.exists(frappe.cache, k));'
		' series_doc("dk", ref_type="M5 Format Doc", ref_name=F.name);'
		' [a, bool(redis.Redis.exists(frappe.cache, k)), frappe.local.dynamic_link_map]',
		"run",
	),
	(
		"dynamic link shared key after an invalid link",
		'import redis; k = frappe.conf.db_name + "|dynamic_link_map::M5 Series Doc::ref_type"; a = bool(redis.Redis.exists(frappe.cache, k))\n'
		'try:\n\tseries_doc("dx", ref_type="M5 Hash Series Doc", ref_name="none-such")\nexcept frappe.LinkValidationError as e:\n\tr = str(e)\n'
		'[a, r, bool(redis.Redis.exists(frappe.cache, k)), frappe.local.dynamic_link_map]',
		"run",
	),
	(
		"dynamic link known DocType keeps the map",
		'import redis; k = frappe.conf.db_name + "|dynamic_link_map::M5 Series Doc::ref_type"; series_doc("dn1", ref_type="M5 Format Doc", ref_name=F.name);'
		' m1 = get_dynamic_link_map(); b = bool(redis.Redis.exists(frappe.cache, k)); series_doc("dn2", ref_type="M5 Format Doc", ref_name=F.name);'
		' [b, "M5 Format Doc" in m1, m1 is get_dynamic_link_map(), bool(redis.Redis.exists(frappe.cache, k))]',
		"run",
	),
	(
		"qa dynamic link shared key after save",
		'get_dynamic_link_map(); d = series_doc("dq", ref_type="M5 Hash Series Doc", ref_name="none-such")',
		"run",
	),
	("bulk_insert chunk_size None one batch", 'docs = [frappe.get_doc({"doctype": "M5 Format Doc", "name": f"O-{i}", "title": "o"}) for i in range(3)];'
		' bulk_insert("M5 Format Doc", iter(docs), chunk_size=None); frappe.get_all("M5 Format Doc", filters={"name": ("like", "O-%")}, pluck="name", order_by="name")', "run"),
	("NamingSeries attribute error", 'NamingSeries("A.#").foo = 1', "run"),
]

# QA's cases for batch 4a (2026-12-21, scratch corpus qa4a_corpus.py), kept here.
QA_CASES = [
	# ---- revert_series_if_last: the branches the batch corpus does not reach ----------------
	(
		"qa revert date prefix",
		'k = "M5Q-.YYYY.-.####"; a = make_autoname(k); b = make_autoname(k); revert_series_if_last(k, b); c = NamingSeries(k).get_current_value();'
		' revert_series_if_last("M5Q-.YYYY.-", a); [a, b, c, NamingSeries(k).get_current_value()]',
		"run",
	),
	(
		"qa revert not last",
		'k = "M5Z-.YYYY.-.####"; a = make_autoname(k); b = make_autoname(k); revert_series_if_last("M5Z-.YYYY.-", a); [a, b, NamingSeries(k).get_current_value()]',
		"run",
	),
	(
		"qa revert hash not in last part",
		'k = "M5W-.####.-X"; a = make_autoname(k); b = make_autoname(k); revert_series_if_last(k, b); [a, b, NamingSeries(k).get_current_value()]',
		"run",
	),
	(
		"qa revert slash month prefix",
		'k = "M5/.YY./.MM./.#####"; a = make_autoname(k); revert_series_if_last("M5/.YY./.MM./", a); [a, NamingSeries(k).get_current_value()]',
		"run",
	),
	(
		"qa delete naming series doc reverts",
		'd = series_doc("rv"); n = d.name; frappe.delete_doc("M5 Series Doc", n); [n, NamingSeries("M5S-.YYYY.-.####").get_current_value()]',
		"run",
	),
	(
		"qa delete plain series doc reverts",
		'd = frappe.get_doc({"doctype": "M5 Hash Series Doc", "title": "dr"}).insert(); n = d.name; frappe.delete_doc("M5 Hash Series Doc", n); [n, NamingSeries("M5H-.#####").get_current_value()]',
		"run",
	),
	# ---- parse_naming_series / NamingSeries parts ---------------------------------------------
	(
		"qa parse parts",
		'[parse_naming_series("A.{title}.qty.idx.when.nofield.#", doc=frappe._dict(title=" x ", qty=3, idx=None, when=datetime.date(2026, 1, 2)), number_generator=lambda p, d: f"<{p}|{d}>"),'
		' parse_naming_series(["A", "##", "B", "###"], number_generator=lambda p, d: f"<{p}|{d}>"),'
		' parse_naming_series("Q.JJJ.-.YYYY", number_generator=lambda p, d: "n"),'
		' len(parse_naming_series("T.timestamp", number_generator=lambda p, d: "n"))]',
		"run",
	),
	(
		"qa parse doc empty string",
		'[parse_naming_series("A.title.#", doc="", number_generator=lambda p, d: "1"), parse_naming_series("A.{title}.#", doc=None, number_generator=lambda p, d: "1")]',
		"run",
	),
	(
		"qa custom parser hook",
		'dd = frappe._dict(FY="2026-27", MM="xm"); with_hooks({"naming_series_variables": {"FY": ["builtins.getattr"], "MM": ["builtins.getattr"]}},'
		' lambda: [parse_naming_series("C.FY.-.MM.-.##", doc=dd, number_generator=lambda p, d: p), has_custom_parser("FY"), make_autoname("M5C-.MM.-.FY.-.##", doc=dd)])',
		"run",
	),
	(
		"qa NamingSeries api",
		'ns = NamingSeries("M5V-.{title}.-.##"); dd = frappe._dict(title="z");'
		' [NamingSeries("ABC").series, ns.get_prefix(dd), ns.get_preview(doc=dd), ns.get_current_value(dd), NamingSeries("A.B.#").get_prefix(),'
		' isinstance(ns, NamingSeries), type(ns).__name__, type(ns).__module__]',
		"run",
	),
	("qa NamingSeries slots", 'ns = NamingSeries("A.#"); ns.foo = 1', "run"),
	("qa NamingSeries no prefix", 'NamingSeries("A.#").get_prefix() and NamingSeries("{x}").get_prefix()', "run"),
	(
		"qa NamingSeries update_counter new",
		'ns = NamingSeries("M5U-.####"); ns.update_counter(41); [ns.get_current_value(), make_autoname("M5U-.####")]',
		"run",
	),
	("qa NamingSeries validate missing dot", 'NamingSeries("M5#").validate()', "run"),
	("qa NamingSeries validate hash no dot", 'NamingSeries("M5.A#").validate()', "run"),
	# ---- set_name_from_naming_options ---------------------------------------------------------
	(
		"qa naming options format parts",
		'd = frappe.get_doc({"doctype": "M5 Format Doc", "title": "fp"}); set_name_from_naming_options("format:M5F-{MM}-{title}-{nofield}-{###}-{YY}", d); d.name',
		"run",
	),
	("qa naming options field missing", 'set_name_from_naming_options("field:title", frappe.get_doc({"doctype": "M5 Format Doc"}))', "run"),
	("qa naming options field strip", 'd = frappe.get_doc({"doctype": "M5 Format Doc", "title": "  ab  "}); set_name_from_naming_options("Field:title", d); d.name', "run"),
	("qa naming options prompt", 'set_name_from_naming_options("Prompt", frappe.get_doc({"doctype": "M5 Format Doc"}))', "run"),
	("qa naming options prompt named", 'd = frappe.get_doc({"doctype": "M5 Format Doc", "name": "pn"}); set_name_from_naming_options("prompt", d); d.name', "run"),
	("qa naming options none", 'd = frappe.get_doc({"doctype": "M5 Format Doc"}); set_name_from_naming_options("nohash", d); d.name', "run"),
	(
		"qa week numbers",
		"[determine_consecutive_week_number(x) for x in (datetime.date(2027, 1, 1), datetime.date(2024, 12, 30), datetime.date(2021, 1, 3),"
		" datetime.date(2020, 12, 31), datetime.datetime(2026, 12, 28, 10, 0), datetime.date(2026, 1, 4))]",
		"run",
	),
	(
		"qa append_number multi",
		'f = {"owner": "Administrator"}; r = append_number_if_name_exists("M5 Format Doc", "am", fieldname="title", filters=f); [r, f]',
		"run",
	),
	# ---- hash names and timestamps (what sql_normal replaces) -------------------------------
	(
		"qa hash name shape and timestamps",
		'e1 = ts_part(); d = series_doc("hs"); e2 = ts_part(); n = d.items[0].name;'
		' [len(n), n[:3] in (e1, e2), d.creation == d.modified, all(c.creation == d.creation and c.modified == d.modified for c in d.items),'
		' d.owner, d.modified_by, [c.owner for c in d.items]]',
		"run",
	),
	(
		"qa modified bumped by save and set_value",
		'd = series_doc("mb"); m0 = d.modified; c0 = d.creation; d.memo = "x"; d.save(); m1 = d.modified;'
		' frappe.client.set_value("M5 Series Doc", d.name, "memo", "y"); m2 = frappe.db.get_value("M5 Series Doc", d.name, "modified");'
		' frappe.db.set_value("M5 Series Doc", d.name, "memo", "z", update_modified=False); m3 = frappe.db.get_value("M5 Series Doc", d.name, "modified");'
		' [get_datetime(m1) > get_datetime(m0), get_datetime(m2) > get_datetime(m1), get_datetime(m3) == get_datetime(m2), get_datetime(frappe.db.get_value("M5 Series Doc", d.name, "creation")) == get_datetime(c0),'
		' get_datetime(frappe.db.get_value("M5 Series Item", d.items[0].name, "modified")) == get_datetime(m1),'
		' [type(x).__name__ for x in (m0, m1, m2, c0)]]',
		"run",
	),
	# ---- precision ----------------------------------------------------------------------------
	(
		"qa precision colon options",
		'r = get_field_precision(frappe._dict(fieldtype="Currency", precision=None, options="M5 Format Doc:ref:title", fieldname="amount"), frappe._dict(doctype="X", name="y", ref=D.name));'
		' [r, dict(frappe.local.field_currency)]',
		"run",
	),
	(
		"qa precision child parent lookup",
		'frappe.local.field_currency = None; c = frappe._dict(doctype="M5 Series Item", name="c1", parent=D.name, parenttype="M5 Series Doc");'
		' [frappe.get_precision("M5 Series Item", "amount", doc=c), dict(frappe.local.field_currency)]',
		"run",
	),
	(
		"qa precision unknown field",
		'frappe.get_precision("M5 Series Doc", "no_such_field")',
		"run",
	),
	(
		"qa precision bad currency format",
		'get_field_precision(frappe._dict(fieldtype="Currency", precision="", options=None), None, "NOPE")',
		"run",
	),
	# ---- get_new_doc ------------------------------------------------------------------------
	(
		"qa get_new_doc parent and copy",
		'p = frappe.new_doc("M5 Series Doc"); c = get_new_doc("M5 Series Item", parent_doc=p, parentfield="items", as_dict=True);'
		' a = get_new_doc("M5 Format Doc", as_dict=True); a["title"] = "x";'
		' [c, get_new_doc("M5 Format Doc", as_dict=True).get("title"), "M5 Format Doc" in frappe.local.new_doc_templates]',
		"run",
	),
	# ---- the document cache in one process ----------------------------------------------------
	(
		"qa get_cached_doc after db.set_value",
		'a = frappe.get_cached_doc("M5 Format Doc", D.name); frappe.db.set_value("M5 Format Doc", D.name, "title", "zz"); b = frappe.get_cached_doc("M5 Format Doc", D.name);'
		' [a is b, b.title, frappe.get_cached_value("M5 Format Doc", D.name, "title")]',
		"run",
	),
	(
		"qa get_cached_doc after db.set_value filters",
		'a = frappe.get_cached_doc("M5 Format Doc", D.name); frappe.db.set_value("M5 Format Doc", {"title": "iw"}, "title", "zw"); b = frappe.get_cached_doc("M5 Format Doc", D.name);'
		' [a is b, b.title]',
		"run",
	),
	(
		"qa get_cached_doc after delete",
		'a = frappe.get_cached_doc("M5 Format Doc", D.name); frappe.delete_doc("M5 Format Doc", D.name); frappe.get_cached_doc("M5 Format Doc", D.name)',
		"run",
	),
	(
		"qa get_cached_doc mutation",
		'a = frappe.get_cached_doc("M5 Format Doc", D.name); a.title = "mut"; [frappe.get_cached_doc("M5 Format Doc", D.name).title, frappe.get_cached_value("M5 Format Doc", D.name, "title")]',
		"run",
	),
	(
		"qa get_cached_doc dict arg",
		'x = frappe.get_cached_doc({"doctype": "M5 Format Doc", "title": "nd"}); y = frappe.get_cached_doc("M5 Format Doc", "None"); [x is y, y.title, x.name]',
		"run",
	),
	(
		"qa set_single_value then cached",
		'a = frappe.get_cached_doc("M5 Settings").title; frappe.db.set_single_value("M5 Settings", "title", "ss");'
		' [a, frappe.get_cached_doc("M5 Settings").title, frappe.get_single_value("M5 Settings", "title"), frappe.client_cache.get_doc("M5 Settings").title]',
		"run",
	),
	(
		"qa get_cached_doc Single forms",
		'[frappe.get_cached_doc("M5 Settings") is frappe.get_cached_doc("M5 Settings", "M5 Settings"), frappe.get_cached_doc("M5 Settings", None) is frappe.get_cached_doc("M5 Settings")]',
		"run",
	),
	# ---- frappe.client permissions: Guest and the clerk ----------------------------------------
	("qa Guest client.get", 'as_user("Guest", lambda: frappe.client.get("M5 Series Doc", D.name))', "run"),
	("qa Guest client.get Single", 'as_user("Guest", lambda: frappe.client.get("M5 Settings"))', "run"),
	("qa Guest client.insert", 'as_user("Guest", lambda: frappe.client.insert({"doctype": "M5 Format Doc", "title": "g"}))', "run"),
	("qa Guest client.set_value", 'as_user("Guest", lambda: frappe.client.set_value("M5 Format Doc", D.name, "title", "g2"))', "run"),
	("qa Guest client.delete", 'as_user("Guest", lambda: frappe.client.delete("M5 Format Doc", D.name))', "run"),
	("qa Guest client.delete child", 'as_user("Guest", lambda: frappe.client.delete("M5 Series Item", D.items[0].name))', "run"),
	("qa clerk client.delete child", 'as_user(CLERK, lambda: frappe.client.delete("M5 Series Item", D.items[0].name)); [c.item for c in frappe.get_doc("M5 Series Doc", D.name).items]', "run"),
	("qa clerk client.set_value Single", 'as_user(CLERK, lambda: frappe.client.set_value("M5 Settings", "M5 Settings", "title", "k"))', "run"),
	(
		"qa clerk client.insert child of Single",
		'as_user(CLERK, lambda: frappe.client.insert({"doctype": "M5 Series Item", "parenttype": "M5 Settings", "parent": "M5 Settings", "parentfield": "items", "item": "q"}))',
		"run",
	),
	("qa clerk client.insert", 'as_user(CLERK, lambda: frappe.client.insert({"doctype": "M5 Format Doc", "title": "ki"}))', "run"),
	("qa client.get filters empty", 'frappe.client.get("M5 Format Doc", filters={})["name"]', "run"),
	("qa client.get missing", 'frappe.client.get("M5 Format Doc", "M5F-none")', "run"),
	("qa client.set_value falsy value", 'd = series_doc("fv", ratio=5); r = frappe.client.set_value("M5 Series Doc", d.name, "ratio", 0); [r["ratio"], r["memo"]]', "run"),
	("qa client.set_value child field", 'frappe.client.set_value("M5 Series Doc", "x", "parenttype", "y")', "run"),
	# ---- bulk_insert ----------------------------------------------------------------------------
	(
		"qa bulk_insert chunk None",
		'docs = [frappe.get_doc({"doctype": "M5 Format Doc", "name": f"N-{i}", "title": "n"}) for i in range(3)];'
		' bulk_insert("M5 Format Doc", docs, chunk_size=None); [d.owner for d in docs]',
		"run",
	),
]


import os  # noqa: E402
import re  # noqa: E402
import sys  # noqa: E402

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from sql_normal import normalise  # noqa: E402, F401


# Cases that write documents: their statements are compared as tools/m5-lifecycle compares a
# lifecycle step, by full text but only the writes, locking reads and transaction control
# (keep); reads without a lock are not compared, since stock makes cache reads (hook lookups,
# Notification and Server Script metadata) RFrappe does not (docs/catalog/m5 records).
_WRITES = ("insert()", "fmt(", "series_doc(", ".save()", "client.insert", "client.set_value", "client.delete",
	"set_value(", "delete_doc", "bulk_insert")
# QA's cases also count counter and Single writes (update_counter, set_single_value) as writes.
_QA_WRITES = (*_WRITES, "update_counter", "set_single_value")
LIFECYCLE = {label for label, code, _ in CASES if any(w in code for w in _WRITES)} | {
	label for label, code, _ in QA_CASES if any(w in code for w in _QA_WRITES)
}
CASES = CASES + QA_CASES


def keep(sql):
	"""A statement tools/m5-lifecycle compares: a write, a locking read or transaction control."""
	low = " ".join(sql.split()).lower()
	if low in ("commit", "rollback") or low.startswith(("savepoint", "release savepoint", "rollback to")):
		return True
	if low.startswith(("insert", "update", "delete", "replace")):
		return True
	return low.startswith("select") and re.search(r"\bfor update\b", low) is not None
