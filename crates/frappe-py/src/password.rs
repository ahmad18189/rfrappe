//! BOT-03 batch 1b: `frappe.utils.password` (frappe:frappe/utils/password.py), the `__Auth` table.
//! Hashing is passlib's and the cipher `cryptography`'s, called where stock calls them; which row
//! is read or written, and what a missing, wrong or undecryptable secret does, is decided here. A
//! function stock calls by its module-level name is looked up on the Python module.
//!
//! Not built, and failing visibly: writing a missing `encryption_key` to `site_config.json`
//! (`frappe.installer.update_site_config`), and the SQLite and PostgreSQL upserts.

use crate::desk_assign::{db, is_exc, mattr, none, o, throw, tr};
use crate::qb::RunQuery;
use crate::utils::{cstr_obj, frappe, kw, local, not_built, pystr, s, R};
use pyo3::basic::CompareOp;
use pyo3::prelude::*;
use pyo3::types::PyTuple;

const PASSWORD: &str = "frappe.utils.password";

fn sibling<'py>(py: Python<'py>, name: &str) -> R<'py> {
    mattr(py, PASSWORD, name)
}

fn qb(py: Python<'_>) -> R<'_> {
    frappe(py)?.getattr("qb")
}

/// `(Auth.a == x) & (Auth.b == y) & ...`
fn all_equal<'py>(auth: &Bound<'py, PyAny>, pairs: &[(&str, &Bound<'py, PyAny>)]) -> R<'py> {
    let mut cond: Option<Bound<'py, PyAny>> = None;
    for (col, value) in pairs {
        let one = auth.getattr(*col)?.rich_compare(value, CompareOp::Eq)?;
        cond = Some(match cond {
            Some(c) => c.bitand(one)?,
            None => one,
        });
    }
    Ok(cond.unwrap_or_else(|| none(auth.py())))
}

fn maria(py: Python<'_>, line: &str) -> PyResult<()> {
    let kind = pystr(&db(py)?.getattr("db_type")?)?;
    if kind == "mariadb" {
        Ok(())
    } else {
        Err(not_built(&format!("frappe.utils.password on {kind}"), line))
    }
}

/// `frappe.qb.into(Auth).columns(...).insert(doctype, name, fieldname, value, encrypted)`.
fn insert_row<'py>(
    auth: &Bound<'py, PyAny>,
    row: [Bound<'py, PyAny>; 4],
    encrypted: i64,
) -> R<'py> {
    let py = auth.py();
    let columns = ["doctype", "name", "fieldname", "password", "encrypted"]
        .iter()
        .map(|c| auth.getattr(*c))
        .collect::<PyResult<Vec<_>>>()?;
    let [doctype, name, fieldname, value] = row;
    qb(py)?
        .call_method1("into", (auth,))?
        .call_method1("columns", PyTuple::new(py, columns)?)?
        .call_method1("insert", (doctype, name, fieldname, value, encrypted))
}

/// `get_decrypted_password` (password.py:23-48).
#[pyfunction]
fn password_get_decrypted_password<'py>(
    py: Python<'py>,
    doctype: Bound<'py, PyAny>,
    name: Bound<'py, PyAny>,
    fieldname: Bound<'py, PyAny>,
    raise_exception: Bound<'py, PyAny>,
) -> R<'py> {
    let auth = sibling(py, "Auth")?;
    let one = o(py, 1)?;
    let cond = all_equal(
        &auth,
        &[
            ("doctype", &doctype),
            ("name", &name),
            ("fieldname", &fieldname),
            ("encrypted", &one),
        ],
    )?;
    let rows = qb(py)?
        .call_method1("from_", (&auth,))?
        .call_method1("select", (auth.getattr("password")?,))?
        .call_method1("where", (cond,))?
        .call_method1("limit", (1,))?
        .run_query()?;
    if rows.is_truthy()? {
        let stored = rows.get_item(0)?.get_item(0)?;
        if stored.is_truthy()? {
            let key = format!(
                "{}.{}.{}",
                pystr(&doctype)?,
                pystr(&name)?,
                pystr(&fieldname)?
            );
            let kwargs = kw(py, &[("key", s(py, &key))])?;
            return match sibling(py, "decrypt")?.call((stored,), Some(&kwargs)) {
                Err(e) if is_exc(py, &e, "ValidationError")? && !raise_exception.is_truthy()? => {
                    Ok(none(py))
                }
                other => other,
            };
        }
    }
    if raise_exception.is_truthy()? {
        let msg = tr(py, "Password not found for {0} {1} {2}")?
            .call_method1("format", (doctype, name, fieldname))?;
        return Err(throw(py, &msg, None, None));
    }
    Ok(none(py))
}

