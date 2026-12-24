//! BOT-03 batch 1b: trees kept as nested sets, `frappe.utils.nestedset`
//! (frappe:frappe/utils/nestedset.py). `NestedSet` stays a Python class that apps subclass and
//! override (decision 0002); each method and function is one call into a kernel here, which calls
//! back what stock calls by name: the document's own methods, and the module's functions (apps
//! import `update_nsm`, `rebuild_tree` and the readers, and may replace them).
//!
//! The statements are stock's: the builder ones through `frappe.qb`, the others through
//! `frappe.db` and `frappe.get_all` / `frappe.get_list`.

use crate::desk_assign::{bold, db, mattr, none, o, throw, tr};
use crate::qb::RunQuery;
use crate::utils::{frappe, kw, s, R};
use pyo3::basic::CompareOp;
use pyo3::prelude::*;
use pyo3::types::{PyDict, PyList, PyTuple};

const NESTEDSET: &str = "frappe.utils.nestedset";

fn sibling<'py>(py: Python<'py>, name: &str) -> R<'py> {
    mattr(py, NESTEDSET, name)
}

/// `frappe.throw(msg, <class of this module>)`.
fn throw_own(py: Python<'_>, msg: &Bound<'_, PyAny>, class: &str) -> PyErr {
    let call = || -> PyResult<()> {
        frappe(py)?
            .getattr("throw")?
            .call1((msg, sibling(py, class)?))?;
        Ok(())
    };
    match call() {
        Ok(()) => pyo3::exceptions::PyRuntimeError::new_err("frappe.throw returned"),
        Err(e) => e,
    }
}

fn list_of<'py>(py: Python<'py>, items: &[&str]) -> R<'py> {
    Ok(PyList::new(py, items)?.into_any())
}

fn or_none<'py>(v: Bound<'py, PyAny>) -> R<'py> {
    if v.is_truthy()? {
        Ok(v)
    } else {
        Ok(none(v.py()))
    }
}

/// `value or ""`.
fn or_empty<'py>(v: &Bound<'py, PyAny>) -> R<'py> {
    if v.is_truthy()? {
        Ok(v.clone())
    } else {
        Ok(s(v.py(), ""))
    }
}

fn no_update_modified<'py>(py: Python<'py>) -> PyResult<Bound<'py, PyDict>> {
    kw(py, &[("update_modified", o(py, false)?)])
}

// ---- the table as the query builder sees it ------------------------------------------------------

struct Tree<'py> {
    py: Python<'py>,
    table: Bound<'py, PyAny>,
}

impl<'py> Tree<'py> {
    fn new(py: Python<'py>, doctype: &Bound<'py, PyAny>) -> PyResult<Self> {
        let table = mattr(py, "frappe.query_builder.utils", "DocType")?.call1((doctype,))?;
        Ok(Self { py, table })
    }

