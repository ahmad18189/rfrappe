//! BOT-03 batch 5e: the User controller's own methods (frappe:frappe/core/doctype/user/user.py) that a
//! save of an existing User runs, and `append_roles`, `add_roles` and `remove_roles`. Each kernel is one
//! method of the controller, and calls the other methods on the document and stock's helpers by the
//! names user.py imports, so an override runs as in stock.
//!
//! Not built, and failing visibly before anything is written: inserting, renaming and deleting a User, a
//! new password, a User Type that is not a standard one, and a user who disables himself in a request.
//! The Contact that a save makes or updates (`create_contact`, user.py:1626-1690) is written since batch
//! 6b1, and `ask_pass_update` for a user with email accounts.

use crate::desk_assign::{b, bold, db, is_exc, mattr, none, o, throw, tr};
use crate::utils::{cint_impl, frappe, kw, local, not_built, pystr, s, R};
use pyo3::prelude::*;
use pyo3::types::{PyDict, PyList, PySet};

const USER: &str = "frappe.core.doctype.user.user";
/// `self.__new_password`, as Python names it outside the class.
const NEW_PASSWORD: &str = "_User__new_password";

/// A name of user.py, looked up when it is used, as stock's methods do.
fn here<'py>(py: Python<'py>, name: &str) -> R<'py> {
    mattr(py, USER, name)
}

fn get<'py>(obj: &Bound<'py, PyAny>, key: &str) -> R<'py> {
    obj.call_method1("get", (key,))
}

fn on(doc: &Bound<'_, PyAny>, field: &str) -> PyResult<bool> {
    doc.getattr(field)?.is_truthy()
}

fn flag(doc: &Bound<'_, PyAny>, name: &str) -> PyResult<bool> {
    get(&doc.getattr("flags")?, name)?.is_truthy()
}

fn changed(doc: &Bound<'_, PyAny>, field: &str) -> PyResult<bool> {
    doc.call_method1("has_value_changed", (field,))?.is_truthy()
}

/// `self.name in STANDARD_USERS`.
fn standard(doc: &Bound<'_, PyAny>) -> PyResult<bool> {
    here(doc.py(), "STANDARD_USERS")?.contains(doc.getattr("name")?)
}

fn rows<'py>(doc: &Bound<'py, PyAny>, table: &str) -> PyResult<Vec<Bound<'py, PyAny>>> {
    // a copy, as stock's `list(self.<table>)` where it removes rows
    doc.getattr(table)?.try_iter()?.collect()
}

fn cint<'py>(py: Python<'py>, value: Bound<'py, PyAny>) -> R<'py> {
    cint_impl(py, &value, o(py, 0)?)
}

// ---- validate --------------------------------------------------------------------------------------

/// The parts of a save that are not built. Stock reaches them after it wrote (`check_enable_disable`), or only
/// under some flags, so `validate` refuses them first.
fn refuse_unbuilt(doc: &Bound<'_, PyAny>) -> PyResult<()> {
    let refused = if on(doc, "new_password")? {
        (
            "saving a User with a new password",
            "frappe:frappe/core/doctype/user/user.py:407-443, 912-923",
        )
    } else if login_manager(doc.py())?.is_some()
        && !cint(doc.py(), doc.getattr("enabled")?)?.is_truthy()?
        && !standard(doc)?
        && doc
            .getattr("name")?
            .eq(crate::desk_assign::session_user(doc.py())?)?
    {
        (
            "a user who disables himself (LoginManager.logout of the session's own user)",
            "frappe:frappe/auth.py:380-384",
        )
    } else {
        return Ok(());
    };
    Err(not_built(refused.0, refused.1))
}

