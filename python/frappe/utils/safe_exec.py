"""`frappe.utils.safe_exec` (frappe:frappe/utils/safe_exec.py), BOT-03 batch 1c, decision 0008.

RestrictedPython compiles a script or an expression and CPython runs it, as in stock. What the guards
allow, which checks run and in what order is Rust's (`crates/frappe-py/src/safe_exec.rs`). Here are the
subclasses of library classes, the tables of names, the namespaces, and the frames that call `exec` and
`eval` under the file names stock gives them.

A name stock's namespaces hold and RFrappe has not built is a placeholder in the namespace only
(`_core.safe_not_built`): using one is recorded and raises NotImplementedError.
"""

import inspect
import io
import json
import mimetypes
from contextlib import contextmanager
from functools import cache

import orjson
import RestrictedPython.Guards
from RestrictedPython import PrintCollector, compile_restricted, safe_globals
from RestrictedPython.transformer import RestrictingNodeTransformer

import frappe
import frappe.exceptions
import frappe.integrations.utils
import frappe.utils
import frappe.utils.data
import frappe.website.utils
from frappe import _core
from frappe.core.utils import html2text
from frappe.handler import execute_cmd
from frappe.locale import get_date_format, get_number_format, get_time_format  # noqa: F401
from frappe.model import OPTIONAL_FIELDS  # noqa: F401  (the guards read it here)
from frappe.model.base_document import BaseDocument  # noqa: F401  (the guards read it here)
from frappe.model.mapper import get_mapped_doc
from frappe.model.rename_doc import rename_doc
from frappe.utils.background_jobs import enqueue, get_jobs  # noqa: F401  (is_job_queued reads it here)
from frappe.utils.caching import site_cache
from frappe.utils.inplacevar import protected_inplacevar
from frappe.utils.number_format import NumberFormat
from frappe.utils.response import json_handler
from frappe.www.printview import get_visible_columns


class ServerScriptNotEnabled(frappe.PermissionError):
	pass


ARGUMENT_NOT_SET = object()

SAFE_EXEC_CONFIG_KEY = "server_script_enabled"
SERVER_SCRIPT_FILE_PREFIX = "<serverscript>"
RENDER_EXEC_CONFIG_KEY = "disable_render_safe_exec"


class NamespaceDict(frappe._dict):
	"""A name that is missing gives a function that raises when it is called
	(frappe:frappe/utils/safe_exec.py:57-68)."""

	def __getattr__(self, key):
		value = self.get(key)
		if key in self and (value or not key.startswith("__")):
			return value

		def default_function(*args, **kwargs):
			raise AttributeError(f"module has no attribute '{key}'")

		return default_function


class FrappeTransformer(RestrictingNodeTransformer):
	"""frappe:frappe/utils/safe_exec.py:71-76: `_dict` is a name scripts may use."""

	def check_name(self, node, name, *args, **kwargs):
		if name != "_dict":
			return super().check_name(node, name, *args, **kwargs)


class FrappePrintCollector(PrintCollector):
	"""`print` in a script writes to the request's log (frappe:frappe/utils/safe_exec.py:79-86)."""

	def _call_print(self, *objects, **kwargs):
		with io.StringIO() as output:
			print(*objects, file=output, **kwargs)
			frappe.log(output.getvalue().strip())


def is_safe_exec_enabled() -> bool:
	"""frappe:frappe/utils/safe_exec.py:89-91: the bench's setting, never a site's."""
	return _core.safe_is_safe_exec_enabled()


def is_render_exec_enabled() -> bool:
	"""frappe:frappe/utils/safe_exec.py:94-95."""
	return _core.safe_is_render_exec_enabled()


# ---- scripts and expressions -----------------------------------------------------------------------


def safe_exec(
	script: str,
	_globals: dict | None = None,
	_locals: dict | None = None,
	*,
	restrict_commit_rollback: bool = False,
	script_filename: str | None = None,
):
	"""frappe:frappe/utils/safe_exec.py:98-131: run a script with a namespace of its own."""
	exec_globals, filename = _core.safe_exec_prepare(_globals, restrict_commit_rollback, script_filename)

	with safe_exec_flags():
		exec(_compile_code(script, filename=filename), exec_globals, _locals)

	return exec_globals, _locals


