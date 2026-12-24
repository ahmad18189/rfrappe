"""QA's independent batch 1c case list (internal/qa1c-cases.md in Rbench, section 1), its code copied verbatim, labels and
comments shortened:
tools/utils1c_corpus.py imports these groups and adds its PRELUDE (tools/utils1c_qa_prelude.py), the
builder's cases and the assembly. A case changed from QA's draft says so at the case ("Changed:"), with the
reason; docs/catalog/batch-1c-deviations.txt lists them."""

# CASES jinja: the names called directly (no SQL expected; every statement compared)
SETUP, COLD_WARM, LIFECYCLE_QA = {}, set(), set()

JINJA_NAMES = [
	("qa1c jinja guess_is_path",  # jinja.py:179-187: one line, a dot, a known last piece; case matters, spaces count
	 'from frappe.utils.jinja import guess_is_path\n'
	 '[(s, guess_is_path(s)) for s in ("a.html", "templates/x.HTML", "a.b.txt", "a.html\\n", "x\\n.html", "Dear {{ x }}.", "terms are in x.md", "a.", ".js", "a.css", "a.scss", "a.py", "a.json", "a.xml", "a.svg", "a.htm", "a.html ", "a.html?v=1", "html", "")]', "run"),
	("qa1c jinja guess_is_path not a string",  # "in" on None and on bytes: TypeError, not False
	 'from frappe.utils.jinja import guess_is_path\n[rerr(lambda: guess_is_path(None)), rerr(lambda: guess_is_path(b"a.html"))]', "run"),
	("qa1c jinja is_rtl by language",  # jinja_globals.py:160-164: four exact codes, so "ar-SA" is not one
	 'from frappe.utils.jinja_globals import is_rtl\nr = []\n'
	 'for lang in ("ar", "he", "fa", "ps", "ur", "ar-SA", "AR", "en", "", None):\n\tfrappe.local.lang = lang\n\tr.append((lang, is_rtl()))\nfrappe.local.lang = "en"\nr', "run"),
	("qa1c jinja is_rtl with an argument",  # :165 returns the argument itself, not a bool
	 'from frappe.utils.jinja_globals import is_rtl\nfrappe.local.lang = "ar"\nr = [is_rtl(x) for x in (0, 1, False, True, "", "no", None)] + [is_rtl(rtl="x")]\nfrappe.local.lang = "en"\nr', "run"),
	("qa1c jinja validate_template passes",  # :102-106: falsy is not looked at; undefined names and unsafe attributes are not syntax
	 'from frappe.utils.jinja import validate_template\n'
	 '[rerr(lambda: validate_template(t, restrict_globals=True)) for t in (None, "", 0, "plain", "{{ nope }}", "{{ nope.x.y() }}", "{{ 1/0 }}", "{{ \'\'.__class__ }}", "{{ x | upper }}", "a.html", "{# {{ #}")]', "run"),
	("qa1c jinja validate_template refuses",  # :107-108: line and Jinja's own text, in English on every site
	 'from frappe.utils.jinja import validate_template\n'
	 '[rerr(lambda: validate_template(t, restrict_globals=True)) for t in ("{{ x", "a\\nb {% if x %}\\nc", "{% endif %}", "{{ x | nofilter }}", "{% nosuchtag %}", "{% if x is nosuchtest %}{% endif %}", "a\\n\\n{{ 1 + }}", "{% for x in %}{% endfor %}")]', "run"),
	("qa1c jinja validate_template both namespaces",
	 'from frappe.utils.jinja import validate_template\n[rerr(lambda: validate_template("{{ x", restrict_globals=g)) for g in (True, False, None)] + [rerr(lambda: validate_template("{{ x"))]', "run"),
	("qa1c jinja validate_template not a string",
	 'from frappe.utils.jinja import validate_template\n[rerr(lambda: validate_template(5)), rerr(lambda: validate_template(b"{{ x"))]', "run"),
	("qa1c jinja set_filters on an app's own environment",  # :219-231; erpnext terms_and_conditions.py:63-66
	 'from jinja2 import DebugUndefined\nfrom jinja2.sandbox import SandboxedEnvironment\nfrom frappe.utils.jinja import set_filters\n'
	 'env = SandboxedEnvironment(undefined=DebugUndefined)\nbefore = set(env.filters)\nr = set_filters(env)\n'
	 'show = lambda t, **c: rerr(lambda: env.from_string(t).render(**c))\n'
	 '[r, sorted(set(env.filters) - before), env.filters["len"] is len, show("{{ d | json }}", d={"b": 1, "a": [None, 1.5]}), show("{{ [1, 2] | len }}"),\n'
	 ' show("{{ \'3.7\' | int }}/{{ \'x\' | int }}/{{ none | int }}"), show("{{ none | str }}/{{ 1.50 | str }}"), show("{{ \'1,234.567\' | flt(2) }}/{{ none | flt }}"), show("{{ nope }}")]', "run"),
	("qa1c jinja set_filters replaces Jinja's int",  # Jinja's own `int` takes a default; cint does too, with another meaning
	 'from jinja2.sandbox import SandboxedEnvironment\nfrom frappe.utils.jinja import set_filters\nenv = SandboxedEnvironment(); set_filters(env)\n'
	 '[rerr(lambda: env.from_string(t).render()) for t in ("{{ \'x\' | int(5) }}", "{{ \'0x1A\' | int(0, 16) }}", "{{ \'12abc\' | int }}")]', "run"),
	("qa1c jinja safe_render_flags counts",  # :272-283: None becomes 0, nested adds, an error still takes it off
	 'from frappe.utils.jinja import safe_render_flags\nr = []\nsee = lambda: r.append(frappe.flags.in_render_safe_exec)\n'
	 'frappe.flags.in_render_safe_exec = None\nsee()\nwith safe_render_flags():\n\tsee()\n\twith safe_render_flags():\n\t\tsee()\n\tsee()\nsee()\n'
	 'try:\n\twith safe_render_flags():\n\t\tfrappe.throw("inside")\nexcept frappe.ValidationError:\n\tsee()\nfrappe.clear_messages()\nr', "run"),
	("qa1c jinja safe_render_flags is not a decorator trap",  # contextmanager objects also decorate; the yield value is None
	 'from frappe.utils.jinja import safe_render_flags\nwith safe_render_flags() as v:\n\tpass\n@safe_render_flags()\ndef inside():\n\treturn frappe.flags.in_render_safe_exec\n[v, inside(), inside(), frappe.flags.in_render_safe_exec]', "run"),
]

# The apps' own environments, copied from the cited lines
APP_ENV = (
	'from jinja2 import DebugUndefined, TemplateError\nfrom jinja2.sandbox import SandboxedEnvironment\nfrom frappe.utils.jinja import safe_render_flags, set_filters\n'
	'def app_env():\n\tenv = SandboxedEnvironment(undefined=DebugUndefined)\n\tset_filters(env)\n'
	'\tenv.globals.update(_=frappe._, frappe=dict(format_date=frappe.utils.global_date_format, bold=frappe.bold,\n'
	'\t\tutils={n: getattr(frappe.utils, n) for n in ("cint", "cstr", "flt", "fmt_money", "formatdate", "format_date", "format_time", "format_datetime", "getdate", "get_datetime", "add_days", "add_months", "add_years", "date_diff", "strip_html", "escape_html", "money_in_words")}))\n'
	'\treturn env\n'
	'def app_render(t, ctx):\n\twith safe_render_flags():\n\t\treturn app_env().from_string(t).render(ctx)\n'
)
JINJA_APPS = [
	("qa1c jinja erpnext terms environment",  # erpnext terms_and_conditions.py:59-106
	 APP_ENV + 'doc = frappe.get_doc(*ORDER1).as_dict()\n'
	 '[rerr(lambda: app_render(t, doc)) for t in ("{{ name }} for {{ frappe.bold(title) }}: {{ frappe.utils.fmt_money(1234.5, currency=\'INR\') }}",\n'
	 ' "{{ frappe.format_date(\'2026-12-20\') }} {{ frappe.utils.formatdate(\'2026-12-20\', \'dd.MM.yyyy\') }} {{ frappe.utils.add_days(\'2026-12-20\', 12) }}",\n'
	 ' "{{ _(\'Yes\') }} {{ items | len }} {{ frappe.utils.date_diff(\'2026-12-31\', \'2026-12-20\') }} {{ frappe.utils.money_in_words(12.5, \'INR\') }}",\n'
	 ' "{{ frappe.db }}|{{ nope.x }}", "{{ frappe.utils.escape_html(\'<b>\') }}{{ frappe.utils.strip_html(\'<b>x</b>\') }}")]', "run"),
	("qa1c jinja erpnext catches TemplateError and TypeError",  # erpnext accounts_controller.py:913-930 reads both classes
	 APP_ENV + 'r = []\nfor t in ("{{ x", "{{ frappe.utils.add_days() }}", "{{ nope.x.y }}", "{{ [].__class__.__mro__ }}"):\n'
	 '\ttry:\n\t\tr.append(app_render(t, {}))\n\texcept (TemplateError, TypeError) as e:\n\t\tr.append([type(e).__name__, str(e)])\n[r, frappe.flags.in_render_safe_exec]', "run"),
	("qa1c jinja erpnext contract template",  # erpnext contract_template.py:61-64: a newline is added when the text looks like a path
	 'from frappe.utils.jinja import guess_is_path\n'
	 'def terms(text, doc):\n\tif guess_is_path(text):\n\t\ttext += "\\n"\n\treturn frappe.render_template(text, doc, restrict_globals=True)\n'
	 '[rerr(lambda: terms(t, {"party": "ACME"})) for t in ("{{ party }} see terms.html", "{{ party }}\\nx", "Dear {{ party }}.", "")]', "run"),
	("qa1c jinja hrms email template",  # hrms: frappe.render_template(email_template.subject, args)
	 'args = frappe.get_doc(*ORDER1).as_dict()\n[render("Order {{ name }} of {{ amount }}", args), render("<p>{{ doc.name }}</p>", {"doc": frappe.get_doc(*ORDER1)})]', "run"),
	("qa1c jinja erpnext statement html",  # erpnext process_statement_of_accounts.py: css and html in one string, restricted
	 'css = ".a { color: red; }\\n"\nrender(f"<style>{css}</style> {{{{ report.title }}}}{{% for r in rows %}}<td>{{{{ r.v }}}}</td>{{% endfor %}}", {"report": {"title": "T"}, "rows": [{"v": 1}, {"v": None}]}, restrict_globals=True)', "run"),
]


# CASES render_template: strings
RENDER = [
	("qa1c render falsy and plain",  # jinja.py:120-121: "" for every falsy template, before any namespace is built
	 '[render(t) for t in (None, "", 0, [], "plain", "  spaced  ", "ends in newline\\n", "two\\n\\n")]', "run"),
	("qa1c render context forms",  # None becomes {}; a dict, a _dict and a list of pairs all go to Template.render
	 '[render("{{ a }}", c) for c in (None, {}, {"a": 1}, frappe._dict(a="x"), [("a", 2)])]', "run"),
	("qa1c render undefined names",  # DebugUndefined: a missing name prints itself, a member of a missing name is an error
	 '[render(t, {"d": {}, "s": "x"}) for t in ("{{ nope }}", "{{ d.nope }}", "{{ s.nope }}", "{{ d[\'k\'] }}", "{{ nope is defined }}", "{{ nope or \'dflt\' }}", "{{ nope | default(\'x\') }}", "{% if nope %}y{% else %}n{% endif %}")]', "run"),
	("qa1c render does not escape",  # no autoescape anywhere: apps rely on `| e`
	 'render("{{ x }}|{{ x | e }}|{{ \'<i>\' }}|{{ _(\'<b>Yes</b>\') }}", {"x": "<b>&\\"\'"})', "run"),
	("qa1c render frappe filters",  # hooks.py:208-215 and set_filters; three of them come from the `jinja` hook as Python functions
	 '[render(t, {"d": {"b": 1}}) for t in ("{{ d | json }}", "{{ \'2026-12-20\' | global_date_format }}", "{{ \'**a**\' | markdown }}", "{{ \'x/y\' | abs_url }}{{ \'/x\' | abs_url }}{{ \'http://h/x\' | abs_url }}", "{{ \'5.5\' | flt }}{{ \'7\' | int + 1 }}{{ none | str }}", "{{ [3, 1] | sort | len }}")]', "run"),
	("qa1c render jinja filters the apps use",  # section 0.5: every filter found in the apps' templates
	 'rows = [{"g": "a", "v": 1.234, "x": None}, {"g": "b", "v": -2, "x": 1}, {"g": "a", "v": 3, "x": 0}]\n'
	 '[render(t, {"rows": rows}) for t in ("{{ rows | map(attribute=\'v\') | sum | round(2) }}", "{% for g, l in rows | groupby(\'g\') %}{{ g }}{{ l | length }}{% endfor %}", "{{ rows | selectattr(\'x\') | list | length }}/{{ rows | rejectattr(\'x\') | list | length }}",\n'
	 ' "{{ rows | map(attribute=\'g\') | unique | list | join(\',\') }}", "{{ (-3) | abs }}{{ [1, 5] | max }}{{ \'a b\' | urlencode }}{{ \'x\' | upper }}", "{{ \' <b>t</b> \' | striptags | trim }}{{ \'aXa\' | replace(\'X\', \'-\') }}{{ \'long words here\' | truncate(8) }}", "{{ {\'a\': \'<\'} | tojson }}{{ 5 | string }}{{ [\'\', \'z\'] | select | list }}")]', "run"),
	("qa1c render macros loops and set",
	 'render("{% macro m(a, b=2) %}<{{ a }}{{ b }}>{% endmacro %}{{ m(1) }}{{ m(1, b=3) }}{% set t = namespace(n=0) %}{% for i in range(3) %}{% set t.n = t.n + i %}{{ loop.index }}{% endfor %}={{ t.n }}{%- raw %} {{ raw }}{% endraw %}")', "run"),
	("qa1c render app names: utils",  # every frappe.utils name of section 0.5 whose value does not follow the clock
	 'T = """{{ frappe.utils.add_days("2026-12-20", 12) }}|{{ frappe.utils.cint("7x") }}{{ frappe.utils.cint("7") }}|{{ frappe.utils.cstr(none) }}|{{ frappe.utils.date_diff("2026-12-31", "2026-12-20") }}|{{ frappe.utils.escape_html("<b>") }}|{{ frappe.utils.flt("1.239", 2) }}|{{ frappe.utils.fmt_money(1234567.891, currency="INR") }}|{{ frappe.utils.fmt_money(-5, 0, "USD") }}|{{ frappe.utils.format_date("2026-12-20") }}|{{ frappe.utils.format_datetime("2026-12-20 10:11:12", "medium") }}|{{ frappe.utils.formatdate("2026-12-20", "MMMM d") }}|{{ frappe.utils.get_abbr("Ann Bee Cee") }}|{{ frappe.utils.get_datetime("2026-12-20 10:11:12") }}|{{ frappe.utils.get_link_to_form("M5 Order", "O-10") }}|{{ frappe.utils.get_url_to_form("M5 Order", "O-10") }}|{{ frappe.utils.get_url("/x") }}|{{ frappe.utils.getdate("2026-12-20") }}|{{ frappe.utils.global_date_format("2026-12-20") }}|{{ frappe.utils.money_in_words(12.5, "INR") }}|{{ frappe.utils.quoted("a b/c?d") }}"""\n'
	 '[render(T, restrict_globals=g) for g in (True, False)]', "run"),
	("qa1c render app names: the clock",  # shape only
	 'render("{{ frappe.utils.now() | length }} {{ frappe.utils.nowdate() | length }} {{ frappe.utils.today() == frappe.utils.nowdate() }} {{ frappe.utils.now_datetime().year > 2000 }} {{ frappe.utils.pretty_date(frappe.utils.now()) }}")', "run"),
	("qa1c render app names: frappe",  # the members of `frappe` found in section 0.5
	 'T = """{{ frappe.bold("x") }}|{{ frappe.format("2026-12-20", {"fieldtype": "Date"}) }}|{{ frappe.format_value(1234.5, {"fieldtype": "Currency", "options": "INR"}) }}|{{ frappe.format_value(5, {"fieldtype": "Int"}, frappe.get_doc("M5 Order", "O-10")) }}|{{ frappe.format(5, {"fieldtype": "Int"}) }}|{{ frappe.format_date("2026-12-20") }}|{{ frappe.sanitize_html("<b>x</b><script>y</script>") }}|{{ frappe.session.user }}|{{ frappe.form_dict.q or "none" }}"""\n'
	 '[render(T, restrict_globals=g) for g in (True, False)]', "run"),
	("qa1c render frappe._dict",  # the name is in the namespace, but Jinja's sandbox refuses any attribute that starts with "_"; an item passes
	 'tb(lambda: [render(t) for t in ("{{ frappe._dict(a=1).a }}", "{{ frappe._dict is defined }}", "{{ frappe[\'_dict\'](a=1).a }}")])', "run"),
	("qa1c render app names: reads",
	 'T = """{{ frappe.db.get_value("M5 Plain Doc", "q5b-p1", "code") }}|{{ frappe.db.get_value("M5 Order", "O-10", ["name", "docstatus"], as_dict=1).name }}|{{ frappe.db.get_value("M5 Order", "nope", "title") }}|{{ frappe.db.get_single_value("System Settings", "date_format") }}|{{ frappe.get_all("M5 Perm Doc", pluck="name", order_by="name", limit=2) }}|{{ frappe.get_all("M5 Order", filters={"name": "O-10"}, fields=["name", "docstatus"]) }}|{{ frappe.get_list("M5 Order", filters=[["name", "=", "O-10"]], fields=["name"]) }}|{{ frappe.db.get_list("M5 Order", {"name": "O-10"}, ["name"]) }}|{{ frappe.get_meta("M5 Order").get("name") }}|{{ frappe.get_doc("M5 Order", "O-10").title }}|{{ frappe.get_cached_doc("M5 Plain Doc", "q5b-p1").code }}"""\n'
	 '[render(T, restrict_globals=g) for g in (True, False)]', "run"),
	("qa1c render app names: top level",
	 'T = """{{ json.loads(\'{"a": [1]}\').a }}|{{ html2text("<b>x</b><br>y") | trim }}|{{ range(3) | list }}|{{ resolve_class(["a", {"b": 1, "c": 0}, none, ["d"]]) }}|{{ scrub("Sales Order") }}|{{ dict(a=1) }}|{{ _dict(b=2).b }}|{{ [3, 1] | max }}{{ sum([1, 2]) }}{{ sorted([2, 1]) }}|{{ _("Yes") }}|{{ _("{0} of {1}").format(1, 2) }}"""\n'
	 '[render(T, restrict_globals=g) for g in (True, False)]', "run"),
	("qa1c render get_visible_columns",  # restricted: dicts and a real meta by options (safe_exec.py:375-382); full: printview's own
	 'doc = frappe.get_doc(*ORDER1)\ndf = doc.meta.get_field("items")\n'
	 '[render("{% for c in get_visible_columns(doc.get(df.fieldname), meta, df) %}{{ c.fieldname }}:{{ c.get(\'label\') }} {% endfor %}", {"doc": doc, "df": df, "meta": frappe.get_meta("M5 Order Item")}, restrict_globals=g) for g in (True, False)]', "run"),
	("qa1c render a translation in the user's language",  # `_` and frappe.lang follow local.lang at the time of the call
	 'frappe.local.lang = "de"; new_jenv()\nr = render("{{ _(\'Yes\') }} {{ frappe.lang }}")\nfrappe.local.lang = "en"\nr2 = render("{{ _(\'Yes\') }} {{ frappe.lang }}")\n[r, r2]', "run"),
]


