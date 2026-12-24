//! What tells an RFrappe worker that its copy of a DocType's metadata is stale (decision 0007,
//! B1): one token per DocType in the shared Redis, `doctype_meta::{doctype}::rfrappe`, a random
//! `str` under stock's key prefix (frappe:frappe/utils/redis_wrapper.py:60-70) and pickle
//! protocol. Every stock path that deletes `doctype_meta::{doctype}` deletes the token too, by
//! the wildcard `*{doctype}*` or by the prefix (frappe:frappe/cache_manager.py:141-196,
//! frappe:frappe/model/meta.py:92-97), and after the commit as well. Stock never reads it.
//!
//! A token is compared as Redis holds it. Any Redis failure reads as "no token": the metadata is
//! then read from the database and not kept. A renewal (`renew`) that fails is remembered by the
//! process and sent again before it next asks Redis for a token.

use crate::cache::shared_client as client;
use crate::imports::Modules;
use pyo3::prelude::*;
use pyo3::types::{PyBytes, PyDict, PyTuple};
use std::collections::BTreeSet;
use std::sync::{Mutex, MutexGuard};

/// A DocType's token, as the bytes Redis holds.
pub(crate) type Token = Vec<u8>;

const SUFFIX: &str = "::rfrappe";

fn key(doctype: &str) -> String {
    format!("doctype_meta::{doctype}{SUFFIX}")
}

/// The full Redis names of the tokens whose renewal Redis did not answer. No Python runs under
/// the lock.
static MISSED: Mutex<BTreeSet<Vec<u8>>> = Mutex::new(BTreeSet::new());

fn missed() -> MutexGuard<'static, BTreeSet<Vec<u8>>> {
    MISSED.lock().unwrap_or_else(|poison| poison.into_inner())
}

fn name<'py>(py: Python<'py>, key: &str) -> PyResult<Bound<'py, PyBytes>> {
    Ok(PyBytes::new(py, &crate::cache::make_key(py, key)?))
}

/// A Redis answer, with any error of the Redis client as None.
fn answer<'py>(
    py: Python<'py>,
    r: PyResult<Bound<'py, PyAny>>,
) -> PyResult<Option<Bound<'py, PyAny>>> {
    match r {
        Ok(v) => Ok(Some(v)),
        Err(e) if e.is_instance(py, &py.module("redis.exceptions")?.getattr("RedisError")?) => {
            Ok(None)
        }
        Err(e) => Err(e),
    }
}

/// A new token's value: random, and not from `random`, whose stream belongs to the apps.
fn fresh(py: Python<'_>) -> PyResult<Bound<'_, PyAny>> {
    let text = py
        .module("os")?
        .call_method1("urandom", (16,))?
        .call_method0("hex")?;
    crate::shared_value::dumps("a DocType's token", &text)
}

/// A new token under each of the full names `tokens`, and stock's own key of that DocType deleted.
/// If Redis does not answer they are remembered, and the answer is false.
fn send_renewals(
    py: Python<'_>,
    client: &Bound<'_, PyAny>,
    tokens: BTreeSet<Vec<u8>>,
) -> PyResult<bool> {
    if tokens.is_empty() {
        return Ok(true);
    }
    let send = || -> PyResult<Bound<'_, PyAny>> {
        let transaction = PyDict::new(py);
        transaction.set_item("transaction", false)?;
        let pipe = client.call_method("pipeline", (), Some(&transaction))?;
        for token in &tokens {
            pipe.call_method1("set", (PyBytes::new(py, token), fresh(py)?))?;
            let stock = token.strip_suffix(SUFFIX.as_bytes()).unwrap_or(token);
            pipe.call_method1("unlink", (PyBytes::new(py, stock),))?;
        }
        pipe.call_method0("execute")
    };
    let sent = answer(py, send());
    if !matches!(sent, Ok(Some(_))) {
        missed().extend(tokens);
    }
    Ok(sent?.is_some())
}

