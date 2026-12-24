//! BOT-03 batch 6b1: the Address controller (frappe:frappe/contacts/doctype/address/address.py) with the
//! functions of its module, and frappe:frappe/contacts/address_and_contact.py. An address is rendered by
//! `frappe.render_template(..., restrict_globals=True)`, batch 1c's sandbox.
//!
//! Each kernel is one method or function of stock's; it calls the document's other methods and the names
//! of stock's modules by name, so that an override (ERPNext's Address, erpnext:erpnext/accounts/custom/
//! address.py) runs as in stock.
//!
//! Not built, and failing visibly: the list of addresses on a website page (`frappe.www.list`).

use crate::contact::{dict, display_list, get, linked, stripped};
use crate::desk_assign::{b, db, mattr, none, o, throw, tr};
use crate::utils::{builtin, frappe, not_built, s, unpack2, R};
use pyo3::exceptions::PyModuleNotFoundError;
use pyo3::prelude::*;
use pyo3::types::{PyDict, PyList, PySet, PyString, PyTuple};

const ADDRESS: &str = "frappe.contacts.doctype.address.address";
const BOTH: &str = "frappe.contacts.address_and_contact";
const PREFERRED: [&str; 2] = ["is_shipping_address", "is_primary_address"];

fn here<'py>(py: Python<'py>, name: &str) -> R<'py> {
    mattr(py, ADDRESS, name)
}

fn on(doc: &Bound<'_, PyAny>, field: &str) -> PyResult<bool> {
    doc.getattr(field)?.is_truthy()
}

// ---- the controller --------------------------------------------------------------------------------

/// `autoname` (address.py:61-73).
#[pyfunction]
fn address_autoname(doc: Bound<'_, PyAny>) -> PyResult<()> {
    let py = doc.py();
    if !on(&doc, "address_title")? && on(&doc, "links")? {
        let first = doc.getattr("links")?.get_item(0)?;
        let title = first.getattr("link_title")?;
        let title = if title.is_truthy()? {
            title
        } else {
            first.getattr("link_name")?
        };
        doc.setattr("address_title", title)?;
    }
    if !on(&doc, "address_title")? {
        let msg = tr(py, "Address Title is mandatory.")?;
        return Err(throw(py, &msg, None, None));
    }
    let title = stripped(&doc.getattr("address_title")?)?.add("-")?;
    let kind = doc.getattr("address_type")?;
    let translated = frappe(py)?.getattr("_")?.call1((&kind,))?;
    let name = title.add(stripped(&translated)?)?;
    doc.setattr("name", &name)?;
    if db(py)?
        .call_method1("exists", ("Address", name))?
        .is_truthy()?
    {
        let series = title.add(stripped(&kind)?)?.add("-.#")?;
        let name = here(py, "make_autoname")?.call(
            (series,),
            Some(&dict(py, &[("ignore_validate", b(py, true))])?),
        )?;
        doc.setattr("name", name)?;
    }
    Ok(())
}

/// `validate` (:75-79).
#[pyfunction]
fn address_validate(doc: Bound<'_, PyAny>) -> PyResult<()> {
    let py = doc.py();
    doc.call_method0("link_address")?;
    doc.call_method0("validate_preferred_address")?;
    here(py, "set_link_title")?.call1((&doc,))?;
    here(py, "deduplicate_dynamic_links")?.call1((&doc,))?;
    Ok(())
}

/// `link_address` (:81-91): an address without links gets those of its owner's Contact.
#[pyfunction]
fn address_link_to_owner(doc: Bound<'_, PyAny>) -> PyResult<bool> {
    let py = doc.py();
    if on(&doc, "links")? {
        return Ok(false);
    }
    let of = dict(py, &[("email_id", doc.getattr("owner")?)])?;
    let name = db(py)?.call_method1("get_value", ("Contact", of))?;
    if !name.is_truthy()? {
        return Ok(false);
    }
    let contact = frappe(py)?
        .getattr("get_cached_doc")?
        .call1(("Contact", name))?;
    for link in contact.getattr("links")?.try_iter()? {
        let link = link?;
        let row = dict(
            py,
            &[
                ("link_doctype", link.getattr("link_doctype")?),
                ("link_name", link.getattr("link_name")?),
            ],
        )?;
        doc.call_method1("append", ("links", row))?;
    }
    Ok(true)
}

