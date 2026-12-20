"""The corpus of tools/db-diff (BOT-03 batch 2a): `frappe.qb`, `frappe.query_builder`, `frappe.db`
and `frappe.database`.

Each case is (label, code, mode). `code` runs with `frappe`, the names below and the scratch
DocType in scope; its last line is an expression, the case's value. mode:
  "walk": the value is a query or term; its `walk()` (text and params) and `get_sql()` are
          recorded, nothing runs;
  "run":  the value is recorded as typed values, recursively;
  "both": a query: walk and get_sql recorded, then `run()`'s result.
Every case's statements are compared by full text from MariaDB's general log, and the transaction
is rolled back after each (outside the compared window).

The shapes are those of ERPNext, CRM and HRMS call sites (cited by `app:path:line`), on tables
every Frappe site has, plus edge cases. Tables only the apps have appear in walk cases only. The
scratch table `tabDbDiff Scratch` is created by the worker and dropped at the end, on both sites.
"""

SCRATCH = "DbDiff Scratch"

PRELUDE = '''
from pypika.terms import ExistsCriterion, Function
from frappe.query_builder import Case, Criterion, DocType, Field, Interval, Order, Table, Tuple, CustomFunction
from frappe.query_builder import functions as fn
from pypika.analytics import RowNumber
from pypika.terms import Bracket, EmptyCriterion
from frappe.query_builder.custom import ConstantColumn, GROUP_CONCAT, Month, Quarter, Year
from frappe.query_builder.terms import SubQuery, ParameterizedValueWrapper, NamedParameterWrapper
from frappe.database.query import RawCriterion
from frappe.database.operator_map import OPERATOR_MAP
from frappe.database.schema import get_definition, validate_column_name
from frappe.database.utils import drop_index_if_exists
import datetime
from decimal import Decimal

ToDo = frappe.qb.DocType("ToDo")
DT = frappe.qb.DocType("DocType")
DF = frappe.qb.DocType("DocField")
Role = frappe.qb.DocType("Role")
Deal = frappe.qb.DocType("CRM Deal")
Lead = frappe.qb.DocType("CRM Lead")
Status = frappe.qb.DocType("CRM Deal Status")
SLE = frappe.qb.DocType("Stock Ledger Entry")
SI = frappe.qb.DocType("Sales Invoice")
SII = frappe.qb.DocType("Sales Invoice Item")
Emp = frappe.qb.DocType("Employee")
Att = frappe.qb.DocType("Attendance")
S = frappe.qb.DocType("DbDiff Scratch")


# crm:crm/api/dashboard.py:17-19
class TimestampDiff(Function):
	def __init__(self, unit, start, end, **kwargs):
		super().__init__("TIMESTAMPDIFF", unit, start, end, **kwargs)
'''

# Warmed before the cases, outside the compared windows (recorded in
# docs/catalog/batch-2a-deviations.txt): the user's time format, which reads the Language
# document (stock: client_cache.get_doc and the document loader), and System Settings, which stock
# keeps in the shared cache and RFrappe reads once per process; and the Currency meta, which
# stock keeps in the shared cache and RFrappe per process (batch-2b-deviations.txt, 6); and the
# Translation meta, which frappe.get_all("Translation") in the translation reader needs (the
# "invalid DocType" case's message translates on a cold cache).
WARM = '''
frappe.qb.from_(ToDo).select(ToDo.name).where(ToDo.role == datetime.time(9, 30)).walk()
OPERATOR_MAP["timespan"](ToDo.date, "last week")
frappe.get_meta("Currency")
frappe.get_meta("Translation")
'''

# Run before a case, outside its window, before FORGET: the case's own call, so that only the
# key FORGET drops is cold when the window opens.
SETUP = {
	# the warm path, explicitly: both parents read once, so both are in the shared cache
	"get_default parent": "(frappe.db.get_default('desktop:home_page', 'Administrator'), frappe.db.get_default('x', 'No Such Parent'))",
}

# Shared client-cache keys a case drops before it runs (outside the window), on both sides.
FORGET = {
	"cold defaults: fmt_money money_in_words": ["defaults::__default"],
	"cold defaults: get_default parent": ["defaults::Administrator", "defaults::No Such Parent"],
}

LOCK_WAIT = (
	"L = frappe.database.get_db(host=frappe.conf.db_host, port=frappe.conf.db_port, user=frappe.conf.db_user,"
	" password=frappe.conf.db_password, cur_db_name=frappe.conf.db_name)\n"
	"L.sql(\"select name from tabRole where name = 'Guest' for update\")\n"
	"frappe.db.sql('set session innodb_lock_wait_timeout = 1')\n"
	"try:\n"
	"\tfrappe.qb.from_(Role).select(Role.name).where(Role.name == 'Guest').for_update().run()\n"
	"except Exception as e:\n"
	"\tr = [type(e).__module__ + '.' + type(e).__qualname__, [str(a) for a in e.args], type(e.__cause__).__name__]\n"
	"finally:\n"
	"\tfrappe.db.sql('set session innodb_lock_wait_timeout = 50')\n"
	"\tL.rollback()\n"
	"\tL.close()\n"
)

