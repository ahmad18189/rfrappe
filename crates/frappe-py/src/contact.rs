//! BOT-03 batch 6b1: the Contact controller (frappe:frappe/contacts/doctype/contact/contact.py) with
//! the functions of its module, `deduplicate_dynamic_links` (frappe:frappe/core/doctype/dynamic_link/
//! dynamic_link.py:32-44), and the two hooks of Google Contacts that every save of a Contact runs
//! (frappe:frappe/integrations/doctype/google_contacts/google_contacts.py:213, 254).
//!
//! Each kernel is one method or function of stock's; it calls the document's other methods and the names
//! of stock's module by name, so that an override runs as in stock.
//!
//! Not built, and failing visibly: a Contact's vCard and sending a Contact to Google.

use crate::desk_assign::{b, bold, db, mattr, none, o, throw, tr};
use crate::utils::{builtin, cstr_obj, frappe, kw, not_built, s, R};
use pyo3::basic::CompareOp;
use pyo3::prelude::*;
use pyo3::types::{PyDict, PyList, PySet, PyTuple};

pub(crate) const CONTACT: &str = "frappe.contacts.doctype.contact.contact";

/// A name of contact.py, looked up when it is used, as stock's methods do.
fn here<'py>(py: Python<'py>, name: &str) -> R<'py> {
    mattr(py, CONTACT, name)
}

fn on(doc: &Bound<'_, PyAny>, field: &str) -> PyResult<bool> {
    doc.getattr(field)?.is_truthy()
}

pub(crate) fn get<'py>(obj: &Bound<'py, PyAny>, key: &str) -> R<'py> {
    obj.call_method1("get", (key,))
}

/// `cstr(value).strip()`.
pub(crate) fn stripped<'py>(value: &Bound<'py, PyAny>) -> R<'py> {
    cstr_obj(value.py(), value)?.call_method0("strip")
}

pub(crate) fn dict<'py>(
    py: Python<'py>,
    pairs: &[(&str, Bound<'py, PyAny>)],
) -> PyResult<Bound<'py, PyDict>> {
    kw(py, pairs)
}

/// The `==` operator, which PyPika overloads into a criterion.
fn eq_op<'py>(a: &Bound<'py, PyAny>, other: impl IntoPyObject<'py>) -> R<'py> {
    a.rich_compare(other, CompareOp::Eq)
}

/// `(link.link_doctype, link.link_name)`.
fn pair<'py>(link: &Bound<'py, PyAny>) -> PyResult<Bound<'py, PyTuple>> {
    PyTuple::new(
        link.py(),
        [link.getattr("link_doctype")?, link.getattr("link_name")?],
    )
}

// ---- Dynamic Link ----------------------------------------------------------------------------------

/// `deduplicate_dynamic_links(doc)` (dynamic_link.py:32-44).
#[pyfunction]
fn dynamic_link_deduplicate(doc: Bound<'_, PyAny>) -> PyResult<()> {
    let py = doc.py();
    let links = PyList::empty(py);
    let mut duplicate = false;
    let rows = doc.getattr("links")?;
    if rows.is_truthy()? {
        for l in rows.try_iter()? {
            let t = pair(&l?)?;
            if links.contains(&t)? {
                duplicate = true;
            } else {
                links.append(t)?;
            }
        }
    }
    if duplicate {
        doc.setattr("links", PyList::empty(py))?;
        for l in links.iter() {
            let row = dict(
                py,
                &[
                    ("link_doctype", l.get_item(0)?),
                    ("link_name", l.get_item(1)?),
                ],
            )?;
            doc.call_method1("append", ("links", row))?;
        }
    }
    Ok(())
}

// ---- the controller --------------------------------------------------------------------------------

