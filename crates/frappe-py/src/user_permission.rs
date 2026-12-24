//! BOT-03 batch 6a: the User Permission controller and the functions of its module
//! (frappe:frappe/core/doctype/user_permission/user_permission.py), and the three writers of
//! `frappe.permissions` over it (frappe:frappe/permissions.py:608-651). `get_user_permissions` is in
//! `permissions`. A function of the module is called by its module name, so a replaced attribute is called
//! as in stock.

use crate::desk_assign::{b, db, mattr, none, o, throw, tr};
use crate::utils::{cstr_obj, frappe, kw, s, R};
use pyo3::prelude::*;
use pyo3::types::{PyDict, PyList, PyString};

const MODULE: &str = "frappe.core.doctype.user_permission.user_permission";
const DOCTYPE: &str = "User Permission";

type Pairs<'a, 'py> = &'a [(&'a str, Bound<'py, PyAny>)];

fn get_all<'py>(py: Python<'py>, args: Pairs<'_, 'py>) -> R<'py> {
    frappe(py)?
        .getattr("get_all")?
        .call((DOCTYPE,), Some(&kw(py, args)?))
}

fn differs_from<'py>(py: Python<'py>, name: &Bound<'py, PyAny>) -> R<'py> {
    Ok(PyList::new(py, [s(py, "!="), name.clone()])?.into_any())
}

/// `validate_user_permission(self)` (user_permission.py:46-62).
#[pyfunction]
fn user_permission_validate_user_permission(doc: Bound<'_, PyAny>) -> PyResult<()> {
    let py = doc.py();
    let filters = kw(
        py,
        &[
            ("allow", doc.getattr("allow")?),
            ("for_value", doc.getattr("for_value")?),
            ("user", doc.getattr("user")?),
            (
                "applicable_for",
                cstr_obj(py, &doc.getattr("applicable_for")?)?,
            ),
            (
                "apply_to_all_doctypes",
                doc.getattr("apply_to_all_doctypes")?,
            ),
            ("name", differs_from(py, &doc.getattr("name")?)?),
        ],
    )?;
    let same = get_all(py, &[("filters", filters.into_any()), ("limit", o(py, 1)?)])?;
    if same.is_truthy()? {
        let msg = tr(py, "User permission already exists")?;
        return Err(throw(py, &msg, Some("DuplicateEntryError"), None));
    }
    Ok(())
}

/// `validate_default_permission(self)` (user_permission.py:64-80): one default for a user and a DocType,
/// among the rules that can meet.
#[pyfunction]
fn user_permission_validate_default_permission(doc: Bound<'_, PyAny>) -> PyResult<()> {
    let py = doc.py();
    if !doc.getattr("is_default")?.is_truthy()? {
        return Ok(());
    }
    let allow = doc.getattr("allow")?;
    let filters = kw(
        py,
        &[
            ("allow", allow.clone()),
            ("user", doc.getattr("user")?),
            ("is_default", o(py, 1)?),
            ("name", differs_from(py, &doc.getattr("name")?)?),
        ],
    )?;
    let or_filters = kw(
        py,
        &[
            (
                "applicable_for",
                cstr_obj(py, &doc.getattr("applicable_for")?)?,
            ),
            ("apply_to_all_doctypes", o(py, 1)?),
        ],
    )?;
    let overlap = get_all(
        py,
        &[
            ("filters", filters.into_any()),
            ("or_filters", or_filters.into_any()),
            ("limit", o(py, 1)?),
        ],
    )?;
    if overlap.is_truthy()? {
        let link = frappe(py)?.getattr("get_desk_link")?.call1((
            doc.getattr("doctype")?,
            overlap.get_item(0)?.getattr("name")?,
        ))?;
        let msg = tr(py, "{0} has already assigned default value for {1}.")?
            .call_method1("format", (link, allow))?;
        return Err(throw(py, &msg, None, None));
    }
    Ok(())
}

/// `on_update` and `on_trash` (user_permission.py:38-44): the user's entry of the shared hash goes at
/// once, and the user's browsers are told after the commit.
#[pyfunction]
fn user_permission_changed(doc: Bound<'_, PyAny>) -> PyResult<()> {
    let py = doc.py();
    let f = frappe(py)?;
    let user = doc.getattr("user")?;
    f.getattr("cache")?
        .call_method1("hdel", ("user_permissions", &user))?;
    f.getattr("publish_realtime")?.call(
        ("update_user_permissions",),
        Some(&kw(py, &[("user", user), ("after_commit", b(py, true))])?),
    )?;
    Ok(())
}

