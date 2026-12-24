//! `frappe.database.query.Engine` (frappe:frappe/database/query.py:252-2118), rebuilt in Rust
//! over Frappe's PyPika fork (decision 0006): the Engine decides which tables, fields, joins and
//! criteria a query has; PyPika renders them. Every query it returns is a real PyPika
//! `QueryBuilder`, since callers chain onto it.
//!
//! The regular expressions are stock's, run by Python's `re` (so backreferences and lookaheads
//! keep their meaning without a new dependency). No lock is held across a Python call (ARC-04):
//! one `get_query` works on a local [`Run`] and stores it in the `Engine` object at the end.

use crate::imports::Modules;
use crate::qb::RunQuery;
use crate::site::{Ctx, Loaded};
use crate::utils::{frappe, kw, s, unpack2};
use frappe_core::query::{default_df_type, get_doctype_name, isalnum, isdigit};
use pyo3::basic::CompareOp;
use pyo3::exceptions::{PyAttributeError, PyTypeError, PyValueError};
use pyo3::prelude::*;
use pyo3::types::{PyDict, PyFloat, PyInt, PyList, PyModule, PySet, PyString, PyTuple};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

type R<'py> = PyResult<Bound<'py, PyAny>>;

/// `MAX_LIMIT` (query.py:194).
const MAX_LIMIT: u64 = 18446744073709551615;

/// `CORE_DOCTYPES` (query.py:43-55): `DOCTYPES_FOR_DOCTYPE` and the tables meta cannot be read
/// for through the engine.
pub(crate) const CORE_DOCTYPES: &[&str] = &[
    "DocType",
    "DocField",
    "DocPerm",
    "DocType Action",
    "DocType Link",
    "DocType State",
    "Custom Field",
    "Property Setter",
    "Module Def",
    "__Auth",
    "__global_search",
    "Singles",
    "Sessions",
    "Series",
];
/// `DOCTYPES_FOR_DOCTYPE` (frappe:frappe/model/document.py:94).
const DOCTYPES_FOR_DOCTYPE: &[&str] = &[
    "DocType",
    "DocField",
    "DocPerm",
    "DocType Action",
    "DocType Link",
    "DocType State",
];
/// frappe:frappe/model/__init__.py:86-103.
const DEFAULT_FIELDS: &[&str] = &[
    "doctype",
    "name",
    "owner",
    "creation",
    "modified",
    "modified_by",
    "docstatus",
    "idx",
];
const CHILD_TABLE_FIELDS: &[&str] = &["parent", "parentfield", "parenttype"];
const OPTIONAL_FIELDS: &[&str] = &["_user_tags", "_assign", "_liked_by", "_seen"];
const TABLE_FIELDTYPES: &[&str] = &["Table", "Table MultiSelect"];
/// frappe:frappe/model/__init__.py:82.
const NUMERIC_FIELDTYPES: &[&str] = &["Currency", "Int", "Long Int", "Float", "Percent", "Check"];

// query.py:177-191.
const COMMA_PATTERN: &str = r",\s*(?![^()]*\))";
const SIMPLE_FIELD_PATTERN: &str = r"^\w+$";
const FUNCTION_CALL_PATTERN: &str = r"^\s*[a-zA-Z_][a-zA-Z0-9_]*\s*\(";
const ALLOWED_FIELD_PATTERN: &str =
    r"^(?:(`[\w\s-]+`|\w+)\.)?(`\w+`|\w+)(?:\s+as\s+(?:`[\w\s-]+`|'[\w\s:-]+'|\w+))?$";
const FIELD_PARSE_REGEX: &str = r"^(?:(`?)(tab[\w\s-]+)\1\.)?(`?)(\w+)\3$";
const BACKTICK_FIELD_PARSE_REGEX: &str = r"^`tab([\w\s-]+)`\.(`?)(\w+)\2$";
const CHILD_TABLE_FIELD_PATTERN: &str = r#"^[`"]?tab([\w\s]+)[`"]?\.([`"]?)(\w+)\2$"#;
const AS_SPLIT: &str = r"\s+as\s+";

/// `FUNCTION_MAPPING` (query.py:196-214): key, module, class.
const FUNCTION_MAPPING: &[(&str, &str, &str)] = &[
    ("COUNT", "frappe.query_builder.functions", "Count"),
    ("SUM", "frappe.query_builder.functions", "Sum"),
    ("AVG", "frappe.query_builder.functions", "Avg"),
    ("MAX", "frappe.query_builder.functions", "Max"),
    ("MIN", "frappe.query_builder.functions", "Min"),
    ("ABS", "frappe.query_builder.functions", "Abs"),
    ("EXTRACT", "frappe.query_builder.functions", "Extract"),
    ("LOCATE", "frappe.query_builder.functions", "Locate"),
    ("TIMESTAMP", "frappe.query_builder.functions", "Timestamp"),
    ("IFNULL", "frappe.query_builder.functions", "IfNull"),
    ("CONCAT", "frappe.query_builder.functions", "Concat"),
    ("NOW", "frappe.query_builder.functions", "Now"),
    ("NULLIF", "frappe.query_builder.functions", "NullIf"),
    ("MONTHNAME", "frappe.query_builder.custom", "MonthName"),
    ("QUARTER", "frappe.query_builder.custom", "Quarter"),
    ("MONTH", "frappe.query_builder.custom", "Month"),
    ("YEAR", "frappe.query_builder.custom", "Year"),
];
/// `OPERATOR_MAPPING` (query.py:218-223) over `pypika.enums.Arithmetic`.
const OPERATOR_MAPPING: &[(&str, &str)] = &[
    ("ADD", "add"),
    ("SUB", "sub"),
    ("MUL", "mul"),
    ("DIV", "div"),
];

fn is_core(doctype: &str) -> bool {
    CORE_DOCTYPES.contains(&doctype)
}

// ---- Python plumbing ---------------------------------------------------------------------------

fn re_match<'py>(py: Python<'py>, pattern: &str, text: &str, flags: &str) -> R<'py> {
    let re = py.module("re")?;
    let flags = if flags.is_empty() {
        0i64.into_pyobject(py)?.into_any()
    } else {
        re.getattr(flags)?
    };
    re.call_method1("match", (pattern, text, flags))
}

fn group(m: &Bound<'_, PyAny>, n: usize) -> PyResult<Option<String>> {
    m.call_method1("group", (n,))?.extract()
}

fn re_split(py: Python<'_>, pattern: &str, text: &str, ignore_case: bool) -> PyResult<Vec<String>> {
    let re = py.module("re")?;
    let flags = if ignore_case {
        re.getattr("IGNORECASE")?
    } else {
        0i64.into_pyobject(py)?.into_any()
    };
    re.call_method(
        "split",
        (pattern, text),
        Some(&kw(py, &[("flags", flags)])?),
    )?
    .extract()
}

/// `frappe._(template).format(*args)`.
fn fmt<'py>(py: Python<'py>, template: &str, args: &[Bound<'py, PyAny>]) -> PyResult<String> {
    let t = frappe(py)?.getattr("_")?.call1((template,))?;
    t.call_method1("format", PyTuple::new(py, args)?)?.extract()
}

/// `frappe.throw(msg, exc, title=title)` with `exc` a class object; always an error.
fn throw_with<'py>(
    py: Python<'py>,
    msg: &str,
    exc: Option<Bound<'py, PyAny>>,
    title: Option<&str>,
) -> PyErr {
    let call = || -> PyResult<()> {
        let f = frappe(py)?;
        let kwargs = PyDict::new(py);
        if let Some(exc) = exc {
            kwargs.set_item("exc", exc)?;
        }
        if let Some(title) = title {
            kwargs.set_item("title", f.getattr("_")?.call1((title,))?)?;
        }
        f.getattr("throw")?.call((msg,), Some(&kwargs))?;
        Ok(())
    };
    match call() {
        Ok(()) => pyo3::exceptions::PyRuntimeError::new_err("frappe.throw returned"),
        Err(e) => e,
    }
}

fn frappe_exc<'py>(py: Python<'py>, name: &str) -> R<'py> {
    frappe(py)?.getattr(name)
}

fn validation(py: Python<'_>, msg: &str) -> PyErr {
    match frappe_exc(py, "ValidationError") {
        Ok(e) => throw_with(py, msg, Some(e), None),
        Err(e) => e,
    }
}

fn validation_titled(py: Python<'_>, msg: &str, title: &str) -> PyErr {
    match frappe_exc(py, "ValidationError") {
        Ok(e) => throw_with(py, msg, Some(e), Some(title)),
        Err(e) => e,
    }
}

fn builtin_exc<'py>(py: Python<'py>, name: &str) -> R<'py> {
    py.module("builtins")?.getattr(name)
}

/// `frappe.bold(text)`.
fn bold(text: &str) -> String {
    frappe_core::value::bold(text)
}

/// `convert_to_value` (frappe:frappe/database/utils.py:82-89).
pub(crate) fn convert_to_value<'py>(py: Python<'py>, o: &Bound<'py, PyAny>) -> R<'py> {
    let _level = crate::recursion::enter(py)?;
    let builtins = py.module("builtins")?;
    if o.is_instance(&builtins.getattr("bool")?)? {
        return Ok((if o.extract::<bool>()? { 1i64 } else { 0 })
            .into_pyobject(py)?
            .into_any());
    }
    if o.is_instance_of::<PyDict>() {
        return frappe(py)?.getattr("as_json")?.call1((o,));
    }
    let abc = py.module("collections.abc")?;
    if o.is_instance(&abc.getattr("KeysView")?)? || o.is_instance(&abc.getattr("ValuesView")?)? {
        let items = o
            .try_iter()?
            .map(|v| convert_to_value(py, &v?))
            .collect::<PyResult<Vec<_>>>()?;
        return Ok(PyTuple::new(py, items)?.into_any());
    }
    Ok(o.clone())
}

/// `isinstance(o, FilterValue)`: `str | int | bool` (frappe:frappe/database/utils.py:16).
fn is_filter_value(o: &Bound<'_, PyAny>) -> bool {
    o.is_instance_of::<PyString>() || o.is_instance_of::<PyInt>()
}

fn is_list_or_tuple(o: &Bound<'_, PyAny>) -> bool {
    o.is_instance_of::<PyList>() || o.is_instance_of::<PyTuple>()
}

fn items<'py>(o: &Bound<'py, PyAny>) -> PyResult<Vec<Bound<'py, PyAny>>> {
    o.try_iter()?.collect()
}

/// The PyPika and Frappe classes and objects one query uses.
struct Kit<'py> {
    py: Python<'py>,
    frappe: Bound<'py, PyModule>,
    qb: Bound<'py, PyAny>,
    term: Bound<'py, PyAny>,
    criterion: Bound<'py, PyAny>,
    field: Bound<'py, PyAny>,
    star: Bound<'py, PyAny>,
    table: Bound<'py, PyAny>,
    value_wrapper: Bound<'py, PyAny>,
    ifnull: Bound<'py, PyAny>,
    coalesce: Bound<'py, PyAny>,
    op_map: Bound<'py, PyAny>,
    nested_set: Bound<'py, PyAny>,
    order: Bound<'py, PyAny>,
    ne: Bound<'py, PyAny>,
}

impl<'py> Kit<'py> {
    fn new(py: Python<'py>) -> PyResult<Self> {
        let terms = py.module("pypika.terms")?;
        let functions = py.module("frappe.query_builder.functions")?;
        let ops = py.module("frappe.database.operator_map")?;
        let frappe = frappe(py)?;
        Ok(Kit {
            py,
            qb: frappe.getattr("local")?.getattr("qb")?,
            frappe,
            term: terms.getattr("Term")?,
            criterion: terms.getattr("Criterion")?,
            field: terms.getattr("Field")?,
            star: terms.getattr("Star")?,
            table: py.module("pypika.queries")?.getattr("Table")?,
            value_wrapper: terms.getattr("ValueWrapper")?,
            ifnull: functions.getattr("IfNull")?,
            coalesce: functions.getattr("Coalesce")?,
            op_map: ops.getattr("OPERATOR_MAP")?,
            nested_set: ops.getattr("NESTED_SET_OPERATORS")?,
            order: py.module("pypika.enums")?.getattr("Order")?,
            ne: py.module("operator")?.getattr("ne")?,
        })
    }

    fn doctype(&self, name: &str) -> R<'py> {
        self.qb.call_method1("DocType", (name,))
    }

    fn is_term(&self, o: &Bound<'py, PyAny>) -> PyResult<bool> {
        o.is_instance(&self.term)
    }

    fn is_field(&self, o: &Bound<'py, PyAny>) -> PyResult<bool> {
        o.is_instance(&self.field)
    }

    fn order(&self, asc: bool) -> R<'py> {
        self.order.getattr(if asc { "asc" } else { "desc" })
    }
}

// ---- dynamic fields (query.py:2119-2318) -------------------------------------------------------

/// `ChildTableField` or `LinkTableField`.
#[derive(Clone)]
enum Dyn<'py> {
    Child {
        doctype: String,
        fieldname: String,
        parent_doctype: String,
        parent_fieldname: Option<String>,
        alias: Option<String>,
        table: Bound<'py, PyAny>,
        field: Bound<'py, PyAny>,
    },
    /// Its table and field are aliased per join (`get_link_table_alias`), so they are made in
    /// `apply_join`.
    Link {
        doctype: String,
        fieldname: String,
        parent_doctype: String,
        link_fieldname: String,
        alias: Option<String>,
    },
}

impl<'py> Dyn<'py> {
    fn child(
        kit: &Kit<'py>,
        doctype: &str,
        fieldname: &str,
        parent_doctype: &str,
        parent_fieldname: Option<String>,
        alias: Option<String>,
    ) -> PyResult<Self> {
        let table = kit.doctype(doctype)?;
        let field = table.get_item(fieldname)?;
        Ok(Dyn::Child {
            doctype: doctype.into(),
            fieldname: fieldname.into(),
            parent_doctype: parent_doctype.into(),
            parent_fieldname,
            alias,
            table,
            field,
        })
    }

    fn link(
        kit: &Kit<'py>,
        doctype: &str,
        fieldname: &str,
        parent_doctype: &str,
        link_fieldname: &str,
        alias: Option<String>,
    ) -> PyResult<Self> {
        // LinkTableField.__init__ (query.py:2254-2268) builds its table, which validates the name.
        kit.doctype(doctype)?;
        Ok(Dyn::Link {
            doctype: doctype.into(),
            fieldname: fieldname.into(),
            parent_doctype: parent_doctype.into(),
            link_fieldname: link_fieldname.into(),
            alias,
        })
    }

    fn alias(&self) -> Option<&String> {
        match self {
            Dyn::Child { alias, .. } | Dyn::Link { alias, .. } => alias.as_ref(),
        }
    }
}