/// `getattr(frappe.local, "login_manager", None)`, when it is truthy.
fn login_manager(py: Python<'_>) -> PyResult<Option<Bound<'_, PyAny>>> {
    match local(py)?.getattr_opt("login_manager")? {
        Some(manager) if manager.is_truthy()? => Ok(Some(manager)),
        _ => Ok(None),
    }
}

/// `validate` (:233-278).
#[pyfunction]
fn user_validate(doc: Bound<'_, PyAny>) -> PyResult<()> {
    let py = doc.py();
    let f = frappe(py)?;
    refuse_unbuilt(&doc)?;
    if on(&doc, "new_password")? {
        doc.setattr(NEW_PASSWORD, doc.getattr("new_password")?)?;
    }
    doc.setattr("new_password", "")?;
    if !f.getattr("in_test")?.is_truthy()? {
        doc.call_method0("password_strength_test")?;
    }
    if !standard(&doc)? && !flag(&doc, "skip_email_from_name")? {
        let name = doc.getattr("name")?;
        doc.setattr("email", &name)?;
        doc.call_method1("validate_email_type", (name,))?;
    }
    if on(&doc, "email")? {
        let email = doc
            .getattr("email")?
            .call_method0("strip")?
            .call_method0("lower")?;
        doc.setattr("email", &email)?;
        if changed(&doc, "email")? {
            doc.call_method1("validate_email_domain", (email,))?;
        }
    }
    for method in [
        "move_role_profile_name_to_role_profiles",
        "populate_role_profile_roles",
        "check_roles_added",
        "set_system_user",
        "clean_name",
        "set_full_name",
        "check_enable_disable",
        "ensure_unique_roles",
        "ensure_unique_role_profiles",
        "sync_role_profile_name",
        "remove_all_roles_for_guest",
        "validate_username",
        "remove_disabled_roles",
        "validate_user_email_inbox",
    ] {
        doc.call_method0(method)?;
    }
    if on(&doc, "user_emails")? {
        here(py, "ask_pass_update")?.call0()?;
    }
    doc.call_method0("validate_allowed_modules")?;
    doc.call_method0("validate_user_image")?;
    doc.call_method0("set_time_zone")?;
    if on(&doc, "restrict_ip")? {
        doc.call_method0("validate_ip_addr")?;
    }
    if doc.getattr("language")?.eq("Loading...")? {
        doc.setattr("language", none(py))?;
    }
    if on(&doc, "default_app")?
        && !f
            .getattr("get_installed_apps")?
            .call0()?
            .contains(doc.getattr("default_app")?)?
    {
        doc.setattr("default_app", "")?;
    }
    doc.call_method0("set_frappe_social_login_userid")?;
    Ok(())
}

/// `password_strength_test` (:912-923).
#[pyfunction]
fn user_password_strength_test(doc: Bound<'_, PyAny>) -> PyResult<()> {
    if flag(&doc, "ignore_password_policy")? || !on(&doc, NEW_PASSWORD)? {
        return Ok(());
    }
    Err(not_built(
        "User.password_strength_test of a new password",
        "frappe:frappe/core/doctype/user/user.py:912-923",
    ))
}

/// `validate_email_type` (:759-762).
#[pyfunction]
fn user_validate_email_type(py: Python<'_>, email: Bound<'_, PyAny>) -> PyResult<()> {
    mattr(py, "frappe.utils", "validate_email_address")?.call1((email, true))?;
    Ok(())
}

/// `validate_email_domain` (:764-774).
#[pyfunction]
fn user_validate_email_domain(doc: Bound<'_, PyAny>, email: Bound<'_, PyAny>) -> PyResult<()> {
    let py = doc.py();
    if frappe(py)?.getattr("in_test")?.is_truthy()? || standard(&doc)? {
        return Ok(());
    }
    if !email.call_method1("endswith", (".invalid",))?.is_truthy()? {
        return Ok(());
    }
    let msg = tr(py, "{0} is not a valid email address.")?
        .call_method1("format", (bold(py, &email)?,))?;
    Err(throw(py, &msg, Some("InvalidEmailAddressError"), None))
}

/// `populate_role_profile_roles` (:286-302).
#[pyfunction]
fn user_populate_role_profile_roles(doc: Bound<'_, PyAny>) -> PyResult<()> {
    let py = doc.py();
    if !on(&doc, "role_profiles")? {
        return Ok(());
    }
    if standard(&doc)? {
        doc.setattr("role_profiles", PyList::empty(py))?;
        return Ok(());
    }
    let new_roles = PySet::empty(py)?;
    for row in rows(&doc, "role_profiles")? {
        let profile = frappe(py)?
            .getattr("get_cached_doc")?
            .call1(("Role Profile", row.getattr("role_profile")?))?;
        for role in rows(&profile, "roles")? {
            new_roles.add(role.getattr("role")?)?;
        }
    }
    let kept = PyList::empty(py);
    for row in rows(&doc, "roles")? {
        if new_roles.contains(row.getattr("role")?)? {
            kept.append(row)?;
        }
    }
    doc.setattr("roles", kept)?;
    let roles = mattr(py, "builtins", "tuple")?.call1((new_roles,))?;
    doc.getattr("append_roles")?.call1(roles.cast_into()?)?;
    Ok(())
}

/// `move_role_profile_name_to_role_profiles` (:304-324).
#[pyfunction]
fn user_move_role_profile_name(doc: Bound<'_, PyAny>) -> PyResult<()> {
    let py = doc.py();
    if !on(&doc, "role_profile_name")? || !changed(&doc, "role_profile_name")? {
        return Ok(());
    }
    let name = doc.getattr("role_profile_name")?;
    for row in rows(&doc, "role_profiles")? {
        if row.getattr("role_profile")?.eq(&name)? {
            doc.setattr("role_profile_name", none(py))?;
            return Ok(());
        }
    }
    mattr(py, "frappe.deprecation_dumpster", "deprecation_warning")?.call1((
        "unknown",
        "v16",
        "The field `role_profile_name` is deprecated and will be removed in v16, use `role_profiles` child table instead.",
    ))?;
    let row = kw(py, &[("role_profile", name)])?;
    doc.call_method1("append", ("role_profiles", row))?;
    doc.setattr("role_profile_name", none(py))?;
    Ok(())
}

/// `sync_role_profile_name` (:326-328).
#[pyfunction]
fn user_sync_role_profile_name(doc: Bound<'_, PyAny>) -> PyResult<()> {
    let first = match rows(&doc, "role_profiles")?.into_iter().next() {
        Some(row) => row.getattr("role_profile")?,
        None => none(doc.py()),
    };
    doc.setattr("role_profile_name", first)
}

/// `check_roles_added` (:1056-1069). Only a new User gets the message, and inserting one is not built.
#[pyfunction]
fn user_check_roles_added(doc: Bound<'_, PyAny>) -> PyResult<()> {
    if doc.getattr("user_type")?.ne("System User")?
        || on(&doc, "roles")?
        || !doc.call_method0("is_new")?.is_truthy()?
    {
        return Ok(());
    }
    Err(not_built(
        "User.check_roles_added of a new User",
        "frappe:frappe/core/doctype/user/user.py:1056-1069",
    ))
}

/// `set_system_user` (:445-456).
#[pyfunction]
fn user_set_system_user(doc: Bound<'_, PyAny>) -> PyResult<()> {
    let py = doc.py();
    let custom = on(&doc, "user_type")?
        && !frappe(py)?
            .getattr("get_cached_value")?
            .call1(("User Type", doc.getattr("user_type")?, "is_standard"))?
            .is_truthy()?;
    if custom {
        let name = doc.getattr("name")?;
        let fixed = if name.eq("Administrator")? {
            "System User"
        } else if name.eq("Guest")? {
            "Website User"
        } else {
            doc.call_method0("set_roles_and_modules_based_on_user_type")?;
            return Ok(());
        };
        return doc.setattr("user_type", fixed);
    }
    let desk = doc.call_method0("has_desk_access")?.is_truthy()?;
    doc.setattr(
        "user_type",
        if desk { "System User" } else { "Website User" },
    )
}

/// `has_desk_access` (:473-482).
#[pyfunction]
fn user_has_desk_access(doc: Bound<'_, PyAny>) -> R<'_> {
    let py = doc.py();
    if !on(&doc, "roles")? {
        return Ok(b(py, false));
    }
    let table = here(py, "DocType")?.call1(("Role",))?;
    let roles = PyList::empty(py);
    for row in rows(&doc, "roles")? {
        roles.append(row.getattr("role")?)?;
    }
    let access = crate::links::eq(&table.getattr("desk_access")?, 1)?;
    let named = table.getattr("name")?.call_method1("isin", (roles,))?;
    frappe(py)?
        .getattr("db")?
        .call_method1("count", (table, crate::links::and(&access, &named)?))
}

/// `clean_name` (:386-389).
#[pyfunction]
fn user_clean_name(doc: Bound<'_, PyAny>) -> PyResult<()> {
    let py = doc.py();
    for field in ["first_name", "middle_name", "last_name"] {
        let value = get(&doc, field)?;
        if value.is_truthy()? {
            let options = kw(
                py,
                &[
                    ("always_sanitize", b(py, true)),
                    ("disallowed_tags", s(py, "*")),
                ],
            )?;
            let clean = here(py, "sanitize_html")?.call((value,), Some(&options))?;
            doc.call_method1("set", (field, clean))?;
        }
    }
    Ok(())
}

/// `set_full_name` (:391-392).
#[pyfunction]
fn user_set_full_name(doc: Bound<'_, PyAny>) -> PyResult<()> {
    let py = doc.py();
    let parts = PyList::empty(py);
    for field in ["first_name", "middle_name", "last_name"] {
        let part = doc.getattr(field)?;
        if part.is_truthy()? {
            parts.append(part)?;
        }
    }
    doc.setattr("full_name", s(py, " ").call_method1("join", (parts,))?)
}

/// `check_enable_disable` (:394-405).
#[pyfunction]
fn user_check_enable_disable(doc: Bound<'_, PyAny>) -> PyResult<()> {
    let py = doc.py();
    let name = doc.getattr("name")?;
    let enabled = cint(py, doc.getattr("enabled")?)?;
    if !enabled.is_truthy()? {
        if standard(&doc)? {
            let msg = tr(py, "User {0} cannot be disabled")?.call_method1("format", (name,))?;
            return Err(throw(py, &msg, None, None));
        }
        if let Some(manager) = login_manager(py)? {
            manager.call_method("logout", (), Some(&kw(py, &[("user", name.clone())])?))?;
        }
    }
    let options = kw(
        py,
        &[("enable", enabled), ("ignore_permissions", b(py, true))],
    )?;
    here(py, "toggle_notifications")?.call((name,), Some(&options))?;
    doc.call_method0("disable_email_fields_if_user_disabled")?;
    Ok(())
}

/// `ask_pass_update()` (user.py:1241-1251): the users whose email accounts wait for a password, in the
/// default `email_user_password`.
#[pyfunction]
fn user_ask_pass_update(py: Python<'_>) -> PyResult<()> {
    let filters = kw(
        py,
        &[("awaiting_password", o(py, 1)?), ("used_oauth", o(py, 0)?)],
    )?;
    let how = kw(
        py,
        &[
            ("filters", filters.into_any()),
            ("pluck", s(py, "parent")),
            ("distinct", b(py, true)),
        ],
    )?;
    let users = frappe(py)?
        .getattr("get_all")?
        .call(("User Email",), Some(&how))?;
    let users = s(py, ",").call_method1("join", (users,))?;
    db(py)?.call_method1("set_default", ("email_user_password", users))?;
    Ok(())
}

/// `on_update` of a Role Profile (frappe:frappe/core/doctype/role_profile/role_profile.py:28-35): its users
/// are saved again by a job.
#[pyfunction]
fn role_profile_on_update(doc: Bound<'_, PyAny>) -> PyResult<()> {
    let py = doc.py();
    doc.call_method0("clear_cache")?;
    let f = frappe(py)?;
    let mut now = f.getattr("in_test")?;
    if !now.is_truthy()? {
        now = f.getattr("flags")?.getattr("in_install")?;
    }
    let how = kw(
        py,
        &[
            ("now", now),
            ("enqueue_after_commit", b(py, true)),
            ("queue", s(py, "long")),
        ],
    )?;
    doc.call_method("queue_action", ("update_all_users",), Some(&how))?;
    Ok(())
}

/// `update_all_users` of a Role Profile (:37-42): a save of a user takes the roles of his profiles. A save
/// that needs a part which is not built raises here as everywhere, but the profile itself is stored by then:
/// in the job, the roles it no longer gives are taken away first (`take_lost_roles`).
#[pyfunction]
fn role_profile_update_all_users(doc: Bound<'_, PyAny>) -> PyResult<()> {
    let py = doc.py();
    let f = frappe(py)?;
    let of = kw(py, &[("role_profile", doc.getattr("name")?)])?;
    let how = kw(
        py,
        &[("filters", of.into_any()), ("pluck", s(py, "parent"))],
    )?;
    let users = f
        .getattr("get_all")?
        .call(("User Role Profile",), Some(&how))?;
    for user in users.try_iter()? {
        let user = user?;
        let saved = f
            .getattr("get_doc")?
            .call1(("User", user))
            .and_then(|user| user.call_method0("save"));
        if let Err(e) = saved {
            let in_job = local(py)?
                .getattr_opt("job")?
                .is_some_and(|job| !job.is_none());
            if in_job && e.is_instance_of::<pyo3::exceptions::PyNotImplementedError>(py) {
                take_lost_roles(py, &users)?;
            }
            return Err(e);
        }
    }
    Ok(())
}

/// Every user of a changed Role Profile loses, in a transaction of its own, the roles that none of his
/// profiles gives (`populate_role_profile_roles`). Only for a job that then ends in a NotImplementedError.
fn take_lost_roles(py: Python<'_>, users: &Bound<'_, PyAny>) -> PyResult<()> {
    fn list<'py>(doctype: &str, filters: Bound<'py, PyDict>, field: &str) -> R<'py> {
        let py = filters.py();
        let how = kw(
            py,
            &[("filters", filters.into_any()), ("pluck", s(py, field))],
        )?;
        frappe(py)?.getattr("get_all")?.call((doctype,), Some(&how))
    }
    db(py)?.call_method0("rollback")?;
    for user in users.try_iter()? {
        let user = user?;
        if here(py, "STANDARD_USERS")?.contains(&user)? {
            continue;
        }
        let of = kw(
            py,
            &[("parent", user.clone()), ("parenttype", s(py, "User"))],
        )?;
        let profiles = list("User Role Profile", of, "role_profile")?;
        let of = kw(
            py,
            &[
                ("parenttype", s(py, "Role Profile")),
                ("parent", ("in", profiles).into_pyobject(py)?.into_any()),
            ],
        )?;
        let given = list("Has Role", of, "role")?;
        let lost = kw(
            py,
            &[
                ("parent", user.clone()),
                ("parenttype", s(py, "User")),
                ("role", ("not in", given).into_pyobject(py)?.into_any()),
            ],
        )?;
        db(py)?.call_method1("delete", ("Has Role", lost))?;
    }
    db(py)?.call_method0("commit")?;
    for user in users.try_iter()? {
        frappe(py)?
            .getattr("clear_cache")?
            .call((), Some(&kw(py, &[("user", user?)])?))?;
    }
    Ok(())
}