/// `autoname` (contact.py:54-63).
#[pyfunction]
fn contact_autoname(doc: Bound<'_, PyAny>) -> PyResult<()> {
    let py = doc.py();
    doc.setattr("name", doc.call_method0("_get_full_name")?)?;
    // the name of the first party it is linked to
    if let Some(link) = doc.getattr("links")?.try_iter()?.next() {
        let party = stripped(&link?.getattr("link_name")?)?;
        doc.setattr("name", doc.getattr("name")?.add("-")?.add(party)?)?;
    }
    let taken = db(py)?.call_method1("exists", ("Contact", doc.getattr("name")?))?;
    if taken.is_truthy()? {
        let name =
            here(py, "append_number_if_name_exists")?.call1(("Contact", doc.getattr("name")?))?;
        doc.setattr("name", name)?;
    }
    Ok(())
}

/// `validate` (:65-78).
#[pyfunction]
fn contact_validate(doc: Bound<'_, PyAny>) -> PyResult<()> {
    let py = doc.py();
    doc.setattr("full_name", doc.call_method0("_get_full_name")?)?;
    doc.call_method0("set_primary_email")?;
    doc.call_method1("set_primary", ("phone",))?;
    doc.call_method1("set_primary", ("mobile_no",))?;
    doc.call_method0("set_user")?;
    here(py, "set_link_title")?.call1((&doc,))?;
    here(py, "deduplicate_dynamic_links")?.call1((&doc,))?;
    doc.call_method0("validate_primary_contact")?;
    if get(&doc, "sync_with_google_contacts")?.is_truthy()?
        && !get(&doc, "google_contacts")?.is_truthy()?
    {
        let msg = tr(
            py,
            "Select Google Contacts to which contact should be synced.",
        )?;
        return Err(throw(py, &msg, None, None));
    }
    Ok(())
}

/// `validate_primary_contact` (:80-92). `links` is a Python set, as in stock: its order is the order of
/// the conditions.
#[pyfunction]
fn contact_validate_primary(doc: Bound<'_, PyAny>) -> PyResult<()> {
    let py = doc.py();
    if !on(&doc, "is_primary_contact")? {
        return Ok(());
    }
    let links = PySet::empty(py)?;
    for link in doc.getattr("links")?.try_iter()? {
        links.add(pair(&link?)?)?;
    }
    if links.is_empty() {
        return Ok(());
    }
    doc.call_method1("_lock_linked_documents", (&links,))?;
    let primary = doc.call_method1("_get_linked_primary_contacts", (&links,))?;
    if primary.is_truthy()? {
        let names = PyList::new(py, [s(py, "in"), primary])?;
        db(py)?.call_method1(
            "set_value",
            (
                "Contact",
                dict(py, &[("name", names.into_any())])?,
                "is_primary_contact",
                0,
            ),
        )?;
    }
    Ok(())
}

/// `_lock_linked_documents` (:94-107): in the order of DocType and name, so that two saves lock alike.
#[pyfunction]
fn contact_lock_linked_documents(py: Python<'_>, links: Bound<'_, PyAny>) -> PyResult<()> {
    let by_doctype = PyDict::new(py);
    for link in links.try_iter()? {
        let (doctype, name): (Bound<'_, PyAny>, Bound<'_, PyAny>) = link?.extract()?;
        by_doctype
            .call_method1("setdefault", (doctype, PySet::empty(py)?))?
            .call_method1("add", (name,))?;
    }
    let sorted = builtin(py, "sorted")?;
    let qb = frappe(py)?.getattr("qb")?;
    for item in sorted.call1((by_doctype.items(),))?.try_iter()? {
        let (doctype, names): (Bound<'_, PyAny>, Bound<'_, PyAny>) = item?.extract()?;
        let within = PyList::new(py, [s(py, "in"), sorted.call1((names,))?])?;
        let args = dict(
            py,
            &[
                ("fields", PyList::new(py, ["name"])?.into_any()),
                (
                    "filters",
                    dict(py, &[("name", within.into_any())])?.into_any(),
                ),
                ("order_by", s(py, "name")),
                ("for_update", b(py, true)),
            ],
        )?;
        qb.call_method("get_query", (doctype,), Some(&args))?
            .call_method0("run")?;
    }
    Ok(())
}