/// One parsed `fields` item.
enum Item<'py> {
    Term(Bound<'py, PyAny>),
    Dyn(Dyn<'py>),
    ChildQuery(Bound<'py, ChildQuery>),
}

// ---- the engine --------------------------------------------------------------------------------

/// `get_query`'s arguments (query.py:253-279).
pub(crate) struct Args<'py> {
    pub table: Bound<'py, PyAny>,
    pub fields: Option<Bound<'py, PyAny>>,
    pub filters: Option<Bound<'py, PyAny>>,
    pub order_by: Option<Bound<'py, PyAny>>,
    pub group_by: Option<Bound<'py, PyAny>>,
    pub limit: Option<Bound<'py, PyAny>>,
    pub offset: Option<Bound<'py, PyAny>>,
    pub distinct: bool,
    pub for_update: bool,
    pub update: bool,
    pub into: bool,
    pub delete: bool,
    pub skip_locked: bool,
    pub wait: bool,
    pub ignore_permissions: bool,
    pub ignore_user_permissions: bool,
    pub user: Option<String>,
    pub parent_doctype: Option<String>,
    pub reference_doctype: Option<String>,
    pub or_filters: Option<Bound<'py, PyAny>>,
    pub db_query_compat: bool,
}

impl<'py> Args<'py> {
    pub(crate) fn new(table: Bound<'py, PyAny>) -> Self {
        Args {
            table,
            fields: None,
            filters: None,
            order_by: None,
            group_by: None,
            limit: None,
            offset: None,
            distinct: false,
            for_update: false,
            update: false,
            into: false,
            delete: false,
            skip_locked: false,
            wait: true,
            ignore_permissions: true,
            ignore_user_permissions: false,
            user: None,
            parent_doctype: None,
            reference_doctype: None,
            or_filters: None,
            db_query_compat: false,
        }
    }
}

/// The state of one `get_query` (the attributes stock sets on `self`).
struct Run<'py> {
    kit: Kit<'py>,
    ctx: Ctx<'py>,
    doctype: String,
    table: Bound<'py, PyAny>,
    parent_doctype: Option<String>,
    user: String,
    apply_permissions: bool,
    db_query_compat: bool,
    function_aliases: HashSet<String>,
    field_aliases: HashSet<String>,
    link_table_aliases: HashMap<(String, String), String>,
    link_table_counts: HashMap<String, usize>,
    query: Bound<'py, PyAny>,
    fields: Vec<Item<'py>>,
    ignore_user_permissions: bool,
    reference_doctype: Option<String>,
    /// `permission_doctype` and `permission_table`, set only with permissions applied
    /// (query.py:318-323).
    permission: Option<(String, Bound<'py, PyAny>)>,
    /// `permitted_fields_cache` (query.py:299): Python sets, as stock iterates them.
    permitted_fields_cache: HashMap<(String, Option<String>, String), Bound<'py, PyAny>>,
}

/// What an `Engine` object keeps after `get_query`.
struct Saved {
    doctype: String,
    table: Py<PyAny>,
    db_query_compat: bool,
    user: String,
    parent_doctype: Option<String>,
    apply_permissions: bool,
    ignore_user_permissions: bool,
    reference_doctype: Option<String>,
    permission: Option<(String, Py<PyAny>)>,
    permitted_fields_cache: HashMap<(String, Option<String>, String), Py<PyAny>>,
}

/// `get_query` (query.py:253-399).
pub(crate) fn get_query<'py>(py: Python<'py>, a: Args<'py>) -> R<'py> {
    Ok(build(py, a)?.query)
}

fn build<'py>(py: Python<'py>, a: Args<'py>) -> PyResult<Run<'py>> {
    let kit = Kit::new(py)?;
    let ctx = Ctx::new(py)?;
    let db_type: Option<String> = kit
        .frappe
        .getattr("local")?
        .getattr("db")?
        .getattr("db_type")?
        .extract()?;
    if db_type.as_deref() != Some("mariadb") {
        return Err(crate::db::not_built(
            "the query engine on a database other than MariaDB",
        ));
    }
    let user = match a.user.clone().filter(|u| !u.is_empty()) {
        Some(u) => u,
        None => ctx.user()?,
    };
    let (doctype, table) = if a.table.is_instance(&kit.table)? {
        let sql: String = a.table.call_method0("get_sql")?.extract()?;
        (get_doctype_name(&sql), a.table.clone())
    } else {
        let name: String = a.table.extract()?;
        let t = kit.doctype(&name)?;
        (name, t)
    };
    let parent_doctype = match &a.parent_doctype {
        Some(p) if !p.is_empty() && is_table(py, &doctype)? => Some(p.clone()),
        _ => None,
    };
    // ignore_user_permissions and reference_doctype only matter with permissions applied.
    let mut ignore_user_permissions = a.ignore_user_permissions;
    let flag = kit
        .frappe
        .getattr("flags")?
        .call_method1("get", ("ignore_user_permissions_for_doctype",))?;
    if flag.extract::<Option<String>>().ok().flatten().as_deref() == Some(doctype.as_str()) {
        ignore_user_permissions = true;
    }
    let apply_permissions = !a.ignore_permissions;
    let qb = kit.qb.clone();
    let immutable = kw(
        py,
        &[("immutable", false.into_pyobject(py)?.to_owned().into_any())],
    )?;
    let mut run = Run {
        query: py.None().into_bound(py),
        kit,
        ctx,
        doctype,
        table,
        parent_doctype,
        user,
        apply_permissions,
        db_query_compat: a.db_query_compat,
        function_aliases: HashSet::new(),
        field_aliases: HashSet::new(),
        link_table_aliases: HashMap::new(),
        link_table_counts: HashMap::new(),
        fields: Vec::new(),
        ignore_user_permissions,
        reference_doctype: a.reference_doctype.clone(),
        permission: None,
        permitted_fields_cache: HashMap::new(),
    };
    if apply_permissions {
        // query.py:317-323.
        run.check_select_permission()?;
        let permission_doctype = run
            .parent_doctype
            .clone()
            .unwrap_or_else(|| run.doctype.clone());
        let permission_table = if permission_doctype != run.doctype {
            run.kit.doctype(&permission_doctype)?
        } else {
            run.table.clone()
        };
        run.permission = Some((permission_doctype, permission_table));
    }
    if a.update {
        run.query = qb.call_method("update", (&run.table,), Some(&immutable))?;
    } else if a.into {
        run.query = qb.call_method("into", (&run.table,), Some(&immutable))?;
    } else if a.delete {
        run.query = qb
            .call_method("from_", (&run.table,), Some(&immutable))?
            .call_method0("delete")?;
    } else {
        run.query = qb.call_method("from_", (&run.table,), Some(&immutable))?;
        run.apply_fields(a.fields.as_ref())?;
    }
    run.apply_filters(a.filters.as_ref(), None)?;
    run.apply_or_filters(a.or_filters.as_ref())?;

    let limit_set = truthy(&a.limit)?;
    if limit_set {
        let limit = a.limit.as_ref().expect("set");
        check_non_negative_int(py, limit, "Limit must be a non-negative integer")?;
        run.query = run.query.call_method1("limit", (limit,))?;
    }
    if truthy(&a.offset)? {
        let offset = a.offset.as_ref().expect("set");
        check_non_negative_int(py, offset, "Offset must be a non-negative integer")?;
        if !limit_set {
            run.query = run.query.call_method1("limit", (MAX_LIMIT,))?;
        }
        run.query = run.query.call_method1("offset", (offset,))?;
    }
    if a.distinct {
        run.query = run.query.call_method0("distinct")?;
    }
    if a.for_update {
        let k = kw(
            py,
            &[
                (
                    "skip_locked",
                    a.skip_locked.into_pyobject(py)?.to_owned().into_any(),
                ),
                ("nowait", (!a.wait).into_pyobject(py)?.to_owned().into_any()),
            ],
        )?;
        run.query = run.query.call_method("for_update", (), Some(&k))?;
    }
    let group_by_set = truthy(&a.group_by)?;
    if group_by_set {
        run.apply_group_by(a.group_by.as_ref().expect("set"))?;
    }
    if truthy(&a.order_by)? {
        run.apply_order_by(a.order_by.as_ref())?;
    }
    run.add_permission_conditions()?;
    if run.apply_permissions {
        // query.py:382-386: what execute_query masks with.
        let doctype = run.doctype.clone();
        run.query.setattr("_doctype", &doctype)?;
        run.query
            .setattr("_parent_doctype", run.parent_doctype.clone())?;
        let fields = run.fields_list()?;
        run.query.setattr("_fields_list", fields)?;
    }
    let injected = run
        .query
        .getattr_opt("_name_field_injected")?
        .map(|v| v.is_truthy())
        .transpose()?
        .unwrap_or(false);
    if injected {
        let mut aggregate = false;
        for f in &run.fields {
            if let Item::Term(t) = f {
                if let Some(v) = t.getattr_opt("is_aggregate")? {
                    aggregate |= v.is_truthy()?;
                }
            }
        }
        if a.distinct || group_by_set || aggregate {
            return Err(validation(
                py,
                &crate::utils::tr_s(
                    py,
                    "Child table fields need 'name' in `fields` when using distinct or aggregate queries.",
                )?,
            ));
        }
    }
    run.query.setattr("immutable", true)?;
    Ok(run)
}

/// A keyword argument's truth, or its default when not given.
fn flag(o: &Option<Bound<'_, PyAny>>, default: bool) -> PyResult<bool> {
    match o {
        Some(v) => v.is_truthy(),
        None => Ok(default),
    }
}

fn truthy(o: &Option<Bound<'_, PyAny>>) -> PyResult<bool> {
    match o {
        Some(v) => v.is_truthy(),
        None => Ok(false),
    }
}

fn check_non_negative_int(py: Python<'_>, v: &Bound<'_, PyAny>, msg: &str) -> PyResult<()> {
    let ok = v.is_instance_of::<PyInt>() && v.rich_compare(0, CompareOp::Ge)?.is_truthy()?;
    if ok {
        return Ok(());
    }
    let msg = crate::utils::tr_s(py, msg)?;
    Err(throw_with(
        py,
        &msg,
        Some(builtin_exc(py, "TypeError")?),
        None,
    ))
}

impl<'py> Run<'py> {
    fn py(&self) -> Python<'py> {
        self.kit.py
    }

    fn meta(&self, doctype: &str) -> PyResult<Arc<Loaded>> {
        self.ctx.meta(doctype)
    }

    // ---- fields (query.py:401-450, 1187-1328) --------------------------------------------------

    fn apply_fields(&mut self, fields: Option<&Bound<'py, PyAny>>) -> PyResult<()> {
        let py = self.py();
        self.fields = self.parse_fields(fields)?;
        for f in &self.fields {
            match f {
                Item::Term(t) if self.kit.is_field(t)? => {
                    if let Some(a) = t.getattr("alias")?.extract::<Option<String>>()? {
                        if !a.is_empty() {
                            self.field_aliases.insert(a);
                        }
                    }
                }
                Item::Dyn(d) => {
                    if let Some(a) = d.alias().filter(|a| !a.is_empty()) {
                        self.field_aliases.insert(a.clone());
                    }
                }
                _ => {}
            }
        }
        if self.apply_permissions {
            self.fields = self.apply_field_permissions()?;
        }
        if self.fields.is_empty() {
            self.fields = vec![Item::Term(self.table.getattr("name")?)];
        }
        let child_queries = PyList::empty(py);
        self.query.setattr("_child_queries", &child_queries)?;
        self.query.setattr("_name_field_injected", false)?;
        let mut has_select_field = false;
        let mut has_child_queries = false;
        let mut has_name_field = false;
        let mut selects_own_name = false;
        let fields = std::mem::take(&mut self.fields);
        for f in &fields {
            match f {
                Item::Dyn(d) => {
                    self.query = self.apply_select(d)?;
                    has_select_field = true;
                }
                Item::ChildQuery(c) => {
                    child_queries.append(c)?;
                    has_child_queries = true;
                }
                Item::Term(t) => {
                    self.query = self.query.call_method1("select", (t,))?;
                    has_select_field = true;
                    let name = t.getattr_opt("name")?;
                    let is_source_name = match &name {
                        Some(n) => n.eq("name")?,
                        None => false,
                    };
                    let alias = t.getattr_opt("alias")?;
                    let alias_ok = match &alias {
                        None => true,
                        Some(a) => a.is_none() || a.eq("name")?,
                    };
                    let is_star = t.is_instance(&self.kit.star)?;
                    if is_star || (is_source_name && alias_ok) {
                        has_name_field = true;
                    }
                    if is_star || is_source_name {
                        let own = match t.getattr_opt("table")? {
                            None => true,
                            Some(tb) => tb.is_none() || tb.eq(&self.table)?,
                        };
                        selects_own_name = selects_own_name || own;
                    }
                }
            }
        }
        self.fields = fields;
        // Re-read the list: apply_select replaced the query object, which copies its __dict__.
        self.query.setattr("_child_queries", &child_queries)?;
        if !has_select_field {
            self.query = self
                .query
                .call_method1("select", (self.table.getattr("name")?,))?;
            has_name_field = true;
            selects_own_name = true;
        }
        self.query.setattr("_selects_own_name", selects_own_name)?;
        if has_child_queries && !has_name_field {
            self.query = self
                .query
                .call_method1("select", (self.table.getattr("name")?,))?;
            self.query.setattr("_name_field_injected", true)?;
        }
        Ok(())
    }

    fn parse_fields(&mut self, fields: Option<&Bound<'py, PyAny>>) -> PyResult<Vec<Item<'py>>> {
        let py = self.py();
        let Some(fields) = fields else {
            return Ok(Vec::new());
        };
        if !fields.is_truthy()? {
            return Ok(Vec::new());
        }
        if self.kit.is_term(fields)? {
            return Ok(vec![Item::Term(fields.clone())]);
        }
        let mut initial: Vec<Bound<'py, PyAny>> = Vec::new();
        if let Ok(text) = fields.cast::<PyString>() {
            for f in re_split(py, COMMA_PATTERN, text.to_str()?, false)? {
                let f = f.trim();
                if !f.is_empty() {
                    initial.push(s(py, f));
                }
            }
        } else if is_list_or_tuple(fields) || fields.is_instance_of::<PySet>() {
            for item in fields.try_iter()? {
                let item = item?;
                if item.is_none() {
                    continue;
                }
                match item.cast::<PyString>() {
                    Ok(text) if text.to_str()?.contains(',') => {
                        for f in re_split(py, COMMA_PATTERN, text.to_str()?, false)? {
                            let f = f.trim();
                            if !f.is_empty() {
                                initial.push(s(py, f));
                            }
                        }
                    }
                    _ => initial.push(item),
                }
            }
        } else {
            return Err(validation(
                py,
                &crate::utils::tr_s(
                    py,
                    "Fields must be a string, list, tuple, pypika Field, or pypika Function",
                )?,
            ));
        }
        let mut out = Vec::new();
        for item in initial {
            let parsed = if let Ok(text) = item.cast::<PyString>() {
                let text = text.to_str()?.trim().to_string();
                validate_select_field(py, &text)?;
                if text.is_empty() {
                    continue;
                }
                self.parse_single_field_item(&s(py, &text))?
            } else {
                self.parse_single_field_item(&item)?
            };
            out.extend(parsed);
        }
        Ok(out)
    }

    fn parse_single_field_item(&mut self, field: &Bound<'py, PyAny>) -> PyResult<Vec<Item<'py>>> {
        let py = self.py();
        if self.kit.is_term(field)? {
            return Ok(vec![Item::Term(field.clone())]);
        }
        if let Ok(d) = field.cast::<PyDict>() {
            if is_function_dict(d)? {
                return Ok(vec![Item::Term(self.parse_function(d)?)]);
            }
            if is_operator_dict(d)? {
                return Ok(vec![Item::Term(self.parse_operator(d)?)]);
            }
            let mut out = Vec::new();
            for (child_field, child_fields) in d.iter() {
                let name: String = child_field.extract()?;
                if child_field.call_method0("isupper")?.is_truthy()? {
                    return Err(validation(
                        py,
                        &fmt(py, "Unsupported function or operator: {0}", &[child_field])?,
                    ));
                }
                if !(is_list_or_tuple(&child_fields) || child_fields.is_instance_of::<PySet>()) {
                    return Err(validation(
                        py,
                        &fmt(
                            py,
                            "Child query fields for '{0}' must be a list or tuple.",
                            &[child_field],
                        )?,
                    ));
                }
                let list = PyList::new(py, items(&child_fields)?)?;
                let cq = ChildQuery::make(py, &name, list, &self.doctype)?;
                out.push(Item::ChildQuery(Bound::new(py, cq)?));
            }
            return Ok(out);
        }
        let Ok(text) = field.cast::<PyString>() else {
            return Err(validation(
                py,
                &fmt(
                    py,
                    "Invalid field type: {0}",
                    &[field.get_type().into_any()],
                )?,
            ));
        };
        let text = text.to_str()?.to_string();
        let doctype = self.doctype.clone();
        if let Some(d) = self.parse_dynamic(&text, &doctype, true)? {
            return Ok(vec![Item::Dyn(d)]);
        }
        Ok(vec![Item::Term(self.parse_string_field(&text)?)])
    }

    /// `parse_string_field` (query.py:1187-1233).
    fn parse_string_field(&self, field: &str) -> R<'py> {
        let py = self.py();
        if field == "*" {
            return self.table.getattr("star");
        }
        let mut alias = None;
        let mut field_part = field.to_string();
        if field.to_lowercase().contains(" as ") {
            let parts = re_split(py, AS_SPLIT, field, true)?;
            if parts.len() > 1 {
                field_part = parts[0].trim().to_string();
                alias = Some(
                    parts[1]
                        .trim()
                        .trim_matches(|c| c == '`' || c == '"' || c == '\'')
                        .to_string(),
                );
            }
        }
        let m = re_match(py, FIELD_PARSE_REGEX, &field_part, "")?;
        if m.is_none() {
            return Err(validation(
                py,
                &fmt(py, "Could not parse field: {0}", &[s(py, field)])?,
            ));
        }
        let table_name = group(&m, 2)?;
        let field_name = group(&m, 4)?.unwrap_or_default();
        let f = match table_name {
            Some(t) if !t.is_empty() => {
                let dt = t.strip_prefix("tab").unwrap_or(&t).to_string();
                self.kit.doctype(&dt)?.get_item(&field_name)?
            }
            _ => self.table.get_item(&field_name)?,
        };
        match alias {
            Some(a) if !a.is_empty() => f.call_method1("as_", (a,)),
            _ => Ok(f),
        }
    }

    /// `DynamicTableField.parse` (query.py:2142-2210).
    fn parse_dynamic(
        &self,
        field: &str,
        doctype: &str,
        allow_tab_notation: bool,
    ) -> PyResult<Option<Dyn<'py>>> {
        let py = self.py();
        if !field.contains('.') {
            return Ok(None);
        }
        let mut alias = None;
        let mut field = field.to_string();
        if field.to_lowercase().contains(" as ") {
            let parts = re_split(py, AS_SPLIT, &field, true)?;
            if parts.len() > 1 {
                alias = Some(
                    parts[parts.len() - 1]
                        .trim()
                        .trim_matches(|c| c == '`' || c == '"' || c == '\'')
                        .to_string(),
                );
                field = parts[0].trim().to_string();
            }
        }
        if allow_tab_notation {
            let m = re_match(py, CHILD_TABLE_FIELD_PATTERN, &field, "")?;
            if !m.is_none() {
                let child_doctype = group(&m, 1)?.unwrap_or_default();
                let child_field = group(&m, 3)?.unwrap_or_default();
                if child_doctype == doctype {
                    return Ok(None);
                }
                return Ok(Some(Dyn::child(
                    &self.kit,
                    &child_doctype,
                    &child_field,
                    doctype,
                    None,
                    alias,
                )?));
            }
        }
        let Some((parent_fieldname, target_fieldname)) = field.split_once('.') else {
            return Ok(None);
        };
        if !isalnum(&parent_fieldname.replace('_', ""))
            || !isalnum(&target_fieldname.replace('_', ""))
        {
            return Ok(None);
        }
        let meta = match self.meta(doctype) {
            Ok(m) => m,
            Err(e) if crate::may_swallow(self.py(), &e) => return Ok(None),
            Err(e) => return Err(e),
        };
        let Some(linked) = meta.meta.field(parent_fieldname) else {
            return Ok(None);
        };
        let options = linked.options.clone().unwrap_or_default();
        if linked.fieldtype == "Link" {
            return Ok(Some(Dyn::link(
                &self.kit,
                &options,
                target_fieldname,
                doctype,
                parent_fieldname,
                alias,
            )?));
        }
        if TABLE_FIELDTYPES.contains(&linked.fieldtype.as_str()) {
            return Ok(Some(Dyn::child(
                &self.kit,
                &options,
                target_fieldname,
                doctype,
                Some(parent_fieldname.to_string()),
                alias,
            )?));
        }
        Ok(None)
    }

    /// `ChildTableField.apply_select` / `LinkTableField.apply_select` (query.py:2236-2239,
    /// 2275-2277).
    fn apply_select(&mut self, d: &Dyn<'py>) -> R<'py> {
        let py = self.py();
        match d {
            Dyn::Child {
                doctype,
                fieldname,
                alias,
                ..
            } => {
                let table = self.kit.doctype(doctype)?;
                let query = self.apply_join(d)?.0;
                let f = table.getattr(fieldname.as_str())?;
                query.call_method1(
                    "select",
                    (f.call_method1("as_", (alias_or_none(py, alias),))?,),
                )
            }
            Dyn::Link { alias, .. } => {
                let (query, field) = self.apply_join(d)?;
                query.call_method1(
                    "select",
                    (field.call_method1("as_", (alias_or_none(py, alias),))?,),
                )
            }
        }
    }

    /// `apply_join` (query.py:2241-2251, 2279-2295): the query and the field to use.
    fn apply_join(&mut self, d: &Dyn<'py>) -> PyResult<(Bound<'py, PyAny>, Bound<'py, PyAny>)> {
        match d {
            Dyn::Child {
                parent_doctype,
                parent_fieldname,
                table,
                field,
                ..
            } => {
                let main = self.kit.doctype(parent_doctype)?;
                let mut query = self.query.clone();
                if !query.call_method1("is_joined", (table,))?.is_truthy()? {
                    let mut cond = table
                        .getattr("parent")?
                        .rich_compare(main.getattr("name")?, CompareOp::Eq)?
                        .bitand(
                            table
                                .getattr("parenttype")?
                                .rich_compare(parent_doctype.as_str(), CompareOp::Eq)?,
                        )?;
                    if let Some(pf) = parent_fieldname.as_ref().filter(|p| !p.is_empty()) {
                        cond = cond.bitand(
                            table
                                .getattr("parentfield")?
                                .rich_compare(pf.as_str(), CompareOp::Eq)?,
                        )?;
                    }
                    query = query
                        .call_method1("left_join", (table,))?
                        .call_method1("on", (cond,))?;
                }
                Ok((query, field.clone()))
            }
            Dyn::Link {
                doctype,
                fieldname,
                parent_doctype,
                link_fieldname,
                ..
            } => {
                let alias = self.get_link_table_alias(doctype, link_fieldname);
                let table = self.kit.doctype(doctype)?.call_method1("as_", (alias,))?;
                let field = table.get_item(fieldname.as_str())?;
                let main = self.kit.doctype(parent_doctype)?;
                let mut query = self.query.clone();
                if !query.call_method1("is_joined", (&table,))?.is_truthy()? {
                    let mut clause = table
                        .getattr("name")?
                        .rich_compare(main.getattr(link_fieldname.as_str())?, CompareOp::Eq)?;
                    if self.apply_permissions {
                        // query.py:2282-2284.
                        if let Some(c) = self.scope().permission_conditions(doctype, &table)? {
                            clause = clause.bitand(c)?;
                        }
                    }
                    query = query
                        .call_method1("left_join", (&table,))?
                        .call_method1("on", (clause,))?;
                }
                Ok((query, field))
            }
        }
    }

    /// `get_link_table_alias` (query.py:1699-1714).
    fn get_link_table_alias(&mut self, doctype: &str, link_fieldname: &str) -> String {
        let key = (doctype.to_string(), link_fieldname.to_string());
        if let Some(a) = self.link_table_aliases.get(&key) {
            return a.clone();
        }
        let count = self.link_table_counts.get(doctype).copied().unwrap_or(0) + 1;
        self.link_table_counts.insert(doctype.to_string(), count);
        let alias = format!("tab_{doctype}_{count}");
        self.link_table_aliases.insert(key, alias.clone());
        alias
    }

    // ---- SQLFunctionParser (query.py:2423-2657) ----------------------------------------------

    fn extract_components(
        &self,
        d: &Bound<'py, PyDict>,
        valid: &[&str],
        error_msg: &str,
    ) -> PyResult<(String, Option<Bound<'py, PyAny>>, Bound<'py, PyAny>)> {
        let py = self.py();
        let mut name = None;
        let mut alias = None;
        let mut args = py.None().into_bound(py);
        for (k, v) in d.iter() {
            let key: String = k.extract()?;
            if key.to_lowercase() == "as" {
                alias = Some(v);
            } else {
                name = Some(key);
                args = v;
            }
        }
        let Some(name) = name.filter(|n| !n.is_empty()) else {
            return Err(validation(
                py,
                &fmt(py, "Invalid {0} dictionary format", &[s(py, error_msg)])?,
            ));
        };
        if !valid.contains(&name.as_str()) {
            return Err(validation(
                py,
                &fmt(
                    py,
                    "Unsupported {0}: {1}",
                    &[s(py, error_msg), s(py, &name)],
                )?,
            ));
        }
        if let Some(a) = &alias {
            if a.is_truthy()? {
                validate_alias(py, a)?;
            }
        }
        Ok((name, alias, args))
    }

    fn parse_function(&mut self, d: &Bound<'py, PyDict>) -> R<'py> {
        let py = self.py();
        let _level = crate::recursion::enter(py)?;
        let keys: Vec<&str> = FUNCTION_MAPPING.iter().map(|f| f.0).collect();
        let (name, alias, args) =
            self.extract_components(d, &keys, "function or invalid field name")?;
        let (_, module, class) = FUNCTION_MAPPING
            .iter()
            .find(|f| f.0 == name)
            .expect("validated");
        let func_class = py.module(module)?.getattr(*class)?;
        let call = if args.is_instance_of::<PyString>() {
            let parsed = self.parse_and_validate_argument(&args, Some(&name))?;
            func_class.call1((parsed,))?
        } else if args.is_instance_of::<PyList>() {
            let mut parsed = Vec::new();
            for arg in args.try_iter()? {
                parsed.push(self.parse_and_validate_argument(&arg?, Some(&name))?);
            }
            func_class.call1(PyTuple::new(py, parsed)?)?
        } else if args.is_instance_of::<PyInt>() || args.is_instance_of::<PyFloat>() {
            func_class.call1((args,))?
        } else if args.is_none() {
            match func_class.call0() {
                Ok(v) => v,
                Err(e) if e.is_instance_of::<PyTypeError>(py) => {
                    return Err(validation(
                        py,
                        &fmt(
                            py,
                            "Function {0} requires arguments but none were provided",
                            &[s(py, &name)],
                        )?,
                    ))
                }
                Err(e) => return Err(e),
            }
        } else {
            return Err(validation(
                py,
                &fmt(
                    py,
                    "Invalid function argument type: {0}. Only strings, numbers, lists, and None are allowed.",
                    &[args.get_type().name()?.into_any()],
                )?,
            ));
        };
        self.with_alias(call, alias)
    }

    fn with_alias(&mut self, term: Bound<'py, PyAny>, alias: Option<Bound<'py, PyAny>>) -> R<'py> {
        match alias {
            Some(a) if a.is_truthy()? => {
                self.function_aliases.insert(a.str()?.to_string());
                term.call_method1("as_", (a,))
            }
            _ => Ok(term),
        }
    }

    fn parse_operator(&mut self, d: &Bound<'py, PyDict>) -> R<'py> {
        let py = self.py();
        let _level = crate::recursion::enter(py)?;
        let keys: Vec<&str> = OPERATOR_MAPPING.iter().map(|f| f.0).collect();
        let (name, alias, args) = self.extract_components(d, &keys, "operator")?;
        let member = OPERATOR_MAPPING
            .iter()
            .find(|f| f.0 == name)
            .expect("validated")
            .1;
        let operator = py
            .module("pypika.enums")?
            .getattr("Arithmetic")?
            .getattr(member)?;
        if !args.is_instance_of::<PyList>() || args.len()? != 2 {
            return Err(validation(
                py,
                &fmt(
                    py,
                    "Operator {0} requires exactly 2 arguments (left and right operands)",
                    &[s(py, &name)],
                )?,
            ));
        }
        let mut left = self.parse_and_validate_argument(&args.get_item(0)?, None)?;
        let mut right = self.parse_and_validate_argument(&args.get_item(1)?, None)?;
        if !self.kit.is_term(&left)? {
            left = self.kit.value_wrapper.call1((left,))?;
        }
        if !self.kit.is_term(&right)? {
            right = self.kit.value_wrapper.call1((right,))?;
        }
        let expr = py
            .module("pypika.terms")?
            .getattr("ArithmeticExpression")?
            .call(
                (),
                Some(&kw(
                    py,
                    &[("operator", operator), ("left", left), ("right", right)],
                )?),
            )?;
        self.with_alias(expr, alias)
    }

    fn parse_and_validate_argument(
        &mut self,
        arg: &Bound<'py, PyAny>,
        function_name: Option<&str>,
    ) -> R<'py> {
        let py = self.py();
        let _level = crate::recursion::enter(py)?;
        if arg.is_instance_of::<PyInt>() || arg.is_instance_of::<PyFloat>() {
            return Ok(arg.clone());
        }
        if let Ok(text) = arg.cast::<PyString>() {
            return self.validate_string_argument(text.to_str()?, function_name);
        }
        if let Ok(d) = arg.cast::<PyDict>() {
            if is_function_dict(d)? {
                return self.parse_function(d);
            }
            if is_operator_dict(d)? {
                return self.parse_operator(d);
            }
            return Err(validation(
                py,
                &crate::utils::tr_s(
                    py,
                    "Invalid nested expression: dictionary must represent a function or operator",
                )?,
            ));
        }
        if arg.is_none() {
            return Ok(arg.clone());
        }
        Err(validation(
            py,
            &fmt(
                py,
                "Invalid argument type: {0}. Only strings, numbers, dicts, and None are allowed.",
                &[arg.get_type().name()?.into_any()],
            )?,
        ))
    }

    fn validate_string_argument(&mut self, arg: &str, function_name: Option<&str>) -> R<'py> {
        let py = self.py();
        let arg = arg.trim();
        if arg.is_empty() {
            return Err(validation(
                py,
                &crate::utils::tr_s(py, "Empty string arguments are not allowed")?,
            ));
        }
        if arg == "*" {
            if function_name != Some("COUNT") {
                return Err(validation(
                    py,
                    &fmt(
                        py,
                        "'*' is only allowed in {0} SQL function(s)",
                        &[s(py, "COUNT")],
                    )?,
                ));
            }
            return self.kit.star.call0();
        }
        let chars: Vec<char> = arg.chars().collect();
        let invalid = || -> PyResult<PyErr> {
            Ok(validation(
                py,
                &fmt(
                    py,
                    "Invalid argument format: {0}. Only quoted string literals or simple field names are allowed.",
                    &[s(py, arg)],
                )?,
            ))
        };
        if chars.len() >= 2
            && (chars[0] == '\'' || chars[0] == '"')
            && chars[chars.len() - 1] == chars[0]
        {
            let inner: String = chars[1..chars.len() - 1].iter().collect();
            return Ok(s(py, &inner));
        }
        if arg.contains('`') {
            if let Some((table, field)) = parse_backtick_field_notation(py, arg)? {
                self.check_select_field_permission(&table, &field, None)?;
                return self
                    .kit
                    .table
                    .call1((format!("tab{table}"),))?
                    .get_item(field);
            }
            return Err(invalid()?);
        }
        if isdigit(arg) {
            return py.module("builtins")?.getattr("int")?.call1((arg,));
        }
        if !re_match(py, SIMPLE_FIELD_PATTERN, arg, "")?.is_none() {
            let doctype = self.doctype.clone();
            self.check_select_field_permission(&doctype, arg, None)?;
            return self.table.get_item(arg);
        }
        Err(invalid()?)
    }

    // ---- permissions (query.py:1059-1185, 1499-1841) -------------------------------------------

    fn check_select_field_permission(
        &mut self,
        doctype: &str,
        fieldname: &str,
        parent: Option<&str>,
    ) -> PyResult<()> {
        self.check_field_permission(doctype, fieldname, parent, false)
    }

    fn check_filter_field_permission(
        &mut self,
        doctype: &str,
        fieldname: &str,
        parent: Option<&str>,
    ) -> PyResult<()> {
        self.check_field_permission(doctype, fieldname, parent, true)
    }

    /// `_check_field_permission` (query.py:1071-1124).
    fn check_field_permission(
        &mut self,
        doctype: &str,
        fieldname: &str,
        parent: Option<&str>,
        for_filtering: bool,
    ) -> PyResult<()> {
        let py = self.py();
        if !self.apply_permissions || OPTIONAL_FIELDS.contains(&fieldname) {
            return Ok(());
        }
        let meta = self.meta(doctype)?;
        if crate::permissions::meta_permissions(&self.ctx, &meta, parent)?.is_empty() {
            return Ok(());
        }
        let permission_type = self.permission_type(doctype, parent)?;
        let qualified = bold(&format!("{doctype}.{fieldname}"));
        if parent.is_some_and(|p| !p.is_empty()) && permission_type == "select" {
            let msg = fmt(
                py,
                "You do not have permission to access child table field: {0}",
                &[s(py, &qualified)],
            )?;
            return Err(crate::utils::throw(py, &msg, Some("PermissionError"), None));
        }
        let permitted = if for_filtering {
            self.filterable_fields(doctype, parent, &permission_type)?
        } else {
            self.cached_permitted_fields(doctype, parent, &permission_type)?
        };
        if permitted.contains(fieldname)? {
            return Ok(());
        }
        if let Some(df) = meta.meta.field(fieldname) {
            if TABLE_FIELDTYPES.contains(&df.fieldtype.as_str()) {
                let user = self.user.clone();
                let access = crate::permissions::permlevel_access(
                    &self.ctx,
                    &meta,
                    &permission_type,
                    parent,
                    Some(&user),
                )?;
                if access.contains(&df.permlevel) {
                    let msg = fmt(
                        py,
                        "{0} is a table field. Use one of its fields instead, for example {1}.",
                        &[
                            s(py, &qualified),
                            s(py, &bold(&format!("{fieldname}.name"))),
                        ],
                    )?;
                    return Err(validation_titled(py, &msg, "Invalid Field"));
                }
            }
        }
        let msg = fmt(
            py,
            "You do not have permission to access field: {0}",
            &[s(py, &qualified)],
        )?;
        let title = crate::utils::tr_s(py, "Permission Error")?;
        Err(crate::utils::throw(
            py,
            &msg,
            Some("PermissionError"),
            Some(&title),
        ))
    }

    /// `get_permission_type` (query.py:1805-1824).
    fn permission_type(&self, doctype: &str, parent: Option<&str>) -> PyResult<String> {
        if let Some(p) = parent.filter(|p| !p.is_empty()) {
            return self.permission_type(p, None);
        }
        Ok(
            if crate::permissions::only_has_select_perm(&self.ctx, doctype, Some(&self.user))? {
                "select".into()
            } else {
                "read".into()
            },
        )
    }

    /// `_get_cached_permitted_fields` (query.py:1126-1139).
    fn cached_permitted_fields(
        &mut self,
        doctype: &str,
        parent: Option<&str>,
        permission_type: &str,
    ) -> R<'py> {
        let key = (
            doctype.to_string(),
            parent.map(String::from),
            permission_type.to_string(),
        );
        if let Some(v) = self.permitted_fields_cache.get(&key) {
            return Ok(v.clone());
        }
        let user = self.user.clone();
        let fields = crate::permissions::get_permitted_fields(
            &self.ctx,
            doctype,
            parent,
            Some(&user),
            Some(permission_type),
            true,
        )?;
        let set = PySet::new(self.py(), &fields)?.into_any();
        self.permitted_fields_cache.insert(key, set.clone());
        Ok(set)
    }

    /// `_get_filterable_fields` (query.py:1141-1185).
    fn filterable_fields(
        &mut self,
        doctype: &str,
        parent: Option<&str>,
        permission_type: &str,
    ) -> R<'py> {
        let py = self.py();
        if permission_type == "select" {
            let meta = self.meta(doctype)?;
            if meta.meta.istable {
                return Ok(PySet::empty(py)?.into_any());
            }
            let key = (doctype.to_string(), None, "_filterable_select".to_string());
            if let Some(v) = self.permitted_fields_cache.get(&key) {
                return Ok(v.clone());
            }
            let set = if crate::permissions::MODEL_CORE_DOCTYPES.contains(&doctype)
                && doctype != "User"
            {
                PySet::new(py, crate::permissions::valid_columns(&self.ctx, &meta)?)?
            } else {
                let set = PySet::new(py, &DEFAULT_FIELDS[1..])?;
                for f in OPTIONAL_FIELDS {
                    set.add(*f)?;
                }
                for df in meta.meta.fields_with_value(false) {
                    if df.permlevel == 0 {
                        set.add(&df.fieldname)?;
                    }
                }
                if doctype == "User" {
                    set.add("user_type")?;
                }
                set
            }
            .into_any();
            self.permitted_fields_cache.insert(key, set.clone());
            return Ok(set);
        }
        let permitted = self.cached_permitted_fields(doctype, parent, permission_type)?;
        if doctype == "User" && !permitted.contains("user_type")? {
            return permitted.bitor(PySet::new(py, ["user_type"])?);
        }
        Ok(permitted)
    }

    /// `check_select_permission` (query.py:1499-1504).
    fn check_select_permission(&self) -> PyResult<()> {
        let user = self.user.clone();
        let allowed = crate::permissions::has_permission(
            &self.ctx,
            &crate::permissions::Check {
                doctype: &self.doctype,
                ptype: "select",
                doc: None,
                user: Some(&user),
                parent_doctype: self.parent_doctype.as_deref(),
                print_logs: false,
                debug: false,
                ignore_share_permissions: false,
            },
        )?;
        if !allowed {
            return Err(crate::engine_perm::raise_permission_error(
                self.py(),
                &self.doctype,
            ));
        }
        Ok(())
    }

    /// `frappe.has_permission(doctype, ptype, user=)` with `print_logs=False` as stock's
    /// `frappe.has_permission` passes `throw`.
    fn doctype_permission(&self, doctype: &str, ptype: &str) -> PyResult<bool> {
        let user = self.user.clone();
        crate::permissions::has_permission(
            &self.ctx,
            &crate::permissions::Check {
                doctype,
                ptype,
                doc: None,
                user: Some(&user),
                parent_doctype: None,
                print_logs: false,
                debug: false,
                ignore_share_permissions: false,
            },
        )
    }

    /// `apply_field_permissions` (query.py:1513-1597).
    fn apply_field_permissions(&mut self) -> PyResult<Vec<Item<'py>>> {
        let py = self.py();
        let mut allowed = Vec::new();
        let doctype = self.doctype.clone();
        let parent_doctype = self.parent_doctype.clone();
        let user = self.user.clone();
        let parent_permission_type = self.permission_type(&doctype, None)?;
        let permitted = self.cached_permitted_fields(
            &doctype,
            parent_doctype.as_deref(),
            &parent_permission_type,
        )?;
        let fields = std::mem::take(&mut self.fields);
        for field in fields {
            match field {
                Item::Dyn(Dyn::Child {
                    ref doctype,
                    ref fieldname,
                    ref parent_doctype,
                    ref parent_fieldname,
                    ..
                }) => {
                    if parent_permission_type == "select" {
                        continue;
                    }
                    if let Some(pf) = parent_fieldname.as_ref().filter(|p| !p.is_empty()) {
                        let parent_meta = self.meta(&self.doctype)?;
                        let level = parent_meta.meta.field(pf).map(|f| f.permlevel).unwrap_or(0);
                        let access = crate::permissions::permlevel_access(
                            &self.ctx,
                            &parent_meta,
                            &parent_permission_type,
                            None,
                            Some(&user),
                        )?;
                        if !access.contains(&level) {
                            continue;
                        }
                    }
                    let ptype = self.permission_type(doctype, Some(parent_doctype))?;
                    let child =
                        self.cached_permitted_fields(doctype, Some(parent_doctype), &ptype)?;
                    if child.contains(fieldname.as_str())? {
                        allowed.push(field);
                    }
                }
                Item::Dyn(Dyn::Link {
                    ref doctype,
                    ref fieldname,
                    ref link_fieldname,
                    ..
                }) => {
                    if !permitted.contains(link_fieldname.as_str())? {
                        continue;
                    }
                    let target = doctype.clone();
                    let has_target = self.doctype_permission(&target, "select")?
                        || self.doctype_permission(&target, "read")?;
                    if has_target {
                        let ptype = self.permission_type(&target, None)?;
                        let target_fields = self.cached_permitted_fields(&target, None, &ptype)?;
                        if target_fields.contains(fieldname.as_str())? {
                            allowed.push(field);
                        }
                    }
                }
                Item::ChildQuery(ref c) => {
                    if parent_permission_type == "select" {
                        continue;
                    }
                    let cq = c.get();
                    let inner = cq.inner("fieldname")?;
                    let parent_meta = self.meta(&self.doctype)?;
                    let level = parent_meta
                        .meta
                        .field(&inner.fieldname)
                        .map(|f| f.permlevel)
                        .unwrap_or(0);
                    let access = crate::permissions::permlevel_access(
                        &self.ctx,
                        &parent_meta,
                        &parent_permission_type,
                        None,
                        Some(&user),
                    )?;
                    if !access.contains(&level) {
                        continue;
                    }
                    let (child_dt, child_parent) =
                        (inner.doctype.clone(), inner.parent_doctype.clone());
                    let ptype = self.permission_type(&child_dt, Some(&child_parent))?;
                    let child =
                        self.cached_permitted_fields(&child_dt, Some(&child_parent), &ptype)?;
                    // field.fields = [f for f in field.fields if f in permitted] (query.py:1578).
                    let list = cq.fields.bind(py);
                    let kept = PyList::empty(py);
                    for f in list.iter() {
                        if child.contains(&f)? {
                            kept.append(f)?;
                        }
                    }
                    list.del_slice(0, list.len())?;
                    for f in kept.iter() {
                        list.append(f)?;
                    }
                    if !list.is_empty() {
                        allowed.push(field);
                    }
                }
                Item::Term(ref t) => {
                    if self.kit.is_field(t)? {
                        let name = t.getattr("name")?;
                        if name.eq("*")? {
                            let list = py
                                .module("builtins")?
                                .getattr("list")?
                                .call1((&permitted,))?;
                            allowed.extend(self.parse_fields(Some(&list))?);
                        } else {
                            let n: String = name.extract()?;
                            if OPTIONAL_FIELDS.contains(&n.as_str()) || permitted.contains(&name)? {
                                allowed.push(field);
                            }
                        }
                    } else if self.kit.is_term(t)? {
                        allowed.push(field);
                    }
                }
            }
        }
        Ok(allowed)
    }

    /// The `_fields_list` stock stores on the query (query.py:386): the Terms themselves, and for
    /// the dynamic fields and child queries objects with their `alias` and no `name`, which is
    /// all `mask_fields` reads of them (utils.py:126-133).
    fn fields_list(&self) -> R<'py> {
        let py = self.py();
        let out = PyList::empty(py);
        let ns = py.module("types")?.getattr("SimpleNamespace")?;
        for f in &self.fields {
            match f {
                Item::Term(t) => out.append(t)?,
                Item::Dyn(d) => {
                    let alias = alias_or_none(py, &d.alias().cloned());
                    out.append(ns.call((), Some(&kw(py, &[("alias", alias)])?))?)?
                }
                Item::ChildQuery(c) => out.append(c)?,
            }
        }
        Ok(out.into_any())
    }

    fn scope<'a>(&'a self) -> crate::engine_perm::Scope<'a, 'py> {
        crate::engine_perm::Scope {
            ctx: &self.ctx,
            user: &self.user,
            ignore_user_permissions: self.ignore_user_permissions,
            reference_doctype: self.reference_doctype.as_deref(),
            doctype: &self.doctype,
            query: Some(&self.query),
        }
    }

    /// `add_permission_conditions` (query.py:1657-1697).
    fn add_permission_conditions(&mut self) -> PyResult<()> {
        if !self.apply_permissions {
            return Ok(());
        }
        let (permission_doctype, permission_table) = self
            .permission
            .clone()
            .expect("set with permissions applied");
        if permission_doctype != self.doctype {
            let parent_meta = self.meta(&permission_doctype)?;
            if parent_meta.meta.issingle {
                return Ok(());
            }
            let on = self
                .table
                .getattr("parent")?
                .rich_compare(permission_table.getattr("name")?, CompareOp::Eq)?;
            self.query = self
                .query
                .call_method1("inner_join", (&permission_table,))?
                .call_method1("on", (on,))?;
        }
        if let Some(c) = self
            .scope()
            .permission_conditions(&permission_doctype, &permission_table)?
        {
            self.query = self.query.call_method1("where", (c,))?;
        }
        Ok(())
    }

    // ---- filters (query.py:452-914) ------------------------------------------------------------

    fn where_or_collect(
        &mut self,
        criterion: Bound<'py, PyAny>,
        collect: Option<&mut Vec<Bound<'py, PyAny>>>,
    ) -> PyResult<()> {
        match collect {
            Some(c) => c.push(criterion),
            None => self.query = self.query.call_method1("where", (criterion,))?,
        }
        Ok(())
    }

    fn apply_filters(
        &mut self,
        filters: Option<&Bound<'py, PyAny>>,
        mut collect: Option<&mut Vec<Bound<'py, PyAny>>>,
    ) -> PyResult<()> {
        let py = self.py();
        let Some(filters) = filters.filter(|f| !f.is_none()) else {
            return Ok(());
        };
        let mut filters = filters.clone();
        if is_filter_value(&filters) {
            let d = PyDict::new(py);
            d.set_item("name", convert_to_value(py, &filters)?)?;
            filters = d.into_any();
        }
        if filters.is_instance(&self.kit.criterion)? {
            return self.where_or_collect(filters, collect);
        }
        if let Ok(d) = filters.cast::<PyDict>() {
            return self.apply_dict_filters(d, collect);
        }
        if is_list_or_tuple(&filters) {
            let list = items(&filters)?;
            if list.is_empty() {
                return Ok(());
            }
            if (list.len() == 3 || list.len() == 4) && list[1].is_instance_of::<PyString>() {
                let op: String = list[1].call_method0("lower")?.extract()?;
                if self.kit.op_map.contains(&op)? || additional_filters(py)?.contains(&op)? {
                    return self.apply_list_filters(&filters, collect);
                }
            }
            if list.iter().all(is_filter_value) {
                let values = list
                    .iter()
                    .map(|f| convert_to_value(py, f))
                    .collect::<PyResult<Vec<_>>>()?;
                let d = PyDict::new(py);
                d.set_item(
                    "name",
                    PyTuple::new(py, [s(py, "in"), PyTuple::new(py, values)?.into_any()])?,
                )?;
                return self.apply_dict_filters(&d, collect);
            }
            let mut is_nested = false;
            let mut potential = filters.clone();
            let mut single_group = false;
            if list.len() == 1 && is_list_or_tuple(&list[0]) {
                let inner = items(&list[0])?;
                if inner.len() >= 3 && inner[1].is_instance_of::<PyString>() {
                    let op: String = inner[1].call_method0("lower")?.extract()?;
                    if op == "and" || op == "or" {
                        is_nested = true;
                        potential = list[0].clone();
                        single_group = true;
                    }
                }
            } else if (list.len() >= 2
                && is_list_or_tuple(&list[0])
                && list
                    .iter()
                    .enumerate()
                    .any(|(i, item)| i % 2 != 0 && item.is_instance_of::<PyString>()))
                || list[0].is_instance_of::<PyString>()
            {
                is_nested = true;
            }
            if is_nested {
                let parsed = if single_group {
                    self.condition_to_criterion(&potential)
                } else {
                    self.parse_nested_filters(&potential)
                };
                match parsed {
                    Ok(Some(c)) => {
                        if c.is_truthy()? {
                            self.where_or_collect(c, collect)?;
                        }
                    }
                    Ok(None) => {}
                    Err(e) => {
                        let msg = fmt(
                            py,
                            "Error parsing nested filters: {0}. {1}",
                            &[filters.clone(), e.value(py).str()?.into_any()],
                        )?;
                        return Err(throw_with(
                            py,
                            &msg,
                            Some(e.into_value(py).into_bound(py).into_any()),
                            None,
                        ));
                    }
                }
            } else {
                for item in list {
                    if is_list_or_tuple(&item) {
                        self.apply_list_filters(&item, collect.as_deref_mut())?;
                    } else if item.is_instance_of::<PyDict>()
                        || item.is_instance(&self.kit.criterion)?
                    {
                        self.apply_filters(Some(&item), collect.as_deref_mut())?;
                    } else {
                        return Err(PyValueError::new_err(format!(
                            "Invalid item type in filter list: {}. Expected list, tuple, dict, or Criterion.",
                            item.get_type().name()?
                        )));
                    }
                }
            }
            return Ok(());
        }
        Err(PyValueError::new_err(format!(
            "Unsupported filters type: {}",
            filters.get_type().name()?
        )))
    }

    fn apply_or_filters(&mut self, or_filters: Option<&Bound<'py, PyAny>>) -> PyResult<()> {
        let Some(f) = or_filters.filter(|f| !f.is_none()) else {
            return Ok(());
        };
        let mut criteria = Vec::new();
        self.apply_filters(Some(f), Some(&mut criteria))?;
        let mut iter = criteria.into_iter();
        if let Some(first) = iter.next() {
            let mut combined = first;
            for c in iter {
                combined = combined.bitor(c)?;
            }
            self.query = self.query.call_method1("where", (combined,))?;
        }
        Ok(())
    }

    fn apply_list_filters(
        &mut self,
        filter: &Bound<'py, PyAny>,
        collect: Option<&mut Vec<Bound<'py, PyAny>>>,
    ) -> PyResult<()> {
        let f = items(filter)?;
        let (field, value, op, doctype) = match f.len() {
            2 => (&f[0], &f[1], None, None),
            3 => (&f[0], &f[2], Some(&f[1]), None),
            4 | 5 => (&f[1], &f[3], Some(&f[2]), Some(&f[0])),
            _ => {
                return Err(PyValueError::new_err(format!(
                    "Unknown filter format: {}",
                    filter.repr()?
                )))
            }
        };
        let op: String = match op {
            Some(o) => o.extract()?,
            None => "=".into(),
        };
        let doctype: Option<String> = match doctype {
            Some(d) => d.extract()?,
            None => None,
        };
        self.apply_filter(field, value, &op, doctype.as_deref(), collect)
    }

    fn apply_dict_filters(
        &mut self,
        filters: &Bound<'py, PyDict>,
        mut collect: Option<&mut Vec<Bound<'py, PyAny>>>,
    ) -> PyResult<()> {
        for (field, value) in filters.iter() {
            let (op, value) = if is_list_or_tuple(&value) {
                let (op, value) = unpack2(&value)?;
                (op.extract::<String>()?, value)
            } else {
                ("=".to_string(), value)
            };
            self.apply_filter(&field, &value, &op, None, collect.as_deref_mut())?;
        }
        Ok(())
    }

    fn apply_filter(
        &mut self,
        field: &Bound<'py, PyAny>,
        value: &Bound<'py, PyAny>,
        op: &str,
        doctype: Option<&str>,
        collect: Option<&mut Vec<Bound<'py, PyAny>>>,
    ) -> PyResult<()> {
        let c = self.build_criterion(field, value, op, doctype)?;
        if c.is_truthy()? {
            self.where_or_collect(c, collect)?;
        }
        Ok(())
    }

    /// `_build_criterion_for_simple_filter` (query.py:625-818).
    fn build_criterion(
        &mut self,
        field: &Bound<'py, PyAny>,
        value: &Bound<'py, PyAny>,
        operator: &str,
        doctype: Option<&str>,
    ) -> R<'py> {
        let py = self.py();
        let _level = crate::recursion::enter(py)?;
        let mut operator = operator.to_string();
        let mut value = value.clone();
        let config = additional_filters(py)?;
        if config.contains(operator.to_lowercase())? {
            let f = frappe(py)?.getattr("_dict")?.call(
                (),
                Some(&kw(
                    py,
                    &[
                        ("doctype", s(py, doctype.unwrap_or(&self.doctype))),
                        ("fieldname", field.clone()),
                        ("operator", s(py, &operator)),
                        ("value", value.clone()),
                    ],
                )?),
            )?;
            let resolved = py
                .module("frappe.model.db_query")?
                .getattr("get_additional_filter_field")?
                .call1((&config, f, &value))?;
            operator = resolved.call_method1("get", ("operator",))?.extract()?;
            value = resolved.call_method1("get", ("value", &value))?;
        }
        let field_str: Option<String> = field.extract::<String>().ok();
        let _field = self.validate_and_prepare_filter_field(field, doctype)?;
        let target = doctype.unwrap_or(&self.doctype).to_string();
        let filter_doctype = self.get_field_doctype(&_field, &target)?;
        let filter_field_name = match &field_str {
            Some(f) => f.clone(),
            None => match _field.getattr_opt("name")? {
                Some(n) => n.str()?.to_string(),
                None => _field.str()?.to_string(),
            },
        };
        let filter_field_name = filter_field_name
            .rsplit('.')
            .next()
            .unwrap_or_default()
            .to_string();
        let comparison_field = _field.clone();
        let mut _value = if self.kit.is_field(&value)? {
            value.clone()
        } else {
            convert_to_value(py, &value)?
        };
        if value.is_instance(&py.module("frappe.model.document")?.getattr("Document")?)? {
            return Err(validation(
                py,
                &crate::utils::tr_s(py, "Document cannot be used as a filter value")?,
            ));
        }
        let mut _operator = operator.clone();
        let mut escape_like = false;
        let assign_like = matches!(field_str.as_deref(), Some("_assign") | Some("_liked_by"));
        let folded = _operator.to_lowercase();
        if assign_like && (folded == "in" || folded == "not in") && _value.is_truthy()? {
            let values = if _value.is_instance_of::<PyString>() {
                items(&_value.call_method1("split", (",",))?)?
            } else {
                items(&_value)?
            };
            let mut members = Vec::new();
            let mut empty = Vec::new();
            for v in values {
                if v.is_truthy()? {
                    members.push(v);
                } else {
                    empty.push(v);
                }
            }
            if !members.is_empty() {
                let member_operator = if folded == "in" { "=" } else { "!=" };
                let mut criteria = Vec::new();
                for v in &members {
                    criteria.push(self.build_criterion(field, v, member_operator, doctype)?);
                }
                if !empty.is_empty() {
                    let e = PyList::new(py, empty)?.into_any();
                    criteria.push(self.build_criterion(field, &e, &_operator, doctype)?);
                }
                let list = PyList::new(py, criteria)?;
                let how = if member_operator == "=" { "any" } else { "all" };
                return self.kit.criterion.call_method1(how, (list,));
            }
        }
        if assign_like && (_operator == "=" || _operator == "!=") {
            _operator = if _operator == "=" {
                "like".into()
            } else {
                "not like".into()
            };
            if let Ok(text) = _value.cast::<PyString>() {
                if !text.to_str()?.is_empty() {
                    let dumped: String = py
                        .module("json")?
                        .call_method1("dumps", (text,))?
                        .extract()?;
                    let member = dumped
                        .replace('!', "!!")
                        .replace('%', "!%")
                        .replace('_', "!_");
                    _value = s(py, &format!("%{member}%"));
                    escape_like = true;
                }
            }
        }
        let lower = _operator.to_lowercase();
        if lower == "timespan" || lower == "previous" || lower == "next" {
            _value = get_date_range(py, &lower, &_value)?;
            _operator = "between".into();
        }
        let datetime = py.module("datetime")?.getattr("datetime")?;
        let has_datetime = _value.is_instance(&datetime)?
            || (is_list_or_tuple(&_value)
                && items(&_value)?
                    .iter()
                    .any(|v| v.is_instance(&datetime).unwrap_or(false)));
        if has_datetime {
            _value =
                self.apply_date_field_filter_conversion(&_value, &_operator, &target, field)?;
        }
        if _operator.to_lowercase() == "between" {
            if is_list_or_tuple(&_value) && _value.len()? == 2 {
                _value = self.apply_datetime_field_filter_conversion(&_value, &target, field)?;
            } else if _value.is_instance_of::<PyString>() {
                return Err(crate::db::not_built(
                    "a `between` filter given as a string (get_between_date_filter, query.py:709-716)",
                ));
            }
        }
        if !_value.is_truthy()? && (is_list_or_tuple(&_value) || _value.is_instance_of::<PySet>()) {
            _value = PyTuple::new(py, [""])?.into_any();
        }
        let folded = _operator.to_lowercase();
        if self.db_query_compat && _value.is_none() && (folded == "in" || folded == "not in") {
            _value = PyTuple::new(py, [""])?.into_any();
        }
        if self.kit.nested_set.contains(&folded)? {
            let original = match &field_str {
                Some(f) => f.clone(),
                None => _field.getattr("name")?.extract()?,
            };
            let lookup = doctype.unwrap_or(&self.doctype).to_string();
            let meta = self.meta(&lookup)?;
            let ref_doctype = match meta.meta.field(&original) {
                Some(df) => df.options.clone().unwrap_or_else(|| lookup.clone()),
                None => lookup.clone(),
            };
            let docname: Option<String> = _value.extract()?;
            let nodes = nested_set_hierarchy_result(py, &ref_doctype, docname.as_deref(), &folded)?;
            let op = if folded == "not ancestors of" || folded == "not descendants of" {
                "not in"
            } else {
                "in"
            };
            let arg = if nodes.is_truthy()? {
                nodes
            } else {
                PyTuple::new(py, [""])?.into_any()
            };
            return self.kit.op_map.get_item(op)?.call1((&_field, arg));
        }
        if folded == "is" && self.kit.is_field(&_field)? {
            let name: String = _field.getattr("name")?.extract()?;
            let empty = self.get_is_set_empty_value(&filter_doctype, &name)?;
            return py
                .module("frappe.database.operator_map")?
                .getattr("func_is")?
                .call1((&comparison_field, &_value, empty));
        }
        let operator_fn = self.kit.op_map.get_item(&folded)?;
        if _value.is_none() && self.kit.is_field(&_field)? {
            if operator_fn.is(&self.kit.ne) {
                let fallback = self.ifnull_fallback_value(&target, &filter_field_name)?;
                let wrapped = self.kit.value_wrapper.call1((fallback,))?;
                return operator_fn.call1((&comparison_field, wrapped));
            }
            return _field.call_method0("isnull");
        }
        if _field.is_instance(&self.kit.ifnull)? || _field.is_instance(&self.kit.coalesce)? {
            return operator_fn.call1((&_field, &_value));
        }
        let mut comparison_field = comparison_field;
        if self.should_apply_ifnull(&target, &filter_field_name, &_operator, &_value)? {
            let fallback = self.ifnull_fallback_value(&target, &filter_field_name)?;
            if fallback.eq(&_value)? {
                if _operator == "=" {
                    return _field
                        .call_method0("isnull")?
                        .bitor(comparison_field.call_method1("eq", (&_value,))?);
                } else if _operator == "!=" {
                    return operator_fn.call1((&comparison_field, &_value));
                }
            }
            comparison_field = self.kit.ifnull.call1((
                &comparison_field,
                self.kit.value_wrapper.call1((&fallback,))?,
            ))?;
            if folded == "not in"
                && (is_list_or_tuple(&_value) || _value.is_instance_of::<PySet>())
                && _value.contains(py.None())?
            {
                let replaced = items(&_value)?
                    .into_iter()
                    .map(|v| if v.is_none() { fallback.clone() } else { v })
                    .collect::<Vec<_>>();
                _value = PyTuple::new(py, replaced)?.into_any();
            }
        }
        let criterion = operator_fn.call1((&comparison_field, &_value))?;
        if escape_like {
            return py
                .module("frappe.database.query")?
                .getattr("EscapedLikeCriterion")?
                .call1((criterion,));
        }
        Ok(criterion)
    }

    /// `_apply_date_field_filter_conversion` (query.py:81-127).
    fn apply_date_field_filter_conversion(
        &self,
        value: &Bound<'py, PyAny>,
        operator: &str,
        doctype: &str,
        field: &Bound<'py, PyAny>,
    ) -> R<'py> {
        let py = self.py();
        let Ok(mut name) = field.extract::<String>() else {
            return Ok(value.clone());
        };
        if let Some(last) = name.rsplit('.').next() {
            name = last.to_string();
        }
        if is_core(doctype) {
            return Ok(value.clone());
        }
        let meta = self.meta(doctype)?;
        match meta.meta.field(&name) {
            Some(df) if df.fieldtype == "Date" => {}
            _ => return Ok(value.clone()),
        }
        let datetime = py.module("datetime")?.getattr("datetime")?;
        let to_date = |v: Bound<'py, PyAny>| -> R<'py> {
            if v.is_instance(&datetime)? {
                v.call_method0("date")
            } else {
                Ok(v)
            }
        };
        if operator.to_lowercase() == "between" && is_list_or_tuple(value) && value.len()? == 2 {
            let from = to_date(value.get_item(0)?)?;
            let to = to_date(value.get_item(1)?)?;
            return Ok(PyTuple::new(py, [from, to])?.into_any());
        }
        if value.is_instance(&datetime)? {
            return value.call_method0("date");
        }
        Ok(value.clone())
    }

    /// `_apply_datetime_field_filter_conversion` (query.py:130-161).
    fn apply_datetime_field_filter_conversion(
        &self,
        values: &Bound<'py, PyAny>,
        doctype: &str,
        field: &Bound<'py, PyAny>,
    ) -> R<'py> {
        let py = self.py();
        let mut field_name = field.clone();
        if field.str()?.to_string().contains('.') {
            field_name = field.call_method1("split", (".",))?.get_item(-1)?;
        }
        let name: Option<String> = field_name.extract().ok();
        let df_type = if is_core(doctype) {
            None
        } else {
            let meta = self.meta(doctype)?;
            name.as_deref()
                .and_then(|n| meta.meta.field(n).map(|f| f.fieldtype.clone()))
        };
        let standard = matches!(name.as_deref(), Some("creation") | Some("modified"));
        if !(standard || df_type.as_deref() == Some("Datetime")) {
            return Ok(values.clone());
        }
        let time = py.module("datetime")?.getattr("time")?;
        let from = convert_type_for_between_filters(py, &values.get_item(0)?, time.call0()?)?;
        let to = convert_type_for_between_filters(
            py,
            &values.get_item(1)?,
            time.call1((23, 59, 59, 999999))?,
        )?;
        Ok(PyTuple::new(py, [from, to])?.into_any())
    }

    /// `_validate_and_prepare_filter_field` (query.py:916-1057).
    fn validate_and_prepare_filter_field(
        &mut self,
        field: &Bound<'py, PyAny>,
        doctype: Option<&str>,
    ) -> R<'py> {
        let py = self.py();
        if self.kit.is_term(field)? {
            return Ok(field.clone());
        }
        let field: String = match field.extract() {
            Ok(f) => f,
            Err(_) => {
                return Err(PyTypeError::new_err(format!(
                    "argument of type '{}' is not iterable",
                    field.get_type().name()?
                )))
            }
        };
        if field.contains('`') {
            if let Some((table, name)) = parse_backtick_field_notation(py, &field)? {
                self.check_filter_field_permission(&table, &name, None)?;
                return self.kit.doctype(&table)?.get_item(name);
            }
            return Err(validation_titled(
                py,
                &fmt(
                    py,
                    "Filter fields have invalid backtick notation: {0}",
                    &[s(py, &field)],
                )?,
                "Invalid Filter",
            ));
        }
        if field.contains('.') {
            let doctype_self = self.doctype.clone();
            if let Some(d) = self.parse_dynamic(&field, &doctype_self, false)? {
                let (dt, name, parent) = match &d {
                    Dyn::Child {
                        doctype,
                        fieldname,
                        parent_doctype,
                        ..
                    } => (
                        doctype.clone(),
                        fieldname.clone(),
                        Some(parent_doctype.clone()),
                    ),
                    Dyn::Link {
                        doctype, fieldname, ..
                    } => (doctype.clone(), fieldname.clone(), None),
                };
                self.check_filter_field_permission(&dt, &name, parent.as_deref())?;
                let (query, f) = self.apply_join(&d)?;
                self.query = query;
                return Ok(f);
            }
            return Err(validation_titled(
                py,
                &fmt(
                    py,
                    "Invalid filter field format: {0}. Use 'fieldname' or 'link_fieldname.target_fieldname'.",
                    &[s(py, &field)],
                )?,
                "Invalid Filter",
            ));
        }
        if re_match(py, SIMPLE_FIELD_PATTERN, &field, "")?.is_none() {
            return Err(validation_titled(
                py,
                &fmt(
                    py,
                    "Invalid characters in fieldname: {0}. Only letters, numbers, and underscores are allowed.",
                    &[s(py, &field)],
                )?,
                "Invalid Filter",
            ));
        }
        let target_doctype = doctype.unwrap_or(&self.doctype).to_string();
        let parent_for_perm = if doctype.is_some() {
            self.parent_doctype.clone()
        } else {
            None
        };
        if let Some(dt) = doctype.filter(|d| *d != self.doctype) {
            let parent_meta = self.meta(&self.doctype)?;
            let parent_fieldname = parent_meta
                .meta
                .table_fields(false)
                .into_iter()
                .find(|df| df.options.as_deref() == Some(dt))
                .map(|df| df.fieldname.clone());
            let Some(pf) = parent_fieldname else {
                self.check_filter_field_permission(
                    &target_doctype,
                    &field,
                    parent_for_perm.as_deref(),
                )?;
                return self.kit.doctype(&target_doctype)?.get_item(&field);
            };
            let d = Dyn::child(&self.kit, dt, &field, &self.doctype, Some(pf), None)?;
            let parent = self.doctype.clone();
            self.check_filter_field_permission(&target_doctype, &field, Some(&parent))?;
            let (query, f) = self.apply_join(&d)?;
            self.query = query;
            return Ok(f);
        }
        let meta = if is_core(&self.doctype) {
            None
        } else {
            match self.meta(&self.doctype) {
                Ok(m) => Some(m),
                Err(e) if is_does_not_exist(py, &e) => None,
                Err(e) => return Err(e),
            }
        };
        if let Some(meta) = meta {
            let standard = DEFAULT_FIELDS.contains(&field.as_str())
                || OPTIONAL_FIELDS.contains(&field.as_str())
                || CHILD_TABLE_FIELDS.contains(&field.as_str());
            if doctype.is_none() && !standard && meta.meta.field(&field).is_none() {
                for df in meta.meta.table_fields(true) {
                    let options = df.options.clone().unwrap_or_default();
                    let child = match self.meta(&options) {
                        Ok(m) => m,
                        Err(e) if is_does_not_exist(py, &e) => continue,
                        Err(e) => return Err(e),
                    };
                    if child.meta.field(&field).is_some() {
                        let d = Dyn::child(
                            &self.kit,
                            &options,
                            &field,
                            &self.doctype,
                            Some(df.fieldname.clone()),
                            None,
                        )?;
                        let parent = self.doctype.clone();
                        self.check_filter_field_permission(&options, &field, Some(&parent))?;
                        let (query, f) = self.apply_join(&d)?;
                        self.query = query;
                        return Ok(f);
                    }
                }
            }
        }
        self.check_filter_field_permission(&target_doctype, &field, parent_for_perm.as_deref())?;
        self.kit.doctype(&target_doctype)?.get_item(&field)
    }

    /// `_parse_nested_filters` (query.py:820-866).
    fn parse_nested_filters(
        &mut self,
        nested: &Bound<'py, PyAny>,
    ) -> PyResult<Option<Bound<'py, PyAny>>> {
        let py = self.py();
        let _level = crate::recursion::enter(py)?;
        if !is_list_or_tuple(nested) {
            return Err(validation(
                py,
                &crate::utils::tr_s(py, "Nested filters must be provided as a list or tuple.")?,
            ));
        }
        let list = items(nested)?;
        if list.is_empty() {
            return Ok(None);
        }
        if !is_list_or_tuple(&list[0]) {
            return Err(validation(
                py,
                &fmt(
                    py,
                    "Invalid start for filter condition: {0}. Expected a list or tuple.",
                    &[list[0].clone()],
                )?,
            ));
        }
        let mut current = self.condition_to_criterion(&list[0])?;
        let mut idx = 1;
        while idx < list.len() {
            let op = &list[idx];
            let op_s: Option<String> = op.extract().ok();
            let op_l = op_s.as_ref().map(|o| o.to_lowercase());
            if !matches!(op_l.as_deref(), Some("and") | Some("or")) {
                return Err(validation(
                    py,
                    &fmt(
                        py,
                        "Expected 'and' or 'or' operator, found: {0}",
                        std::slice::from_ref(op),
                    )?,
                ));
            }
            idx += 1;
            if idx >= list.len() {
                return Err(validation(
                    py,
                    &fmt(
                        py,
                        "Filter condition missing after operator: {0}",
                        std::slice::from_ref(op),
                    )?,
                ));
            }
            let next = &list[idx];
            if !is_list_or_tuple(next) {
                return Err(validation(
                    py,
                    &fmt(
                        py,
                        "Invalid filter condition: {0}. Expected a list or tuple.",
                        std::slice::from_ref(next),
                    )?,
                ));
            }
            let next_c = self.condition_to_criterion(next)?;
            let none = py.None().into_bound(py);
            let left = current.unwrap_or_else(|| none.clone());
            let right = next_c.unwrap_or(none);
            current = Some(if op_l.as_deref() == Some("and") {
                left.bitand(right)?
            } else {
                left.bitor(right)?
            });
            idx += 1;
        }
        Ok(current)
    }

    /// `_condition_to_criterion` (query.py:868-914).
    fn condition_to_criterion(
        &mut self,
        condition: &Bound<'py, PyAny>,
    ) -> PyResult<Option<Bound<'py, PyAny>>> {
        let py = self.py();
        let _level = crate::recursion::enter(py)?;
        if !is_list_or_tuple(condition) {
            return Err(validation(
                py,
                &fmt(
                    py,
                    "Invalid condition type in nested filters: {0}",
                    &[condition.get_type().into_any()],
                )?,
            ));
        }
        let c = items(condition)?;
        if c.len() >= 2 && c[1].is_instance_of::<PyString>() && is_list_or_tuple(&c[0]) {
            return self.parse_nested_filters(condition);
        }
        let config = additional_filters(py)?;
        let is_op = |o: &Bound<'py, PyAny>| -> PyResult<bool> {
            if !o.is_instance_of::<PyString>() {
                return Ok(false);
            }
            let l = o.call_method0("lower")?;
            Ok(self.kit.op_map.contains(&l)? || config.contains(&l)?)
        };
        let (field, value, op, doctype) = if c.len() == 3 && is_op(&c[1])? {
            (c[0].clone(), c[2].clone(), c[1].extract::<String>()?, None)
        } else if c.len() == 4 && is_op(&c[2])? {
            (
                c[1].clone(),
                c[3].clone(),
                c[2].extract::<String>()?,
                c[0].extract::<Option<String>>()?,
            )
        } else if c.len() == 2 {
            (c[0].clone(), c[1].clone(), "=".to_string(), None)
        } else {
            return Err(validation(
                py,
                &fmt(
                    py,
                    "Invalid simple filter format: {0}",
                    std::slice::from_ref(condition),
                )?,
            ));
        };
        Ok(Some(self.build_criterion(
            &field,
            &value,
            &op,
            doctype.as_deref(),
        )?))
    }

    /// `_get_field_doctype` (query.py:1916-1924).
    fn get_field_doctype(&self, field: &Bound<'py, PyAny>, default: &str) -> PyResult<String> {
        let Some(table) = field.getattr_opt("table")?.filter(|t| !t.is_none()) else {
            return Ok(default.to_string());
        };
        let name = (|| -> PyResult<String> {
            let tn = table
                .getattr_opt("_table_name")?
                .filter(|t| t.is_truthy().unwrap_or(false));
            let text: String = match tn {
                Some(t) => t.extract()?,
                None => table.call_method0("get_sql")?.extract()?,
            };
            Ok(get_doctype_name(&text))
        })();
        match name {
            Err(e) if crate::may_swallow(self.py(), &e) => Ok(default.to_string()),
            other => other,
        }
    }

    /// `_get_is_set_empty_value` (query.py:1926-1933).
    fn get_is_set_empty_value(&self, doctype: &str, fieldname: &str) -> R<'py> {
        let py = self.py();
        let fieldtype = match default_df_type(fieldname) {
            Some(t) => Some(t.to_string()),
            None => match self.meta(doctype) {
                Ok(m) => m.meta.field(fieldname).map(|f| f.fieldtype.clone()),
                Err(e) if is_does_not_exist(py, &e) => return Ok(s(py, "")),
                Err(e) => return Err(e),
            },
        };
        let Some(ft) = fieldtype else {
            return Ok(s(py, ""));
        };
        Ok(match ft.as_str() {
            t if NUMERIC_FIELDTYPES.contains(&t) || t == "Rating" || t == "Duration" => {
                0i64.into_pyobject(py)?.into_any()
            }
            "Time" => s(py, "00:00:00"),
            "Date" | "Datetime" => py.None().into_bound(py),
            _ => s(py, ""),
        })
    }

    /// `_is_field_nullable` (query.py:1972-1995). Stock reads the meta only if it is already in
    /// the client cache (`doctype_meta::{doctype}`); Rust's equivalent is the loaded meta.
    fn is_field_nullable(&self, doctype: &str, fieldname: &str) -> PyResult<bool> {
        if matches!(fieldname, "name" | "modified" | "creation") {
            return Ok(false);
        }
        let Some(meta) = self.ctx.meta_if_loaded(doctype)? else {
            return Ok(true);
        };
        let Some(df) = meta.meta.field(fieldname) else {
            return Ok(true);
        };
        if matches!(
            df.fieldtype.as_str(),
            "Check" | "Float" | "Int" | "Currency" | "Percent"
        ) {
            return Ok(false);
        }
        Ok(!df.not_nullable)
    }

    /// `_get_ifnull_fallback` (query.py:1997-2050) as the value stock wraps: `''` is the empty
    /// string, a quoted literal its contents, a number an int.
    fn ifnull_fallback_value(&self, doctype: &str, fieldname: &str) -> R<'py> {
        let py = self.py();
        let fieldtype = match self.meta(doctype) {
            Err(e) if crate::may_swallow(py, &e) => return Ok(s(py, "")),
            Err(e) => return Err(e),
            Ok(m) => match m.meta.field(fieldname) {
                Some(df) => Some(df.fieldtype.clone()),
                None => default_df_type(fieldname).map(str::to_string),
            },
        };
        Ok(match fieldtype.as_deref() {
            Some("Date") | Some("Datetime") => s(py, "0001-01-01"),
            Some("Time") => s(py, "00:00:00"),
            Some("Float") | Some("Int") | Some("Currency") | Some("Percent") | Some("Check") => {
                0i64.into_pyobject(py)?.into_any()
            }
            _ => s(py, ""),
        })
    }

    /// `_should_apply_ifnull` (query.py:2052-2117).
    fn should_apply_ifnull(
        &self,
        doctype: &str,
        fieldname: &str,
        operator: &str,
        value: &Bound<'py, PyAny>,
    ) -> PyResult<bool> {
        if !self.db_query_compat {
            return Ok(false);
        }
        if !self.is_field_nullable(doctype, fieldname)? {
            return Ok(false);
        }
        if value.is_none() {
            return Ok(false);
        }
        let op = operator.to_lowercase();
        if op == "like" || op == "is" {
            return Ok(false);
        }
        if op == "=" && value.is_truthy()? {
            return Ok(false);
        }
        let df_type = self
            .meta(doctype)
            .ok()
            .and_then(|m| m.meta.field(fieldname).map(|f| f.fieldtype.clone()));
        let is_datetime = matches!(df_type.as_deref(), Some("Date") | Some("Datetime"));
        let standard = fieldname == "creation" || fieldname == "modified";
        if (op == ">" || op == ">=" || op == "between") && (is_datetime || standard) {
            return Ok(false);
        }
        if op == "in" {
            if is_list_or_tuple(value) {
                for v in items(value)? {
                    if v.is_none() || v.eq("")? {
                        return Ok(true);
                    }
                }
                return Ok(false);
            }
            return Ok(false);
        }
        Ok(true)
    }

    // ---- group by / order by (query.py:1330-1497) ---------------------------------------------

    fn apply_group_by(&mut self, group_by: &Bound<'py, PyAny>) -> PyResult<()> {
        let py = self.py();
        let Ok(text) = group_by.extract::<String>() else {
            return Err(throw_with(
                py,
                &crate::utils::tr_s(py, "Group By must be a string")?,
                Some(builtin_exc(py, "TypeError")?),
                None,
            ));
        };
        let mut parsed = Vec::new();
        for part in text.split(',') {
            let name = part.trim();
            if name.is_empty() {
                continue;
            }
            parsed.push(self.validate_and_parse_field_for_clause(name, "Group By")?);
        }
        self.query = self
            .query
            .call_method1("groupby", PyTuple::new(py, parsed)?)?;
        Ok(())
    }

    fn apply_order_by(&mut self, order_by: Option<&Bound<'py, PyAny>>) -> PyResult<()> {
        let py = self.py();
        let default = match order_by {
            None => true,
            Some(o) => !o.is_truthy()? || o.eq(crate::db::DEFAULT_ORDER_BY)?,
        };
        if default {
            return self.apply_default_order_by();
        }
        let order_by = order_by.expect("set");
        let Ok(text) = order_by.extract::<String>() else {
            return Err(throw_with(
                py,
                &crate::utils::tr_s(py, "Order By must be a string")?,
                Some(builtin_exc(py, "TypeError")?),
                None,
            ));
        };
        for declaration in text.split(',') {
            let decl = declaration.trim();
            if decl.is_empty() {
                continue;
            }
            let parts: Vec<&str> = decl.split_whitespace().collect();
            let mut direction = None;
            let mut field_name = decl.to_string();
            if parts.len() > 1 {
                let last = parts[parts.len() - 1].to_lowercase();
                if last == "asc" || last == "desc" {
                    direction = Some(last);
                    field_name = parts[..parts.len() - 1].join(" ");
                }
            }
            let asc = if self.db_query_compat {
                direction.as_deref() != Some("desc")
            } else {
                direction.as_deref() == Some("asc")
            };
            let f = self.validate_and_parse_field_for_clause(&field_name, "Order By")?;
            let k = kw(py, &[("order", self.kit.order(asc)?)])?;
            self.query = self.query.call_method("orderby", (f,), Some(&k))?;
        }
        Ok(())
    }

    fn apply_default_order_by(&mut self) -> PyResult<()> {
        let py = self.py();
        let (sort_field, sort_order) = self.get_doctype_sort_info()?;
        let mut specs = Vec::new();
        if sort_field.contains(',') {
            for spec in sort_field.split(',') {
                let parts: Vec<&str> = spec.trim().splitn(2, char::is_whitespace).collect();
                let parts: Vec<&str> = parts.into_iter().filter(|p| !p.is_empty()).collect();
                if parts.is_empty() {
                    continue;
                }
                let order = if parts.len() > 1 {
                    parts[1].trim().to_lowercase()
                } else {
                    sort_order.to_lowercase()
                };
                specs.push((parts[0].to_string(), order));
            }
        } else {
            specs.push((sort_field.clone(), sort_order.to_lowercase()));
        }
        for (name, order) in specs {
            let field = self.table.get_item(&name)?;
            let asc = if self.db_query_compat {
                order != "desc"
            } else {
                order == "asc"
            };
            let k = kw(py, &[("order", self.kit.order(asc)?)])?;
            self.query = self.query.call_method("orderby", (field,), Some(&k))?;
        }
        Ok(())
    }

    /// `get_doctype_sort_info` (frappe:frappe/database/utils.py:114-133).
    fn get_doctype_sort_info(&self) -> PyResult<(String, String)> {
        let py = self.py();
        if is_core(&self.doctype) {
            return Ok(("creation".into(), "DESC".into()));
        }
        let meta = match self.meta(&self.doctype) {
            Ok(m) => m,
            Err(e) if is_does_not_exist(py, &e) => return Ok(("creation".into(), "DESC".into())),
            Err(e) => return Err(e),
        };
        let get = |k: &str, d: &str| -> String {
            meta.meta
                .row
                .get(k)
                .and_then(|v| v.as_str())
                .filter(|v| !v.is_empty())
                .unwrap_or(d)
                .to_string()
        };
        Ok((get("sort_field", "creation"), get("sort_order", "DESC")))
    }

    /// `_validate_and_parse_field_for_clause` (query.py:1381-1444).
    fn validate_and_parse_field_for_clause(&mut self, field_name: &str, clause: &str) -> R<'py> {
        let py = self.py();
        if isdigit(field_name) {
            return Ok(s(py, field_name));
        }
        if self.function_aliases.contains(field_name) || self.field_aliases.contains(field_name) {
            return self.kit.field.call1((field_name,));
        }
        if field_name.contains('`') {
            if let Some((table, name)) = parse_backtick_field_notation(py, field_name)? {
                self.check_filter_field_permission(&table, &name, None)?;
                return self.kit.doctype(&table)?.get_item(name);
            }
            return Err(validation(
                py,
                &fmt(
                    py,
                    "{0} has invalid backtick notation: {1}",
                    &[s(py, clause), s(py, field_name)],
                )?,
            ));
        }
        let doctype = self.doctype.clone();
        if let Some(d) = self.parse_dynamic(field_name, &doctype, false)? {
            match &d {
                Dyn::Child {
                    doctype,
                    fieldname,
                    parent_doctype,
                    ..
                } => {
                    self.check_filter_field_permission(doctype, fieldname, Some(parent_doctype))?
                }
                Dyn::Link {
                    doctype: target,
                    fieldname,
                    link_fieldname,
                    ..
                } => {
                    let own = self.doctype.clone();
                    self.check_filter_field_permission(&own, link_fieldname, None)?;
                    self.check_filter_field_permission(target, fieldname, None)?;
                }
            }
            let (query, f) = self.apply_join(&d)?;
            self.query = query;
            return Ok(f);
        }
        if re_match(py, SIMPLE_FIELD_PATTERN, field_name, "")?.is_none() {
            return Err(validation(
                py,
                &fmt(
                    py,
                    "Invalid field format in {0}: {1}. Use 'field', 'link_field.field', or 'child_table.field'.",
                    &[s(py, clause), s(py, field_name)],
                )?,
            ));
        }
        let own = self.doctype.clone();
        self.check_filter_field_permission(&own, field_name, None)?;
        self.table.get_item(field_name)
    }

    /// `build_filter_conditions` (query.py:1888-1914), without permissions.
    fn build_filter_conditions(
        &mut self,
        filters: &Bound<'py, PyAny>,
        conditions: &Bound<'py, PyAny>,
    ) -> PyResult<()> {
        let py = self.py();
        if !filters.is_truthy()? {
            return Ok(());
        }
        let mut criteria = Vec::new();
        self.apply_filters(Some(filters), Some(&mut criteria))?;
        for c in criteria {
            for node in c.call_method0("nodes_")?.try_iter()? {
                let node = node?;
                if node.is_instance(&self.kit.value_wrapper)? {
                    let v = node.getattr("value")?;
                    if let Ok(text) = v.cast::<PyString>() {
                        node.setattr("value", text.to_str()?.replace('\\', "\\\\"))?;
                    }
                }
            }
            let k = kw(
                py,
                &[
                    (
                        "with_namespace",
                        true.into_pyobject(py)?.to_owned().into_any(),
                    ),
                    ("quote_char", s(py, "`")),
                ],
            )?;
            conditions.call_method1("append", (c.call_method("get_sql", (), Some(&k))?,))?;
        }
        Ok(())
    }

    fn save(&self) -> Saved {
        Saved {
            doctype: self.doctype.clone(),
            table: self.table.clone().unbind(),
            db_query_compat: self.db_query_compat,
            user: self.user.clone(),
            parent_doctype: self.parent_doctype.clone(),
            apply_permissions: self.apply_permissions,
            ignore_user_permissions: self.ignore_user_permissions,
            reference_doctype: self.reference_doctype.clone(),
            permission: self
                .permission
                .as_ref()
                .map(|(d, t)| (d.clone(), t.clone().unbind())),
            permitted_fields_cache: self
                .permitted_fields_cache
                .iter()
                .map(|(k, v)| (k.clone(), v.clone().unbind()))
                .collect(),
        }
    }
}