/// `clear_session_defaults()` (frappe:frappe/core/doctype/session_default_settings/
/// session_default_settings.py:58-61), the `on_logout` hook of Frappe.
#[pyfunction]
fn session_clear_defaults(py: Python<'_>) -> PyResult<()> {
    let f = frappe(py)?;
    let settings = f
        .getattr("get_single")?
        .call1(("Session Default Settings",))?;
    for entry in settings.getattr("session_defaults")?.try_iter()? {
        let key = f
            .getattr("scrub")?
            .call1((entry?.getattr("ref_doctype")?,))?;
        mattr(py, "frappe.defaults", "clear_user_default")?.call1((key,))?;
    }
    Ok(())
}

/// `disable_email_fields_if_user_disabled` (:280-284).
#[pyfunction]
fn user_disable_email_fields(doc: Bound<'_, PyAny>) -> PyResult<()> {
    if !on(&doc, "enabled")? {
        for field in ["thread_notify", "send_me_a_copy", "allowed_in_mentions"] {
            doc.setattr(field, 0)?;
        }
    }
    Ok(())
}

/// `toggle_notifications` (frappe:frappe/desk/doctype/notification_settings/notification_settings.py:
/// 132-141).
#[pyfunction]
fn notification_settings_toggle<'py>(
    py: Python<'py>,
    user: Bound<'py, PyAny>,
    enable: Bound<'py, PyAny>,
    ignore_permissions: Bound<'py, PyAny>,
) -> PyResult<()> {
    let f = frappe(py)?;
    let settings = match f.getattr("get_doc")?.call1(("Notification Settings", user)) {
        Ok(doc) => doc,
        Err(e) if is_exc(py, &e, "DoesNotExistError")? => {
            f.call_method0("clear_last_message")?;
            return Ok(());
        }
        Err(e) => return Err(e),
    };
    if settings.getattr("enabled")?.ne(&enable)? {
        settings.setattr("enabled", enable)?;
        settings.call_method(
            "save",
            (),
            Some(&kw(py, &[("ignore_permissions", ignore_permissions)])?),
        )?;
    }
    Ok(())
}

