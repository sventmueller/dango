# ide-ui-remote

Workspaces on another machine (E25 in the terminal app's plan, E217 in docs/phase-16.md): the connection of each, the sheet that asks for the machine, ssh's questions with the passwords kept for them, and the stand-ins of the agent programs found there. ssh itself is `term_remote`'s. The app keeps its `Remotes`, shows the workspaces in its own windows and is reached through its `Host`; nothing here looks app state up, and answers from worker threads come back by the workspace's token.

```mermaid
flowchart LR
    app["app: windows, sidebar, terminals"] -->|"Remotes: start, create, at, ask, keep_password"| remote["ide_ui_remote"]
    remote -->|"Connection, stand-ins, registry"| ssh["term_remote: the system's ssh"]
    ssh -->|"states and questions, main_soon by token"| remote
    remote -->|"Host: by_token, window_of, changed, resume, passwords"| app
```

The API is documented in [`src/lib.rs`](src/lib.rs).
