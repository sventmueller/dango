//! `ide_process` under the paths the crates knew before it took `term-process` in (phase 15 stage 2c, E204), so the
//! crates Tapa still keeps a copy of build unchanged; it goes in stage 7.

#[cfg(feature = "fuzzing")]
pub use ide_process::fuzzing;
pub use ide_process::{
    Ending, Event, Kind, ProcessId, ProcessInfo, Spawned, Subscription, Supervisor, framing, pipes, reaper, sandbox,
    supervisor, tail, tool,
};
