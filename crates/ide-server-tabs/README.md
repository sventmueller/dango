# ide-server-tabs

The workspaces and their tabs without a window: the server owns the list of its workspaces (docs/phase-25.md, E378), keeps it in its own `server-state.json` (E294), and Mac clients report what their windows show of it (docs/phase-22.md, stage 5). A workspace without an id is a passing entry that goes once nothing keeps it. Beside the list are what every part of the server asks about it: the folder and trust of a workspace, tab or session (`place`), the folders a client picks a workspace from (`folders`) and what opening a tab gave or why it did not (`opening`).

```mermaid
flowchart LR
    client["Mac client"] -->|"tabs its windows show"| tabs["tab_list"]
    client -->|"add, order, trust"| list["workspace_list"]
    list -->|"written on change"| state[("server-state.json")]
    state -->|"on start"| list
    list -->|"by revision"| clients["clients and iPhone"]
    tabs --> clients
```

The API is documented in [`src/lib.rs`](src/lib.rs) and its modules.