@site_cache(maxsize=32)
def _compile_code(script: str, filename: str, mode: str = "exec"):
	return compile_restricted(script, filename=filename, policy=FrappeTransformer, mode=mode)


def safe_eval(code, eval_globals=None, eval_locals=None):
	"""frappe:frappe/utils/safe_exec.py:139-152."""
	code, eval_globals, eval_locals = _core.safe_eval_prepare(code, eval_globals, eval_locals)

	return eval(_compile_code(code, filename="<safe_eval>", mode="eval"), eval_globals, eval_locals)


def expression_safe_globals():
	"""frappe:frappe/utils/safe_exec.py:155-160: `frappe.utils` for a condition, without the three
	utilities that write or read files."""
	excluded = ("map_trackers", "parse_and_map_trackers_from_url", "get_image_thumbnail_uri")
	utils = NamespaceDict({key: value for key, value in SAFE_DATA_UTILS.items() if key not in excluded})
	return NamespaceDict(frappe=NamespaceDict(utils=utils))


def _remove_excluded_utils(namespace, depth=0):
	return _core.safe_remove_excluded_utils(namespace, depth)


def _validate_safe_eval_syntax(code):
	return _core.safe_validate_syntax(code)


@contextmanager
def safe_exec_flags():
	"""Count the scripts in progress (frappe:frappe/utils/safe_exec.py:195-206)."""
	if frappe.flags.in_safe_exec is None:
		frappe.flags.in_safe_exec = 0

	frappe.flags.in_safe_exec += 1
	try:
		yield
	finally:
		frappe.flags.in_safe_exec -= 1


# ---- documents as plain data, for templates --------------------------------------------------------


class SafeDoc(frappe._dict):
	"""A document's values without its methods; the few that templates use are here
	(frappe:frappe/utils/safe_exec.py:209-305)."""

	def __init__(self, *args, **kwargs):
		super().__init__(*args, **kwargs)
		for key, value in self.items():
			if isinstance(value, list):
				self[key] = [self._child(row) if isinstance(row, dict) else row for row in value]

	def _child(self, row):
		child = SafeDoc(row)
		object.__setattr__(child, "parent_doc", self)
		return child

	def _meta(self):
		return frappe.get_meta(self.get("doctype")) if self.get("doctype") else None

	def _field(self, fieldname):
		meta = self._meta()
		return meta.get_field(fieldname) if meta else None

	def _parent(self):
		return getattr(self, "parent_doc", None) or self

	@property
	def meta(self):
		doctype = self.get("doctype")
		return safer_get_meta(doctype) if isinstance(doctype, str) else None

	def get_formatted(
		self, fieldname, doc=None, currency=None, absolute_value=False, translated=False, format=None
	):
		from frappe.utils.formatters import format_value

		df = self._field(fieldname)
		if not df:
			from frappe.model.meta import get_default_df

			df = get_default_df(fieldname)

		if df and df.fieldtype == "Currency" and not currency:
			if (currency_field := df.get("options")) and (value := self.get(currency_field)):
				currency = frappe.db.get_value("Currency", value, cache=True)

		val = self.get(fieldname)
		if translated:
			val = frappe._(val)

		doc = doc or self._parent()
		if (absolute_value or doc.get("absolute_value")) and isinstance(val, int | float):
			val = abs(val)

		return format_value(val, df=df, doc=doc, currency=currency, format=format)

	def get_label_from_fieldname(self, fieldname):
		df = self._field(fieldname)
		return frappe._(df.label) if df and df.label else None

	def in_format_data(self, fieldname):
		shown = self._parent().get("format_data_map")
		return fieldname in shown if shown else True

	def is_print_hide(self, fieldname, df=None, for_print=True):
		meta = self._meta()
		meta_df = meta.get_field(fieldname) if meta else None
		if meta_df and meta_df.get("__print_hide"):
			return True

		hide = 0
		if self.get(fieldname) == 0 and not (meta and meta.istable):
			hide = (df and df.print_hide_if_no_value) or (meta_df and meta_df.print_hide_if_no_value)
		if hide:
			return hide
		if df and df.print_hide is not None:
			return df.print_hide
		return meta_df.print_hide if meta_df else hide