/// `set_encrypted_password` (password.py:51-76). Over a row that exists it writes `password` only,
/// so a hashed row keeps `encrypted` 0, as in stock.
#[pyfunction]
fn password_set_encrypted_password<'py>(
    py: Python<'py>,
    doctype: Bound<'py, PyAny>,
    name: Bound<'py, PyAny>,
    pwd: Bound<'py, PyAny>,
    fieldname: Bound<'py, PyAny>,
) -> PyResult<()> {
    maria(py, "frappe:frappe/utils/password.py:61-68")?;
    let auth = sibling(py, "Auth")?;
    let secret = sibling(py, "encrypt")?.call1((pwd,))?;
    let column = auth.getattr("password")?;
    let new = mattr(py, "pypika.terms", "Values")?.call1((&column,))?;
    let query = insert_row(&auth, [doctype, name, fieldname, secret], 1)?
        .call_method1("on_duplicate_key_update", (column, new))?;
    let Err(e) = query.run_query() else {
        return Ok(());
    };
    let db = db(py)?;
    if e.value(py).is_instance(&db.getattr("DataError")?)?
        && db
            .call_method1("is_data_too_long", (e.value(py),))?
            .is_truthy()?
    {
        let msg = tr(py, "Most probably your password is too long.")?;
        frappe(py)?.getattr("throw")?.call(
            (msg,),
            Some(&kw(py, &[("exc", e.value(py).clone().into_any())])?),
        )?;
    }
    Err(e)
}

/// `remove_encrypted_password` (password.py:79-80): any row of that name, hashed or encrypted.
#[pyfunction]
fn password_remove_encrypted_password<'py>(
    py: Python<'py>,
    doctype: Bound<'py, PyAny>,
    name: Bound<'py, PyAny>,
    fieldname: Bound<'py, PyAny>,
) -> PyResult<()> {
    let filters = kw(
        py,
        &[
            ("doctype", doctype),
            ("name", name),
            ("fieldname", fieldname),
        ],
    )?;
    db(py)?.call_method1("delete", ("__Auth", filters))?;
    Ok(())
}

/// `has_password` (password.py:83-97).
#[pyfunction]
fn password_has_password<'py>(py: Python<'py>, user: Bound<'py, PyAny>) -> PyResult<bool> {
    let auth = sibling(py, "Auth")?;
    let zero = o(py, 0)?;
    let cond = all_equal(
        &auth,
        &[
            ("doctype", &s(py, "User")),
            ("name", &user),
            ("fieldname", &s(py, "password")),
            ("encrypted", &zero),
        ],
    )?;
    qb(py)?
        .call_method1("from_", (&auth,))?
        .call_method1("select", (auth.getattr("name")?,))?
        .call_method1("where", (cond,))?
        .call_method1("limit", (1,))?
        .run_query()?
        .is_truthy()
}

/// `check_password` (password.py:100-130): the stored name, or AuthenticationError without a
/// message in the log.
#[pyfunction]
fn password_check_password<'py>(
    py: Python<'py>,
    user: Bound<'py, PyAny>,
    pwd: Bound<'py, PyAny>,
    doctype: Bound<'py, PyAny>,
    fieldname: Bound<'py, PyAny>,
    delete_tracker_cache: Bound<'py, PyAny>,
) -> R<'py> {
    let auth = sibling(py, "Auth")?;
    let zero = o(py, 0)?;
    let cond = all_equal(
        &auth,
        &[
            ("doctype", &doctype),
            ("name", &user),
            ("fieldname", &fieldname),
            ("encrypted", &zero),
        ],
    )?;
    let rows = qb(py)?
        .call_method1("from_", (&auth,))?
        .call_method1("select", (auth.getattr("name")?, auth.getattr("password")?))?
        .call_method1("where", (cond,))?
        .call_method1("limit", (1,))?
        .run_query_with(Some(&kw(py, &[("as_dict", o(py, true)?)])?))?;
    let hasher = sibling(py, "passlibctx")?;
    let stored = if rows.is_truthy()? {
        let row = rows.get_item(0)?;
        let hash = row.getattr("password")?;
        let good = hasher.call_method1("verify", (&pwd, &hash))?.is_truthy()?;
        good.then_some((row, hash))
    } else {
        None
    };
    let Some((row, hash)) = stored else {
        let msg = tr(py, "Incorrect User or Password")?;
        return Err(PyErr::from_value(
            frappe(py)?.getattr("AuthenticationError")?.call1((msg,))?,
        ));
    };
    let user = row.getattr("name")?; // lettercase agnostic
    if delete_tracker_cache.is_truthy()? {
        sibling(py, "delete_login_failed_cache")?.call1((&user,))?;
    }
    if hasher.call_method1("needs_update", (hash,))?.is_truthy()? {
        sibling(py, "update_password")?.call1((&user, pwd, doctype, fieldname))?;
    }
    Ok(user)
}