/// `_get_linked_primary_contacts` (:109-129).
#[pyfunction]
fn contact_get_linked_primary<'py>(doc: Bound<'py, PyAny>, links: Bound<'py, PyAny>) -> R<'py> {
    let py = doc.py();
    let qb = frappe(py)?.getattr("qb")?;
    let contact = qb.call_method1("DocType", ("Contact",))?;
    let link = qb.call_method1("DocType", ("Dynamic Link",))?;
    let mut any: Option<Bound<'_, PyAny>> = None;
    for item in links.try_iter()? {
        let (doctype, name): (Bound<'_, PyAny>, Bound<'_, PyAny>) = item?.extract()?;
        let one = eq_op(&link.getattr("link_doctype")?, doctype)?
            .bitand(eq_op(&link.getattr("link_name")?, name)?)?;
        any = Some(match any {
            None => one,
            Some(before) => before.bitor(one)?,
        });
    }
    let name = contact.getattr("name")?;
    let query = qb
        .call_method1("from_", (&contact,))?
        .call_method1("join", (&link,))?
        .call_method1("on", (eq_op(&link.getattr("parent")?, &name)?,))?
        .call_method1("select", (&name,))?
        .call_method0("distinct")?
        .call_method1(
            "where",
            (eq_op(&contact.getattr("is_primary_contact")?, 1)?,),
        )?
        .call_method1(
            "where",
            (name.rich_compare(doc.getattr("name")?, CompareOp::Ne)?,),
        )?
        .call_method1("where", (eq_op(&link.getattr("parenttype")?, "Contact")?,))?
        .call_method1("where", (eq_op(&link.getattr("parentfield")?, "links")?,))?
        .call_method1("where", (any.unwrap_or_else(|| none(py)),))?;
    query.call_method("run", (), Some(&dict(py, &[("pluck", b(py, true))])?))
}

/// `set_user` (:131-133).
#[pyfunction]
fn contact_set_user(doc: Bound<'_, PyAny>) -> PyResult<()> {
    let py = doc.py();
    if !on(&doc, "user")? && on(&doc, "email_id")? {
        let of = dict(py, &[("email", doc.getattr("email_id")?)])?;
        doc.setattr("user", db(py)?.call_method1("get_value", ("User", of))?)?;
    }
    Ok(())
}

/// `get_link_for` (:135-141).
#[pyfunction]
fn contact_get_link_for<'py>(doc: Bound<'py, PyAny>, link_doctype: Bound<'py, PyAny>) -> R<'py> {
    for link in doc.getattr("links")?.try_iter()? {
        let link = link?;
        if link.getattr("link_doctype")?.eq(&link_doctype)? {
            return link.getattr("link_name");
        }
    }
    Ok(none(doc.py()))
}

/// `has_link` of Contact (:143-146) and Address (address.py:107-110): True, or nothing.
#[pyfunction]
fn contact_has_link<'py>(
    doc: Bound<'py, PyAny>,
    doctype: Bound<'py, PyAny>,
    name: Bound<'py, PyAny>,
) -> R<'py> {
    let py = doc.py();
    for link in doc.getattr("links")?.try_iter()? {
        let link = link?;
        if link.getattr("link_doctype")?.eq(&doctype)? && link.getattr("link_name")?.eq(&name)? {
            return Ok(b(py, true));
        }
    }
    Ok(none(py))
}

/// `has_common_link` of Contact (:148-152) and Address (address.py:112-118), which answers `False` where
/// Contact answers nothing.
#[pyfunction]
fn contact_has_common_link(doc: Bound<'_, PyAny>, other: Bound<'_, PyAny>) -> PyResult<bool> {
    let theirs = PyList::empty(doc.py());
    for link in other.getattr("links")?.try_iter()? {
        theirs.append(pair(&link?)?)?;
    }
    for link in doc.getattr("links")?.try_iter()? {
        if theirs.contains(pair(&link?)?)? {
            return Ok(true);
        }
    }
    Ok(false)
}