    fn col(&self, name: &str) -> R<'py> {
        self.table.getattr(name)
    }

    fn cmp(&self, col: &str, op: CompareOp, v: &Bound<'py, PyAny>) -> R<'py> {
        self.col(col)?.rich_compare(v, op)
    }

    /// `frappe.qb.update(Table).set(...)...where(cond).run()`.
    fn update(&self, sets: &[(&str, Bound<'py, PyAny>)], cond: Bound<'py, PyAny>) -> PyResult<()> {
        let mut q = frappe(self.py)?
            .getattr("qb")?
            .call_method1("update", (&self.table,))?;
        for (col, value) in sets {
            q = q.call_method1("set", (self.col(col)?, value))?;
        }
        q.call_method1("where", (cond,))?.run_query()?;
        Ok(())
    }

    fn from(&self) -> R<'py> {
        frappe(self.py)?
            .getattr("qb")?
            .call_method1("from_", (&self.table,))
    }

    /// `(lft, rgt)` of a node, its row locked (nestedset.py:119-125, 147-153).
    fn locked_range(&self, name: &Bound<'py, PyAny>) -> PyResult<Range<'py>> {
        let rows = self
            .from()?
            .call_method1("select", (self.col("lft")?, self.col("rgt")?))?
            .call_method1("where", (self.cmp("name", CompareOp::Eq, name)?,))?
            .call_method0("for_update")?
            .run_query_with(Some(&kw(self.py, &[("as_dict", o(self.py, true)?)])?))?;
        let row = rows.get_item(0)?;
        Ok((row.getattr("lft")?, row.getattr("rgt")?))
    }
}

type Range<'py> = (Bound<'py, PyAny>, Bound<'py, PyAny>);

fn pluck_first<'py>(py: Python<'py>, query: Bound<'py, PyAny>) -> R<'py> {
    query
        .run_query_with(Some(&kw(py, &[("pluck", o(py, true)?)])?))?
        .get_item(0)
}

// ---- update_nsm ----------------------------------------------------------------------------------

/// `update_nsm` (nestedset.py:41-65), which `NestedSet.on_update` calls.
#[pyfunction]
fn nestedset_update_nsm(py: Python<'_>, doc: Bound<'_, PyAny>) -> PyResult<()> {
    let f = frappe(py)?;
    let doctype = doc.getattr("doctype")?;
    let mut old_parent_field = s(py, "old_parent");
    let mut parent_field = s(py, "parent_").add(f.getattr("scrub")?.call1((&doctype,))?)?;
    if let Some(field) = doc.getattr_opt("nsm_parent_field")? {
        parent_field = field;
    }
    if let Some(field) = doc.getattr_opt("nsm_oldparent_field")? {
        old_parent_field = field;
    }
    sibling(py, "restore_nsm_fields")?.call1((&doc, &old_parent_field))?;
    let parent = or_none(doc.call_method1("get", (&parent_field,))?)?;
    let old_parent = or_none(doc.call_method1("get", (&old_parent_field,))?)?;
    if !doc.getattr("lft")?.is_truthy()? && !doc.getattr("rgt")?.is_truthy()? {
        sibling(py, "update_add_node")?.call1((&doc, or_empty(&parent)?, &parent_field))?;
    } else if old_parent.ne(&parent)? {
        sibling(py, "update_move_node")?.call1((&doc, &parent_field))?;
    }
    doc.call_method1("set", (&old_parent_field, &parent))?;
    db(py)?.call_method(
        "set_value",
        (
            &doctype,
            doc.getattr("name")?,
            &old_parent_field,
            or_empty(&parent)?,
        ),
        Some(&no_update_modified(py)?),
    )?;
    f.getattr("clear_document_cache")?.call1((&doctype,))?;
    doc.call_method0("reload")?;
    Ok(())
}

/// `restore_nsm_fields` (nestedset.py:68-77): lft, rgt and the old parent are the saved ones, not
/// the client's.
#[pyfunction]
fn nestedset_restore_nsm_fields<'py>(
    py: Python<'py>,
    doc: Bound<'py, PyAny>,
    old_parent_field: Bound<'py, PyAny>,
) -> PyResult<()> {
    let saved = if doc.getattr("flags")?.getattr("in_insert")?.is_truthy()? {
        let zero = o(py, 0)?;
        frappe(py)?
            .getattr("_dict")?
            .call((), Some(&kw(py, &[("lft", zero.clone()), ("rgt", zero)])?))?
    } else {
        let before = doc.call_method0("get_doc_before_save")?;
        if !before.is_truthy()? {
            return Ok(()); // not a save, e.g. on_trash
        }
        before
    };
    doc.setattr("lft", saved.getattr("lft")?)?;
    doc.setattr("rgt", saved.getattr("rgt")?)?;
    doc.call_method1(
        "set",
        (
            &old_parent_field,
            saved.call_method1("get", (&old_parent_field,))?,
        ),
    )?;
    let values = PyDict::new(py);
    values.set_item("lft", doc.getattr("lft")?)?;
    values.set_item("rgt", doc.getattr("rgt")?)?;
    db(py)?.call_method(
        "set_value",
        (doc.getattr("doctype")?, doc.getattr("name")?, values),
        Some(&no_update_modified(py)?),
    )?;
    Ok(())
}

/// `update_add_node` (nestedset.py:80-111): a place opened for a new node, last among its
/// siblings (or after every root).
#[pyfunction]
fn nestedset_update_add_node<'py>(
    py: Python<'py>,
    doc: Bound<'py, PyAny>,
    parent: Bound<'py, PyAny>,
    parent_field: Bound<'py, PyAny>,
) -> R<'py> {
    let doctype = doc.getattr("doctype")?;
    let name = doc.getattr("name")?;
    let t = Tree::new(py, &doctype)?;
    let one = o(py, 1)?;
    let mut right = if parent.is_truthy()? {
        let row = db(py)?.call_method(
            "get_value",
            (
                &doctype,
                kw(py, &[("name", parent)])?,
                list_of(py, &["lft", "rgt"])?,
            ),
            Some(&kw(py, &[("for_update", o(py, true)?)])?),
        )?;
        let (left, right): (Bound<'py, PyAny>, Bound<'py, PyAny>) = unpack(&row)?;
        sibling(py, "validate_loop")?.call1((&doctype, &name, left, &right))?;
        right
    } else {
        let functions = "frappe.query_builder.functions";
        let coalesce = mattr(py, functions, "Coalesce")?;
        let max = mattr(py, functions, "Max")?.call1((t.col("rgt")?,))?;
        let next = coalesce.call1((max, 0))?.add(&one)?;
        let root = coalesce
            .call1((t.table.get_item(&parent_field)?, ""))?
            .rich_compare("", CompareOp::Eq)?;
        pluck_first(
            py,
            t.from()?
                .call_method1("select", (next,))?
                .call_method1("where", (root,))?,
        )?
    };
    if !right.is_truthy()? {
        right = one.clone();
    }
    let after = right.add(&one)?;
    for col in ["rgt", "lft"] {
        t.update(
            &[(col, t.col(col)?.add(2)?)],
            t.cmp(col, CompareOp::Ge, &right)?,
        )?;
    }
    let taken = t
        .from()?
        .call_method1("select", ("*",))?
        .call_method1(
            "where",
            (t.cmp("lft", CompareOp::Eq, &right)?
                .bitor(t.cmp("rgt", CompareOp::Eq, &after)?)?,),
        )?
        .run_query()?;
    if taken.is_truthy()? {
        let msg = tr(py, "Nested set error. Please contact the Administrator.")?;
        return Err(throw(py, &msg, None, None));
    }
    t.update(
        &[("lft", right.clone()), ("rgt", after)],
        t.cmp("name", CompareOp::Eq, &name)?,
    )?;
    Ok(right)
}