/// `ensure_unique_roles` (:850-855) and `ensure_unique_role_profiles` (:857-862): the later rows of a
/// value are removed; a row without a role too.
#[pyfunction]
fn user_ensure_unique(doc: Bound<'_, PyAny>, table: &str, field: &str) -> PyResult<()> {
    let seen = PySet::empty(doc.py())?;
    let without = table == "roles";
    for row in rows(&doc, table)? {
        let value = row.getattr(field)?;
        if (without && !value.is_truthy()?) || seen.contains(&value)? {
            doc.getattr(table)?.call_method1("remove", (row,))?;
        }
        seen.add(value)?;
    }
    Ok(())
}

/// `remove_all_roles_for_guest` (:840-842).
#[pyfunction]
fn user_remove_all_roles_for_guest(doc: Bound<'_, PyAny>) -> PyResult<()> {
    let py = doc.py();
    if !doc.getattr("name")?.eq("Guest")? {
        return Ok(());
    }
    let kept = PySet::empty(py)?;
    for row in get(&doc, "roles")?.try_iter()? {
        let row = row?;
        if row.getattr("role")?.eq("Guest")? {
            kept.add(row)?;
        }
    }
    let kept = mattr(py, "builtins", "list")?.call1((kept,))?;
    doc.call_method1("set", ("roles", kept))?;
    Ok(())
}