def get_doc_as_dict(*args, **kwargs):
	"""frappe:frappe/utils/safe_exec.py:308-309."""
	return SafeDoc(frappe.get_doc(*args, **kwargs).as_dict())


def safer_get_last_doc(*args, **kwargs):
	"""frappe:frappe/utils/safe_exec.py:312-313."""
	return SafeDoc(frappe.get_last_doc(*args, **kwargs).as_dict())


def safer_get_cached_doc(*args, **kwargs):
	"""frappe:frappe/utils/safe_exec.py:316-317."""
	return SafeDoc(frappe.get_cached_doc(*args, **kwargs).as_dict())


# ---- reads for templates ---------------------------------------------------------------------------


def remove_unsafe_fields(fields):
	"""frappe:frappe/utils/safe_exec.py:320-321."""
	return _core.safe_remove_excluded_fields(fields)


def safe_get_list(*args, **kwargs):
	"""frappe:frappe/utils/safe_exec.py:324-337."""
	return _core.safe_get_list(args, kwargs)


def safe_get_all(*args, **kwargs):
	"""frappe:frappe/utils/safe_exec.py:340-345."""
	kwargs["ignore_permissions"] = True
	kwargs.setdefault("limit_page_length", 0)

	return safe_get_list(*args, **kwargs)


def safer_get_meta(doctype, cached=True):
	"""frappe:frappe/utils/safe_exec.py:348-353."""
	return _core.safer_get_meta(doctype, cached)


def safer_log_error(
	title=None, message=None, reference_doctype=None, reference_name=None, *, defer_insert=False
):
	"""frappe:frappe/utils/safe_exec.py:356-372."""
	return _core.safer_log_error(title, message, reference_doctype, reference_name, defer_insert)


def safer_get_visible_columns(data, _table_meta, df):
	"""frappe:frappe/utils/safe_exec.py:375-382."""
	return _core.safer_get_visible_columns(data, df)


def safe_get_value(*args, **kwargs):
	"""frappe:frappe/utils/safe_exec.py:385-387."""
	return _core.safe_db_read("get_value", args, kwargs)


def safe_get_single_value(*args, **kwargs):
	"""frappe:frappe/utils/safe_exec.py:390-392."""
	return _core.safe_db_read("get_single_value", args, kwargs)


def safe_render_template(*args, **kwargs):
	"""frappe:frappe/utils/safe_exec.py:395-397: a template rendered by a template gets the smaller
	namespace, whatever it asks for."""
	kwargs.pop("restrict_globals", None)
	return frappe.render_template(*args, restrict_globals=True, **kwargs)


# ---- requests a script sends -----------------------------------------------------------------------

ALLOWED_SCHEMES = frozenset({"http", "https"})
SAFE_REQUEST_TIMEOUT = (10, 300)  # to connect, and between two pieces of the answer


class BlockedRequest(frappe.ValidationError):
	pass


def validate_request_address(ip: str):
	"""frappe:frappe/utils/safe_exec.py:410-419."""
	return _core.safe_validate_request_address(ip)


def validate_request_url(url: str):
	"""frappe:frappe/utils/safe_exec.py:422-450."""
	return _core.safe_validate_request_url(url)