/// `a, b = row`, with Python's own error for any other shape.
fn unpack<'py>(row: &Bound<'py, PyAny>) -> PyResult<Range<'py>> {
    let py = row.py();
    if row.is_none() {
        return Err(pyo3::exceptions::PyTypeError::new_err(
            "cannot unpack non-iterable NoneType object",
        ));
    }
    PyTuple::new(py, row.try_iter()?.collect::<PyResult<Vec<_>>>()?)?.extract()
}

/// `update_move_node` (nestedset.py:114-177): the subtree's ranges negated, the gap closed, room
/// made at the new parent, the subtree brought back.
#[pyfunction]
fn nestedset_update_move_node<'py>(
    py: Python<'py>,
    doc: Bound<'py, PyAny>,
    parent_field: Bound<'py, PyAny>,
) -> PyResult<()> {
    let parent = doc.call_method1("get", (parent_field,))?;
    let doctype = doc.getattr("doctype")?;
    let t = Tree::new(py, &doctype)?;
    let (lft, rgt) = (t.col("lft")?, t.col("rgt")?);
    let has_parent = parent.is_truthy()?;
    if has_parent {
        let (left, right) = t.locked_range(&parent)?;
        sibling(py, "validate_loop")?.call1((&doctype, doc.getattr("name")?, left, right))?;
    }
    let (doc_lft, doc_rgt) = (doc.getattr("lft")?, doc.getattr("rgt")?);
    t.update(
        &[("lft", lft.neg()?), ("rgt", rgt.neg()?)],
        t.cmp("lft", CompareOp::Ge, &doc_lft)?
            .bitand(t.cmp("rgt", CompareOp::Le, &doc_rgt)?)?,
    )?;
    let diff = doc_rgt.sub(&doc_lft)?.add(1)?;
    t.update(
        &[("lft", lft.sub(&diff)?), ("rgt", rgt.sub(&diff)?)],
        t.cmp("lft", CompareOp::Gt, &doc_rgt)?,
    )?;
    t.update(
        &[("rgt", rgt.sub(&diff)?)],
        t.cmp("lft", CompareOp::Lt, &doc_lft)?
            .bitand(t.cmp("rgt", CompareOp::Gt, &doc_rgt)?)?,
    )?;
    let new_diff = if has_parent {
        // Read again: the statements above moved it.
        let (left, right) = t.locked_range(&parent)?;
        t.update(
            &[("rgt", rgt.add(&diff)?)],
            t.cmp("name", CompareOp::Eq, &parent)?,
        )?;
        t.update(
            &[("lft", lft.add(&diff)?), ("rgt", rgt.add(&diff)?)],
            t.cmp("lft", CompareOp::Gt, &right)?,
        )?;
        t.update(
            &[("rgt", rgt.add(&diff)?)],
            t.cmp("lft", CompareOp::Lt, &left)?
                .bitand(t.cmp("rgt", CompareOp::Gt, &right)?)?,
        )?;
        right.sub(&doc_lft)?
    } else {
        let max = mattr(py, "frappe.query_builder.functions", "Max")?.call1((&rgt,))?;
        pluck_first(py, t.from()?.call_method1("select", (max,))?)?
            .add(1)?
            .sub(&doc_lft)?
    };
    t.update(
        &[
            ("lft", lft.neg()?.add(&new_diff)?),
            ("rgt", rgt.neg()?.add(&new_diff)?),
        ],
        t.cmp("lft", CompareOp::Lt, &o(py, 0)?)?,
    )
}

