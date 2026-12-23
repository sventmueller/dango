# ide-remote-testing

What the unit tests of the app and of the UI crates share of remote workspaces: `Workspace`, one on an unreachable machine that never connects, held by a host without windows or keychain; and `Bench`, a copy whose server is a `/bin/sh` of this Mac, so a test runs programs "there" without a network. Only a dev-dependency; nothing of it reaches the app.

```mermaid
flowchart LR
    tests["unit tests of a panel or the app"] --> workspace["Workspace: never connects"]
    tests --> bench["Bench: synced, allowed"]
    bench -->|"ide_mirror::Transport"| shell["/bin/sh of this Mac"]
```

The API is documented in [`src/lib.rs`](src/lib.rs).