/// `validate_preferred_address` (:93-102).
#[pyfunction]
fn address_validate_preferred(doc: Bound<'_, PyAny>) -> PyResult<()> {
    let py = doc.py();
    for field in ["is_primary_address", "is_shipping_address"] {
        if !get(&doc, field)?.is_truthy()? {
            continue;
        }
        for link in doc.getattr("links")?.try_iter()? {
            let link = link?;
            let address = here(py, "get_preferred_address")?.call1((
                link.getattr("link_doctype")?,
                link.getattr("link_name")?,
                field,
            ))?;
            if address.is_truthy()? {
                here(py, "update_preferred_address")?.call1((address, field))?;
            }
        }
    }
    Ok(())
}

// ---- the functions of address.py -------------------------------------------------------------------

/// `get_preferred_address(doctype, name, preferred_key)` (:121-140).
#[pyfunction]
fn address_get_preferred<'py>(
    py: Python<'py>,
    doctype: Bound<'py, PyAny>,
    name: Bound<'py, PyAny>,
    preferred_key: Bound<'py, PyAny>,
) -> R<'py> {
    if !PyList::new(py, PREFERRED)?.contains(&preferred_key)? {
        return Ok(none(py));
    }
    let query = format!(
        " SELECT
				addr.name
			FROM
				`tabAddress` addr, `tabDynamic Link` dl
			WHERE
				dl.parent = addr.name and dl.link_doctype = %s and
				dl.link_name = %s and ifnull(addr.disabled, 0) = 0 and
				{} = %s
			",
        preferred_key.str()?,
    );
    let rows = db(py)?.call_method(
        "sql",
        (query, (doctype, name, 1)),
        Some(&dict(py, &[("as_dict", o(py, 1)?)])?),
    )?;
    if !rows.is_truthy()? {
        return Ok(none(py));
    }
    rows.get_item(0)?.getattr("name")
}

/// `get_default_address(doctype, name, sort_key)` (:144-161).
#[pyfunction]
fn address_get_default<'py>(
    py: Python<'py>,
    doctype: Bound<'py, PyAny>,
    name: Bound<'py, PyAny>,
    sort_key: Bound<'py, PyAny>,
) -> R<'py> {
    if !PyList::new(py, PREFERRED)?.contains(&sort_key)? {
        return Ok(none(py));
    }
    let enabled = PyList::new(py, [s(py, "disabled"), s(py, "="), o(py, 0)?])?;
    let filters = PyList::new(
        py,
        [
            linked("link_doctype", &doctype)?,
            linked("link_name", &name)?,
            enabled.into_any(),
        ],
    )?;
    let args = dict(
        py,
        &[
            ("filters", filters.into_any()),
            ("pluck", s(py, "name")),
            ("order_by", s(py, &format!("{} DESC", sort_key.str()?))),
            ("limit", o(py, 1)?),
        ],
    )?;
    let rows = frappe(py)?
        .getattr("get_all")?
        .call(("Address",), Some(&args))?;
    if !rows.is_truthy()? {
        return Ok(none(py));
    }
    rows.get_item(0)
}

