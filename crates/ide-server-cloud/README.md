# ide-server-cloud

The iPhone's side of Dango's server (docs/phase-22.md, stage 5): the server's state as the iPhone sees it (`snapshot`, `list`, `threads`, `view`), its commands and what carries them out (`commands` with `open`, `orders`, `ci`, `git`, `files` and others), each run once (`run_once`), and the two ways they travel, iCloud (`bridge`, over a `store` of the server app) and a paired connection (`direct`). It reaches the server around it through one trait, `Host`, which hands out the server's tabs, terminals, agent sessions and clients and does what only the whole server can: open, start and close a tab, change the list of workspaces, ask the Software Factory. `ci` also answers the iPhone for a workspace the app has open, with the client of the app's CI panel.

```mermaid
flowchart LR
    iphone["iPhone"] -->|"command record"| store["store: CloudKit"]
    iphone -->|"paired connection"| direct["direct"]
    store --> bridge["bridge"]
    bridge --> once["run_once: each command once"]
    direct --> once
    once --> commands["commands: open, orders, ci, git, files"]
    commands --> host{{"Host: the server"}}
    host --> snapshot["snapshot, threads"]
    snapshot --> bridge
    snapshot --> direct
    commands -->|"outcome, detail"| bridge
    bridge --> store
```

The API is documented in [`src/lib.rs`](src/lib.rs) and its modules. The tests that need the whole server, a restart among them, are in `ide-server` (`src/cloud/`).