@cache
def _get_ssrf_guarded_adapter_class():
	"""An adapter that checks the address of every hop, and again the address the socket reached:
	a redirect and a name that resolves to something else are both seen only here
	(frappe:frappe/utils/safe_exec.py:453-497)."""
	from requests.adapters import HTTPAdapter
	from urllib3.connection import HTTPConnection, HTTPSConnection
	from urllib3.connectionpool import HTTPConnectionPool, HTTPSConnectionPool

	class Guarded:
		def _new_conn(self):
			sock = super()._new_conn()
			try:
				validate_request_address(sock.getpeername()[0])
			except Exception:
				sock.close()
				raise
			return sock

	class GuardedHTTPConnection(Guarded, HTTPConnection):
		pass

	class GuardedHTTPSConnection(Guarded, HTTPSConnection):
		pass

	class GuardedHTTPConnectionPool(HTTPConnectionPool):
		ConnectionCls = GuardedHTTPConnection

	class GuardedHTTPSConnectionPool(HTTPSConnectionPool):
		ConnectionCls = GuardedHTTPSConnection

	class SSRFGuardedAdapter(HTTPAdapter):
		def init_poolmanager(self, *args, **kwargs):
			super().init_poolmanager(*args, **kwargs)
			self.poolmanager.pool_classes_by_scheme = {
				"http": GuardedHTTPConnectionPool,
				"https": GuardedHTTPSConnectionPool,
			}

		def send(self, request, **kwargs):
			if kwargs.get("proxies"):
				raise BlockedRequest("Proxied requests are not permitted")
			validate_request_url(request.url)
			return super().send(request, **kwargs)

	return SSRFGuardedAdapter


def get_safe_request_session():
	"""frappe:frappe/utils/safe_exec.py:500-507: the environment's proxies are not used, because the
	guard cannot see where they send a request."""
	from requests.adapters import Retry

	adapter = _get_ssrf_guarded_adapter_class()(max_retries=Retry(total=5, status_forcelist=[500]))
	session = frappe.utils.get_request_session(adapter=adapter)
	session.trust_env = False
	return session


def make_safe_request(method: str, url: str, **kwargs):
	"""frappe:frappe/utils/safe_exec.py:510-514."""
	return _core.safe_make_request(method, url, kwargs)


def make_safe_get_request(url: str, **kwargs):
	return make_safe_request("GET", url, **kwargs)


def make_safe_post_request(url: str, **kwargs):
	return make_safe_request("POST", url, **kwargs)


def make_safe_put_request(url: str, **kwargs):
	return make_safe_request("PUT", url, **kwargs)


def make_safe_patch_request(url: str, **kwargs):
	return make_safe_request("PATCH", url, **kwargs)


def make_safe_delete_request(url: str, **kwargs):
	return make_safe_request("DELETE", url, **kwargs)


# ---- the namespaces --------------------------------------------------------------------------------