/// `user_permission_exists(user, allow, for_value, applicable_for=None)` (user_permission.py:155-163): the
/// first rule for the value, by what the shared hash says.
#[pyfunction]
fn user_permission_user_permission_exists<'py>(
    py: Python<'py>,
    user: Bound<'py, PyAny>,
    allow: Bound<'py, PyAny>,
    for_value: Bound<'py, PyAny>,
    applicable_for: Bound<'py, PyAny>,
) -> R<'py> {
    let rules = mattr(py, MODULE, "get_user_permissions")?
        .call1((user,))?
        .call_method1("get", (allow, PyList::empty(py)))?;
    for rule in rules.try_iter()? {
        let rule = rule?;
        if rule.get_item("doc")?.eq(&for_value)?
            && rule
                .call_method1("get", ("applicable_for",))?
                .eq(&applicable_for)?
        {
            return Ok(rule);
        }
    }
    Ok(none(py))
}

fn only_system_manager(py: Python<'_>) -> PyResult<()> {
    frappe(py)?
        .getattr("only_for")?
        .call1(("System Manager",))?;
    Ok(())
}

/// `check_applicable_doc_perm(user, doctype, docname)` (user_permission.py:201-230).
#[pyfunction]
fn user_permission_check_applicable_doc_perm<'py>(
    py: Python<'py>,
    user: Bound<'py, PyAny>,
    doctype: Bound<'py, PyAny>,
    docname: Bound<'py, PyAny>,
) -> R<'py> {
    only_system_manager(py)?;
    let filters = kw(
        py,
        &[
            ("user", user),
            ("allow", doctype.clone()),
            ("for_value", docname),
        ],
    )?;
    let whole = filters.copy()?;
    whole.set_item("apply_to_all_doctypes", 1)?;
    let everywhere = get_all(
        py,
        &[
            ("fields", PyList::new(py, ["name"])?.into_any()),
            ("filters", whole.into_any()),
            ("limit", o(py, 1)?),
        ],
    )?;
    if everywhere.is_truthy()? {
        return mattr(py, MODULE, "get_linked_doctypes")?
            .call1((doctype,))?
            .call_method0("keys");
    }
    let applicable = PyList::empty(py);
    let rows = get_all(
        py,
        &[
            ("fields", PyList::new(py, ["applicable_for"])?.into_any()),
            ("filters", filters.into_any()),
        ],
    )?;
    for row in rows.try_iter()? {
        applicable.append(row?.getattr("applicable_for")?)?;
    }
    Ok(applicable.into_any())
}

/// `clear_user_permissions(user, for_doctype)` (user_permission.py:233-248).
#[pyfunction]
fn user_permission_clear_user_permissions<'py>(
    py: Python<'py>,
    user: Bound<'py, PyAny>,
    for_doctype: Bound<'py, PyAny>,
) -> R<'py> {
    only_system_manager(py)?;
    let counted = kw(
        py,
        &[("user", user.clone()), ("allow", for_doctype.clone())],
    )?;
    let total = db(py)?.call_method1("count", (DOCTYPE, counted))?;
    if total.is_truthy()? {
        let filters = kw(py, &[("allow", for_doctype), ("user", user)])?;
        db(py)?.call_method1("delete", (DOCTYPE, filters))?;
        frappe(py)?.getattr("clear_cache")?.call0()?;
    }
    Ok(total)
}