/// `delete_login_failed_cache` (password.py:133-134).
#[pyfunction]
fn password_delete_login_failed_cache(py: Python<'_>, user: Bound<'_, PyAny>) -> PyResult<()> {
    frappe(py)?
        .getattr("cache")?
        .call_method1("hdel", ("login_failed_count", user))?;
    Ok(())
}

/// `update_password` (password.py:137-177).
#[pyfunction]
fn password_update_password<'py>(
    py: Python<'py>,
    user: Bound<'py, PyAny>,
    pwd: Bound<'py, PyAny>,
    doctype: Bound<'py, PyAny>,
    fieldname: Bound<'py, PyAny>,
    logout_all_sessions: Bound<'py, PyAny>,
) -> PyResult<()> {
    let hash = sibling(py, "passlibctx")?.call_method1("hash", (pwd,))?;
    maria(py, "frappe:frappe/utils/password.py:160-169")?;
    let auth = sibling(py, "Auth")?;
    insert_row(&auth, [doctype, user.clone(), fieldname, hash.clone()], 0)?
        .call_method1("on_duplicate_key_update", (auth.getattr("password")?, hash))?
        .call_method1("on_duplicate_key_update", (auth.getattr("encrypted")?, 0))?
        .run_query()?;
    if logout_all_sessions.is_truthy()? {
        let yes = o(py, true)?;
        mattr(py, "frappe.sessions", "clear_sessions")?.call(
            (),
            Some(&kw(
                py,
                &[
                    ("user", user),
                    ("keep_current", yes.clone()),
                    ("force", yes),
                ],
            )?),
        )?;
    }
    Ok(())
}

/// `delete_all_passwords_for` (password.py:180-185).
#[pyfunction]
fn password_delete_all_passwords_for<'py>(
    py: Python<'py>,
    doctype: Bound<'py, PyAny>,
    name: Bound<'py, PyAny>,
) -> PyResult<()> {
    let db = db(py)?;
    let filters = kw(py, &[("doctype", doctype), ("name", name)])?;
    match db.call_method1("delete", ("__Auth", filters)) {
        Err(e)
            if e.is_instance_of::<pyo3::exceptions::PyException>(py)
                && db
                    .call_method1("is_missing_column", (e.value(py),))?
                    .is_truthy()? =>
        {
            Ok(())
        }
        other => other.map(|_| ()),
    }
}

/// `frappe.qb.update(Auth).set(Auth.<col>, new).where(...).run()`.
fn rename<'py>(
    py: Python<'py>,
    column: &str,
    doctype: &Bound<'py, PyAny>,
    old: &Bound<'py, PyAny>,
    new: Bound<'py, PyAny>,
) -> PyResult<()> {
    let auth = sibling(py, "Auth")?;
    let cond = all_equal(&auth, &[("doctype", doctype), (column, old)])?;
    qb(py)?
        .call_method1("update", (&auth,))?
        .call_method1("set", (auth.getattr(column)?, new))?
        .call_method1("where", (cond,))?
        .run_query()?;
    Ok(())
}

/// `rename_password` (password.py:188-192).
#[pyfunction]
fn password_rename_password<'py>(
    py: Python<'py>,
    doctype: Bound<'py, PyAny>,
    old_name: Bound<'py, PyAny>,
    new_name: Bound<'py, PyAny>,
) -> PyResult<()> {
    rename(py, "name", &doctype, &old_name, new_name)
}

/// `rename_password_field` (password.py:195-198).
#[pyfunction]
fn password_rename_password_field<'py>(
    py: Python<'py>,
    doctype: Bound<'py, PyAny>,
    old_fieldname: Bound<'py, PyAny>,
    new_fieldname: Bound<'py, PyAny>,
) -> PyResult<()> {
    rename(py, "fieldname", &doctype, &old_fieldname, new_fieldname)
}

/// `Fernet(encode(encryption_key or get_encryption_key()))`.
fn cipher<'py>(py: Python<'py>, key: &Bound<'py, PyAny>) -> R<'py> {
    let key = if key.is_truthy()? {
        key.clone()
    } else {
        sibling(py, "get_encryption_key")?.call0()?
    };
    let key = sibling(py, "encode")?.call1((key,))?;
    mattr(py, "cryptography.fernet", "Fernet")?.call1((key,))
}