fn alias_or_none<'py>(py: Python<'py>, alias: &Option<String>) -> Bound<'py, PyAny> {
    match alias.as_ref().filter(|a| !a.is_empty()) {
        Some(a) => s(py, a),
        None => py.None().into_bound(py),
    }
}

fn is_does_not_exist(py: Python<'_>, e: &PyErr) -> bool {
    frappe_exc(py, "DoesNotExistError")
        .map(|c| e.value(py).is_instance(&c).unwrap_or(false))
        .unwrap_or(false)
}

fn is_function_dict(d: &Bound<'_, PyDict>) -> PyResult<bool> {
    let keys = dict_keys(d)?;
    Ok(keys.len() == 1 && FUNCTION_MAPPING.iter().any(|f| f.0 == keys[0]))
}

fn is_operator_dict(d: &Bound<'_, PyDict>) -> PyResult<bool> {
    let keys = dict_keys(d)?;
    Ok(keys.len() == 1 && OPERATOR_MAPPING.iter().any(|f| f.0 == keys[0]))
}

/// The keys of a function or operator dict other than `as`.
fn dict_keys(d: &Bound<'_, PyDict>) -> PyResult<Vec<String>> {
    let mut out = Vec::new();
    for k in d.keys() {
        let k: String = k.extract()?;
        if k.to_lowercase() != "as" {
            out.push(k);
        }
    }
    Ok(out)
}