# CASES render_template: which namespace
NAMESPACE = [
	("qa1c ns erpnext letter head without a company",  # company_letterhead_report.json#content:6 calls frappe._dict(): Jinja refuses names that start with "_", so stock fails here
	 'T = \'{% if doc.company %}{% set company = frappe.get_doc("M5 Order", doc.company) %}{% else %}{% set company = frappe._dict() %}{% endif %}[{{ company.title }}]\'\n'
	 '[tb(lambda: render(T, {"doc": frappe._dict(d)})) for d in ({"company": "O-10"}, {})]', "run"),
	("qa1c ns restricted and full names",  # safe_exec.py:537-728: the full list of names on each side, and what the hook adds
	 'from frappe.utils.jinja import get_jenv\nshow = lambda d: sorted(d)\nr = {}\n'
	 'for g in (True, False):\n\tn = get_jenv(restrict_globals=g).globals\n\tr[g] = [show(n), show(n["frappe"]), show(n["frappe"]["db"]), show(n["frappe"]["utils"]), show(n["frappe"]["website"]), sorted(k for k in n["frappe"] if not isinstance(k, str))]\n'
	 'must(len(r[False][1]) > len(r[True][1]), "two namespaces")\nr', "run"),
	("qa1c ns default is the full one",  # :94-95: disable_render_safe_exec is 1 unless the common config says 0
	 'T = "{{ \'get_print\' in frappe }} {{ \'commit\' in frappe.db }} {{ \'run_script\' in self._TemplateReference__context.parent if false else \'\' }}"\nr = [render(T)]\n'
	 'for v in (0, 1, None, "0"):\n\tnew_jenv()\n\twith common_conf(disable_render_safe_exec=v):\n\t\tr.append((v, render(T)))\nnew_jenv()\nr', "run"),
	("qa1c ns site config alone does not restrict",  # get_common_site_config only: the site's own key is not read
	 'with_conf({"disable_render_safe_exec": 0}, lambda: render("{{ \'get_print\' in frappe }}"))', "run"),
	("qa1c ns restricted documents",  # :308-317: a SafeDoc has no save; the full one gives the document
	 'T = "{% set d = frappe.get_doc(\'M5 Order\', \'O-10\') %}{% set row = d.get(\'items\')[0] %}{{ d.title }} {{ d.save is defined }} {{ row.item }} {{ d.get_formatted(\'amount\') }} {{ row.get_formatted(\'qty\') }} {{ d.get_label_from_fieldname(\'title\') }} {{ d.meta.get(\'name\') }} {{ row.parent_doc is defined }}"\n'
	 '[render(T, restrict_globals=g) for g in (True, False)]', "run"),
	("qa1c ns restricted doc.items is the dict method",  # SafeDoc is a dict: a child table called `items` is reached with .get()
	 'tb(lambda: [render("{% for i in frappe.get_doc(\'M5 Order\', \'O-10\').items %}{{ i.item }}{% endfor %}", restrict_globals=g) for g in (True, False)])', "run"),
	("qa1c ns restricted SafeDoc methods",  # :209-305
	 'T = "{% set d = frappe.get_doc(\'M5 Order\', \'O-10\') %}{{ d.in_format_data(\'title\') }} {{ d.is_print_hide(\'title\') }} {{ d.get_label_from_fieldname(\'nope\') }} {{ d.nope }} {{ d.get(\'items\')[0].is_print_hide(\'qty\') }} {{ d.as_dict }}"\nrender(T, restrict_globals=True)', "run"),
	("qa1c ns restricted lists drop functions",  # :320-345: every field with "(" goes; a string is read letter by letter
	 'tb(lambda: [render(t, restrict_globals=True) for t in ("{{ frappe.get_all(\'M5 Order\', fields=[\'name\', \'count(*)\'], filters={\'name\': \'O-10\'}) }}", "{{ frappe.get_all(\'M5 Order\', {\'name\': \'O-10\'}, [\'name\', \'sleep(0)\']) }}", "{{ frappe.get_all(\'M5 Order\', fields=\'name\') }}", "{{ frappe.get_list(\'M5 Order\', [\'max(name)\'], {\'name\': \'O-10\'}) }}")])', "run"),
	("qa1c ns restricted get_all and get_list",  # :340-345
	 'T = "{{ frappe.get_all(\'M5 Perm Doc\', pluck=\'name\', order_by=\'name\') | length }} "\n'
	 'as_user(OTHER, lambda: [render(T, restrict_globals=True), render(T), render("{{ frappe.get_list(\'M5 Perm Doc\') }}", restrict_globals=True), render("{{ frappe.get_list(\'M5 Perm Doc\') }}")])', "run"),
	("qa1c ns restricted run=False is overridden",  # kwargs["run"] = True (:329, 386, 391)
	 '[render(t, restrict_globals=True) for t in ("{{ frappe.db.get_value(\'M5 Order\', \'O-10\', \'name\', run=0) }}", "{{ frappe.db.get_all(\'M5 Order\', {\'name\': \'O-10\'}, run=False) }}", "{{ frappe.db.get_single_value(\'System Settings\', \'date_format\', run=False) }}")]', "run"),
	("qa1c ns restricted render_template stays restricted",  # :395-397 drops a restrict_globals=False from the template
	 '[render("{{ frappe.render_template(\\"{{ \'get_print\' in frappe }}\\", {}, restrict_globals=False) }}", restrict_globals=g) for g in (True, False)]', "run"),
	("qa1c ns missing names",  # NamespaceDict (:57-68): `frappe.nope` is a function that raises when called; frappe.utils.nope is None
	 'tb(lambda: [render(t) for t in ("{{ frappe.nope() }}", "{{ frappe.nope is defined }} {{ frappe.nope is none }}", "{{ frappe.db.nope(1) }}", "{{ frappe.utils.nope is none }}", "{{ frappe.utils.nope() }}", "{{ frappe[\'nope\'] is defined }}", "{{ frappe.get_print is defined }}")])', "run"),
	("qa1c ns frappe.flags and frappe.request",  # a new empty _dict, never the real flags; the path of the request, or ""
	 'frappe.flags.qa1c_secret = 1\nr = render("{{ frappe.flags }} {{ frappe.flags.qa1c_secret }} [{{ frappe.request.path }}] {{ frappe.request.headers }}")\nfrappe.flags.pop("qa1c_secret")\n'
	 'r2 = at_path("/some/page", lambda: [new_jenv(), render("[{{ frappe.request.path }}] {{ frappe.form_dict.q }} {{ args.q }}")], {"q": "find"})\n[r, r2]', "run"),
	("qa1c ns drops `_` from form_dict",  # :555-556: jQuery's cache-buster is deleted from the request's own form_dict
	 'frappe.local.form_dict = frappe._dict({"_": "123", "a": 1})\nr = render("{{ _(\'Yes\') }} {{ frappe.form_dict }}")\n[r, dict(frappe.local.form_dict)]', "run"),
	("qa1c ns exceptions",  # SAFE_EXCEPTIONS (:1199-1201)
	 'from frappe.utils.safe_exec import get_safe_globals\nf = get_safe_globals()["frappe"]\n[sorted(k for k, v in f.items() if isinstance(v, type) and issubclass(v, Exception)), f["ValidationError"] is frappe.ValidationError]', "run"),
	("qa1c ns user, name and formats",
	 'as_user(CLERK, lambda: [render("{{ frappe.user }} {{ frappe.session.user }} {{ frappe.full_name }} {{ frappe.date_format }} {{ frappe.time_format }} {{ frappe.number_format }} {{ frappe.lang }} {{ frappe.get_fullname() }} {{ frappe.utils.get_user_display_id(\'Guest\') }}", restrict_globals=g) for g in (True, False)])', "run"),
]


# CASES render_template: files
PATHS = [
	("qa1c path both prefixes",  # jinja.py:196-216: "app/templates/x" first, then "templates/x" in any app; hrms and erpnext use both
	 '[render(p, {"name": "N"}) for p in (TPL + "hello.html", "templates/qa1c/hello.html")] + [render(TPL + "hello.html", context={"name": "K"}, is_path=True)]', "run"),
	("qa1c path and restrict_globals",  # :132-134
	 '[render(TPL + "hello.html", {"name": "N"}, restrict_globals=g) for g in (True, False, None)]', "run"),
	("qa1c path restricted when the common config says so",
	 'with common_conf(disable_render_safe_exec=0):\n\tr = [render(TPL + "hello.html", {"name": "N"}, restrict_globals=g) for g in (True, False, None)]\nnew_jenv()\nr', "run"),
	("qa1c path extends and include",  # the loader is used from inside templates; a missing include can be ignored
	 '[render(TPL + "child.html"), render(TPL + "include.html", {"name": "I"}), render(\'{% extends "qa_m5/templates/qa1c/base.html" %}{% block b %}from text{% endblock %}\')]', "run"),
	("qa1c path guessed from a sentence",  # one line ending in ".txt": read as a path, not found
	 'tb(lambda: [render("Dear {{ x }}, see note.txt", {"x": 1}), render("Dear {{ x }}, see note.txt\\n", {"x": 1})])', "run"),
	("qa1c path is_path flag",  # is_path only adds: False does not turn the guess off (:132)
	 'tb(lambda: [render("templates/qa1c/hello.html", {"name": 1}, is_path=False), render("Hello {{ name }}", {"name": 1}, is_path=True), render("templates/qa1c/note.txt", {"who": "me"})])', "run"),
	("qa1c path not found",  # TemplateNotFound is a TemplateError: title "Jinja Template Error" (:140-141)
	 'tb(lambda: [render("templates/qa1c/nope.html"), render("nope_app/templates/x.html"), render(\'{% include "templates/qa1c/nope.html" %}\')])', "run"),
	("qa1c path get_template",  # frappe.get_template raises Jinja's own error, unlike render_template
	 '[rerr(lambda: frappe.get_template("templates/qa1c/nope.html")), rerr(lambda: frappe.get_template(TPL + "bad.html")), rerr(lambda: frappe.get_template(TPL + "hello.html").render({"name": "G"}))]', "run"),
	("qa1c path syntax error in a file",
	 'tb(lambda: [render(TPL + "bad.html"), render("{% include \'" + TPL + "bad.html\' %}")])', "run"),
	("qa1c path get_email_from_template",  # :79-93: html and txt; a missing txt is None, a missing html is raised
	 'r = rerr(lambda: frappe.get_email_from_template("nope", None))\nh, t = frappe.get_email_from_template("print_link", {"url": "u"})\n[r, bool(h), t]', "run"),
]


# CASES render_template: errors
ERRORS = [
	("qa1c error keeps the class",  # :152-153 passes the exception itself to throw: same object, args replaced (messages.py:57-59)
	 'tb(lambda: [render(t) for t in ("{{ 1/0 }}", "{{ nope.a.b }}", "{{ frappe.throw(\'no <b>x</b>\') }}", "{{ frappe.throw(\'t\', frappe.PermissionError, \'My Title\') }}", "{{ frappe.get_doc(\'M5 Order\', \'nope\') }}", "{{ {}[\'a\'][\'b\'] }}", "{{ [1] | sum(\'x\') }}")])', "run"),
	("qa1c error text hidden by default",  # :161-176 and response.py:68-78: setting off, or not a System User, or the flag
	 'T = "{{ frappe.get_doc(\'M5 Order\', \'nope\') }}"\noff = render(T)\ndef on():\n\tr = [render(T), as_user(CLERK, lambda: render(T)), as_user(WEB, lambda: render(T)), as_user("Guest", lambda: render(T))]\n'
	 '\tfrappe.local.flags.disable_traceback = True\n\tr.append(render(T))\n\tfrappe.local.flags.pop("disable_traceback")\n\treturn r\nr = tb(on)\nmust(off != r[0], "the setting is read")\n[off, r]', "run"),
	("qa1c error compile shows the template",  # only a compile error shows the escaped source, and only to those users
	 'T = "<b>{{ x </b>"\n[render(T), tb(lambda: render(T)), tb(lambda: as_user("Guest", lambda: render(T)))]', "run"),
	("qa1c error illegal template",  # :137-138
	 'tb(lambda: [render(t, safe_render=s) for t in ("{{ x.__y }}", "{# a.__b #}ok", "ends.__", "a . __b") for s in (True, False)])', "run"),
	("qa1c error illegal template in a file",  # :137-138
	 'tb(lambda: [render("{{ x[\'__class__\'] }}", {"x": 1}), render("{{ x | attr(\'__class__\') }}", {"x": 1})])', "run"),
	("qa1c error inside a template inside a template",  # each level adds its own "Context Error" message; the class is still the first one's
	 'tb(lambda: render("{{ frappe.render_template(\\"{{ frappe.get_doc(\'M5 Order\', \'nope\') }}\\") }}"))', "run"),
	("qa1c error leaves the render flag right",
	 'r = [render("{{ 1/0 }}")[0][0], frappe.flags.in_render_safe_exec, render("{{ frappe.render_template(\'{{ 1/0 }}\') }}")[0][0], frappe.flags.in_render_safe_exec]\nr', "run"),
	("qa1c error in the message mute",  # mute_messages: the class and args are the same, no message is logged
	 'frappe.flags.mute_messages = True\nr = render("{{ 1/0 }}")\nfrappe.flags.mute_messages = False\nr', "run"),
]