/// `add_user_permissions(data)` (user_permission.py:289-337): a rule for every DocType, or one for each
/// DocType that is asked for, in place of the rules of the other kind.
#[pyfunction]
fn user_permission_add_user_permissions<'py>(
    py: Python<'py>,
    data: Bound<'py, PyAny>,
) -> PyResult<i64> {
    only_system_manager(py)?;
    let data = if data.is_instance_of::<PyString>() {
        mattr(py, "json", "loads")?.call1((data,))?
    } else {
        data
    };
    let data = frappe(py)?.getattr("_dict")?.call1((data,))?;
    let at = |key: &str| data.getattr(key);
    let call = |name: &str, args: Bound<'py, pyo3::types::PyTuple>| -> R<'py> {
        mattr(py, MODULE, name)?.call1(args)
    };
    let (user, doctype, docname) = (at("user")?, at("doctype")?, at("docname")?);
    let applied = call(
        "check_applicable_doc_perm",
        (&user, &doctype, &docname).into_pyobject(py)?,
    )?;
    let whole = kw(
        py,
        &[
            ("user", user.clone()),
            ("allow", doctype.clone()),
            ("for_value", docname.clone()),
            ("apply_to_all_doctypes", o(py, 1)?),
        ],
    )?;
    let exists = db(py)?
        .call_method1("exists", (DOCTYPE, whole))?
        .is_truthy()?;
    let insert = |extra: Pairs<'_, 'py>| -> PyResult<()> {
        mattr(py, MODULE, "insert_user_perm")?.call(
            (
                &user,
                &doctype,
                &docname,
                at("is_default")?,
                at("hide_descendants")?,
            ),
            Some(&kw(py, extra)?),
        )?;
        Ok(())
    };
    let to_all = at("apply_to_all_doctypes")?.eq(1)?;
    if to_all && !exists {
        call(
            "remove_applicable",
            (&applied, &user, &doctype, &docname).into_pyobject(py)?,
        )?;
        insert(&[("apply_to_all", o(py, 1)?)])?;
        return Ok(1);
    }
    let wanted = at("applicable_doctypes")?;
    if wanted.len()? > 0 && !to_all {
        call(
            "remove_apply_to_all",
            (&user, &doctype, &docname).into_pyobject(py)?,
        )?;
        call(
            "update_applicable",
            (&applied, &wanted, &user, &doctype, &docname).into_pyobject(py)?,
        )?;
        for applicable in wanted.try_iter()? {
            let applicable = applicable?;
            if !applied.contains(&applicable)? || exists {
                insert(&[("applicable", applicable)])?;
            }
        }
        return Ok(1);
    }
    Ok(0)
}

/// `insert_user_perm(...)` (user_permission.py:340-354).
#[pyfunction]
#[allow(clippy::too_many_arguments)]
fn user_permission_insert_user_perm<'py>(
    py: Python<'py>,
    user: Bound<'py, PyAny>,
    doctype: Bound<'py, PyAny>,
    docname: Bound<'py, PyAny>,
    is_default: Bound<'py, PyAny>,
    hide_descendants: Bound<'py, PyAny>,
    applicable: Bound<'py, PyAny>,
) -> PyResult<()> {
    let doc = frappe(py)?.getattr("new_doc")?.call1((DOCTYPE,))?;
    doc.setattr("user", user)?;
    doc.setattr("allow", doctype)?;
    doc.setattr("for_value", docname)?;
    doc.setattr("is_default", is_default)?;
    doc.setattr("hide_descendants", hide_descendants)?;
    if applicable.is_truthy()? {
        doc.setattr("applicable_for", applicable)?;
        doc.setattr("apply_to_all_doctypes", 0)?;
    } else {
        doc.setattr("apply_to_all_doctypes", 1)?;
    }
    doc.call_method0("insert")?;
    Ok(())
}

/// `frappe.db.delete("User Permission", {<key>: <value>, for_value, allow, user})`.
fn delete_rule<'py>(
    py: Python<'py>,
    key: &str,
    value: Bound<'py, PyAny>,
    user: &Bound<'py, PyAny>,
    doctype: &Bound<'py, PyAny>,
    docname: &Bound<'py, PyAny>,
) -> PyResult<()> {
    let filters = kw(
        py,
        &[
            (key, value),
            ("for_value", docname.clone()),
            ("allow", doctype.clone()),
            ("user", user.clone()),
        ],
    )?;
    db(py)?.call_method1("delete", (DOCTYPE, filters))?;
    Ok(())
}

/// `remove_applicable(perm_applied_docs, user, doctype, docname)` (user_permission.py:357-367).
#[pyfunction]
fn user_permission_remove_applicable<'py>(
    py: Python<'py>,
    applied: Bound<'py, PyAny>,
    user: Bound<'py, PyAny>,
    doctype: Bound<'py, PyAny>,
    docname: Bound<'py, PyAny>,
) -> PyResult<()> {
    for applicable_for in applied.try_iter()? {
        delete_rule(
            py,
            "applicable_for",
            applicable_for?,
            &user,
            &doctype,
            &docname,
        )?;
    }
    Ok(())
}

