# term-base

Copied from Dango at commit `01bba21a061a1ee15e24336c2bc9b3bd644b6d6c`: ide-core (sync, thread, lane, diag, explain, atomic_write, testing, perf; timer and cancel at commit `041f7ca1995c632beed490f033756e12642b65a3`) and ide-process (signpost, priority, system, shell_env) (E2). P7 brings later changes of either side over; until then this copy is the one that changes here.

```mermaid
flowchart TB
    app["the app's main, first thing"] -->|"set_identity, set_home"| identity[("Identity: the product's name and folders")]
    app -->|"diag::install(hook)"| diag["diag: the app's hook, else standard error"]
    crates["terminal crates without a window"] -->|"data_dir, cache_dir, logs_dir"| identity
    crates -->|"diag::report, a few per minute"| diag
    crates -->|"Spawner::register, on_stop, stop, forget"| spawner["Spawner: the app's supervisor, Processes in tests"]
    crates -->|"Lane::try_run, ask: Full or Stopped when refused"| lane["lane threads: a panic costs one job"]
    crates -->|"timer::after"| timer["thread timer: every deadline"]
    crates -->|"thread::detach: the work comes back when no thread starts"| worker["thread for one piece of work"]
    crates -->|"shell_env::capture with a timeout"| shell(["login shell printing its environment"])
    lane -->|"main_soon, main_after"| main["main thread"]
    worker -->|"main_soon, main_after"| main
    appkit["AppKit callback"] -->|"guarded(fallback, ..): no unwinding into the system"| main
```