/// What `add_email` (:154-159) and `add_phone` (:161-173) share: no second row with the value.
#[pyfunction]
fn contact_add_row(
    doc: Bound<'_, PyAny>,
    child: &str,
    table: &str,
    field: &str,
    row: Bound<'_, PyAny>,
    autosave: Bound<'_, PyAny>,
) -> PyResult<()> {
    let py = doc.py();
    let same = dict(
        py,
        &[
            (field, row.get_item(field)?),
            ("parent", doc.getattr("name")?),
        ],
    )?;
    if db(py)?.call_method1("exists", (child, same))?.is_truthy()? {
        return Ok(());
    }
    doc.call_method1("append", (table, row))?;
    if autosave.is_truthy()? {
        doc.call_method(
            "save",
            (),
            Some(&dict(py, &[("ignore_permissions", b(py, true))])?),
        )?;
    }
    Ok(())
}

/// `_("Only one {0} can be set as primary.").format(frappe.bold(label))`, thrown.
fn only_one(py: Python<'_>, label: &Bound<'_, PyAny>) -> PyErr {
    let msg = || {
        tr(py, "Only one {0} can be set as primary.")?.call_method1("format", (bold(py, label)?,))
    };
    match msg() {
        Ok(msg) => throw(py, &msg, None, None),
        Err(e) => e,
    }
}

/// `set_primary_email` (:175-194).
#[pyfunction]
fn contact_set_primary_email(doc: Bound<'_, PyAny>) -> PyResult<()> {
    let py = doc.py();
    let rows = doc.getattr("email_ids")?;
    if !rows.is_truthy()? {
        return doc.setattr("email_id", "");
    }
    let mut marked = 0;
    for email in rows.try_iter()? {
        if on(&email?, "is_primary")? {
            marked += 1;
        }
    }
    if marked > 1 {
        return Err(only_one(py, &tr(py, "Email ID")?));
    }
    if rows.len()? == 1 {
        rows.get_item(0)?.setattr("is_primary", 1)?;
    }
    for d in doc.getattr("email_ids")?.try_iter()? {
        let d = d?;
        if d.getattr("is_primary")?.eq(1)? {
            let email = d.getattr("email_id")?.call_method0("strip")?;
            return doc.setattr("email_id", email);
        }
    }
    doc.setattr("email_id", "")
}

/// `set_primary(fieldname)` (:196-219), of `phone` and `mobile_no`.
#[pyfunction]
fn contact_set_primary(doc: Bound<'_, PyAny>, fieldname: Bound<'_, PyAny>) -> PyResult<()> {
    let py = doc.py();
    let rows = doc.getattr("phone_nos")?;
    let store = |value: Bound<'_, PyAny>| -> PyResult<()> {
        crate::utils::builtin(py, "setattr")?.call1((&doc, &fieldname, value))?;
        Ok(())
    };
    if rows.len()? == 0 {
        return store(s(py, ""));
    }
    let field = s(py, "is_primary_").add(&fieldname)?;
    let field: String = field.extract()?;
    let mut marked = 0;
    for phone in rows.try_iter()? {
        if get(&phone?, &field)?.is_truthy()? {
            marked += 1;
        }
    }
    if marked > 1 {
        let label = frappe(py)?.getattr("unscrub")?.call1((&fieldname,))?;
        return Err(only_one(py, &label));
    }
    for d in rows.try_iter()? {
        let d = d?;
        if get(&d, &field)?.eq(1)? {
            return store(d.getattr("phone")?);
        }
    }
    store(s(py, ""))
}

// ---- the functions of contact.py -------------------------------------------------------------------

/// `get_full_name(first, middle, last, company)` (:514-524).
#[pyfunction]
#[pyo3(signature = (first=None, middle=None, last=None, company=None))]
fn contact_get_full_name<'py>(
    py: Python<'py>,
    first: Option<Bound<'py, PyAny>>,
    middle: Option<Bound<'py, PyAny>>,
    last: Option<Bound<'py, PyAny>>,
    company: Option<Bound<'py, PyAny>>,
) -> R<'py> {
    let parts = PyList::empty(py);
    for part in [first, middle, last].into_iter().flatten() {
        let part = stripped(&part)?;
        if part.is_truthy()? {
            parts.append(part)?;
        }
    }
    let name = s(py, " ").call_method1("join", (parts,))?;
    match company {
        Some(company) if !name.is_truthy()? && company.is_truthy()? => Ok(company),
        _ => Ok(name),
    }
}