def render_safe_globals():
	"""The smaller namespace, which only reads (frappe:frappe/utils/safe_exec.py:537-670)."""
	local = frappe.local
	if frappe.db:
		date_format, time_format, number_format = _core.locale_formats()
	else:
		date_format = "yyyy-mm-dd"
		time_format = "HH:mm:ss"
		number_format = NumberFormat.from_string("#,###.##")

	form_dict = getattr(local, "form_dict", frappe._dict())
	if "_" in form_dict:
		del local.form_dict["_"]

	session = getattr(local, "session", None)
	session_data = session and getattr(session, "data", None)
	user = (session and session.user) or "Guest"
	request = getattr(local, "request", None)
	website = frappe.website.utils

	out = NamespaceDict(
		json=NamespaceDict(loads=json.loads, dumps=json.dumps),
		orjson=SAFE_ORJSON,
		as_json=frappe.as_json,
		dict=dict,
		log=frappe.log,
		_dict=frappe._dict,
		args=form_dict,
		frappe=NamespaceDict(
			flags=frappe._dict(),
			format=frappe.format_value,
			format_value=frappe.format_value,
			date_format=date_format,
			time_format=time_format,
			number_format=number_format,
			format_date=frappe.utils.data.global_date_format,
			form_dict=form_dict,
			bold=frappe.bold,
			errprint=frappe.errprint,
			qb=frappe.qb,
			get_meta=safer_get_meta,
			get_doc=get_doc_as_dict,
			get_last_doc=safer_get_last_doc,
			get_cached_doc=safer_get_cached_doc,
			get_list=safe_get_list,
			get_all=safe_get_all,
			get_hooks=get_hooks,
			get_system_settings=frappe.get_system_settings,
			utils=frappe._dict({**SAFE_DATA_UTILS, **SAFE_USER_UTILS}),
			get_url=frappe.utils.get_url,
			render_template=safe_render_template,
			msgprint=frappe.msgprint,
			throw=frappe.throw,
			user=user,
			get_fullname=frappe.utils.get_fullname,
			get_gravatar=frappe.utils.get_gravatar_url,
			get_identicon=_core.safe_not_built("frappe.get_identicon"),
			full_name=session_data.full_name if session_data else "Guest",
			session=frappe._dict(user=user, csrf_token=session_data.csrf_token if session_data else ""),
			request=frappe._dict(path=request.path if request else ""),
			make_get_request=make_safe_get_request,
			socketio_port=frappe.conf.socketio_port,
			sanitize_html=frappe.utils.sanitize_html,
			log_error=safer_log_error,
			log=frappe.log,
			db=NamespaceDict(
				get_list=safe_get_list,
				get_all=safe_get_all,
				get_value=safe_get_value,
				get_single_value=safe_get_single_value,
				get_default=frappe.db.get_default,
				exists=frappe.db.exists,
				count=frappe.db.count,
				escape=frappe.db.escape,
				sql=read_sql,
			),
			website=NamespaceDict(
				abs_url=website.abs_url,
				extract_title=website.extract_title,
				get_boot_data=_core.safe_not_built("frappe.website.get_boot_data"),
				get_home_page=_core.safe_not_built("frappe.website.get_home_page"),
				get_html_content_based_on_type=website.get_html_content_based_on_type,
			),
			lang=getattr(local, "lang", "en"),
			json_handler=json_handler,
		),
		style=frappe._dict(border_color="#d1d8dd"),
		get_toc=_core.safe_not_built("get_toc"),
		get_next_link=_core.safe_not_built("get_next_link"),
		_=frappe._,
		scrub=frappe.scrub,
		guess_mimetype=mimetypes.guess_type,
		html2text=html2text,
		dev_server=frappe._dev_server,
		get_visible_columns=safer_get_visible_columns,
	)

	out.frappe.update(SAFE_EXCEPTIONS)
	if frappe.response:
		out.frappe.response = frappe.response

	# RestrictedPython's names, then the guards its compiled code calls, then Python's own builtins:
	# a later name replaces an earlier one, in stock's order.
	out.update(safe_globals)
	out.update(
		_write_=_write,
		_getitem_=_getitem,
		_getattr_=_getattr_for_safe_exec,
		_print_=FrappePrintCollector,
		_getiter_=iter,
		_iter_unpack_sequence_=RestrictedPython.Guards.guarded_iter_unpack_sequence,
		_inplacevar_=protected_inplacevar,
	)
	out.update(get_python_builtins())

	return out


def exec_safe_globals():
	"""The whole namespace, which can also write (frappe:frappe/utils/safe_exec.py:673-728)."""
	out = render_safe_globals()
	out.frappe.update(
		call=call_whitelisted_function,
		get_meta=frappe.get_meta,
		copy_doc=frappe.copy_doc,
		new_doc=frappe.new_doc,
		get_doc=frappe.get_doc,
		get_mapped_doc=get_mapped_doc,
		rename_doc=rename_doc,
		delete_doc=frappe.delete_doc,
		sendmail=_core.safe_not_built("frappe.sendmail"),
		get_print=_core.safe_not_built("frappe.get_print"),
		attach_print=_core.safe_not_built("frappe.attach_print"),
		make_post_request=make_safe_post_request,
		make_put_request=make_safe_put_request,
		make_patch_request=make_safe_patch_request,
		make_delete_request=make_safe_delete_request,
		log_error=frappe.log_error,
		get_list=frappe.get_list,
		get_all=frappe.get_all,
		get_cached_doc=frappe.get_cached_doc,
		get_last_doc=frappe.get_last_doc,
		render_template=frappe.render_template,
		enqueue=safe_enqueue,
		is_job_queued=is_job_queued,
	)
	db = frappe.db
	out.frappe.db.update(
		get_list=frappe.get_list,
		get_all=frappe.get_all,
		get_value=db.get_value,
		set_value=db.set_value,
		get_single_value=db.get_single_value,
		add_index=db.add_index,
		commit=db.commit,
		rollback=db.rollback,
		after_commit=db.after_commit,
		before_commit=db.before_commit,
		after_rollback=db.after_rollback,
		before_rollback=db.before_rollback,
	)
	out.update(
		run_script=run_script,
		FrappeClient=FrappeClient,
		get_visible_columns=get_visible_columns,
	)
	return out