/// `render_address(address, check_permissions=True, address_template=None)` (:169-184). An address given
/// by name is read with the right to read it, unless the caller waives that; one given as a dict is
/// rendered as it is.
#[pyfunction]
fn address_render<'py>(
    py: Python<'py>,
    address: Bound<'py, PyAny>,
    check_permissions: Bound<'py, PyAny>,
    address_template: Bound<'py, PyAny>,
) -> R<'py> {
    if !address.is_truthy()? {
        return Ok(none(py));
    }
    let f = frappe(py)?;
    let address = if address.is_instance_of::<PyDict>() {
        address
    } else {
        let doc = f.getattr("get_cached_doc")?.call1(("Address", address))?;
        if check_permissions.is_truthy()? {
            doc.call_method0("check_permission")?;
        }
        doc.call_method0("as_dict")?
    };
    let chosen = if address_template.is_truthy()? {
        address_template
    } else {
        here(py, "get_address_templates")?.call1((&address,))?
    };
    let (name, template) = unpack2(&chosen)?;
    let rendered = f.getattr("render_template")?.call(
        (template, address),
        Some(&dict(py, &[("restrict_globals", b(py, true))])?),
    );
    match rendered {
        Err(e)
            if e.value(py)
                .is_instance(&mattr(py, "jinja2", "TemplateSyntaxError")?)? =>
        {
            let msg = tr(py, "There is an error in your Address Template {0}")?
                .call_method1("format", (name,))?;
            let thrown = throw(py, &msg, None, None);
            thrown.value(py).setattr("__context__", e.value(py))?;
            Err(thrown)
        }
        other => other,
    }
}

/// `get_territory_from_address(address)` (:187-202).
#[pyfunction]
fn address_get_territory<'py>(py: Python<'py>, address: Bound<'py, PyAny>) -> R<'py> {
    if !address.is_truthy()? {
        return Ok(none(py));
    }
    let address = if address.is_instance_of::<PyString>() {
        frappe(py)?
            .getattr("get_cached_doc")?
            .call1(("Address", address))?
    } else {
        address
    };
    let mut territory = none(py);
    for field in ["city", "state", "country"] {
        let place = get(&address, field)?;
        if place.is_truthy()? {
            territory = db(py)?.call_method1("get_value", ("Territory", place))?;
            if territory.is_truthy()? {
                break;
            }
        }
    }
    Ok(territory)
}

/// `get_address_list(...)` (:219-238): the user's own addresses on a website page, with their text.
#[pyfunction]
fn address_get_list<'py>(
    py: Python<'py>,
    doctype: Bound<'py, PyAny>,
    txt: Bound<'py, PyAny>,
    filters: Bound<'py, PyAny>,
    limit_start: Bound<'py, PyAny>,
    limit_page_length: Bound<'py, PyAny>,
) -> R<'py> {
    let get_list = match mattr(py, "frappe.www.list", "get_list") {
        Ok(f) => f,
        Err(e) if e.is_instance_of::<PyModuleNotFoundError>(py) => {
            return Err(not_built(
                "the list of a website page (frappe.www.list)",
                "frappe:frappe/www/list.py",
            ))
        }
        Err(e) => return Err(e),
    };
    let user = frappe(py)?.getattr("session")?.getattr("user")?;
    let filters = if filters.is_truthy()? {
        filters
    } else {
        PyList::empty(py).into_any()
    };
    if let Err(e) = filters.set_item("owner", &user) {
        if !e.is_instance_of::<pyo3::exceptions::PyTypeError>(py) {
            return Err(e);
        }
        let own = PyTuple::new(py, [s(py, "Address"), s(py, "owner"), s(py, "="), user])?;
        filters.call_method1("append", (own,))?;
    }
    let addresses = get_list.call1((doctype, txt, filters, limit_start, limit_page_length))?;
    let (templates, default): (Bound<'_, PyAny>, Bound<'_, PyAny>) =
        here(py, "get_address_template_map")?
            .call1((&addresses,))?
            .extract()?;
    for address in addresses.try_iter()? {
        let address = address?;
        let mut template = templates.call_method1("get", (get(&address, "country")?,))?;
        if !template.is_truthy()? {
            template = default.clone();
        }
        let text = here(py, "render_address")?.call(
            (&address,),
            Some(&dict(py, &[("address_template", template)])?),
        )?;
        address.setattr("address_display", text)?;
    }
    Ok(addresses)
}