DUPLICATE = (
	"frappe.db.savepoint('dup_sp')\n"
	"try:\n"
	"\tfrappe.db.sql(\"insert into tabRole (name, role_name) values ('Guest', 'Guest')\")\n"
	"except Exception as e:\n"
	"\tr = [type(e).__module__ + '.' + type(e).__qualname__, e.args[0], bool(frappe.db.is_duplicate_entry(e))]\n"
	"frappe.db.rollback(save_point='dup_sp')\n"
	"r.append(frappe.db.sql(\"select name from tabRole where name = 'Guest'\"))\n"
)

CASES = [
	# ---- frappe.qb: builders and terms (walk) -------------------------------------------------
	("qb.from_ str select where", 'frappe.qb.from_("ToDo").select("name", "status").where(Field("status") == "Open")', "walk"),
	("qb.from_ DocType orderby limit", "frappe.qb.from_(ToDo).select(ToDo.name).where(ToDo.allocated_to == 'a@b.c').orderby(ToDo.modified, order=Order.desc).limit(5)", "walk"),
	("qb.asc/desc", "frappe.qb.from_(ToDo).select(ToDo.name).orderby(ToDo.date, order=frappe.qb.desc).orderby(ToDo.name, order=frappe.qb.asc)", "walk"),
	("qb.Field", 'frappe.qb.from_(ToDo).select(frappe.qb.Field("name")).where(frappe.qb.Field("status").isin(["Open", "Closed"]))', "walk"),
	("qb.select no from", "frappe.qb.select(fn.Now())", "walk"),
	# erpnext:erpnext/stock/stock_ledger.py shapes: joins, aggregates, group by
	("join groupby having", "frappe.qb.from_(SI).inner_join(SII).on(SII.parent == SI.name).select(SI.customer, fn.Sum(SII.amount).as_('total'), fn.Count('*')).where((SI.docstatus == 1) & (SI.posting_date.between('2026-01-01', '2026-12-31'))).groupby(SI.customer).having(fn.Sum(SII.amount) > 100)", "walk"),
	("left_join isnull coalesce", "frappe.qb.from_(Emp).left_join(Att).on((Att.employee == Emp.name) & (Att.attendance_date == datetime.date(2026, 12, 1))).select(Emp.name, fn.Coalesce(Att.status, 'Absent')).where(Att.name.isnull())", "walk"),
	("ifnull max min avg", "frappe.qb.from_(SLE).select(fn.IfNull(fn.Max(SLE.posting_date), ''), fn.Min(SLE.qty_after_transaction), fn.Avg(SLE.valuation_rate)).where(SLE.is_cancelled == 0)", "walk"),
	("qb.avg", "frappe.qb.avg", "run"),
	("abs round floor", "frappe.qb.from_(SLE).select(fn.Abs(SLE.actual_qty), fn.Round(SLE.stock_value, 2), fn.Floor(SLE.actual_qty))", "walk"),
	("lower concat concat_ws replace substring nullif", "frappe.qb.from_(ToDo).select(fn.Lower(ToDo.description), fn.Concat(ToDo.name, ' - ', ToDo.status), fn.Concat_ws(', ', ToDo.name, ToDo.status), fn.Replace(ToDo.name, 'a', 'b'), fn.Substring(ToDo.name, 1, 3), fn.NullIf(ToDo.status, ''))", "walk"),
	("date curdate now extract", "frappe.qb.from_(ToDo).select(fn.Date(ToDo.modified), fn.CurDate(), fn.Now(), fn.Extract('year', ToDo.date))", "walk"),
	("dateformat unixtimestamp timestamp combinedatetime", "frappe.qb.from_(ToDo).select(fn.DateFormat(ToDo.date, '%Y-%m'), fn.UnixTimestamp(ToDo.modified), fn.Timestamp(ToDo.date), fn.Timestamp(ToDo.date, '10:00:00'), fn.CombineDatetime(ToDo.date, '09:00:00'))", "walk"),
	("locate cast varchar cast date", "frappe.qb.from_(ToDo).select(fn.Locate('x', ToDo.name), fn.Cast_(ToDo.priority, 'varchar'), fn.Cast_(ToDo.modified, 'date'))", "walk"),
	("group_concat separator", "frappe.qb.from_(ToDo).select(GROUP_CONCAT(ToDo.name).as_('names'), GROUP_CONCAT(ToDo.status, alias='s').separator(';'))", "walk"),
	("month quarter year", "frappe.qb.from_(ToDo).select(Month(ToDo.date), Quarter(ToDo.date), Year(ToDo.date, alias='y'))", "walk"),
	("constant column", "frappe.qb.from_(ToDo).select(ToDo.name, ConstantColumn('ToDo').as_('doctype'), ConstantColumn(1))", "walk"),
	("interval", "frappe.qb.from_(ToDo).select(ToDo.name).where(ToDo.modified > fn.Now() - Interval(days=7))", "walk"),
	("case when else", "frappe.qb.from_(ToDo).select(Case().when(ToDo.status == 'Open', 1).when(ToDo.status == 'Closed', 2).else_(0).as_('s'))", "walk"),
	("criterion any all", "frappe.qb.from_(ToDo).select(ToDo.name).where(Criterion.any([ToDo.status == 'Open', ToDo.priority == 'High']) & Criterion.all([ToDo.name.like('a%'), ToDo.name.not_like('%b')]))", "walk"),
	("qb.terms.Criterion.any", "frappe.qb.from_(ToDo).select(ToDo.name).where(frappe.qb.terms.Criterion.any([ToDo.status == 'Open']))", "walk"),
	("tuple isin", "frappe.qb.from_(ToDo).select(ToDo.name).where(Tuple(ToDo.reference_type, ToDo.reference_name).isin([('User', 'a'), ('Role', 'b')]))", "walk"),
	("notin regexp", "frappe.qb.from_(ToDo).select(ToDo.name).where(ToDo.status.notin(['Cancelled']) & ToDo.name.regexp('^[a-z]+$'))", "walk"),
	("literal value", "frappe.qb.from_(ToDo).select(frappe.qb.terms.LiteralValue('1 AS one'))", "walk"),
	("value wrappers", "frappe.qb.from_(ToDo).select(frappe.qb.terms.ValueWrapper('x'), ParameterizedValueWrapper(3)).where(ToDo.name == frappe.qb.terms.ValueWrapper('y'))", "walk"),
	("subquery isin", "frappe.qb.from_(ToDo).select(ToDo.name).where(ToDo.allocated_to.isin(SubQuery(frappe.qb.from_('User').select('name').where(Field('enabled') == 1))))", "walk"),
	("subquery from", "frappe.qb.from_(SubQuery(frappe.qb.from_(ToDo).select(ToDo.name), alias='t')).select('*')", "walk"),
	("aliased with_", "frappe.qb.with_(frappe.qb.from_(ToDo).select(ToDo.name), 'q').from_(frappe.query_builder.AliasedQuery('q')).select('*')", "walk"),
	("customfunction", "frappe.qb.from_(ToDo).select(CustomFunction('DATEDIFF', ['a', 'b'])(ToDo.date, fn.CurDate()))", "walk"),
	("datepart joinType", "frappe.qb.from_(ToDo).join(DT, how=frappe.query_builder.JoinType.left).on(DT.name == ToDo.reference_type).select(fn.Extract(frappe.query_builder.DatePart.month, ToDo.date))", "walk"),
	("for update skip locked distinct", "frappe.qb.from_(ToDo).select(ToDo.name).distinct().where(ToDo.name == 'x').for_update(skip_locked=True)", "walk"),
	("values of every type", "frappe.qb.from_(ToDo).select(ToDo.name).where((ToDo.date == datetime.date(2026, 1, 2)) & (ToDo.modified > datetime.datetime(2026, 1, 2, 3, 4, 5, 6)) & (ToDo.priority == None) & (ToDo.name != True) & (ToDo.description == Decimal('1.50')) & (ToDo.status == 1.5) & (ToDo.role == datetime.time(9, 30)) & (ToDo.color == datetime.timedelta(hours=26, minutes=3, seconds=4, microseconds=5)))", "walk"),
	("timedelta whole seconds", "frappe.qb.from_(ToDo).select(ToDo.name).where(ToDo.color == datetime.timedelta(seconds=3725))", "walk"),
	("string with quotes and percent", "frappe.qb.from_(ToDo).select(ToDo.name).where(ToDo.description == \"it's 100% `x`\")", "walk"),
	("update set where", "frappe.qb.update(ToDo).set(ToDo.status, 'Closed').set(ToDo.modified, datetime.datetime(2026, 1, 1)).where(ToDo.name == 'x')", "walk"),
	("update str", "frappe.qb.update('ToDo').set('status', 'Open').where(Field('name').isin(['a', 'b']))", "walk"),
	# erpnext:erpnext/patches/v14_0/set_pick_list_status.py:15-24
	("update set case", "frappe.qb.update(ToDo).set(ToDo.status, frappe.qb.terms.Case().when(ToDo.priority == 'High', 'Open').else_('Closed'))", "walk"),
	("into insert", "frappe.qb.into(ToDo).columns('name', 'status').insert(('a', 'Open'), ('b', 'Closed'))", "walk"),
	("into str ignore", "frappe.qb.into('ToDo').columns('name').insert('a').ignore()", "walk"),
	("delete", "frappe.qb.from_(ToDo).delete().where(ToDo.name == 'zz')", "walk"),
	# decision 0006 probe: ExistsCriterion inside .where, walked (erpnext:erpnext/patches/v14_0/set_pick_list_status.py:26-44)
	("0006 ExistsCriterion where walk", "frappe.qb.update(DT).set(DT.custom, 0).where((ExistsCriterion(frappe.qb.from_(DF).select(DF.name).where((DF.parent == DT.name) & (DF.fieldtype == 'Table'))) | ExistsCriterion(frappe.qb.from_(Role).select(Role.name).where(Role.name == DT.name))).negate() & (DT.issingle == 1))", "walk"),
	# decision 0006 probe: CRM's TimestampDiff rendered with get_sql() (crm:crm/api/dashboard.py:568-570)
	("0006 CRM TimestampDiff get_sql", "TimestampDiff(frappe.qb.terms.LiteralValue('DAY'), fn.Coalesce(Lead.creation, Deal.creation), Deal.closed_date).get_sql()", "run"),
	("0006 CRM TimestampDiff in query", "frappe.qb.from_(Deal).join(Status).on(Deal.status == Status.name).left_join(Lead).on(Deal.lead == Lead.name).select(fn.Avg(TimestampDiff(frappe.qb.terms.LiteralValue('DAY'), Deal.creation, Deal.closed_date)).as_('d')).where(Deal.closed_date >= '2026-01-01')", "walk"),
	# decision 0006 probe: get_sql's quoting options
	("0006 get_sql quote_char None", "frappe.qb.from_(ToDo).select(ToDo.name).where(ToDo.status == 'Open').get_sql(quote_char=None)", "run"),
	("0006 get_sql with_namespace", "frappe.qb.from_(ToDo).join(DT).on(DT.name == ToDo.reference_type).select(ToDo.name).get_sql(with_namespace=True)", "run"),
	("0006 get_sql secondary_quote_char", "frappe.qb.from_(ToDo).select(ToDo.name).where(ToDo.status == \"it's\").get_sql(secondary_quote_char='\"')", "run"),
	("0006 criterion get_sql", "((ToDo.status == 'Open') & (ToDo.priority == 'High')).get_sql(quote_char='`', with_namespace=True)", "run"),
	("str() of a query", "str(frappe.qb.from_(ToDo).select(ToDo.name).where(ToDo.name == 'a'))", "run"),
	("render_criterion", "frappe.query_builder.utils.render_criterion((ToDo.name == \"a'b\") | ToDo.status.isin(['x']))", "run"),
	("Table and DocType of query_builder", "(frappe.query_builder.Table('tabToDo').get_sql(quote_char='`'), frappe.query_builder.DocType('ToDo').get_sql(quote_char='`'), frappe.query_builder.utils.DocType('ToDo').get_sql(quote_char='`'), frappe.qb.DocType('ToDo', alias='t').get_sql(quote_char='`'))", "run"),
	("invalid DocType", "frappe.qb.DocType('ToDo; drop')", "run"),
	("named parameter wrapper", "(lambda w: (frappe.qb.from_(ToDo).select(ToDo.name).where((ToDo.name == 'a') & (ToDo.status == 'b')).get_sql(param_wrapper=w), w.get_parameters()))(NamedParameterWrapper())", "run"),
	("qb is the MariaDB builder", "(frappe.qb.__name__, frappe.qb.__module__, frappe.query_builder.utils.QueryBuilder.__name__, frappe.qb.terms.Case.__name__)", "run"),
	("RawCriterion and or invert", "frappe.qb.from_(ToDo).select(ToDo.name).where((RawCriterion('status = \"Open\"') & (ToDo.name == 'a')) | ~RawCriterion('1=0'))", "walk"),
	("OPERATOR_MAP keys", "sorted(OPERATOR_MAP)", "run"),
	("OPERATOR_MAP applied", "[(k, OPERATOR_MAP[k](ToDo.name, v).get_sql(quote_char='`')) for k, v in [('=', 'a'), ('!=', 'a'), ('<', 1), ('>', 1), ('<=', 1), ('=<', 1), ('>=', 1), ('=>', 1), ('in', ['a', None, '']), ('in', 'a,b'), ('not in', ['a']), ('not in', 'a,b'), ('like', '%a'), ('not like', 'a%'), ('regex', '^a'), ('between', ['a', 'b']), ('is', 'set'), ('is', 'not set'), ('is', 'Set')]]", "run"),
	("OPERATOR_MAP is bad value", "OPERATOR_MAP['is'](ToDo.name, 'maybe')", "run"),
	("OPERATOR_MAP timespan", "OPERATOR_MAP['timespan'](ToDo.date, 'last week').get_sql(quote_char='`')", "run"),
	# ---- frappe.qb run (statements compared) ----------------------------------------------------
	("run select DocType", "frappe.qb.from_(DT).select(DT.name, DT.module).where(DT.name.isin(['ToDo', 'User', 'Role'])).orderby(DT.name)", "both"),
	("run as_dict", "frappe.qb.from_(DT).select(DT.name, DT.issingle).where(DT.name == 'System Settings').run(as_dict=True)", "run"),
	("run pluck", "frappe.qb.from_(Role).select(Role.name).where(Role.name.like('System%')).orderby(Role.name).run(pluck=True)", "run"),
	("run as_list", "frappe.qb.from_(DT).select(DT.name).where(DT.name == 'ToDo').run(as_list=1)", "run"),
	("run run=False", "frappe.qb.from_(DT).select(DT.name).where(DT.name == 'ToDo').run(run=False)", "run"),
	("run count group", "frappe.qb.from_(DF).select(DF.fieldtype, fn.Count('*')).where(DF.parent == 'ToDo').groupby(DF.fieldtype).orderby(DF.fieldtype)", "both"),
	("run exists subquery", "frappe.qb.from_(DT).select(DT.name).where(ExistsCriterion(frappe.qb.from_(DF).select(DF.name).where((DF.parent == DT.name) & (DF.fieldname == 'allocated_to')))).orderby(DT.name)", "both"),
	("run update no rows", "frappe.qb.update(ToDo).set(ToDo.status, 'Closed').where(ToDo.name == 'db-diff-none').run()", "run"),
	("run delete no rows then writes", "(frappe.qb.from_(ToDo).delete().where(ToDo.name == 'db-diff-none').run(), frappe.db.transaction_writes)", "run"),
	("run with datetime param", "frappe.qb.from_(DT).select(DT.name).where((DT.creation > datetime.datetime(2000, 1, 1, 0, 0, 0, 1)) & (DT.name == 'ToDo'))", "both"),
	("walk then sql", "frappe.db.sql(*frappe.qb.from_(DT).select(DT.name).where(DT.name == 'Role').walk())", "run"),
	("execute_query name injected", "(lambda q: (q.__dict__.update({'_name_field_injected': True}), q.run()))(frappe.qb.from_(DT).select(DT.module, DT.name).where(DT.name == 'ToDo'))[1]", "run"),
	("execute_query name injected dict", "(lambda q: (q.__dict__.update({'_name_field_injected': True}), q.run(as_dict=1)))(frappe.qb.from_(DT).select(DT.module, DT.name).where(DT.name == 'ToDo'))[1]", "run"),
	("safe exec flag select", "(frappe.local.flags.__setitem__('in_safe_exec', True), frappe.qb.from_(DT).select(DT.name).where(DT.name == 'ToDo').run(), frappe.local.flags.__setitem__('in_safe_exec', False))[1]", "run"),
	("render safe exec refuses update", "(frappe.local.flags.__setitem__('in_render_safe_exec', True), (lambda: frappe.qb.update(ToDo).set(ToDo.status, 'x').where(ToDo.name == 'none').run())())", "run"),
	# ---- frappe.db.sql --------------------------------------------------------------------------
	("sql plain", "frappe.db.sql('select name, issingle from tabDocType where name = %s', 'ToDo')", "run"),
	("sql tuple values", "frappe.db.sql('select name from tabDocType where name in (%s, %s) order by name', ('ToDo', 'User'))", "run"),
	("sql list values", "frappe.db.sql('select name from tabDocType where name in %s order by name', [['ToDo', 'User']])", "run"),
	("sql dict values", "frappe.db.sql('select name from tabDocType where name = %(n)s', {'n': 'Role'}, as_dict=1)", "run"),
	("sql explicit None values", "frappe.db.sql('select 1 as x where 1 = 1', None)", "run"),
	("sql percent no values", "frappe.db.sql(\"select '100%' as p\")", "run"),
	("sql percent with values", "frappe.db.sql(\"select '100%%' as p, %s as v\", (1,))", "run"),
	("sql leading space ifnull", "frappe.db.sql('\\n\\t  select IFNULL(null, 1) as a, ifnull(2, 3) as b  \\n', as_dict=True)", "run"),
	("sql as_list", "frappe.db.sql('select name, module from tabDocType where name = %s', 'ToDo', as_list=1)", "run"),
	("sql pluck", "frappe.db.sql('select name from tabRole where name like %s order by name', 'System%', pluck=True)", "run"),
	("sql as_dict empty", "frappe.db.sql('select name from tabRole where name = %s', 'db-diff-none', as_dict=1)", "run"),
	("sql plain empty", "frappe.db.sql('select name from tabRole where name = %s', 'db-diff-none')", "run"),
	("sql update dict", "frappe.db.sql('select name from tabDocType where name = %s', 'ToDo', as_dict=1, update={'extra': 1})", "run"),
	("sql as_iterator dict", "list(frappe.db.sql('select name from tabRole order by name limit 3', as_dict=1, as_iterator=1))", "run"),
	("sql as_iterator list", "list(frappe.db.sql('select name from tabRole order by name limit 3', as_list=1, as_iterator=1))", "run"),
	("sql as_iterator plain throws", "list(frappe.db.sql('select name from tabRole limit 1', as_iterator=1))", "run"),
	("sql run=False", "frappe.db.sql('select 1', run=False)", "run"),
	("sql explain", "frappe.db.sql('select 1', explain=True)", "run"),
	("sql debug", "frappe.db.sql('select %s as a', ('x',), debug=1)", "run"),
	("sql decimal float", "frappe.db.sql('select cast(1.25 as decimal(10,2)) as d, 1.5e0 as f, 3 as i, null as n')", "run"),
	("sql datetime types", "frappe.db.sql(\"select cast('2026-01-02 03:04:05.000006' as datetime(6)) as dt, cast('2026-01-02' as date) as d, cast('26:03:04' as time) as t\")", "run"),
	("sql datetime param", "frappe.db.sql('select %s as a, %s as b, %s as c', (datetime.datetime(2026, 1, 2, 3, 4, 5), datetime.date(2026, 1, 2), datetime.timedelta(hours=26, seconds=4, microseconds=7)))", "run"),
	("sql frozenset param", "frappe.db.sql('select name from tabRole where name in %s order by name', (frozenset(['System Manager', 'Guest']),))", "run"),
	("sql decimal bool none param", "frappe.db.sql('select %s, %s, %s, %s', (Decimal('1.10'), True, None, 2.5))", "run"),
	("sql dict param refused", "frappe.db.sql('select %s', ({'a': 1},))", "run"),
	("sql syntax error", "frappe.db.sql('selec 1')", "run"),
	("sql missing table", "frappe.db.sql('select * from `tabNo Such Table`')", "run"),
	("sql missing column", "frappe.db.sql('select no_such_column from tabRole')", "run"),
	("sql ignore_ddl missing table", "frappe.db.sql('select * from `tabNo Such Table`', ignore_ddl=1)", "run"),
	("sql query builder object", "frappe.db.sql(frappe.qb.from_(DT).select(DT.name).where(DT.name == 'ToDo'))", "run"),
	("sql_list", "frappe.db.sql_list('select name from tabRole where name like %s order by name', 'System%')", "run"),
	("sql_list kwargs", "frappe.db.sql_list('select name from tabRole where name = %(n)s', {'n': 'Guest'}, debug=False)", "run"),
	("multisql mariadb", "frappe.db.multisql({'mariadb': 'select 1 as m', 'postgres': 'select 2'})", "run"),
	("multisql star", "frappe.db.multisql({'*': 'select %s as v', 'postgres': 'select 2'}, ('x',), as_dict=1)", "run"),
	("escape", "[frappe.db.escape(s) for s in ['a', \"it's\", '100%', 'back`tick', 'nl\\n', '', 'ünï', 'a\\\\b']]", "run"),
	("escape no percent", "[frappe.db.escape(s, percent=False) for s in ['100%', \"'\"]]", "run"),
	("escape number", "frappe.db.escape(5)", "run"),
	("last_query", "(frappe.db.sql('select %s as v', (\"a'b\",)), frappe.db.last_query)", "run"),
	("last_query lower", "(frappe.db.sql('SELECT 1'), frappe.db.last_query.lower())", "run"),
	("value_cache", "(type(frappe.db.value_cache).__name__, frappe.db.value_cache.clear(), dict(frappe.db.value_cache))", "run"),
	("db_type", "frappe.db.db_type", "run"),
	("TableMissingError", "(frappe.db.TableMissingError.__module__, frappe.db.TableMissingError.__name__)", "run"),
	# ---- transactions ---------------------------------------------------------------------------
	("transaction_writes counts", "(frappe.db.sql(\"update tabToDo set status = 'Open' where name = 'db-diff-none'\"), frappe.db.sql(\"delete from tabToDo where name = 'db-diff-none'\"), frappe.db.transaction_writes)", "run"),
	("MAX_WRITES_PER_TRANSACTION", "frappe.db.MAX_WRITES_PER_TRANSACTION", "run"),
	("auto_commit_on_many_writes default", "frappe.db.auto_commit_on_many_writes", "run"),
	("too many writes", "(setattr(frappe.db, 'MAX_WRITES_PER_TRANSACTION', 1), (lambda: [frappe.db.sql(\"update tabToDo set status = 'Open' where name = 'db-diff-none'\") for i in range(2)])())", "run"),
	("too many writes auto commit", "(setattr(frappe.db, 'MAX_WRITES_PER_TRANSACTION', 1), setattr(frappe.db, 'auto_commit_on_many_writes', 1), [frappe.db.sql(\"update tabToDo set status = 'Open' where name = 'db-diff-none'\") for i in range(3)], frappe.db.transaction_writes)[3]", "run"),
	("implicit commit refused", "(frappe.db.sql(\"update tabToDo set status = 'Open' where name = 'db-diff-none'\"), frappe.db.sql('create table if not exists `tabDbDiff Never` (x int)'))", "run"),
	("commit", "frappe.db.commit()", "run"),
	("commit chain", "frappe.db.commit(chain=True)", "run"),
	("rollback", "frappe.db.rollback()", "run"),
	("rollback chain", "frappe.db.rollback(chain=True)", "run"),
	("savepoint rollback release", "(frappe.db.savepoint('db_diff_sp'), frappe.db.sql(\"update tabToDo set status = 'Open' where name = 'db-diff-none'\"), frappe.db.rollback(save_point='db_diff_sp'), frappe.db.savepoint('db_diff_sp2'), frappe.db.release_savepoint('db_diff_sp2'))", "run"),
	("frappe.database.savepoint catch", "block('with frappe.database.savepoint(catch=ZeroDivisionError):\\n\\tr = frappe.db.sql(\"select 1\")\\n\\t1/0')", "run"),
	("frappe.database.savepoint release", "block('with frappe.database.savepoint():\\n\\tr = frappe.db.sql(\"select 2\")')", "run"),
	("after_commit add run", "(lambda seen: (frappe.db.after_commit.add(lambda: seen.append(frappe.db.sql('select 7')[0][0])), frappe.db.commit(), seen))([])[2]", "run"),
	("after_commit run directly", "(lambda seen: (frappe.db.after_commit.add(lambda: seen.append(1)), frappe.db.after_commit.run(), seen))([])[2]", "run"),
	("after_commit dropped by rollback", "(lambda seen: (frappe.db.after_commit.add(lambda: seen.append(1)), frappe.db.rollback(), frappe.db.commit(), seen))([])[3]", "run"),
	# ---- schema helpers -------------------------------------------------------------------------
	("has_table table_exists", "(frappe.db.has_table('ToDo'), frappe.db.table_exists('ToDo'), frappe.db.table_exists('No Such', cached=False), frappe.db.table_exists(SCRATCH))", "run"),
	("has_column", "(frappe.db.has_column('ToDo', 'status'), frappe.db.has_column('ToDo', 'nope'))", "run"),
	("get_table_columns", "frappe.db.get_table_columns(SCRATCH)", "run"),
	("get_table_columns missing", "frappe.db.get_table_columns('No Such DocType')", "run"),
	("get_column_type", "(frappe.db.get_column_type('ToDo', 'status'), frappe.db.get_column_type(SCRATCH, 'value'), frappe.db.get_column_type(SCRATCH, 'nope'))", "run"),
	("get_index_name", "(frappe.db.get_index_name(['a', 'b(10)']), frappe.db.get_index_name(['value']))", "run"),
	("has_index", "(bool(frappe.db.has_index('tabToDo', 'PRIMARY')), frappe.db.has_index('tabDbDiff Scratch', 'nope'))", "run"),
	("add_index multi", "(frappe.db.add_index(SCRATCH, ['value', 'title(20)']), bool(frappe.db.has_index('tabDbDiff Scratch', 'value_title_index')))", "run"),
	("add_index again", "frappe.db.add_index(SCRATCH, ['value', 'title(20)'])", "run"),
	("add_index named", "frappe.db.add_index(SCRATCH, ['modified', 'name'], 'db_diff_idx')", "run"),
	("get_column_index", "(frappe.db.get_column_index('tabDbDiff Scratch', 'value'), frappe.db.get_column_index('tabDbDiff Scratch', 'title', unique=True))", "run"),
	("add_unique", "(frappe.db.add_unique(SCRATCH, ['title']), frappe.db.add_unique(SCRATCH, 'title'), frappe.db.get_column_index('tabDbDiff Scratch', 'title', unique=True))", "run"),
	("change_column_type", "(frappe.db.change_column_type(SCRATCH, 'value', 'bigint(20)'), frappe.db.change_column_type(SCRATCH, 'value', 'int(11)', nullable=True), frappe.db.get_column_type(SCRATCH, 'value'))", "run"),
	("drop_index_if_exists", "(drop_index_if_exists('tabDbDiff Scratch', 'db_diff_idx'), drop_index_if_exists('tabDbDiff Scratch', 'db_diff_idx'))", "run"),
	("bulk_insert", "(frappe.db.bulk_insert(SCRATCH, ['name', 'title', 'value', 'modified'], [('r1', 't1', 1, datetime.datetime(2026, 1, 1)), ('r2', \"t'2\", 2, datetime.datetime(2026, 1, 2)), ('r3', 't3', None, None)], chunk_size=2), frappe.db.sql('select name, title, value from `tabDbDiff Scratch` order by name'), frappe.db.commit())", "run"),
	("bulk_insert ignore duplicates", "(frappe.db.bulk_insert(SCRATCH, ['name', 'title'], [('r1', 'dup'), ('r9', 't9')], ignore_duplicates=True), frappe.db.sql('select name, title from `tabDbDiff Scratch` order by name'), frappe.db.commit())", "run"),
	("bulk_update", "(frappe.db.bulk_update(SCRATCH, {'r1': {'title': 'u1', 'value': 10}, 'r2': {'title': 'u2', 'value': 20}}, modified='2026-02-02 00:00:00', modified_by='Administrator'), frappe.db.sql('select name, title, value, modified, modified_by from `tabDbDiff Scratch` order by name'))", "run"),
	("bulk_update no modified", "(frappe.db.bulk_update(SCRATCH, {'r3': {'value': 3}}, update_modified=False, chunk_size=1), frappe.db.sql('select name, value from `tabDbDiff Scratch` where name = %s', 'r3'))", "run"),
	("unbuffered_cursor", "block('with frappe.db.unbuffered_cursor():\\n\\tr = list(frappe.db.sql(\"select name from `tabDbDiff Scratch` order by name\", as_list=1, as_iterator=1))')", "run"),
	("unbuffered_cursor with", "block('with frappe.db.unbuffered_cursor():\\n\\tr = list(frappe.db.sql(\"select name from tabRole order by name limit 2\", as_dict=1, as_iterator=1))')", "run"),
	("estimate_count", "(type(frappe.db.estimate_count('Role')).__name__, frappe.db.estimate_count('No Such DocType'))", "run"),
	("truncate", "(frappe.db.truncate(SCRATCH), frappe.db.sql('select count(*) from `tabDbDiff Scratch`'))", "run"),
	("sql_ddl", "frappe.db.sql_ddl('alter table `tabDbDiff Scratch` add column if not exists extra int')", "run"),
	# ---- defaults, definitions, column names ------------------------------------------------------
	("get_default", "(frappe.db.get_default('currency'), frappe.db.get_default('country'), frappe.db.get_default('date_format'), frappe.db.get_default('no_such_default'), frappe.db.get_default('lang'))", "run"),
	("get_default parent", "(frappe.db.get_default('desktop:home_page', 'Administrator'), frappe.db.get_default('x', 'No Such Parent'))", "run"),
	("get_definition", "[get_definition(*a) for a in [('Data',), ('Data', None, 20), ('Data', None, 200), ('Int',), ('Int', None, 5), ('Int', None, 20), ('Currency',), ('Currency', 4), ('Currency', 12), ('Float', 3, 10), ('Float', '', 30), ('Check',), ('Datetime',), ('Text',), ('Link',), ('Table',), ('Section Break',), ('JSON',), ('Rating',), ('Duration',)]]", "run"),
	("validate_column_name", "(validate_column_name('good_name1'), (lambda: validate_column_name('bad name-x'))())", "run"),
	("validate_column_name unicode", "validate_column_name('naïve_é')", "run"),
	# ---- QA additions -----------------------------------------------------------------------------
	("isnotnull", "frappe.qb.from_(ToDo).select(ToDo.name).where(ToDo.allocated_to.isnotnull())", "walk"),
	("limit offset", "frappe.qb.from_(ToDo).select(ToDo.name).orderby(ToDo.name).limit(10).offset(5)", "walk"),
	("offset alone", "frappe.qb.from_(ToDo).select(ToDo.name).offset(3)", "walk"),
	("Bracket", "frappe.qb.from_(ToDo).select(ToDo.name).where(Bracket((ToDo.status == 'Open') | (ToDo.priority == 'High')) & (ToDo.name != 'x'))", "walk"),
	("RowNumber over orderby", "frappe.qb.from_(ToDo).select(ToDo.name, RowNumber().over(ToDo.allocated_to).orderby(ToDo.modified).as_('rn'))", "walk"),
	("EmptyCriterion accumulated", "c = EmptyCriterion()\nc &= ToDo.status == 'Open'\nc &= ToDo.name.like('a%')\nc |= ToDo.priority == 'High'\nfrappe.qb.from_(ToDo).select(ToDo.name).where(c)", "walk"),
	("EmptyCriterion unused", "c = EmptyCriterion()\nfrappe.qb.from_(ToDo).select(ToDo.name).where(c)", "walk"),
	("invert criterion", "frappe.qb.from_(ToDo).select(ToDo.name).where(~(ToDo.status == 'Open') & ~ToDo.name.isin(['a', 'b']))", "walk"),
	("invert ExistsCriterion", "frappe.qb.from_(DT).select(DT.name).where(~ExistsCriterion(frappe.qb.from_(DF).select(DF.name).where(DF.parent == DT.name)))", "walk"),
	("for_update plain", "frappe.qb.from_(ToDo).select(ToDo.name).where(ToDo.name == 'x').for_update()", "walk"),
	("for_update nowait of", "frappe.qb.from_(ToDo).select(ToDo.name).for_update(nowait=True, of=('tabToDo',))", "walk"),
	("sql values by keyword", "frappe.db.sql('select name from tabDocType where name = %s', values=('ToDo',), as_dict=0)", "run"),
	("sql values keyword dict as_dict", "frappe.db.sql('select name from tabDocType where name = %(n)s', values={'n': 'User'}, as_dict=True)", "run"),
	("sql update with as_list", "frappe.db.sql('select name from tabDocType where name = %s', 'ToDo', as_list=1, update={'x': 1})", "run"),
	("sql update with pluck", "frappe.db.sql('select name from tabDocType where name = %s', 'ToDo', pluck=1, update={'x': 1})", "run"),
	("escape unicode in LIKE", "frappe.db.sql(f\"select name from tabRole where name like {frappe.db.escape('%ünï 100%')}\")", "run"),
	("escape unicode in LIKE with values", "frappe.db.sql(f\"select %s, name from tabRole where name like {frappe.db.escape('%ünï%')}\", ('v',))", "run"),
	("qb limit offset run as_dict", "frappe.qb.from_(Role).select(Role.name).orderby(Role.name).limit(2).offset(1).run(as_dict=True)", "both"),
	("bulk_insert generator", "(frappe.db.bulk_insert(SCRATCH, ['name', 'title', 'value'], ((f'g{i}', f't{i}', i) for i in range(3)), chunk_size=2), frappe.db.sql('select name, title, value from `tabDbDiff Scratch` order by name'))", "run"),
	("savepoint after duplicate insert", "block(DUPLICATE)", "run"),
	("lock wait timeout in qb run", "block(LOCK_WAIT)", "run"),
	("cold defaults: fmt_money money_in_words", "(frappe.utils.fmt_money(1234.5), frappe.utils.money_in_words(1234.5), frappe.utils.fmt_money(10, currency='INR'))", "run"),
	("cold defaults: get_default parent", "(frappe.db.get_default('desktop:home_page', 'Administrator'), frappe.db.get_default('x', 'No Such Parent'))", "run"),
]