// ---- rebuild and remove --------------------------------------------------------------------------

/// `rebuild_tree` (nestedset.py:187-214).
#[pyfunction]
fn nestedset_rebuild_tree<'py>(py: Python<'py>, doctype: Bound<'py, PyAny>) -> PyResult<()> {
    let f = frappe(py)?;
    let meta = f.getattr("get_meta")?.call1((&doctype,))?;
    for field in ["lft", "rgt"] {
        if !meta.call_method1("has_field", (field,))?.is_truthy()? {
            let msg = tr(py, "Rebuilding of tree is not supported for {}")?
                .call_method1("format", (bold(py, &doctype)?,))?;
            return Err(throw(py, &msg, None, Some(tr(py, "Invalid Action")?)));
        }
    }
    let mut parent_field = meta.getattr("nsm_parent_field")?;
    if !parent_field.is_truthy()? {
        parent_field = s(py, "parent_").add(f.getattr("scrub")?.call1((&doctype,))?)?;
    }
    let t = Tree::new(py, &doctype)?;
    let column = t
        .table
        .getattr(parent_field.cast::<pyo3::types::PyString>()?)?;
    let root = column
        .rich_compare("", CompareOp::Eq)?
        .bitor(column.call_method0("isnull")?)?;
    let rows = by_name(py, &t, t.from()?.call_method1("where", (root,))?)?
        .call_method1("select", (t.col("name")?,))?
        .run_query()?;
    let database = db(py)?;
    database.setattr("auto_commit_on_many_writes", 1)?;
    let mut right = o(py, 1)?;
    for row in rows.try_iter()? {
        let node = sibling(py, "rebuild_node")?;
        right = node.call1((&doctype, row?.get_item(0)?, right, &parent_field))?;
    }
    database.setattr("auto_commit_on_many_writes", 0)?;
    Ok(())
}

/// `.orderby(table.name, order=Order.asc)`.
fn by_name<'py>(py: Python<'py>, t: &Tree<'py>, query: Bound<'py, PyAny>) -> R<'py> {
    let asc = mattr(py, "frappe.query_builder", "Order")?.getattr("asc")?;
    query.call_method(
        "orderby",
        (t.col("name")?,),
        Some(&kw(py, &[("order", asc)])?),
    )
}

