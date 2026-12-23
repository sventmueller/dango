# ide-factory-client

The Software Factory as the app and its views reach it (docs/phase-35.md, E520). A `Backend` is the factory of one folder: `Local` over the runtime in the app, `Server` over the connection to the app's server or to that of a remote workspace's machine (E289, E305). The app chooses one per folder and nothing else asks where the orders run; both give the same answers, which `tests/backends.rs` checks with the same cases.

```mermaid
flowchart LR
    views["views and app"] --> backend["dyn Backend, one folder"]
    backend --> local["Local"] --> direct["ide_leitstand::direct"]
    backend --> server["Server"] --> calls["Calls: one lane per server"]
    calls -->|"wire::Call"| served["wire::Served in the server"] --> direct
```

Reads never wait: `Server` hands out the last answer and asks again off the main thread (E430), and the folder's views look again once a new answer says something else. A command that went unanswered is asked after under its id. The app hands itself along as the trait `Host`; work that answers later finds it again through a `Back`.

`workflow_file` saves the project's `.dango/factory.toml` off the main thread, only over what it held when it was read. `template_file` makes a prompt template's file for editing where the project has none, for a remote workspace on its machine.