/// `has_website_permission(doc, ptype, user, verbose=False)` (:241-249).
#[pyfunction]
fn address_has_website_permission<'py>(doc: Bound<'py, PyAny>) -> R<'py> {
    let py = doc.py();
    let f = frappe(py)?;
    let of = dict(py, &[("email_id", f.getattr("session")?.getattr("user")?)])?;
    let name = db(py)?.call_method1("get_value", ("Contact", of))?;
    if !name.is_truthy()? {
        return Ok(b(py, false));
    }
    f.getattr("get_doc")?
        .call1(("Contact", name))?
        .call_method1("has_common_link", (doc,))
}

/// `get_address_templates(address)` (:252-260): the name and text of its country's template, or the
/// default one's.
#[pyfunction]
fn address_get_templates<'py>(py: Python<'py>, address: Bound<'py, PyAny>) -> R<'py> {
    let of = dict(py, &[("country", get(&address, "country")?)])?;
    let result = db(py)?.call_method1(
        "get_value",
        (
            "Address Template",
            of,
            PyList::new(py, ["name", "template"])?,
        ),
    )?;
    if result.is_truthy()? {
        return Ok(result);
    }
    here(py, "get_default_address_template")?.call0()
}

/// `get_default_address_template()` (:263-273).
#[pyfunction]
fn address_get_default_template(py: Python<'_>) -> R<'_> {
    let result = db(py)?.call_method1(
        "get_value",
        (
            "Address Template",
            dict(py, &[("is_default", o(py, 1)?)])?,
            PyList::new(py, ["name", "template"])?,
        ),
    )?;
    if result.is_truthy()? {
        return Ok(result);
    }
    let msg = tr(
        py,
        "No default Address Template found. Please create a new one from Setup > Printing and Branding > Address Template.",
    )?;
    Err(throw(py, &msg, None, None))
}

/// `get_address_template_map(addresses)` (:276-297).
#[pyfunction]
fn address_get_template_map<'py>(py: Python<'py>, addresses: Bound<'py, PyAny>) -> R<'py> {
    let found = PyDict::new(py);
    let mut default = none(py);
    if addresses.is_truthy()? {
        let countries = PySet::empty(py)?;
        let mut missing = false;
        for address in addresses.try_iter()? {
            let country = get(&address?, "country")?;
            if country.is_truthy()? {
                countries.add(country)?;
            } else {
                missing = true;
            }
        }
        if !countries.is_empty() {
            let names = PyTuple::new(py, countries.iter())?;
            let within = PyTuple::new(py, [s(py, "in"), names.into_any()])?;
            let args = dict(
                py,
                &[
                    (
                        "filters",
                        dict(py, &[("country", within.into_any())])?.into_any(),
                    ),
                    (
                        "fields",
                        PyList::new(py, ["country", "name", "template"])?.into_any(),
                    ),
                ],
            )?;
            for t in frappe(py)?
                .getattr("get_all")?
                .call(("Address Template",), Some(&args))?
                .try_iter()?
            {
                let t = t?;
                let row = PyTuple::new(py, [t.getattr("name")?, t.getattr("template")?])?;
                found.set_item(t.getattr("country")?, row)?;
            }
        }
        if found.len() < countries.len() || missing {
            default = here(py, "get_default_address_template")?.call0()?;
        }
    }
    Ok(PyTuple::new(py, [found.into_any(), default])?.into_any())
}

/// `get_company_address(company)` (:300-307): the text is made with `check_permissions=False`.
#[pyfunction]
fn address_of_company<'py>(py: Python<'py>, company: Bound<'py, PyAny>) -> R<'py> {
    let ret = frappe(py)?.getattr("_dict")?.call0()?;
    if company.is_truthy()? {
        let address = here(py, "get_default_address")?.call1(("Company", company))?;
        ret.setattr("company_address", address)?;
        let text = here(py, "render_address")?.call(
            (ret.getattr("company_address")?,),
            Some(&dict(py, &[("check_permissions", b(py, false))])?),
        )?;
        ret.setattr("company_address_display", text)?;
    }
    Ok(ret)
}

/// `address_query` (:312-333).
#[pyfunction]
fn address_query<'py>(
    py: Python<'py>,
    txt: Bound<'py, PyAny>,
    searchfield: Bound<'py, PyAny>,
    start: Bound<'py, PyAny>,
    page_len: Bound<'py, PyAny>,
    filters: Bound<'py, PyAny>,
) -> R<'py> {
    let search = mattr(py, "frappe.desk.search", "search_widget")?;
    let links = dict(py, &[("parenttype", s(py, "Address"))])?;
    let mut by_link = false;
    for key in ["link_doctype", "link_name"] {
        let value = filters.call_method1("pop", (key, none(py)))?;
        if value.is_truthy()? {
            links.set_item(key, value)?;
            by_link = true;
        }
    }
    let wanted = PyList::empty(py);
    for item in filters.call_method0("items")?.try_iter()? {
        let (key, value): (Bound<'_, PyAny>, Bound<'_, PyAny>) = item?.extract()?;
        wanted.append(PyList::new(py, [key, s(py, "="), value])?)?;
    }
    if by_link {
        let args = dict(
            py,
            &[("filters", links.into_any()), ("pluck", s(py, "parent"))],
        )?;
        let names = frappe(py)?
            .getattr("get_all")?
            .call(("Dynamic Link",), Some(&args))?;
        wanted.append(PyList::new(py, [s(py, "name"), s(py, "in"), names])?)?;
    }
    let args = dict(
        py,
        &[
            ("filters", wanted.into_any()),
            ("searchfield", searchfield),
            ("start", start),
            ("page_length", page_len),
        ],
    )?;
    search.call(("Address", txt), Some(&args))
}

