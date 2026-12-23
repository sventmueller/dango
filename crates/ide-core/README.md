# ide-core

What nearly every crate shares, without a window (E514): the data folders, settings in a user and a project layer, and the lanes that move blocking work off the main thread; locks that survive a panic, a request to cancel that tasks poll or hook into, threads started for one piece of work that hand it back when no thread starts, one timer thread for every deadline, the diagnostics hook the app installs, limited to a few reports of a kind per minute, and files replaced as a whole and flushed to the disk. Each setting's key says whether it follows the user to their other Macs, and each crate lists its keys as `SETTINGS`, which the app gathers into one registry for the sync.

What one subject needs lives in that subject's crate, not here: hangs, unclean exits, start marks and the app's logs in `ide-health`, the sync of the settings in `ide-settings-sync`, the panes of a window tab and their file in `ide-layout`, git's files read without git in `ide-git-files`, the search engines in `ide-browser`, the shortcut table in `ide-keymap`, the marks inside diff lines in `ide-inline-diff`, and such as `ide_remote::askpass`, `ide_mirror::copy_mark` and `ide_thread::actor`.

Since phase 15 stage 2b (E204) it is also the base of the terminal crates, which brought what Tapa's `term-base` held beside the doubled parts: the product's `Identity`, which the app hands over once at start (G2), with `home`, `data_dir`, `cache_dir` and `logs_dir` at the crate's root; the `Spawner` a terminal session hands its shells to, which `ide_process::Supervisor` is, and the lean `Processes` for tests; `main_thread` with `guarded`, `main_soon` and `main_after`; thread priorities (`priority`), signposts for Instruments (`signpost`), the system's process table (`system`) and the login shell's environment (`shell_env`), which `ide-process` gave up; reads of untrusted files with a size cap (`small_file`), secrets taken out of text (`redact`), the text of a panic (`panic`), pages handed back to macOS (`memory`), and `atomic_write::read_json`, which keeps a store it cannot read. Its texts are in `strings/`, so Tapa gets them with the crate (G10). `term-base` only re-exports this crate under its old paths until stage 7. Nothing here starts a process but `shell_env::capture`, which Tapa uses without a supervisor; the only threads are a lane's workers, the timer and the reader of that capture, which start with their first job.

```mermaid
flowchart LR
    main["main thread of the app"] -->|"Lane::ask, Lane::try_run"| queue[["bounded queue of a lane"]]
    queue -.->|"Err(Refused::Full) once capacity jobs wait, Err(Refused::Stopped) when no thread starts"| main
    queue --> workers["lane threads: DISK, WORK and the app's own lanes"]
    workers -->|"contained(work), None after a panic"| answer["answer(result) on the lane thread"]
    answer -->|"main_soon, in the app"| main
    main -->|"Settings, State: load, get, set"| store["store: versioned JSON with migrations"]
    layouts["ide-layout: window tabs and the parts features keep beside them"] -->|"Store"| store
    store -->|"one shared snapshot: no stat below a settings::Watched folder until settings::changed_outside, else one stat"| files
    store -->|"on the DISK lane for the user's settings and state, coalesced: atomic_write, scratch file of its own, F_FULLFSYNC, rename, flush of the folder"| files[("settings.json, state.json, layouts in paths::data_dir, settings.json in paths::project_dir")]
    watcher["the app's watchers of the data folder and the projects"] -->|"settings::changed_outside"| store
    others["ide-project trust, ide-thread index, ide-agent conversations, ide-acp installs"] -->|"atomic_write::write, write_json"| own_files[("their files")]
    crates["the crates"] -->|"diag::report"| limit["at most BURST a minute per kind"]
    limit -->|"the hook diag::install set, else stderr"| log[("the system log, through the app")]
    crates -->|"timer::after(deadline, fire)"| timer["thread timer"]
    crates -->|"thread::detach, detach_answering"| own["a thread of its own, or the work back to answer"]
    asker["whoever stops a task"] -->|"Cancel::cancel"| hooks["the flag the task polls, and the hooks it set with on_cancel"]
    app["the app's main, first thing"] -->|"set_identity, set_home"| identity[("Identity: name, version, bundle id, project folder")]
    identity -->|"data_dir, cache_dir, logs_dir"| crates
    sessions["terminal sessions"] -->|"Spawner::register, on_stop, stop, forget"| spawner["ide_process::Supervisor, Processes in tests"]
    callbacks["AppKit callbacks"] -->|"guarded(fallback, ..), main_soon, main_after"| main
    callbacks -->|"guarded records the callback that runs"| record["callback::Callbacks, which the watchdog of ide-health reads"]
    crates -->|"shell_env::command, parse; capture without a supervisor"| shell(["login shell printing its environment"])
```

The API is documented in [`src/lib.rs`](src/lib.rs) and its modules.