/// The client to ask for tokens, once the renewals that Redis missed have reached it. If they do
/// not, this call trusts no token: None, as without Redis. While one thread sends them, a request in
/// another thread can still trust an old token, once.
fn asked(py: Python<'_>) -> PyResult<Option<Bound<'_, PyAny>>> {
    let Some(client) = client(py)? else {
        return Ok(None);
    };
    let again = std::mem::take(&mut *missed());
    Ok(send_renewals(py, &client, again)?.then_some(client))
}

/// `SET NX`, then `GET`: the DocType's token, and whether this call made it. Asked before the
/// metadata is read, so a change after that leaves the token missing or different.
pub(crate) fn take(py: Python<'_>, doctype: &str) -> PyResult<(Option<Token>, bool)> {
    let Some(client) = asked(py)? else {
        return Ok((None, false));
    };
    let name = name(py, &key(doctype))?;
    let ask = || -> PyResult<Bound<'_, PyAny>> {
        let transaction = PyDict::new(py);
        transaction.set_item("transaction", false)?;
        let pipe = client.call_method("pipeline", (), Some(&transaction))?;
        let nx = PyDict::new(py);
        nx.set_item("nx", true)?;
        pipe.call_method("set", (&name, fresh(py)?), Some(&nx))?;
        pipe.call_method1("get", (&name,))?;
        pipe.call_method0("execute")
    };
    let Some(both) = answer(py, ask())? else {
        return Ok((None, false));
    };
    Ok((both.get_item(1)?.extract()?, both.get_item(0)?.is_truthy()?))
}

/// The tokens of `doctypes` now, in one `MGET`; all missing when Redis does not answer.
pub(crate) fn current(py: Python<'_>, doctypes: &[String]) -> PyResult<Vec<Option<Token>>> {
    let missing = || vec![None; doctypes.len()];
    let Some(client) = asked(py)? else {
        return Ok(missing());
    };
    let names = doctypes
        .iter()
        .map(|d| name(py, &key(d)))
        .collect::<PyResult<Vec<_>>>()?;
    match answer(py, client.call_method1("mget", (names,)))? {
        Some(values) => values.try_iter()?.map(|v| v?.extract()).collect(),
        None => Ok(missing()),
    }
}

/// A new token in place of the DocType's present one: every other worker reloads. For
/// `get_meta(doctype, cached=False)`, where stock overwrites its own key
/// (frappe:frappe/model/meta.py:85-88).
pub(crate) fn replace(py: Python<'_>, doctype: &str) -> PyResult<Option<Token>> {
    let Some(client) = asked(py)? else {
        return Ok(None);
    };
    let value = fresh(py)?;
    let set = client.call_method1("set", (name(py, &key(doctype))?, &value));
    Ok(match answer(py, set)? {
        Some(_) => Some(value.extract()?),
        None => None,
    })
}

/// The end of a transaction that read `doctypes` uncached: a new token for each once more, and
/// stock's keys deleted once more. In between, another worker could reload the rows as they were
/// before the commit, or as the transaction had them before it was rolled back, and keep them.
pub(crate) fn renew(py: Python<'_>, doctypes: &BTreeSet<String>) -> PyResult<()> {
    if doctypes.is_empty() {
        return Ok(());
    }
    let Some(client) = client(py)? else {
        return Ok(());
    };
    let mut tokens = doctypes
        .iter()
        .map(|d| crate::cache::make_key(py, &key(d)))
        .collect::<PyResult<BTreeSet<_>>>()?;
    tokens.append(&mut missed());
    send_renewals(py, &client, tokens)?;
    Ok(())
}

fn unlink(py: Python<'_>, keys: &[String]) -> PyResult<()> {
    let Some(client) = client(py)? else {
        return Ok(());
    };
    let names = keys
        .iter()
        .map(|k| name(py, k))
        .collect::<PyResult<Vec<_>>>()?;
    answer(py, client.call_method1("unlink", PyTuple::new(py, names)?))?;
    Ok(())
}

/// Take back a token this process made for a name that is no DocType's, so that asking for
/// unknown DocTypes leaves nothing in Redis.
pub(crate) fn discard(py: Python<'_>, doctype: &str) -> PyResult<()> {
    unlink(py, &[key(doctype)])
}

/// Delete stock's own pickled Meta, which RFrappe never writes (decision 0005): the stock
/// workers then read the DocType again, as after stock's uncached read.
pub(crate) fn delete_stock_meta(py: Python<'_>, doctype: &str) -> PyResult<()> {
    unlink(py, &[format!("doctype_meta::{doctype}")])
}
