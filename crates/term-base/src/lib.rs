//! What every terminal crate shares and nothing of it knows a window: the product's identity and its folders (E3), the
//! `Spawner` that keeps child processes, threads, lanes and timers, cancelling, signposts, the login shell's
//! environment, atomic writes, the app's own logs, bounded reads of untrusted files, and the main-thread hops of
//! AppKit callbacks.

pub mod atomic_write;
mod cancel;
pub mod diag;
pub mod explain;
pub mod git_files;
mod identity;
pub mod lane;
pub mod log_file;
pub mod main_guard;
pub mod main_thread;
pub mod memory;
pub mod panic;
#[cfg(any(test, feature = "testing"))]
pub mod perf;
pub mod priority;
pub mod redact;
pub mod shell_env;
pub mod signpost;
pub mod small_file;
pub mod spawner;
pub mod startup;
mod sync;
pub mod system;
#[cfg(any(test, feature = "testing"))]
pub mod testing;
pub mod thread;
pub mod timer;
pub mod unattended;

pub use cancel::Cancel;
pub use identity::{Identity, cache_dir, data_dir, home, identity, logs_dir, set_home, set_identity};
pub use main_thread::{guarded, main_after, main_soon};
pub use spawner::{Ending, OnStop, ProcessId, Processes, Spawner};
pub use sync::{IgnoringPoison, LockIgnoringPoison};
