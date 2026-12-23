# ide-window-model

What the app's windows show and remember (docs/phase-35.md, E522): the record of what was open and how a launch puts it back, the places back and forward lead to, which tabs are open, where a new one goes and what it is called, what the Problems panel lists, when a window asks for trust, and what the terminals' programs ask. The app gives the ids of its tabs and carries out what the model says; which workspaces a window holds is in `ide-workspaces`.

```mermaid
flowchart TB
    file[("windows.json")] --> stored["stored"]
    stored --> restore["restore, waiting: what opens at once and what later"]
    record["record: windows and tabs"] --> stored
    app["app: windows, tabs, terminals"] --> record
    restore -->|"what to open"| app
    app -->|"places reached"| history["history: back and forward"]
    app -->|"tabs"| tabs["open, order, placing, titles"]
    app -->|"findings, reports"| lists["problems, terminals"]
```

The API is documented in [`src/lib.rs`](src/lib.rs) and its modules.
