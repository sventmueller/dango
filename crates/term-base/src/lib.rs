//! `ide_core` under the paths the terminal crates knew before it took `term-base` in (phase 15 stage 2b, E204), so
//! the crates Tapa still keeps a copy of build unchanged; it goes in stage 7.

pub use ide_core::{
    Cancel, Ending, Identity, IgnoringPoison, LockIgnoringPoison, OnStop, ProcessId, Processes, Spawner, atomic_write,
    cache_dir, data_dir, diag, explain, git_files, guarded, home, identity, lane, log_file, logs_dir, main_after,
    main_guard, main_soon, main_thread, memory, panic, priority, redact, set_home, set_identity, shell_env, signpost,
    small_file, spawner, startup, system, thread, timer, unattended,
};
#[cfg(feature = "testing")]
pub use ide_core::{perf, testing};
