# ide-server-code

The language servers Dango's server runs for agents itself (docs/phase-44.md, E643), so that the code tools that only read work while no app has the project open. The crate starts them on demand in folders the user trusts, tells them before each request what changed on disk, since nobody edits unsaved text here, and ends them once they are idle. At most two run at once, one on a machine with less than 16 GB of memory, and none starts with less than 4 GB free. On the Mac an app that opens the project comes first: `Host::hand_over` lets a running call finish for up to five seconds, ends the servers and starts none there until the app lets go. The crate reaches the server around it through its `Surroundings` trait: trust, whether an app has the project, the login environment, the settings and the machine's memory.

```mermaid
flowchart LR
    agent["agent: definition, diagnostics"] --> tools["Tools: ide-agent-core's LanguageTools"]
    tools -->|"changed files"| disk["disk: what changed since the last request"]
    tools --> host["Host: servers, limits, claims"]
    app["app opens the project"] -->|"hand_over"| host
    host -->|"ide-lsp, Supervisor"| servers["language servers"]
    disk --> servers
    host --> around{{"Surroundings: trust, app, environment, memory"}}
```

The API is documented in [`src/lib.rs`](src/lib.rs).
