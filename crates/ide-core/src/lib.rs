//! What the app knows and keeps without a window: its identity and folders, settings in two layers with their sync
//! between Macs, the panes of a window tab, the browser's search engines, and worker threads with a limit on what may
//! wait; and what every crate shares: locks that survive a panic, cancelling, threads for one piece of work, deadlines,
//! the diagnostics hook, files replaced as a whole and answers kept while a file keeps its stamp, the `Spawner` that
//! keeps child processes, thread priorities, signposts, the login shell's environment, the system's process table, the
//! app's own logs, bounded reads of untrusted files, the main-thread hops of AppKit callbacks with the main thread's
//! heartbeat and watchdog, the marks of runs that ended without quitting, the queue of updates that wait while the user
//! gives input, the JSON forms other programs read, and the helpers every crate would otherwise copy: shell quoting,
//! the wall clock in milliseconds and whether a file is a program.

#![deny(unsafe_code)]

#[expect(unsafe_code, reason = "reads the local time zone through libc")]
pub mod app_log;
pub mod atomic_write;
mod cancel;
pub mod clock;
pub mod defer;
pub mod diag;
pub mod explain;
pub mod git_files;
pub mod identity;
pub mod image_text;
pub mod json;
pub mod lane;
#[expect(unsafe_code, reason = "reads the main thread's callback from the pointer it stored")]
pub mod liveness;
pub mod log_file;
pub mod main_guard;
#[expect(
    unsafe_code,
    reason = "suspends the main thread to read its frames, and names them through dladdr"
)]
pub mod main_stack;
#[cfg(not(target_vendor = "apple"))]
#[path = "main_lane.rs"]
pub mod main_thread;
#[cfg(target_vendor = "apple")]
#[expect(unsafe_code, reason = "dispatch and the run loop take blocks")]
pub mod main_thread;
#[expect(unsafe_code, reason = "hands free pages back through libmalloc")]
pub mod memory;
#[cfg_attr(
    target_vendor = "apple",
    expect(unsafe_code, reason = "unpacks through Apple's Compression framework")
)]
pub mod packed;
pub mod panes;
pub mod panic;
pub mod paths;
#[cfg(any(test, feature = "testing"))]
pub mod perf;
pub mod prewarm;
#[cfg_attr(
    target_vendor = "apple",
    expect(unsafe_code, reason = "sets a thread's QoS class through libc")
)]
pub mod priority;
pub mod private_data;
pub mod program;
pub mod redact;
pub mod search_engine;
pub mod settings;
pub mod settings_sync;
#[expect(unsafe_code, reason = "reads the user database through libc")]
pub mod shell_env;
pub mod shell_quote;
#[expect(unsafe_code, reason = "calls os_log and os_signpost")]
pub mod signpost;
pub mod small_file;
pub mod spawner;
pub mod stamp;
pub mod startup;
pub mod store;
pub mod sync;
#[expect(unsafe_code, reason = "asks the kernel about processes through libc")]
pub mod system;
#[cfg(any(test, feature = "testing"))]
pub mod testing;
pub mod thread;
pub mod timer;
pub mod unattended;
pub mod unclean_exit;
pub mod unknown;

pub use cancel::Cancel;
pub use identity::{Identity, identity, set_identity};
pub use main_thread::{guarded, main_after, main_soon};
pub use paths::{cache_dir, data_dir, home, logs_dir, set_home};
pub use spawner::{Ending, OnStop, ProcessId, Processes, Spawner};
pub use sync::{IgnoringPoison, LockIgnoringPoison, LockRepairing};