/// `get_condensed_address(doc, no_title=False)` (:336-348).
#[pyfunction]
fn address_get_condensed<'py>(doc: Bound<'py, PyAny>, no_title: Bound<'py, PyAny>) -> R<'py> {
    let py = doc.py();
    let fields = [
        "address_title",
        "address_line1",
        "address_line2",
        "city",
        "county",
        "state",
        "country",
    ];
    let parts = PyList::empty(py);
    for field in &fields[usize::from(no_title.is_truthy()?)..] {
        let part = get(&doc, field)?;
        if part.is_truthy()? {
            parts.append(part)?;
        }
    }
    s(py, ", ").call_method1("join", (parts,))
}

/// `update_preferred_address(address, field)` (:351-352).
#[pyfunction]
fn address_update_preferred(
    py: Python<'_>,
    address: Bound<'_, PyAny>,
    field: Bound<'_, PyAny>,
) -> PyResult<()> {
    db(py)?.call_method1("set_value", ("Address", address, field, 0))?;
    Ok(())
}

/// `get_address_display_list(doctype, name)` (:355-372).
#[pyfunction]
fn address_get_display_list<'py>(doctype: Bound<'py, PyAny>, name: Bound<'py, PyAny>) -> R<'py> {
    let py = doctype.py();
    let Some(rows) = display_list("Address", &doctype, &name)? else {
        return Ok(PyList::empty(py).into_any());
    };
    for a in rows.try_iter()? {
        let a = a?;
        a.set_item("display", here(py, "get_address_display")?.call1((&a,))?)?;
    }
    Ok(rows)
}

// ---- frappe.contacts.address_and_contact -----------------------------------------------------------

/// `load_address_and_contact(doc, key=None)` (address_and_contact.py:10-16).
#[pyfunction]
fn address_load_with_contact(doc: Bound<'_, PyAny>) -> PyResult<()> {
    let py = doc.py();
    for (key, module, list) in [
        ("addr_list", ADDRESS, "get_address_display_list"),
        (
            "contact_list",
            crate::contact::CONTACT,
            "get_contact_display_list",
        ),
    ] {
        let rows =
            mattr(py, module, list)?.call1((doc.getattr("doctype")?, doc.getattr("name")?))?;
        doc.call_method1("set_onload", (key, rows))?;
    }
    Ok(())
}