/// `remove_apply_to_all(user, doctype, docname)` (user_permission.py:370-379).
#[pyfunction]
fn user_permission_remove_apply_to_all<'py>(
    py: Python<'py>,
    user: Bound<'py, PyAny>,
    doctype: Bound<'py, PyAny>,
    docname: Bound<'py, PyAny>,
) -> PyResult<()> {
    delete_rule(
        py,
        "apply_to_all_doctypes",
        o(py, 1)?,
        &user,
        &doctype,
        &docname,
    )
}

/// `update_applicable(already_applied, to_apply, user, doctype, docname)` (user_permission.py:382-393).
#[pyfunction]
fn user_permission_update_applicable<'py>(
    py: Python<'py>,
    applied: Bound<'py, PyAny>,
    to_apply: Bound<'py, PyAny>,
    user: Bound<'py, PyAny>,
    doctype: Bound<'py, PyAny>,
    docname: Bound<'py, PyAny>,
) -> PyResult<()> {
    for old in applied.try_iter()? {
        let old = old?;
        if !to_apply.contains(&old)? {
            delete_rule(py, "applicable_for", old, &user, &doctype, &docname)?;
        }
    }
    Ok(())
}

/// `frappe.permissions.add_user_permission(...)` (permissions.py:608-633).
#[pyfunction]
#[allow(clippy::too_many_arguments)]
fn perm_add_user_permission<'py>(
    py: Python<'py>,
    doctype: Bound<'py, PyAny>,
    name: Bound<'py, PyAny>,
    user: Bound<'py, PyAny>,
    ignore_permissions: Bound<'py, PyAny>,
    applicable_for: Bound<'py, PyAny>,
    is_default: Bound<'py, PyAny>,
    hide_descendants: Bound<'py, PyAny>,
) -> PyResult<()> {
    if mattr(py, MODULE, "user_permission_exists")?
        .call1((&user, &doctype, &name, &applicable_for))?
        .is_truthy()?
    {
        return Ok(());
    }
    let f = frappe(py)?;
    if !db(py)?
        .call_method1("exists", (&doctype, &name))?
        .is_truthy()?
    {
        let msg = tr(py, "{0} {1} not found")?
            .call_method1("format", (f.getattr("_")?.call1((&doctype,))?, &name))?;
        return Err(throw(py, &msg, Some("DoesNotExistError"), None));
    }
    let everywhere = i64::from(!applicable_for.is_truthy()?);
    f.getattr("get_doc")?
        .call(
            (),
            Some(&kw(
                py,
                &[
                    ("doctype", s(py, DOCTYPE)),
                    ("user", user),
                    ("allow", doctype),
                    ("for_value", name),
                    ("is_default", is_default),
                    ("applicable_for", applicable_for),
                    ("apply_to_all_doctypes", o(py, everywhere)?),
                    ("hide_descendants", hide_descendants),
                ],
            )?),
        )?
        .call_method(
            "insert",
            (),
            Some(&kw(py, &[("ignore_permissions", ignore_permissions)])?),
        )?;
    Ok(())
}

/// `frappe.permissions.remove_user_permission(...)` (permissions.py:636-642).
#[pyfunction]
fn perm_remove_user_permission<'py>(
    py: Python<'py>,
    doctype: Bound<'py, PyAny>,
    name: Bound<'py, PyAny>,
    user: Bound<'py, PyAny>,
    ignore_permissions: Bound<'py, PyAny>,
) -> PyResult<()> {
    let filters = kw(
        py,
        &[("user", user), ("allow", doctype), ("for_value", name)],
    )?;
    let found = db(py)?.call_method1("get_value", (DOCTYPE, filters))?;
    frappe(py)?.getattr("delete_doc")?.call(
        (DOCTYPE, found),
        Some(&kw(
            py,
            &[
                ("force", b(py, true)),
                ("ignore_permissions", ignore_permissions),
            ],
        )?),
    )?;
    Ok(())
}

