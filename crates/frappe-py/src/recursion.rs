//! How deep this crate may go: `enter`, for a function that calls itself over a value it was given, and
//! `room`, the check on the stack that is left.
//!
//! A Python function that recurses too far gets RecursionError from the interpreter, and the request
//! ends there. Rust has no such check: a value nested deep enough, or one that contains itself, runs
//! off the thread's stack, and the signal ends the process with every other request on it.
//!
//! `Py_EnterRecursiveCall` alone does not stop that. CPython 3.14 raises when the stack pointer is in
//! the 16 kB above its hard limit, aborts the process in the 16 kB below that ("Unrecoverable stack
//! overflow"), and does nothing further down (`Include/internal/pycore_ceval.h`, `_Py_MakeRecCheck`).
//! The C code it was made for needs less than that between two checks; the Rust frames of one filter
//! condition need more, and step over the window. So `room` keeps a reserve of its own, large enough
//! for what this crate does between two checks, and raises above it wherever the stack pointer is.
//!
//! The one place where a function asks for the `frappe` module, and `Ctx::new`, call `room` too. Nearly
//! every function of this crate goes through one of them, so a recursion that goes through Python code
//! and back (a document that saves itself in `on_update`, a permission hook that asks for permission)
//! is stopped the same way.
//!
//! This is the crate's only `unsafe` code.

use pyo3::exceptions::PyRecursionError;
use pyo3::ffi;
use pyo3::prelude::*;
use std::cell::Cell;
use std::marker::PhantomData;

/// The stack kept free below the last check, for the frames that follow it.
const RESERVE: usize = 1 << 20;

/// The part of this thread's stack where `room` refuses: from `low`, its lowest usable address, up to
/// `floor`. Both 0 where the stack is not known, and then CPython's check is the only one.
#[derive(Clone, Copy)]
struct Reserve {
    low: usize,
    floor: usize,
}

thread_local! {
    static STACK: Cell<Option<Reserve>> = const { Cell::new(None) };
    /// The `Level`s that are held on this thread.
    static LEVELS: Cell<usize> = const { Cell::new(0) };
}

/// The error of a Python function that calls itself too often, in the interpreter's words.
#[cold]
fn too_deep() -> PyErr {
    PyRecursionError::new_err("maximum recursion depth exceeded")
}

/// RecursionError when less than the reserve is left of the stack.
#[inline]
pub(crate) fn room() -> PyResult<()> {
    let marker = 0u8;
    let here = std::ptr::addr_of!(marker) as usize;
    let stack = match STACK.get() {
        Some(stack) => stack,
        None => {
            let stack = measure();
            STACK.set(Some(stack));
            stack
        }
    };
    // Outside this thread's own stack (a coroutine library's, for one) nothing is known.
    if here >= stack.low && here < stack.floor {
        return Err(too_deep());
    }
    Ok(())
}

/// One level of a recursion, left again when it is dropped, on whatever way out.
pub(crate) struct Level(PhantomData<*const ()>);

impl Drop for Level {
    fn drop(&mut self) {
        LEVELS.set(LEVELS.get().saturating_sub(1));
        // SAFETY: a Level exists only where Py_EnterRecursiveCall succeeded, and it cannot leave the
        // thread, which is attached to the interpreter there and here (`enter` takes the token).
        unsafe { ffi::Py_LeaveRecursiveCall() }
    }
}

/// Counts one more level of a function that calls itself over a value from Python, JSON, a filter or a
/// template. RecursionError when `sys.getrecursionlimit()` levels are held on this thread (stock has a
/// Python frame for each, so it stops no later), or when the stack is short.
pub(crate) fn enter(_py: Python<'_>) -> PyResult<Level> {
    room()?;
    // SAFETY: the thread is attached to the interpreter: `_py` is the proof.
    let limit = unsafe { ffi::Py_GetRecursionLimit() };
    let held = LEVELS.get();
    if held >= usize::try_from(limit).unwrap_or(0) {
        return Err(too_deep());
    }
    // SAFETY: as above, and the text is a C string that lives as long as the program.
    if unsafe { ffi::Py_EnterRecursiveCall(c"".as_ptr()) } != 0 {
        return Err(PyErr::fetch(_py));
    }
    LEVELS.set(held + 1);
    Ok(Level(PhantomData))
}

/// This thread's stack, as CPython reads it for its own limits (`Python/ceval.c`,
/// `hardware_stack_limits`). A quarter of a stack that is too small for the reserve is kept instead.
#[cfg(target_os = "linux")]
fn measure() -> Reserve {
    let unknown = Reserve { low: 0, floor: 0 };
    let mut attr = std::mem::MaybeUninit::<libc::pthread_attr_t>::uninit();
    let (mut start, mut size, mut guard) = (std::ptr::null_mut(), 0usize, 0usize);
    // SAFETY: `pthread_getattr_np` fills `attr` when it returns 0; only then is it read, by calls that
    // write to the three locals, and destroyed, once.
    let known = unsafe {
        if libc::pthread_getattr_np(libc::pthread_self(), attr.as_mut_ptr()) != 0 {
            return unknown;
        }
        let known = libc::pthread_attr_getstack(attr.as_ptr(), &mut start, &mut size) == 0
            && libc::pthread_attr_getguardsize(attr.as_ptr(), &mut guard) == 0;
        libc::pthread_attr_destroy(attr.as_mut_ptr());
        known
    };
    if !known {
        return unknown;
    }
    let low = start as usize + guard;
    Reserve {
        low,
        floor: low + RESERVE.min(size / 4),
    }
}

#[cfg(not(target_os = "linux"))]
fn measure() -> Reserve {
    Reserve { low: 0, floor: 0 }
}