/// `get_default_contact(doctype, name)` (:317-339).
#[pyfunction]
fn contact_get_default<'py>(
    py: Python<'py>,
    doctype: Bound<'py, PyAny>,
    name: Bound<'py, PyAny>,
) -> R<'py> {
    let out = db(py)?.call_method(
        "sql",
        (
            "select parent,
			IFNULL((select is_primary_contact from tabContact c where c.name = dl.parent), 0)
				as is_primary_contact
		from
			`tabDynamic Link` dl
		where
			dl.link_doctype=%s and
			dl.link_name=%s and
			dl.parenttype = 'Contact' ",
            (doctype, name),
        ),
        Some(&dict(py, &[("as_dict", b(py, true))])?),
    )?;
    if !out.is_truthy()? {
        return Ok(none(py));
    }
    for contact in out.try_iter()? {
        let contact = contact?;
        if on(&contact, "is_primary_contact")? {
            return contact.getattr("parent");
        }
    }
    out.get_item(0)?.getattr("parent")
}

/// `frappe.get_doc("Contact", contact)` and its `check_permission()`.
fn permitted<'py>(py: Python<'py>, contact: &Bound<'py, PyAny>) -> R<'py> {
    let doc = frappe(py)?
        .getattr("get_doc")?
        .call1(("Contact", contact))?;
    doc.call_method0("check_permission")?;
    Ok(doc)
}

/// `invite_user(contact)` (:343-361): a User, whose insert says itself what is not built.
#[pyfunction]
fn contact_invite_user<'py>(py: Python<'py>, contact: Bound<'py, PyAny>) -> R<'py> {
    let contact = permitted(py, &contact)?;
    if !on(&contact, "email_id")? {
        let msg = tr(py, "Please set Email Address")?;
        return Err(throw(py, &msg, None, None));
    }
    let user = dict(
        py,
        &[
            ("doctype", s(py, "User")),
            ("first_name", contact.getattr("first_name")?),
            ("last_name", contact.getattr("last_name")?),
            ("email", contact.getattr("email_id")?),
            ("user_type", s(py, "Website User")),
            ("send_welcome_email", o(py, 1)?),
        ],
    )?;
    frappe(py)?
        .getattr("get_doc")?
        .call1((user,))?
        .call_method0("insert")?
        .getattr("name")
}

/// `get_contact_details(contact)` (:365-377).
#[pyfunction]
fn contact_get_details<'py>(py: Python<'py>, contact: Bound<'py, PyAny>) -> R<'py> {
    let contact = permitted(py, &contact)?;
    let out = PyDict::new(py);
    for (key, field) in [
        ("contact_person", "name"),
        ("contact_display", "full_name"),
        ("contact_email", "email_id"),
        ("contact_mobile", "mobile_no"),
        ("contact_phone", "phone"),
        ("contact_designation", "designation"),
        ("contact_department", "department"),
    ] {
        out.set_item(key, get(&contact, field)?)?;
    }
    Ok(out.into_any())
}

/// `update_contact(doc, method)` (:380-389), which ERPNext hooks to a new User.
#[pyfunction]
fn contact_update_from_user(doc: Bound<'_, PyAny>) -> PyResult<()> {
    let py = doc.py();
    let of = dict(py, &[("email_id", doc.getattr("name")?)])?;
    let name = db(py)?.call_method1("get_value", ("Contact", of))?;
    if !name.is_truthy()? {
        return Ok(());
    }
    let contact = frappe(py)?.getattr("get_doc")?.call1(("Contact", name))?;
    for key in ["first_name", "last_name", "phone"] {
        let value = get(&doc, key)?;
        if value.is_truthy()? {
            contact.call_method1("set", (key, value))?;
        }
    }
    contact
        .getattr("flags")?
        .setattr("ignore_mandatory", true)?;
    contact.call_method(
        "save",
        (),
        Some(&dict(py, &[("ignore_permissions", b(py, true))])?),
    )?;
    Ok(())
}