/// `remove_link(doctype, name, link_doctype, link_name)` (:20-37).
#[pyfunction]
fn address_remove_link(
    py: Python<'_>,
    doctype: Bound<'_, PyAny>,
    name: Bound<'_, PyAny>,
    link_doctype: Bound<'_, PyAny>,
    link_name: Bound<'_, PyAny>,
) -> PyResult<()> {
    if !doctype.eq("Address")? && !doctype.eq("Contact")? {
        let msg = tr(py, "Can only unlink an Address or a Contact")?;
        return Err(throw(py, &msg, None, None));
    }
    let doc = frappe(py)?.getattr("get_doc")?.call1((&doctype, &name))?;
    doc.call_method1("check_permission", ("write",))?;
    let links = doc.getattr("links")?;
    let remaining = PyList::empty(py);
    for link in links.try_iter()? {
        let link = link?;
        if !(link.getattr("link_doctype")?.eq(&link_doctype)?
            && link.getattr("link_name")?.eq(&link_name)?)
        {
            remaining.append(link)?;
        }
    }
    if remaining.len() == links.len()? {
        return Ok(());
    }
    doc.setattr("links", remaining)?;
    doc.call_method0("save")?;
    mattr(py, BOTH, "clear_stale_primary_link")?.call1((doctype, name, link_doctype, link_name))?;
    Ok(())
}

/// `clear_stale_primary_link(doctype, name, link_doctype, link_name)` (:40-59).
#[pyfunction]
fn address_clear_stale_primary(
    py: Python<'_>,
    doctype: Bound<'_, PyAny>,
    name: Bound<'_, PyAny>,
    link_doctype: Bound<'_, PyAny>,
    link_name: Bound<'_, PyAny>,
) -> PyResult<()> {
    let f = frappe(py)?;
    let meta = f.getattr("get_meta")?.call1((&link_doctype,))?;
    let fields = PyList::empty(py);
    for df in mattr(py, BOTH, "get_primary_link_fields")?
        .call1((&meta, doctype))?
        .try_iter()?
    {
        fields.append(df?.getattr("fieldname")?)?;
    }
    if fields.is_empty() {
        return Ok(());
    }
    let values = db(py)?.call_method(
        "get_value",
        (&link_doctype, &link_name, &fields),
        Some(&dict(py, &[("as_dict", b(py, true))])?),
    )?;
    let values = if values.is_truthy()? {
        values
    } else {
        PyDict::new(py).into_any()
    };
    let updates = PyDict::new(py);
    for field in fields.iter() {
        if values.call_method1("get", (&field,))?.eq(&name)? {
            updates.set_item(field, none(py))?;
        }
    }
    if updates.is_empty() {
        return Ok(());
    }
    let stale = updates.keys();
    f.getattr("has_permission")?.call(
        (&link_doctype, "write"),
        Some(&dict(
            py,
            &[("doc", link_name.clone()), ("throw", b(py, true))],
        )?),
    )?;
    for df in meta.getattr("fields")?.try_iter()? {
        let df = df?;
        let from = df.getattr("fetch_from")?;
        if from.is_truthy()? && stale.contains(from.call_method1("split", (".",))?.get_item(0)?)? {
            updates.set_item(df.getattr("fieldname")?, none(py))?;
        }
    }
    db(py)?.call_method1("set_value", (link_doctype, link_name, updates))?;
    Ok(())
}

/// `get_primary_link_fields(meta, doctype)` (:62-68).
#[pyfunction]
fn address_get_primary_link_fields<'py>(
    meta: Bound<'py, PyAny>,
    doctype: Bound<'py, PyAny>,
) -> R<'py> {
    let py = meta.py();
    let of = dict(py, &[("fieldtype", s(py, "Link")), ("options", doctype)])?;
    let out = PyList::empty(py);
    for df in meta.call_method1("get", ("fields", of))?.try_iter()? {
        let df = df?;
        let name = df.getattr("fieldname")?.call_method0("lower")?;
        if name.contains("primary")? {
            out.append(df)?;
        }
    }
    Ok(out.into_any())
}