# CASES the `jinja` hook. Fixture: section 0.3
HOOKS = [
	("qa1c hook frappe's own functions arrive",  # hooks.py:208-215: a module of functions, and three filters by path. One exported from Rust fails isfunction and is gone without an error
	 'from frappe.utils.jinja import get_jinja_hooks\nm, f = get_jinja_hooks()\n[sorted(k for k in m if "qa1c" not in k), sorted(f)]', "run"),
	("qa1c hook frappe's own functions work",
	 '[render("{{ resolve_class([\'a\', {\'b\': true}]) }}|{{ is_rtl() }}|{{ is_rtl(1) }}|{{ get_dom_id() | length }}|{{ inspect({\'a\': 1}) }}|{{ inspect(1, render=false) }}|{{ bundled_asset(\'x.css\') }}|{{ bundled_asset(\'/assets/y.js\') }}"), render("{{ \'2026-12-20\' | global_date_format }}{{ \'a\' | abs_url }}{{ \'*x*\' | markdown }}")]', "run"),
	("qa1c hook an app's functions by module",  # taken: every plain function the module defines, underscore and lambda included, under its attribute name
	 '[render(t, {"name": "ctx"}) for t in ("{{ qa1c_plain() }} {{ qa1c_plain(7) }}", "{{ qa1c_second_name(3) }}", "{{ _qa1c_underscore() }}", "{{ qa1c_lambda() }}", "{{ qa1c_ctx() }}", "{{ qa1c_whitelisted() }}")]', "run"),
	("qa1c hook what a module does not give",  # :256: functools.wraps copies __module__, so a wrapped foreign function is dropped; so are partials, classes, builtins, imports
	 'render("{% for n in [qa1c_wraps_cint, qa1c_partial, Qa1cClass, qa1c_builtin, flt, functools] %}{{ n is defined }} {% endfor %}")', "run"),
	("qa1c hook an app's functions by path",  # :258-260: named by __name__, not by the path; anything that is not a FunctionType is dropped
	 '[render(t) for t in ("{{ one(4) }}", "{{ alias is defined }} {{ _real_name() }}", "{{ part is defined }} {{ Klass is defined }}", "{{ cint(\'5\') }}")]', "run"),
	("qa1c hook wins over a safe global and a filter",  # jinja.py:36-38: hooks are applied last
	 '[render("{{ guess_mimetype(\'x.png\') }} {{ \'a b\' | wordcount }} {{ \'hey\' | shout }}", restrict_globals=g) for g in (True, False)]', "run"),
	("qa1c hook in an app's own environment",  # erpnext builds its own: no hook, no safe global
	 'from jinja2.sandbox import SandboxedEnvironment\nfrom frappe.utils.jinja import set_filters\nenv = SandboxedEnvironment(); set_filters(env)\n[rerr(lambda: env.from_string("{{ qa1c_plain is defined }} {{ \'a b\' | wordcount }}").render())]', "run"),
]


# CASES isolation: what one render, script or request leaves for the next
ISOLATION = [
	("qa1c iso namespace in one request",  # jinja.py:16-18
	 'a = render("{{ frappe.session.user }} {{ frappe.form_dict.q }}")\nfrappe.local.form_dict = frappe._dict(q="new")\nb = render("{{ frappe.session.user }} {{ frappe.form_dict.q }}")\n'
	 'c = as_user(OTHER, lambda: render("{{ frappe.session.user }} {{ frappe.form_dict.q }}"))\n[a, b, c]', "run"),
	("qa1c iso what a template sets",  # {% set %} and a changed global
	 '[render("{% set scrub = 5 %}{{ scrub }}"), render("{{ scrub(\'A B\') }}"), render("{% do 1 %}"), render("{% set _x = frappe.flags.update({\'k\': 1}) %}{{ frappe.flags }}"), render("{{ frappe.flags }}"), dict(frappe.flags).get("k")]', "run"),
	("qa1c iso print_language swaps both environments",  # translate.py:975-992
	 'from frappe.translate import print_language\nT = "{{ _(\'Yes\') }} {{ frappe.lang }}"\na = render(T)\nwith print_language("de"):\n\tb = render(T)\nwith print_language(None):\n\tc = render(T)\n[a, b, c, render(T), frappe.local.lang]', "run"),
	("qa1c iso an imported macro without context",  # jinja.py:24-25
	 'T = "{% from \'qa_m5/templates/qa1c/macros.html\' import who %}{{ who() }}"\na = render(T)\nb = as_user(CLERK, lambda: render(T))\n[a, b]', "run"),
	("qa1c iso an imported macro with context",
	 'T = "{% from \'qa_m5/templates/qa1c/macros2.html\' import who with context %}{{ who() }}"\na = render(T)\nb = as_user(CLERK, lambda: render(T))\n[a, b]', "run"),
	("qa1c iso a macro in both environments",  # jinja.py:24-25
	 'T = "{% from \'qa_m5/templates/qa1c/macros3.html\' import who %}{{ who() }}"\n[render(T, restrict_globals=True), render(T, restrict_globals=False), render(T, restrict_globals=True)]', "run"),
]


# CASES safe_eval: the forms the apps use first
ORDER_DOC = 'doc = frappe.get_doc(*ORDER1)\n'
EVAL_APPS = [
	("qa1c eval literals",  # erpnext email_digest.py:421, stock_ledger.py:768, 1009
	 '[ev(t) for t in ("(\'Item\', \'WH - A\')", "[[10.0, 5.0], [1, 2.5]]", "\'text\'", "(1,)", "{\'a\': [None, True]}", "-1.5", " 5", "5 ", "1_000", "b\'x\'", "...")]', "run"),
	("qa1c eval condition on locals",  # erpnext (condition, None, data): pricing_rule/utils.py, shipping, bank rules
	 'ctx = {"qty": 5, "rate": 2.5, "customer_group": "Retail", "tags": ["a", "b"], "none": None}\n'
	 '[ev(t, None, dict(ctx)) for t in ("qty > 4 and rate < 3", "customer_group in (\'Retail\', \'Bulk\')", "\'a\' in tags", "qty * rate if none is None else 0", "not none", "nope == 1", "[t for t in tags if t != \'a\']", "int(rate) + round(rate, 0) + long(\'7\') + float(\'1.5\')", "tags[0] + tags[-1]", "tags[1:]", "f\'{qty}\'", "f\'{rate:.3f}\'")]', "run"),
	("qa1c eval document as a global",  # erpnext stock_controller.py:1711 {"doc": row, "parent": self}; notification.py uses the same form
	 ORDER_DOC + '[ev(t, {"doc": doc.items[0], "parent": doc}) for t in ("doc.item == \'a\' and parent.amount == 5", "doc.qty + parent.amount", "parent.get(\'title\')", "parent.get(\'nope\', 7)", "parent.nope", "parent.docstatus == 0", "parent.docstatus.is_draft()", "len(parent.items)", "parent.items[0].item", "[r.item for r in parent.items]", "parent.is_new()", "parent.get_formatted(\'amount\')")]', "run"),
	("qa1c eval document as a local",
	 ORDER_DOC + '[ev(t, None, {"doc": doc}) for t in ("doc.title", "doc.name == \'O-10\'", "doc.get(\'items\')[1].item", "doc.has_value_changed(\'title\')", "doc.get_doc_before_save()")]', "run"),
	("qa1c eval document as a dict",  # erpnext service_level_agreement.py and crm: as_dict() plus a small frappe of get_safe_globals()["frappe"]["utils"]
	 'from frappe.utils.safe_exec import get_safe_globals\n' + ORDER_DOC +
	 'ctx = {"doc": doc.as_dict(), "nowdate": frappe.utils.nowdate, "frappe": frappe._dict(utils=get_safe_globals().get("frappe").get("utils"))}\n'
	 '[ev(t, None, dict(ctx)) for t in ("doc.title == \'O-10\'", "doc.amount > 4", "frappe.utils.cint(\'5\') + frappe.utils.flt(\'1.5\')", "frappe.utils.getdate(\'2026-12-20\').year", "frappe.utils.add_days(\'2026-12-20\', 1)", "frappe.utils.date_diff(\'2026-12-31\', \'2026-12-20\')", "nowdate() == frappe.utils.nowdate()", "frappe.utils.nope()", "frappe.db", "doc.nope is None")]', "run"),
	("qa1c eval status updater",  # erpnext status_updater.py:267-276: `self` is a dict, and functions are passed in
	 ORDER_DOC + 'ctx = {"self": doc.as_dict(), "getdate": frappe.utils.getdate, "nowdate": frappe.utils.nowdate, "get_value": frappe.db.get_value}\n'
	 '[ev(t, None, dict(ctx)) for t in ("self.docstatus==0", "self.amount == 5 and getdate(\'2026-12-20\') < getdate(\'2026-12-21\')", "get_value(\'M5 Order\', self.name, \'title\')", "self.title and not self.nope")]', "run"),
	("qa1c eval NameError text",  # erpnext quality_inspection.py:466-471 cuts the name out of e.args[0]
	 '[ev(t, None, {"mean": 1}) for t in ("reading_1 + mean", "mean +", "mean / 0", "mean(1)", "\'a\' + mean")]', "run"),
	("qa1c eval min and max passed as globals or locals",  # erpnext supplier_scorecard (formula, None, {"max": max, "min": min}); without them they do not exist
	 '[ev("max(0, min(100, 120))", None, {"max": max, "min": min}), ev("max(0, 1)"), ev("sum([1, 2])"), ev("abs(-1)"), ev("str(1)"), ev("len(\'a\')"), ev("bool(1)")]', "run"),
	("qa1c eval locals win over int",  # erpnext financial_report_engine.py:1355; as globals the four names are overwritten
	 '[ev("int + long", None, {"int": 2, "long": 3}), ev("int", {"int": 2}), ev("round(2.5)", {"round": 9}), ev("round(2.5)", None, {"round": lambda x: "mine"})]', "run"),
	("qa1c eval writes into the caller's globals",  # safe_exec.py:149-150; hrms appraisal.py:206 passes its data there and reads it again
	 'g = {"goal_score": 4.5}\nr = ev("goal_score * 2", g)\n[r, sorted(g), g["__builtins__"], g["int"] is int, g["_getitem_"].__name__]', "run"),
	("qa1c eval leaves an empty globals alone",  # `eval_globals or {}`: an empty dict is replaced, so nothing is written to it
	 'g, l = {}, {"a": 1}\nr = ev("a", g, l)\n[r, g, l]', "run"),
	("qa1c eval tax slab",  # hrms income_tax_slab.py:99
	 'import datetime\nfrom frappe.utils import cint, get_first_day, get_last_day, getdate, rounded, add_days\n'
	 'g = {"int": int, "float": float, "long": int, "round": round, "rounded": rounded, "date": datetime.date, "getdate": getdate, "get_first_day": get_first_day, "get_last_day": get_last_day}\n'
	 'l = {"annual_taxable_earning": 500000, "start_date": getdate("2026-12-05"), "gender": "Female"}\n'
	 '[ev(t, g, l) for t in ("annual_taxable_earning > 250000 and gender == \'Female\'", "get_first_day(start_date) == date(2026, 12, 1)", "get_last_day(start_date).day", "rounded(annual_taxable_earning / 7)", "start_date.month", "start_date.strftime(\'%Y\')")]', "run"),
	("qa1c eval hrms reads UNSAFE_ATTRIBUTES",  # hrms payroll/utils.py:118-160: set arithmetic, then membership
	 'from frappe.utils.safe_exec import UNSAFE_ATTRIBUTES\nu = set(UNSAFE_ATTRIBUTES).union(["__"]) - {"format"}\n[type(UNSAFE_ATTRIBUTES).__name__, len(UNSAFE_ATTRIBUTES), sorted(UNSAFE_ATTRIBUTES), sorted(u), "f_back" in UNSAFE_ATTRIBUTES, "format" in UNSAFE_ATTRIBUTES]', "run"),
]


# CASES safe_eval: rules
EVAL_RULES = [
	("qa1c eval statements and blocked nodes",  # :185-192: ast.parse in eval mode first, then walrus and lambda, then RestrictedPython
	 '[(lambda r: ["generator", list(r[0])] if hasattr(r[0], "send") else r)(ev(t)) for t in ("(x := 5)", "[y := 1, y]", "lambda: 1", "1 + (lambda: 1)()", "a = 1", "import os", "x; y", "", "   ", "#c", "yield 1", "await x", "(i for i in [1])", "[i for i in [1, 2]]", "{i: 1 for i in [1]}", "f(*a)")]', "run"),
	("qa1c eval line and column",  # the text names both; the column is an offset in UTF-8 bytes
	 '[ev(t) for t in ("(\\n1 +\\n  (x := 5))", "\'\u00e9\u00e9\' + (x := \'a\')", "a and (lambda: 1)")]', "run"),
	("qa1c eval not a string",
	 '[ev(t) for t in (None, 5, b"1", ["1"])]', "run"),
	("qa1c eval width folding",  # :142: NFKC, so a full-width letter or digit is the plain one, in names and in text
	 '[ev("\uff11 + 1"), ev("\uff56\uff41\uff4c", None, {"val": 7}), ev("\'\uff21\ufb01\'"), ev("\u2460")]', "run"),
	("qa1c eval document methods",  # :923 five methods; everything else callable, and `flags`, is refused with one text; the name is in bold
	 ORDER_DOC + '[ev(t, None, {"doc": doc}) for t in ("doc.save()", "doc.delete", "doc.db_set(\'title\', \'x\')", "doc.flags", "doc.run_method(\'validate\')", "doc.as_dict()", "doc.meta", "doc.get(\'save\')", "doc.get(\'flags\')", "doc.get(\'nope\')", "doc.doctype")]', "run"),
	("qa1c eval document optional fields",  # model/__init__.py OPTIONAL_FIELDS: read through get(), refused as attributes because of the underscore
	 ORDER_DOC + '[ev(t, None, {"doc": doc}) for t in ("doc.get(\'_assign\')", "doc._assign", "doc.get(\'_user_tags\')", "doc.get(\'_comments\')", "doc.get(\'_meta\')", "doc.get(\'_action\')")]', "run"),
	("qa1c eval lists and dicts are copies",  # :_copy_if_container: changing what an expression read does not change the document
	 ORDER_DOC + 'ev("doc.items.append(5)", None, {"doc": doc})\nev("doc.get(\'items\').clear()", None, {"doc": doc})\nr = ev("doc.items", None, {"doc": doc})[0]\n[len(doc.items), r is doc.items, r[0] is doc.items[0]]', "run"),
	("qa1c eval excluded utils",  # :157-183
	 'from frappe.utils.data import get_image_thumbnail_uri, map_trackers\n'
	 '[ev("f", None, {"f": map_trackers}), ev("f", {"f": map_trackers}), ev("a[\'b\']", None, {"a": {"b": get_image_thumbnail_uri, "c": 1}}), ev("a", None, {"a": {"b": get_image_thumbnail_uri, "c": 1}}),\n'
	 ' ev("callable", None, {"callable": 1}), ev("a[\'b\'][\'c\'][\'d\'][\'e\'] is None", None, {"a": {"b": {"c": {"d": {"e": map_trackers}}}}})]', "run"),
	("qa1c eval excluded utils copies the namespace",  # the caller's dict keeps its entries: a copy is changed
	 'from frappe.utils.data import map_trackers\nl = {"f": map_trackers, "x": 1}\nr = ev("x", None, l)\n[r, sorted(l), "f" in l]', "run"),
	("qa1c eval expression_safe_globals",
	 'from frappe.utils.safe_exec import expression_safe_globals\ng = expression_safe_globals()\nu = g["frappe"]["utils"]\n[sorted(g), sorted(g["frappe"]), len(u), sorted(k for k in ("map_trackers", "parse_and_map_trackers_from_url", "get_image_thumbnail_uri", "cint", "get_fullname") if k in u)]', "run"),
	("qa1c eval frappe.safe_eval is the same function",
	 'from frappe.utils.safe_exec import safe_eval\n[safe_eval("1 + 1"), frappe.safe_eval("1 + 1"), rerr(lambda: frappe.safe_eval("a", eval_locals={"a": 3})), rerr(lambda: frappe.safe_eval("a", {"a": 4}, None))]', "run"),
	("qa1c eval and the script flag",  # query_builder/utils.py:232
	 'ev("f()", None, {"f": lambda: frappe.flags.in_safe_exec})', "run"),
]


