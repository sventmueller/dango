# ide-server-client

How the app, the command line, the ssh bridge and other servers talk to Dango's server (docs/phase-22.md): a `Client` over the socket of `ide-wire` or a stream a caller opened, `remote` for a server on another machine and `handover` for a server of 1.0.48.

```mermaid
flowchart LR
    app["app, CLI, ssh bridge, other server"] -->|"connect"| client["Client: hello, calls, events"]
    client -->|"frames of ide-wire"| socket["local socket or opened stream"]
    socket --> server["Dango's server"]
    server -->|"replies and events"| client
    app -->|"server of 1.0.48"| handover["handover::status"]
```

The API is documented in [`src/lib.rs`](src/lib.rs) and its modules.
