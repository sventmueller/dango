# ide-server-agents

The agent sessions of Dango's server (docs/phase-22.md): the registry with what the server keeps beside it (`agents`: one thread that owns it, the keepers, parking, notices and the calls to a session), what the server's own parts ask of a session (`sessions`), and what outlives a restart (docs/phase-30.md): the prompts the server answers for until their agent took them (`kept_prompts`) and the calls a Mac client sent under an id of its own, each run once (`run_once`). The crate reaches the server around it through the `Host` trait of `agents`.

```mermaid
flowchart LR
    client["Mac client, iPhone"] -->|"call with its own id"| once["run_once: table of ids"]
    once -->|"first time"| agents["agents: the thread that owns the Registry"]
    once -->|"again after a reconnect"| answer["the answer kept"]
    agents -->|"events, notices, questions"| host{{"Host: tabs, connected clients"}}
    agents -->|"prompt not yet taken"| kept[("kept_prompts in the data folder")]
    kept -->|"after a restart"| agents
```

The API is documented in [`src/lib.rs`](src/lib.rs) and its modules.