/// `contact_query` (:394-430).
#[pyfunction]
fn contact_query<'py>(
    py: Python<'py>,
    txt: Bound<'py, PyAny>,
    searchfield: Bound<'py, PyAny>,
    start: Bound<'py, PyAny>,
    page_len: Bound<'py, PyAny>,
    filters: Bound<'py, PyAny>,
) -> R<'py> {
    let f = frappe(py)?;
    let database = db(py)?;
    let field = f
        .getattr("get_meta")?
        .call1(("Contact",))?
        .call_method1("get_field", (&searchfield,))?;
    if !field.is_truthy()?
        && !database
            .getattr("DEFAULT_COLUMNS")?
            .contains(&searchfield)?
    {
        return Ok(PyList::empty(py).into_any());
    }
    let link_doctype = filters.call_method1("pop", ("link_doctype", none(py)))?;
    let link_name = filters.call_method1("pop", ("link_name", none(py)))?;
    let match_cond = mattr(py, "frappe.desk.reportview", "get_match_cond")?.call1(("Contact",))?;
    let query = format!(
        "select
			`tabContact`.name, `tabContact`.full_name, `tabContact`.company_name
		from
			`tabContact`, `tabDynamic Link`
		where
			`tabDynamic Link`.parent = `tabContact`.name and
			`tabDynamic Link`.parenttype = 'Contact' and
			`tabDynamic Link`.link_doctype = %(link_doctype)s and
			`tabDynamic Link`.link_name = %(link_name)s and
			`tabContact`.`{}` like %(txt)s
			{}
		order by
			if(locate(%(_txt)s, `tabContact`.full_name), locate(%(_txt)s, `tabContact`.company_name), 99999),
			`tabContact`.idx desc, `tabContact`.full_name
		limit %(start)s, %(page_len)s ",
        searchfield.str()?,
        match_cond.str()?,
    );
    let like = s(py, "%").add(&txt)?.add("%")?;
    let values = dict(
        py,
        &[
            ("txt", like),
            ("_txt", txt.call_method1("replace", ("%", ""))?),
            ("start", start),
            ("page_len", page_len),
            ("link_name", link_name),
            ("link_doctype", link_doctype),
        ],
    )?;
    database.call_method1("sql", (query, values))
}

/// `address_query(links)` of contact.py (:434-466).
#[pyfunction]
fn contact_address_query<'py>(py: Python<'py>, links: Bound<'py, PyAny>) -> R<'py> {
    let f = frappe(py)?;
    let parsed = mattr(py, "json", "loads")?.call1((links,))?;
    let mut wanted = Vec::new();
    for d in parsed.try_iter()? {
        let d = d?;
        wanted.push((get(&d, "link_doctype")?, get(&d, "link_name")?));
    }
    let result = PyList::empty(py);
    for (doctype, name) in wanted {
        let args = dict(
            py,
            &[
                ("doctype", doctype.clone()),
                ("ptype", s(py, "read")),
                ("doc", name.clone()),
            ],
        )?;
        if !f
            .getattr("has_permission")?
            .call((), Some(&args))?
            .is_truthy()?
        {
            continue;
        }
        let rows = db(py)?.call_method(
            "sql",
            (
                "
			SELECT `tabAddress`.name
			FROM `tabAddress`, `tabDynamic Link`
			WHERE `tabDynamic Link`.parenttype='Address'
				AND `tabDynamic Link`.parent=`tabAddress`.name
				AND `tabDynamic Link`.link_doctype = %(link_doctype)s
				AND `tabDynamic Link`.link_name = %(link_name)s
		",
                dict(py, &[("link_doctype", doctype), ("link_name", name)])?,
            ),
            Some(&dict(py, &[("as_dict", b(py, true))])?),
        )?;
        for row in rows.try_iter()? {
            result.append(row?.getattr("name")?)?;
        }
    }
    Ok(result.into_any())
}

