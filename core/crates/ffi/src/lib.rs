// The C interface of the Rust core, which owns a whole connection, and on Android its JVM
// interface over the same client: the app renders, takes input and shows what the callbacks
// report. Panics are caught at every entry point and at the root of every thread rather than
// aborting: the workspace's profiles serve the command-line tool and the test harness too, which
// need unwinding, and a caught panic ends one session with CueEndInternal instead of taking the app
// and its other sessions down. A panic that escaped anyway would abort at the `extern "C"`
// boundary, never unwind into the app.

#[allow(unsafe_code)]
pub mod abi;
#[cfg(target_os = "android")]
#[allow(unsafe_code)]
mod android;
#[allow(unsafe_code)]
mod callbacks;
mod client;
mod end;
mod frame;
#[allow(unsafe_code)]
mod net;
#[cfg(any(target_os = "android", test))]
mod pack;
mod session;

use std::sync::{Mutex, MutexGuard, PoisonError};

pub use abi::*;
pub use client::live_clients;

// A panic caught elsewhere leaves no state half-changed that these locks guard.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