/// `_validate_alias` (query.py:2625-2641).
fn validate_alias(py: Python<'_>, alias: &Bound<'_, PyAny>) -> PyResult<()> {
    let Ok(text) = alias.extract::<String>() else {
        return Err(validation(
            py,
            &crate::utils::tr_s(py, "Alias must be a string")?,
        ));
    };
    let text = text.trim();
    if text.is_empty() {
        return Err(validation(
            py,
            &crate::utils::tr_s(py, "Empty alias is not allowed")?,
        ));
    }
    if re_match(py, SIMPLE_FIELD_PATTERN, text, "")?.is_none() {
        return Err(validation(
            py,
            &fmt(
                py,
                "Invalid alias format: {0}. Alias must be a simple identifier.",
                &[s(py, text)],
            )?,
        ));
    }
    Ok(())
}

/// `_parse_backtick_field_notation` (query.py:1369-1379).
fn parse_backtick_field_notation(
    py: Python<'_>,
    field: &str,
) -> PyResult<Option<(String, String)>> {
    let m = re_match(py, BACKTICK_FIELD_PARSE_REGEX, field.trim(), "")?;
    if m.is_none() {
        return Ok(None);
    }
    Ok(Some((
        group(&m, 1)?.unwrap_or_default(),
        group(&m, 3)?.unwrap_or_default(),
    )))
}