# CASES the namespace as the apps read it
GLOBALS = [
	("qa1c globals names",
	 'from frappe.utils.safe_exec import exec_safe_globals, get_safe_globals, render_safe_globals\nf, r = get_safe_globals(), render_safe_globals()\n'
	 '[get_safe_globals is exec_safe_globals, sorted(f), sorted(f["frappe"]), sorted(f["frappe"]["db"]), sorted(f["frappe"]["utils"]), sorted(f["frappe"]["website"]), sorted(r), sorted(r["frappe"]), sorted(r["frappe"]["db"])]', "run"),
	("qa1c globals what kind each name is",  # type names; a callable that Rust defines shows here as builtin_function_or_method, which no app sees: read the list, do not chase it
	 'from frappe.utils.safe_exec import get_safe_globals\nf = get_safe_globals()\nkind = lambda v: "callable" if callable(v) and not isinstance(v, (type, dict)) else type(v).__name__\n'
	 '[[k, kind(v)] for k, v in sorted(f.items())] + [["frappe." + k, kind(v)] for k, v in sorted(f["frappe"].items())] + [["db." + k, kind(v)] for k, v in sorted(f["frappe"]["db"].items())]', "run"),
	("qa1c globals the same functions as the modules",  # an app that patches or compares sees the module's own objects
	 'from frappe.utils.safe_exec import get_safe_globals\nf = get_safe_globals()\nu = f["frappe"]["utils"]\n'
	 '[u["cint"] is frappe.utils.cint, u["flt"] is frappe.utils.flt, u["getdate"] is frappe.utils.getdate, u["get_fullname"] is frappe.utils.get_fullname, f["frappe"]["throw"] is frappe.throw, f["frappe"]["get_doc"] is frappe.get_doc, f["_"] is frappe._, f["frappe"]["ValidationError"] is frappe.ValidationError, f["dict"] is dict]', "run"),
	("qa1c globals a new one each call",  # erpnext and crm keep a reference to .utils across calls
	 'from frappe.utils.safe_exec import get_safe_globals\na, b = get_safe_globals(), get_safe_globals()\na["frappe"]["zz"] = 1\na["frappe"]["utils"]["zz"] = 1\na["frappe"]["db"].pop("commit")\n[a is b, "zz" in b["frappe"], "zz" in b["frappe"]["utils"], "commit" in b["frappe"]["db"], a["frappe"]["flags"] is b["frappe"]["flags"], a["frappe"]["flags"] is frappe.flags]', "run"),
	("qa1c globals of this request",
	 'from frappe.utils.safe_exec import get_safe_globals\nfrappe.local.form_dict = frappe._dict(a=1, _="123")\nf = get_safe_globals()\nr = [f["args"] is frappe.local.form_dict, dict(f["frappe"]["form_dict"]), f["frappe"]["user"], f["frappe"]["session"]["user"], f["frappe"]["lang"], f["frappe"]["date_format"], f["frappe"]["time_format"], str(f["frappe"]["number_format"]), "response" in f["frappe"]]\n'
	 'r.append(as_user(CLERK, lambda: [get_safe_globals()["frappe"]["user"], get_safe_globals()["frappe"]["session"]["user"]]))\nr', "run"),
	("qa1c globals exceptions",
	 'from frappe.utils.safe_exec import SAFE_EXCEPTIONS\n[len(SAFE_EXCEPTIONS), sorted(SAFE_EXCEPTIONS)]', "run"),
	("qa1c globals autocomplete",  # get_keys_for_autocomplete: the Server Script form asks for it
	 'from frappe.utils.safe_exec import get_keys_for_autocomplete\n[list(get_keys_for_autocomplete("a", {"b": 1, "_c": 2, "d": len, "form_dict": {"x": 1}, "e": {}, "f": frappe.ValidationError, "g": {"h": {"i": 1}}}, max_depth=2)), list(get_keys_for_autocomplete("_x", 1))]', "run"),
]


# CASES safe_exec
SCRIPT = [
	("qa1c script off by default",  # :97-110: only the common config turns scripts on
	 'from frappe.utils.safe_exec import is_safe_exec_enabled, safe_exec\nr = []\nr.append([is_safe_exec_enabled(), rerr(lambda: safe_exec("x = 1"))])\n'
	 'with common_conf(server_script_enabled=0):\n\tr.append([is_safe_exec_enabled(), rerr(lambda: safe_exec("x = 1"))])\nwith common_conf(server_script_enabled=1):\n\tr.append([is_safe_exec_enabled(), rerr(lambda: safe_exec("x = 1"))[0][0] is not None])\nr', "run"),
	("qa1c script on in the site's own config is still off",
	 'from frappe.utils.safe_exec import is_safe_exec_enabled, safe_exec\nwith_conf({"server_script_enabled": 1}, lambda: [is_safe_exec_enabled(), rerr(lambda: safe_exec("x = 1"))])', "run"),
	("qa1c script what it returns",  # :129: the globals and the locals it was given, None included
	 'from frappe.utils.safe_exec import safe_exec\nwith common_conf(server_script_enabled=1):\n\ta, b = safe_exec("x = 1", None, {})\n\tc, d = safe_exec("y = z + 1", {"z": 1})\n[type(a).__name__, b, "x" in a, d, c["y"], c["z"], "y" in a]', "run"),
	("qa1c script data and loops",  # a loop may unpack pairs, a plain `a, b = 1, 2` may not (no _unpack_sequence_); `_dict(...)` is allowed, `frappe._dict(...)` is not
	 '[script("""a = {}\nfor i in range(3):\n\ta[i] = i * 2\nb = [x for x in a.values() if x]\nb.append(9)\nc = 0\nfor k, v in a.items():\n\tc += v\nd = sorted(b, reverse=True)[0]\ndel a[0]\ne = "{0}".join(["x", "y"])"""),\n'
	 ' script("a, *b = [1, 2, 3]\\nc = dict(x=1)\\nc[\'y\'] = 2\\nd = max(b)"), script("x = 1\\nx.y = 2"), script("d = _dict(a=1)\\nd.b = 2\\nr = [d.a, d.b]\\nd = 0"), script("d = frappe._dict(a=1)"), script("a, b = 1, 2"), script("with open(\'x\') as f:\\n\\tpass"), script("try:\\n\\t1/0\\nexcept Exception as e:\\n\\tr = 1")]', "run"),
	("qa1c script names inside a function",  # with separate locals (document events: server_script_utils) a function does not see the script's own names; without them (API scripts) it does
	 'from frappe.utils.safe_exec import safe_exec\nC = "x = 1\\ndef f():\\n\\treturn x\\ny = f()"\nwith common_conf(server_script_enabled=1):\n\tr = [rerr(lambda: safe_exec(C)[0].get("y")), rerr(lambda: safe_exec(C, None, {})[1])]\nr', "run"),
	("qa1c script exceptions keep their class",
	 '[script(c) for c in ("1/0", "frappe.throw(\'no\', frappe.PermissionError)", "nope", "frappe.nope()", "frappe.utils.nope", "frappe.db.nope()", "raise frappe.ValidationError(\'x\')", "x = (", "int(\'x\')")]', "run"),
	("qa1c script print and log",  # :79-86: print goes to frappe.log, stripped
	 'r = script("print(\'a\', 1, sep=\'-\')\\nprint()\\nlog(\'b\')\\nx = 1")\n[r, list(frappe.local.debug_log)]', "run"),
	("qa1c script reads and writes through documents",  # not restricted here: a real document, whose title is changed and not saved
	 'script("d = frappe.get_doc(\'M5 Order\', \'O-10\')\\nd.title = \'t\'\\nr = [d.title, d.items[0].item, d.get(\'amount\')]\\nn = frappe.new_doc(\'M5 Order\')\\nn.title = \'z\'\\nd = None\\nn = n.title")', "run"),
	("qa1c script commit is taken out when asked",  # :117-121
	 'r = []\nfor k in (False, True):\n\tr.append(script("r = [\'commit\' in frappe.db, \'rollback\' in frappe.db, \'add_index\' in frappe.db]", restrict_commit_rollback=k))\nr.append(script("frappe.db.commit()", restrict_commit_rollback=True))\n'
	 'r.append(script("r = [\'commit\' in frappe.db, \'rollback\' in frappe.db, \'add_index\' in frappe.db]"))\nr.append(render("{{ \'commit\' in frappe.db }}"))\nr', "run"),
	("qa1c script leaves nothing for the next one",  # each call builds its own namespace, so `_globals`, names and changes to frappe.utils are gone
	 'r = [script("frappe[\'zz\'] = 1\\nfrappe.utils[\'zz\'] = 2\\nfrappe.flags.zz = 3\\ny = 1", {"given": 5})]\nr.append(script("r = [\'zz\' in frappe, \'zz\' in frappe.utils, \'zz\' in frappe.flags]"))\nr.append(script("given"))\nr.append(render("{{ frappe.zz is defined }} {{ given is defined }} {{ frappe.flags.zz }}"))\nr', "run"),
	("qa1c script flags are put back",  # :195-207
	 'r = []\nscript("r.append(f())", {"r": r, "f": lambda: frappe.flags.in_safe_exec})\nr.append(frappe.flags.in_safe_exec)\nscript("1/0")\nr.append(frappe.flags.in_safe_exec)\nr', "run"),
	("qa1c script file name",  # :123-125: tracebacks name the script
	 'import sys\nseen = []\nfrom frappe.utils.safe_exec import safe_exec\nwith common_conf(server_script_enabled=1):\n\tsafe_exec("f()", {"f": lambda: seen.append(sys._getframe(1).f_code.co_filename)}, script_filename="My Script-1")\n\tsafe_exec("f()", {"f": lambda: seen.append(sys._getframe(1).f_code.co_filename)})\nfrappe.safe_eval("f()", None, {"f": lambda: seen.append(sys._getframe(1).f_code.co_filename)})\nseen', "run"),
	("qa1c script template inside",  # frappe.render_template in a script is the full one; the render flag is set and taken off again
	 '[script("r = frappe.render_template(\'{{ a }} {{ frappe.new_doc is defined }}\', {\'a\': 1})"), frappe.flags.in_render_safe_exec, frappe.flags.in_safe_exec]', "run"),
	("qa1c script call swaps form_dict and puts it back",  # :796-821
	 'from frappe.utils.safe_exec import call_whitelisted_function, call_with_form_dict\nfrappe.local.form_dict = keep = frappe._dict(a=1)\n'
	 'r = [call_with_form_dict(lambda: dict(frappe.local.form_dict), {"b": 2}), call_with_form_dict(lambda: frappe.local.form_dict is keep, {}), rerr(lambda: call_with_form_dict(lambda: 1/0, {"b": 1})), frappe.local.form_dict is keep]\n'
	 'r.append(script("r = frappe.call(\'frappe.ping\')"))\nr.append(rerr(lambda: call_whitelisted_function("frappe.utils.cint", s=5)))\nr.append(with_request(lambda: rerr(lambda: call_whitelisted_function("frappe.client.get_value", doctype="M5 Order", filters="O-10", fieldname="title"))))\nr.append(frappe.local.form_dict is keep)\nr', "run"),
	("qa1c script run_script without the script",  # Server Script is a later batch: until then the error is all there is
	 'script("run_script(\'nope\', a=1)")', "run"),
]


# CASES oauth: made-up providers inside the transaction. No request is sent: the flow object only builds a URL
OAUTH = [
	("qa1c oauth login page",  # crm api/auth.py:7-35 and hrms api/oauth.py:7-28, as Guest: enabled keys, then get_oauth_keys(name), then the URL
	 'from frappe.utils.oauth import get_oauth_keys\nsocial()\nsocial("qa1c-off", enable_social_login=0)\n'
	 'def go():\n\tr = []\n\tfor p in frappe.get_all("Social Login Key", filters={"enable_social_login": 1, "name": ["like", "qa1c%"]}, fields=["name", "client_id", "base_url", "provider_name", "icon"], order_by="name"):\n\t\tif p.client_id and p.base_url and get_oauth_keys(p.name):\n\t\t\tr += [p.name, authorize(p.name, "/crm"), authorize(p.name, "/hrms")]\n\treturn r\nas_user("Guest", go)', "run"),
	("qa1c oauth url parts",  # utils/oauth.py:112-127: state and redirect_uri first, auth_url_data over them, client_id last; rauth sorts nothing
	 'social()\nauthorize("qa1c", "/app")', "run"),
	("qa1c oauth auth_url_data may replace redirect_uri and state",
	 'social(auth_url_data=json.dumps({"redirect_uri": "https://other.example/x", "state": "fixed", "prompt": "a b&c=\\u00e9"}))\nauthorize("qa1c", "/app")', "run"),
	("qa1c oauth no extra data", 'social(auth_url_data=None)\nsocial("qa1c2", auth_url_data="")\n[authorize("qa1c", "/app"), authorize("qa1c2", "/app")]', "run"),
	("qa1c oauth bad extra data", 'from frappe.utils.oauth import get_oauth2_authorize_url\nsocial(auth_url_data="{x")\n[rerr(lambda: get_oauth2_authorize_url("qa1c", "/"))[0][1]]', "run"),
	("qa1c oauth redirect targets", 'social()\n[authorize("qa1c", t) for t in ("", None, "/app?x=1&y=2", "https://elsewhere.example/")]', "run"),
	("qa1c oauth custom base url",  # :23-46 build_oauth_url: plain text join, an absolute URL stays
	 'social("qa1c-a", custom_base_url=1, base_url="https://b.example", authorize_url="/auth")\nsocial("qa1c-b", custom_base_url=1, base_url="https://b.example/", authorize_url="auth")\nsocial("qa1c-c", custom_base_url=1, authorize_url="https://z.example/auth")\nsocial("qa1c-d", custom_base_url=0, authorize_url="/auth")\n[authorize(n, "/")[0] for n in ("qa1c-a", "qa1c-b", "qa1c-c", "qa1c-d")]', "run"),
	("qa1c oauth keys from the site config",  # :87-88: `<provider>_login` wins over the row; only the two keys are returned
	 'from frappe.utils.oauth import get_oauth_keys\nsocial()\nwith_conf({"qa1c_login": {"client_id": "conf-client", "client_secret": "conf-made-up", "redirect_uri": "https://c.example/cb", "z": 1}}, lambda: [get_oauth_keys("qa1c"), authorize("qa1c", "/", "conf-made-up")])', "run"),
	("qa1c oauth provider only in the site config",  # keys are found, the flow needs the row: KeyError
	 'from frappe.utils.oauth import get_oauth2_authorize_url, get_oauth_keys\nwith_conf({"qa1cx_login": {"client_id": "a", "client_secret": "b"}}, lambda: [get_oauth_keys("qa1cx"), rerr(lambda: get_oauth2_authorize_url("qa1cx", "/"))])', "run"),
	("qa1c oauth keys from the row", 'from frappe.utils.oauth import get_oauth_keys\nsocial()\n[get_oauth_keys("qa1c"), as_user("Guest", lambda: sorted(get_oauth_keys("qa1c")))]', "run"),
	("qa1c oauth no secret",  # get_decrypted_password raises, so both apps' login pages fail for every provider
	 'from frappe.utils.oauth import get_oauth2_authorize_url, get_oauth_keys\nsocial(secret=None)\n[rerr(lambda: get_oauth_keys("qa1c")), rerr(lambda: get_oauth2_authorize_url("qa1c", "/"))]', "run"),
	("qa1c oauth unknown provider", 'from frappe.utils.oauth import get_oauth2_authorize_url, get_oauth_keys\n[rerr(lambda: get_oauth_keys("qa1c-none")), rerr(lambda: get_oauth2_authorize_url("qa1c-none", "/")), rerr(lambda: get_oauth_keys(None))]', "run"),
	("qa1c oauth state is used once",  # create_oauth_state / consume_oauth_state: 32 hex digits, 600 seconds, gone after the first read
	 'from frappe.utils.oauth import consume_oauth_state, create_oauth_state\ns = create_oauth_state("/app/x")\n[len(s), consume_oauth_state(s), consume_oauth_state(s), consume_oauth_state(""), consume_oauth_state("nope")]', "run"),
]
LIFECYCLE_QA |= {"qa1c oauth keys from the row"}


# CASES writes and guarded reads while a template renders. Each reads the row back by plain SQL
P1 = '"select code from `tabM5 Plain Doc` where name=\'q5b-p1\'"'
O10 = '"select title, amount, modified_by from `tabM5 Order` where name=\'O-10\'"'
def wr(label, exprs, check, mark=True):
	"""A case that renders each expression and then reads the rows back: [[render's result, rows], ...].
	frappe.call in a template needs a request whose method the function allows (handler.py:102-113), so those get a POST."""
	go = 'with_request(lambda: tb(lambda: render(t)), method="POST") if "frappe.call(" in t else tb(lambda: render(t))'
	code = "r = []\nfor t in (" + ", ".join(repr("{{ " + e + " }}") for e in exprs) + ",):\n\tr.append([" + go + ", frappe.db.sql(" + check + ")])\nr"
	if mark:
		LIFECYCLE_QA.add(label)
	return (label, code, "run")

