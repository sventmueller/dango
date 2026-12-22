# ide-server-agents

What the server keeps of its agent sessions' calls across a restart (docs/phase-30.md): the prompts it answers for until their agent took them (`kept_prompts`) and the calls a Mac client sent under an id of its own, each run once (`run_once`).

```mermaid
flowchart LR
    client["Mac client"] -->|"call with its own id"| once["run_once: table of ids"]
    once -->|"first time"| hub["hub: agent session"]
    once -->|"again after a reconnect"| answer["the answer kept"]
    hub -->|"prompt not yet taken"| kept[("kept_prompts in the data folder")]
    kept -->|"after a restart"| hub
```

The API is documented in [`src/lib.rs`](src/lib.rs) and its modules.