/// `_validate_select_field` (query.py:2357-2382).
fn validate_select_field(py: Python<'_>, field: &str) -> PyResult<()> {
    if field == "*" || isdigit(field) {
        return Ok(());
    }
    if !re_match(py, FUNCTION_CALL_PATTERN, field, "ASCII")?.is_none() {
        return Err(validation(
            py,
            &fmt(
                py,
                "SQL functions are not allowed as strings in SELECT: {0}. Use dict syntax like {{'COUNT': '*'}} instead.",
                &[s(py, field)],
            )?,
        ));
    }
    if !re_match(py, ALLOWED_FIELD_PATTERN, field, "IGNORECASE")?.is_none() {
        return Ok(());
    }
    let msg = fmt(
        py,
        "Invalid field format for SELECT: {0}. Field names must be simple, backticked, table-qualified, aliased, or '*'.",
        &[s(py, field)],
    )?;
    Err(throw_with(
        py,
        &msg,
        Some(frappe_exc(py, "PermissionError")?),
        None,
    ))
}

/// `get_additional_filters_from_hooks` (frappe:frappe/boot.py:519-525).
fn additional_filters<'py>(py: Python<'py>) -> R<'py> {
    let f = frappe(py)?;
    let config = f.getattr("_dict")?.call0()?;
    let hooks = f.getattr("get_hooks")?.call1(("filters_config",))?;
    for hook in hooks.try_iter()? {
        let method = f.getattr("get_attr")?.call1((hook?,))?;
        config.call_method1("update", (method.call0()?,))?;
    }
    Ok(config)
}