/// `validate_username` (:864-880).
#[pyfunction]
fn user_validate_username(doc: Bound<'_, PyAny>) -> PyResult<()> {
    let py = doc.py();
    if !on(&doc, "username")? && doc.call_method0("is_new")?.is_truthy()? && on(&doc, "first_name")?
    {
        let base = frappe(py)?
            .getattr("scrub")?
            .call1((doc.getattr("first_name")?,))?;
        doc.setattr("username", doc.call_method1("free_username", (base,))?)?;
        doc.getattr("flags")?
            .setattr("username_from_first_name", true)?;
    }
    if !on(&doc, "username")? {
        return Ok(());
    }
    let username = doc.getattr("username")?.call_method1("strip", (" @",))?;
    doc.setattr("username", &username)?;
    if doc.call_method0("username_exists")?.is_truthy()? {
        if doc.getattr("user_type")?.eq("System User")? {
            let msg =
                tr(py, "Username {0} already exists")?.call_method1("format", (&username,))?;
            frappe(py)?.getattr("msgprint")?.call1((msg,))?;
            doc.call_method0("suggest_username")?;
        }
        doc.setattr("username", "")?;
    }
    Ok(())
}

/// `free_username` (:882-890).
#[pyfunction]
fn user_free_username<'py>(doc: Bound<'py, PyAny>, base: Bound<'py, PyAny>) -> R<'py> {
    let py = doc.py();
    if !doc.call_method1("username_exists", (&base,))?.is_truthy()? {
        return Ok(base);
    }
    let prefix = format!("{}-", pystr(&base)?);
    let pattern = format!("{}%", prefix.replace('\\', "_"));
    let filters = kw(py, &[("username", o(py, ("like", pattern))?)])?;
    let taken = frappe(py)?.getattr("get_all")?.call(
        ("User",),
        Some(&kw(
            py,
            &[
                ("filters", filters.into_any()),
                ("pluck", s(py, "username")),
            ],
        )?),
    )?;
    // Python's integers: a name may end in any number of digits, of any script `isdecimal` takes
    let int = mattr(py, "builtins", "int")?;
    let mut highest = o(py, 0)?;
    for username in taken.try_iter()? {
        let last = username?.call_method1("rpartition", ("-",))?.get_item(2)?;
        if last.call_method0("isdecimal")?.is_truthy()? {
            let number = int.call1((last,))?;
            if number.gt(&highest)? {
                highest = number;
            }
        }
    }
    Ok(s(py, &format!("{prefix}{}", pystr(&highest.add(1)?)?)))
}

/// `suggest_username` (:925-942).
#[pyfunction]
fn user_suggest_username(doc: Bound<'_, PyAny>) -> R<'_> {
    let py = doc.py();
    let f = frappe(py)?;
    let scrub = f.getattr("scrub")?;
    let check = |suggestion: Bound<'_, PyAny>| -> PyResult<Option<Py<PyAny>>> {
        let free = doc.getattr("username")?.ne(&suggestion)?
            && !doc
                .call_method1("username_exists", (&suggestion,))?
                .is_truthy()?;
        Ok((free && suggestion.is_truthy()?).then(|| suggestion.unbind()))
    };
    let first = doc.getattr("first_name")?;
    let mut username = check(scrub.call1((&first,))?)?;
    if username.is_none() {
        let last = doc.getattr("last_name")?;
        let last = if last.is_truthy()? { last } else { s(py, "") };
        let full = s(py, "{} {}").call_method1("format", (first, last))?;
        let suggestion = scrub.call1((full,))?;
        // Stock's `_check_suggestion` gives back an empty suggestion too, which counts as none.
        username = check(suggestion)?;
    }
    let Some(username) = username else {
        return Ok(none(py));
    };
    let username = username.into_bound(py);
    let msg = tr(py, "Suggested Username: {0}")?.call_method1("format", (&username,))?;
    f.getattr("msgprint")?.call1((msg,))?;
    Ok(username)
}

/// `username_exists` (:944-945).
#[pyfunction]
#[pyo3(signature = (doc, username=None))]
fn user_username_exists<'py>(
    doc: Bound<'py, PyAny>,
    username: Option<Bound<'py, PyAny>>,
) -> R<'py> {
    let py = doc.py();
    let username = match username {
        Some(u) if u.is_truthy()? => u,
        _ => doc.getattr("username")?,
    };
    let filters = PyDict::new(py);
    filters.set_item("username", username)?;
    filters.set_item("name", ("!=", doc.getattr("name")?))?;
    frappe(py)?
        .getattr("db")?
        .call_method1("get_value", ("User", filters))
}

/// `remove_disabled_roles` (:844-848).
#[pyfunction]
fn user_remove_disabled_roles(doc: Bound<'_, PyAny>) -> PyResult<()> {
    let py = doc.py();
    let off = kw(py, &[("disabled", o(py, 1)?)])?;
    let found = frappe(py)?
        .getattr("get_all")?
        .call(("Role",), Some(&kw(py, &[("filters", off.into_any())])?))?;
    let disabled = PyList::empty(py);
    for row in found.try_iter()? {
        disabled.append(row?.getattr("name")?)?;
    }
    for row in rows(&doc, "roles")? {
        if disabled.contains(row.getattr("role")?)? {
            get(&doc, "roles")?.call_method1("remove", (row,))?;
        }
    }
    Ok(())
}