WRITES = [
	# refused before any row changes (query_builder/utils.py:251-254)
	wr("qa1c write refused: set_value", ['frappe.db.set_value("M5 Plain Doc", "q5b-p1", "code", "x")', 'frappe.db.set_value("M5 Plain Doc", {"name": "q5b-p1"}, "code", "x")', 'frappe.db.set_value("M5 Plain Doc", "q5b-p1", {"code": "x"}, update_modified=False)', 'frappe.db.set_single_value("System Settings", "country", "x")'], P1),
	wr("qa1c write refused: a Single", ['frappe.db.set_value("System Settings", None, "country", "x")'], '"select count(*) from `tabSingles` where doctype=\'System Settings\' and field=\'country\' and value=\'x\'"'),
	wr("qa1c write refused: delete_doc", ['frappe.delete_doc("M5 Plain Doc", "q5b-p1")', 'frappe.get_doc("M5 Plain Doc", "q5b-p1").delete()', 'frappe.call("frappe.client.delete", doctype="M5 Plain Doc", name="q5b-p1")'], P1),
	wr("qa1c write refused: document helpers", ['frappe.get_doc("M5 Plain Doc", "q5b-p1").db_set("code", "x")', 'frappe.get_doc("M5 Plain Doc", "q5b-p1").db_set({"code": "x"}, update_modified=False)', 'frappe.get_doc("M5 Plain Doc", "q5b-p1").update_modified()'], P1),
	wr("qa1c write refused: rename_doc", ['frappe.rename_doc("M5 Tree", "t-c", "qa1c-new", force=True)'], '"select name from `tabM5 Tree` where name in (\'t-c\', \'qa1c-new\')"'),
	wr("qa1c write refused: query builder", ['frappe.qb.from_("M5 Plain Doc").delete().run()', 'frappe.qb.update("M5 Plain Doc").set("code", "x").run()', 'frappe.qb.into("M5 Plain Doc").columns("name", "code").insert("qa1c-1", "x").run()', 'frappe.qb.update("M5 Plain Doc").set("code", "x").walk()'], P1),
	wr("qa1c write refused: raw text", ['frappe.db.sql("update `tabM5 Plain Doc` set code=\'x\'")', 'frappe.db.sql("  DELETE from `tabM5 Plain Doc`")', 'frappe.db.sql("(select 1)")', 'frappe.db.sql("select 1")'], P1),
	("qa1c write refused, then the connection still works",
	 '[render("{{ frappe.db.set_value(\'M5 Plain Doc\', \'q5b-p1\', \'code\', \'x\') }}"), render("{{ frappe.db.get_value(\'M5 Plain Doc\', \'q5b-p1\', \'code\') }}"), frappe.flags.in_render_safe_exec, code1()]', "run"),

	# refused at a later statement
	wr("qa1c write half done: save with a child table", ['frappe.get_doc("M5 Order", "O-10").update({"title": "qa1c half"}).save()'], O10),  # document.py:2946, then 913-925
	wr("qa1c write half done: tree node", ['frappe.get_doc("M5 Tree", "t-c").update({"amount": 991}).save()'], '"select amount, lft, rgt from `tabM5 Tree` where name=\'t-c\'"'),
	wr("qa1c write half done: comment", ['frappe.get_doc("M5 Assign Doc", "q5b-a1").add_comment("Comment", "qa1c half")'], '"select c.reference_name, ifnull(d._comments, \'\') from `tabComment` c join `tabM5 Assign Doc` d on d.name=c.reference_name where c.content like \'%qa1c half%\'"'),  # comment.py:282
	wr("qa1c write half done: tag", ['frappe.get_doc("M5 Assign Doc", "q5b-a1").add_tag("qa1ctag")'], '"select t.name, ifnull(d._user_tags, \'\') from `tabTag` t, `tabM5 Assign Doc` d where t.name=\'qa1ctag\' and d.name=\'q5b-a1\'"'),

	# other functions
	wr("qa1c write: insert", ['frappe.get_doc({"doctype": "M5 Plain Doc", "code": "qa1c-2"}).insert().code', 'frappe.copy_doc(frappe.get_doc("M5 Plain Doc", "q5b-p1")).update({"code": "qa1c-3"}).insert().code', 'frappe.call("frappe.client.insert", doc={"doctype": "M5 Plain Doc", "code": "qa1c-4"}).code'], '"select code from `tabM5 Plain Doc` where code like \'qa1c-%\' order by code"'),
	("qa1c write frappe.call follows the request",  # handler.py:102-113
	 't = \'{{ frappe.call("frappe.client.insert", doc={"doctype": "M5 Plain Doc", "code": "qa1c-get"}).code }}\'\n'
	 'r = [with_request(lambda: tb(lambda: render(t)), method="GET"), tb(lambda: render(t)), with_request(lambda: render(\'{{ frappe.call("frappe.ping") }}\'), method="GET")]\n'
	 '[r, frappe.db.sql("select count(*) from `tabM5 Plain Doc` where code=\'qa1c-get\'")]', "run"),
	wr("qa1c write: insert with children", ['frappe.get_doc({"doctype": "M5 Order", "title": "qa1c-5", "amount": 1, "party": "Administrator", "items": [{"item": "a", "qty": 1}]}).insert().title'], '"select o.title, i.item from `tabM5 Order` o join `tabM5 Order Item` i on i.parent=o.name where o.title=\'qa1c-5\'"'),
	wr("qa1c write: save without a child table", ['frappe.get_doc("M5 Plain Doc", "q5b-p1").update({"code": "q5b-p1"}).save().code', 'frappe.call("frappe.client.set_value", doctype="M5 Plain Doc", name="q5b-p1", fieldname="code", value="q5b-p1").code'], '"select code, modified_by from `tabM5 Plain Doc` where name=\'q5b-p1\'"'),
	wr("qa1c write: series", ['frappe.get_doc({"doctype": "M5 Series Doc", "naming_series": "QA1C-.###"}).insert().name'], '"select name, current from `tabSeries` where name like \'QA1C%\'"'),
	wr("qa1c write: log_error", ['frappe.log_error("qa1c title", "qa1c text") is none'], '"select method, error from `tabError Log` where method=\'qa1c title\'"'),
	wr("qa1c write: commit and rollback", ['frappe.db.commit()', 'frappe.db.rollback()'], P1),

	# a file (jinja.py:72-76, 150)
	("qa1c write: get_template().render()",
	 '[rerr(lambda: frappe.get_template(TPL + "write.html").render()), code1()]', "run"),
	("qa1c write refused: the same file through render_template",
	 '[tb(lambda: render(TPL + "write.html")), code1()]', "run"),
	("qa1c write: the same file, called from a render",
	 '[tb(lambda: render("{{ f() }}", {"f": lambda: frappe.get_template(TPL + "write.html").render()})), code1()]', "run"),
	("qa1c write: the flag in each render",  # qa1c_flag() is a fixture function that returns the counter
	 '[render("{{ qa1c_flag() }}"), render("{{ frappe.render_template(\'{{ qa1c_flag() }}\') }}"), frappe.get_template("templates/emails/qa1c_mail.html").render(), frappe.get_email_from_template("qa1c_mail", {}), render("{{ inspect(qa1c_flag()) }}")]', "run"),

	# one connection, two levels
	("qa1c write document saved in a template renders a template",
	 'seen = []\ndef on_update(self):\n\tseen.append([self.code, frappe.flags.in_render_safe_exec, tb(lambda: render("{{ frappe.db.get_value(\'M5 Plain Doc\', doc.name, \'code\') }} {{ frappe.session.user }}", {"doc": self})), tb(lambda: render("{{ frappe.db.set_value(\'M5 Plain Doc\', doc.name, \'code\', \'x\') }}", {"doc": self}))])\n'
	 'with patch_.object(type(frappe.get_doc(*PLAIN1)), "on_update", on_update, create=True):\n\tr = tb(lambda: render("{{ frappe.get_doc({\'doctype\': \'M5 Plain Doc\', \'code\': \'qa1c-6\'}).insert().code }} {{ frappe.db.set_value(\'M5 Plain Doc\', \'q5b-p1\', \'code\', \'x\') }}"))\n'
	 '[r, seen, frappe.flags.in_render_safe_exec, code1(), frappe.db.sql("select code from `tabM5 Plain Doc` where code=\'qa1c-6\'")]', "run"),

	# reads that a render refuses too
	("qa1c read refused: passwords",  # safe_exec.py:872-901. No row is needed, and none is read
	 'tb(lambda: [render("{{ frappe.get_doc(\'M5 Plain Doc\', \'q5b-p1\').get_password(\'password\', raise_exception=False) }}"), render("{{ frappe.qb.from_(frappe.qb.Table(\'__Auth\')).select(\'name\').limit(0).run() }}"), render("{{ frappe.db.sql(\'select name from __Auth limit 0\') }}")])', "run"),
	("qa1c read refused: union",  # its text starts with "(", so it is not a select
	 'F = "frappe.qb.from_(\'M5 Order\').select(\'name\').limit(1)"\ntb(lambda: [render("{{ (" + F + " + " + F + ").run() }}"), render("{{ " + F + ".run() }}")])', "run"),
	("qa1c read: with, lock, get_all",
	 'q = frappe.qb.from_("M5 Order").select("name").where(frappe.qb.Field("name") == "O-10")\nw = frappe.qb.with_(q, "c").from_(frappe.qb.Table("c")).select("name")\ntb(lambda: [render("{{ q.run() }}", {"q": x}) for x in (q, w, q.for_update())] + [render("{{ frappe.get_all(\'M5 Order\', {\'name\': \'O-10\'}) }}")])', "run"),
	("qa1c read SQL text rules",  # safe_exec.py:872-901, called with throw=False so that nothing is ever sent
	 'from frappe.utils.safe_exec import check_safe_sql_query as c\n'
	 '[(q, c(q, throw=False)) for q in ("select 1", " SELECT 1", "\\n\\tselect 1", "(select 1)", "with a as (select 1) select * from a", "WITH a as (select 1) delete from a", "explain delete from x", "explain select 1", "show tables", "update x set a=1", "", "selectx", "/* c */ select 1", "-- c\\nselect 1", "select 1; drop table x", "select 1 into outfile \'f\'", "select 1 INTO   DUMPFILE \'f\'", "select 1 into @v", "select \'into outfile\'", "select * from __Auth", "select * from `__auth`", "select \'__AUTH\'", "call p()", "desc x", "set a=1")]', "run"),
	("qa1c read SQL text messages",
	 'from frappe.utils.safe_exec import check_safe_sql_query as c, read_sql\n[rerr(lambda: c("update x")), rerr(lambda: c("select __auth")), rerr(lambda: read_sql("update x")), rerr(lambda: read_sql("select 1 as a", as_dict=True)), rerr(lambda: read_sql("select %s", ("v",))), rerr(lambda: read_sql(5))]', "run"),
]
LIFECYCLE_QA |= {"qa1c write: get_template().render()", "qa1c write refused: the same file through render_template", "qa1c write: the same file, called from a render",
	"qa1c write document saved in a template renders a template", "qa1c write refused, then the connection still works", "qa1c read: with, lock, get_all"}


# CASES writes in a script (query_builder/utils.py:232-249)
SCRIPT_WRITES = [
	("qa1c script write refused: query builder",
	 '[script(c) for c in ("frappe.qb.from_(\'M5 Plain Doc\').delete().run()", "frappe.qb.update(\'M5 Plain Doc\').set(\'code\', \'x\').run()", "frappe.qb.into(\'M5 Plain Doc\').columns(\'name\').insert(\'x\').run()", "r = frappe.qb.from_(\'M5 Order\').select(\'name\').limit(1).run() and 1")] + [code1()]', "run"),
	("qa1c script write refused: in a function, a comprehension, a loop, a callback",
	 'Q = "q = frappe.qb.update(\'M5 Plain Doc\').set(\'code\', \'x\')\\n"\n[script(Q + c) for c in ("def f():\\n\\treturn frappe.qb.update(\'M5 Plain Doc\').set(\'code\', \'x\').run()\\nf()", "def f(q):\\n\\tdef g(q):\\n\\t\\treturn q.run()\\n\\treturn g(q)\\nf(q)", "[x.run() for x in [q]]", "for x in [q]:\\n\\tx.run()", "r = q.run\\nr()", "sorted([q], key=lambda x: x.run())")] + [code1()]', "run"),
	("qa1c script write refused: raw text",
	 '[script(c) for c in ("frappe.db.sql(\\"update `tabM5 Plain Doc` set code=\'x\'\\")", "frappe.db.sql(\'select * from __Auth limit 0\')", "r = frappe.db.sql(\'select 1\')")] + [code1()]', "run"),
	("qa1c script read: passwords and union",
	 'F = "frappe.qb.from_(\'M5 Order\').select(\'name\').limit(1)"\n[script("r = (" + F + " + " + F + ").run() and 1"), script("r = frappe.qb.from_(frappe.qb.Table(\'__Auth\')).select(\'name\').limit(0).run()")]', "run"),
	("qa1c script write: set_value",
	 '[script("frappe.db.set_value(\'M5 Plain Doc\', \'q5b-p1\', \'code\', \'by script\')"), code1()]', "run"),
	("qa1c script write: delete_doc",
	 '[script("frappe.delete_doc(\'M5 Plain Doc\', \'q5b-p1\')"), frappe.db.sql("select count(*) from `tabM5 Plain Doc` where name=\'q5b-p1\'")]', "run"),
	("qa1c script write: save with a child table",
	 '[script("d = frappe.get_doc(\'M5 Order\', \'O-10\')\\nd.title = \'qa1c-7\'\\nd.save()\\nd = 0"), frappe.db.sql("select title from `tabM5 Order` where name=\'O-10\'")]', "run"),
	("qa1c script write refused in a template it renders",
	 '[script("frappe.render_template(\'{{ frappe.db.set_value(\\\\\'M5 Plain Doc\\\\\', \\\\\'q5b-p1\\\\\', \\\\\'code\\\\\', \\\\\'x\\\\\') }}\')"), code1()]', "run"),
	("qa1c script write: walk",
	 'script("r = frappe.qb.update(\'M5 Plain Doc\').set(\'code\', \'x\').walk()[0]")', "run"),
	("qa1c script write: an expression",
	 '[ev("q.run()", None, {"q": frappe.qb.update("M5 Plain Doc").set("code", "by expression")}), code1()]', "run"),
	("qa1c script add_index",  # commits, alters the table, then writes a Property Setter. Aimed at the harness's own scratch table
	 'r = script("frappe.db.add_index(\'DbDiff Scratch\', [\'title\'], \'qa1c_idx\')")\nr.append(frappe.db.sql("select index_name from information_schema.statistics where table_schema=database() and table_name=\'tabDbDiff Scratch\' and index_name=\'qa1c_idx\'"))\nfrappe.db.rollback()\nfrappe.db.sql_ddl("alter table `tabDbDiff Scratch` drop index if exists `qa1c_idx`")\nr', "run"),
]
LIFECYCLE_QA |= {c[0] for c in SCRIPT_WRITES if " write" in c[0] and not c[0].endswith(": walk") or c[0].endswith("add_index")}