/// `frappe.permissions.clear_user_permissions_for_doctype(doctype, user=None)` (permissions.py:645-651).
#[pyfunction]
fn perm_clear_user_permissions_for_doctype<'py>(
    py: Python<'py>,
    doctype: Bound<'py, PyAny>,
    user: Bound<'py, PyAny>,
) -> PyResult<()> {
    let filters = PyDict::new(py);
    filters.set_item("allow", doctype)?;
    if user.is_truthy()? {
        filters.set_item("user", user)?;
    }
    let rows = get_all(py, &[("filters", filters.into_any())])?;
    for row in rows.try_iter()? {
        frappe(py)?.getattr("delete_doc")?.call(
            (DOCTYPE, row?.getattr("name")?),
            Some(&kw(py, &[("force", b(py, true))])?),
        )?;
    }
    Ok(())
}

/// `frappe.get_desk_link(doctype, name, show_title_with_name=False, open_in_new_tab=False)`
/// (frappe:frappe/__init__.py:1517-1540).
#[pyfunction]
fn perm_get_desk_link<'py>(
    py: Python<'py>,
    doctype: Bound<'py, PyAny>,
    name: Bound<'py, PyAny>,
    show_title_with_name: Bound<'py, PyAny>,
    open_in_new_tab: Bound<'py, PyAny>,
) -> R<'py> {
    let f = frappe(py)?;
    let field = f
        .getattr("get_meta")?
        .call1((&doctype,))?
        .call_method0("get_title_field")?;
    let title = f.getattr("get_value")?.call1((&doctype, &name, field))?;
    let both = show_title_with_name.is_truthy()? && name.ne(&title)?;
    let html = if both {
        r#"<a href="/desk/{doctype}/{encoded_name}"{target} style="font-weight: bold;">{doctype_local} {name}: {title_local}</a>"#
    } else {
        r#"<a href="/desk/{doctype}/{encoded_name}"{target} style="font-weight: bold;">{doctype_local} {title_local}</a>"#
    };
    let target = if open_in_new_tab.is_truthy()? {
        r#" target="_blank""#
    } else {
        ""
    };
    let slug = mattr(py, "frappe.desk.utils", "slug")?.call1((&doctype,))?;
    let encoded = mattr(py, "urllib.parse", "quote")?.call(
        (cstr_obj(py, &name)?,),
        Some(&kw(py, &[("safe", s(py, ""))])?),
    )?;
    let translate = f.getattr("_")?;
    s(py, html).call_method(
        "format",
        (),
        Some(&kw(
            py,
            &[
                (
                    "doctype",
                    mattr(py, "frappe.utils.data", "quoted")?.call1((slug,))?,
                ),
                ("name", name),
                ("encoded_name", encoded),
                ("doctype_local", translate.call1((&doctype,))?),
                ("title_local", translate.call1((title,))?),
                ("target", s(py, target)),
            ],
        )?),
    )
}

pub(crate) fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(
        user_permission_validate_user_permission,
        m
    )?)?;
    m.add_function(wrap_pyfunction!(
        user_permission_validate_default_permission,
        m
    )?)?;
    m.add_function(wrap_pyfunction!(user_permission_changed, m)?)?;
    m.add_function(wrap_pyfunction!(user_permission_user_permission_exists, m)?)?;
    m.add_function(wrap_pyfunction!(
        user_permission_check_applicable_doc_perm,
        m
    )?)?;
    m.add_function(wrap_pyfunction!(user_permission_clear_user_permissions, m)?)?;
    m.add_function(wrap_pyfunction!(user_permission_add_user_permissions, m)?)?;
    m.add_function(wrap_pyfunction!(user_permission_insert_user_perm, m)?)?;
    m.add_function(wrap_pyfunction!(user_permission_remove_applicable, m)?)?;
    m.add_function(wrap_pyfunction!(user_permission_remove_apply_to_all, m)?)?;
    m.add_function(wrap_pyfunction!(user_permission_update_applicable, m)?)?;
    m.add_function(wrap_pyfunction!(perm_add_user_permission, m)?)?;
    m.add_function(wrap_pyfunction!(perm_remove_user_permission, m)?)?;
    m.add_function(wrap_pyfunction!(
        perm_clear_user_permissions_for_doctype,
        m
    )?)?;
    m.add_function(wrap_pyfunction!(perm_get_desk_link, m)?)?;
    Ok(())
}