/// `has_permission(doc, ptype, user)` (:71-89), a hook of Contact and Address: a document that names
/// only parties of DocTypes the user may not read is refused. `ptype` and the parties are the user's in
/// `frappe.has_permission`, which reads the session, as stock's.
pub(crate) fn has_permission(doc: &Bound<'_, PyAny>, ptype: Option<&str>) -> PyResult<bool> {
    let py = doc.py();
    let links = mattr(py, BOTH, "get_permitted_and_not_permitted_links")?
        .call1((doc.getattr("doctype")?,))?;
    let refused = get(&links, "not_permitted_links")?;
    if !refused.is_truthy()? {
        return Ok(true);
    }
    let mut named = false;
    for df in get(&links, "permitted_links")?.add(refused)?.try_iter()? {
        let df = df?;
        let name = get(doc, &df.getattr("fieldname")?.extract::<String>()?)?;
        if !name.is_truthy()? {
            continue;
        }
        named = true;
        let args = dict(py, &[("doc", name)])?;
        if frappe(py)?
            .getattr("has_permission")?
            .call((df.getattr("options")?, ptype), Some(&args))?
            .is_truthy()?
        {
            return Ok(true);
        }
    }
    Ok(!named)
}

#[pyfunction]
#[pyo3(signature = (doc, ptype))]
fn address_has_permission(doc: Bound<'_, PyAny>, ptype: Option<String>) -> PyResult<bool> {
    has_permission(&doc, ptype.as_deref())
}

/// `get_permitted_and_not_permitted_links(doctype)` (:123-139).
#[pyfunction]
fn address_get_permitted_links<'py>(py: Python<'py>, doctype: Bound<'py, PyAny>) -> R<'py> {
    let (permitted, refused) = (PyList::empty(py), PyList::empty(py));
    let meta = frappe(py)?.getattr("get_meta")?.call1((doctype,))?;
    let allowed = mattr(py, "frappe.permissions", "get_doctypes_with_read")?.call0()?;
    let parties = PyTuple::new(py, ["Customer", "Supplier", "Company", "Sales Partner"])?;
    for df in meta.call_method0("get_link_fields")?.try_iter()? {
        let df = df?;
        let party = df.getattr("options")?;
        if !parties.contains(&party)? {
            continue;
        }
        if allowed.contains(&party)? {
            permitted.append(df)?;
        } else {
            refused.append(df)?;
        }
    }
    Ok(dict(
        py,
        &[
            ("permitted_links", permitted.into_any()),
            ("not_permitted_links", refused.into_any()),
        ],
    )?
    .into_any())
}

/// `delete_contact_and_address(doctype, docname)` (:142-161): those linked to nothing else are deleted,
/// the others lose the link.
#[pyfunction]
fn address_delete_with_contact(
    py: Python<'_>,
    doctype: Bound<'_, PyAny>,
    docname: Bound<'_, PyAny>,
) -> PyResult<()> {
    let f = frappe(py)?;
    for parenttype in ["Contact", "Address"] {
        let of = dict(
            py,
            &[
                ("parenttype", s(py, parenttype)),
                ("link_doctype", doctype.clone()),
                ("link_name", docname.clone()),
            ],
        )?;
        let args = dict(
            py,
            &[("filters", of.into_any()), ("pluck", s(py, "parent"))],
        )?;
        let names = f.getattr("get_all")?.call(("Dynamic Link",), Some(&args))?;
        for name in names.try_iter()? {
            let doc = f.getattr("get_doc")?.call1((parenttype, name?))?;
            let links = doc.getattr("links")?;
            if links.len()? == 1 {
                doc.call_method0("delete")?;
                continue;
            }
            for link in links.try_iter()? {
                let link = link?;
                if link.getattr("link_doctype")?.eq(&doctype)?
                    && link.getattr("link_name")?.eq(&docname)?
                {
                    doc.call_method1("remove", (link,))?;
                    doc.call_method0("save")?;
                    break;
                }
            }
        }
    }
    Ok(())
}