/// `validate_user_email_inbox` (:951-956).
#[pyfunction]
fn user_validate_user_email_inbox(doc: Bound<'_, PyAny>) -> PyResult<()> {
    let py = doc.py();
    let accounts = PySet::empty(py)?;
    let emails = rows(&doc, "user_emails")?;
    for row in &emails {
        accounts.add(row.getattr("email_account")?)?;
    }
    if accounts.len() != emails.len() {
        let msg = tr(py, "Email Account added multiple times")?;
        return Err(throw(py, &msg, None, None));
    }
    Ok(())
}

/// `validate_allowed_modules` (:330-335).
#[pyfunction]
fn user_validate_allowed_modules(doc: Bound<'_, PyAny>) -> PyResult<()> {
    let py = doc.py();
    if !on(&doc, "module_profile")? {
        return Ok(());
    }
    let profile = frappe(py)?
        .getattr("get_doc")?
        .call1(("Module Profile", doc.getattr("module_profile")?))?;
    doc.call_method1("set", ("block_modules", PyList::empty(py)))?;
    for row in get(&profile, "block_modules")?.try_iter()? {
        let module = kw(py, &[("module", row?.getattr("module")?)])?;
        doc.call_method1("append", ("block_modules", module))?;
    }
    Ok(())
}

/// `validate_user_image` (:337-339).
#[pyfunction]
fn user_validate_user_image(doc: Bound<'_, PyAny>) -> PyResult<()> {
    let image = doc.getattr("user_image")?;
    if image.is_truthy()? && image.len()? > 2000 {
        let msg = tr(doc.py(), "Not a valid User Image.")?;
        return Err(throw(doc.py(), &msg, None, None));
    }
    Ok(())
}

/// `set_time_zone` (:1049-1051).
#[pyfunction]
fn user_set_time_zone(doc: Bound<'_, PyAny>) -> PyResult<()> {
    if !on(&doc, "time_zone")? {
        let zone = frappe(doc.py())?
            .getattr("get_system_settings")?
            .call1(("time_zone",))?;
        doc.setattr("time_zone", zone)?;
    }
    Ok(())
}

/// `get_restricted_ip_list(user)` (:1693-1697).
#[pyfunction]
fn user_get_restricted_ip_list(user: Bound<'_, PyAny>) -> R<'_> {
    let py = user.py();
    if !on(&user, "restrict_ip")? {
        return Ok(none(py));
    }
    let out = PyList::empty(py);
    for ip in user
        .getattr("restrict_ip")?
        .call_method0("strip")?
        .call_method1("split", (",",))?
        .try_iter()?
    {
        out.append(ip?.call_method0("strip")?)?;
    }
    Ok(out.into_any())
}

/// `validate_ip_addr` (:1071-1072).
#[pyfunction]
fn user_validate_ip_addr(doc: Bound<'_, PyAny>) -> PyResult<()> {
    let list = doc.call_method0("get_restricted_ip_list")?;
    doc.setattr(
        "restrict_ip",
        s(doc.py(), ",").call_method1("join", (list,))?,
    )
}

/// `set_social_login_userid` (:966-972).
#[pyfunction]
#[pyo3(signature = (doc, provider, userid, username=None))]
fn user_set_social_login_userid<'py>(
    doc: Bound<'py, PyAny>,
    provider: Bound<'py, PyAny>,
    userid: Bound<'py, PyAny>,
    username: Option<Bound<'py, PyAny>>,
) -> PyResult<()> {
    let row = kw(doc.py(), &[("provider", provider), ("userid", userid)])?;
    if let Some(username) = username {
        if username.is_truthy()? {
            row.set_item("username", username)?;
        }
    }
    doc.call_method1("append", ("social_logins", row))?;
    Ok(())
}

/// `set_frappe_social_login_userid` (:974-998): this site's own sign-in identifier of the user, made
/// once and kept.
#[pyfunction]
fn user_set_frappe_social_login_userid(doc: Bound<'_, PyAny>) -> PyResult<()> {
    let py = doc.py();
    if standard(&doc)? {
        return Ok(());
    }
    let f = frappe(py)?;
    let mut stored = none(py);
    if !doc.call_method0("is_new")?.is_truthy()? {
        let filters = kw(
            py,
            &[
                ("parent", doc.getattr("name")?),
                ("provider", s(py, "frappe")),
            ],
        )?;
        stored = f
            .getattr("db")?
            .call_method1("get_value", ("User Social Login", filters, "userid"))?;
    }
    let mut logins = Vec::new();
    for row in rows(&doc, "social_logins")? {
        if row.getattr("provider")?.eq("frappe")? {
            logins.push(row);
        }
    }
    if stored.is_truthy()? {
        let Some((first, extra)) = logins.split_first() else {
            doc.call_method1("set_social_login_userid", ("frappe", stored))?;
            return Ok(());
        };
        first.setattr("userid", stored)?;
        for row in extra {
            doc.getattr("social_logins")?
                .call_method1("remove", (row,))?;
        }
    } else if logins.is_empty() {
        let hash = f
            .getattr("generate_hash")?
            .call((), Some(&kw(py, &[("length", o(py, 39)?)])?))?;
        doc.call_method1("set_social_login_userid", ("frappe", hash))?;
    }
    Ok(())
}