/// `rebuild_node` (nestedset.py:217-242): the node's range set after its children's.
#[pyfunction]
fn nestedset_rebuild_node<'py>(
    py: Python<'py>,
    doctype: Bound<'py, PyAny>,
    parent: Bound<'py, PyAny>,
    left: Bound<'py, PyAny>,
    parent_field: Bound<'py, PyAny>,
) -> R<'py> {
    let mut right = left.add(1)?;
    let t = Tree::new(py, &doctype)?;
    let column = t
        .table
        .getattr(parent_field.cast::<pyo3::types::PyString>()?)?;
    let children = t
        .from()?
        .call_method1("where", (column.rich_compare(&parent, CompareOp::Eq)?,))?
        .call_method1("select", (t.col("name")?,))?;
    let children =
        by_name(py, &t, children)?.run_query_with(Some(&kw(py, &[("pluck", o(py, true)?)])?))?;
    for child in children.try_iter()? {
        let node = sibling(py, "rebuild_node")?;
        right = node.call1((&doctype, child?, right, &parent_field))?;
    }
    let values = kw(py, &[("lft", left), ("rgt", right.clone())])?;
    db(py)?.call_method(
        "set_value",
        (doctype, parent, values),
        Some(&no_update_modified(py)?),
    )?;
    right.add(1)
}

/// `validate_loop` (nestedset.py:245-248).
#[pyfunction]
fn nestedset_validate_loop<'py>(
    py: Python<'py>,
    doctype: Bound<'py, PyAny>,
    name: Bound<'py, PyAny>,
    lft: Bound<'py, PyAny>,
    rgt: Bound<'py, PyAny>,
) -> PyResult<()> {
    let filters = PyDict::new(py);
    filters.set_item("lft", PyList::new(py, [s(py, "<="), lft])?)?;
    filters.set_item("rgt", PyList::new(py, [s(py, ">="), rgt])?)?;
    let ancestors = frappe(py)?.getattr("get_all")?.call(
        (doctype,),
        Some(&kw(
            py,
            &[("filters", filters.into_any()), ("pluck", s(py, "name"))],
        )?),
    )?;
    if ancestors.contains(name)? {
        let msg = tr(py, "Item cannot be added to its own descendants")?;
        return Err(throw_own(py, &msg, "NestedSetRecursionError"));
    }
    Ok(())
}

fn range_of<'py>(
    py: Python<'py>,
    doctype: &Bound<'py, PyAny>,
    name: &Bound<'py, PyAny>,
) -> PyResult<Range<'py>> {
    unpack(&db(py)?.call_method1("get_value", (doctype, name, list_of(py, &["lft", "rgt"])?))?)
}

/// `remove_subtree` (nestedset.py:251-275).
#[pyfunction]
fn nestedset_remove_subtree<'py>(
    py: Python<'py>,
    doctype: Bound<'py, PyAny>,
    name: Bound<'py, PyAny>,
    throw: Bound<'py, PyAny>,
) -> PyResult<()> {
    let f = frappe(py)?;
    f.getattr("has_permission")?.call(
        (&doctype,),
        Some(&kw(py, &[("ptype", s(py, "delete")), ("throw", throw)])?),
    )?;
    let (lft, rgt) = range_of(py, &doctype, &name)?;
    let filters = PyDict::new(py);
    filters.set_item("lft", (">=", &lft))?;
    filters.set_item("rgt", ("<=", &rgt))?;
    db(py)?.call_method1("delete", (&doctype, filters))?;
    let width = rgt.sub(&lft)?.add(1)?;
    let t = Tree::new(py, &doctype)?;
    for col in ["lft", "rgt"] {
        t.update(
            &[(col, t.col(col)?.sub(&width)?)],
            t.cmp(col, CompareOp::Gt, &rgt)?,
        )?;
    }
    f.getattr("clear_document_cache")?.call1((doctype,))?;
    Ok(())
}

// ---- the NestedSet controller ---------------------------------------------------------------------

/// `NestedSet.after_insert` (nestedset.py:283-294): the user's cached permissions name every
/// permitted descendant, so a new node makes them stale.
#[pyfunction]
fn nestedset_after_insert(py: Python<'_>, doc: Bound<'_, PyAny>) -> PyResult<()> {
    let f = frappe(py)?;
    let flags = f.getattr("flags")?;
    for flag in ["in_import", "in_patch", "in_migrate", "in_install"] {
        if flags.getattr(flag)?.is_truthy()? {
            return Ok(());
        }
    }
    let user = f.getattr("session")?.getattr("user")?;
    let filters = PyDict::new(py);
    filters.set_item("user", &user)?;
    filters.set_item("allow", doc.getattr("doctype")?)?;
    if db(py)?
        .call_method1("exists", ("User Permission", filters))?
        .is_truthy()?
    {
        f.getattr("cache")?
            .call_method1("hdel", ("user_permissions", user))?;
    }
    Ok(())
}

