# ide-agent-host

What runs around an agent session without a window, in the app's AI tabs and in the server alike (docs/phase-22.md, E291), so both decide the same way. `finish` decides when a session is finished (E285): its turn, every subagent and every background task rest for 3 s, or 20 s when the cycle delegated work, and each confirmed rest counts up the number the notices and the iPhone follow. `parking` tracks how long a CLI has been releasable, after which its process is let go and the conversation stays readable. `notify` words the notices "finished" and "waits for your answer", which each process posts through its own `Notifier`. Behind the feature `checkpoints` lies the checkpoint store of a folder (I6), behind `companion` the diff rendering the iPhone shows. `reach` is the registry as an agent tab reaches it, whether its session runs in the app, in its server or on another machine, with why a command may not have arrived.

```mermaid
flowchart LR
    thread["a session's Thread after each flush"] --> watch["finish::Watch::observe"]
    watch -->|"Moment: busy, delegating"| cycle["finish::Cycle: 3 s, 20 s after delegated work"]
    cycle -->|"settled"| finished["finished count + 1"]
    finished --> notice["notify::Notice::finished"]
    thread -->|"a request waits"| waits["notify::Notice::waits"]
    notice --> notifier{{"dyn Notifier: the app's window, the server app's notifications, a Linux log"}}
    waits --> notifier
    thread -->|"releasable"| quiet["parking::Quiet"]
    quiet -->|"quiet long enough"| park["the caller parks the CLI"]
    store["checkpoints::Store (feature checkpoints)"] -->|"create, finish, read, restore on worker threads"| git["ide-git Checkpoints"]
```

The API is documented in [`src/lib.rs`](src/lib.rs).