/// `get_contact_with_phone_number(number)` (:469-477).
#[pyfunction]
fn contact_with_phone_number<'py>(py: Python<'py>, number: Bound<'py, PyAny>) -> R<'py> {
    if !number.is_truthy()? {
        return Ok(none(py));
    }
    let like = PyList::new(
        py,
        [
            s(py, "phone"),
            s(py, "like"),
            s(py, &format!("%{}", number.str()?)),
        ],
    )?;
    let args = dict(
        py,
        &[
            ("filters", PyList::new(py, [like])?.into_any()),
            ("fields", PyList::new(py, ["parent"])?.into_any()),
            ("limit", o(py, 1)?),
        ],
    )?;
    let rows = frappe(py)?
        .getattr("get_all")?
        .call(("Contact Phone",), Some(&args))?;
    if !rows.is_truthy()? {
        return Ok(none(py));
    }
    rows.get_item(0)?.getattr("parent")
}

/// `get_contact_name(email_id)` (:480-486).
#[pyfunction]
fn contact_get_name<'py>(py: Python<'py>, email_id: Bound<'py, PyAny>) -> R<'py> {
    let of = dict(
        py,
        &[("email_id", email_id), ("parenttype", s(py, "Contact"))],
    )?;
    let args = dict(
        py,
        &[("filters", of.into_any()), ("pluck", s(py, "parent"))],
    )?;
    let rows = frappe(py)?
        .getattr("get_all")?
        .call(("Contact Email",), Some(&args))?;
    for name in rows.try_iter()? {
        let name = name?;
        if db(py)?
            .call_method1("exists", ("Contact", &name))?
            .is_truthy()?
        {
            return Ok(name);
        }
    }
    Ok(none(py))
}

/// `["Dynamic Link", field, "=", value]`, a filter on the rows of `links`.
pub(crate) fn linked<'py>(field: &str, value: &Bound<'py, PyAny>) -> R<'py> {
    let py = value.py();
    Ok(PyList::new(
        py,
        [
            s(py, "Dynamic Link"),
            s(py, field),
            s(py, "="),
            value.clone(),
        ],
    )?
    .into_any())
}

/// `get_contacts_linking_to(doctype, docname, fields=None)` (:489-498).
#[pyfunction]
fn contact_linking_to<'py>(
    py: Python<'py>,
    doctype: Bound<'py, PyAny>,
    docname: Bound<'py, PyAny>,
    fields: Bound<'py, PyAny>,
) -> R<'py> {
    let filters = PyList::new(
        py,
        [
            linked("link_doctype", &doctype)?,
            linked("link_name", &docname)?,
        ],
    )?;
    let args = dict(py, &[("fields", fields), ("filters", filters.into_any())])?;
    frappe(py)?
        .getattr("get_list")?
        .call(("Contact",), Some(&args))
}

/// `get_contacts_linked_from(doctype, docname, fields=None)` (:501-511).
#[pyfunction]
fn contact_linked_from<'py>(
    py: Python<'py>,
    doctype: Bound<'py, PyAny>,
    docname: Bound<'py, PyAny>,
    fields: Bound<'py, PyAny>,
) -> R<'py> {
    let f = frappe(py)?;
    let of = dict(
        py,
        &[("fieldtype", s(py, "Link")), ("options", s(py, "Contact"))],
    )?;
    let link_fields = f
        .getattr("get_meta")?
        .call1((&doctype,))?
        .call_method1("get", ("fields", of))?;
    if !link_fields.is_truthy()? {
        return Ok(PyList::empty(py).into_any());
    }
    let names = PyList::empty(py);
    for df in link_fields.try_iter()? {
        names.append(df?.getattr("fieldname")?)?;
    }
    let contacts = f.getattr("get_value")?.call(
        (doctype, docname),
        Some(&dict(py, &[("fieldname", names.into_any())])?),
    )?;
    if !contacts.is_truthy()? {
        return Ok(PyList::empty(py).into_any());
    }
    let within = PyTuple::new(py, [s(py, "in"), contacts])?;
    let args = dict(
        py,
        &[
            ("fields", fields),
            (
                "filters",
                dict(py, &[("name", within.into_any())])?.into_any(),
            ),
        ],
    )?;
    f.getattr("get_list")?.call(("Contact",), Some(&args))
}