class FrappeClient:
	"""A class in stock's namespace (frappe:frappe/frappeclient.py:28-407), not built: making one says so, and so
	does each of its names (crates/frappe-py/src/stock_attributes.txt)."""

	__module__ = "frappe.frappeclient"

	def __new__(cls, *args, **kwargs):
		return _core.safe_not_built("FrappeClient")(*args, **kwargs)


def is_job_queued(job_name, queue="default"):
	"""frappe:frappe/utils/safe_exec.py:777-785."""
	return _core.safe_is_job_queued(job_name, queue)


def safe_enqueue(function, **kwargs):
	"""frappe:frappe/utils/safe_exec.py:788-797."""
	return enqueue("frappe.utils.safe_exec.call_whitelisted_function", function=function, **kwargs)


def call_whitelisted_function(function, **kwargs):
	"""frappe:frappe/utils/safe_exec.py:800-803."""
	return call_with_form_dict(lambda: execute_cmd(function), kwargs)


def run_script(script, **kwargs):
	"""frappe:frappe/utils/safe_exec.py:806-809."""
	return call_with_form_dict(lambda: frappe.get_doc("Server Script", script).execute_method(), kwargs)


def call_with_form_dict(function, kwargs):
	"""frappe:frappe/utils/safe_exec.py:812-821."""
	return _core.safe_call_with_form_dict(function, kwargs)


def get_python_builtins():
	"""frappe:frappe/utils/safe_exec.py:833-851."""
	allowed = (
		abs, all, any, bool, dict, enumerate, isinstance, issubclass, list, max, min, range, set, sorted, sum, tuple
	)  # fmt: skip
	return {builtin.__name__: builtin for builtin in allowed}


def get_hooks(hook: str | None = None, default=None, app_name: str | None = None) -> frappe._dict:
	"""frappe:frappe/utils/safe_exec.py:854-862."""
	return _core.safe_get_hooks(hook, default, app_name)


def read_sql(query, *args, **kwargs):
	"""frappe:frappe/utils/safe_exec.py:865-869."""
	return _core.safe_read_sql(query, args, kwargs)


def check_safe_sql_query(query: str, throw: bool = True) -> bool:
	"""frappe:frappe/utils/safe_exec.py:872-895."""
	return _core.safe_check_sql_query(query, throw)


# ---- the guards ------------------------------------------------------------------------------------


def _getitem(obj, key):
	return _core.safe_getitem(obj, key)


EXCLUDED_EXPRESSION_UTILS = (
	frappe.utils.data.map_trackers,
	frappe.utils.data.parse_and_map_trackers_from_url,
	frappe.utils.data.get_image_thumbnail_uri,
)

EXPRESSION_DOCUMENT_METHODS = _core.safe_expression_document_methods()

UNSAFE_ATTRIBUTES = _core.safe_refused_attributes()


def _getattr_for_safe_exec(object, name, default=None):
	return _core.safe_getattr_script(object, name, default)


def _get_attr_for_eval(object, name, default=ARGUMENT_NOT_SET):
	return _core.safe_getattr_eval(object, name, default, ARGUMENT_NOT_SET)


def _get_document_field(doc, fieldname, *args, **kwargs):
	return _core.safe_get_document_field(doc, fieldname, args, kwargs)


def _write(obj):
	return _core.safe_write(obj)


# ---- the tables of names ---------------------------------------------------------------------------


def get_module_properties(module, filter_method):
	"""frappe:frappe/utils/safe_exec.py:1031-1041."""
	return {k: v for k, v in module.__dict__.items() if not k.startswith("_") and filter_method(v)}