/// `NestedSet.on_trash` (nestedset.py:300-325).
#[pyfunction]
fn nestedset_on_trash(py: Python<'_>, doc: Bound<'_, PyAny>) -> PyResult<()> {
    let f = frappe(py)?;
    let doctype = doc.getattr("doctype")?;
    let known = doc.getattr_opt("nsm_parent_field")?;
    if !known.map_or(Ok(false), |v| v.is_truthy())? {
        let field = f.getattr("scrub")?.call1((&doctype,))?.add("_parent")?;
        doc.setattr("nsm_parent_field", field)?;
    }
    let parent = doc.call_method1("get", (doc.getattr("nsm_parent_field")?,))?;
    let root_allowed = match doc.getattr_opt("allow_root_deletion")? {
        Some(v) => v.is_truthy()?,
        None => true,
    };
    if !parent.is_truthy()? && !root_allowed {
        let label = f.getattr("_")?.call1((&doctype,))?;
        let msg = tr(py, "Root {0} cannot be deleted")?.call_method1("format", (label,))?;
        return Err(throw(py, &msg, None, None));
    }
    doc.call_method0("validate_if_child_exists")?;
    doc.call_method1("set", (doc.getattr("nsm_parent_field")?, ""))?;
    match sibling(py, "update_nsm")?.call1((&doc,)) {
        Ok(_) => Ok(()),
        Err(e) if crate::desk_assign::is_exc(py, &e, "DoesNotExistError")? => {
            if doc.getattr("flags")?.getattr("on_rollback")?.is_truthy()? {
                f.getattr("clear_last_message")?.call0()?;
                Ok(())
            } else {
                Err(e)
            }
        }
        Err(e) => Err(e),
    }
}

fn own_filter<'py>(
    doc: &Bound<'py, PyAny>,
    value: Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyDict>> {
    let filters = PyDict::new(doc.py());
    filters.set_item(doc.getattr("nsm_parent_field")?, value)?;
    Ok(filters)
}

/// `NestedSet.validate_if_child_exists` (nestedset.py:327-332).
#[pyfunction]
fn nestedset_validate_if_child_exists(py: Python<'_>, doc: Bound<'_, PyAny>) -> PyResult<()> {
    let name = doc.getattr("name")?;
    let filters = own_filter(&doc, name.clone())?;
    let children = db(py)?.call_method(
        "count",
        (doc.getattr("doctype")?,),
        Some(&kw(py, &[("filters", filters.into_any())])?),
    )?;
    if children.is_truthy()? {
        let msg =
            tr(py, "Cannot delete {0} as it has child nodes")?.call_method1("format", (name,))?;
        return Err(throw_own(py, &msg, "NestedSetChildExistsError"));
    }
    Ok(())
}

/// `NestedSet.before_rename` (nestedset.py:334-341).
#[pyfunction]
fn nestedset_before_rename<'py>(
    py: Python<'py>,
    doc: Bound<'py, PyAny>,
    newdn: Bound<'py, PyAny>,
    merge: Bound<'py, PyAny>,
    group_fname: Bound<'py, PyAny>,
) -> PyResult<()> {
    if !merge.is_truthy()? || !doc.hasattr(group_fname.cast::<pyo3::types::PyString>()?)? {
        return Ok(());
    }
    let is_group =
        db(py)?.call_method1("get_value", (doc.getattr("doctype")?, newdn, &group_fname))?;
    if doc.call_method1("get", (group_fname,))?.ne(is_group)? {
        let msg = tr(
            py,
            "Merging is only possible between Group-to-Group or Leaf Node-to-Leaf Node",
        )?;
        return Err(throw_own(py, &msg, "NestedSetInvalidMergeError"));
    }
    Ok(())
}

