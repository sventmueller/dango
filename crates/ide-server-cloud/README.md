# ide-server-cloud

The parts of the server's iPhone bridge over CloudKit (docs/phase-22.md, stage 5) that need no hub: what the bridge needs of iCloud (`store`), the commands it runs once (`run_once`), how it answers them (`outcome`), the threads as the iPhone reads them (`view`), the images it carries (`images`), what it keeps fresh (`slow_cache`) and the hash of its ids (`stable_hash`).

```mermaid
flowchart LR
    iphone["iPhone"] -->|"command record"| store["store: CloudKit"]
    store --> once["run_once: each command once"]
    once -->|"to the hub"| bridge["server's bridge"]
    bridge -->|"result"| outcome["outcome record"]
    outcome --> store
    bridge -->|"threads, images"| view["view, images, slow_cache"]
    view --> store
```

The API is documented in [`src/lib.rs`](src/lib.rs) and its modules.