/// `encrypt` (password.py:206-215).
#[pyfunction]
fn password_encrypt<'py>(
    py: Python<'py>,
    txt: Bound<'py, PyAny>,
    encryption_key: Bound<'py, PyAny>,
) -> R<'py> {
    let suite = match cipher(py, &encryption_key) {
        Ok(c) => c,
        // A key RFrappe cannot make yet is not an invalid one.
        Err(e) if e.is_instance_of::<pyo3::exceptions::PyNotImplementedError>(py) => return Err(e),
        Err(e) if e.is_instance_of::<pyo3::exceptions::PyException>(py) => {
            let msg = tr(py, "Encryption key is in invalid format!")?;
            return Err(throw(py, &msg, None, None));
        }
        Err(e) => return Err(e),
    };
    let plain = sibling(py, "encode")?.call1((txt,))?;
    cstr_obj(py, &suite.call_method1("encrypt", (plain,))?)
}

/// `decrypt` (password.py:218-237).
#[pyfunction]
fn password_decrypt<'py>(
    py: Python<'py>,
    txt: Bound<'py, PyAny>,
    encryption_key: Bound<'py, PyAny>,
    key: Bound<'py, PyAny>,
) -> R<'py> {
    let plain = cipher(py, &encryption_key)
        .and_then(|suite| suite.call_method1("decrypt", (sibling(py, "encode")?.call1((txt,))?,)));
    match plain {
        Ok(v) => cstr_obj(py, &v),
        Err(e)
            if e.value(py)
                .is_instance(&mattr(py, "cryptography.fernet", "InvalidToken")?)? =>
        {
            let mut msg = String::new();
            if key.is_truthy()? {
                msg +=
                    &pystr(&tr(py, "Failed to decrypt key {0}")?.call_method1("format", (key,))?)?;
                msg += "<br><br>";
            }
            msg += &pystr(&tr(
                py,
                "Encryption key is invalid! Please check site_config.json",
            )?)?;
            msg += "<br><br>";
            msg += &pystr(&tr(py, "If you have recently restored the site, you may need to copy the site_config.json containing the original encryption key.")?)?;
            msg += "<br><br>";
            msg += &pystr(&tr(py, "Please visit https://frappecloud.com/docs/sites/migrate-an-existing-site#encryption-key for more information.")?)?;
            Err(throw(py, &s(py, &msg), None, None))
        }
        Err(e) => Err(e),
    }
}

/// `get_encryption_key` (password.py:240-251): the key of the request's config, else the one
/// another process has written to the file since.
#[pyfunction]
fn password_get_encryption_key(py: Python<'_>) -> R<'_> {
    let conf = local(py)?.getattr("conf")?;
    if !conf.contains("encryption_key")? {
        let key = mattr(py, "frappe.config", "get_site_config")?
            .call0()?
            .call_method1("get", ("encryption_key",))?;
        if !key.is_truthy()? {
            return Err(not_built(
                "writing a new encryption_key to site_config.json (frappe.installer.update_site_config)",
                "frappe:frappe/utils/password.py:246-248",
            ));
        }
        conf.setattr("encryption_key", key)?;
    }
    conf.getattr("encryption_key")
}

/// `get_password_reset_limit` (password.py:254-259).
#[pyfunction]
fn password_get_password_reset_limit(py: Python<'_>) -> R<'_> {
    let f = frappe(py)?;
    if f.getattr("get_roles")?
        .call0()?
        .contains("System Manager")?
    {
        return o(py, 1000);
    }
    let limit = f
        .getattr("get_system_settings")?
        .call1(("password_reset_limit",))?;
    if limit.is_truthy()? {
        Ok(limit)
    } else {
        o(py, 3)
    }
}

pub(crate) fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(password_get_decrypted_password, m)?)?;
    m.add_function(wrap_pyfunction!(password_set_encrypted_password, m)?)?;
    m.add_function(wrap_pyfunction!(password_remove_encrypted_password, m)?)?;
    m.add_function(wrap_pyfunction!(password_has_password, m)?)?;
    m.add_function(wrap_pyfunction!(password_check_password, m)?)?;
    m.add_function(wrap_pyfunction!(password_delete_login_failed_cache, m)?)?;
    m.add_function(wrap_pyfunction!(password_update_password, m)?)?;
    m.add_function(wrap_pyfunction!(password_delete_all_passwords_for, m)?)?;
    m.add_function(wrap_pyfunction!(password_rename_password, m)?)?;
    m.add_function(wrap_pyfunction!(password_rename_password_field, m)?)?;
    m.add_function(wrap_pyfunction!(password_encrypt, m)?)?;
    m.add_function(wrap_pyfunction!(password_decrypt, m)?)?;
    m.add_function(wrap_pyfunction!(password_get_encryption_key, m)?)?;
    m.add_function(wrap_pyfunction!(password_get_password_reset_limit, m)?)?;
    Ok(())
}
