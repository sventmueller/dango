# term-process

Only `ide-process` under the paths Tapa's crates knew (`term_process::Supervisor`, `term_process::tool` and the rest, with `fuzzing` behind the feature of that name), so the crates Tapa still keeps a copy of build unchanged while they move to Dango one by one. Everything that was here merged into `ide-process` in phase 15 stage 2c (E204), so a process has one supervisor and one reaper; the fuzz target is `fuzz/ide-process`. Dango's own crates use `ide-process` directly; this crate goes in stage 7.

```mermaid
flowchart LR
    copies["Tapa's remaining copied crates and its app"] -->|"term_process::…"| thin["term-process: pub use ide_process::…"]
    thin --> process["ide-process: one Supervisor, one reaper"]
    dango["Dango's crates, term-remote here"] -->|"ide_process::…"| process
```
