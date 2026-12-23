# ide-health

How a run of the app fares, kept on this Mac (E355): the marks of its start, the watchdog that reports a main thread that hangs, the marks of runs that ended without quitting with the report offered for them, and the app's own logs. What records the callback the main thread is in, `guarded(..)`, stays in `ide_core::callback`; the run loop's steps come from `ide_ui_common::util::stall`. Shared with Tapa (E204).

```mermaid
flowchart LR
    guarded["ide_core::guarded"] -->|"the callback that runs"| heartbeat["liveness::Heartbeat"]
    loop["ide_ui_common::util::stall: steps of the run loop"] --> heartbeat
    heartbeat --> watchdog["watchdog thread"]
    watchdog -->|"a step longer than HANG, with main_stack's frames"| hook["ide_core::diag::report"]
    hook -->|"through the app"| log[("app.log")]
    launch["launch"] -->|"unclean_exit::begin"| marks[("runs: a mark per running app")]
    marks -->|"a mark whose process is gone"| report["unclean_exit::report"]
    log --> report
    crash[("macOS crash reports")] --> report
```

The API is documented in [`src/lib.rs`](src/lib.rs) and its modules.