/// `get_date_range` (frappe:frappe/model/db_query.py:1464-1482).
fn get_date_range<'py>(py: Python<'py>, operator: &str, value: &Bound<'py, PyAny>) -> R<'py> {
    let timespan = if operator != "timespan" {
        let period = match operator {
            "previous" => "last",
            _ => "next",
        };
        let v: String = value.extract()?;
        let span = match v.as_str() {
            "1 week" => "week",
            "1 month" => "month",
            "3 months" => "quarter",
            "6 months" => "6 months",
            "1 year" => "year",
            _ => return Err(pyo3::exceptions::PyKeyError::new_err(v)),
        };
        s(py, &format!("{period} {span}"))
    } else {
        value.clone()
    };
    py.module("frappe.utils.data")?
        .getattr("get_timespan_date_range")?
        .call1((timespan,))
}

/// `convert_type_for_between_filters` (frappe:frappe/utils/data.py:2264-2277).
fn convert_type_for_between_filters<'py>(
    py: Python<'py>,
    value: &Bound<'py, PyAny>,
    set_time: Bound<'py, PyAny>,
) -> R<'py> {
    let utils = py.module("frappe.utils")?;
    let dt = py.module("datetime")?;
    let mut value = value.clone();
    if let Ok(text) = value.extract::<String>() {
        value = if text.trim().contains(' ') {
            utils.getattr("get_datetime")?.call1((&value,))?
        } else {
            utils.getattr("getdate")?.call1((&value,))?
        };
    }
    if value.is_instance(&dt.getattr("datetime")?)? {
        return Ok(value);
    }
    if value.is_instance(&dt.getattr("date")?)? {
        return dt
            .getattr("datetime")?
            .call_method1("combine", (value, set_time));
    }
    Ok(value)
}

/// `get_nested_set_hierarchy_result` (query.py:2319-2349).
fn nested_set_hierarchy_result<'py>(
    py: Python<'py>,
    doctype: &str,
    name: Option<&str>,
    hierarchy: &str,
) -> R<'py> {
    let qb = frappe(py)?.getattr("qb")?;
    let table = qb.call_method1("DocType", (doctype,))?;
    let first = qb
        .call_method1("from_", (&table,))?
        .call_method1("select", ("lft", "rgt"))?
        .call_method1(
            "where",
            (table.getattr("name")?.rich_compare(name, CompareOp::Eq)?,),
        )?
        .run_query()?;
    let (lft, rgt) = if first.len()? > 0 {
        let row = first.get_item(0)?;
        (row.get_item(0)?, row.get_item(1)?)
    } else {
        (py.None().into_bound(py), py.None().into_bound(py))
    };
    let order = py.module("pypika.enums")?.getattr("Order")?;
    let pluck = kw(
        py,
        &[("pluck", true.into_pyobject(py)?.to_owned().into_any())],
    )?;
    let descendants = matches!(
        hierarchy,
        "descendants of" | "not descendants of" | "descendants of (inclusive)"
    );
    let q = qb
        .call_method1("from_", (&table,))?
        .call_method1("select", (table.getattr("name")?,))?;
    let result = if descendants {
        q.call_method1(
            "where",
            (table.getattr("lft")?.rich_compare(&lft, CompareOp::Gt)?,),
        )?
        .call_method1(
            "where",
            (table.getattr("rgt")?.rich_compare(&rgt, CompareOp::Lt)?,),
        )?
        .call_method(
            "orderby",
            (table.getattr("lft")?,),
            Some(&kw(py, &[("order", order.getattr("asc")?)])?),
        )?
        .run_query_with(Some(&pluck))?
    } else {
        q.call_method1(
            "where",
            (table.getattr("lft")?.rich_compare(&lft, CompareOp::Lt)?,),
        )?
        .call_method1(
            "where",
            (table.getattr("rgt")?.rich_compare(&rgt, CompareOp::Gt)?,),
        )?
        .call_method(
            "orderby",
            (table.getattr("lft")?,),
            Some(&kw(py, &[("order", order.getattr("desc")?)])?),
        )?
        .run_query_with(Some(&pluck))?
    };
    if hierarchy == "descendants of (inclusive)" {
        let extra = PyList::new(py, [name])?;
        return result.add(extra);
    }
    Ok(result)
}

#[pyfunction]
#[pyo3(name = "get_nested_set_hierarchy_result")]
fn py_nested_set_hierarchy_result<'py>(
    py: Python<'py>,
    doctype: &str,
    name: Option<&str>,
    hierarchy: &str,
) -> R<'py> {
    nested_set_hierarchy_result(py, doctype, name, hierarchy)
}

/// `frappe.is_table` (frappe:frappe/__init__.py:709-716): the client cache's `is_table` list,
/// filled through the engine.
pub(crate) fn is_table(py: Python<'_>, doctype: &str) -> PyResult<bool> {
    let tables = match crate::cache::get_shared(py, "is_table")? {
        Some(t) => t,
        None => {
            let filters = PyDict::new(py);
            filters.set_item("istable", 1)?;
            let t = get_values(
                py,
                Values {
                    doctype: "DocType".into(),
                    filters: Some(filters.into_any()),
                    fieldname: s(py, "name"),
                    order_by: None,
                    pluck: true,
                    ..Values::default_for(py)
                },
            )?;
            crate::cache::set_shared(py, "is_table", &t)?;
            t
        }
    };
    tables.contains(doctype)
}

#[pyfunction]
#[pyo3(name = "is_table")]
fn py_is_table(py: Python<'_>, doctype: &str) -> PyResult<bool> {
    is_table(py, doctype)
}

// ---- ChildQuery (query.py:2298-2316) -----------------------------------------------------------

struct ChildInner {
    fieldname: String,
    parent_doctype: String,
    doctype: String,
}

/// `ChildQuery`: a table field's rows, fetched after the parent query (utils.py:200-214).
#[pyclass(module = "frappe.database.query", frozen)]
pub(crate) struct ChildQuery {
    inner: Option<ChildInner>,
    fields: Py<PyList>,
}

impl ChildQuery {
    fn make(
        py: Python<'_>,
        fieldname: &str,
        fields: Bound<'_, PyList>,
        parent: &str,
    ) -> PyResult<Self> {
        let ctx = Ctx::new(py)?;
        let meta = ctx.meta(parent)?;
        let Some(field) = meta.meta.field(fieldname) else {
            return Err(PyAttributeError::new_err(
                "'NoneType' object has no attribute 'fieldtype'",
            ));
        };
        let inner = TABLE_FIELDTYPES
            .contains(&field.fieldtype.as_str())
            .then(|| ChildInner {
                fieldname: fieldname.to_string(),
                parent_doctype: parent.to_string(),
                doctype: field.options.clone().unwrap_or_default(),
            });
        Ok(ChildQuery {
            inner,
            fields: fields.unbind(),
        })
    }

    fn inner(&self, attr: &str) -> PyResult<&ChildInner> {
        self.inner.as_ref().ok_or_else(|| {
            PyAttributeError::new_err(format!("'ChildQuery' object has no attribute '{attr}'"))
        })
    }
}

#[pymethods]
impl ChildQuery {
    #[getter]
    fn fieldname(&self) -> PyResult<String> {
        Ok(self.inner("fieldname")?.fieldname.clone())
    }

    #[getter]
    fn parent_doctype(&self) -> PyResult<String> {
        Ok(self.inner("parent_doctype")?.parent_doctype.clone())
    }

    #[getter]
    fn doctype(&self) -> PyResult<String> {
        Ok(self.inner("doctype")?.doctype.clone())
    }

    #[getter]
    fn fields(&self, py: Python<'_>) -> PyResult<Py<PyList>> {
        self.inner("fields")?;
        Ok(self.fields.clone_ref(py))
    }

    #[pyo3(signature = (parent_names=None))]
    fn get_query<'py>(&self, py: Python<'py>, parent_names: Option<Bound<'py, PyAny>>) -> R<'py> {
        let inner = self.inner("doctype")?;
        let filters = PyDict::new(py);
        filters.set_item("parenttype", &inner.parent_doctype)?;
        filters.set_item("parentfield", &inner.fieldname)?;
        filters.set_item(
            "parent",
            PyList::new(
                py,
                [
                    s(py, "in"),
                    parent_names.unwrap_or_else(|| py.None().into_bound(py)),
                ],
            )?,
        )?;
        let fields = PyList::new(py, self.fields.bind(py).iter())?;
        fields.append("parent")?;
        fields.append("parentfield")?;
        frappe(py)?.getattr("qb")?.call_method(
            "get_query",
            (&inner.doctype,),
            Some(&kw(
                py,
                &[
                    ("fields", fields.into_any()),
                    ("filters", filters.into_any()),
                    ("order_by", s(py, "idx asc")),
                ],
            )?),
        )
    }
}

/// `execute_child_queries` (frappe:frappe/query_builder/utils.py:200-214).
pub(crate) fn execute_child_queries<'py>(
    py: Python<'py>,
    queries: &Bound<'py, PyAny>,
    result: &Bound<'py, PyAny>,
) -> PyResult<()> {
    let first = result.get_item(0)?;
    if !first.is_instance_of::<PyDict>() || !first.getattr("name")?.is_truthy()? {
        return Ok(());
    }
    let rows = items(result)?;
    let names = rows
        .iter()
        .map(|r| r.getattr("name"))
        .collect::<PyResult<Vec<_>>>()?;
    let names = PyList::new(py, names)?;
    let as_dict = kw(py, &[("as_dict", 1i64.into_pyobject(py)?.into_any())])?;
    for cq in queries.try_iter()? {
        let cq = cq?;
        let data = items(
            &cq.call_method1("get_query", (&names,))?
                .run_query_with(Some(&as_dict))?,
        )?;
        let fieldname = cq.getattr("fieldname")?;
        let fields = cq.getattr("fields")?;
        for row in &rows {
            let list = PyList::empty(py);
            row.set_item(&fieldname, &list)?;
            let row_name = row.getattr("name")?.str()?;
            for d in &data {
                if d.getattr("parent")?.str()?.as_any().eq(row_name.as_any())?
                    && d.getattr("parentfield")?.eq(&fieldname)?
                {
                    if !fields.contains("parent")? {
                        d.del_item("parent")?;
                    }
                    if !fields.contains("parentfield")? {
                        d.del_item("parentfield")?;
                    }
                    list.append(d)?;
                }
            }
        }
    }
    Ok(())
}

// ---- Engine ------------------------------------------------------------------------------------

/// `frappe.database.query.Engine`.
/// `table`, `doctype` and `query` are instance attributes, as stock's are.
#[pyclass(module = "frappe.database.query", frozen, subclass, dict)]
pub(crate) struct Engine {
    saved: Mutex<Option<Saved>>,
}

impl Engine {
    fn saved<'py, T>(
        &self,
        py: Python<'py>,
        f: impl FnOnce(&Saved) -> T,
        attr: &str,
    ) -> PyResult<T> {
        let _ = py;
        let guard = self.saved.lock().unwrap_or_else(|p| p.into_inner());
        guard.as_ref().map(f).ok_or_else(|| {
            PyAttributeError::new_err(format!("'Engine' object has no attribute '{attr}'"))
        })
    }
}

#[pymethods]
impl Engine {
    #[new]
    fn new() -> Self {
        Engine {
            saved: Mutex::new(None),
        }
    }

    #[pyo3(signature = (table, fields=None, filters=None, order_by=None, group_by=None, limit=None,
        offset=None, distinct=None, for_update=None, update=None, into=None, delete=None, *,
        validate_filters=None, skip_locked=None, wait=None, ignore_permissions=OrderArg::Default,
        ignore_user_permissions=None, user=None, parent_doctype=None, reference_doctype=None,
        or_filters=None, db_query_compat=None))]
    #[pyo3(name = "get_query")]
    #[allow(clippy::too_many_arguments)]
    fn run_get_query<'py>(
        slf: &Bound<'py, Self>,
        py: Python<'py>,
        table: Bound<'py, PyAny>,
        fields: Option<Bound<'py, PyAny>>,
        filters: Option<Bound<'py, PyAny>>,
        order_by: Option<Bound<'py, PyAny>>,
        group_by: Option<Bound<'py, PyAny>>,
        limit: Option<Bound<'py, PyAny>>,
        offset: Option<Bound<'py, PyAny>>,
        distinct: Option<Bound<'py, PyAny>>,
        for_update: Option<Bound<'py, PyAny>>,
        update: Option<Bound<'py, PyAny>>,
        into: Option<Bound<'py, PyAny>>,
        delete: Option<Bound<'py, PyAny>>,
        validate_filters: Option<Bound<'py, PyAny>>,
        skip_locked: Option<Bound<'py, PyAny>>,
        wait: Option<Bound<'py, PyAny>>,
        ignore_permissions: OrderArg,
        ignore_user_permissions: Option<Bound<'py, PyAny>>,
        user: Option<String>,
        parent_doctype: Option<String>,
        reference_doctype: Option<String>,
        or_filters: Option<Bound<'py, PyAny>>,
        db_query_compat: Option<Bound<'py, PyAny>>,
    ) -> R<'py> {
        let _ = validate_filters;
        // `apply_permissions = not ignore_permissions` (query.py:297): the default is True, and an
        // explicit None applies permissions (get_filters_cond's default, reportview.py:1035).
        let ignore_permissions = match ignore_permissions {
            OrderArg::Default => true,
            OrderArg::Given(v) => v.bind(py).is_truthy()?,
        };
        let a = Args {
            table,
            fields,
            filters,
            order_by,
            group_by,
            limit,
            offset,
            distinct: flag(&distinct, false)?,
            for_update: flag(&for_update, false)?,
            update: flag(&update, false)?,
            into: flag(&into, false)?,
            delete: flag(&delete, false)?,
            skip_locked: flag(&skip_locked, false)?,
            wait: flag(&wait, true)?,
            ignore_permissions,
            ignore_user_permissions: flag(&ignore_user_permissions, false)?,
            user,
            parent_doctype,
            reference_doctype,
            or_filters,
            db_query_compat: flag(&db_query_compat, false)?,
        };
        let run = build(py, a)?;
        let query = run.query.clone();
        slf.setattr("doctype", &run.doctype)?;
        slf.setattr("table", &run.table)?;
        slf.setattr("query", &query)?;
        *slf.get().saved.lock().unwrap_or_else(|p| p.into_inner()) = Some(run.save());
        Ok(query)
    }

    /// `get_user_permission_conditions(doctype, table)` (query.py:1599-1646): a list of PyPika
    /// criteria.
    #[pyo3(signature = (doctype=None, table=None))]
    fn get_user_permission_conditions<'py>(
        slf: &Bound<'py, Self>,
        py: Python<'py>,
        doctype: Option<String>,
        table: Option<Bound<'py, PyAny>>,
    ) -> R<'py> {
        let ctx = Ctx::new(py)?;
        let this = slf.get();
        let (user, ignore, reference, own, permission) = this.saved(
            py,
            |s| {
                (
                    s.user.clone(),
                    s.ignore_user_permissions,
                    s.reference_doctype.clone(),
                    s.doctype.clone(),
                    s.permission
                        .as_ref()
                        .map(|(d, t)| (d.clone(), t.clone_ref(py))),
                )
            },
            "user",
        )?;
        let need_default = doctype.as_deref().is_none_or(str::is_empty) || table.is_none();
        let fallback = if need_default {
            match permission {
                Some(p) => Some(p),
                None => return Err(crate::engine_perm::no_attr("permission_doctype")),
            }
        } else {
            None
        };
        let doctype = match doctype.filter(|d| !d.is_empty()) {
            Some(d) => d,
            None => fallback.as_ref().expect("checked").0.clone(),
        };
        let table = match table.filter(|t| t.is_truthy().unwrap_or(false)) {
            Some(t) => t,
            None => fallback.as_ref().expect("checked").1.bind(py).clone(),
        };
        let query = slf.getattr("query")?;
        let scope = crate::engine_perm::Scope {
            ctx: &ctx,
            user: &user,
            ignore_user_permissions: ignore,
            reference_doctype: reference.as_deref(),
            doctype: &own,
            query: Some(&query),
        };
        Ok(PyList::new(py, scope.user_permission_conditions(&doctype, &table)?)?.into_any())
    }

    /// `build_match_conditions(as_condition)` (query.py:1843-1886).
    #[pyo3(signature = (as_condition=true))]
    fn build_match_conditions<'py>(
        slf: &Bound<'py, Self>,
        py: Python<'py>,
        as_condition: bool,
    ) -> R<'py> {
        let ctx = Ctx::new(py)?;
        let (user, ignore, reference, own) = slf.get().saved(
            py,
            |s| {
                (
                    s.user.clone(),
                    s.ignore_user_permissions,
                    s.reference_doctype.clone(),
                    s.doctype.clone(),
                )
            },
            "user",
        )?;
        let table = slf.getattr("table")?;
        let query = slf.getattr("query")?;
        let scope = crate::engine_perm::Scope {
            ctx: &ctx,
            user: &user,
            ignore_user_permissions: ignore,
            reference_doctype: reference.as_deref(),
            doctype: &own,
            query: Some(&query),
        };
        scope.build_match_conditions(&table, as_condition)
    }

    /// `build_filter_conditions(filters, conditions, ignore_permissions)` (query.py:1888-1914).
    #[pyo3(signature = (filters, conditions, ignore_permissions=None))]
    fn build_filter_conditions<'py>(
        &self,
        py: Python<'py>,
        filters: Bound<'py, PyAny>,
        conditions: Bound<'py, PyAny>,
        ignore_permissions: Option<bool>,
    ) -> PyResult<()> {
        if !filters.is_truthy()? {
            return Ok(());
        }
        let saved = self.saved(
            py,
            |s| {
                (
                    s.doctype.clone(),
                    s.table.clone_ref(py),
                    s.db_query_compat,
                    s.user.clone(),
                    s.parent_doctype.clone(),
                    s.apply_permissions,
                    s.ignore_user_permissions,
                    s.reference_doctype.clone(),
                    s.permission
                        .as_ref()
                        .map(|(d, t)| (d.clone(), t.clone_ref(py))),
                    s.permitted_fields_cache
                        .iter()
                        .map(|(k, v)| (k.clone(), v.clone_ref(py)))
                        .collect::<Vec<_>>(),
                )
            },
            "doctype",
        )?;
        let (doctype, table, compat, user, parent, apply, ignore_up, reference, permission, cache) =
            saved;
        // A run over the engine's table without permissions (no reads), then the engine's state.
        let mut a = Args::new(table.into_bound(py));
        a.db_query_compat = compat;
        a.user = Some(user);
        let mut run = build(py, a)?;
        run.doctype = doctype;
        run.parent_doctype = parent;
        run.ignore_user_permissions = ignore_up;
        run.reference_doctype = reference;
        run.permission = permission.map(|(d, t)| (d, t.into_bound(py)));
        run.permitted_fields_cache = cache
            .into_iter()
            .map(|(k, v)| (k, v.into_bound(py)))
            .collect();
        run.apply_permissions = match ignore_permissions {
            Some(i) => !i,
            None => apply,
        };
        let out = run.build_filter_conditions(&filters, &conditions);
        // The cache is the engine's (query.py:299).
        let mut guard = self.saved.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(s) = guard.as_mut() {
            for (k, v) in &run.permitted_fields_cache {
                s.permitted_fields_cache
                    .entry(k.clone())
                    .or_insert_with(|| v.clone().unbind());
            }
        }
        out
    }
}