# CASES file_manager.save_file (LIFECYCLE: rows, comments and files)
FM = "from frappe.utils import file_manager as fm\nA = ('M5 Order', 'O-10')\n"
SAVE = [
	("qa1c file save: bank statement import",  # erpnext bank_statement_import.py:229
	 FM + 'on_disk(lambda: frow(fm.save_file("qa1c.csv", b"a,b\\n1,2\\n", *A, is_private=True, df="import_file")))', "run"),
	("qa1c file save: e-invoice",  # erpnext regional italy and proforma_invoice.py:137: text content, then .file_url
	 FM + 'on_disk(lambda: fm.save_file("qa1c-einv.xml", "<x>\\u00e9</x>", *A, is_private=1).file_url.split("/"))', "run"),
	("qa1c file save: by keywords",  # erpnext code_list_import.py:129
	 FM + 'on_disk(lambda: frow(fm.save_file(fname="qa1c.xml", content=b"<a/>", dt=A[0], dn=A[1], is_private=1)))', "run"),
	("qa1c file save: public, on a Single",  # erpnext test_rename_tool.py:69 attaches to a Single
	 FM + 'on_disk(lambda: frow(fm.save_file("qa1c.csv", b"old,new", "System Settings", "System Settings")))', "run"),
	("qa1c file save: leaves two files",  # file_manager.py:160-186
	 FM + 'r = on_disk(lambda: fm.save_file("qa1c two.txt", b"two", *A).file_url)\n[r, len(r[1]), len(r[3])]', "run"),
	("qa1c file save: rows and comment",
	 FM + 'on_disk(lambda: [fm.save_file("qa1c.txt", b"x", *A, is_private=1) and 1, frappe.db.sql("select file_name, is_private, attached_to_name, owner from tabFile where file_name like \'qa1c%\'"), frappe.db.sql("select comment_type, content from tabComment where reference_name=\'O-10\' and comment_type=\'Attachment\' order by creation desc limit 1")])', "run"),
	("qa1c file save: same content again",  # :191-197: the first row's name and URL are taken and nothing is written
	 FM + 'def go():\n\ta = fm.save_file("qa1c-a.txt", b"same", *A, is_private=1)\n\tn = len(disk())\n\tb = fm.save_file("qa1c-b.txt", b"same", *A, is_private=1)\n\tc = fm.save_file("qa1c-c.txt", b"same", *A)\n\treturn [frow(a), frow(b), frow(c), a.name == b.name, len(disk()) - n]\non_disk(go)', "run"),
	("qa1c file save: same name, other content",
	 FM + 'def go():\n\treturn [frow(fm.save_file("qa1c.txt", c, *A, is_private=p)) for p in (1, 0) for c in (b"one", b"two", b"three")]\non_disk(go)', "run"),
	("qa1c file save: name taken only on the public side",  # get_file_name (:398-410)
	 FM + 'on_disk(lambda: frow(fm.save_file("qa1c.txt", b"x", *A, is_private=1)), put={"public/qa1c.txt": b"other"})', "run"),
	("qa1c file save: decode",  # :150-156: the part after the first comma, padding added
	 FM + 'on_disk(lambda: [frow(fm.save_file("qa1c%d.csv" % i, c, *A, decode=True, is_private=1)) for i, c in enumerate(("data:text/csv;base64,YSxiCg==", "YSxjCg", b"YSxkCg==", "a,YWI=,x", "@@@"))])', "run"),
	("qa1c file save: decode, not base64", FM + 'on_disk(lambda: fm.save_file("qa1c.csv", "A", *A, decode=True, is_private=1))', "run"),
	("qa1c file save: names",  # the row keeps the name, the URL gets a cleaned one
	 FM + 'on_disk(lambda: [frow(fm.save_file(n, n.encode(), *A, is_private=1)) for n in ("qa1c #1 50%?.txt", "qa1c \\u00e9\\u4e2d.txt", "qa1cnoext", "qa1c.tar.gz", "qa1c.TXT", " qa1c .txt", ".qa1c")])', "run"),
	("qa1c file save: long name", FM + 'on_disk(lambda: frow(fm.save_file("q" * 134 + ".txt", b"x", *A, is_private=1)))', "run"),
	("qa1c file save: name longer than the column", FM + 'on_disk(lambda: frow(fm.save_file("q" * 200 + ".txt", b"x", *A, is_private=1)))', "run"),
	("qa1c file save: no name", FM + '[on_disk(lambda: frow(fm.save_file("", b"x", *A, is_private=1))), on_disk(lambda: fm.save_file(None, b"x", *A))]', "run"),
	("qa1c file save: empty and no content", FM + '[on_disk(lambda: frow(fm.save_file("qa1c.txt", b"", *A, is_private=1))), on_disk(lambda: fm.save_file("qa1c.txt", None, *A))]', "run"),
	("qa1c file save: not attached",  # a DocType without a name is dropped (file.py:103-105)
	 FM + 'on_disk(lambda: [frow(fm.save_file("qa1c1.txt", b"1", None, None, is_private=1)), frow(fm.save_file("qa1c2.txt", b"2", "M5 Order", None, is_private=1, df="x"))])', "run"),
	("qa1c file save: attached to nothing", FM + 'on_disk(lambda: frow(fm.save_file("qa1c.txt", b"1", "M5 Order", "nope", is_private=1)))', "run"),
	("qa1c file save: folder", FM + '[on_disk(lambda: frow(fm.save_file("qa1c.txt", b"1", *A, folder="Home", is_private=1))), on_disk(lambda: frow(fm.save_file("qa1c.txt", b"1", *A, folder="Home/nope", is_private=1)))]', "run"),
	("qa1c file save: too big",  # refused before anything is written; the limit comes from the site config here, in bytes
	 FM + 'with_conf({"max_file_size": 2}, lambda: [on_disk(lambda: fm.save_file("qa1c.txt", b"abc", *A, is_private=1)), fm.get_max_file_size()])', "run"),
	("qa1c file save: any user",  # :182
	 FM + '[on_disk(lambda: as_user(u, lambda: frow(fm.save_file("qa1c.txt", b"u", *A, is_private=1)))) for u in (CLERK, WEB, "Guest")]', "run"),
	("qa1c file save: jpeg loses its EXIF block",  # System Settings strips it; the encoder is the library's own, so only markers and sizes are compared
	 FM + 'import base64\nJPG = base64.b64decode(QA1C_JPG)\n'
	 'def go():\n\tf = fm.save_file("qa1c.jpg", JPG, *A, is_private=1)\n\tc = open(f.get_full_path(), "rb").read()\n\treturn [f.file_name.startswith("qa1c"), c[:2] == b"\\xff\\xd8", b"Exif" in c, b"Exif" in JPG, f.file_size == len(c)]\non_disk(go)[0]', "run"),
]
COLD_WARM |= {"qa1c file save: bank statement import"}
LIFECYCLE_QA |= {c[0] for c in SAVE}

REMOVE = [
	("qa1c file remove: e-invoice",  # erpnext regional/italy/utils.py:398, 466: both arguments given
	 FM + 'def go():\n\tf = fm.save_file("qa1c.xml", b"<a/>", *A, is_private=1)\n\tn = len(disk())\n\tc = fm.remove_file(f.name, attached_to_doctype=A[0], attached_to_name=A[1])\n'
	 '\treturn [c.doctype, c.comment_type, c.content, frappe.db.exists("File", f.name), len(disk()) - n]\non_disk(go)', "run"),
	("qa1c file remove: by id only", FM + 'def go():\n\tf = fm.save_file("qa1c.xml", b"<a/>", *A, is_private=1)\n\tc = fm.remove_file(f.name)\n\treturn [c.comment_type, c.content, frappe.db.exists("File", f.name)]\non_disk(go)', "run"),
	("qa1c file remove: two comments",  # remove_file writes one, File.on_trash another
	 FM + 'def go():\n\tf = fm.save_file("qa1c.xml", b"<a/>", *A, is_private=1)\n\tfm.remove_file(f.name)\n\treturn frappe.db.sql("select comment_type, content from tabComment where reference_name=\'O-10\' and comment_type like \'Attachment%\' and content like \'%qa1c%\' order by creation, name")\non_disk(go)', "run"),
	("qa1c file remove: not attached",  # :271-296: no document, so nothing happens and None comes back: the row stays
	 FM + 'def go():\n\tf = fm.save_file("qa1c.xml", b"<a/>", None, None, is_private=1)\n\treturn [fm.remove_file(f.name), bool(frappe.db.exists("File", f.name))]\non_disk(go)', "run"),
	("qa1c file remove: from_delete does nothing", FM + 'def go():\n\tf = fm.save_file("qa1c.xml", b"<a/>", *A, is_private=1)\n\treturn [fm.remove_file(f.name, *A, from_delete=True), bool(frappe.db.exists("File", f.name))]\non_disk(go)', "run"),
	("qa1c file remove: unknown id", FM + '[rerr(lambda: fm.remove_file("qa1c-none")), rerr(lambda: fm.remove_file(None)), rerr(lambda: fm.remove_file("qa1c-none", *A).content), rerr(lambda: fm.remove_file("qa1c-none", "M5 Order", "nope"))]', "run"),
	("qa1c file remove: permissions follow the document",  # the document's rights and File's own rules
	 FM + 'def go(u):\n\tf = fm.save_file("qa1c.xml", b"<a/>", *A, is_private=1)\n\tr = rerr(lambda: as_user(u, lambda: fm.remove_file(f.name).comment_type))\n\treturn [r, bool(frappe.db.exists("File", f.name))]\n[on_disk(lambda: go(u)) for u in (CLERK, OTHER, "Guest")]', "run"),
	("qa1c file remove: permanently", FM + 'def go():\n\tf = fm.save_file("qa1c.xml", b"<a/>", *A, is_private=1)\n\tn = f.name\n\tfm.remove_file(n, delete_permanently=True)\n\treturn frappe.db.sql("select count(*) from `tabDeleted Document` where deleted_name=%s", n)\non_disk(go)', "run"),
	("qa1c file remove: shared content",  # the file goes after commit, and only when no other row has the same hash
	 FM + 'def go():\n\ta = fm.save_file("qa1c.xml", b"<a/>", *A, is_private=1)\n\tb = fm.save_file("qa1c.xml", b"<a/>", *A, is_private=1)\n\tfm.remove_file(a.name)\n\treturn [b.exists_on_disk(), frow(b)]\non_disk(go)', "run"),
	("qa1c file committed: saved, removed, gone from disk",  # run last
	 FM + 'start = disk()\ntry:\n\tf = fm.save_file("qa1c-c.txt", b"commit", *A, is_private=1)\n\tfrappe.db.commit()\n\ta = sorted(disk() - start)\n\tfm.remove_file(f.name)\n\tb = sorted(disk() - start)\n\tfrappe.db.commit()\n\tr = [a, b, sorted(disk() - start)]\n'
	 'finally:\n\tfrappe.db.rollback()\n\tfor k, n in disk() - start:\n\t\tos.remove(os.path.join(frappe.utils.get_files_path(is_private=int(k == "private")), n))\n'
	 '\tfor t, w in (("Comment", "reference_name=\'O-10\' and content like \'%qa1c-c%\'"), ("File", "file_name like \'qa1c-c%\'"), ("Deleted Document", "deleted_doctype=\'File\' and data like \'%qa1c-c%\'")):\n\t\tfrappe.db.sql(f"delete from `tab{t}` where {w}")\n'
	 '\tfrappe.db.sql("update `tabM5 Order` set _comments=null where name=\'O-10\'")\n\tfrappe.db.commit()\nr', "run"),
]
LIFECYCLE_QA |= {c[0] for c in REMOVE}

GET = [
	("qa1c file get: by URL",  # erpnext bank_statement_import.py:173 reads [name, content]: text when it decodes as UTF-8, else bytes; a BOM stays
	 FM + 'on_disk(lambda: [rerr(lambda: fm.get_file(n)) for n in ("/private/files/qa1c.csv", "/files/qa1c.bin", "/files/qa1c s.txt", "/files/qa1c%20s.txt", "/files//qa1c.bin", "/files/./qa1c.bin", "qa1c.bin", "qa1c.csv")], put={"private/qa1c.csv": b"\\xef\\xbb\\xbfa,b", "public/qa1c.bin": b"\\xff\\x00", "public/qa1c s.txt": "\\u00e9".encode()})[0]', "run"),
	("qa1c file get: by row name and by file name",  # :352-361: File.name or File.file_name, first row wins; its URL is what is opened
	 FM + 'def go():\n\tsql_file("qa1c-row", "/private/files/qa1c.csv", 1, file_name="other.csv")\n\treturn [rerr(lambda: fm.get_file(n)) for n in ("qa1c-row", "other.csv")]\non_disk(go, put={"private/qa1c.csv": b"a,b"})[0]', "run"),
	("qa1c file get: rows that point nowhere", FM + 'sql_file("qa1c-r1", "https://x.example/a", 0)\nsql_file("qa1c-r2", "/private/files/qa1c-none", 1)\n[[r[0][1], [str(a).split("/")[-1] for a in r[0][3]]] for r in (rerr(lambda: fm.get_file(n)) for n in ("qa1c-r1", "qa1c-r2", "Home/Attachments"))]', "run"),
	("qa1c file get: any user",
	 FM + 'on_disk(lambda: [as_user(u, lambda: fm.get_file("/private/files/qa1c.csv")) for u in (CLERK, "Guest")], put={"private/qa1c.csv": b"a,b"})[0]', "run"),
	("qa1c file get: from disk again", FM + 'def go():\n\tf = fm.save_file("qa1c.csv", b"a,b", *A, is_private=1)\n\treturn [fm.get_file(f.file_url)[1], fm.get_file(f.name)[1], fm.get_file(f.file_name)[1], f.get_content()]\non_disk(go)[0]', "run"),
]
LIFECYCLE_QA |= {"qa1c file get: from disk again"}


# CASES get_pdf, no renderer needed, through the stand-in: what is asked of wkhtmltopdf, and what is done with its answer
IMP = "from frappe.utils.pdf import get_pdf\n"
PDF = [
	("qa1c pdf default options", IMP + 'wk(lambda: get_pdf("<p>qa1c \\u00e9</p>"))', "run"),
	("qa1c pdf statement of accounts",  # erpnext process_statement_of_accounts.py:197, 200: {"orientation": ...}, called in a loop with the same dict
	 IMP + 'o = {"orientation": "Landscape"}\nr = wk(lambda: [pdf_facts(get_pdf("<p>1</p>", o)), pdf_facts(get_pdf("<p>2</p>", o))])\n[r, sorted(o)]', "run"),
	("qa1c pdf options given by the caller", IMP + 'opts(wk(lambda: get_pdf("<p>1</p>", {"margin-left": "3mm", "margin-top": "1mm", "page-size": "A5", "encoding": "latin1", "quiet": "x", "title": "T t"})))', "run"),
	("qa1c pdf several pages", IMP + 'wk(lambda: get_pdf("<p>1</p>"), pages=3)[0]', "run"),
	("qa1c pdf header and footer",  # pdf.py:439-496: taken out of the body, rendered with a template, written to /tmp, removed again
	 IMP + 'wk(lambda: get_pdf(\'<html><head><style>.print-format {color: red}</style></head><body><div id="header-html"><b>H</b><i class="visible-pdf">v</i><i class="hidden-pdf">h</i></div><p>B</p><div id="footer-html">F</div></body></html>\'))', "run"),
	("qa1c pdf header only: margins", IMP + '[{k: v for k, v in opts(wk(lambda: get_pdf(h))).items() if "margin" in k} for h in (\'<div id="header-html">H</div>\', \'<div id="footer-html">F</div>\', \'<div id="header-html"></div><div id="header-html">2</div>\', "<p>x</p>")]', "run"),
	("qa1c pdf header in the user's language and direction", IMP + 'def go(lang):\n\tfrappe.local.lang = lang\n\tr = wk(lambda: get_pdf(\'<div id="header-html">H</div>\'))[1][0][3]\n\tfrappe.local.lang = "en"\n\treturn re.findall("<html[^>]*>", r["--header-html"])\n[go("de"), go("ar")]', "run"),
	("qa1c pdf visible and hidden", IMP + 'wk(lambda: get_pdf(\'<p class="visible-pdf a">1</p><p class="hidden-pdf">2</p><p class="a visible-pdf">3</p>\'))[1][0][2]', "run"),
	("qa1c pdf margins from the style sheet",  # :352-378: only rules whose selector list holds .print-format itself, only nine properties
	 IMP + '[{k: v for k, v in opts(wk(lambda: get_pdf("<style>" + c + "</style>"))).items() if k.startswith(("--margin", "--page", "--orient", "--header-sp", "--color"))} for c in (".print-format { margin-top: 5mm; margin-left: 0; page-size: Letter; orientation: Landscape; header-spacing: 3; color: red }", ".print-format p { margin-top: 5mm }", "p, .print-format { margin-bottom: 7mm }", ".print-format > p { margin-top: 1mm } .print-format { margin-top: 2mm } .print-format { margin-top: 3mm !important }", "@media print { .print-format { margin-top: 9mm } }", ".print-format { margin: 4mm }", "not css {{{")]', "run"),
	("qa1c pdf body as the renderer gets it",  # two passes: html5lib, then html.parser. Entities, void tags and attribute order come from these parsers
	 IMP + 'wk(lambda: get_pdf(\'<table><tr><td>a&nbsp;b &amp; c<br><img src=x alt="q">\\u20ac<p>un<b>closed\'))[1][0][2]', "run"),
	("qa1c pdf urls are made absolute",  # scrub_urls on the way in
	 IMP + 'wk(lambda: get_pdf(\'<img src="/files/a b.png"><a href="/app/x">l</a><a href="#f">m</a><img src="https://x.example/i.png"><div style="background: url(/assets/z.png)">\'))[1][0][2]', "run"),
	("qa1c pdf page size from Print Settings", IMP + 'r = []\nfor size, h, w in (("Letter", 0, 0), ("Custom", 100, 50), ("", 0, 0)):\n\tfor f, v in (("pdf_page_size", size), ("pdf_page_height", h), ("pdf_page_width", w)):\n\t\tfrappe.db.set_single_value("Print Settings", f, v)\n\tr.append({k: v for k, v in opts(wk(lambda: get_pdf("<p>1</p>"))).items() if k.startswith("--page")})\nr', "run"),
	("qa1c pdf password",  # the file is encrypted with it
	 IMP + 'r = wk(lambda: get_pdf("<p>1</p>", {"password": "qa1c-pw"}))\n[r[0], opts(r).get("--password")]', "run"),
	("qa1c pdf shrinking by version",  # :172: compared as versions, so 0.12.10 is newer than 0.12.3; no version counts as "0"
	 IMP + '[["--disable-smart-shrinking" in opts(wk(lambda: get_pdf("<p>1</p>", smart_shrinking=s), VERSION=v)) for s in (False, True)] for v in ("wkhtmltopdf 0.12.6 (with patched qt)", "wkhtmltopdf 0.12.3", "wkhtmltopdf 0.12.10", "nonsense")]', "run"),
	("qa1c pdf broken image",  # :186-199: a content error without a file is a message
	 IMP + '[wk(lambda: get_pdf(\'<div id="header-html">H</div>\'), NOPDF=1, EXIT=1, STDERR="Exit with code 1 due to network error: " + e)[::2] for e in ("ContentNotFoundError", "RemoteHostClosedError")]', "run"),
	("qa1c pdf other failures", IMP + '[wk(lambda: get_pdf(\'<div id="header-html">H</div>\'), **kw)[::2] for kw in ({"EXIT": 1, "STDERR": "boom"}, {"EXIT": 1, "NOPDF": 1}, {"STDERR": "a warning"}, {"EXIT": 3, "STDERR": "Error: Failed to load"})]', "run"),
	("qa1c pdf not a PDF back", IMP + 'r = wk(lambda: get_pdf("<p>1</p>"), NOPDF=1)\n[r[0][0][1] if isinstance(r[0][0], list) else r[0], r[2]]', "run"),
	("qa1c pdf no wkhtmltopdf", IMP + 'must(not __import__("shutil").which("wkhtmltopdf"), "none installed")\nr = wk(lambda: get_pdf("<p>1</p>"), path=False)\n[r[0][0][:3], str(r[0][0][3][0]).split("\\n")[0], r[1:]]', "run"),
	("qa1c pdf cookie jar",  # only in a request; the domain without the port
	 IMP + 'r = with_request(lambda: wk(lambda: get_pdf("<p>1</p>")))\n[r[1][0][3], opts(r).get("--cookie-jar"), r[2], "--cookie-jar" in opts(wk(lambda: get_pdf("<p>1</p>")))]', "run"),
	("qa1c pdf private image", IMP + 'def all_():\n\tsql_file("qa1c-img", "/private/files/qa1c.png", 1)\n\treturn [as_user(u, lambda: "data:image/png;base64," in wk(lambda: get_pdf(\'<img src="/private/files/qa1c.png">\'))[1][0][2]) for u in ("Administrator", CLERK, "Guest")]\non_disk(all_, put={"private/qa1c.png": b"\\x89PNG"})[0]', "run"),
	("qa1c pdf public or unknown image stays", IMP + 'on_disk(lambda: wk(lambda: get_pdf(\'<img src="/files/qa1c.png"><img src="/private/files/none.png"><img src="/private/files/qa1c.txt">\'))[1][0][2], put={"public/qa1c.png": b"x"})[0]', "run"),
]


