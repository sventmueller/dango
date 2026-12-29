//! What nearly every crate shares, without a window: the app's identity and folders, settings in two layers, and worker
//! threads with a limit on what may wait; locks that survive a panic, one between processes, cancelling, threads for one piece of work,
//! deadlines, the diagnostics hook, errors in words, files replaced as a whole, what a file carries beside its content,
//! the stamp that tells a changed file, bounded reads of untrusted files, the `Spawner` that keeps child processes,
//! thread priorities, autorelease pools, signposts, the login shell's environment, the system's process table, the
//! main-thread hops of AppKit callbacks with the record of the callback that runs, the JSON forms other programs read, and the helpers
//! every crate would otherwise copy: shell quoting, the wall clock, whether a file is a program and the loop that takes
//! a socket's connections. What one subject needs lives in a crate of its own, such as `ide-health` for hangs and
//! unclean exits.

#![deny(unsafe_code)]

pub mod accept;
pub mod atomic_write;
#[expect(unsafe_code, reason = "reads the callback from the pointer it stored")]
pub mod callback;
mod cancel;
#[expect(unsafe_code, reason = "reads the local time zone through libc")]
pub mod clock;
pub mod diag;
pub mod explain;
pub mod file_attributes;
pub mod file_lock;
pub mod identity;
pub mod lane;
mod locked;
pub mod main_guard;
#[cfg(not(target_vendor = "apple"))]
#[path = "main_lane.rs"]
pub mod main_thread;
#[cfg(target_vendor = "apple")]
#[expect(unsafe_code, reason = "dispatch and the run loop take blocks")]
pub mod main_thread;
#[expect(unsafe_code, reason = "hands free pages back through libmalloc")]
pub mod memory;
pub mod open_files;
pub mod panic;
pub mod paths;
#[cfg(any(test, feature = "testing"))]
pub mod perf;
mod poison;
#[cfg_attr(
    all(test, target_vendor = "apple"),
    expect(unsafe_code, reason = "its tests define an Objective-C class")
)]
pub mod pool;
#[cfg_attr(
    target_vendor = "apple",
    expect(unsafe_code, reason = "sets a thread's QoS class through libc")
)]
pub mod priority;
pub mod program;
pub mod redact;
pub mod settings;
mod settings_listeners;
#[expect(unsafe_code, reason = "reads the user database through libc")]
pub mod shell_env;
pub mod shell_quote;
#[expect(unsafe_code, reason = "calls os_log and os_signpost")]
pub mod signpost;
pub mod small_file;
pub mod spawner;
pub mod stamp;
pub mod store;
pub mod sync;
#[expect(unsafe_code, reason = "asks the kernel about processes through libc")]
pub mod system;
#[cfg(any(test, feature = "testing"))]
pub mod testing;
pub mod thread;
pub mod timer;

pub use cancel::Cancel;
pub use ide_base::{json, reading, unknown};
pub use identity::{Identity, identity, set_identity};
pub use main_thread::{guarded, main_after, main_soon};
pub use paths::{cache_dir, data_dir, home, logs_dir, set_home};
pub use spawner::{Ending, OnStop, ProcessId, Processes, Spawner};
pub use sync::{IgnoringPoison, LockIgnoringPoison, LockRepairing};