// ---- frappe.db reads and writes through the engine (database.py:538-1530) ----------------------

/// An `order_by` argument whose default is `DefaultOrderBy` while an explicit `None` stays
/// `None` (database.py:546, 624).
pub(crate) enum OrderArg {
    Default,
    Given(Py<PyAny>),
}

impl<'a, 'py> FromPyObject<'a, 'py> for OrderArg {
    type Error = PyErr;

    fn extract(obj: pyo3::Borrowed<'a, 'py, PyAny>) -> Result<Self, Self::Error> {
        Ok(OrderArg::Given(obj.to_owned().unbind()))
    }
}

/// A flag argument read as Python truth, as stock's `if x:` does.
#[derive(Clone, Copy)]
pub(crate) struct Truth(pub bool);

impl<'a, 'py> FromPyObject<'a, 'py> for Truth {
    type Error = PyErr;

    fn extract(obj: pyo3::Borrowed<'a, 'py, PyAny>) -> Result<Self, Self::Error> {
        Ok(Truth(obj.is_truthy()?))
    }
}

impl OrderArg {
    pub(crate) fn resolve<'py>(self, py: Python<'py>) -> Option<Bound<'py, PyAny>> {
        match self {
            OrderArg::Default => Some(s(py, crate::db::DEFAULT_ORDER_BY)),
            OrderArg::Given(o) if o.is_none(py) => None,
            OrderArg::Given(o) => Some(o.into_bound(py)),
        }
    }
}

/// `get_values`' arguments (database.py:616-640).
pub(crate) struct Values<'py> {
    pub doctype: String,
    /// The table itself, when the caller passed `frappe.qb.DocType(...)` for the DocType's name.
    pub table: Option<Bound<'py, PyAny>>,
    pub filters: Option<Bound<'py, PyAny>>,
    pub fieldname: Bound<'py, PyAny>,
    pub ignore: bool,
    pub as_dict: bool,
    pub debug: bool,
    pub order_by: Option<Bound<'py, PyAny>>,
    pub update: Option<Bound<'py, PyAny>>,
    pub cache: bool,
    pub for_update: bool,
    pub run: bool,
    pub pluck: bool,
    pub distinct: bool,
    pub limit: Option<Bound<'py, PyAny>>,
    pub skip_locked: bool,
    pub wait: bool,
}

/// The `doctype` argument of `get_value` and `get_values`: a name, or a PyPika table, which stock
/// hands to `frappe.qb.get_query(table=doctype)` (frappe:frappe/database/database.py:668, 686).
pub(crate) struct TableArg<'py> {
    pub name: String,
    pub table: Option<Bound<'py, PyAny>>,
}

impl<'a, 'py> FromPyObject<'a, 'py> for TableArg<'py> {
    type Error = PyErr;

    fn extract(ob: pyo3::Borrowed<'a, 'py, PyAny>) -> PyResult<Self> {
        let py = ob.py();
        if !ob.is_instance_of::<PyString>()
            && ob.is_instance(&py.module("pypika")?.getattr("Table")?)?
        {
            let sql: String = ob.call_method0("get_sql")?.extract()?;
            return Ok(TableArg {
                name: get_doctype_name(&sql),
                table: Some(ob.to_owned()),
            });
        }
        Ok(TableArg {
            name: table_name(&ob)?,
            table: None,
        })
    }
}

/// A DocType's name; anything else fails in `TABLE_NAME_PATTERN.match`
/// (frappe:frappe/query_builder/builder.py:68-73).
fn table_name(doctype: &Bound<'_, PyAny>) -> PyResult<String> {
    if !doctype.is_instance_of::<PyString>() {
        return Err(PyTypeError::new_err(format!(
            "expected string or bytes-like object, got '{}'",
            doctype.get_type().name()?
        )));
    }
    doctype.extract()
}

impl<'py> Values<'py> {
    /// What stock calls `doctype`: the table when one was passed, else the name.
    fn source(&self, py: Python<'py>) -> Bound<'py, PyAny> {
        match &self.table {
            Some(t) => t.clone(),
            None => s(py, &self.doctype),
        }
    }

    pub(crate) fn default_for(py: Python<'py>) -> Self {
        Values {
            doctype: String::new(),
            table: None,
            filters: None,
            fieldname: s(py, "name"),
            ignore: false,
            as_dict: false,
            debug: false,
            order_by: Some(s(py, crate::db::DEFAULT_ORDER_BY)),
            update: None,
            cache: false,
            for_update: false,
            run: true,
            pluck: false,
            distinct: false,
            limit: None,
            skip_locked: false,
            wait: true,
        }
    }
}

fn b<'py>(py: Python<'py>, v: bool) -> Bound<'py, PyAny> {
    v.into_pyobject(py).expect("bool").to_owned().into_any()
}

fn run_kwargs<'py>(
    py: Python<'py>,
    pairs: &[(&str, Bound<'py, PyAny>)],
) -> PyResult<Bound<'py, PyDict>> {
    kw(py, pairs)
}

/// `get_values` (database.py:616-729).
pub(crate) fn get_values<'py>(py: Python<'py>, mut v: Values<'py>) -> R<'py> {
    let db = crate::current_db(py)?;
    let value_cache = db.getattr("value_cache")?;
    if v.fieldname.is_instance_of::<PyList>() {
        v.fieldname = PyTuple::new(py, items(&v.fieldname)?)?.into_any();
    }
    let str_filters = v
        .filters
        .as_ref()
        .filter(|f| f.is_instance_of::<PyString>())
        .cloned();
    if v.cache {
        if let Some(f) = &str_filters {
            let slot = value_cache.get_item(v.source(py))?.get_item(f)?;
            if slot.contains(&v.fieldname)? {
                return slot.get_item(&v.fieldname);
            }
        }
    }
    if v.distinct {
        v.order_by = None;
    }
    let out;
    let filters_list = v
        .filters
        .as_ref()
        .filter(|f| f.is_instance_of::<PyList>())
        .cloned();
    if let Some(list) = filters_list {
        let kept = items(&list)?
            .into_iter()
            .filter(|f| !f.is_none())
            .collect::<Vec<_>>();
        if !kept.is_empty() {
            let mut a = Args::new(v.source(py));
            a.fields = Some(v.fieldname.clone());
            a.filters = Some(PyList::new(py, kept)?.into_any());
            a.order_by = v.order_by.clone();
            a.distinct = v.distinct;
            a.limit = v.limit.clone();
            a.for_update = v.for_update;
            a.skip_locked = v.skip_locked;
            a.wait = true;
            let q = get_query(py, a)?;
            out = q.run_query_with(Some(&run_kwargs(
                py,
                &[
                    ("debug", b(py, v.debug)),
                    ("run", b(py, v.run)),
                    ("as_dict", b(py, v.as_dict)),
                    ("pluck", b(py, v.pluck)),
                ],
            )?))?;
        } else {
            out = PyDict::new(py).into_any();
        }
    } else {
        let filters = v.filters.clone();
        let is_doctype_name = match &filters {
            Some(f) => v.table.is_none() && f.eq(&v.doctype)?,
            None => false,
        };
        let present = filters.as_ref().is_some_and(|f| !f.is_none());
        if present && (!is_doctype_name || v.doctype == "DocType") {
            let attempt = (|| -> R<'py> {
                let mut order_by = v.order_by.clone();
                if let Some(o) = &order_by {
                    if o.is_truthy()? && o.eq(crate::db::DEFAULT_ORDER_BY)? {
                        order_by = Some(s(py, "creation"));
                    }
                }
                let mut a = Args::new(v.source(py));
                a.filters = filters.clone();
                a.order_by = order_by;
                a.for_update = v.for_update;
                a.skip_locked = v.skip_locked;
                a.wait = v.wait;
                a.fields = Some(v.fieldname.clone());
                a.distinct = v.distinct;
                a.limit = v.limit.clone();
                let q = get_query(py, a)?;
                let mut as_dict = v.as_dict;
                if v.fieldname.eq("*")? && v.fieldname.is_instance_of::<PyString>() {
                    as_dict = true;
                }
                q.run_query_with(Some(&run_kwargs(
                    py,
                    &[
                        ("as_dict", b(py, as_dict)),
                        ("debug", b(py, v.debug)),
                        (
                            "update",
                            v.update.clone().unwrap_or_else(|| py.None().into_bound(py)),
                        ),
                        ("run", b(py, v.run)),
                        ("pluck", b(py, v.pluck)),
                    ],
                )?))
            })();
            out = match attempt {
                Ok(o) => o,
                Err(e) => {
                    if v.ignore && ignorable(py, db.as_any(), &e)? {
                        py.None().into_bound(py)
                    } else {
                        return Err(e);
                    }
                }
            };
        } else if v.table.is_some() {
            return Err(crate::db::not_built(
                "frappe.db.get_values of a table without filters",
            ));
        } else if is_single_doctype(py, &v.doctype)? {
            let fields = if v.fieldname.is_instance_of::<PyString>() && !v.fieldname.eq("*")? {
                PyList::new(py, [v.fieldname.clone()])?.into_any()
            } else {
                v.fieldname.clone()
            };
            out = get_values_from_single(
                py,
                &fields,
                filters.as_ref(),
                &v.doctype,
                v.as_dict,
                v.debug,
                v.update.as_ref(),
                v.run,
                v.pluck,
                v.distinct,
            )?;
        } else {
            return Ok(py.None().into_bound(py));
        }
    }
    if v.cache {
        if let Some(f) = &str_filters {
            value_cache
                .get_item(v.source(py))?
                .get_item(f)?
                .set_item(&v.fieldname, &out)?;
        }
    }
    Ok(out)
}

/// The `ignore=True` errors of `get_values` (database.py:697-704).
fn ignorable<'py>(py: Python<'py>, db: &Bound<'py, PyAny>, e: &PyErr) -> PyResult<bool> {
    let value = e.value(py);
    if db
        .call_method1("is_missing_column", (value,))?
        .is_truthy()?
        || db.call_method1("is_table_missing", (value,))?.is_truthy()?
    {
        return Ok(true);
    }
    Ok(value.str()?.to_str()?.starts_with("Invalid DocType"))
}

/// `is_single_doctype` (frappe:frappe/model/utils/__init__.py:153-162).
pub(crate) fn is_single_doctype(py: Python<'_>, doctype: &str) -> PyResult<bool> {
    if DOCTYPES_FOR_DOCTYPE.contains(&doctype) {
        return Ok(false);
    }
    let flags = frappe(py)?.getattr("flags")?;
    if flags.getattr("in_install")?.is_truthy()? || flags.getattr("in_migrate")?.is_truthy()? {
        let mut v = Values::default_for(py);
        v.doctype = "DocType".into();
        v.filters = Some(s(py, doctype));
        v.fieldname = s(py, "issingle");
        return get_value(py, v)?.is_truthy();
    }
    Ok(Ctx::new(py)?.meta(doctype)?.meta.issingle)
}

/// `get_value` (database.py:538-614).
pub(crate) fn get_value<'py>(py: Python<'py>, mut v: Values<'py>) -> R<'py> {
    v.limit = Some(1i64.into_pyobject(py)?.into_any());
    let run = v.run;
    let as_dict = v.as_dict;
    let result = get_values(py, v)?;
    if !run {
        return Ok(result);
    }
    if !result.is_truthy()? {
        return Ok(py.None().into_bound(py));
    }
    let row = result.get_item(0)?;
    if as_dict || row.len()? > 1 {
        return Ok(row);
    }
    row.get_item(0)
}

/// `get_values_from_single` (database.py:731-799).
#[allow(clippy::too_many_arguments)]
pub(crate) fn get_values_from_single<'py>(
    py: Python<'py>,
    fields: &Bound<'py, PyAny>,
    filters: Option<&Bound<'py, PyAny>>,
    doctype: &str,
    as_dict: bool,
    debug: bool,
    update: Option<&Bound<'py, PyAny>>,
    run: bool,
    pluck: bool,
    distinct: bool,
) -> R<'py> {
    let ctx = Ctx::new(py)?;
    let meta = ctx.meta(doctype)?;
    let cast = py.module("frappe.utils")?.getattr("cast")?;
    let filters_dict = filters.filter(|f| f.is_instance_of::<PyDict>());
    if fields.eq("*")? || filters_dict.is_some() {
        let values = get_singles_dict(py, doctype, false, false, true)?;
        if let Some(f) = filters_dict {
            for (k, val) in f.cast::<PyDict>()?.iter() {
                if !values.call_method1("get", (k,))?.eq(&val)? {
                    return Ok(PyList::empty(py).into_any());
                }
            }
        }
        if as_dict {
            return Ok(if values.is_truthy()? {
                PyList::new(py, [values])?.into_any()
            } else {
                PyList::empty(py).into_any()
            });
        }
        if fields.is_instance_of::<PyList>() {
            let row = items(fields)?
                .iter()
                .map(|f| values.call_method1("get", (f,)))
                .collect::<PyResult<Vec<_>>>()?;
            return Ok(PyList::new(py, [PyList::new(py, row)?])?.into_any());
        }
        return Ok(py.None().into_bound(py));
    }
    let filters = PyDict::new(py);
    filters.set_item(
        "field",
        PyTuple::new(
            py,
            [s(py, "in"), PyTuple::new(py, items(fields)?)?.into_any()],
        )?,
    )?;
    filters.set_item("doctype", doctype)?;
    let mut a = Args::new(s(py, "Singles"));
    a.filters = Some(filters.into_any());
    a.fields = Some(PyList::new(py, ["field", "value"])?.into_any());
    a.distinct = distinct;
    let r = get_query(py, a)?.run_query_with(Some(&kw(
        py,
        &[
            ("pluck", b(py, pluck)),
            ("debug", b(py, debug)),
            ("as_dict", b(py, false)),
        ],
    )?))?;
    if !run {
        return Ok(r);
    }
    if !r.is_truthy()? {
        return Ok(PyList::empty(py).into_any());
    }
    let r = frappe(py)?.getattr("_dict")?.call1((r,))?;
    for (k, val) in items(&r.call_method0("items")?)?
        .into_iter()
        .map(|p| (p.get_item(0).expect("pair"), p.get_item(1).expect("pair")))
    {
        let name: String = k.extract()?;
        let ft = meta
            .meta
            .field(&name)
            .map(|f| f.fieldtype.clone())
            .or_else(|| default_df_type(&name).map(str::to_string));
        if let Some(ft) = ft {
            r.set_item(&k, cast.call1((ft, val))?)?;
        }
    }
    if let Some(u) = update {
        r.call_method1("update", (u,))?;
    }
    if !as_dict {
        let row = items(fields)?
            .iter()
            .map(|f| r.call_method1("get", (f,)))
            .collect::<PyResult<Vec<_>>>()?;
        return Ok(PyList::new(py, [PyList::new(py, row)?])?.into_any());
    }
    Ok(PyList::new(py, [r])?.into_any())
}

/// `get_singles_dict` (database.py:801-839).
pub(crate) fn get_singles_dict<'py>(
    py: Python<'py>,
    doctype: &str,
    debug: bool,
    for_update: bool,
    cast: bool,
) -> R<'py> {
    let filters = PyDict::new(py);
    filters.set_item("doctype", doctype)?;
    let mut a = Args::new(s(py, "Singles"));
    a.filters = Some(filters.into_any());
    a.fields = Some(PyList::new(py, ["field", "value"])?.into_any());
    a.for_update = for_update;
    let rows = get_query(py, a)?.run_query_with(Some(&kw(py, &[("debug", b(py, debug))])?))?;
    let dict = frappe(py)?.getattr("_dict")?;
    if !cast {
        return dict.call1((rows,));
    }
    let meta = match Ctx::new(py)?.meta(doctype) {
        Ok(m) => m,
        Err(e) if is_does_not_exist(py, &e) => return dict.call1((rows,)),
        Err(e) => return Err(e),
    };
    let cast_fn = py.module("frappe.utils")?.getattr("cast")?;
    let out = dict.call0()?;
    for row in rows.try_iter()? {
        let row = row?;
        let k = row.get_item(0)?;
        let v = row.get_item(1)?;
        let name: String = k.extract()?;
        let value = match meta.meta.field(&name) {
            Some(df) => cast_fn.call1((df.fieldtype.as_str(), v))?,
            None => v,
        };
        out.set_item(k, value)?;
    }
    Ok(out)
}

/// `get_single_value` (database.py:897-947).
pub(crate) fn get_single_value<'py>(
    py: Python<'py>,
    doctype: &str,
    fieldname: &str,
    cache: bool,
    debug: bool,
    for_update: bool,
    run: bool,
) -> R<'py> {
    let db = crate::current_db(py)?;
    let value_cache = db.getattr("value_cache")?.get_item(doctype)?;
    if cache && !for_update && run && value_cache.contains(fieldname)? {
        return value_cache.get_item(fieldname);
    }
    let filters = PyDict::new(py);
    filters.set_item("doctype", doctype)?;
    filters.set_item("field", fieldname)?;
    let mut a = Args::new(s(py, "Singles"));
    a.filters = Some(filters.into_any());
    a.fields = Some(s(py, "value"));
    a.for_update = for_update;
    let val = get_query(py, a)?.run_query_with(Some(&kw(
        py,
        &[("debug", b(py, debug)), ("run", b(py, run))],
    )?))?;
    if !run {
        return Ok(val);
    }
    let val = if val.is_truthy()? {
        val.get_item(0)?.get_item(0)?
    } else {
        py.None().into_bound(py)
    };
    let meta = Ctx::new(py)?.meta(doctype)?;
    let ft = meta
        .meta
        .field(fieldname)
        .map(|f| f.fieldtype.clone())
        .or_else(|| default_df_type(fieldname).map(str::to_string));
    let Some(ft) = ft else {
        let f = frappe(py)?;
        let msg = fmt(
            py,
            "Field {0} does not exist on {1}",
            &[
                s(py, &bold(fieldname)),
                s(py, &bold(doctype)),
                db.getattr("InvalidColumnName")?,
            ],
        )?;
        f.getattr("throw")?.call1((msg,))?;
        unreachable!("frappe.throw returned");
    };
    let val = py
        .module("frappe.utils")?
        .getattr("cast")?
        .call1((ft, val))?;
    if cache && !for_update && run {
        value_cache.set_item(fieldname, &val)?;
    }
    Ok(val)
}