# CASES download_pdf, no renderer needed, through the stand-in. Every one names wkhtmltopdf
DL = 'from frappe.utils.print_format import download_pdf\nWK = {"pdf_generator": "wkhtmltopdf"}\n'
PRINT = [
	("qa1c print download",  # hrms api/__init__.py:801: format "Standard", then response.filecontent and type
	 DL + 'access_log()\nr = wk(lambda: download_pdf("M5 Order", "O-10", format="Standard", **WK))\nh = r[1][0][2]\n[r[0], pdf_response(), access_log(), opts(r), [w in h for w in ("O-10", "print-format", "Title", "Amount")], dict(frappe.local.form_dict)]', "run"),
	("qa1c print the whole page",  # the standard format of a small document, as the renderer gets it. Big: read it only when the case above differs
	 DL + 'r = wk(lambda: download_pdf("M5 Plain Doc", "q5b-p1", **WK))\npdf_response()\naccess_log()\nre.sub(r"/assets/[^\\"\' )]+", "/assets/<bundle>", r[1][0][2])', "run"),
	("qa1c print request for quotation",  # erpnext request_for_quotation.py:684: doc, language, letterhead None; the generator comes from Print Settings
	 DL + 'frappe.db.set_single_value("Print Settings", "pdf_generator", "wkhtmltopdf")\nfrappe.clear_document_cache("Print Settings", "Print Settings")\nmust(frappe.db.get_single_value("Print Settings", "pdf_generator") == "wkhtmltopdf", "not chrome")\ndoc = frappe.get_doc(*ORDER1)\ndoc.title = "qa1c unsaved"\nr = wk(lambda: download_pdf("M5 Order", "O-10", None, doc=doc, language="de", letterhead=None))\n[r[0], pdf_response()[:2], "qa1c unsaved" in r[1][0][2], re.findall("<html[^>]*>", r[1][0][2]), frappe.local.lang, access_log()]', "run"),
	("qa1c print language is put back", DL + 'def go(l):\n\twk(lambda: download_pdf("M5 Order", "nope" if l == "x" else "O-10", language=l, **WK))\n\tpdf_response()\n\taccess_log()\n\treturn frappe.local.lang\n[go("de"), go(None), go("x")]', "run"),
	("qa1c print file name", DL + 'd = frappe.get_doc(*ORDER1)\ndef go(n):\n\td.name = n\n\twk(lambda: download_pdf("M5 Order", n, doc=d, **WK))\n\taccess_log()\n\treturn pdf_response()[:2]\n[go("A B/C 1"), go("O-10")]', "run"),
	("qa1c print a Print Format",  # a Jinja format from the database; its body renders with the flag set (pdf.py:74-80)
	 DL + 'def pf(name, html, **kw):\n\td = {"name": name, "doc_type": "M5 Order", "standard": "No", "print_format_type": "Jinja", "custom_format": 1, "html": html, "module": "QA M5", "disabled": 0} | kw\n\tfrappe.db.sql("insert into `tabPrint Format` ({}) values ({})".format(", ".join(d), ", ".join(["%s"] * len(d))), list(d.values()))\n'
	 'pf("qa1c pf", "<p>PF[{{ doc.name }}|{{ doc.items[0].item }}|{{ frappe.utils.fmt_money(5) }}|{{ qa1c_flag() }}|{{ doc.get_formatted(\'amount\') }}|{{ _(\'Yes\') }}]</p>")\npf("qa1c bad", "<p>\\n{{ 1/0 }}</p>")\npf("qa1c write", "{{ frappe.db.set_value(\'M5 Plain Doc\', \'q5b-p1\', \'code\', \'x\') }}")\n'
	 'r = []\nfor n in ("qa1c pf", "qa1c bad", "qa1c write"):\n\tx = wk(lambda: download_pdf("M5 Order", "O-10", n, **WK))\n\tr.append([x[0], re.findall(r"PF\\[(.*?)\\]", x[1][0][2]) if x[1] else None, x[2]])\n\tpdf_response()\n\taccess_log()\nr + [code1()]', "run"),
	("qa1c print unknown format and document", DL + 'r = [wk(lambda: download_pdf("M5 Order", "O-10", "qa1c none", **WK))[0], wk(lambda: download_pdf("M5 Order", "nope", **WK)), wk(lambda: download_pdf("M5 Nope", "x", **WK))[0][0][1]]\naccess_log()\npdf_response()\nr', "run"),
	("qa1c sec print permission",  # printview.py:612-626: refused before the renderer runs and before anything reaches the response
	 DL + 'def go(u, **form):\n\tfrappe.local.form_dict = frappe._dict(form)\n\tr = wk(lambda: as_user(u, lambda: download_pdf("M5 Order", "O-10", **WK)))\n\treturn [u, r[0], len(r[1]), pdf_response()[:2]]\nr = [go(u) for u in (CLERK, OTHER, WEB, "Guest")] + [go("Guest", key="qa1c-not-a-key")]\naccess_log()\nr', "run"),
	("qa1c print and the read right",  # printview.py:612-626
	 DL + 'must(as_user(CLERK, lambda: [bool(frappe.has_permission("M5 Tree", p, "t-c")) for p in ("read", "print")]) == [True, False], "read, not print")\nr = wk(lambda: as_user(CLERK, lambda: download_pdf("M5 Tree", "t-c", **WK)))\n[r[0], len(r[1]), pdf_response()[:2], access_log()]', "run"),
	("qa1c sec print permission, the document given",
	 DL + 'd = frappe.get_doc(*PLAIN1)\nr = wk(lambda: as_user("Guest", lambda: download_pdf("M5 Order", "O-10", doc=d, **WK)))\n[r[0], len(r[1])]', "run"),
	("qa1c print cancelled and draft",  # printview.py:597-609, from Print Settings
	 DL + 'def go(status):\n\td = frappe.get_doc(*ORDER1)\n\td.docstatus = status\n\tr = wk(lambda: download_pdf("M5 Order", "O-10", doc=d, **WK))\n\tpdf_response()\n\taccess_log()\n\treturn [r[0], len(r[1])]\n[go(s) for s in (0, 1, 2)]', "run"),
]


# CASES real renderer: need wkhtmltopdf 0.12.6 with patched Qt (section 0.6). NONE OF THESE HAS EVER RUN; without the program each stops with "NO RENDERER"
PDF_REAL = [
	("qa1c real pdf one page", IMP + 'real(lambda: get_pdf("<p>qa1c one</p>"))', "run"),
	("qa1c real pdf statement of accounts", IMP + 'real(lambda: get_pdf("<p>qa1c wide</p>", {"orientation": "Landscape"}))', "run"),
	("qa1c real pdf header and footer on every page", IMP + 'real(lambda: get_pdf(\'<div id="header-html"><p>HEADQA <span class="page"></span></p></div>\' + "".join(f\'<p style="page-break-after: always">body {i}</p>\' for i in range(3)) + \'<div id="footer-html"><p>FOOTQA</p></div>\'))', "run"),
	("qa1c real pdf page size and margins", IMP + '[real(lambda: get_pdf(\'<style>.print-format { page-size: \' + s + \' }</style><p>x</p>\')) for s in ("A5", "Letter")]', "run"),
	("qa1c real pdf password",  # the file opens with the password and with no other
	 IMP + 'real(lambda: None)\nd = get_pdf("<p>qa1c locked</p>", {"password": "qa1c-pw"})\n[read_pdf(d, "qa1c-pw"), b"qa1c locked" in d]', "run"),
	("qa1c real pdf broken image",  # the program's own exit code and words, not the stand-in's
	 IMP + '[real(lambda: get_pdf(h)) for h in (\'<p>a</p><img src="/files/qa1c-none.png">\', \'<p>b</p><img src="https://nothing.invalid/x.png">\')]', "run"),
	("qa1c real print download", DL + 'r = real(lambda: download_pdf("M5 Order", "O-10", format="Standard", **WK))\nd = frappe.local.response.get("filecontent")\npdf_response()\naccess_log()\n[r, d and read_pdf(d)]', "run"),
	("qa1c real sec pdf local files stay out",  # the target is a text file the case writes in its own folder
	 IMP + 'd = tempfile.mkdtemp()\np = os.path.join(d, "x.html")\nopen(p, "w").write("QA1CLOCAL")\ntry:\n\tr = [real(lambda: get_pdf(f\'<p>body</p><iframe src="{u}" width="500" height="200"></iframe><object data="{u}"></object>\', o)) for u in ("file://" + p, p) for o in (None, {"enable-local-file-access": ""})]\nfinally:\n\tos.remove(p)\n\tos.rmdir(d)\n[r, "QA1CLOCAL" in repr(r)]', "run"),
	("qa1c real sec pdf internal addresses are not asked",  # the listener proves it: no path is seen for 127.0.0.1 and localhost
	 IMP + 'def go(port):\n\treturn [real(lambda: get_pdf(f\'<p>body</p><iframe src="http://{h}:{port}/{i}" width="500" height="200"></iframe><img src="http://{h}:{port}/{i}.png">\')) for i, h in enumerate(("127.0.0.1", "localhost", "[::1]", frappe.local.site))]\nlistener(go)', "run"),
	("qa1c real sec pdf scripts do not run", IMP + 'real(lambda: get_pdf(\'<p id="a">before</p><script>document.getElementById("a").innerHTML = "QA1CSCRIPT"</script>\'))', "run"),
]


# CASES get_html_for_route: only erpnext's tests call it (test_order.py:162, 196, 205)
ROUTE = [
	("qa1c route fixture page", '[page("qa1c_page"), page("/qa1c_page"), page("qa1c_page/"), page("qa1c_page", user=CLERK, x="5"), page("qa1c_page", user="Guest")]', "run"),
	("qa1c route markdown page", 'page("qa1c_text")', "run"),
	("qa1c route errors inside the page", '[page("qa1c_page", x="throw"), page("qa1c_page", x="refuse")]', "run"),
	("qa1c route not found", '[page("qa1c-none"), page("qa1c-none")]', "run"),
	("qa1c route leaves its request",  # utils/__init__.py:1053-1065
	 'from frappe.utils import get_html_for_route\nbefore = hasattr(frappe.local, "request")\nfrappe.local.response_headers = __import__("werkzeug").datastructures.Headers()\nget_html_for_route("qa1c_page")\nr = [before, frappe.local.request.path, frappe.local.request.method]\ndel frappe.local.request\nr', "run"),
	("qa1c sec route file names", '[page(r)[0][1:4] for r in ("../qa1c_page", "qa1c_page.py", "qa1c_page.html", "www/qa1c_page", "%2e%2e/hooks", "../../etc/hostname", "assets/../../x")]', "run"),
]


# CASES security: the sandbox. The class and the text of each answer are compared
SEC_JINJA = [
	("qa1c sec template attributes",  # jinja2's own check plus UNSAFE_ATTRIBUTES (jinja.py:52-60)
	 'tb(lambda: [render(t, {"x": "a", "f": must, "g": (i for i in [])}, restrict_globals=g) for g in (True, False) for t in ("{{ x[\'__class__\'] }}", "{{ x | attr(\'__class__\') }}", "{{ f.__globals__ is defined }}", "{{ f[\'__globals__\'] }}", "{{ g.gi_frame }}", "{{ g[\'gi_frame\'] }}", "{{ g | attr(\'gi_code\') }}", "{{ frappe._dict }}", "{{ x.mro }}")])', "run"),
	("qa1c sec template attributes, no text check",  # safe_render=False drops the ".__" test: the sandbox still refuses
	 'tb(lambda: [render(t, {"x": "a"}, safe_render=False) for t in ("{{ x.__class__ }}", "{{ x.__class__.__mro__ }}", "{{ self.__init__ }}", "{{ cycler.__init__ }}")])', "run"),
	("qa1c sec template format strings",  # str.format goes through Jinja's own formatter, by attribute, by item and by the `format` filter
	 'tb(lambda: [render(t, {"x": "a"}) for t in ("{{ \'{0.real}\'.format(5) }}", "{{ \'{0._x}\'.format(x) }}", "{{ \'{0[_x]}\'.format({\'_x\': 1}) }}", "{{ \'{a._x}\'.format_map({\'a\': x}) }}", "{{ \'%s\' | format(x) }}", "{{ (\'{0._x}\' | attr(\'format\'))(x) }}")])', "run"),
	("qa1c sec template attributes through filters",  # map, selectattr, groupby and sort read attributes by name: the same check
	 'tb(lambda: [render(t, {"x": ["a"]}) for t in ("{{ x | map(attribute=\'__class__\') | list }}", "{{ x | selectattr(\'__class__\') | list }}", "{{ x | groupby(\'__class__\') }}", "{{ x | sort(attribute=\'__class__\') }}", "{{ x | sum(\'__class__\') }}", "{{ x | join(\',\', attribute=\'__class__\') }}")])', "run"),
	("qa1c sec template and its context",  # jinja.py:58-68
	 'c = {"l": [1], "d": {"a": 1}, "s": {1}}\nr = tb(lambda: [render(t, c) for t in ("{{ l.append(2) }}", "{{ d.update({\'b\': 1}) }}", "{{ d.pop(\'a\') }}", "{{ s.add(2) }}", "{{ l.sort() }}", "{% set l.x = 1 %}", "{% set ns = namespace(a=1) %}{% set ns.a = 2 %}{{ ns.a }}")])\n[r, c]', "run"),
	("qa1c sec template long range",
	 'tb(lambda: [render("{{ range(100001) | length }}"), render("{{ range is defined }}{{ lipsum is defined }}{{ cycler is defined }}{{ joiner is defined }}")])', "run"),
	("qa1c sec template import statements and builtins",
	 'tb(lambda: [render(t) for t in ("{% import \'os\' as os %}", "{{ import_module is defined }}", "{% for n in [open, eval, exec, getattr, type, vars, globals, compile, super, input] %}{{ n is defined }} {% endfor %}")])', "run"),
	("qa1c sec template file names",  # a path cannot leave the app: jinja2 refuses ".."; an absolute path is looked for inside each app. The file aimed at is a fixture template
	 'tb(lambda: [render(t, is_path=True) for t in ("qa_m5/templates/../templates/qa1c/hello.html", "../qa_m5/templates/qa1c/hello.html", "qa_m5/../../etc/hostname", "/etc/hostname", "..\\\\\\\\qa1c.html", "", "qa_m5")] + [render("{% include \'../../etc/hostname\' %}")])', "run"),
	("qa1c sec template hidden names in the restricted set",  # what `restrict_globals=True` must not hold
	 'render("{% for n in [\'new_doc\', \'delete_doc\', \'rename_doc\', \'copy_doc\', \'call\', \'enqueue\', \'sendmail\', \'get_print\', \'attach_print\', \'make_post_request\', \'make_put_request\', \'get_mapped_doc\', \'is_job_queued\'] %}{{ n in frappe }} {% endfor %}{% for n in [\'set_value\', \'commit\', \'rollback\', \'add_index\', \'after_commit\'] %}{{ n in frappe.db }} {% endfor %}{{ run_script is defined }} {{ FrappeClient is defined }}", restrict_globals=True)', "run"),
]