/// `get_contact_display_list(doctype, name)` (contact.py:527-540) and the query of
/// `get_address_display_list` (address.py:355-372): what the user may read, the primary one first.
pub(crate) fn display_list<'py>(
    of: &str,
    doctype: &Bound<'py, PyAny>,
    name: &Bound<'py, PyAny>,
) -> PyResult<Option<Bound<'py, PyAny>>> {
    let py = doctype.py();
    let f = frappe(py)?;
    if !f
        .getattr("has_permission")?
        .call1((of, "read"))?
        .is_truthy()?
    {
        return Ok(None);
    }
    let filters = PyList::new(
        py,
        [
            linked("link_doctype", doctype)?,
            linked("link_name", name)?,
            linked("parenttype", &s(py, of))?,
        ],
    )?;
    let primary = format!("is_primary_{} DESC, creation ASC", of.to_lowercase());
    let args = dict(
        py,
        &[
            ("filters", filters.into_any()),
            ("fields", PyList::new(py, ["*"])?.into_any()),
            ("order_by", s(py, &primary)),
        ],
    )?;
    Ok(Some(f.getattr("get_list")?.call((of,), Some(&args))?))
}

#[pyfunction]
fn contact_get_display_list<'py>(doctype: Bound<'py, PyAny>, name: Bound<'py, PyAny>) -> R<'py> {
    Ok(match display_list("Contact", &doctype, &name)? {
        Some(rows) => rows,
        None => PyList::empty(doctype.py()).into_any(),
    })
}

// ---- Google Contacts -------------------------------------------------------------------------------

/// The start of the two hooks (google_contacts.py:213-226 with `insert`, 254-275 without): nothing to do
/// unless the Contact names an account and asks to be sent. What follows talks to Google.
#[pyfunction]
fn contact_push_to_google(doc: Bound<'_, PyAny>, insert: bool) -> PyResult<()> {
    let py = doc.py();
    let account = dict(py, &[("name", doc.getattr("google_contacts")?)])?;
    let known = db(py)?.call_method1("exists", ("Google Contacts", account))?;
    let skip = !known.is_truthy()?
        || if insert {
            on(&doc, "pulled_from_google_contacts")?
        } else {
            doc.getattr("modified")?.eq(doc.getattr("creation")?)?
        }
        || !on(&doc, "sync_with_google_contacts")?;
    if skip {
        return Ok(());
    }
    Err(not_built(
        "sending a Contact to Google Contacts",
        "frappe:frappe/integrations/doctype/google_contacts/google_contacts.py:213-315",
    ))
}

/// Runs the document event `handler` when it is one of this module's.
pub(crate) fn event(doc: &Bound<'_, PyAny>, handler: &str) -> PyResult<bool> {
    const GOOGLE: &str = "frappe.integrations.doctype.google_contacts.google_contacts";
    if handler == "frappe.contacts.doctype.contact.contact.update_contact" {
        contact_update_from_user(doc.clone())?;
    } else if handler == format!("{GOOGLE}.insert_contacts_to_google_contacts") {
        contact_push_to_google(doc.clone(), true)?;
    } else if handler == format!("{GOOGLE}.update_contacts_to_google_contacts") {
        contact_push_to_google(doc.clone(), false)?;
    } else {
        return Ok(false);
    }
    Ok(true)
}

pub(crate) fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    macro_rules! add {
        ($($f:ident),* $(,)?) => { $( m.add_function(wrap_pyfunction!($f, m)?)?; )* };
    }
    add!(
        dynamic_link_deduplicate,
        contact_autoname,
        contact_validate,
        contact_validate_primary,
        contact_lock_linked_documents,
        contact_get_linked_primary,
        contact_set_user,
        contact_get_link_for,
        contact_has_link,
        contact_has_common_link,
        contact_add_row,
        contact_set_primary_email,
        contact_set_primary,
        contact_get_full_name,
        contact_get_default,
        contact_invite_user,
        contact_get_details,
        contact_update_from_user,
        contact_query,
        contact_address_query,
        contact_with_phone_number,
        contact_get_name,
        contact_linking_to,
        contact_linked_from,
        contact_get_display_list,
        contact_push_to_google,
    );
    Ok(())
}
