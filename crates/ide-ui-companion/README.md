# ide-ui-companion

The Mac's side of the iPhone companion. A moment after the workspaces or their sessions change, `snapshot` writes what the Mac has open as one record of the shared CloudKit container, whose subscription pushes it to the iPhone; a heartbeat renews it every minute. `threads` writes each agent tab as a `Thread` record and each waiting request as a `Wait` or `Ask` record, and `notices` adds the notices beyond that: an agent that finished, an order that waits, a failed pipeline. The iPhone's `Command` records come back through `commands`, which carries each out once on the main thread and has `answer` write a receipt; what the iPhone fetches on demand goes through `fetch` to `files`, `git`, `diff`, `terminal` and, behind the `checkpoints` feature, `changes`. The app answers what only it knows, such as its workspaces, terminals, orders and CI, through the [`Host`](src/host.rs) it installs at launch; the records' types live in `ide-companion`.

```mermaid
flowchart TB
    app["app"] -->|"install(Host)"| host["Host: workspaces, terminals, orders, CI"]
    host --> snapshot["snapshot: workspaces and sessions"]
    host --> threads["threads: Thread, Wait, Ask"]
    snapshot --> notices["notices: finished, waiting, failed"]
    snapshot -->|"settled, heartbeat"| cloud[("CloudKit container")]
    threads --> cloud
    notices --> cloud
    cloud -->|"Command records"| commands["commands: once, on the main thread"]
    commands -->|"act"| host
    commands --> fetch["fetch: files, git, diff, terminal, changes"]
    commands --> answer["answer: receipt and detail"]
    fetch --> answer
    answer --> cloud
    cloud -->|"push"| iphone["iPhone companion"]
```

The API is documented in [`src/lib.rs`](src/lib.rs) and its modules.