SEC_CODE = [
	("qa1c sec eval attributes",  # compile time for a name that starts with "_", run time for the rest
	 '[ev(t, None, {"x": "a", "f": must, "g": (i for i in [])}) for t in ("x.__class__", "x._y", "f.__globals__", "g.gi_frame", "g.gi_code", "g.gi_yieldfrom", "x[\'__class__\']", "{\'_a\': 1}[\'_a\']", "{\'a_\': 1}[\'a_\']", "__builtins__", "_getattr_", "x.y")]', "run"),
	("qa1c sec eval format strings",
	 '[ev(t, None, {"x": "a"}) for t in ("\'{0.upper}\'.format(x)", "\'{a}\'.format_map({\'a\': x})", "x.format", "f\'{x.upper()}\'", "f\'{x.__class__}\'", "\'%s\' % x")]', "run"),
	("qa1c sec eval modules, frames and code objects",  # the object is refused whatever the name; the text holds its repr, cut here to the type
	 'import sys\nC = {"m": os, "c": must.__code__, "fr": sys._getframe()}\nr = [ev(t, None, dict(C)) for t in ("m.sep", "c.co_name", "fr.f_back", "fr.f_lineno")]\n[[x[0][1], str(x[0][3][0]).split(" ")[0], str(x[0][3][0]).split(" ")[-3:]] for x in r]', "run"),
	("qa1c sec eval names",
	 '[ev(t) for t in ("open(\'x\')", "__import__(\'os\')", "eval(\'1\')", "getattr(1, \'real\')", "type(1)", "globals()", "print(1)", "frappe.db")]', "run"),
	("qa1c sec script attributes",
	 '[script(t, {"f": must, "s": "a"}) for t in ("r = s.__class__", "r = f.__globals__", "r = s._x", "r = (i for i in [1]).gi_frame", "g = (i for i in [1])\\nr = g.gi_frame", "r = f[\'__globals__\']", "r = {\'_a\': 1}[\'_a\']", "r = \'{0.upper}\'.format(s)", "r = \'{a}\'.format_map({\'a\': s})", "try:\\n\\t1/0\\nexcept Exception as e:\\n\\tr = e.__traceback__", "r = getattr(s, \'x\')")]', "run"),
	("qa1c sec script imports and builtins",
	 '[script(t) for t in ("import os", "from os import path", "__import__(\'os\')", "exec(\'1\')", "eval(\'1\')", "compile(\'1\', \'\', \'eval\')", "open(\'x\')", "type(1)", "vars()", "globals()", "super()", "breakpoint()")]', "run"),
	("qa1c sec script syntax that is not allowed",
	 '[script(t) for t in ("_x = 1", "x__roles__ = 1", "printed = 1", "global x", "class A:\\n\\tpass", "async def f():\\n\\tpass", "exec = 1", "match 1:\\n\\tcase 1:\\n\\t\\tpass", "x: int = 1", "assert 0", "with f() as a:\\n\\tpass", "def _f():\\n\\tpass", "yield 1")]', "run"),
	("qa1c sec script writes to classes, functions and modules",  # _write: the text holds repr and type of the object. Names are compared, addresses are not
	 'from frappe.utils.safe_exec import NamespaceDict\nre_at = re.compile(r" at 0x[0-9a-f]+")\nr = [script(t, {"m": os, "f": must}) for t in ("frappe.ValidationError.x = 1", "f.x = 1", "m.x = 1", "del f.x", "dict.x = 1", "f[\'x\'] = 1", "m[\'x\'] = 1", "f.x += 1")]\n'
	 '[[x[0][1], cut(re_at.sub("", str(x[0][3][0])))] if x[0][1] != "builtins.SyntaxError" or "module" not in str(x[0][3][0]) else [x[0][1], "module"] for x in r] + [hasattr(frappe.ValidationError, "x"), hasattr(must, "x"), hasattr(os, "x")]', "run"),
	("qa1c sec script writes to a Frappe function",  # `<function cint at ..> of type <class \'function\'>`: a function that Rust defines gives another repr. Class and first words are compared, not the repr
	 'r = script("frappe.utils.cint.x = 1")\n[r[0][1], str(r[0][3][0]).split("<")[0], hasattr(frappe.utils.cint, "x")]', "run"),
	("qa1c sec script print cannot reach a stream",  # the collector passes only text on; file= is an error, not a write
	 'script("print(\'a\', file=1)")', "run"),
	("qa1c sec script functions carry their checks",  # frappe.call takes only whitelisted functions, whoever is asking
	 '[script(t) for t in ("frappe.call(\'frappe.db.sql\', query=\'select 1\')", "frappe.call(\'frappe.utils.safe_exec.safe_exec\', script=\'1\')", "frappe.call(\'nope.nope\')", "frappe.call(\'os.getcwd\')")]', "run"),
]


# CASES security: requests a script may send (safe_exec.py:400-534). Nothing leaves the machine: refused addresses are refused before a socket opens, and the two cases that would open one replace it
SEC_URL = [
	("qa1c sec url addresses",
	 'from frappe.utils.safe_exec import validate_request_address as v\n[(a, rerr(lambda: v(a))[0]) for a in ("127.0.0.1", "10.1.2.3", "172.16.0.1", "192.168.1.1", "169.254.1.1", "0.0.0.0", "100.64.0.1", "224.0.0.1", "255.255.255.255", "::1", "fe80::1", "fc00::1", "::ffff:127.0.0.1", "64:ff9b::7f00:1", "8.8.8.8", "2606:4700::1111", "nope", "")]', "run"),
	("qa1c sec url shapes",
	 'from frappe.utils.safe_exec import validate_request_url as v\n[(u, rerr(lambda: v(u))[0]) for u in ("http://127.0.0.1/", "http://localhost:8000/x", "http://[::1]/", "http://2130706433/", "http://0x7f.1/", "http://user@127.0.0.1/", "HTTP://127.0.0.1", "https://10.0.0.1:99999/", "http://127.0.0.1:x/", "file:///etc/hostname", "ftp://x/", "gopher://x/", "//127.0.0.1/", "", "http://", "http:///x")]', "run"),
	("qa1c sec url every address of a name is checked",  # one public and one private record: refused
	 'from frappe.utils.safe_exec import validate_request_url as v\nrec = lambda *a: [(2, 1, 6, "", (x, 80)) for x in a]\nr = []\nfor ips in (["8.8.8.8"], ["8.8.8.8", "127.0.0.1"], []):\n\twith patch_("socket.getaddrinfo", lambda *a, **k: rec(*ips)):\n\t\tr.append(rerr(lambda: v("http://two.example/")))\nwith patch_("socket.getaddrinfo", side_effect=__import__("socket").gaierror(-2, "x")):\n\tr.append(rerr(lambda: v("http://two.example/")))\nr', "run"),
	("qa1c sec url all five verbs",  # each is refused before make_request: no Error Log row, no session
	 '[script("frappe.make_" + m + "_request(\'http://127.0.0.1:1/x\')") for m in ("get", "post", "put", "patch", "delete")] + [render("{{ frappe.make_get_request(\'http://127.0.0.1:1/x\') }}", restrict_globals=True)[0][0]]', "run"),
	("qa1c sec url a redirect is checked again",  # the adapter validates every hop
	 'import io, requests\nfrom requests.adapters import HTTPAdapter\nfrom frappe.utils.safe_exec import get_safe_request_session\nhops = []\n'
	 'def send(self, request, **kw):\n\thops.append(request.url)\n\tr = requests.Response()\n\tr.status_code, r.url, r.request, r.raw = 302, request.url, request, io.BytesIO(b"")\n\tr.headers["location"] = "http://127.0.0.1/inner"\n\treturn r\n'
	 'lookup = __import__("socket").getaddrinfo\nwith patch_("socket.getaddrinfo", lambda h, *a, **k: [(2, 1, 6, "", ("8.8.8.8", 80))] if h == "one.example" else lookup(h, *a, **k)), patch_.object(HTTPAdapter, "send", send):\n\tr = rerr(lambda: get_safe_request_session().get("http://one.example/"))\n[r, hops]', "run"),
	("qa1c sec url the socket is checked too",  # the name gave a public address, the connection ended at a private one
	 'from frappe.utils.safe_exec import get_safe_request_session\nclosed = []\nclass Sock:\n\tdef getpeername(self): return ("127.0.0.1", 80)\n\tdef close(self): closed.append(1)\n'
	 'with patch_("socket.getaddrinfo", lambda *a, **k: [(2, 1, 6, "", ("8.8.8.8", 80))]), patch_("urllib3.connection.HTTPConnection._new_conn", lambda self: Sock()):\n\tr = rerr(lambda: get_safe_request_session().get("http://one.example/"))\n[r[0][1], str(r[0][3][0])[:70], closed != []]', "run"),
	("qa1c sec url proxies are refused",
	 'from frappe.utils.safe_exec import get_safe_request_session\ns = get_safe_request_session()\nwith patch_("socket.getaddrinfo", lambda *a, **k: [(2, 1, 6, "", ("8.8.8.8", 80))]):\n\tr = rerr(lambda: s.get("http://one.example/", proxies={"http": "http://8.8.8.8:1"}))\n[r, s.trust_env]', "run"),
]


# CASES security: files. Targets are harmless: files the case makes itself, or /etc/hostname
SEC_FILE = [
	("qa1c sec file names on save",  # write_file (:237-239) resolves the target and wants a direct child; os.path.join lets an absolute name replace the folder, and the check sees that
	 FM + '[[r[0][0][1], [str(a).split("/")[-1] for a in r[0][0][3]], r[0][1], r[1:]] for r in (on_disk(lambda: fm.save_file(n, b"x", *A, is_private=p)) for p in (1, 0) for n in ("../qa1c.txt", "../../qa1c.txt", "a/../../qa1c.txt", "a/qa1c.txt", "/tmp/qa1c-abs.txt"))] + [os.path.exists("/tmp/qa1c-abs.txt")]', "run"),
	("qa1c sec file names of dots",  # get_file_name finds that the folder itself exists and adds the hash, so these become plain files
	 FM + '[on_disk(lambda: frow(fm.save_file(n, b"x", *A, is_private=1))) for n in ("..", ".", "...")]', "run"),
	("qa1c sec file backslash and NUL", FM + '[on_disk(lambda: fm.save_file("..\\\\qa1c.txt", b"x", *A, is_private=1).file_url.split("/")), on_disk(lambda: fm.save_file("qa1c\\x00.txt", b"x", *A, is_private=1))]', "run"),
	("qa1c sec file link in the files folder",  # a directory link out of the folder is followed by realpath, then refused
	 FM + 'base = frappe.utils.get_files_path(is_private=1)\nd = tempfile.mkdtemp()\nos.symlink(d, os.path.join(base, "qa1cdir"))\ntry:\n\tr = rerr(lambda: fm.save_file("qa1cdir/x.txt", b"x", *A, is_private=1))\n\tr = [r, os.listdir(d)]\nfinally:\n\tos.remove(os.path.join(base, "qa1cdir"))\n\tos.rmdir(d)\nr', "run"),
	("qa1c sec file names on read",
	 FM + 'T = frappe.utils.get_files_path()\n[[r[0][1], [str(a).split("/")[-1] for a in r[0][3]]] for r in (rerr(lambda: fm.get_file(n)) for n in ("../qa1c-x", "/files/../x", "/files/..", "/private/files/..", "/etc/hostname", "/files", "private/files/x", "file:///etc/hostname", "http://127.0.0.1/x", "", None))]', "run"),
	("qa1c sec file link out of the folder on read",
	 FM + 'base = frappe.utils.get_files_path()\nos.symlink("/etc/hostname", os.path.join(base, "qa1clink"))\ntry:\n\tr = rerr(lambda: fm.get_file("/files/qa1clink"))\nfinally:\n\tos.remove(os.path.join(base, "qa1clink"))\n[r[0][1], str(r[0][3][0]).split("/")[-1], r[1] != []]', "run"),
	("qa1c sec file row over another user's private file",  # file.py:285-313: naming a private file one may not read is refused before anything is written
	 'def go(u, url):\n\treturn rerr(lambda: as_user(u, lambda: frappe.get_doc({"doctype": "File", "file_url": url, "file_name": "x.csv", "is_private": 1}).insert() and 1))\n'
	 'def all_():\n\tsql_file("qa1c-priv", "/private/files/qa1c-p.csv", 1)\n\treturn [go(u, url) for u in (CLERK, "Guest") for url in ("/private/files/qa1c-p.csv", "/private/files/./qa1c-p.csv", "/private/files//qa1c-p.csv", "/private/files/x/../qa1c-p.csv", "/private/files/qa1c%2Dp.csv")]\non_disk(all_, put={"private/qa1c-p.csv": b"secret,1"})', "run"),
	("qa1c sec file who may read a private file",  # permission of the File: owner, or read on the document it is attached to
	 'def all_():\n\tsql_file("qa1c-p1", "/private/files/qa1c-p.csv", 1)\n\tsql_file("qa1c-p2", "/private/files/qa1c-p.csv", 1, owner=CLERK)\n\tsql_file("qa1c-p3", "/private/files/qa1c-p.csv", 1, attached_to_doctype="M5 Order", attached_to_name="O-10")\n'
	 '\treturn [[u, n, as_user(u, lambda: bool(frappe.has_permission("File", "read", doc=n))), as_user(u, lambda: frappe.get_doc("File", n).is_downloadable())] for u in (CLERK, OTHER, WEB, "Guest") for n in ("qa1c-p1", "qa1c-p2", "qa1c-p3")]\non_disk(all_, put={"private/qa1c-p.csv": b"secret,1"})[0]', "run"),
]


# CASES security: the PDF renderer, no renderer needed. The stand-in shows what the real program would be told; the HTML points at harmless files only
SEC_PDF = [
	("qa1c sec pdf local files are off, last word",  # :154-161: set after the caller's options. wkhtmltopdf obeys the last of the two, so the position matters
	 IMP + '[(lambda r: [opts(r).get("--disable-local-file-access", "missing"), r[1][0][4][0] is None or r[1][0][4][0] < r[1][0][4][1]])(wk(lambda: get_pdf(\'<img src="file:///etc/hostname"><iframe src="/etc/hostname"></iframe>\', o))) for o in (None, {"enable-local-file-access": ""}, {"disable-local-file-access": None}, {"allow": "/etc"})]', "run"),
	("qa1c sec pdf network and scripts",  # the proxy goes nowhere; only the site's own host passes round it; a caller cannot change either
	 IMP + '[{k: v for k, v in opts(wk(lambda: get_pdf("<p>1</p>", dict(o)))).items() if k in ("--proxy", "--bypass-proxy-for", "--disable-javascript", "--enable-javascript", "--run-script")} for o in ({}, {"proxy": "http://127.0.0.1:1", "bypass-proxy-for": "127.0.0.1", "disable-javascript": None})]', "run"),
	("qa1c sec pdf extra domains",  # conf.domains, as text or as {"domain": ...}, any shape, only the host is kept
	 IMP + 'with_conf({"domains": ["a.example", {"domain": "https://b.example:443/x"}, "c.example:80", "A.example"]}, lambda: opts(wk(lambda: get_pdf("<p>1</p>")))["--bypass-proxy-for"])', "run"),
	("qa1c sec pdf meta tags are ignored",  # pdfkit reads options from <meta name="pdfkit-..">; stock turns that off
	 IMP + 'r = opts(wk(lambda: get_pdf(\'<html><head><meta name="pdfkit-enable-local-file-access" content=""><meta name="pdfkit-page-size" content="A0"></head><body>x</body></html>\')))\n["--enable-local-file-access" in r, r["--page-size"]]', "run"),
	("qa1c sec pdf style sheet cannot add options", IMP + 'sorted(k for k in opts(wk(lambda: get_pdf("<style>.print-format { enable-local-file-access: 1; proxy: none; allow: /etc; run-script: x; margin-top: 1mm }</style>"))))', "run"),
	("qa1c sec pdf css imports are not fetched",  # :374: a fetcher that answers nothing, so no request leaves the server while parsing
	 IMP + 'hits = []\nwith patch_("urllib.request.urlopen", lambda *a, **k: hits.append(1)), patch_("socket.create_connection", lambda *a, **k: hits.append(2)):\n\tr = wk(lambda: get_pdf("<style>@import url(http://127.0.0.1:1/x.css); .print-format { margin-top: 6mm }</style>"))\n[hits, opts(r).get("--margin-top")]', "run"),
	("qa1c sec pdf values are not options",  # margins come from the document's CSS; they arrive as one argument each
	 IMP + 'opts(wk(lambda: get_pdf("<style>.print-format { page-size: --enable-local-file-access; margin-top: \'1mm --allow /etc\' }</style>")))', "run"),
]