/// `_get_update_dict` (database.py:848-860).
fn get_update_dict<'py>(
    py: Python<'py>,
    fieldname: &Bound<'py, PyAny>,
    value: &Bound<'py, PyAny>,
    modified: Option<&Bound<'py, PyAny>>,
    modified_by: Option<&Bound<'py, PyAny>>,
    update_modified: bool,
) -> PyResult<Bound<'py, PyDict>> {
    let d = if let Ok(d) = fieldname.cast::<PyDict>() {
        d.clone()
    } else {
        let d = PyDict::new(py);
        d.set_item(fieldname, value)?;
        d
    };
    if update_modified {
        let modified = match modified.filter(|m| m.is_truthy().unwrap_or(false)) {
            Some(m) => m.clone(),
            None => py.module("frappe.utils")?.getattr("now")?.call0()?,
        };
        let modified_by = match modified_by.filter(|m| m.is_truthy().unwrap_or(false)) {
            Some(m) => m.clone(),
            None => frappe(py)?.getattr("session")?.getattr("user")?,
        };
        let upd = PyDict::new(py);
        upd.set_item("modified", modified)?;
        upd.set_item("modified_by", modified_by)?;
        d.call_method1("update", (upd,))?;
    }
    Ok(d)
}

/// `set_single_value` (database.py:862-895).
#[allow(clippy::too_many_arguments)]
pub(crate) fn set_single_value<'py>(
    py: Python<'py>,
    doctype: &str,
    fieldname: &Bound<'py, PyAny>,
    value: &Bound<'py, PyAny>,
    modified: Option<&Bound<'py, PyAny>>,
    modified_by: Option<&Bound<'py, PyAny>>,
    update_modified: bool,
    debug: bool,
) -> PyResult<()> {
    let to_update = get_update_dict(py, fieldname, value, modified, modified_by, update_modified)?;
    let filters = PyDict::new(py);
    filters.set_item(
        "field",
        PyTuple::new(
            py,
            [s(py, "in"), PyTuple::new(py, to_update.keys())?.into_any()],
        )?,
    )?;
    filters.set_item("doctype", doctype)?;
    delete(py, "Singles", Some(filters.into_any()), debug, None)?;
    let sbool = py.module("frappe.utils")?.getattr("sbool")?;
    let rows = to_update
        .iter()
        .map(|(k, v)| -> PyResult<Bound<'py, PyAny>> {
            Ok(PyTuple::new(py, [s(py, doctype), k, sbool.call1((v,))?])?.into_any())
        })
        .collect::<PyResult<Vec<_>>>()?;
    frappe(py)?
        .getattr("qb")?
        .call_method1("into", ("Singles",))?
        .call_method1("columns", ("doctype", "field", "value"))?
        .call_method1("insert", PyTuple::new(py, rows)?)?
        .run_query_with(Some(&kw(py, &[("debug", b(py, debug))])?))?;
    frappe(py)?
        .getattr("clear_document_cache")?
        .call1((doctype, doctype))?;
    Ok(())
}

/// `set_value` (database.py:953-1011).
#[allow(clippy::too_many_arguments)]
pub(crate) fn set_value<'py>(
    py: Python<'py>,
    dt: &str,
    dn: Option<&Bound<'py, PyAny>>,
    field: &Bound<'py, PyAny>,
    val: &Bound<'py, PyAny>,
    modified: Option<&Bound<'py, PyAny>>,
    modified_by: Option<&Bound<'py, PyAny>>,
    update_modified: bool,
    debug: bool,
) -> PyResult<()> {
    let single = match dn {
        None => true,
        Some(d) => d.is_none() || d.eq(dt)?,
    };
    if single {
        if !is_single_doctype(py, dt)? {
            return Ok(());
        }
        py.module("frappe.deprecation_dumpster")?
            .getattr("deprecation_warning")?
            .call1((
                "unknown",
                "v17",
                "Calling db.set_value on single doctype is deprecated. This behaviour will be removed in future. Use db.set_single_value instead.",
            ))?;
        return set_single_value(
            py,
            dt,
            field,
            val,
            modified,
            modified_by,
            update_modified,
            debug,
        );
    }
    let dn = dn.expect("set");
    let to_update = get_update_dict(py, field, val, modified, modified_by, update_modified)?;
    let mut a = Args::new(s(py, dt));
    a.filters = Some(dn.clone());
    a.update = true;
    let mut query = get_query(py, a)?;
    let clear = frappe(py)?.getattr("clear_document_cache")?;
    if is_filter_value(dn) {
        clear.call1((dt, convert_to_value(py, dn)?))?;
    } else {
        clear.call1((dt,))?;
    }
    for (column, value) in to_update.iter() {
        query = query.call_method1("set", (column, value))?;
    }
    query.run_query_with(Some(&kw(py, &[("debug", b(py, debug))])?))?;
    Ok(())
}

/// `exists` (database.py:1315-1348).
pub(crate) fn exists<'py>(
    py: Python<'py>,
    dt: &Bound<'py, PyAny>,
    dn: Option<Bound<'py, PyAny>>,
    cache: bool,
    debug: bool,
) -> R<'py> {
    if let Some(d) = &dn {
        if !dt.eq("DocType")? && dt.eq(d)? {
            return Ok(d.clone());
        }
    }
    let (doctype, dn) = if let Ok(d) = dt.cast::<PyDict>() {
        let d = d.copy()?;
        let doctype = d.call_method1("pop", ("doctype",))?;
        (doctype, Some(d.into_any()))
    } else {
        (dt.clone(), dn)
    };
    let mut v = Values::default_for(py);
    v.doctype = table_name(&doctype)?;
    v.filters = dn;
    v.ignore = true;
    v.cache = cache;
    v.order_by = None;
    v.debug = debug;
    get_value(py, v)
}

/// `count` (database.py:1350-1365).
pub(crate) fn count<'py>(
    py: Python<'py>,
    dt: &Bound<'py, PyAny>, // a DocType's name or a query builder's table
    filters: Option<Bound<'py, PyAny>>,
    debug: bool,
    cache: bool,
    distinct: bool,
) -> R<'py> {
    let db = crate::current_db(py)?;
    let slot = db.getattr("value_cache")?.get_item(dt)?;
    let no_filters = match &filters {
        None => true,
        Some(f) => !f.is_truthy()?,
    };
    if cache && no_filters && slot.contains("COUNT(*)")? {
        return slot.get_item("COUNT(*)");
    }
    let mut a = Args::new(dt.clone());
    a.filters = filters;
    a.fields = Some(
        py.module("frappe.query_builder.functions")?
            .getattr("Count")?
            .call1(("*",))?,
    );
    a.distinct = distinct;
    let count = get_query(py, a)?
        .run_query_with(Some(&kw(py, &[("debug", b(py, debug))])?))?
        .get_item(0)?
        .get_item(0)?;
    if no_filters && cache {
        slot.set_item("COUNT(*)", &count)?;
    }
    Ok(count)
}

/// `delete` (database.py:1500-1515).
pub(crate) fn delete<'py>(
    py: Python<'py>,
    doctype: &str,
    filters: Option<Bound<'py, PyAny>>,
    debug: bool,
    kwargs: Option<&Bound<'py, PyDict>>,
) -> R<'py> {
    let filters = match filters.filter(|f| f.is_truthy().unwrap_or(false)) {
        Some(f) => Some(f),
        None => match kwargs {
            Some(k) => k.get_item("conditions")?,
            None => None,
        },
    };
    let mut a = Args::new(s(py, doctype));
    a.filters = filters;
    a.delete = true;
    let query = get_query(py, a)?;
    let k = match kwargs {
        Some(k) => k.copy()?,
        None => PyDict::new(py),
    };
    if !k.contains("debug")? {
        k.set_item("debug", debug)?;
    }
    query.run_query_with(Some(&k))
}

// ---- frappe.model.qb_query.DatabaseQuery (frappe:frappe/model/qb_query.py:18-374) ----------

/// `DatabaseQuery`: what `frappe.get_list` and `frappe.get_all` run (frappe:frappe/__init__.py:
/// 1400-1427).
#[pyclass(module = "frappe.model.qb_query", frozen, subclass, dict)]
pub(crate) struct DatabaseQuery {
    doctype: String,
}

fn opt_truthy(o: &Option<Bound<'_, PyAny>>) -> PyResult<bool> {
    truthy(o)
}

fn deprecation(py: Python<'_>, msg: &str) -> PyResult<()> {
    py.module("frappe.deprecation_dumpster")?
        .getattr("deprecation_warning")?
        .call1(("2024-01-01", "v17", msg))?;
    Ok(())
}

#[pymethods]
impl DatabaseQuery {
    #[new]
    fn new(doctype: String) -> Self {
        DatabaseQuery { doctype }
    }

    #[getter]
    fn doctype(&self) -> String {
        self.doctype.clone()
    }

    /// `execute` (qb_query.py:26-247).
    #[pyo3(signature = (fields=None, filters=None, or_filters=None, group_by=None, order_by=OrderArg::Default,
        limit=None, offset=None, limit_start=None, limit_page_length=None, as_list=None,
        with_childnames=None, debug=None, ignore_permissions=None, user=None,
        with_comment_count=None, join=None, distinct=None, start=None, page_length=None,
        ignore_ifnull=None, save_user_settings=None, save_user_settings_fields=None, update=None,
        user_settings=None, reference_doctype=None, run=None, strict=None, pluck=None,
        ignore_ddl=None, *, parent_doctype=None, ignore_user_permissions=None))]
    #[allow(clippy::too_many_arguments)]
    fn execute<'py>(
        slf: &Bound<'py, Self>,
        py: Python<'py>,
        fields: Option<Bound<'py, PyAny>>,
        filters: Option<Bound<'py, PyAny>>,
        or_filters: Option<Bound<'py, PyAny>>,
        group_by: Option<Bound<'py, PyAny>>,
        order_by: OrderArg,
        limit: Option<Bound<'py, PyAny>>,
        offset: Option<Bound<'py, PyAny>>,
        limit_start: Option<Bound<'py, PyAny>>,
        limit_page_length: Option<Bound<'py, PyAny>>,
        as_list: Option<Bound<'py, PyAny>>,
        with_childnames: Option<Bound<'py, PyAny>>,
        debug: Option<Bound<'py, PyAny>>,
        ignore_permissions: Option<Bound<'py, PyAny>>,
        user: Option<Bound<'py, PyAny>>,
        with_comment_count: Option<Bound<'py, PyAny>>,
        join: Option<Bound<'py, PyAny>>,
        distinct: Option<Bound<'py, PyAny>>,
        start: Option<Bound<'py, PyAny>>,
        page_length: Option<Bound<'py, PyAny>>,
        ignore_ifnull: Option<Bound<'py, PyAny>>,
        save_user_settings: Option<Bound<'py, PyAny>>,
        save_user_settings_fields: Option<Bound<'py, PyAny>>,
        update: Option<Bound<'py, PyAny>>,
        user_settings: Option<Bound<'py, PyAny>>,
        reference_doctype: Option<Bound<'py, PyAny>>,
        run: Option<Bound<'py, PyAny>>,
        strict: Option<Bound<'py, PyAny>>,
        pluck: Option<Bound<'py, PyAny>>,
        ignore_ddl: Option<Bound<'py, PyAny>>,
        parent_doctype: Option<Bound<'py, PyAny>>,
        ignore_user_permissions: Option<Bound<'py, PyAny>>,
    ) -> R<'py> {
        let _ = (with_childnames, join, ignore_ifnull, strict);
        let doctype = slf.get().doctype.clone();
        let fields_arg = fields.clone();
        let (mut fields, mut filters) = (fields, filters);
        let swap_first = match &fields {
            Some(f) if f.is_instance_of::<PyDict>() => true,
            Some(f) if f.is_truthy()? && f.is_instance_of::<PyList>() => {
                f.get_item(0)?.is_instance_of::<PyList>()
            }
            _ => false,
        };
        let swap_second = !swap_first
            && opt_truthy(&fields)?
            && match &filters {
                Some(f) if f.is_instance_of::<PyList>() => {
                    f.len()? > 1 && f.get_item(0)?.is_instance_of::<PyString>()
                }
                _ => false,
            };
        if swap_first || swap_second {
            std::mem::swap(&mut fields, &mut filters);
        }
        if !opt_truthy(&fields)? {
            let first = match &pluck {
                Some(p) if p.is_truthy()? => p.clone(),
                _ => s(py, "name"),
            };
            fields = Some(PyList::new(py, [first])?.into_any());
        }
        slf.setattr("fields", fields.as_ref().expect("set"))?;
        let ignore_permissions = flag(&ignore_permissions, false)?;
        if Ctx::new(py)?.meta(&doctype)?.meta.is_virtual {
            return Err(crate::db::not_built(
                "frappe.get_list on a virtual DocType (qb_query.py:124-152, 308-374)",
            ));
        }
        let (mut offset, mut limit) = (offset, limit);
        if opt_truthy(&limit_start)? {
            deprecation(
                py,
                "The 'limit_start' parameter is deprecated. Use 'offset' instead.",
            )?;
            if offset.as_ref().is_none_or(|o| o.is_none()) {
                offset = limit_start.clone();
            }
        }
        if opt_truthy(&limit_page_length)? {
            deprecation(
                py,
                "The 'limit_page_length' parameter is deprecated. Use 'limit' instead.",
            )?;
            if limit.as_ref().is_none_or(|o| o.is_none()) {
                limit = limit_page_length.clone();
            }
        }
        if opt_truthy(&start)? {
            deprecation(
                py,
                "The 'start' parameter is deprecated. Use 'offset' instead.",
            )?;
            if offset.as_ref().is_none_or(|o| o.is_none()) {
                offset = start.clone();
            }
        }
        if opt_truthy(&page_length)? {
            deprecation(
                py,
                "The 'page_length' parameter is deprecated. Use 'limit' instead.",
            )?;
            if limit.as_ref().is_none_or(|o| o.is_none()) {
                limit = page_length.clone();
            }
        }
        let db = crate::current_db(py)?;
        let columns = match db.call_method1("get_table_columns", (&doctype,)) {
            Ok(c) => c,
            Err(e) => {
                let missing = db.getattr("TableMissingError")?;
                if e.is_instance(py, &missing) && flag(&ignore_ddl, false)? {
                    return Ok(PyList::empty(py).into_any());
                }
                return Err(e);
            }
        };
        let cint = frappe(py)?.getattr("cint")?;
        let none = || py.None().into_bound(py);
        let mut a = Args::new(s(py, &doctype));
        a.fields = fields.clone();
        a.filters = filters;
        a.or_filters = or_filters;
        a.group_by = group_by.clone();
        a.order_by = order_by.resolve(py);
        a.limit = Some(cint.call1((limit.unwrap_or_else(none),))?);
        a.offset = Some(cint.call1((offset.unwrap_or_else(none),))?);
        let distinct = flag(&distinct, false)?;
        a.distinct = distinct;
        a.ignore_permissions = ignore_permissions;
        a.ignore_user_permissions = flag(&ignore_user_permissions, false)?;
        a.user = user.as_ref().map(|u| u.extract()).transpose()?;
        a.parent_doctype = parent_doctype.as_ref().map(|u| u.extract()).transpose()?;
        a.reference_doctype = reference_doctype
            .as_ref()
            .map(|u| u.extract())
            .transpose()?;
        a.db_query_compat = true;
        let mut query = get_query(py, a)?;
        if !flag(&run, true)? {
            return Ok(query);
        }
        let as_list = flag(&as_list, false)?;
        let sbool = py.module("frappe.utils")?.getattr("sbool")?;
        let wcc = match &with_comment_count {
            Some(w) => sbool.call1((w,))?.is_truthy()?,
            None => false,
        };
        let selects_own = query
            .getattr_opt("_selects_own_name")?
            .map(|v| v.is_truthy())
            .transpose()?
            .unwrap_or(false);
        let with_comment_count =
            wcc && !as_list && !doctype.is_empty() && (!distinct || selects_own);
        if with_comment_count && !opt_truthy(&group_by)? && columns.contains("_comments")? {
            query = query.call_method1(
                "select",
                (frappe(py)?
                    .getattr("qb")?
                    .call_method1("DocType", (&doctype,))?
                    .getattr("_comments")?,),
            )?;
        }
        let debug = debug.unwrap_or_else(|| b(py, false));
        let result = match pluck.as_ref().filter(|p| p.is_truthy().unwrap_or(false)) {
            Some(p) => query.run_query_with(Some(&kw(
                py,
                &[
                    ("debug", debug),
                    ("as_dict", b(py, true)),
                    ("pluck", p.clone()),
                ],
            )?))?,
            None => query.run_query_with(Some(&kw(
                py,
                &[
                    ("debug", debug),
                    ("as_dict", b(py, !as_list)),
                    ("update", update.unwrap_or_else(none)),
                ],
            )?))?,
        };
        if with_comment_count && result.is_truthy()? {
            let json = py.module("json")?;
            for row in result.try_iter()? {
                let row = row?;
                if !row.is_instance_of::<PyDict>() {
                    continue;
                }
                let raw = row.call_method1("pop", ("_comments", py.None()))?;
                let raw = if raw.is_truthy()? { raw } else { s(py, "[]") };
                let count = match json.call_method1("loads", (raw,)) {
                    Ok(d) if d.is_instance_of::<PyList>() => d.len()?,
                    Ok(_) => 0,
                    Err(e)
                        if e.is_instance(py, &json.getattr("JSONDecodeError")?)
                            || e.is_instance_of::<PyTypeError>(py) =>
                    {
                        0
                    }
                    Err(e) => return Err(e),
                };
                row.set_item("_comment_count", count)?;
            }
        }
        if flag(&save_user_settings, false)? {
            save_user_settings_of(
                py,
                &PyString::new(py, &doctype).into_any(),
                fields_arg,
                save_user_settings_fields,
                user_settings,
            )?;
        }
        Ok(result)
    }
}

/// The `save_user_settings` tail of `execute` (qb_query.py:239-245) with `_save_user_settings`
/// (:270-306). `get_user_settings` returns the stored JSON text, so the `update`, item
/// assignment and `update_user_settings` calls below raise on it as stock's do, and the
/// `except Exception: pass` swallows them: what remains is `get_user_settings`' own read and
/// cache fill. The calls go through the Python functions, as stock's names are looked up.
fn save_user_settings_of<'py>(
    py: Python<'py>,
    doctype: &Bound<'py, PyAny>,
    fields: Option<Bound<'py, PyAny>>,
    save_user_settings_fields: Option<Bound<'py, PyAny>>,
    user_settings: Option<Bound<'py, PyAny>>,
) -> PyResult<()> {
    let save_fields = flag(&save_user_settings_fields, false)?;
    let none = py.None().into_bound(py);
    let fields = fields.unwrap_or_else(|| none.clone());
    let user_settings_fields = if save_fields {
        py.module("copy")?.call_method1("deepcopy", (&fields,))?
    } else {
        none.clone()
    };
    let mut user_settings = user_settings.unwrap_or_else(|| none.clone());
    if user_settings.is_truthy()? && user_settings.is_instance_of::<PyString>() {
        user_settings = py
            .module("json")?
            .call_method1("loads", (&user_settings,))?;
    }
    if !doctype.is_truthy()? {
        return Ok(());
    }
    let module = py.module("frappe.model.utils.user_settings")?;
    let outcome = (|| -> PyResult<()> {
        let mut current = module.call_method1("get_user_settings", (doctype,))?;
        if !current.is_truthy()? {
            current = PyDict::new(py).into_any();
        }
        if user_settings.is_truthy()? {
            current.call_method1("update", (&user_settings,))?;
        }
        if save_fields && user_settings_fields.is_truthy()? {
            current.set_item("fields", &user_settings_fields)?;
        }
        if current.is_truthy()? {
            module.call_method1("update_user_settings", (doctype, &current))?;
        }
        Ok(())
    })();
    match outcome {
        Err(e) if crate::may_swallow(py, &e) => Ok(()),
        other => other,
    }
}

pub(crate) fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_class::<Engine>()?;
    module.add_class::<ChildQuery>()?;
    module.add_class::<DatabaseQuery>()?;
    module.add_function(wrap_pyfunction!(py_nested_set_hierarchy_result, module)?)?;
    module.add_function(wrap_pyfunction!(py_is_table, module)?)?;
    Ok(())
}