/// `NestedSet.after_rename` (nestedset.py:343-358).
#[pyfunction]
fn nestedset_after_rename<'py>(
    py: Python<'py>,
    doc: Bound<'py, PyAny>,
    newdn: Bound<'py, PyAny>,
    merge: Bound<'py, PyAny>,
) -> PyResult<()> {
    let doctype = doc.getattr("doctype")?;
    let known = doc.getattr("nsm_parent_field")?;
    let parent_field = if known.is_truthy()? {
        known
    } else {
        s(py, "parent_").add(
            doctype
                .call_method1("replace", (" ", "_"))?
                .call_method0("lower")?,
        )?
    };
    let filters = PyDict::new(py);
    filters.set_item(parent_field, &newdn)?;
    db(py)?.call_method(
        "set_value",
        (&doctype, filters, kw(py, &[("old_parent", newdn)])?),
        Some(&no_update_modified(py)?),
    )?;
    if merge.is_truthy()? {
        sibling(py, "rebuild_tree")?.call1((doctype,))?;
    }
    Ok(())
}

/// `NestedSet.validate_one_root` (nestedset.py:360-363).
#[pyfunction]
fn nestedset_validate_one_root(py: Python<'_>, doc: Bound<'_, PyAny>) -> PyResult<()> {
    if doc
        .call_method1("get", (doc.getattr("nsm_parent_field")?,))?
        .is_truthy()?
    {
        return Ok(());
    }
    if doc.call_method0("get_root_node_count")?.gt(1)? {
        let msg = tr(py, "Multiple root nodes not allowed.")?;
        return Err(throw_own(py, &msg, "NestedSetMultipleRootsError"));
    }
    Ok(())
}

/// `NestedSet.get_root_node_count` (nestedset.py:365-366).
#[pyfunction]
fn nestedset_get_root_node_count<'py>(py: Python<'py>, doc: Bound<'py, PyAny>) -> R<'py> {
    let filters = own_filter(&doc, s(py, ""))?;
    db(py)?.call_method1("count", (doc.getattr("doctype")?, filters))
}

/// `NestedSet.validate_ledger` (nestedset.py:368-373).
#[pyfunction]
fn nestedset_validate_ledger<'py>(
    py: Python<'py>,
    doc: Bound<'py, PyAny>,
    group_identifier: Bound<'py, PyAny>,
) -> PyResult<()> {
    if !doc.hasattr(group_identifier.cast::<pyo3::types::PyString>()?)?
        || doc.call_method1("get", (group_identifier,))?.is_truthy()?
    {
        return Ok(());
    }
    let f = frappe(py)?;
    let doctype = doc.getattr("doctype")?;
    let name = doc.getattr("name")?;
    let filters = own_filter(&doc, name.clone())?;
    filters.set_item("docstatus", ("!=", 2))?;
    if f.getattr("get_all")?
        .call1((&doctype, filters))?
        .is_truthy()?
    {
        let label = f.getattr("_")?.call1((doctype,))?;
        let msg = tr(py, "{0} {1} cannot be a leaf node as it has children")?
            .call_method1("format", (label, name))?;
        return Err(throw(py, &msg, None, None));
    }
    Ok(())
}

// ---- readers -------------------------------------------------------------------------------------

/// `get_root_of` (nestedset.py:391-402): the first node no other node contains.
#[pyfunction]
fn nestedset_get_root_of<'py>(py: Python<'py>, doctype: Bound<'py, PyAny>) -> R<'py> {
    let table = Tree::new(py, &doctype)?.table;
    let t1 = Tree {
        py,
        table: table.call_method1("as_", ("t1",))?,
    };
    let t2 = Tree {
        py,
        table: table.call_method1("as_", ("t2",))?,
    };
    let count = mattr(py, "frappe.query_builder.functions", "Count")?.call1(("*",))?;
    let containing = t2
        .cmp("lft", CompareOp::Lt, &t1.col("lft")?)?
        .bitand(t2.cmp("rgt", CompareOp::Gt, &t1.col("rgt")?)?)?;
    let ancestors = mattr(py, "frappe.query_builder.terms", "SubQuery")?.call1((t2
        .from()?
        .call_method1("select", (count,))?
        .call_method1("where", (containing,))?,))?;
    let root = ancestors.rich_compare(0, CompareOp::Eq)?.bitand(t1.cmp(
        "rgt",
        CompareOp::Gt,
        &t1.col("lft")?,
    )?)?;
    let rows = t1
        .from()?
        .call_method1("select", (t1.col("name")?,))?
        .call_method1("where", (root,))?
        .run_query()?;
    if rows.is_truthy()? {
        rows.get_item(0)?.get_item(0)
    } else {
        Ok(none(py))
    }
}

