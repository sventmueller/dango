# ide-server-terminals

The terminals Dango's server holds (docs/phase-22.md, E290): each runs in a PTY of the server with its own emulator from `ide-terminal`, so it runs on when its client goes. Every view attached to it gets the raw output, beginning with the output kept from before it attached; the program gets the size of the view somebody last typed in, a view that falls too far behind is let go, and the list of terminals goes to the clients by revision. The crate reaches the server around it through its `Host` trait: the terminals themselves, the tabs that stand for them and the connected clients.

```mermaid
flowchart LR
    client["client: OpenTerminal, input, size"] --> terminals["Terminals"]
    terminals -->|"ide-terminal"| pty["PTY and emulator"]
    pty -->|"raw output"| relay["backlog and stream"]
    relay --> views["views: a bounded queue each"]
    views --> client
    pty -->|"title, bell, end"| host{{"Host: tabs, connected clients"}}
    terminals -->|"list by revision"| host
```

The API is documented in [`src/lib.rs`](src/lib.rs).