// ---- roles -----------------------------------------------------------------------------------------

/// `append_roles(*roles)` (:818-824).
#[pyfunction]
fn user_append_roles(doc: Bound<'_, PyAny>, roles: Bound<'_, PyAny>) -> PyResult<()> {
    let py = doc.py();
    let current = PySet::empty(py)?;
    for row in get(&doc, "roles")?.try_iter()? {
        current.add(row?.getattr("role")?)?;
    }
    for role in roles.try_iter()? {
        let role = role?;
        if !current.contains(&role)? {
            doc.call_method1("append", ("roles", kw(py, &[("role", role)])?))?;
        }
    }
    Ok(())
}

/// `remove_roles(*roles)` (:832-838).
#[pyfunction]
fn user_remove_roles(doc: Bound<'_, PyAny>, roles: Bound<'_, PyAny>) -> PyResult<()> {
    let existing = PyDict::new(doc.py());
    for row in get(&doc, "roles")?.try_iter()? {
        let row = row?;
        existing.set_item(row.getattr("role")?, row)?;
    }
    for role in roles.try_iter()? {
        if let Some(row) = existing.get_item(role?)? {
            get(&doc, "roles")?.call_method1("remove", (row,))?;
        }
    }
    doc.call_method0("save")?;
    Ok(())
}

// ---- on_update -------------------------------------------------------------------------------------

/// `share_with_self` (:484-490).
#[pyfunction]
fn user_share_with_self(doc: Bound<'_, PyAny>) -> PyResult<()> {
    let py = doc.py();
    if standard(&doc)? {
        return Ok(());
    }
    let name = doc.getattr("name")?;
    let flags = kw(py, &[("ignore_share_permission", b(py, true))])?;
    mattr(py, "frappe.share", "add_docshare")?.call(
        (doc.getattr("doctype")?, &name, &name),
        Some(&kw(
            py,
            &[
                ("write", o(py, 1)?),
                ("share", o(py, 1)?),
                ("flags", flags.into_any()),
            ],
        )?),
    )?;
    Ok(())
}

/// `send_password_notification(new_password)` (:492-522), of a User that is not new.
#[pyfunction]
fn user_send_password_notification(
    doc: Bound<'_, PyAny>,
    new_password: Bound<'_, PyAny>,
) -> PyResult<()> {
    if flag(&doc, "in_insert")? {
        if standard(&doc)? {
            return Ok(());
        }
        return Err(not_built(
            "User.send_password_notification of a new User",
            "frappe:frappe/core/doctype/user/user.py:494-513",
        ));
    }
    doc.call_method1("set_new_password", (new_password,))?;
    Ok(())
}

/// `set_new_password(new_password=None)` (:407-443).
#[pyfunction]
fn user_set_new_password(doc: Bound<'_, PyAny>, new_password: Bound<'_, PyAny>) -> PyResult<()> {
    if !new_password.is_truthy()? || flag(&doc, "in_insert")? {
        return Ok(());
    }
    Err(not_built(
        "User.set_new_password (the password, its notification and its email)",
        "frappe:frappe/core/doctype/user/user.py:407-443",
    ))
}

/// `on_update` (:341-380).
#[pyfunction]
fn user_on_update(doc: Bound<'_, PyAny>) -> PyResult<()> {
    let py = doc.py();
    let f = frappe(py)?;
    let name = doc.getattr("name")?;
    let of_user = || kw(py, &[("user", name.clone())]);
    doc.call_method0("share_with_self")?;
    here(py, "clear_notifications")?.call((), Some(&of_user()?))?;
    f.getattr("clear_cache")?.call((), Some(&of_user()?))?;
    let mut now = f.getattr("in_test")?;
    if !now.is_truthy()? {
        now = get(&f.getattr("flags")?, "in_install")?;
    }
    doc.call_method1("send_password_notification", (doc.getattr(NEW_PASSWORD)?,))?;
    doc.setattr(NEW_PASSWORD, none(py))?;
    f.getattr("enqueue")?.call(
        ("frappe.core.doctype.user.user.create_contact",),
        Some(&kw(
            py,
            &[
                ("user", doc.clone()),
                ("ignore_mandatory", b(py, true)),
                ("now", now),
                ("enqueue_after_commit", b(py, true)),
            ],
        )?),
    )?;

    let set_default = |key: &str, value: Bound<'_, PyAny>| -> PyResult<()> {
        mattr(py, "frappe.defaults", "set_default")?.call1((key, value, &name))?;
        Ok(())
    };
    if on(&doc, "time_zone")? {
        set_default("time_zone", doc.getattr("time_zone")?)?;
    }
    if changed(&doc, "language")? {
        let keys = [
            "date_format",
            "time_format",
            "number_format",
            "first_day_of_the_week",
        ];
        if on(&doc, "language")? {
            let language = f
                .getattr("get_doc")?
                .call1(("Language", doc.getattr("language")?))?;
            for key in keys {
                let value = get(&language, key)?;
                if value.is_truthy()? {
                    set_default(key, value)?;
                }
            }
        } else {
            for key in keys {
                mattr(py, "frappe.defaults", "clear_default")?
                    .call((key,), Some(&kw(py, &[("parent", name.clone())])?))?;
            }
        }
    }

    let forget = |key: &str| f.getattr("cache")?.call_method1("delete_key", (key,));
    if changed(&doc, "enabled")? {
        forget("users_for_mentions")?;
        forget("enabled_users")?;
    } else if changed(&doc, "allowed_in_mentions")? || changed(&doc, "user_type")? {
        forget("users_for_mentions")?;
    }
    if changed(&doc, "user_type")? {
        here(py, "clear_sessions")?.call(
            (),
            Some(&kw(py, &[("user", name.clone()), ("force", b(py, true))])?),
        )?;
    }
    Ok(())
}