# frappe:frappe/utils/safe_exec.py:1044-1165: the utilities of `frappe.utils.data` a script may use
VALID_UTILS = (
	"DATE_FORMAT",
	"TIME_FORMAT",
	"DATETIME_FORMAT",
	"is_invalid_date_string",
	"getdate",
	"get_datetime",
	"to_timedelta",
	"get_timedelta",
	"add_to_date",
	"add_days",
	"add_months",
	"add_years",
	"date_diff",
	"month_diff",
	"time_diff",
	"time_diff_in_seconds",
	"time_diff_in_hours",
	"now_datetime",
	"get_timestamp",
	"get_eta",
	"get_system_timezone",
	"convert_utc_to_system_timezone",
	"now",
	"nowdate",
	"today",
	"nowtime",
	"get_first_day",
	"get_quarter_start",
	"get_quarter_ending",
	"get_first_day_of_week",
	"get_year_start",
	"get_year_ending",
	"get_last_day_of_week",
	"get_last_day",
	"get_time",
	"get_datetime_in_timezone",
	"get_datetime_str",
	"get_date_str",
	"get_time_str",
	"get_user_date_format",
	"get_user_time_format",
	"format_date",
	"format_time",
	"format_datetime",
	"format_duration",
	"get_weekdays",
	"get_weekday",
	"get_timespan_date_range",
	"global_date_format",
	"has_common",
	"flt",
	"cint",
	"floor",
	"ceil",
	"cstr",
	"rounded",
	"remainder",
	"safe_div",
	"round_based_on_smallest_currency_fraction",
	"encode",
	"parse_val",
	"fmt_money",
	"get_number_format_info",
	"money_in_words",
	"in_words",
	"is_html",
	"is_image",
	"get_thumbnail_base64_for_image",
	"get_image_thumbnail_uri",
	"image_to_base64",
	"pdf_to_base64",
	"strip_html",
	"escape_html",
	"pretty_date",
	"comma_or",
	"comma_and",
	"comma_sep",
	"new_line_sep",
	"filter_strip_join",
	"add_trackers_to_url",
	"parse_and_map_trackers_from_url",
	"map_trackers",
	"get_url",
	"get_host_name_from_request",
	"url_contains_port",
	"get_host_name",
	"get_link_to_form",
	"get_link_to_report",
	"get_absolute_url",
	"get_url_to_form",
	"get_url_to_list",
	"get_url_to_report",
	"get_url_to_report_with_filters",
	"evaluate_filters",
	"compare",
	"get_filter",
	"make_filter_tuple",
	"make_filter_dict",
	"sanitize_column",
	"scrub_urls",
	"expand_relative_urls",
	"quoted",
	"quote_urls",
	"unique",
	"strip",
	"to_markdown",
	"md_to_html",
	"markdown",
	"is_subset",
	"generate_hash",
	"formatdate",
	"get_user_info_for_avatar",
	"get_abbr",
	"get_month",
	"sha256_hash",
	"parse_json",
	"orjson_dumps",
)


SAFE_DATA_UTILS = {key: frappe.utils.data.__dict__[key] for key in VALID_UTILS}

SAFE_USER_UTILS = {
	key: getattr(frappe.utils, key)
	for key in (
		"get_fullname",
		"get_email_address",
		"get_email_addresses",
		"get_formatted_email",
		"get_user_display_id",
		"get_user_by_email",
		"get_mail_sender",
	)
}

WHITELISTED_SAFE_EVAL_GLOBALS = {
	"int": int,
	"float": float,
	"long": int,
	"round": round,
	"_getattr_": _get_attr_for_eval,
	"_getitem_": _getitem,
	"_getiter_": iter,
	"_iter_unpack_sequence_": RestrictedPython.Guards.guarded_iter_unpack_sequence,
	"_inplacevar_": protected_inplacevar,
}

SAFE_ORJSON = NamespaceDict(
	loads=orjson.loads,
	dumps=orjson.dumps,
	**{key: value for key, value in vars(orjson).items() if key.startswith("OPT_")},
)

SAFE_EXCEPTIONS = get_module_properties(
	frappe.exceptions, lambda obj: inspect.isclass(obj) and issubclass(obj, Exception)
)

get_safe_globals = exec_safe_globals


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise NotImplementedError(f"frappe.utils.safe_exec.{name} is not implemented in RFrappe yet")