/// `filter_dynamic_link_doctypes(...)` (:166-194).
#[pyfunction]
fn address_filter_link_doctypes<'py>(
    py: Python<'py>,
    txt: Bound<'py, PyAny>,
    filters: Bound<'py, PyAny>,
) -> R<'py> {
    let f = frappe(py)?;
    let txt = if txt.is_truthy()? { txt } else { s(py, "") };
    let filters = if filters.is_truthy()? {
        filters
    } else {
        PyDict::new(py).into_any()
    };
    let matching = |table: &str, column: &str| -> PyResult<Bound<'py, PySet>> {
        let args = dict(
            py,
            &[
                ("filters", filters.clone()),
                ("pluck", s(py, column)),
                ("distinct", b(py, true)),
                ("order_by", none(py)),
            ],
        )?;
        let out = PySet::empty(py)?;
        for d in f
            .getattr("get_all")?
            .call((table,), Some(&args))?
            .try_iter()?
        {
            let d = d?;
            let label = f.getattr("_")?.call1((&d,))?.call_method0("lower")?;
            if label.contains(txt.call_method0("lower")?)? {
                out.add(d)?;
            }
        }
        Ok(out)
    };
    let standard = matching("DocField", "parent")?;
    let but = PyTuple::new(py, [s(py, "not in"), standard.clone().into_any()])?;
    filters.call_method1("update", (dict(py, &[("dt", but.into_any())])?,))?;
    let custom = matching("Custom Field", "dt")?;
    let allowed = PySet::empty(py)?;
    for d in mattr(py, "frappe.permissions", "get_doctypes_with_read")?
        .call0()?
        .try_iter()?
    {
        allowed.add(d?)?;
    }
    let valid = standard
        .call_method1("union", (custom,))?
        .call_method1("intersection", (allowed,))?;
    let out = PyList::empty(py);
    for d in builtin(py, "sorted")?.call1((valid,))?.try_iter()? {
        out.append(PyList::new(py, [d?])?)?;
    }
    Ok(out.into_any())
}

/// `set_link_title(doc)` (:197-204).
#[pyfunction]
fn address_set_link_title(doc: Bound<'_, PyAny>) -> PyResult<()> {
    let py = doc.py();
    let links = doc.getattr("links")?;
    if !links.is_truthy()? {
        return Ok(());
    }
    for link in links.try_iter()? {
        let link = link?;
        let name = link.getattr("link_name")?;
        let title = frappe(py)?
            .getattr("get_doc")?
            .call1((link.getattr("link_doctype")?, &name))?
            .call_method0("get_title")?;
        if link.getattr("link_title")?.ne(&title)? {
            link.setattr("link_title", if title.is_truthy()? { title } else { name })?;
        }
    }
    Ok(())
}

pub(crate) fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    macro_rules! add {
        ($($f:ident),* $(,)?) => { $( m.add_function(wrap_pyfunction!($f, m)?)?; )* };
    }
    add!(
        address_autoname,
        address_validate,
        address_link_to_owner,
        address_validate_preferred,
        address_get_preferred,
        address_get_default,
        address_render,
        address_get_territory,
        address_get_list,
        address_has_website_permission,
        address_get_templates,
        address_get_default_template,
        address_get_template_map,
        address_of_company,
        address_query,
        address_get_condensed,
        address_update_preferred,
        address_get_display_list,
        address_load_with_contact,
        address_remove_link,
        address_clear_stale_primary,
        address_get_primary_link_fields,
        address_has_permission,
        address_get_permitted_links,
        address_delete_with_contact,
        address_filter_link_doctypes,
        address_set_link_title,
    );
    Ok(())
}