/// `contact.add_phone(phone, <primary>=not any(row.<primary> == 1 for row in contact.phone_nos))`, when no
/// row of the Contact has the number (:1666-1686).
fn add_missing_phone(
    contact: &Bound<'_, PyAny>,
    phone: Bound<'_, PyAny>,
    primary: &str,
) -> PyResult<()> {
    if !phone.is_truthy()? {
        return Ok(());
    }
    for row in contact.getattr("phone_nos")?.try_iter()? {
        if row?.getattr("phone")?.eq(&phone)? {
            return Ok(());
        }
    }
    let mut first = true;
    for row in contact.getattr("phone_nos")?.try_iter()? {
        if row?.getattr(primary)?.eq(1)? {
            first = false;
            break;
        }
    }
    let py = contact.py();
    contact.call_method(
        "add_phone",
        (phone,),
        Some(&kw(py, &[(primary, b(py, first))])?),
    )?;
    Ok(())
}

/// `create_contact(user, ignore_links=False, ignore_mandatory=False)` (:1626-1690), a job of every save.
#[pyfunction]
fn user_create_contact(
    user: Bound<'_, PyAny>,
    ignore_links: Bound<'_, PyAny>,
    ignore_mandatory: Bound<'_, PyAny>,
) -> PyResult<()> {
    let py = user.py();
    let name = user.getattr("name")?;
    if name.eq("Administrator")? || name.eq("Guest")? {
        return Ok(());
    }
    let f = frappe(py)?;
    let of_user = |field: &str| user.getattr(field);
    let known = mattr(
        py,
        "frappe.contacts.doctype.contact.contact",
        "get_contact_name",
    )?
    .call1((of_user("email")?,))?;
    if !known.is_truthy()? {
        let insert = || -> PyResult<()> {
            let record = kw(
                py,
                &[
                    ("doctype", s(py, "Contact")),
                    ("first_name", of_user("first_name")?),
                    ("last_name", of_user("last_name")?),
                    ("user", name.clone()),
                    ("gender", of_user("gender")?),
                ],
            )?;
            let contact = f.getattr("get_doc")?.call1((record,))?;
            for (field, method, primary) in [
                ("email", "add_email", "is_primary"),
                ("phone", "add_phone", "is_primary_phone"),
                ("mobile_no", "add_phone", "is_primary_mobile_no"),
            ] {
                let value = of_user(field)?;
                if value.is_truthy()? {
                    contact.call_method(
                        method,
                        (value,),
                        Some(&kw(py, &[(primary, b(py, true))])?),
                    )?;
                }
            }
            let how = kw(
                py,
                &[
                    ("ignore_permissions", b(py, true)),
                    ("ignore_links", ignore_links.clone()),
                    ("ignore_mandatory", ignore_mandatory.clone()),
                ],
            )?;
            contact.call_method("insert", (), Some(&how)).map(drop)
        };
        return match insert() {
            Err(e) if is_exc(py, &e, "DuplicateEntryError")? => Ok(()),
            other => other,
        };
    }
    let update = || -> PyResult<()> {
        let contact = f.getattr("get_doc")?.call1(("Contact", known))?;
        for field in ["first_name", "last_name", "gender"] {
            contact.setattr(field, of_user(field)?)?;
        }
        add_missing_phone(&contact, of_user("phone")?, "is_primary_phone")?;
        add_missing_phone(&contact, of_user("mobile_no")?, "is_primary_mobile_no")?;
        contact
            .call_method(
                "save",
                (),
                Some(&kw(py, &[("ignore_permissions", b(py, true))])?),
            )
            .map(drop)
    };
    match update() {
        Err(e) if is_exc(py, &e, "TimestampMismatchError")? => {
            let again = f.getattr("RetryBackgroundJobError")?.call0()?;
            again.setattr("__context__", e.value(py))?;
            Err(PyErr::from_value(again))
        }
        other => other,
    }
}

pub(crate) fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    macro_rules! add {
        ($($f:ident),* $(,)?) => { $( m.add_function(wrap_pyfunction!($f, m)?)?; )* };
    }
    add!(
        user_validate,
        user_password_strength_test,
        user_validate_email_type,
        user_validate_email_domain,
        user_populate_role_profile_roles,
        user_move_role_profile_name,
        user_sync_role_profile_name,
        user_check_roles_added,
        user_set_system_user,
        user_has_desk_access,
        user_clean_name,
        user_set_full_name,
        user_ask_pass_update,
        role_profile_on_update,
        role_profile_update_all_users,
        session_clear_defaults,
        user_check_enable_disable,
        user_disable_email_fields,
        notification_settings_toggle,
        user_ensure_unique,
        user_remove_all_roles_for_guest,
        user_validate_username,
        user_free_username,
        user_suggest_username,
        user_username_exists,
        user_remove_disabled_roles,
        user_validate_user_email_inbox,
        user_validate_allowed_modules,
        user_validate_user_image,
        user_set_time_zone,
        user_get_restricted_ip_list,
        user_validate_ip_addr,
        user_set_social_login_userid,
        user_set_frappe_social_login_userid,
        user_append_roles,
        user_remove_roles,
        user_share_with_self,
        user_send_password_notification,
        user_set_new_password,
        user_on_update,
        user_create_contact,
    );
    Ok(())
}