/// The nodes around or inside `(lft, rgt)`: `{"lft": [a, lft], "rgt": [b, rgt]}`.
fn nodes<'py>(
    py: Python<'py>,
    reader: &str,
    doctype: Bound<'py, PyAny>,
    (lft, rgt): Range<'py>,
    (a, b): (&str, &str),
    kwargs: Bound<'py, PyDict>,
) -> R<'py> {
    let filters = PyDict::new(py);
    filters.set_item("lft", PyList::new(py, [s(py, a), lft])?)?;
    filters.set_item("rgt", PyList::new(py, [s(py, b), rgt])?)?;
    kwargs.set_item("pluck", "name")?;
    frappe(py)?
        .getattr(reader)?
        .call((doctype, filters, "name"), Some(&kwargs))
}

/// `get_ancestors_of` (nestedset.py:405-416), without permission checks.
#[pyfunction]
fn nestedset_get_ancestors_of<'py>(
    py: Python<'py>,
    doctype: Bound<'py, PyAny>,
    name: Bound<'py, PyAny>,
    order_by: Bound<'py, PyAny>,
    limit: Bound<'py, PyAny>,
) -> R<'py> {
    let range = range_of(py, &doctype, &name)?;
    let kwargs = kw(py, &[("order_by", order_by), ("limit_page_length", limit)])?;
    nodes(py, "get_all", doctype, range, ("<", ">"), kwargs)
}

/// `get_descendants_of` (nestedset.py:419-434): those the user may read, unless told otherwise.
#[pyfunction]
fn nestedset_get_descendants_of<'py>(
    py: Python<'py>,
    doctype: Bound<'py, PyAny>,
    name: Bound<'py, PyAny>,
    order_by: Bound<'py, PyAny>,
    limit: Bound<'py, PyAny>,
    ignore_permissions: Bound<'py, PyAny>,
) -> R<'py> {
    let (lft, rgt) = range_of(py, &doctype, &name)?;
    if rgt.sub(&lft)?.le(1)? {
        return Ok(PyList::empty(py).into_any());
    }
    let kwargs = kw(
        py,
        &[
            ("order_by", order_by),
            ("limit_page_length", limit),
            ("ignore_permissions", ignore_permissions),
        ],
    )?;
    nodes(py, "get_list", doctype, (lft, rgt), (">", "<"), kwargs)
}

pub(crate) fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(nestedset_update_nsm, m)?)?;
    m.add_function(wrap_pyfunction!(nestedset_restore_nsm_fields, m)?)?;
    m.add_function(wrap_pyfunction!(nestedset_update_add_node, m)?)?;
    m.add_function(wrap_pyfunction!(nestedset_update_move_node, m)?)?;
    m.add_function(wrap_pyfunction!(nestedset_rebuild_tree, m)?)?;
    m.add_function(wrap_pyfunction!(nestedset_rebuild_node, m)?)?;
    m.add_function(wrap_pyfunction!(nestedset_validate_loop, m)?)?;
    m.add_function(wrap_pyfunction!(nestedset_remove_subtree, m)?)?;
    m.add_function(wrap_pyfunction!(nestedset_after_insert, m)?)?;
    m.add_function(wrap_pyfunction!(nestedset_on_trash, m)?)?;
    m.add_function(wrap_pyfunction!(nestedset_validate_if_child_exists, m)?)?;
    m.add_function(wrap_pyfunction!(nestedset_before_rename, m)?)?;
    m.add_function(wrap_pyfunction!(nestedset_after_rename, m)?)?;
    m.add_function(wrap_pyfunction!(nestedset_validate_one_root, m)?)?;
    m.add_function(wrap_pyfunction!(nestedset_get_root_node_count, m)?)?;
    m.add_function(wrap_pyfunction!(nestedset_validate_ledger, m)?)?;
    m.add_function(wrap_pyfunction!(nestedset_get_root_of, m)?)?;
    m.add_function(wrap_pyfunction!(nestedset_get_ancestors_of, m)?)?;
    m.add_function(wrap_pyfunction!(nestedset_get_descendants_of, m)?)?;
    Ok(())
}
